use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;

use marduk_workspace::{
    Code, Envelope, InstallationScan, LaunchDiscard, LaunchIntent, LaunchRecord,
    ListedInstallation, Op, Opened, Operation, PluginView, Prepared, Preview, ProfileHeader,
    ProfileView, Progress, Purpose, RemovedProfile, Request, RestoreResult, SelectionId, Snapshot,
    WireError, Workspace, WorkspaceStatus,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

/// Shared desktop state. The catalog root is resolved once by
/// `marduk_workspace::app_data_root()`; no client input can change it.
pub struct DesktopState {
    app_data: PathBuf,
    /// The bundled USVFS runtime directory, resolved from the packaged
    /// resources. `None` on a platform without the Windows route.
    usvfs_artifacts: Option<PathBuf>,
    workspace: Mutex<Option<Workspace>>,
}

/// The renderer-visible selection. The path stays in Rust.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionDto {
    pub selection_id: String,
    pub label: String,
}

impl DesktopState {
    pub fn new(app_data: PathBuf, usvfs_artifacts: Option<PathBuf>) -> Self {
        Self {
            app_data,
            usvfs_artifacts,
            workspace: Mutex::new(None),
        }
    }

    /// Lock the one workspace, opening it on first use. Resolving and consuming
    /// selections happens under this same lock, inside `marduk-workspace`.
    fn open_workspace(&self) -> Result<std::sync::MutexGuard<'_, Option<Workspace>>, WireError> {
        let mut guard = self
            .workspace
            .lock()
            .map_err(|_| WireError::new(Code::Storage))?;
        if guard.is_none() {
            let mut workspace = Workspace::open(&self.app_data)?;
            if let Some(directory) = &self.usvfs_artifacts {
                workspace.set_usvfs_artifacts(directory.clone());
            }
            *guard = Some(workspace);
        }
        Ok(guard)
    }

    /// Dispatch one request and decode its result into the frozen DTO. A
    /// serialization mismatch becomes `Storage`; it never reaches the UI as a
    /// success with invented fields.
    fn dispatch<T: DeserializeOwned>(&self, request: Request) -> Envelope<T> {
        self.with_workspace(|workspace| workspace.dispatch(request))
    }

    /// Dispatch one write request and forward its ordered progress hints.
    ///
    /// A failed send means the window is gone. The write keeps running; a lost
    /// hint never fails or retries it, and the result is still the journal's
    /// authoritative answer.
    fn dispatch_streaming<T: DeserializeOwned>(
        &self,
        request: Request,
        on_progress: &Channel<Progress>,
    ) -> Envelope<T> {
        self.with_workspace(|workspace| {
            workspace.dispatch_streaming(request, |progress| {
                let _ = on_progress.send(progress);
            })
        })
    }

    fn with_workspace<T: DeserializeOwned>(
        &self,
        run: impl FnOnce(&mut Workspace) -> Envelope<Value>,
    ) -> Envelope<T> {
        let mut guard = match self.open_workspace() {
            Ok(guard) => guard,
            Err(error) => return Envelope::error(error),
        };
        let Some(workspace) = guard.as_mut() else {
            return Envelope::error(WireError::new(Code::Storage));
        };
        match run(workspace) {
            Envelope::Ok { result } => match serde_json::from_value::<T>(result) {
                Ok(dto) => Envelope::ok(dto),
                Err(_) => Envelope::error(WireError::new(Code::Storage)),
            },
            Envelope::Error { error } => Envelope::error(error),
        }
    }

    fn remember(&self, purpose: Purpose, path: PathBuf) -> Result<SelectionId, WireError> {
        let mut guard = self.open_workspace()?;
        let Some(workspace) = guard.as_mut() else {
            return Err(WireError::new(Code::Storage));
        };
        workspace.remember_selection(purpose, path)
    }
}

// Workspace commands are async so the single workspace mutex and its disk I/O
// run on Tauri's async runtime, never on the main thread that owns the window.
#[tauri::command]
pub async fn pick_installation(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick(&app, Purpose::Installation).await;
    finish_pick(&app, Purpose::Installation, picked)
}

#[tauri::command]
pub async fn pick_zip(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick(&app, Purpose::Archive).await;
    finish_pick(&app, Purpose::Archive, picked)
}

#[tauri::command(async)]
pub fn setup(selection_id: String, state: State<'_, DesktopState>) -> Envelope<WorkspaceStatus> {
    state.dispatch(Request::new(
        Op::Setup,
        json!({ "selectionId": selection_id }),
    ))
}

#[tauri::command(async)]
pub fn status(state: State<'_, DesktopState>) -> Envelope<WorkspaceStatus> {
    state.dispatch(Request::new(Op::Status, json!({})))
}

/// Read Steam's observations and mint one-use handles for the candidates.
/// Nothing is registered or selected.
#[tauri::command(async)]
pub fn scan_installations(state: State<'_, DesktopState>) -> Envelope<InstallationScan> {
    state.dispatch(Request::new(Op::ScanInstallations, json!({})))
}

#[tauri::command(async)]
pub fn list_installations(
    state: State<'_, DesktopState>,
) -> Envelope<Vec<ListedInstallation>> {
    state.dispatch(Request::new(Op::ListInstallations, json!({})))
}

#[tauri::command(async)]
pub fn select_installation(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<WorkspaceStatus> {
    state.dispatch(Request::new(
        Op::SelectInstallation,
        json!({ "installationId": installation_id }),
    ))
}

#[tauri::command(async)]
pub fn list_profiles(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Vec<ProfileHeader>> {
    state.dispatch(Request::new(
        Op::ListProfiles,
        json!({ "installationId": installation_id }),
    ))
}

#[tauri::command(async)]
pub fn profile_view(
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::new(
        Op::ProfileView,
        json!({ "profileId": profile_id }),
    ))
}

#[tauri::command(async)]
pub fn select_profile(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::new(
        Op::SelectProfile,
        json!({ "installationId": installation_id, "profileId": profile_id }),
    ))
}

#[tauri::command(async)]
pub fn create_profile(
    installation_id: String,
    name: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::new(
        Op::CreateProfile,
        json!({ "installationId": installation_id, "name": name }),
    ))
}

#[tauri::command(async)]
pub fn copy_profile(
    profile_id: String,
    name: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::new(
        Op::CopyProfile,
        json!({ "profileId": profile_id, "name": name }),
    ))
}

#[tauri::command(async)]
pub fn edit_profile(
    profile_id: String,
    at: String,
    patch: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileHeader> {
    state.dispatch(Request::new(
        Op::EditProfile,
        json!({ "profileId": profile_id, "at": at, "patch": patch }),
    ))
}

#[tauri::command(async)]
pub fn remove_profile(
    profile_id: String,
    at: String,
    state: State<'_, DesktopState>,
) -> Envelope<RemovedProfile> {
    state.dispatch(Request::new(
        Op::RemoveProfile,
        json!({ "profileId": profile_id, "at": at }),
    ))
}

#[tauri::command(async)]
pub fn edit_modlist(
    profile_id: String,
    at: String,
    edit: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::new(
        Op::EditModlist,
        json!({ "profileId": profile_id, "at": at, "edit": edit }),
    ))
}

#[tauri::command(async)]
pub fn plugin_view(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<PluginView> {
    state.dispatch(Request::new(
        Op::PluginView,
        json!({ "installationId": installation_id, "profileId": profile_id }),
    ))
}

#[tauri::command(async)]
pub fn plugin_edit(
    installation_id: String,
    profile_id: String,
    at: String,
    entries: Vec<serde_json::Value>,
    state: State<'_, DesktopState>,
) -> Envelope<PluginView> {
    state.dispatch(Request::new(
        Op::PluginEdit,
        json!({
            "installationId": installation_id,
            "profileId": profile_id,
            "at": at,
            "entries": entries,
        }),
    ))
}

#[tauri::command(async)]
pub fn open_folder(
    kind: String,
    installation_id: Option<String>,
    profile_id: Option<String>,
    mod_id: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<Opened> {
    let mut args = serde_json::Map::new();
    args.insert("kind".to_owned(), Value::String(kind));
    if let Some(value) = installation_id {
        args.insert("installationId".to_owned(), Value::String(value));
    }
    if let Some(value) = profile_id {
        args.insert("profileId".to_owned(), Value::String(value));
    }
    if let Some(value) = mod_id {
        args.insert("modId".to_owned(), Value::String(value));
    }
    state.dispatch(Request::new(Op::OpenFolder, Value::Object(args)))
}

#[tauri::command(async)]
pub fn import_preview(
    selection_id: String,
    profile_id: String,
    at_revision: String,
    target: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<Prepared> {
    state.dispatch(Request::new(
        Op::ImportPreview,
        json!({
            "selectionId": selection_id,
            "profileId": profile_id,
            "at": at_revision,
            "target": target,
        }),
    ))
}

#[tauri::command(async)]
pub fn reinstall_preview(
    selection_id: String,
    profile_id: String,
    at_revision: String,
    member_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Prepared> {
    state.dispatch(Request::new(
        Op::ReinstallPreview,
        json!({
            "selectionId": selection_id,
            "profileId": profile_id,
            "at": at_revision,
            "memberId": member_id,
        }),
    ))
}

#[tauri::command(async)]
pub fn import_discard(
    import_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::Discarded> {
    state.dispatch(Request::new(
        Op::ImportDiscard,
        json!({ "importId": import_id }),
    ))
}

#[tauri::command(async)]
pub fn import_apply(import_id: String, state: State<'_, DesktopState>) -> Envelope<Snapshot> {
    state.dispatch(Request::new(
        Op::ImportApply,
        json!({ "importId": import_id }),
    ))
}

#[tauri::command(async)]
pub fn order(
    at_revision: String,
    member_ids: Vec<String>,
    state: State<'_, DesktopState>,
) -> Envelope<Snapshot> {
    state.dispatch(Request::new(
        Op::Order,
        json!({ "atRevision": at_revision, "memberIds": member_ids }),
    ))
}

#[tauri::command(async)]
pub fn deploy_preview(
    at_revision: String,
    mode: String,
    settings: String,
    state: State<'_, DesktopState>,
) -> Envelope<Preview> {
    let settings = match marduk_workspace::deploy_settings(&settings) {
        Ok(settings) => settings,
        Err(error) => return Envelope::error(error),
    };
    state.dispatch(Request::new(
        Op::DeployPreview,
        json!({ "atRevision": at_revision, "mode": mode, "settings": settings }),
    ))
}

// Progress channels exist on writes only: apply and restore stream the
// engine's real transitions, and a client reloads authoritative state on a
// gap or reconnect.
#[tauri::command(async)]
pub fn deploy_apply(
    plan_id: String,
    on_progress: Channel<Progress>,
    state: State<'_, DesktopState>,
) -> Envelope<Operation> {
    state.dispatch_streaming(
        Request::new(Op::DeployApply, json!({ "planId": plan_id })),
        &on_progress,
    )
}

#[tauri::command(async)]
pub fn restore(
    installation_id: String,
    on_progress: Channel<Progress>,
    state: State<'_, DesktopState>,
) -> Envelope<RestoreResult> {
    state.dispatch_streaming(
        Request::new(Op::Restore, json!({ "installationId": installation_id })),
        &on_progress,
    )
}

/// Reconcile work recorded before an interrupted apply or restore. Returns the
/// recorded operation, or `None` when nothing is pending.
#[tauri::command(async)]
pub fn recover(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Option<Operation>> {
    state.dispatch(Request::new(
        Op::Recover,
        json!({ "installationId": installation_id }),
    ))
}

#[tauri::command(async)]
pub fn operation(operation_id: String, state: State<'_, DesktopState>) -> Envelope<Operation> {
    state.dispatch(Request::new(
        Op::Operation,
        json!({ "operationId": operation_id }),
    ))
}

#[tauri::command(async)]
pub fn launch_preview(
    installation_id: String,
    at_revision: String,
    executable_kind: String,
    executable_id: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<LaunchIntent> {
    state.dispatch(Request::new(
        Op::LaunchPreview,
        json!({
            "installationId": installation_id,
            "atRevision": at_revision,
            "executable": { "kind": executable_kind, "id": executable_id },
        }),
    ))
}

#[tauri::command(async)]
pub fn launch_apply(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::new(
        Op::LaunchApply,
        json!({ "launchId": launch_id }),
    ))
}

#[tauri::command(async)]
pub fn launch_status(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::new(
        Op::LaunchStatus,
        json!({ "launchId": launch_id }),
    ))
}

#[tauri::command(async)]
pub fn launch_cleanup(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::new(
        Op::LaunchCleanup,
        json!({ "launchId": launch_id }),
    ))
}

#[tauri::command(async)]
pub fn launch_discard(
    launch_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<LaunchDiscard> {
    state.dispatch(Request::new(
        Op::LaunchDiscard,
        json!({ "launchId": launch_id }),
    ))
}

enum Picked {
    Path(PathBuf),
    Cancelled,
    Failed(Code),
}

async fn pick(app: &AppHandle, purpose: Purpose) -> Picked {
    let (sender, receiver) = mpsc::channel();
    match purpose {
        Purpose::Installation => {
            app.dialog()
                .file()
                .set_title("Choose the Skyrim SE installation folder")
                .pick_folder(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        Purpose::Archive => {
            app.dialog()
                .file()
                .set_title("Choose a mod archive")
                .add_filter("ZIP archive", &["zip"])
                .pick_file(move |selected| {
                    let _ = sender.send(selected);
                });
        }
    }

    // The dialog callback runs on the main thread; waiting on a blocking pool
    // thread keeps the async command off the UI thread without a busy loop.
    let selected =
        tauri::async_runtime::spawn_blocking(move || receiver.recv().ok().flatten()).await;
    match selected {
        Ok(Some(file)) => match file.into_path() {
            Ok(path) => Picked::Path(path),
            Err(_) => Picked::Failed(Code::InvalidPath),
        },
        Ok(None) => Picked::Cancelled,
        Err(_) => Picked::Failed(Code::InvalidPath),
    }
}

fn finish_pick(
    app: &AppHandle,
    purpose: Purpose,
    picked: Picked,
) -> Envelope<Option<SelectionDto>> {
    let path = match picked {
        Picked::Path(path) => path,
        Picked::Cancelled => return Envelope::ok(None),
        Picked::Failed(code) => return Envelope::error(WireError::new(code)),
    };
    let label = label(&path);
    let state = app.state::<DesktopState>();
    match state.remember(purpose, path) {
        Ok(selection_id) => Envelope::ok(Some(SelectionDto {
            selection_id: selection_id.to_string(),
            label,
        })),
        Err(error) => Envelope::error(error),
    }
}

fn label(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("selection")
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> (tempfile::TempDir, DesktopState) {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        (dir, state)
    }

    #[test]
    fn status_result_decodes_into_the_frozen_dto() {
        let (_dir, state) = state();
        let envelope: Envelope<WorkspaceStatus> =
            state.dispatch(Request::new(Op::Status, json!({})));
        let status = match envelope {
            Envelope::Ok { result } => result,
            Envelope::Error { error } => panic!("status failed: {}", error.code.as_str()),
        };
        // Unconfigured, so no profile projection is offered and the reason is
        // typed instead of a seeded SQL profile.
        assert!(status.profile.is_none());
        assert!(status.active_profile_id.is_none());
        assert!(status.profile_error.is_none());
        assert!(status.installation.is_none());
    }

    #[test]
    fn setup_refuses_a_renderer_supplied_path_as_a_handle() {
        let (_dir, state) = state();
        let envelope: Envelope<WorkspaceStatus> = state.dispatch(Request::new(
            Op::Setup,
            json!({ "selectionId": "/tmp/a-renderer-path" }),
        ));
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a raw path must not be accepted as a handle"),
        }
    }

    #[test]
    fn unavailable_restore_keeps_its_typed_blocker() {
        let (_dir, state) = state();
        let envelope: Envelope<RestoreResult> =
            state.dispatch(Request::new(Op::Restore, json!({ "installationId": "1" })));
        match envelope {
            Envelope::Error { error } => {
                assert_eq!(error.code, Code::TargetUnavailable);
                assert_eq!(error.detail, None);
            }
            Envelope::Ok { .. } => panic!("restore must not simulate success"),
        }
    }

    #[test]
    fn recover_without_a_bound_root_is_a_typed_refusal() {
        let (_dir, state) = state();
        let envelope: Envelope<Option<Operation>> =
            state.dispatch(Request::new(Op::Recover, json!({ "installationId": "1" })));
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::TargetUnavailable),
            Envelope::Ok { .. } => panic!("recover must not simulate a clean unbound root"),
        }
    }

    #[test]
    fn list_installations_on_an_empty_catalog_is_empty() {
        let (_dir, state) = state();
        let envelope: Envelope<Vec<ListedInstallation>> =
            state.dispatch(Request::new(Op::ListInstallations, json!({})));
        match envelope {
            Envelope::Ok { result } => assert!(result.is_empty()),
            Envelope::Error { error } => panic!("list failed: {}", error.code.as_str()),
        }
    }

    #[test]
    fn unknown_installation_and_profile_ids_are_typed_refusals() {
        let (_dir, state) = state();
        let selected: Envelope<WorkspaceStatus> = state.dispatch(Request::new(
            Op::SelectInstallation,
            json!({ "installationId": "1" }),
        ));
        match selected {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("an unknown installation must not be selected"),
        }

        let profile: Envelope<ProfileView> = state.dispatch(Request::new(
            Op::ProfileView,
            json!({ "profileId": "1" }),
        ));
        match profile {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("an unknown profile must not be read"),
        }

        let edit: Envelope<ProfileView> = state.dispatch(Request::new(
            Op::EditModlist,
            json!({
                "profileId": "1",
                "at": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
                "edit": { "kind": "set_enabled", "memberIds": ["2"], "enabled": true },
            }),
        ));
        match edit {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("an unknown profile must not be edited"),
        }
    }
}
