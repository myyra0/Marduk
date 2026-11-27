//! Installation registration, scanning and import staging.

use std::fs::File;
use std::path::{Path, PathBuf};

use marduk_core::deployment::{OperationKind, OperationStatus, Phase};
use marduk_core::ids::{MemberId, ProfileId};
use marduk_core::import::{
    BeginImport, ImportError, ImportId, ImportMapping, ImportTarget, NamedProfile, PreparedImport,
};
use marduk_core::recovery::{BackupRef, BackupSlot, Journal, StepDirection};
use marduk_core::root_identity::RootIdentity;
use marduk_core::targets::RelativePath;
use marduk_games::{DEFAULT_GAME_KEY, GameDefinition};
use marduk_storage::library::{QuarantineReason, ReconcileReport};
use marduk_storage::operation_journal::SelectedInstallation;
use serde::Deserialize;

use super::selection;
use super::{
    Availability, Blocker, Code, Direction, ImportApplyArgs, InstallationCandidate,
    InstallationIssue, InstallationScan, Kind, ListedInstallation, Member, Operation,
    OperationArgs, Prepared, Purpose, QuarantinedLeftover, Reconciliation, ReconfigureKind,
    ReconfigurePreview, ReconfigureResult, ReinstallPreviewArgs, Retained, Role, ScanIssueKind,
    Selection, SelectionId, Slot, Snapshot, Source, Target, WireError, Workspace, decimal,
    deploy_error, game, hex, import_error, io_error, label, parse_id, parse_revision, root_error,
};

/// One reviewed installation change. `at` is the recorded binding revision the
/// client last read; a changed row or destination identity is `StalePlan`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReconfigurePreviewArgs {
    pub installation_id: String,
    pub at: String,
    pub destination: ReconfigureDestinationArgs,
}

impl ReconfigurePreviewArgs {
    pub(crate) fn destination(&self) -> Result<(ReconfigureKind, Selection), WireError> {
        let selection = self.destination.selection()?;
        Ok((self.destination.kind(), selection))
    }
}

/// The destination is either the same physical installation under another
/// locator (`rebind`) or a new path Marduk creates and records (`relocate`).
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ReconfigureDestinationArgs {
    Rebind {
        #[serde(default)]
        game_dir: Option<String>,
        #[serde(default)]
        selection_id: Option<String>,
    },
    Relocate {
        #[serde(default)]
        game_dir: Option<String>,
        #[serde(default)]
        selection_id: Option<String>,
    },
}

impl ReconfigureDestinationArgs {
    fn kind(&self) -> ReconfigureKind {
        match self {
            Self::Rebind { .. } => ReconfigureKind::Rebind,
            Self::Relocate { .. } => ReconfigureKind::Relocate,
        }
    }

    fn selection(&self) -> Result<Selection, WireError> {
        let (game_dir, selection_id) = match self {
            Self::Rebind {
                game_dir,
                selection_id,
            }
            | Self::Relocate {
                game_dir,
                selection_id,
            } => (game_dir, selection_id),
        };
        match (game_dir, selection_id) {
            (Some(path), None) if !path.is_empty() => Ok(Selection::CliPath(PathBuf::from(path))),
            // A relocation target does not exist yet, so it can never be an
            // already-bound installation handle.
            (None, Some(id)) if matches!(self, Self::Rebind { .. }) => {
                Ok(Selection::Desktop(SelectionId::parse(id)?))
            }
            _ => Err(WireError::new(Code::InvalidRequest)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReconfigureApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

fn reconfigure_unavailable() -> WireError {
    WireError::with_message(
        Code::MissingPrerequisite,
        "installation reconfiguration is not implemented",
    )
}

impl Workspace {
    pub(crate) fn setup(
        &mut self,
        selection: Selection,
        steam_library: Option<&Path>,
    ) -> Result<SelectedInstallation, WireError> {
        let (path, picked) = match selection {
            Selection::CliPath(path) => (path, None),
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Installation)? {
                Source::Installation(picked) => (picked.path.clone(), Some(picked)),
                Source::Archive(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        if path.as_os_str().is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        // The locator is durable, so resolve it once and use that exact path
        // for both the bind and the journal record. A relative path must never
        // become the stored location.
        let selection =
            std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let game_key = picked.as_ref().map_or_else(
            || DEFAULT_GAME_KEY.to_owned(),
            |picked| picked.game_key.clone(),
        );
        let game = game(&game_key)?;
        let binding =
            marduk_platform::bind_installation(&selection, &game.layout).map_err(root_error)?;
        let (installation, data) = binding.identities();
        if picked
            .as_ref()
            .is_some_and(|picked| picked.installation != *installation || picked.data != *data)
        {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let steamapps = match (picked.as_ref(), steam_library) {
            (Some(picked), _) => picked.steamapps.clone(),
            (None, Some(library)) => Some(verify_steam_library(library, installation, game)?),
            (None, None) => None,
        };
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = self
            .journal
            .select_verified_game_installation(
                &selection,
                &game_key,
                steamapps.as_deref(),
                installation,
                data,
            )
            .map_err(deploy_error)?;
        self.selection_changed(previous.as_ref(), &selected);
        self.ensure_default_profile(&selected)?;
        Ok(selected)
    }

    /// Report Steam's read-only observations and mint one-use handles for the
    /// candidates that bind as this game. Nothing is registered or selected.
    pub(crate) fn scan_installations_at(
        &mut self,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        let game = game(DEFAULT_GAME_KEY)?;
        let scan = marduk_platform::steam::scan_libraries(client_roots, game.steam_app_id);
        let mut candidates = Vec::new();
        let mut pairs: Vec<(RootIdentity, RootIdentity)> = Vec::new();
        for install in scan.installs {
            if candidates.len() >= selection::MAX_SELECTIONS {
                break;
            }
            let Ok(binding) = marduk_platform::bind_installation(&install.root, &game.layout)
            else {
                continue;
            };
            let (installation, data) = binding.identities();
            if pairs
                .iter()
                .any(|(known, known_data)| known == installation && known_data == data)
            {
                continue;
            }
            let selection_id = self.selections.insert_installation_for(
                game.key,
                install.root,
                installation.clone(),
                data.clone(),
                Some(install.steamapps),
            )?;
            pairs.push((installation.clone(), data.clone()));
            candidates.push(InstallationCandidate {
                selection_id: selection_id.to_string(),
                game_key: game.key.to_owned(),
                label: game.display_name.to_owned(),
            });
        }
        let issues = scan
            .issues
            .into_iter()
            .map(|issue| InstallationIssue {
                label: issue.path.display().to_string(),
                kind: match issue.kind {
                    marduk_platform::steam::SteamIssueKind::Unreadable => ScanIssueKind::Unreadable,
                    marduk_platform::steam::SteamIssueKind::InvalidMetadata => {
                        ScanIssueKind::InvalidMetadata
                    }
                },
            })
            .collect();
        Ok(InstallationScan { candidates, issues })
    }

    /// Every registration in stable id order. Availability is observed now and
    /// never persisted.
    pub(crate) fn list_installations(&mut self) -> Result<Vec<ListedInstallation>, WireError> {
        let records = self.journal.installations().map_err(deploy_error)?;
        let mut listed = Vec::with_capacity(records.len());
        for record in records {
            let game = game(&record.game_key)?;
            let target = match marduk_platform::reopen_installation(
                &record.locator,
                &game.layout,
                &record.installation,
                &record.data,
            ) {
                Ok(_) => Availability {
                    available: true,
                    blocker: None,
                },
                Err(error) => Availability {
                    available: false,
                    blocker: Some(root_error(error)),
                },
            };
            let settings = match record.steamapps.as_deref().and_then(|steamapps| {
                marduk_platform::steam::settings_paths(
                    steamapps,
                    game.steam_app_id,
                    game.settings_directory,
                )
            }) {
                Some(_) => Availability {
                    available: true,
                    blocker: None,
                },
                None => Availability {
                    available: false,
                    blocker: Some(WireError::with_message(
                        Code::TargetUnavailable,
                        "settings paths are unavailable; run Skyrim once from Steam and retry registration",
                    )),
                },
            };
            listed.push(ListedInstallation {
                id: decimal(record.id),
                game_key: record.game_key,
                label: label(&record.locator),
                selected: record.selected,
                target,
                settings,
                revision: hex(&record.revision),
            });
        }
        Ok(listed)
    }

    /// Review one installation change against the exact recorded binding.
    ///
    /// A rebind must resolve to the same game/data identities as the record and
    /// never moves bytes. A relocation copies into a new owned destination and
    /// publishes the record last; the source stays usable until separate
    /// cleanup. Active deployment, unfinished recovery or an unresolved launch
    /// refuses with the recorded Restore/Recover step named.
    pub(crate) fn reconfigure_preview(
        &mut self,
        args: ReconfigurePreviewArgs,
    ) -> Result<ReconfigurePreview, WireError> {
        let _ = parse_id(&args.installation_id)?;
        let _ = parse_revision(&args.at)?;
        let _ = args.destination()?;
        Err(reconfigure_unavailable())
    }

    /// Apply the one reviewed installation change.
    pub(crate) fn reconfigure_apply(
        &mut self,
        args: ReconfigureApplyArgs,
    ) -> Result<ReconfigureResult, WireError> {
        let _ = parse_id(&args.installation_id)?;
        let _ = parse_id(&args.plan_id)?;
        Err(reconfigure_unavailable())
    }

    /// Change only the selected registration. The record's files and journal
    /// are untouched even when its root is currently unavailable.
    pub(crate) fn select_installation(
        &mut self,
        id: u64,
    ) -> Result<SelectedInstallation, WireError> {
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = self
            .journal
            .select_installation(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        self.selection_changed(previous.as_ref(), &selected);
        Ok(selected)
    }

    fn selection_changed(
        &mut self,
        before: Option<&SelectedInstallation>,
        after: &SelectedInstallation,
    ) {
        if before.map(|selected| selected.id) != Some(after.id) {
            self.selections.discard(Purpose::Installation);
        }
    }

    pub(crate) fn import_preview(
        &mut self,
        selection: Selection,
        profile_id: String,
        at_revision: String,
        target: ImportTarget,
    ) -> Result<Prepared, WireError> {
        let revision = parse_revision(&at_revision)?;
        let profile = ProfileId::new(parse_id(&profile_id)?);
        // The preview binds the profile the client is looking at; an import for
        // another installation's selection could never be applied.
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        // Validate the token and stage before consuming the picker handle, so a
        // refused preview leaves the selected file available.
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        // Lock and both documents are validated before consuming the handle.
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let input = match selection {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target,
        };
        let prepared = self
            .catalog
            .prepare_import_mapped(input, plan, map_import)
            .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    pub(crate) fn reinstall_preview(
        &mut self,
        args: ReinstallPreviewArgs,
    ) -> Result<Prepared, WireError> {
        let revision = parse_revision(&args.at)?;
        let profile = ProfileId::new(parse_id(&args.profile_id)?);
        let member = MemberId::new(parse_id(&args.member_id)?);
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        self.catalog
            .ensure_member(profile, member.get())
            .map_err(import_error)?;
        let expected = self
            .catalog
            .member_import_digest(profile, member)
            .map_err(import_error)?;
        let input = match args.selection()? {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) => return Err(WireError::new(Code::InvalidRequest)),
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target: ImportTarget::Replace { member },
        };
        let prepared = self
            .catalog
            .prepare_reinstall_mapped(input, plan, expected, map_import)
            .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    pub(crate) fn import_apply(&mut self, args: ImportApplyArgs) -> Result<Snapshot, WireError> {
        let id = ImportId::try_from_u64(parse_id(&args.import_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        // Publication stays inside the app-owned library: the adapter re-observes
        // the staged bytes before the catalog records visible membership.
        let snapshot = self.catalog.publish_import(id).map_err(import_error)?;
        let names = self.catalog.import_result_names(id).map_err(import_error)?;
        Ok(snapshot_dto(NamedProfile { snapshot, names }))
    }

    pub(crate) fn operation(&mut self, args: OperationArgs) -> Result<Operation, WireError> {
        let id = marduk_core::deployment::OperationId::try_from_u64(parse_id(&args.operation_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        let status = Journal::status(&mut self.journal, id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::UnknownOperation))?;
        let mut dto = operation(status);
        dto.captures = self.capture_views(id)?;
        Ok(dto)
    }
}

pub(crate) fn snapshot_dto(named: NamedProfile) -> Snapshot {
    let NamedProfile { snapshot, names } = named;
    let members = snapshot
        .members
        .into_iter()
        .map(|member| {
            let display_name = names
                .get(&member.id)
                .cloned()
                .unwrap_or_else(|| decimal(member.id.get()));
            Member {
                id: decimal(member.id.get()),
                mod_id: decimal(member.mod_id.get()),
                enabled: member.enabled,
                display_name,
            }
        })
        .collect();
    Snapshot {
        id: decimal(snapshot.id.get()),
        revision: snapshot.revision.to_hex(),
        members,
    }
}

fn prepared_dto(prepared: PreparedImport) -> Prepared {
    Prepared {
        id: decimal(prepared.id.get()),
        profile_id: decimal(prepared.profile.get()),
        expected_revision: prepared.expected_revision.to_hex(),
        archive_sha256: hex(&prepared.archive_sha256),
        files: prepared
            .files
            .into_iter()
            .map(|file| Target {
                role: Role::Data,
                path: file.relative.as_str().to_owned(),
            })
            .collect(),
        mapping: prepared.mapping,
    }
}

/// The game-owned layout rules, expressed as the adapter-neutral mapping the
/// staging seam consumes.
fn map_import(entries: &[RelativePath]) -> Result<ImportMapping, ImportError> {
    use marduk_games::skyrim_se::LayoutError;
    match marduk_games::skyrim_se::map_layout(entries) {
        Ok(layout) => {
            let mut files = layout.files;
            files.sort_by_key(|file| file.source);
            Ok(ImportMapping {
                label: layout.mapping.as_str().to_owned(),
                targets: files.into_iter().map(|file| file.target).collect(),
            })
        }
        Err(LayoutError::InvalidPath) => Err(ImportError::InvalidPath),
        Err(LayoutError::UnsupportedInstaller) => Err(ImportError::UnsupportedInstaller),
    }
}

pub(crate) fn reconciliation(report: ReconcileReport) -> Reconciliation {
    let quarantined: Vec<QuarantinedLeftover> = report
        .quarantined
        .into_iter()
        .map(|entry| QuarantinedLeftover {
            id: decimal(entry.id.get()),
            reason: quarantine_reason(entry.reason).to_owned(),
        })
        .collect();
    Reconciliation {
        quarantined_count: quarantined.len(),
        reclaimed: report
            .reclaimed
            .into_iter()
            .map(|id| decimal(id.get()))
            .collect(),
        quarantined,
    }
}

/// Stable reason tokens for the client contract.
fn quarantine_reason(reason: QuarantineReason) -> &'static str {
    reason.as_str()
}

pub(crate) fn operation(status: OperationStatus) -> Operation {
    Operation {
        id: decimal(status.id.get()),
        kind: match status.kind {
            OperationKind::Deploy => Kind::Deploy,
            OperationKind::Restore => Kind::Restore,
        },
        phase: phase(status.phase).to_owned(),
        generation_id: status.generation.map(|value| decimal(value.get())),
        blocker: status.blocker.map(|error| {
            let error = deploy_error(error);
            Blocker {
                code: error.code,
                detail: error.detail,
                message: error.message,
            }
        }),
        retained: status.retained.into_iter().filter_map(retained).collect(),
        retained_files: Vec::new(),
        captures: Vec::new(),
    }
}

pub(crate) fn retained(retained: BackupRef) -> Option<Retained> {
    let slot = match retained.slot() {
        BackupSlot::Original => Slot::Original,
        BackupSlot::Step => Slot::Step,
        BackupSlot::Displaced => Slot::Displaced,
        BackupSlot::AlternateDisplaced => Slot::Alternate,
        BackupSlot::StageDisplaced => Slot::Stage,
    };
    Some(Retained {
        operation_id: decimal(retained.operation().get()),
        ordinal: retained.ordinal(),
        direction: match retained.direction() {
            StepDirection::Forward => Direction::Forward,
            StepDirection::Undo => Direction::Undo,
        },
        slot,
    })
}

fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Preparing => "preparing",
        Phase::Prepared => "prepared",
        Phase::Applying => "applying",
        Phase::RollingBack => "rolling_back",
        Phase::Restoring => "restoring",
        Phase::Completed => "completed",
        Phase::RolledBack => "rolled_back",
        Phase::Cancelled => "cancelled",
    }
}

/// Verify a user-named `steamapps` directory against the bound game root.
///
/// The library must already exist as an ordinary absolute directory. Its
/// manifest must name a game root with the same identity as the bound
/// installation, so a stale or unrelated library cannot be recorded.
fn verify_steam_library(
    steamapps: &Path,
    installation: &RootIdentity,
    game: &GameDefinition,
) -> Result<PathBuf, WireError> {
    // Absolutize a relative spelling before any identity or scan check, the
    // same way the game path is resolved. A missing/mismatched manifest still
    // refuses below, and nothing is registered on refusal.
    let steamapps =
        std::path::absolute(steamapps).map_err(|_| WireError::new(Code::InvalidPath))?;
    // `directory_identity` opens every component without following a link, so a
    // redirected library or missing directory is refused here.
    let library_identity = marduk_platform::effects::directory_identity(&steamapps)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    let parent = steamapps
        .parent()
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    // The verified Steam reader owns manifest parsing. The parent is the client
    // root whose `steamapps` child is the user-named library.
    let scan = marduk_platform::steam::scan_libraries(&[parent.to_path_buf()], game.steam_app_id);
    let install = scan
        .installs
        .into_iter()
        .find(|install| {
            marduk_platform::effects::directory_identity(&install.steamapps)
                .is_ok_and(|identity| identity == library_identity)
        })
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    let root_identity = marduk_platform::effects::directory_identity(&install.root)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    if root_identity != *installation {
        return Err(WireError::new(Code::TargetUnavailable));
    }
    Ok(install.steamapps)
}
