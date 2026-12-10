//! Live, profile-owned Data output and reviewed file management.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

use marduk_core::{
    deployment::SettingsPayload,
    ids::{ProfileId, ProfileRevision},
    recovery::Journal,
    resolve::ResolvedFiles,
    root_identity::{DataRoot, RootIdentity},
    targets::{portable_name_conflict, RelativePath, RootRole, TargetFile},
};
use marduk_games::Title;
use marduk_platform::effects;
use marduk_storage::{
    library::{ModlistEdit, ProfileRowKind, ProfileViewRecord},
    operation_journal::{validate_save_plan, SaveChangeKind, SaveOutcomeStatus, SavePlanStep},
    private_views::CaptureOutput,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    decimal, deploy_error, edit_error, hex, import_error, join_relative,
    outputs::{approved_name, ensure_parent, identity_token},
    parse_id, parse_revision,
    saves::save_error,
    Code, OutputEntry, OutputPromoteTarget, Role, SaveCleanupStatus, WireError, Workspace,
};

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverwriteListRequest {
    pub installation_id: String,
    pub profile_id: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OverwriteView {
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub at: String,
    pub files: Vec<OutputEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum OverwriteAction {
    Move { target: OutputPromoteTarget },
    Delete,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverwritePreviewRequest {
    pub installation_id: String,
    pub profile_id: String,
    pub at: String,
    pub files: Vec<OutputEntry>,
    pub action: OverwriteAction,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OverwritePreview {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub plan_id: String,
    pub files: Vec<OutputEntry>,
    pub action: OverwriteAction,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverwriteApplyRequest {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OverwriteEntryOutcome {
    pub path: String,
    pub status: SaveCleanupStatus,
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OverwriteApplied {
    pub member_id: Option<String>,
    pub entries: Vec<OverwriteEntryOutcome>,
}

pub(crate) struct OverwritePlan {
    id: u64,
    installation: u64,
    profile: u64,
    at: ProfileRevision,
    files: Vec<OutputEntry>,
    action: OverwriteAction,
    destination: Option<Vec<MoveDestination>>,
}

#[derive(PartialEq, Eq)]
struct MoveDestination {
    path: PathBuf,
    existing_parent: RootIdentity,
}

#[derive(Clone)]
pub(crate) struct OwnedOutput {
    pub(crate) source: PathBuf,
    pub(crate) capture: CaptureOutput,
    pub(crate) entry: OutputEntry,
}

impl OwnedOutput {
    pub(crate) fn target(&self) -> Result<TargetFile, WireError> {
        Ok(TargetFile {
            root: RootRole::Data,
            relative: RelativePath::parse(&self.capture.path).map_err(|_| invalid_path())?,
        })
    }
}

pub(crate) fn apply_priority(
    files: &[OwnedOutput],
    resolved: &mut ResolvedFiles,
    generated: &[marduk_games::behaviour::FileWrite],
) -> Result<(), WireError> {
    let keys: BTreeSet<_> = files
        .iter()
        .map(|file| file.entry.path.to_ascii_lowercase())
        .collect();
    for write in generated {
        if write.root == RootRole::Data && keys.contains(&write.path.as_str().to_ascii_lowercase())
        {
            return Err(WireError::with_message(
                Code::TargetCollision,
                write.path.as_str(),
            ));
        }
    }
    resolved.entries.retain(|entry| {
        entry.target.root != RootRole::Data
            || !keys.contains(&entry.target.relative.as_str().to_ascii_lowercase())
    });
    Ok(())
}

/// Physical generated-file plans retain the reviewed bytes in the journal.
/// Bound that representation before reading payloads into memory.
pub(crate) fn deployment_writes(
    files: &[OwnedOutput],
) -> Result<Vec<(TargetFile, SettingsPayload)>, WireError> {
    const MAX_BYTES: u64 = 128 * 1024 * 1024;
    let total = files
        .iter()
        .try_fold(0u64, |len, file| len.checked_add(file.capture.len));
    if total.is_none_or(|len| len > MAX_BYTES) {
        return Err(WireError::with_message(Code::LimitExceeded,
            "Physical deployment can review up to 128 MiB directly from Overwrite. Move larger output into a mod.",
        ));
    }
    files
        .iter()
        .map(|file| {
            let mut bytes = Vec::new();
            fs::File::open(&file.source)
                .map_err(|_| stale())?
                .take(file.capture.len + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| WireError::new(Code::Io))?;
            if bytes.len() as u64 != file.capture.len
                || <[u8; 32]>::from(Sha256::digest(&bytes)) != file.capture.sha256
            {
                return Err(stale());
            }
            Ok((
                file.target()?,
                SettingsPayload {
                    bytes,
                    len: file.capture.len,
                    sha256: file.capture.sha256,
                },
            ))
        })
        .collect()
}

impl Workspace {
    pub(crate) fn current_overwrite(
        &self,
        installation: u64,
        profile: u64,
        title: &Title,
    ) -> Result<Vec<OwnedOutput>, WireError> {
        let root = self
            .app_data
            .join("profiles")
            .join(decimal(profile))
            .join("output");
        let base = match title.layout().data {
            DataRoot::Install => root.clone(),
            DataRoot::Child(name) => root.join(name),
            DataRoot::Alternatives(_) => return Ok(Vec::new()),
        };
        let mut files = Vec::new();
        for (launch, capture) in self
            .views
            .profile_data_captures(installation, profile)
            .map_err(deploy_error)?
        {
            let source = join_relative(&base, &capture.path)?;
            let parent = source.parent().ok_or_else(invalid_path)?;
            if !verified_parents(&self.app_data, parent)? {
                continue;
            }
            match fs::symlink_metadata(&source) {
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(_) => return Err(WireError::new(Code::Io)),
                Ok(_) => {}
            }
            let live = effects::fingerprint_path(&source).map_err(|_| stale())?;
            if live.identity != capture.identity
                || live.len != capture.len
                || live.sha256 != capture.sha256
            {
                return Err(WireError::with_message(
                    Code::StalePlan,
                    format!(
                        "Overwrite file changed outside its capture: {}",
                        capture.path
                    ),
                ));
            }
            let entry = OutputEntry {
                launch_id: decimal(launch),
                profile_id: decimal(profile),
                role: Role::Data,
                path: capture.path.clone(),
                identity: identity_token(&capture.identity),
                sha256: hex(&capture.sha256),
                len: capture.len,
            };
            files.push(OwnedOutput {
                source,
                capture,
                entry,
            });
        }
        if let Err((_, second)) = portable_name_conflict(
            files
                .iter()
                .enumerate()
                .map(|(index, file)| (index, file.entry.path.as_str(), false)),
        ) {
            return Err(WireError::with_message(
                Code::TargetCollision,
                files[second].entry.path.clone(),
            ));
        }
        Ok(files)
    }

    pub(crate) fn overwrite_list(
        &mut self,
        args: OverwriteListRequest,
    ) -> Result<OverwriteView, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let profile = parse_id(&args.profile_id)?;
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
        let at = self
            .catalog
            .profile_token(ProfileId::new(profile))
            .map_err(import_error)?;
        let owned = self.current_overwrite(installation, profile, title)?;
        Ok(OverwriteView {
            at: at.to_hex(),
            files: owned.into_iter().map(|file| file.entry).collect(),
        })
    }

    pub(crate) fn overwrite_change_preview(
        &mut self,
        args: OverwritePreviewRequest,
    ) -> Result<OverwritePreview, WireError> {
        self.overwrite_plan = None;
        let installation = parse_id(&args.installation_id)?;
        let profile = parse_id(&args.profile_id)?;
        let at = parse_revision(&args.at)?;
        let (title, view) = self.overwrite_change_scope(installation, profile, at)?;
        let files = self.reviewed_overwrite_files(installation, profile, title, &args.files)?;
        let (action, destination) = match args.action {
            OverwriteAction::Move {
                target: OutputPromoteTarget::New { name },
            } => {
                let name = approved_name(&name)?;
                if name.eq_ignore_ascii_case("Overwrite")
                    || view
                        .rows
                        .iter()
                        .any(|row| row.name.eq_ignore_ascii_case(&name))
                {
                    return Err(WireError::new(Code::TargetCollision));
                }
                (
                    OverwriteAction::Move {
                        target: OutputPromoteTarget::New { name },
                    },
                    None,
                )
            }
            action @ OverwriteAction::Move { .. } => {
                let (_, root) = self.overwrite_existing_target(profile, &view, &action)?;
                let paths = destination_paths(&root, &files)?;
                (action, Some(paths))
            }
            OverwriteAction::Delete => (OverwriteAction::Delete, None),
        };
        let plan_id = self.plans.next_id();
        let preview = OverwritePreview {
            plan_id: decimal(plan_id),
            files: args.files.clone(),
            action: action.clone(),
        };
        self.overwrite_plan = Some(OverwritePlan {
            id: plan_id,
            installation,
            profile,
            at,
            files: args.files,
            action,
            destination,
        });
        Ok(preview)
    }

    pub(crate) fn overwrite_change_apply(
        &mut self,
        args: OverwriteApplyRequest,
    ) -> Result<OverwriteApplied, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let id = parse_id(&args.plan_id)?;
        let plan = self.overwrite_plan.take().ok_or_else(stale)?;
        if plan.installation != installation || plan.id != id {
            self.overwrite_plan = Some(plan);
            return Err(stale());
        }
        let (title, view) = self.overwrite_change_scope(installation, plan.profile, plan.at)?;
        let files =
            self.reviewed_overwrite_files(installation, plan.profile, title, &plan.files)?;
        let mut steps = files
            .iter()
            .map(source_step)
            .collect::<Result<Vec<_>, _>>()?;
        validate_save_plan(&steps).map_err(save_error)?;
        let member = match &plan.action {
            OverwriteAction::Delete => None,
            OverwriteAction::Move {
                target: OutputPromoteTarget::New { name },
            } => {
                let updated = self
                    .catalog
                    .edit_modlist(
                        plan.profile,
                        &view.modlist_at,
                        ModlistEdit::CreateDisabled { name: name.clone() },
                    )
                    .map_err(edit_error)?;
                let row = updated
                    .rows
                    .last()
                    .ok_or_else(|| WireError::new(Code::Storage))?;
                let mod_id = row.mod_id.ok_or_else(|| WireError::new(Code::Storage))?;
                Some((
                    row.member_id,
                    self.catalog.mod_path_for(mod_id).map_err(import_error)?,
                ))
            }
            action => Some(self.overwrite_existing_target(plan.profile, &view, action)?),
        };
        let result = (|| {
            if let Some((_, root)) = &member {
                let paths = destination_paths(root, &files)?;
                if plan
                    .destination
                    .as_ref()
                    .is_some_and(|reviewed| *reviewed != paths)
                {
                    return Err(stale());
                }
                for (step, MoveDestination { path, .. }) in steps.iter_mut().zip(paths) {
                    let parent = path.parent().ok_or_else(invalid_path)?;
                    ensure_parent(root, parent)?;
                    step.kind = SaveChangeKind::Move;
                    step.destination_directory = Some(parent.to_path_buf());
                    step.destination_parent_identity =
                        Some(effects::directory_identity(parent).map_err(|_| invalid_path())?);
                    step.destination_leaf = Some(leaf(&path)?);
                }
            }
            validate_save_plan(&steps).map_err(save_error)?;
            let batch = self
                .journal
                .create_save_batch(installation, plan.profile, &steps)
                .map_err(save_error)?;
            self.journal
                .apply_save_batch(batch, &steps, None)
                .map_err(save_error)
        })();
        let (outcomes, _) = result.map_err(|error| {
            if let OverwriteAction::Move { target: OutputPromoteTarget::New { name } } = &plan.action {
                return WireError::with_message(error.code, format!(
                    "Created disabled mod {name:?}, but the move did not finish. Review both locations before retrying."
                ));
            }
            error
        })?;
        Ok(OverwriteApplied {
            member_id: member.map(|(id, _)| decimal(id)),
            entries: plan
                .files
                .into_iter()
                .zip(outcomes)
                .map(|(entry, outcome)| OverwriteEntryOutcome {
                    path: entry.path,
                    status: match outcome.status {
                        SaveOutcomeStatus::Applied => SaveCleanupStatus::Applied,
                        SaveOutcomeStatus::CleanupPending => SaveCleanupStatus::CleanupPending,
                    },
                })
                .collect(),
        })
    }

    fn overwrite_change_scope(
        &mut self,
        installation: u64,
        profile: u64,
        at: ProfileRevision,
    ) -> Result<(&'static Title, ProfileViewRecord), WireError> {
        if let Some(error) = &self.save_recovery_error {
            return Err(error.clone());
        }
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .filter(|selected| selected.id == installation)
            .ok_or_else(stale)?;
        if self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?
            != Some(profile)
            || self
                .catalog
                .profile_token(ProfileId::new(profile))
                .map_err(import_error)?
                != at
        {
            return Err(stale());
        }
        let view = self.catalog.profile_view(profile).map_err(import_error)?;
        if view.header.locked {
            return Err(WireError::new(Code::ProfileLocked));
        }
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.active.is_some() || state.pending.is_some() {
            return Err(WireError::new(Code::Busy));
        }
        if self
            .views
            .has_active_profile_view(installation, profile)
            .map_err(deploy_error)?
        {
            return Err(WireError::with_message(
                Code::Busy,
                "Finish the profile’s managed launch before changing Overwrite.",
            ));
        }
        Ok((self.game(&selected.game_key)?, view))
    }

    fn reviewed_overwrite_files(
        &self,
        installation: u64,
        profile: u64,
        title: &Title,
        request: &[OutputEntry],
    ) -> Result<Vec<OwnedOutput>, WireError> {
        if request.is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let mut available: BTreeMap<_, _> = self
            .current_overwrite(installation, profile, title)?
            .into_iter()
            .map(|file| (file.entry.path.clone(), file))
            .collect();
        request
            .iter()
            .map(|entry| {
                available
                    .remove(&entry.path)
                    .filter(|file| &file.entry == entry)
                    .ok_or_else(stale)
            })
            .collect()
    }

    fn overwrite_existing_target(
        &self,
        profile: u64,
        view: &ProfileViewRecord,
        action: &OverwriteAction,
    ) -> Result<(u64, PathBuf), WireError> {
        let OverwriteAction::Move {
            target: OutputPromoteTarget::Existing { member_id },
        } = action
        else {
            return Err(WireError::new(Code::InvalidRequest));
        };
        let member_id = parse_id(member_id)?;
        let mod_id = view
            .rows
            .iter()
            .find(|row| row.member_id == member_id && row.kind == ProfileRowKind::Mod)
            .and_then(|row| row.mod_id)
            .ok_or_else(|| WireError::new(Code::MemberNotFound))?;
        if self
            .catalog
            .mod_shared_with_other_profile(profile, mod_id)
            .map_err(import_error)?
        {
            return Err(WireError::with_message(
                Code::ProfileInUse,
                "The destination is shared with another profile.",
            ));
        }
        Ok((
            member_id,
            self.catalog.mod_path_for(mod_id).map_err(import_error)?,
        ))
    }
}

fn verified_parents(base: &Path, parent: &Path) -> Result<bool, WireError> {
    let relative = parent.strip_prefix(base).map_err(|_| invalid_path())?;
    let mut path = base.to_path_buf();
    for component in relative.components() {
        path.push(component);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
            _ => {}
        }
        effects::directory_identity(&path).map_err(|_| invalid_path())?;
    }
    Ok(true)
}

fn source_step(file: &OwnedOutput) -> Result<SavePlanStep, WireError> {
    let parent = file.source.parent().ok_or_else(invalid_path)?;
    Ok(SavePlanStep {
        kind: SaveChangeKind::Remove,
        source_directory: parent.to_path_buf(),
        source_parent_identity: effects::directory_identity(parent).map_err(|_| stale())?,
        source_leaf: leaf(&file.source)?,
        source_identity: RootIdentity::from_adapter_evidence(file.capture.identity.clone()),
        source_sha256: file.capture.sha256,
        destination_directory: None,
        destination_parent_identity: None,
        destination_leaf: None,
    })
}

fn destination_paths(
    root: &Path,
    files: &[OwnedOutput],
) -> Result<Vec<MoveDestination>, WireError> {
    files
        .iter()
        .map(|file| {
            let path = join_relative(root, &file.entry.path)?;
            let relative = path.strip_prefix(root).map_err(|_| invalid_path())?;
            let mut destination = root.to_path_buf();
            let mut existing_parent =
                effects::directory_identity(root).map_err(|_| invalid_path())?;
            let mut components = relative.iter().peekable();
            while let Some(name) = components.next() {
                match fs::read_dir(&destination) {
                    Ok(entries) => {
                        let mut matches = entries.filter_map(|entry| match entry {
                            Ok(entry) if entry.file_name().eq_ignore_ascii_case(name) => {
                                Some(Ok(entry))
                            }
                            Ok(_) => None,
                            Err(error) => Some(Err(error)),
                        });
                        if let Some(entry) = matches.next() {
                            let entry = entry.map_err(|_| WireError::new(Code::Io))?;
                            if components.peek().is_none() || matches.next().is_some() {
                                return Err(WireError::with_message(
                                    Code::TargetCollision,
                                    file.entry.path.clone(),
                                ));
                            }
                            destination = entry.path();
                            existing_parent = effects::directory_identity(&destination)
                                .map_err(|_| invalid_path())?;
                            continue;
                        }
                    }
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(_) => return Err(WireError::new(Code::Io)),
                }
                destination.push(name);
            }
            Ok(MoveDestination {
                path: destination,
                existing_parent,
            })
        })
        .collect()
}

fn leaf(path: &Path) -> Result<String, WireError> {
    path.file_name()
        .and_then(|leaf| leaf.to_str())
        .map(str::to_owned)
        .ok_or_else(invalid_path)
}

fn stale() -> WireError {
    WireError::new(Code::StalePlan)
}

fn invalid_path() -> WireError {
    WireError::new(Code::InvalidPath)
}
