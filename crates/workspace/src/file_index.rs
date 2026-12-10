use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::Cursor,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use marduk_archive::{ArchiveError, ArchiveLimits, GameArchiveError, index_game_archive};
use marduk_core::{
    deployment::{OperationId, Phase, StepEvent},
    file_index::{
        ArchiveInventory, ConflictRow, FileOrigin, LocalRequirementStatus, conflict_index,
    },
    ids::{MemberId, ModId, ProfileId},
    import::NamedProfile,
    resolve::{
        FileExclusion, FileOverride, FileResolutionError, ResolveError, ResolvedFiles,
        ResolvedInputs, resolve_files_with_rules,
    },
    targets::{RelativePath, RootRole, TargetFile},
};
use marduk_games::{
    Title,
    features::re_engine::{loose_route, uses_rt_paths},
};
use marduk_storage::{
    library::FILE_RULES_FILE,
    operation_journal::{FileEdit, FileEditBinding, SelectedInstallation},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    Code, FileBlacklistKind, FileBlacklistMatch, FileIndexRequest, FileIndexRow, FileIndexScope,
    FileIndexView, FileMap, FileMapExport, FileMapExportRequest, FileMapRow, FileMutation,
    FileMutationApplied, FileMutationApplyRequest, FileMutationPreview, FileMutationPreviewRequest,
    FileOriginDto, FileRequirement, InvalidFileRule, ModFile, Role, Target, WireError, Workspace,
    decimal, hex, import_error, parse_id,
};

pub(crate) struct FileEditPlan {
    id: String,
    scope: FileIndexScope,
    edits: Vec<FileEdit>,
    bindings: Vec<FileEditBinding>,
}

/// One reviewed game archive supplied in packed precedence order, lowest first.
/// The bytes are the exact archive the caller admitted, not a path to re-read.
pub struct ArchiveSource<'a> {
    pub archive: TargetFile,
    pub member: MemberId,
    pub mod_id: ModId,
    pub bytes: &'a [u8],
}

/// One game archive entry with the exact archive and path that contain it.
/// This is a packed source, never a loose-file candidate.
#[derive(Clone, Debug)]
pub struct PackedEntry {
    pub archive: TargetFile,
    pub entry: TargetFile,
    pub len: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveDiagnosticReason {
    /// A container, version or member format the decoder does not support.
    Unsupported,
    /// The archive exceeded a caller-supplied decoder limit.
    LimitExceeded,
    /// Other indexing failures, including invalid extents, unsafe names or I/O.
    Corrupt,
}

/// One archive that could not join the packed inventory. It never removes the
/// remaining archives from the index.
#[derive(Clone, Debug)]
pub struct ArchiveDiagnostic {
    pub archive: TargetFile,
    pub reason: ArchiveDiagnosticReason,
}

#[derive(Debug, Default)]
pub struct ArchiveInventoryView {
    /// Ordered archives for the core conflict index, lowest precedence first.
    pub archives: Vec<ArchiveInventory>,
    /// Flat entries with exact archive, path and expanded length.
    pub entries: Vec<PackedEntry>,
    pub diagnostics: Vec<ArchiveDiagnostic>,
}

/// Index reviewed game archives into a packed inventory.
///
/// BSA/BA2 entries are surfaced as packed sources only. No function in this
/// module turns a packed index into a loose-file effect plan. Failed sources
/// produce diagnostics in source order without removing successful sources.
pub fn game_archive_inventory(
    sources: &[ArchiveSource<'_>],
    limits: ArchiveLimits,
) -> ArchiveInventoryView {
    let mut view = ArchiveInventoryView::default();
    for source in sources {
        match index_game_archive(Cursor::new(source.bytes), limits) {
            Ok(index) => {
                let mut entries = Vec::with_capacity(index.entries().len());
                for entry in index.entries() {
                    let target = TargetFile {
                        root: RootRole::Data,
                        relative: entry.path.clone(),
                    };
                    view.entries.push(PackedEntry {
                        archive: source.archive.clone(),
                        entry: target.clone(),
                        len: entry.uncompressed_len,
                    });
                    entries.push(target);
                }
                view.archives.push(ArchiveInventory {
                    archive: source.archive.clone(),
                    member: source.member,
                    mod_id: source.mod_id,
                    entries,
                });
            }
            Err(error) => {
                let reason = match error {
                    GameArchiveError::UnsupportedVersion { .. }
                    | GameArchiveError::Archive(
                        ArchiveError::UnsupportedContainer | ArchiveError::UnsupportedEntry { .. },
                    ) => ArchiveDiagnosticReason::Unsupported,
                    GameArchiveError::Archive(ArchiveError::LimitExceeded { .. }) => {
                        ArchiveDiagnosticReason::LimitExceeded
                    }
                    _ => ArchiveDiagnosticReason::Corrupt,
                };
                view.diagnostics.push(ArchiveDiagnostic {
                    archive: source.archive.clone(),
                    reason,
                });
            }
        }
    }
    view
}

/// The client does not supply resolved candidates or packed ordering.
pub fn file_index_view(
    scope: FileIndexScope,
    resolved: &ResolvedFiles,
    archives: &[ArchiveInventory],
    requirements: &[LocalRequirementStatus],
) -> Result<FileIndexView, WireError> {
    let index = conflict_index(resolved, archives);
    Ok(FileIndexView {
        scope,
        loose: index
            .loose
            .into_iter()
            // Game-root effects belong to route review, not profile content.
            .filter(|row| row.target.root != RootRole::GameRoot)
            .map(row_dto)
            .collect::<Result<_, _>>()?,
        packed: index
            .packed
            .into_iter()
            .filter(|row| row.target.root != RootRole::GameRoot)
            .map(row_dto)
            .collect::<Result<_, _>>()?,
        requirements: requirements
            .iter()
            .map(|status| FileRequirement {
                owner_mod_id: decimal(status.requirement.owner.get()),
                required_mod_id: decimal(status.requirement.required.get()),
                satisfied: status.satisfied,
                warning: status.warning,
            })
            .collect(),
        invalid_rules: Vec::new(),
    })
}

fn row_dto(row: ConflictRow) -> Result<FileIndexRow, WireError> {
    Ok(FileIndexRow {
        target: target_dto(row.target)?,
        candidates: row
            .candidates
            .into_iter()
            .map(origin_dto)
            .collect::<Result<_, _>>()?,
        winner: origin_dto(row.winner)?,
        warning_suppressed: false,
    })
}

fn target_dto(target: TargetFile) -> Result<Target, WireError> {
    Ok(Target {
        role: Role::of(target.root)?,
        path: target.relative.as_str().to_owned(),
    })
}

fn origin_dto(origin: FileOrigin) -> Result<FileOriginDto, WireError> {
    Ok(match origin {
        FileOrigin::Mod {
            member,
            mod_id,
            source,
        } => FileOriginDto::Mod(ModFile {
            member_id: decimal(member.get()),
            mod_id: decimal(mod_id.get()),
            source: source.as_str().to_owned(),
        }),
        FileOrigin::Archive {
            member,
            mod_id,
            archive_root,
            archive,
            entry,
        } => FileOriginDto::Archive {
            member_id: decimal(member.get()),
            mod_id: decimal(mod_id.get()),
            archive: target_dto(TargetFile {
                root: archive_root,
                relative: archive,
            })?,
            entry: entry.as_str().to_owned(),
        },
        FileOrigin::CapturedOutput { profile, source } => FileOriginDto::CapturedOutput {
            profile_id: decimal(profile.get()),
            source: source.as_str().to_owned(),
        },
    })
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileRules {
    overrides: Vec<(Target, ModFile)>,
    exclusions: Vec<ModFile>,
    blacklist: Vec<(Target, FileBlacklistKind, FileBlacklistMatch)>,
}

#[derive(Clone)]
pub(crate) struct FileInputs {
    pub(crate) named: NamedProfile,
    pub(crate) inputs: ResolvedInputs,
    pub(crate) rules: FileRules,
    pub(crate) rule_bytes: Option<Vec<u8>>,
    /// Live path spellings and routing; file rules are hashed separately so an
    /// invalid rule can be cleared without changing the repair scope.
    pub(crate) spelling: [u8; 32],
    re_routes: Option<bool>,
    pub(crate) overwrite: Vec<crate::overwrite::OwnedOutput>,
}

impl FileInputs {
    fn project_overwrite(&self, view: &mut FileIndexView) {
        let mut rows: BTreeMap<_, _> = std::mem::take(&mut view.loose)
            .into_iter()
            .map(|row| ((row.target.role as u8, row.target.path.to_ascii_lowercase()), row))
            .collect();
        for file in &self.overwrite {
            let path = &file.entry.path;
            let origin = FileOriginDto::CapturedOutput {
                profile_id: file.entry.profile_id.clone(),
                source: path.clone(),
            };
            let target = Target { role: Role::Data, path: path.clone() };
            let row = rows.entry((Role::Data as u8, path.to_ascii_lowercase())).or_insert(FileIndexRow {
                target: target.clone(),
                candidates: Vec::new(),
                winner: origin.clone(),
                warning_suppressed: false,
            });
            row.target = target;
            row.winner = origin.clone();
            row.candidates.push(origin);
        }
        view.loose = rows.into_values().collect();
    }

    fn routed(mut self, installation: &SelectedInstallation, title: &Title) -> Self {
        self.re_routes = match title.behaviour().tag() {
            "re_engine_invalidation" => Some(uses_rt_paths(
                title.socket_meta().id,
                crate::re_engine::read_appmanifest_acf(installation, title).as_deref(),
            )),
            "re_engine_loose" => Some(false),
            _ => None,
        };
        if let Some(rt_paths) = self.re_routes {
            let mut digest = Sha256::new();
            digest.update(self.spelling);
            digest.update([u8::from(rt_paths)]);
            self.spelling = digest.finalize().into();
        }
        self
    }

    fn resolve(&self, overrides: &[(Target, ModFile)]) -> Result<ResolvedFiles, WireError> {
        let mut resolved = self.rules.resolve(&self.named, &self.inputs)?;
        if let Some(rt_paths) = self.re_routes {
            let retargeted: Vec<_> = resolved
                .entries
                .iter_mut()
                .map(|entry| {
                    if entry.target.root == RootRole::Data
                        && let Some((root, relative)) =
                            loose_route(&entry.target.relative, rt_paths)
                    {
                        entry.target = TargetFile { root, relative };
                        return true;
                    }
                    false
                })
                .collect();
            if retargeted.contains(&true) {
                resolved
                    .merge_retargeted(&self.named.snapshot, &retargeted)
                    .map_err(|_| WireError::new(Code::InvalidPath))?;
                resolved.entries.retain(|entry| {
                    !Role::of(entry.target.root).is_ok_and(|role| {
                        self.rules.matches_blacklist(
                            role,
                            entry.target.relative.as_str(),
                            FileBlacklistKind::Deployment,
                        )
                    })
                });
            }
        }
        let overrides = overrides
            .iter()
            .map(|(target, origin)| {
                let (member, mod_id, source) = origin_fields(origin)?;
                Ok(FileOverride {
                    target: routed_rule_target(self.re_routes, target)?,
                    member,
                    mod_id,
                    source,
                })
            })
            .collect::<Result<Vec<_>, WireError>>()?;
        resolved.apply_overrides(&overrides).map_err(|_| stale())?;
        Ok(resolved)
    }

    fn scope(&self, installation: u64, effective_rules: [u8; 32]) -> FileIndexScope {
        let profile = &self.named.snapshot;
        let revision = profile.revision.to_hex();
        let mut id = Sha256::new();
        id.update(installation.to_le_bytes());
        id.update(profile.id.get().to_le_bytes());
        id.update(revision.as_bytes());
        id.update(self.spelling);
        id.update(effective_rules);
        FileIndexScope {
            installation_id: decimal(installation),
            profile_id: decimal(profile.id.get()),
            revision,
            index_id: hex(&id.finalize()),
        }
    }
}

#[derive(Clone)]
struct ReviewedExport {
    app: PathBuf,
    installation: String,
    profile: String,
    index_id: String,
    revision: String,
    spelling: [u8; 32],
    map: FileMap,
}

/// One client reviews a bounded number of scopes; an export may still name a
/// rule-only predecessor after a new review.
fn export_cache() -> &'static Mutex<VecDeque<ReviewedExport>> {
    static CACHE: OnceLock<Mutex<VecDeque<ReviewedExport>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn cached_export(app: &Path, scope: &FileIndexScope) -> Option<ReviewedExport> {
    export_cache()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .iter()
        .find(|entry| {
            entry.app == app
                && entry.installation == scope.installation_id
                && entry.profile == scope.profile_id
                && entry.index_id == scope.index_id
        })
        .cloned()
}

fn remember_export(entry: ReviewedExport) {
    let mut cache = export_cache()
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    cache.retain(|existing| {
        !(existing.app == entry.app
            && existing.installation == entry.installation
            && existing.profile == entry.profile
            && existing.index_id == entry.index_id)
    });
    cache.push_front(entry);
    cache.truncate(32);
}

impl FileRules {
    fn effective_digest(&self, overrides: &[(Target, ModFile)]) -> Result<[u8; 32], WireError> {
        let mut digest = Sha256::new();
        digest.update(b"marduk-effective-file-rules-v2");
        for (target, origin) in overrides {
            digest.update([0x01]);
            hash_rule_target(&mut digest, target);
            hash_rule_origin(&mut digest, origin)?;
        }
        for origin in &self.exclusions {
            digest.update([0x02]);
            hash_rule_origin(&mut digest, origin)?;
        }
        for (target, kind, matches) in &self.blacklist {
            digest.update([0x03]);
            hash_rule_target(&mut digest, target);
            digest.update([match kind {
                FileBlacklistKind::Deployment => 1,
                FileBlacklistKind::ConflictWarning => 2,
            }]);
            digest.update([match matches {
                FileBlacklistMatch::File => 1,
                FileBlacklistMatch::Folder => 2,
            }]);
        }
        Ok(digest.finalize().into())
    }

    fn matches_blacklist(&self, role: Role, path: &str, kind: FileBlacklistKind) -> bool {
        self.blacklist.iter().any(|(target, rule, matches)| {
            if *rule != kind || target.role != role {
                return false;
            }
            match matches {
                FileBlacklistMatch::File => path.eq_ignore_ascii_case(&target.path),
                FileBlacklistMatch::Folder => {
                    let mut remainder = path;
                    while let Some((parent, _)) = remainder.rsplit_once('/') {
                        if parent.eq_ignore_ascii_case(&target.path) {
                            return true;
                        }
                        remainder = parent;
                    }
                    false
                }
            }
        })
    }

    fn resolve(
        &self,
        named: &NamedProfile,
        inputs: &ResolvedInputs,
    ) -> Result<ResolvedFiles, WireError> {
        let exclusions: Vec<FileExclusion> = self
            .exclusions
            .iter()
            .map(|origin| {
                let (member, mod_id, relative) = origin_fields(origin)?;
                Ok((
                    member,
                    mod_id,
                    TargetFile {
                        root: RootRole::Data,
                        relative,
                    },
                ))
            })
            .collect::<Result<_, WireError>>()?;
        for (target, _, _) in &self.blacklist {
            data_target(target)?;
        }
        resolve_files_with_rules(&named.snapshot, inputs, &[], &exclusions, |target| {
            Role::of(target.root).is_ok_and(|role| {
                self.matches_blacklist(
                    role,
                    target.relative.as_str(),
                    FileBlacklistKind::Deployment,
                )
            })
        })
        .map_err(|error| match error {
            FileResolutionError::Resolve(
                ResolveError::AliasedEntries { .. } | ResolveError::ConflictingTargetShape { .. },
            ) => WireError::new(Code::InvalidPath),
            _ => stale(),
        })
    }
}

impl Workspace {
    fn local_file_inputs(&self, profile: ProfileId) -> Result<FileInputs, WireError> {
        if let Some(error) = &self.file_edit_error {
            return Err(error.clone());
        }
        let (named, mut inputs, rule_bytes) =
            self.catalog.file_inputs(profile).map_err(import_error)?;
        if !self.proof.target_root_overrides.is_empty() {
            for (mod_id, files) in &mut inputs.manifests {
                for file in files {
                    if let Some(&root) = self
                        .proof
                        .target_root_overrides
                        .get(&(mod_id.get(), file.relative.as_str().to_owned()))
                    {
                        file.root = root;
                    }
                }
            }
        }
        let rules = rule_bytes
            .as_deref()
            .map(serde_json::from_slice)
            .transpose()
            .map_err(|_| WireError::with_message(Code::InvalidProfileFile, FILE_RULES_FILE))?
            .unwrap_or_default();
        let spelling = marduk_storage::library::inventory_seal(&inputs);
        Ok(FileInputs {
            named,
            inputs,
            rules,
            rule_bytes,
            spelling,
            re_routes: None,
            overwrite: Vec::new(),
        })
    }

    /// All readers of the effective loose tree consume this resolution.
    pub(crate) fn resolve_profile_files(
        &self,
        profile: ProfileId,
    ) -> Result<(NamedProfile, ResolvedInputs, ResolvedFiles), WireError> {
        let files = self.local_file_inputs(profile)?;
        let resolved = files.resolve(&files.rules.overrides)?;
        Ok((files.named, files.inputs, resolved))
    }

    pub(crate) fn resolve_routed_profile_files(
        &self,
        profile: ProfileId,
        installation: &SelectedInstallation,
        title: &Title,
    ) -> Result<(NamedProfile, ResolvedInputs, ResolvedFiles), WireError> {
        let files = self.local_file_inputs(profile)?.routed(installation, title);
        let resolved = files.resolve(&files.rules.overrides)?;
        Ok((files.named, files.inputs, resolved))
    }

    pub(crate) fn scoped_inputs(
        &mut self,
        installation: u64,
        profile: u64,
    ) -> Result<FileInputs, WireError> {
        if self
            .catalog
            .profile_installation_id(profile)
            .map_err(import_error)?
            != installation
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let selected = self.installation(installation)?;
        let title = self.game(&selected.game_key)?;
        let mut inputs = self.local_file_inputs(ProfileId::new(profile))?.routed(&selected, title);
        inputs.overwrite = self.current_overwrite(installation, profile, title)?;
        if !inputs.overwrite.is_empty() {
            let mut seal = Sha256::new();
            seal.update(inputs.spelling);
            for file in &inputs.overwrite {
                seal.update(file.entry.launch_id.as_bytes());
                seal.update([0]);
                seal.update(file.entry.path.as_bytes());
                seal.update([0]);
                seal.update(file.capture.sha256);
            }
            inputs.spelling = seal.finalize().into();
        }
        Ok(inputs)
    }

    pub(crate) fn ensure_sources_idle(&mut self, edits: &[FileEdit]) -> Result<(), WireError> {
        for edit in edits {
            if let Some(mod_id) = edit.mod_id {
                if self
                    .journal
                    .source_in_use(mod_id, edit.source.as_str())
                    .map_err(|_| WireError::new(Code::Io))?
                {
                    return Err(WireError::new(Code::ProfileInUse));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn file_index(
        &mut self,
        args: FileIndexRequest,
    ) -> Result<FileIndexView, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let inputs = self.scoped_inputs(installation, parse_id(&args.profile_id)?)?;
        let (valid, invalid_rules) = classify_overrides(&inputs)?;
        let effective = inputs.rules.effective_digest(&valid)?;
        let scope = inputs.scope(installation, effective);
        let resolved = inputs.resolve(&valid)?;
        let mut view = file_index_view(scope.clone(), &resolved, &[], &[])?;
        if !inputs.overwrite.is_empty() {
            inputs.project_overwrite(&mut view);
        }
        view.invalid_rules = invalid_rules;
        for row in &mut view.loose {
            row.warning_suppressed = inputs.rules.matches_blacklist(
                row.target.role,
                &row.target.path,
                FileBlacklistKind::ConflictWarning,
            );
        }
        // The index review itself is the reviewed inventory a later preview
        // anchors to, so a source removed before the first preview still finds
        // its reviewed manifests.
        self.preview_generations
            .remember(&scope.index_id, inputs.clone());
        remember_export(ReviewedExport {
            app: self.app_data.clone(),
            installation: scope.installation_id.clone(),
            profile: scope.profile_id.clone(),
            index_id: scope.index_id.clone(),
            revision: scope.revision.clone(),
            spelling: inputs.spelling,
            map: FileMap {
                revision: scope.revision,
                files: view
                    .loose
                    .iter()
                    .map(|row| FileMapRow {
                        target: row.target.clone(),
                        winner: row.winner.clone(),
                    })
                    .collect(),
            },
        });
        Ok(view)
    }

    pub(crate) fn file_map_export(
        &mut self,
        args: FileMapExportRequest,
    ) -> Result<FileMapExport, WireError> {
        let installation = parse_id(&args.scope.installation_id)?;
        let profile = parse_id(&args.scope.profile_id)?;
        let inputs = self.scoped_inputs(installation, profile)?;
        if inputs.named.snapshot.revision.to_hex() != args.scope.revision {
            return Err(stale());
        }
        let (valid, invalid) = classify_overrides(&inputs)?;
        if !invalid.is_empty() {
            return Err(stale());
        }
        let map = match cached_export(&self.app_data, &args.scope) {
            Some(reviewed) => {
                if reviewed.revision != args.scope.revision || reviewed.spelling != inputs.spelling
                {
                    return Err(stale());
                }
                reviewed.map
            }
            None => {
                let effective = inputs.rules.effective_digest(&valid)?;
                if inputs.scope(installation, effective) != args.scope {
                    return Err(stale());
                }
                let resolved = inputs.resolve(&valid)?;
                let mut view = file_index_view(args.scope.clone(), &resolved, &[], &[])?;
                if !inputs.overwrite.is_empty() {
                    inputs.project_overwrite(&mut view);
                }
                FileMap {
                    revision: args.scope.revision,
                    files: view.loose
                        .into_iter()
                        .map(|row| FileMapRow { target: row.target, winner: row.winner })
                        .collect(),
                }
            }
        };
        let bytes = serde_json::to_vec_pretty(&map).map_err(|_| WireError::new(Code::Io))?;
        let directory = match args.output_dir {
            Some(directory) => self.explicit_export_directory(directory)?,
            None => self
                .catalog
                .profile_export_directory(profile)
                .map_err(import_error)?,
        };
        let path =
            marduk_storage::library::publish_file_map(&directory, &bytes).map_err(import_error)?;
        Ok(FileMapExport {
            path: path.display().to_string(),
        })
    }

    fn explicit_export_directory(&mut self, directory: String) -> Result<PathBuf, WireError> {
        let requested = PathBuf::from(directory);
        let dest = requested
            .canonicalize()
            .map_err(|_| WireError::new(Code::InvalidPath))?;
        let app = self
            .app_data
            .canonicalize()
            .map_err(|_| WireError::new(Code::InvalidPath))?;
        let installations = self.journal.installations().map_err(crate::deploy_error)?;
        if dest.starts_with(app)
            || installations.iter().any(|installation| {
                installation
                    .locator
                    .canonicalize()
                    .is_ok_and(|root| dest.starts_with(root))
            })
        {
            return Err(WireError::new(Code::InvalidPath));
        }
        Ok(requested)
    }

    pub(crate) fn file_mutation_preview(
        &mut self,
        args: FileMutationPreviewRequest,
    ) -> Result<FileMutationPreview, WireError> {
        let installation = parse_id(&args.scope.installation_id)?;
        let profile = parse_id(&args.scope.profile_id)?;
        let inputs = self.scoped_inputs(installation, profile)?;
        let (valid, invalid) = classify_overrides(&inputs)?;
        let current = inputs.scope(installation, inputs.rules.effective_digest(&valid)?);
        if current != args.scope {
            return Err(stale());
        }
        let edits = review_edits(inputs, &args.changes, invalid)?;
        self.ensure_sources_idle(&edits)?;
        let bindings = self
            .catalog
            .review_file_edits(profile, &edits)
            .map_err(import_error)?;
        let id = decimal(self.plans.next_id());
        self.file_plan = Some(FileEditPlan {
            id: id.clone(),
            scope: args.scope.clone(),
            edits,
            bindings,
        });
        Ok(FileMutationPreview {
            scope: args.scope,
            plan_id: id,
            changes: args.changes,
        })
    }

    pub(crate) fn file_mutation_apply(
        &mut self,
        args: FileMutationApplyRequest,
        mut progress: impl FnMut(StepEvent),
    ) -> Result<FileMutationApplied, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let plan = self
            .file_plan
            .as_ref()
            .filter(|plan| {
                plan.id == args.plan_id && plan.scope.installation_id == decimal(installation)
            })
            .ok_or_else(stale)?;
        let scope = plan.scope.clone();
        let profile = parse_id(&scope.profile_id)?;
        let guard = self.catalog.lock().map_err(import_error)?;
        self.journal
            .recover_file_edits(&mut self.catalog, &guard)
            .map_err(import_error)?;
        let inputs = self.scoped_inputs(installation, profile)?;
        if current_scope(&inputs, installation)? != scope {
            return Err(stale());
        }
        let plan = self.file_plan.take().ok_or_else(stale)?;
        self.ensure_sources_idle(&plan.edits)?;
        let result = self.journal.apply_file_edits(
            &mut self.catalog,
            &guard,
            profile,
            &plan.edits,
            &plan.bindings,
            |id, completed, total| {
                if let Ok(operation) = OperationId::try_from_u64(id) {
                    progress(StepEvent {
                        operation,
                        phase: Phase::Applying,
                        completed,
                        total,
                    });
                }
            },
        );
        if let Err(error) = result {
            self.file_edit_error = self
                .journal
                .recover_file_edits(&mut self.catalog, &guard)
                .err()
                .map(import_error);
            return Err(import_error(error));
        }
        // The reviewed scope is the accepted result; a refresh failure after a
        // durable commit must not turn the edit into a reported failure.
        Ok(FileMutationApplied { scope: plan.scope })
    }
}

fn review_edits(
    mut inputs: FileInputs,
    changes: &[FileMutation],
    mut previously_invalid: Vec<InvalidFileRule>,
) -> Result<Vec<FileEdit>, WireError> {
    if changes.is_empty() {
        return Err(WireError::new(Code::InvalidRequest));
    }
    // Validate explicit origins against the actual enabled member and manifest;
    // an existing exclusion must not prevent clearing that exclusion.
    let mut seen = BTreeSet::new();
    let mut edits = Vec::new();
    let mut rules_changed = false;
    let mut selected = BTreeSet::new();
    for change in changes {
        match change {
            FileMutation::Replace {
                origin,
                expected_sha256,
                replacement,
            } => {
                let (mod_id, source) = checked_origin(&inputs, origin)?;
                if !seen.insert((mod_id.get(), source.as_str().to_owned())) {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                edits.push(FileEdit {
                    mod_id: Some(mod_id.get()),
                    source,
                    original_sha: Some(parse_sha256(expected_sha256)?),
                    replacement: replacement.clone(),
                });
            }
            FileMutation::SetExclusion { origin, excluded } => {
                checked_origin(&inputs, origin)?;
                inputs.rules.exclusions.retain(|file| file != origin);
                if *excluded {
                    inputs.rules.exclusions.push(origin.clone());
                }
                rules_changed = true;
            }
            FileMutation::SetOverride { target, origin } => {
                let route = routed_rule_target(inputs.re_routes, target)?;
                let re_routes = inputs.re_routes;
                inputs.rules.overrides.retain(|(entry, _)| {
                    !routed_rule_target(re_routes, entry).is_ok_and(|entry| {
                        entry.root == route.root
                            && entry
                                .relative
                                .as_str()
                                .eq_ignore_ascii_case(route.relative.as_str())
                    })
                });
                if let Some(origin) = origin {
                    if route.root == RootRole::Data && inputs.overwrite.iter().any(|file|
                        file.entry.path.eq_ignore_ascii_case(route.relative.as_str())
                    ) {
                        return Err(WireError::with_message(
                            Code::TargetCollision, "Move or delete the Overwrite file before choosing another winner.",
                        ));
                    }
                    checked_origin(&inputs, origin)?;
                    selected.insert(target.path.to_ascii_lowercase());
                    inputs
                        .rules
                        .overrides
                        .push((target.clone(), origin.clone()));
                }
                rules_changed = true;
            }
            FileMutation::SetBlacklist {
                target,
                rule,
                matches,
                enabled,
            } => {
                data_target(target)?;
                inputs.rules.blacklist.retain(|(entry, existing, kind)| {
                    !(same_target(entry, target) && existing == rule && kind == matches)
                });
                if *enabled {
                    inputs
                        .rules
                        .blacklist
                        .push((target.clone(), *rule, *matches));
                }
                rules_changed = true;
            }
        }
    }
    if rules_changed {
        let (_, invalid) = classify_overrides(&inputs)?;
        for rule in invalid {
            if selected.contains(&rule.target.path.to_ascii_lowercase()) {
                return Err(stale());
            }
            let index = previously_invalid
                .iter()
                .position(|previous| *previous == rule)
                .ok_or_else(stale)?;
            previously_invalid.swap_remove(index);
        }
        edits.push(FileEdit {
            mod_id: None,
            source: relative(FILE_RULES_FILE)?,
            original_sha: inputs
                .rule_bytes
                .as_deref()
                .map(|bytes| Sha256::digest(bytes).into()),
            replacement: serde_json::to_vec(&inputs.rules).map_err(|_| WireError::new(Code::Io))?,
        });
    }
    Ok(edits)
}

fn classify_overrides(
    inputs: &FileInputs,
) -> Result<(Vec<(Target, ModFile)>, Vec<InvalidFileRule>), WireError> {
    let eligible = inputs.resolve(&[])?;
    let mut targets = BTreeSet::new();
    let mut valid = Vec::new();
    let mut invalid = Vec::new();
    for (target, origin) in &inputs.rules.overrides {
        if let Ok(destination) = routed_rule_target(inputs.re_routes, target)
            && override_is_eligible(inputs, &eligible, &destination, origin)
            && targets.insert((
                destination.root.as_str(),
                destination.relative.as_str().to_ascii_lowercase(),
            ))
        {
            valid.push((target.clone(), origin.clone()));
        } else {
            invalid.push(InvalidFileRule {
                target: target.clone(),
                origin: origin.clone(),
            });
        }
    }
    Ok((valid, invalid))
}

pub(crate) fn current_scope(
    inputs: &FileInputs,
    installation: u64,
) -> Result<FileIndexScope, WireError> {
    let (valid, _) = classify_overrides(inputs)?;
    let effective = inputs.rules.effective_digest(&valid)?;
    Ok(inputs.scope(installation, effective))
}

fn hash_rule_target(digest: &mut Sha256, target: &Target) {
    let role = match target.role {
        Role::Data => 1u8,
        Role::PluginSettings => 2,
        Role::GameIni => 3,
        Role::GameRoot => 4,
        Role::UserData => 5,
    };
    digest.update([role]);
    hash_rule_path(digest, &target.path);
}

fn hash_rule_origin(digest: &mut Sha256, origin: &ModFile) -> Result<(), WireError> {
    let (member, mod_id, source) = origin_fields(origin)?;
    digest.update(member.get().to_le_bytes());
    digest.update(mod_id.get().to_le_bytes());
    hash_rule_path(digest, source.as_str());
    Ok(())
}

fn hash_rule_path(digest: &mut Sha256, path: &str) {
    digest.update((path.len() as u64).to_le_bytes());
    digest.update(path.as_bytes());
}

fn override_is_eligible(
    inputs: &FileInputs,
    eligible: &ResolvedFiles,
    target: &TargetFile,
    origin: &ModFile,
) -> bool {
    let Ok((member, mod_id, source)) = origin_fields(origin) else {
        return false;
    };
    checked_origin(inputs, origin).is_ok()
        && eligible.entries.iter().any(|entry| {
            entry.target.root == target.root
                && entry
                    .target
                    .relative
                    .as_str()
                    .eq_ignore_ascii_case(target.relative.as_str())
                && entry.candidates.iter().any(|candidate| {
                    candidate.member == member
                        && candidate.mod_id == mod_id
                        && candidate.input.relative == source
                })
        })
}

/// True only when the exact reviewed loose file vanished from the live
/// inventory: removing that one manifest row from the reviewed inputs must
/// leave exactly the live manifests. An added, removed or renamed path anywhere
/// else is a different inventory and stays stale.
pub(crate) fn reviewed_origin_absent(
    reviewed: &FileInputs,
    current: &FileInputs,
    origin: &ModFile,
) -> Result<bool, WireError> {
    let (member, mod_id, path) = origin_fields(origin)?;
    let enabled = reviewed
        .named
        .snapshot
        .members
        .iter()
        .any(|entry| entry.enabled && entry.id == member && entry.mod_id == mod_id);
    if !enabled {
        return Ok(false);
    }
    let Some(reviewed_files) = reviewed.inputs.manifests.get(&mod_id) else {
        return Ok(false);
    };
    if !reviewed_files
        .iter()
        .any(|file| file.root == RootRole::Data && file.relative == path)
    {
        return Ok(false);
    }
    let mut expected = reviewed.inputs.manifests.clone();
    expected
        .get_mut(&mod_id)
        .expect("the reviewed mod has a manifest")
        .retain(|file| !(file.root == RootRole::Data && file.relative == path));
    let live = &current.inputs.manifests;
    if expected.len() != live.len() {
        return Ok(false);
    }
    for (reviewed_mod, reviewed_files) in &expected {
        let Some(live_files) = live.get(reviewed_mod) else {
            return Ok(false);
        };
        if reviewed_files.len() != live_files.len()
            || reviewed_files
                .iter()
                .zip(live_files)
                .any(|(reviewed, live)| {
                    reviewed.root != live.root || reviewed.relative != live.relative
                })
        {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn checked_origin(
    inputs: &FileInputs,
    origin: &ModFile,
) -> Result<(ModId, RelativePath), WireError> {
    let (member, mod_id, path) = origin_fields(origin)?;
    if !inputs
        .named
        .snapshot
        .members
        .iter()
        .any(|entry| entry.enabled && entry.id == member && entry.mod_id == mod_id)
        || !inputs
            .inputs
            .manifests
            .get(&mod_id)
            .is_some_and(|manifest| {
                manifest
                    .iter()
                    .any(|file| file.root == RootRole::Data && file.relative == path)
            })
    {
        return Err(stale());
    }
    Ok((mod_id, path))
}

pub(crate) fn origin_fields(
    origin: &ModFile,
) -> Result<(MemberId, ModId, RelativePath), WireError> {
    let member = parse_id(&origin.member_id)?;
    let mod_id = parse_id(&origin.mod_id)?;
    if decimal(member) != origin.member_id || decimal(mod_id) != origin.mod_id {
        return Err(WireError::new(Code::InvalidRequest));
    }
    Ok((
        MemberId::new(member),
        ModId::new(mod_id),
        relative(&origin.source)?,
    ))
}

fn same_target(left: &Target, right: &Target) -> bool {
    left.role == right.role && left.path.eq_ignore_ascii_case(&right.path)
}

fn routed_rule_target(rt_paths: Option<bool>, target: &Target) -> Result<TargetFile, WireError> {
    let file = data_target(target)?;
    // Older rules may name the pre-route target; use the same key as new rules.
    Ok(rt_paths
        .and_then(|rt| loose_route(&file.relative, rt))
        .map_or(file, |(root, relative)| TargetFile { root, relative }))
}

pub(crate) fn data_target(target: &Target) -> Result<TargetFile, WireError> {
    if target.role != Role::Data {
        return Err(WireError::new(Code::UnsupportedTarget));
    }
    Ok(TargetFile {
        root: RootRole::Data,
        relative: relative(&target.path)?,
    })
}

fn relative(path: &str) -> Result<RelativePath, WireError> {
    RelativePath::parse(path).map_err(|_| WireError::new(Code::InvalidPath))
}

pub(crate) fn parse_sha256(value: &str) -> Result<[u8; 32], WireError> {
    let invalid = || WireError::new(Code::InvalidRequest);
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
    }
    Ok(out)
}

pub(crate) fn stale() -> WireError {
    WireError::new(Code::StalePlan)
}
