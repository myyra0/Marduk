//! Bound-route private launch composition.
//!
//! `launch_preview` records one reviewed intent; `launch_apply` prepares the
//! view, writes the durable reservation and spawns; `launch_status` and
//! `launch_cleanup` reconcile the recorded process group and capture once after
//! an observed exit. The launching profile/installation/revision is recorded at
//! preview and never re-read from the live selection.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the wire behavior.

#[cfg(target_os = "linux")]
use marduk_storage::private_views::PrivateViewRecord;
use serde::{Deserialize, Serialize};

use super::{Code, WireError, Workspace};

#[cfg(target_os = "linux")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use {
    marduk_core::ids::ProfileRevision,
    marduk_core::recovery::Journal,
    marduk_core::resolve::resolve_files,
    marduk_storage::operation_journal::SelectedInstallation,
    marduk_storage::private_views::{CleanupState, LaunchState, NewPrivateView, SpawnState},
};

#[cfg(target_os = "linux")]
use super::{
    Detail, ReasonDto, decimal, deploy_error, game, import_error, parse_id, parse_revision,
    profile, root_error,
};

pub const MODE: &str = marduk_storage::private_views::MODE;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LaunchPreviewArgs {
    pub installation_id: String,
    pub at_revision: String,
    pub executable: LaunchExecutableArg,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LaunchExecutableArg {
    pub kind: String,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LaunchIdArgs {
    pub launch_id: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchExecutable {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSetting {
    pub role: String,
    pub source: String,
    pub view: String,
}

/// The reviewed intent. No view exists and no process was started.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchIntent {
    pub launch_id: String,
    pub mode: String,
    pub executable: LaunchExecutable,
    pub working_directory: String,
    pub game_root: String,
    pub data_root: String,
    pub settings: Vec<LaunchSetting>,
    pub output_directory: String,
    pub profile_id: String,
    pub revision: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProcess {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchCleanup {
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchRecord {
    pub launch_id: String,
    pub launch: LaunchProcess,
    pub cleanup: LaunchCleanup,
    pub output_directory: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchDiscard {
    pub launch_id: String,
    pub discarded: bool,
}

#[cfg(target_os = "linux")]
impl Workspace {
    pub(crate) fn launch_preview(
        &mut self,
        args: LaunchPreviewArgs,
    ) -> Result<LaunchIntent, WireError> {
        use marduk_platform::linux_view;

        let installation_id = parse_id(&args.installation_id)?;
        let revision = parse_revision(&args.at_revision)?;
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if selected.id != installation_id {
            return Err(WireError::new(Code::StalePlan));
        }
        let definition = game(&selected.game_key)?;
        // Re-prove the selected pair and refuse while a physical generation owns
        // the root or another catalog's marker claims it. A private route does
        // not auto-Restore.
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_some() || state.active.is_some() {
            return Err(WireError::new(Code::Busy));
        }
        let named = self
            .catalog
            .named_profile(profile())
            .map_err(import_error)?;
        if named.snapshot.revision != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        // Resolve every winner now so a stale library is refused before the
        // client reviews a launch that cannot be prepared.
        let _ = self.launch_overlay(revision)?;
        let settings = launch_settings(&selected, definition)?;
        let (kind, executable) =
            resolve_executable(&selected.locator, definition, &args.executable)?;
        linux_view::probe(&self.view_wrapper).map_err(view_error)?;

        let output_directory = self.app_data.join("runtime").join(decimal(profile().get()));
        let record = NewPrivateView {
            installation_id: selected.id,
            locator: selected.locator.clone(),
            installation: selected.installation.clone(),
            data: selected.data.clone(),
            game_key: selected.game_key.clone(),
            profile_id: profile().get(),
            revision: revision.get(),
            executable_kind: kind,
            executable: executable.clone(),
            working_directory: selected.locator.clone(),
            game_root: selected.locator.clone(),
            data_root: selected.locator.join(definition.layout.data),
            output_directory: output_directory.clone(),
        };
        let (launch_id, _view_root, mappings) = self
            .views
            .create(&record, &settings)
            .map_err(deploy_error)?;

        Ok(LaunchIntent {
            launch_id: launch_id.to_string(),
            mode: MODE.to_owned(),
            executable: LaunchExecutable {
                kind: args.executable.kind,
                id: args.executable.id,
                path: display(&executable),
            },
            working_directory: display(&selected.locator),
            game_root: display(&selected.locator),
            data_root: display(&selected.locator.join(definition.layout.data)),
            settings: mappings
                .iter()
                .map(|mapping| LaunchSetting {
                    role: mapping.role.clone(),
                    source: display(&mapping.source),
                    view: display(&mapping.view),
                })
                .collect(),
            output_directory: display(&output_directory),
            profile_id: decimal(profile().get()),
            revision: decimal(revision.get()),
        })
    }

    pub(crate) fn launch_apply(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        use marduk_platform::linux_view;

        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        match record.spawn_state {
            SpawnState::Spawned => return Ok(record_dto(&record)),
            SpawnState::Spawning => {
                self.reconcile(&record)?;
                return Err(launch_failed(
                    "a previous spawn is unconfirmed and is not replayed",
                ));
            }
            SpawnState::Failed => {
                return Err(launch_failed("the recorded spawn is not replayable"));
            }
            SpawnState::Previewed => {}
        }

        let definition = game(&record.game_key)?;
        let binding = marduk_platform::reopen_installation(
            &record.locator,
            &definition.layout,
            &record.installation,
            &record.data,
        )
        .map_err(root_error)?;
        // A foreign marker may have appeared since the review. Refuse before
        // preparing a view or spawning; nothing was attempted, so the record
        // stays retryable and discardable.
        self.marker_owner(&binding)?;
        drop(binding);
        let state = self
            .journal
            .root_state(&record.data)
            .map_err(deploy_error)?;
        if state.pending.is_some() || state.active.is_some() {
            return Err(WireError::new(Code::Busy));
        }
        let named = self
            .catalog
            .named_profile(profile())
            .map_err(import_error)?;
        if named.snapshot.id.get() != record.profile_id
            || named.snapshot.revision.get() != record.revision
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let overlay = self.launch_overlay(ProfileRevision::new(record.revision))?;
        linux_view::probe(&self.view_wrapper).map_err(view_error)?;
        let plan = self.view_plan(&record, definition.layout.data, overlay)?;

        let manifest = match linux_view::prepare(&plan) {
            Ok(manifest) => manifest,
            Err(error) => {
                // No spawn was attempted; the launch is retryable and the
                // partial view can be discarded.
                self.views.mark_failed(id).map_err(deploy_error)?;
                return Err(view_error(error));
            }
        };
        let stored: Vec<marduk_storage::private_views::ManifestEntry> =
            manifest.iter().map(stored_manifest_entry).collect();
        self.views
            .mark_prepared(id, &stored)
            .map_err(deploy_error)?;
        // The reservation is durable before the spawn can occur.
        self.views.mark_spawning(id).map_err(deploy_error)?;
        let command = linux_view::command(&self.view_wrapper, &plan);
        match linux_view::spawn(command) {
            Ok((pid, pgid)) => {
                self.views
                    .mark_spawned(id, pid, pgid, &started_at())
                    .map_err(deploy_error)?;
            }
            Err(_) => {
                self.views.mark_spawn_refused(id).map_err(deploy_error)?;
                return Err(launch_failed("the managed spawn was refused"));
            }
        }
        Ok(record_dto(&self.record(id)?))
    }

    pub(crate) fn launch_status(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        Ok(record_dto(&self.reconcile(&record)?))
    }

    pub(crate) fn launch_cleanup(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        use marduk_platform::linux_view;

        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        if record.cleanup_state == CleanupState::Complete {
            return Ok(record_dto(&record));
        }
        let record = self.reconcile(&record)?;
        if record.cleanup_state == CleanupState::Complete {
            return Ok(record_dto(&record));
        }
        if record.cleanup_state == CleanupState::Blocked {
            return Ok(record_dto(&record));
        }
        let view_root = record
            .view_root
            .clone()
            .ok_or_else(|| WireError::new(Code::Io))?;
        let definition = game(&record.game_key)?;
        match record.spawn_state {
            // A refused spawn left no process. A previewed launch never spawned.
            SpawnState::Failed | SpawnState::Previewed => {
                if let Err(error) = linux_view::remove_view(&view_root) {
                    self.views
                        .mark_blocked(id, cleanup_reason(error))
                        .map_err(deploy_error)?;
                    return Ok(record_dto(&self.record(id)?));
                }
                self.views.mark_complete(id).map_err(deploy_error)?;
            }
            SpawnState::Spawning => {
                // `reconcile` preserves uncertainty as blocked; never delete it.
                return Ok(record_dto(&record));
            }
            SpawnState::Spawned => {
                if record.launch_state != LaunchState::Exited {
                    return Ok(record_dto(&record));
                }
                if !record.captured {
                    // Capture reads only the recorded view, manifest and output
                    // role. It must not consult the live library or selection:
                    // the reviewed overlay is already materialised in the view.
                    let plan = self.view_plan(&record, definition.layout.data, Vec::new())?;
                    let manifest: Vec<linux_view::ManifestEntry> = record
                        .manifest
                        .iter()
                        .map(platform_manifest_entry)
                        .collect();
                    match linux_view::capture(&plan, &manifest) {
                        Ok(_) => self.views.mark_captured(id).map_err(deploy_error)?,
                        Err(_) => {
                            self.views.mark_capture_failed(id).map_err(deploy_error)?;
                            return Ok(record_dto(&self.record(id)?));
                        }
                    }
                }
                if let Err(error) = linux_view::remove_view(&view_root) {
                    self.views
                        .mark_blocked(id, cleanup_reason(error))
                        .map_err(deploy_error)?;
                    return Ok(record_dto(&self.record(id)?));
                }
                self.views.mark_complete(id).map_err(deploy_error)?;
            }
        }
        Ok(record_dto(&self.record(id)?))
    }

    pub(crate) fn launch_discard(
        &mut self,
        args: LaunchIdArgs,
    ) -> Result<LaunchDiscard, WireError> {
        use marduk_platform::linux_view;

        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        if record.spawn_state != SpawnState::Previewed || record.pid.is_some() {
            return Err(launch_failed(
                "a spawn may have occurred; the view is preserved",
            ));
        }
        if let Some(view_root) = &record.view_root {
            linux_view::remove_view(view_root).map_err(view_error)?;
        }
        self.views.mark_failed(id).map_err(deploy_error)?;
        self.views.mark_complete(id).map_err(deploy_error)?;
        Ok(LaunchDiscard {
            launch_id: record.id.to_string(),
            discarded: true,
        })
    }

    fn record(&mut self, id: u64) -> Result<PrivateViewRecord, WireError> {
        self.views
            .get(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// Reconcile the recorded wrapper and its group without spawning.
    fn reconcile(&mut self, record: &PrivateViewRecord) -> Result<PrivateViewRecord, WireError> {
        use marduk_platform::linux_view;

        if record.cleanup_state == CleanupState::Complete
            || record.spawn_state != SpawnState::Spawned
        {
            if record.spawn_state == SpawnState::Spawning {
                self.views.mark_uncertain(record.id).map_err(deploy_error)?;
                return self.record(record.id);
            }
            return Ok(record.clone());
        }
        let pid = record.pid.ok_or_else(|| WireError::new(Code::Io))?;
        let pgid = record.pgid.ok_or_else(|| WireError::new(Code::Io))?;
        let exit = linux_view::observe_exit(pid).map_err(view_error)?;
        let alive = linux_view::group_alive(pgid).map_err(view_error)?;
        if exit == linux_view::ExitObservation::Running {
            if record.launch_state != LaunchState::Running {
                self.views
                    .record_reconcile(
                        record.id,
                        LaunchState::Running,
                        record.exit_observed,
                        CleanupState::Pending,
                        None,
                    )
                    .map_err(deploy_error)?;
                return self.record(record.id);
            }
            return Ok(record.clone());
        }
        let (cleanup, reason) = if alive {
            (CleanupState::Blocked, Some("live_child"))
        } else {
            (CleanupState::Pending, None)
        };
        self.views
            .record_reconcile(
                record.id,
                LaunchState::Exited,
                record.exit_observed || exit == linux_view::ExitObservation::Exited,
                cleanup,
                reason,
            )
            .map_err(deploy_error)?;
        self.record(record.id)
    }

    fn view_plan(
        &self,
        record: &PrivateViewRecord,
        data_name: &str,
        overlay: Vec<marduk_platform::linux_view::OverlayFile>,
    ) -> Result<marduk_platform::linux_view::ViewPlan, WireError> {
        Ok(marduk_platform::linux_view::ViewPlan {
            game_root: record.game_root.clone(),
            data_name: data_name.to_owned(),
            working_directory: record.working_directory.clone(),
            executable: record.executable.clone(),
            view_root: record
                .view_root
                .clone()
                .ok_or_else(|| WireError::new(Code::Io))?,
            output_directory: record.output_directory.clone(),
            settings: record
                .settings
                .iter()
                .map(|setting| marduk_platform::linux_view::SettingsBinding {
                    role: setting.role.clone(),
                    source: setting.source.clone(),
                    view: setting.view.clone(),
                })
                .collect(),
            overlay,
        })
    }

    /// Resolve the exact winners for one revision and prove every library
    /// payload row the overlay will copy.
    fn launch_overlay(
        &mut self,
        revision: ProfileRevision,
    ) -> Result<Vec<marduk_platform::linux_view::OverlayFile>, WireError> {
        let named = self
            .catalog
            .named_profile(profile())
            .map_err(import_error)?;
        if named.snapshot.revision != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let inputs = self
            .catalog
            .resolved_inputs(profile())
            .map_err(import_error)?;
        let resolved =
            resolve_files(&named.snapshot, &inputs).map_err(|_| WireError::new(Code::StalePlan))?;
        let mut overlay = Vec::new();
        for entry in resolved.entries {
            let winner = entry
                .candidates
                .last()
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            let (len, sha256) = self
                .catalog
                .recorded_source(winner.installed, &winner.input.relative)
                .map_err(import_error)?
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            overlay.push(marduk_platform::linux_view::OverlayFile {
                source: payload_path(
                    &self.app_data,
                    winner.installed.get(),
                    &winner.input.relative,
                ),
                relative: entry.target.relative.as_str().to_owned(),
                len,
                sha256,
            });
        }
        Ok(overlay)
    }
}

#[cfg(not(target_os = "linux"))]
impl Workspace {
    pub(crate) fn launch_preview(
        &mut self,
        _args: LaunchPreviewArgs,
    ) -> Result<LaunchIntent, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_apply(&mut self, _args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_status(&mut self, _args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_cleanup(
        &mut self,
        _args: LaunchIdArgs,
    ) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_discard(
        &mut self,
        _args: LaunchIdArgs,
    ) -> Result<LaunchDiscard, WireError> {
        Err(super::unsupported_effect())
    }
}

#[cfg(target_os = "linux")]
fn launch_settings(
    selected: &SelectedInstallation,
    definition: &marduk_games::GameDefinition,
) -> Result<Vec<(String, PathBuf)>, WireError> {
    let Some(steamapps) = &selected.steamapps else {
        return Err(settings_unavailable());
    };
    let Some(paths) = marduk_platform::steam::settings_paths(
        steamapps,
        definition.steam_app_id,
        definition.settings_directory,
    ) else {
        return Err(settings_unavailable());
    };
    Ok(vec![
        ("PluginSettings".to_owned(), paths.plugins),
        ("GameIni".to_owned(), paths.ini),
    ])
}

#[cfg(target_os = "linux")]
fn resolve_executable(
    locator: &Path,
    definition: &marduk_games::GameDefinition,
    executable: &LaunchExecutableArg,
) -> Result<(String, PathBuf), WireError> {
    use std::os::unix::fs::PermissionsExt;

    match executable.kind.as_str() {
        "game" => {
            if executable.id.is_some() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let path = locator.join(definition.executable);
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|_| WireError::new(Code::TargetUnavailable))?;
            if !metadata.file_type().is_file() || metadata.permissions().mode() & 0o111 == 0 {
                return Err(WireError::new(Code::TargetUnavailable));
            }
            Ok(("game".to_owned(), path))
        }
        "tool" => Err(WireError {
            code: Code::UnsupportedTarget,
            detail: Some(Detail::Reason {
                reason: ReasonDto::Configuration,
            }),
            message: Some("tool executable roles are not implemented".to_owned()),
        }),
        _ => Err(WireError::new(Code::InvalidRequest)),
    }
}

#[cfg(target_os = "linux")]
fn payload_path(
    app_data: &Path,
    installed: u64,
    relative: &marduk_core::targets::RelativePath,
) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    let mut path = app_data
        .join("revisions")
        .join(installed.to_string())
        .join("payload");
    for component in relative.as_str().split('/') {
        path.push(std::ffi::OsStr::from_bytes(component.as_bytes()));
    }
    path
}

#[cfg(target_os = "linux")]
fn settings_unavailable() -> WireError {
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(
            "the registration has no verified settings roles; a full private launch is unsupported"
                .to_owned(),
        ),
    }
}

#[cfg(target_os = "linux")]
fn view_error(error: marduk_platform::linux_view::ViewError) -> WireError {
    use marduk_platform::linux_view::ViewError;
    match error {
        ViewError::MissingExecutable => WireError::new(Code::TargetUnavailable),
        ViewError::SourceChanged => WireError::new(Code::StalePlan),
        ViewError::InvalidPath => WireError::new(Code::InvalidPath),
        ViewError::Io => WireError::new(Code::Io),
        other => WireError {
            code: Code::UnsupportedTarget,
            detail: Some(Detail::Reason {
                reason: ReasonDto::Configuration,
            }),
            message: Some(other.reason().to_owned()),
        },
    }
}

#[cfg(target_os = "linux")]
fn cleanup_reason(error: marduk_platform::linux_view::ViewError) -> &'static str {
    match error {
        marduk_platform::linux_view::ViewError::Io => "cleanup_failed",
        _ => "cleanup_refused",
    }
}

#[cfg(target_os = "linux")]
fn launch_failed(message: &str) -> WireError {
    WireError::with_message(Code::LaunchFailed, message)
}

#[cfg(target_os = "linux")]
fn started_at() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}

#[cfg(target_os = "linux")]
fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(target_os = "linux")]
fn stored_manifest_entry(
    entry: &marduk_platform::linux_view::ManifestEntry,
) -> marduk_storage::private_views::ManifestEntry {
    marduk_storage::private_views::ManifestEntry {
        path: entry.path.clone(),
        len: entry.len,
        mtime: entry.mtime,
        mtime_nsec: entry.mtime_nsec,
    }
}

#[cfg(target_os = "linux")]
fn platform_manifest_entry(
    entry: &marduk_storage::private_views::ManifestEntry,
) -> marduk_platform::linux_view::ManifestEntry {
    marduk_platform::linux_view::ManifestEntry {
        path: entry.path.clone(),
        len: entry.len,
        mtime: entry.mtime,
        mtime_nsec: entry.mtime_nsec,
    }
}

#[cfg(target_os = "linux")]
fn record_dto(record: &PrivateViewRecord) -> LaunchRecord {
    LaunchRecord {
        launch_id: record.id.to_string(),
        launch: LaunchProcess {
            state: record.launch_state.as_str().to_owned(),
            pid: record.pid,
            started_at: record.started_at.clone(),
        },
        cleanup: LaunchCleanup {
            state: record.cleanup_state.as_str().to_owned(),
            reason: record.cleanup_reason.clone(),
        },
        output_directory: display(&record.output_directory),
    }
}
