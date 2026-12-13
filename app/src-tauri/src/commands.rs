use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;

use marduk_workspace::{
    Code, ConfigBindPreview, ConfigBindRequest, ConfigBindReviewDto, ConfigCounts, ConfigError,
    ConfigProjectCountsDto, ConfigProjectPreview, ConfigProjectRequest, ConfigProjectReviewDto,
    Envelope, ExternalLaunchPreview, ExternalLaunchRequest, ExternalLaunchReviewDto,
    ExternalPlayError, ExternalProgram, FileIndexRequest, FileIndexView, FileMapExport,
    FileMapExportRequest, FileMutationApplied, FileMutationApplyRequest, FileMutationPreview,
    FileMutationPreviewRequest, FilePreview, FilePreviewRequest, GameCapabilities,
    GameConfigStatusDto, GameStartedDto, GroupApplyRequest, GroupPreview, GroupPreviewRequest,
    GroupPublished, InstallationScan, InstallerApply, InstallerClosed, InstallerOptionId,
    InstallerPreview, InstallerSession, LaunchDiscard, LaunchIntent, LaunchRecord, LaunchTool,
    ListedInstallation, Op, Opened, Operation, OverwriteApplied, OverwriteApplyRequest,
    OverwriteListRequest, OverwritePreview, OverwritePreviewRequest, OverwriteView, PluginView,
    Prepared, Preview, ProfileHeader, ProfileTransferApplyRequest, ProfileTransferOutcome,
    ProfileTransferPreview, ProfileTransferPreviewRequest, ProfileView, Progress, Purpose,
    ReconfigureDestinationDto, ReconfigurePreview, ReconfigureResult, RemovedProfile, Request,
    RestoreResult, SaveChangeApplied, SaveChangeApplyRequest, SaveChangePreview,
    SaveChangePreviewRequest, SaveEntriesRequest, SaveEntriesView, SaveLocationsView, SaveScope,
    SelectionDto, SelectionId, Snapshot, SupportClearResult, SupportExportHistory,
    SupportExportPreview, SupportExported, SupportSnapshot, UnresolvedLaunch, WireError, Workspace,
    WorkspaceStatus, external_program_identity,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::{DialogExt, FilePath};

/// Decode one desktop argument payload into its request type. A request payload
/// is a JSON object: serde's sequence forms would otherwise bind positional
/// elements to struct fields, and a tagged enum would consume the first element
/// as its tag (which is how `["rebind","7"]` decoded). A non-object or serde
/// failure is the client's `InvalidRequest`; it is never a storage fault.
fn decode_args<T: DeserializeOwned>(value: serde_json::Value) -> Result<T, WireError> {
    if !value.is_object() {
        return Err(WireError::new(Code::InvalidRequest));
    }
    serde_json::from_value(value).map_err(|_| WireError::new(Code::InvalidRequest))
}

/// Decode or answer the command with the refusal envelope. `?` cannot be used:
/// the command returns `Envelope<T>`, which is not a `Try` type.
macro_rules! decode_args {
    ($ty:ty, $value:expr) => {
        match decode_args::<$ty>($value) {
            Ok(args) => args,
            Err(error) => return Envelope::error(error),
        }
    };
}

/// Shared desktop state. The catalog root is resolved once by
/// `marduk_workspace::app_data_root()`; no client input can change it.
pub struct DesktopState {
    app_data: PathBuf,
    games: std::sync::OnceLock<Vec<GameCapabilities>>,
    /// The bundled USVFS runtime directory, resolved from the packaged
    /// resources. `None` on a platform without the Windows route.
    usvfs_artifacts: Option<PathBuf>,
    workspace: Mutex<Option<Workspace>>,
    /// The one destination returned by the support export picker. A preview
    /// accepts only this exact spelling and consumes it.
    support_export_destination: Mutex<Option<String>>,
    /// Opaque OpenMW reviews. Always locked while the workspace guard is held,
    /// so a preview and its apply cannot interleave.
    game_reviews: Mutex<GameReviews>,
    archive_drop: Mutex<ArchiveDrop>,
}

#[derive(Default)]
struct ArchiveDrop {
    id: u64,
    paths: std::collections::VecDeque<PathBuf>,
}

/// The desktop status projection. It is the workspace struct itself: the
/// durable transfer receipts and catalogue refusals are modelled there, so the
/// renderer cannot receive a status that omits them.
pub type WorkspaceStatusDto = WorkspaceStatus;

impl DesktopState {
    pub fn new(app_data: PathBuf, usvfs_artifacts: Option<PathBuf>) -> Self {
        Self {
            app_data,
            games: std::sync::OnceLock::new(),
            usvfs_artifacts,
            workspace: Mutex::new(None),
            support_export_destination: Mutex::new(None),
            game_reviews: Mutex::new(GameReviews::default()),
            archive_drop: Mutex::new(ArchiveDrop::default()),
        }
    }

    /// Record the exact destination text the native picker returned.
    fn remember_support_export(&self, destination: String) {
        if let Ok(mut pending) = self.support_export_destination.lock() {
            *pending = Some(destination);
        }
    }

    /// Consume the picker authorization only when the request names exactly
    /// the recorded destination. Any other spelling (or a second use) is
    /// refused before a plan exists.
    fn take_support_export(&self, destination: &str) -> bool {
        match self.support_export_destination.lock() {
            Ok(mut pending) => pending.take().as_deref() == Some(destination),
            Err(_) => false,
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
        let outcome = run(workspace);
        // A command such as setup or select_installation may have changed the
        // selected installation; review applies must then refuse even if the
        // old installation is selected again later.
        self.observe_game_selection(workspace);
        match outcome {
            Envelope::Ok { result } => match serde_json::from_value::<T>(result) {
                Ok(dto) => Envelope::ok(dto),
                Err(_) => Envelope::error(WireError::new(Code::Storage)),
            },
            Envelope::Error { error } => Envelope::error(error),
        }
    }

    fn observe_game_selection(&self, workspace: &mut Workspace) {
        let selection = selected_config_scope(workspace);
        if let Ok(mut reviews) = self.game_reviews.lock() {
            reviews.observe(selection);
        }
    }

    fn remember(&self, purpose: Purpose, path: PathBuf) -> Result<SelectionId, WireError> {
        self.remember_for(purpose, None, path)
    }

    fn remember_for(
        &self,
        purpose: Purpose,
        game_key: Option<&str>,
        path: PathBuf,
    ) -> Result<SelectionId, WireError> {
        let mut guard = self.open_workspace()?;
        let Some(workspace) = guard.as_mut() else {
            return Err(WireError::new(Code::Storage));
        };
        workspace.remember_selection_for(purpose, game_key, path)
    }

    fn add_launch_tool(
        &self,
        installation_id: &str,
        name: &str,
        selection_id: &str,
    ) -> Envelope<LaunchTool> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        let selection = match SelectionId::parse(selection_id) {
            Ok(selection) => selection,
            Err(error) => return Envelope::error(error),
        };
        self.with_workspace(|workspace| {
            match workspace.add_launch_tool_from_selection(installation, name.to_owned(), selection)
            {
                Ok(tool) => match serde_json::to_value(tool) {
                    Ok(value) => Envelope::ok(value),
                    Err(_) => Envelope::error(WireError::new(Code::Storage)),
                },
                Err(error) => Envelope::error(error),
            }
        })
    }

    fn tool_actions(&self, installation_id: &str) -> Envelope<Vec<String>> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        self.with_workspace(|workspace| match workspace.tool_actions(installation) {
            Ok(actions) => Envelope::ok(serde_json::json!(actions)),
            Err(error) => Envelope::error(error),
        })
    }

    fn restore_re_pak(&self, installation_id: &str) -> Envelope<usize> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        self.with_workspace(
            |workspace| match workspace.re_pak_restore_for(installation) {
                Ok(restored) => Envelope::ok(serde_json::json!(restored)),
                Err(error) => Envelope::error(error),
            },
        )
    }

    /// Keep the picked engine for later Play presses. A file that cannot be
    /// fingerprinted is not remembered; the launch preview refuses it instead.
    fn remember_external_program(&self, program: ExternalProgram) {
        if let Ok(mut reviews) = self.game_reviews.lock() {
            reviews.program = Some(program);
        }
    }
}

// Workspace commands are async so the single workspace mutex and its disk I/O
// run on Tauri's async runtime, never on the main thread that owns the window.
#[tauri::command]
pub async fn pick_installation(
    app: AppHandle,
    game_key: Option<String>,
) -> Envelope<Option<SelectionDto>> {
    let picked = pick(&app, Purpose::Installation).await;
    finish_pick(&app, Purpose::Installation, game_key.as_deref(), picked)
}

#[tauri::command]
pub async fn pick_archive(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick(&app, Purpose::Archive).await;
    finish_pick(&app, Purpose::Archive, None, picked)
}

pub(crate) fn notify_archive_drop(
    window: &tauri::Window,
    paths: &[PathBuf],
    position: &tauri::PhysicalPosition<f64>,
) {
    let state = window.state::<DesktopState>();
    let Ok(scale) = window.scale_factor() else {
        return;
    };
    if paths.is_empty() || paths.len() > 32 {
        return;
    }
    let batch_id = {
        let Ok(mut batch) = state.archive_drop.lock() else {
            return;
        };
        if !batch.paths.is_empty() {
            return;
        }
        batch.id += 1;
        batch.paths.extend(paths.iter().cloned());
        batch.id.to_string()
    };
    let (x, y) = archive_drop_css_position(*position, scale);
    if window
        .emit_to(
            window.label(),
            "archive-drop",
            serde_json::json!({
                "batchId": batch_id,
                "x": x,
                "y": y,
            }),
        )
        .is_err()
        && let Ok(mut batch) = state.archive_drop.lock()
    {
        batch.paths.clear();
    }
}

fn archive_drop_css_position(position: tauri::PhysicalPosition<f64>, scale: f64) -> (f64, f64) {
    // Wry forwards GTK widget coordinates already in logical pixels.
    let divisor = if cfg!(target_os = "linux") {
        1.0
    } else {
        scale
    };
    (position.x / divisor, position.y / divisor)
}

#[tauri::command(async)]
pub fn archive_drop_next(app: AppHandle, batch_id: String) -> Envelope<Option<SelectionDto>> {
    let state = app.state::<DesktopState>();
    let path = match state.archive_drop.lock() {
        Ok(mut batch) if batch.id.to_string() == batch_id => batch.paths.pop_front(),
        Ok(_) => None,
        Err(_) => return Envelope::error(WireError::new(Code::Storage)),
    };
    let picked = match path {
        Some(path) if path.is_file() => Picked::Path(path),
        Some(_) => Picked::Failed(Code::InvalidPath),
        None => Picked::Cancelled,
    };
    finish_pick(&app, Purpose::Archive, None, picked)
}

#[tauri::command(async)]
pub fn archive_drop_cancel(
    batch_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::Discarded> {
    let Ok(mut batch) = state.archive_drop.lock() else {
        return Envelope::error(WireError::new(Code::Storage));
    };
    if batch.id.to_string() == batch_id {
        batch.paths.clear();
    }
    Envelope::ok(marduk_workspace::Discarded { discarded: true })
}

/// Choose a directory that does not exist yet for a relocation. An existing
/// path is refused as a collision; the command never binds or creates it.
/// The path stays in Rust and is returned only as a one-use selection handle.
#[tauri::command]
pub async fn pick_relocate_destination(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick_new_location(&app).await;
    let path = match picked {
        Picked::Path(path) => path,
        Picked::Cancelled => return Envelope::ok(None),
        Picked::Failed(code) => return Envelope::error(WireError::new(code)),
    };
    if path.file_name().is_none_or(|name| name.is_empty()) {
        return Envelope::error(WireError::new(Code::InvalidPath));
    }
    match path.try_exists() {
        Ok(false) => finish_pick(&app, Purpose::Relocate, None, Picked::Path(path)),
        Ok(true) => Envelope::error(WireError::new(Code::TargetCollision)),
        Err(_) => Envelope::error(WireError::new(Code::InvalidPath)),
    }
}

/// The only support export destination source. The save dialog returns one
/// absolute path; it writes nothing and does not bind a plan.
#[tauri::command]
pub async fn pick_support_export_destination(app: AppHandle) -> Envelope<Option<String>> {
    match pick_support_export(&app).await {
        Picked::Path(path) => match path.to_str() {
            Some(text) => {
                let text = text.to_owned();
                app.state::<DesktopState>()
                    .remember_support_export(text.clone());
                Envelope::ok(Some(text))
            }
            None => Envelope::error(WireError::new(Code::InvalidPath)),
        },
        Picked::Cancelled => Envelope::ok(None),
        Picked::Failed(code) => Envelope::error(WireError::new(code)),
    }
}

#[tauri::command(async)]
pub fn game_reconfigure_preview(
    installation_id: String,
    at: String,
    destination: Value,
    state: State<'_, DesktopState>,
) -> Envelope<ReconfigurePreview> {
    reconfigure_preview(&state, installation_id, at, destination)
}

/// The desktop preview boundary. A picker handle is validated and normalized
/// here; the workspace decodes the canonical request once.
fn reconfigure_preview(
    state: &DesktopState,
    installation_id: String,
    at: String,
    destination: Value,
) -> Envelope<ReconfigurePreview> {
    // The desktop wire carries handles only; raw path spellings stay on the CLI.
    // The picker's DTO carries only a handle while the workspace type also
    // accepts a path. With the object gate in `decode_args`, the reserialization
    // below is inert defence kept for rollback value: if the gate is reverted it
    // projects the narrower handle shape instead of forwarding the raw value.
    let destination = decode_args!(ReconfigureDestinationDto, destination);
    let destination = match serde_json::to_value(destination) {
        Ok(destination) => destination,
        Err(_) => return Envelope::error(WireError::new(Code::InvalidRequest)),
    };
    state.dispatch(Request::game_reconfigure_preview(
        &installation_id,
        &at,
        destination,
    ))
}

#[tauri::command(async)]
pub fn game_reconfigure_apply(
    installation_id: String,
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ReconfigureResult> {
    state.dispatch(Request::game_reconfigure_apply(&installation_id, &plan_id))
}

#[cfg(test)]
mod reconfigure_destination_tests {
    use super::*;

    #[test]
    fn review_destination_round_trips_the_picker_handle() {
        let destination = ReconfigureDestinationDto::Rebind {
            selection_id: "7".to_owned(),
        };
        assert_eq!(
            serde_json::to_value(&destination).expect("destination serializes"),
            serde_json::json!({ "kind": "rebind", "selectionId": "7" })
        );
        let decoded: ReconfigureDestinationDto =
            serde_json::from_value(serde_json::json!({ "kind": "relocate", "selectionId": "9" }))
                .expect("a reviewed destination deserializes");
        assert!(matches!(
            decoded,
            ReconfigureDestinationDto::Relocate { selection_id } if selection_id == "9"
        ));
    }

    #[test]
    fn review_destination_refuses_an_unknown_kind_and_extra_fields() {
        assert!(
            serde_json::from_value::<ReconfigureDestinationDto>(
                serde_json::json!({ "kind": "move", "selectionId": "7" })
            )
            .is_err(),
            "an unknown kind must be refused"
        );
        assert!(
            serde_json::from_value::<ReconfigureDestinationDto>(
                serde_json::json!({ "kind": "rebind", "selectionId": "7", "path": "/tmp/x" })
            )
            .is_err(),
            "a raw path field must be refused"
        );
    }

    #[test]
    fn a_raw_path_destination_is_refused_before_the_workspace_opens() {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        // The security test forbids a `gameDir` payload literal in this file,
        // so the negative case names the field as data.
        let destination = serde_json::Value::Object(serde_json::Map::from_iter([
            ("kind".to_owned(), serde_json::json!("rebind")),
            ("gameDir".to_owned(), serde_json::json!("/tmp/x")),
        ]));
        let envelope = reconfigure_preview(&state, "1".to_owned(), "0".repeat(64), destination);
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a raw path must not reach dispatch"),
        }
        assert_eq!(
            dir.path().read_dir().unwrap().count(),
            0,
            "the refusal must not open the workspace"
        );
    }

    #[test]
    fn a_sequence_destination_cannot_become_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        // The object gate refuses this sequence before normalization, so the
        // test pins the gate, not a forward-unchanged path: serde would read the
        // second element into the DTO's single `selectionId` field, and
        // forwarded unchanged the workspace's two-field variant would read it as
        // its raw path field.
        let envelope = reconfigure_preview(
            &state,
            "1".to_owned(),
            "0".repeat(64),
            serde_json::json!(["rebind", "/tmp/x"]),
        );
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a raw path must not reach the workspace as a handle"),
        }
    }

    #[test]
    fn a_handle_sequence_is_refused_before_workspace_opens() {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        let envelope = reconfigure_preview(
            &state,
            "1".to_owned(),
            "0".repeat(64),
            serde_json::json!(["rebind", "7"]),
        );
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a sequence payload must not reach dispatch"),
        }
        assert_eq!(
            dir.path().read_dir().unwrap().count(),
            0,
            "the refusal must not open the workspace"
        );
    }

    #[test]
    fn an_accepted_destination_reaches_dispatch() {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        let envelope = reconfigure_preview(
            &state,
            "1".to_owned(),
            "0".repeat(64),
            serde_json::json!({ "kind": "rebind", "selectionId": "7" }),
        );
        match envelope {
            // The catalog has no installation 1, so dispatch refuses by its own
            // rule after the boundary forwards the handle.
            Envelope::Error { error } => assert_eq!(error.code, Code::TargetUnavailable),
            Envelope::Ok { .. } => panic!("no installation exists to review"),
        }
    }
}

#[cfg(test)]
mod decode_args_tests {
    use super::*;

    /// Mirrors a command: the macro's refusal arm ends the function with the
    /// error envelope.
    fn decode_file_index(value: serde_json::Value) -> Envelope<FileIndexRequest> {
        let args = decode_args!(FileIndexRequest, value);
        Envelope::ok(args)
    }

    #[test]
    fn a_complete_payload_decodes() {
        let args = decode_args::<FileIndexRequest>(serde_json::json!({
            "installationId": "3",
            "profileId": "4",
        }))
        .expect("a complete payload decodes");
        assert_eq!(args.installation_id, "3");
    }

    #[test]
    fn decode_args_maps_a_serde_failure_to_invalid_request() {
        let error = decode_args::<FileIndexRequest>(serde_json::json!({
            "installationId": 3,
            "profileId": "4",
        }))
        .expect_err("a wrong field type must be refused");
        assert_eq!(error.code, Code::InvalidRequest);
    }

    #[test]
    fn a_sequence_payload_is_refused() {
        let envelope = decode_file_index(serde_json::json!(["1", "2"]));
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a sequence payload must not decode"),
        }
    }

    #[test]
    fn a_malformed_command_payload_returns_the_refusal_envelope() {
        let envelope = decode_file_index(serde_json::json!({
            "installationId": 3,
            "profileId": "4",
        }));
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a wrong field type must not decode"),
        }
    }
}

#[tauri::command(async)]
pub fn register_game(
    selection_id: String,
    game_key: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<WorkspaceStatusDto> {
    match game_key.as_deref() {
        Some(game_key) => {
            state.dispatch(Request::setup_from_selection_for(&selection_id, game_key))
        }
        None => state.dispatch(Request::setup_from_selection(&selection_id)),
    }
}

#[tauri::command(async)]
pub fn status(state: State<'_, DesktopState>) -> Envelope<WorkspaceStatusDto> {
    state.dispatch(Request::status())
}

/// The declared catalogue. It takes no arguments and needs no installation or
/// selection. This read does not open the workspace.
#[tauri::command(async)]
pub fn games(state: State<'_, DesktopState>) -> Envelope<Vec<GameCapabilities>> {
    Envelope::ok(
        state
            .games
            .get_or_init(|| marduk_workspace::game_catalog_at(&state.app_data))
            .clone(),
    )
}

/// Read Steam's observations and mint one-use handles for the candidates.
/// Nothing is registered or selected.
#[tauri::command(async)]
pub fn scan_installations(
    game_key: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<InstallationScan> {
    match game_key.as_deref() {
        Some(game_key) => state.dispatch(Request::scan_installations_for(game_key)),
        None => state.dispatch(Request::scan_installations()),
    }
}

#[tauri::command(async)]
pub fn list_installations(state: State<'_, DesktopState>) -> Envelope<Vec<ListedInstallation>> {
    state.dispatch(Request::list_installations())
}

#[tauri::command(async)]
pub fn select_installation(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<WorkspaceStatusDto> {
    state.dispatch(Request::select_installation(&installation_id))
}

#[tauri::command(async)]
pub fn list_profiles(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Vec<ProfileHeader>> {
    state.dispatch(Request::list_profiles(&installation_id))
}

#[tauri::command(async)]
pub fn profile_view(profile_id: String, state: State<'_, DesktopState>) -> Envelope<ProfileView> {
    state.dispatch(Request::profile_view(&profile_id))
}

#[tauri::command(async)]
pub fn select_profile(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::select_profile(&installation_id, &profile_id))
}

#[tauri::command(async)]
pub fn create_profile(
    installation_id: String,
    name: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::create_profile(&installation_id, &name))
}

#[tauri::command(async)]
pub fn copy_profile(
    profile_id: String,
    name: String,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::copy_profile(&profile_id, &name))
}

#[tauri::command(async)]
pub fn edit_profile(
    profile_id: String,
    at: String,
    patch: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileHeader> {
    state.dispatch(Request::edit_profile(&profile_id, &at, patch))
}

#[tauri::command(async)]
pub fn remove_profile(
    profile_id: String,
    at: String,
    state: State<'_, DesktopState>,
) -> Envelope<RemovedProfile> {
    state.dispatch(Request::remove_profile(&profile_id, &at))
}

#[tauri::command(async)]
pub fn edit_modlist(
    profile_id: String,
    at: String,
    edit: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileView> {
    state.dispatch(Request::edit_modlist(&profile_id, &at, edit))
}

#[tauri::command(async)]
pub fn group_preview(
    installation_id: String,
    change: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<GroupPreview> {
    let args = decode_args!(
        GroupPreviewRequest,
        serde_json::json!({
            "installationId": installation_id,
            "change": change,
        })
    );
    state.dispatch(Request::group_preview(&args))
}

#[tauri::command(async)]
pub fn group_apply(
    installation_id: String,
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<GroupPublished> {
    let args = decode_args!(
        GroupApplyRequest,
        serde_json::json!({
            "installationId": installation_id,
            "planId": plan_id,
        })
    );
    state.dispatch(Request::group_apply(&args))
}

#[tauri::command(async)]
pub fn profile_transfer_preview(
    installation_id: String,
    transfer: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileTransferPreview> {
    let args = decode_args!(
        ProfileTransferPreviewRequest,
        serde_json::json!({
            "installationId": installation_id,
            "transfer": transfer,
        })
    );
    state.dispatch(Request::profile_transfer_preview(&args))
}

#[tauri::command(async)]
pub fn profile_transfer_apply(
    installation_id: String,
    action: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<ProfileTransferOutcome> {
    let args = decode_args!(
        ProfileTransferApplyRequest,
        serde_json::json!({
            "installationId": installation_id,
            "action": action,
        })
    );
    state.dispatch(Request::profile_transfer_apply(&args))
}

#[tauri::command(async)]
pub fn plugin_view(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<PluginView> {
    state.dispatch(Request::plugin_view(&installation_id, &profile_id))
}

#[tauri::command(async)]
pub fn plugin_edit(
    installation_id: String,
    profile_id: String,
    at: String,
    entries: Vec<serde_json::Value>,
    state: State<'_, DesktopState>,
) -> Envelope<PluginView> {
    state.dispatch(Request::plugin_edit(
        &installation_id,
        &profile_id,
        &at,
        entries,
    ))
}

#[tauri::command(async)]
pub fn light_flags_preview(
    request: Value,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::ContentEditPreview> {
    let args = decode_args!(marduk_workspace::LightFlagReviewRequest, request);
    state.dispatch(Request::light_flags_preview(&args))
}

#[tauri::command(async)]
pub fn light_flags_apply(
    installation_id: String,
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::ContentEditApplied> {
    state.dispatch(Request::light_flags_apply(&installation_id, &plan_id))
}

#[tauri::command(async)]
pub fn groundcover_view(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::GroundcoverPanel> {
    state.dispatch(Request::groundcover_view(&installation_id, &profile_id))
}

#[tauri::command(async)]
pub fn groundcover_edit(
    installation_id: String,
    request: Value,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::GroundcoverView> {
    let args = decode_args!(marduk_workspace::GroundcoverEditRequest, request);
    state.dispatch(Request::groundcover_edit(&installation_id, &args))
}

#[tauri::command(async)]
pub fn archive_view(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::ArchiveView> {
    state.dispatch(Request::archive_view(&installation_id, &profile_id))
}

#[tauri::command(async)]
pub fn file_index(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<FileIndexView> {
    let args = decode_args!(
        FileIndexRequest,
        serde_json::json!({
            "installationId": installation_id,
            "profileId": profile_id,
        })
    );
    state.dispatch(Request::file_index(&args))
}

#[tauri::command(async)]
pub fn file_map_export(
    scope: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<FileMapExport> {
    let args = decode_args!(FileMapExportRequest, serde_json::json!({ "scope": scope }));
    state.dispatch(Request::file_map_export(&args))
}

#[tauri::command(async)]
pub fn file_preview(
    scope: serde_json::Value,
    generation: u64,
    origin: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<FilePreview> {
    let args = decode_args!(
        FilePreviewRequest,
        serde_json::json!({
            "scope": scope,
            "generation": generation,
            "origin": origin,
        })
    );
    state.dispatch(Request::file_preview(&args))
}

#[tauri::command(async)]
pub fn file_mutation_preview(
    scope: serde_json::Value,
    changes: Vec<serde_json::Value>,
    state: State<'_, DesktopState>,
) -> Envelope<FileMutationPreview> {
    let args = decode_args!(
        FileMutationPreviewRequest,
        serde_json::json!({
            "scope": scope,
            "changes": changes,
        })
    );
    state.dispatch(Request::file_mutation_preview(&args))
}

#[tauri::command(async)]
pub fn file_mutation_apply(
    installation_id: String,
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<FileMutationApplied> {
    let args = decode_args!(
        FileMutationApplyRequest,
        serde_json::json!({
            "installationId": installation_id,
            "planId": plan_id,
        })
    );
    state.dispatch(Request::file_mutation_apply(&args))
}

#[tauri::command(async)]
pub fn open_folder(
    kind: String,
    installation_id: Option<String>,
    profile_id: Option<String>,
    mod_id: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<Opened> {
    state.dispatch(Request::open_folder(
        &kind,
        installation_id.as_deref(),
        profile_id.as_deref(),
        mod_id.as_deref(),
    ))
}

#[tauri::command(async)]
pub fn import_preview(
    selection_id: String,
    profile_id: String,
    at_revision: String,
    target: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<Prepared> {
    state.dispatch(Request::import_preview(
        Some(&selection_id),
        None,
        &profile_id,
        &at_revision,
        target,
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
    state.dispatch(Request::reinstall_preview(
        Some(&selection_id),
        None,
        &profile_id,
        &at_revision,
        &member_id,
    ))
}

#[tauri::command(async)]
pub fn import_discard(
    import_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<marduk_workspace::Discarded> {
    state.dispatch(Request::import_discard(&import_id))
}

#[tauri::command(async)]
pub fn import_apply(import_id: String, state: State<'_, DesktopState>) -> Envelope<Snapshot> {
    state.dispatch(Request::import_apply(&import_id))
}

#[tauri::command(async)]
pub fn order(
    at_revision: String,
    member_ids: Vec<String>,
    state: State<'_, DesktopState>,
) -> Envelope<Snapshot> {
    state.dispatch(Request::order(&at_revision, member_ids))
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
    state.dispatch(Request::deploy_preview(&at_revision, &mode, settings))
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
    state.dispatch_streaming(Request::deploy_apply(&plan_id), &on_progress)
}

#[tauri::command(async)]
pub fn restore(
    installation_id: String,
    on_progress: Channel<Progress>,
    state: State<'_, DesktopState>,
) -> Envelope<RestoreResult> {
    state.dispatch_streaming(Request::restore(&installation_id), &on_progress)
}

/// Reconcile work recorded before an interrupted apply or restore. Returns the
/// recorded operation, or `None` when nothing is pending.
#[tauri::command(async)]
pub fn recover(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Option<Operation>> {
    state.dispatch(Request::recover(&installation_id))
}

#[tauri::command(async)]
pub fn operation(operation_id: String, state: State<'_, DesktopState>) -> Envelope<Operation> {
    state.dispatch(Request::operation(&operation_id))
}

#[tauri::command(async)]
pub fn launch_preview(
    installation_id: String,
    at_revision: String,
    executable_kind: String,
    executable_id: Option<String>,
    arguments: Option<Vec<String>>,
    state: State<'_, DesktopState>,
) -> Envelope<LaunchIntent> {
    state.dispatch(Request::launch_preview_with_arguments(
        &installation_id,
        &at_revision,
        &executable_kind,
        executable_id.as_deref(),
        &arguments.unwrap_or_default(),
    ))
}

#[tauri::command(async)]
pub fn launch_tools(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Vec<LaunchTool>> {
    state.dispatch(Request::launch_tools(&installation_id))
}

#[tauri::command(async)]
pub fn launch_tool_add(
    installation_id: String,
    name: String,
    selection_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<LaunchTool> {
    state.add_launch_tool(&installation_id, &name, &selection_id)
}

#[tauri::command(async)]
pub fn tool_actions(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Vec<String>> {
    state.tool_actions(&installation_id)
}

#[tauri::command(async)]
pub fn re_pak_restore(installation_id: String, state: State<'_, DesktopState>) -> Envelope<usize> {
    state.restore_re_pak(&installation_id)
}

#[tauri::command(async)]
pub fn launch_apply(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::launch_apply(&launch_id))
}

#[tauri::command(async)]
pub fn launch_status(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::launch_status(&launch_id))
}

#[tauri::command(async)]
pub fn launch_list(
    installation_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<Vec<UnresolvedLaunch>> {
    state.dispatch(Request::launch_list(&installation_id))
}

#[tauri::command(async)]
pub fn launch_cleanup(launch_id: String, state: State<'_, DesktopState>) -> Envelope<LaunchRecord> {
    state.dispatch(Request::launch_cleanup(&launch_id))
}

#[tauri::command(async)]
pub fn overwrite_list(
    request: OverwriteListRequest,
    state: State<'_, DesktopState>,
) -> Envelope<OverwriteView> {
    state.dispatch(Request::new(Op::OverwriteList, serde_json::json!(request)))
}

#[tauri::command(async)]
pub fn overwrite_change_preview(
    request: OverwritePreviewRequest,
    state: State<'_, DesktopState>,
) -> Envelope<OverwritePreview> {
    state.dispatch(Request::new(
        Op::OverwriteChangePreview,
        serde_json::json!(request),
    ))
}

#[tauri::command(async)]
pub fn overwrite_change_apply(
    request: OverwriteApplyRequest,
    state: State<'_, DesktopState>,
) -> Envelope<OverwriteApplied> {
    state.dispatch(Request::new(
        Op::OverwriteChangeApply,
        serde_json::json!(request),
    ))
}

#[tauri::command(async)]
pub fn launch_discard(
    launch_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<LaunchDiscard> {
    state.dispatch(Request::launch_discard(&launch_id))
}

#[tauri::command(async)]
pub fn installer_open(
    selection_id: Option<String>,
    archive: Option<String>,
    profile_id: String,
    at: String,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerSession> {
    state.dispatch(Request::installer_open(
        selection_id.as_deref(),
        archive.as_deref(),
        &profile_id,
        &at,
    ))
}

#[tauri::command(async)]
pub fn installer_get(
    session_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerSession> {
    state.dispatch(Request::installer_get(&session_id))
}

#[tauri::command(async)]
pub fn installer_update(
    session_id: String,
    at: String,
    option: InstallerOptionId,
    desired: bool,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerSession> {
    state.dispatch(Request::installer_update(
        &session_id,
        &at,
        option.step,
        option.group,
        option.option,
        desired,
    ))
}

#[tauri::command(async)]
pub fn installer_resume(
    profile_id: String,
    draft_id: String,
    selection_id: Option<String>,
    archive: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerSession> {
    state.dispatch(Request::installer_resume(
        &profile_id,
        &draft_id,
        selection_id.as_deref(),
        archive.as_deref(),
    ))
}

#[tauri::command(async)]
pub fn installer_preview(
    session_id: String,
    at: String,
    targets: Vec<serde_json::Value>,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerPreview> {
    state.dispatch(Request::installer_preview(&session_id, &at, targets))
}

#[tauri::command(async)]
pub fn installer_apply(
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerApply> {
    state.dispatch(Request::installer_apply(&plan_id))
}

#[tauri::command(async)]
pub fn installer_close(
    session_id: String,
    at: String,
    state: State<'_, DesktopState>,
) -> Envelope<InstallerClosed> {
    state.dispatch(Request::installer_close(&session_id, &at))
}

#[tauri::command(async)]
pub fn save_locations(
    scope: serde_json::Value,
    state: State<'_, DesktopState>,
) -> Envelope<SaveLocationsView> {
    let scope = decode_args!(SaveScope, scope);
    state.dispatch(Request::save_locations(&scope))
}

#[tauri::command(async)]
pub fn save_entries(
    scope: serde_json::Value,
    location: String,
    state: State<'_, DesktopState>,
) -> Envelope<SaveEntriesView> {
    let args = decode_args!(
        SaveEntriesRequest,
        serde_json::json!({
            "scope": scope,
            "location": location,
        })
    );
    state.dispatch(Request::save_entries(&args))
}

#[tauri::command(async)]
pub fn save_change_preview(
    scope: serde_json::Value,
    changes: Vec<serde_json::Value>,
    state: State<'_, DesktopState>,
) -> Envelope<SaveChangePreview> {
    let args = decode_args!(
        SaveChangePreviewRequest,
        serde_json::json!({
            "scope": scope,
            "changes": changes,
        })
    );
    state.dispatch(Request::save_change_preview(&args))
}

#[tauri::command(async)]
pub fn save_change_apply(
    installation_id: String,
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<SaveChangeApplied> {
    let args = decode_args!(
        SaveChangeApplyRequest,
        serde_json::json!({
            "installationId": installation_id,
            "planId": plan_id,
        })
    );
    state.dispatch(Request::save_change_apply(&args))
}

#[tauri::command(async)]
pub fn support_snapshot(state: State<'_, DesktopState>) -> Envelope<SupportSnapshot> {
    state.dispatch(Request::support_snapshot())
}

#[tauri::command(async)]
pub fn support_export_preview(
    snapshot_id: String,
    destination: String,
    state: State<'_, DesktopState>,
) -> Envelope<SupportExportPreview> {
    support_export_preview_authorized(&state, snapshot_id, destination)
}

/// The desktop preview boundary. The renderer may name only the exact path the
/// native picker returned, and the authorization is consumed by one preview.
fn support_export_preview_authorized(
    state: &DesktopState,
    snapshot_id: String,
    destination: String,
) -> Envelope<SupportExportPreview> {
    if !state.take_support_export(&destination) {
        return Envelope::error(WireError::new(Code::InvalidRequest));
    }
    state.dispatch(Request::support_export_preview(&snapshot_id, &destination))
}

#[tauri::command(async)]
pub fn support_export_apply(
    plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<SupportExported> {
    state.dispatch(Request::support_export_apply(&plan_id))
}

#[tauri::command(async)]
pub fn support_exports(state: State<'_, DesktopState>) -> Envelope<SupportExportHistory> {
    state.dispatch(Request::support_exports())
}

#[tauri::command(async)]
pub fn support_clear(state: State<'_, DesktopState>) -> Envelope<SupportClearResult> {
    state.dispatch(Request::support_clear())
}

#[derive(Clone, Copy)]
enum GamePick {
    #[cfg(test)]
    Installation,
    Config,
    Program,
    /// A tool executable shares the external-program handle purpose but must
    /// not replace the game program remembered for external Play.
    ToolProgram,
}

impl GamePick {
    fn purpose(self) -> Purpose {
        match self {
            #[cfg(test)]
            Self::Installation => Purpose::ConfigInstallation,
            Self::Config => Purpose::GameConfig,
            Self::Program | Self::ToolProgram => Purpose::ExternalProgram,
        }
    }
}

/// One reviewed config binding, held until Apply or replacement.
struct ConfigBindPlan {
    plan_id: String,
    installation_id: u64,
    generation: u64,
    review: ConfigBindPreview,
}

struct ConfigProjectPlan {
    plan_id: String,
    installation_id: u64,
    generation: u64,
    review: ConfigProjectPreview,
    #[cfg(test)]
    counts: ConfigProjectCountsDto,
}

struct ExternalLaunchPlan {
    plan_id: String,
    installation_id: u64,
    generation: u64,
    review: ExternalLaunchPreview,
}

/// The process-local OpenMW reviews. One slot per kind bounds memory: a new
/// preview replaces an unconsumed one of the same kind.
///
/// `generation` advances on each actual selection change (including an A→B→A
/// round trip), and every plan records the generation current at preview time.
/// An apply from a different generation is `StalePlan` even when the selected
/// installation id matches again.
#[derive(Default)]
struct GameReviews {
    next: u64,
    selection: Option<u64>,
    generation: u64,
    bind: Option<ConfigBindPlan>,
    project: Option<ConfigProjectPlan>,
    launch: Option<ExternalLaunchPlan>,
    /// The engine the user picked or last reviewed. Process-local, like the
    /// reviews; `None` means Play must ask for a program.
    program: Option<ExternalProgram>,
}

impl GameReviews {
    fn mint(&mut self) -> String {
        self.next += 1;
        self.next.to_string()
    }

    fn observe(&mut self, selection: Option<u64>) {
        if self.selection != selection {
            self.selection = selection;
            self.generation += 1;
        }
    }

    fn push_bind(&mut self, installation_id: u64, review: ConfigBindPreview) -> String {
        let plan_id = self.mint();
        self.bind = Some(ConfigBindPlan {
            plan_id: plan_id.clone(),
            installation_id,
            generation: self.generation,
            review,
        });
        plan_id
    }

    fn push_project(
        &mut self,
        installation_id: u64,
        review: ConfigProjectPreview,
        #[cfg(test)] counts: ConfigProjectCountsDto,
    ) -> String {
        let plan_id = self.mint();
        self.project = Some(ConfigProjectPlan {
            plan_id: plan_id.clone(),
            installation_id,
            generation: self.generation,
            review,
            #[cfg(test)]
            counts,
        });
        plan_id
    }

    fn push_launch(&mut self, installation_id: u64, review: ExternalLaunchPreview) -> String {
        let plan_id = self.mint();
        self.launch = Some(ExternalLaunchPlan {
            plan_id: plan_id.clone(),
            installation_id,
            generation: self.generation,
            review,
        });
        plan_id
    }

    fn take_bind(&mut self, plan_id: &str) -> Result<ConfigBindPlan, WireError> {
        // A malformed id is a request fault; a well-formed id that does not
        // name the outstanding bind review is stale, and leaves that review
        // intact for its own correct apply.
        let canonical = SelectionId::parse(plan_id)?;
        if self
            .bind
            .as_ref()
            .is_none_or(|plan| plan.plan_id != canonical.to_string())
        {
            return Err(WireError::new(Code::StalePlan));
        }
        Ok(self.bind.take().expect("bind review was just matched"))
    }

    #[cfg(test)]
    fn take_project(&mut self, plan_id: &str) -> Result<ConfigProjectPlan, WireError> {
        let canonical = SelectionId::parse(plan_id)?;
        if self
            .project
            .as_ref()
            .is_none_or(|plan| plan.plan_id != canonical.to_string())
        {
            return Err(WireError::new(Code::StalePlan));
        }
        Ok(self
            .project
            .take()
            .expect("project review was just matched"))
    }

    #[cfg(test)]
    fn take_launch(&mut self, plan_id: &str) -> Result<ExternalLaunchPlan, WireError> {
        let canonical = SelectionId::parse(plan_id)?;
        if self
            .launch
            .as_ref()
            .is_none_or(|plan| plan.plan_id != canonical.to_string())
        {
            return Err(WireError::new(Code::StalePlan));
        }
        Ok(self.launch.take().expect("launch review was just matched"))
    }

    /// Consume the projection and launch reviews as one Play plan. Both ids
    /// are checked before either review is taken, so a mismatched pair leaves
    /// the outstanding reviews intact.
    fn take_play(
        &mut self,
        project_id: &str,
        launch_id: &str,
    ) -> Result<(ConfigProjectPlan, ExternalLaunchPlan), WireError> {
        let project = SelectionId::parse(project_id)?;
        let launch = SelectionId::parse(launch_id)?;
        if self
            .project
            .as_ref()
            .is_none_or(|plan| plan.plan_id != project.to_string())
            || self
                .launch
                .as_ref()
                .is_none_or(|plan| plan.plan_id != launch.to_string())
        {
            return Err(WireError::new(Code::StalePlan));
        }
        Ok((
            self.project
                .take()
                .expect("project review was just matched"),
            self.launch.take().expect("launch review was just matched"),
        ))
    }
}

fn config_error(error: ConfigError) -> WireError {
    match error {
        ConfigError::Refused(code) => WireError::new(code),
        // The path-free remedy stands in for the retained sibling: the renderer
        // never receives a native spelling.
        ConfigError::Uncertain { .. } => WireError::with_message(Code::Io, UNCERTAIN_PLAY_WRITE),
    }
}

/// Combined Play reports an unconfirmed publication without naming the config
/// file: the renderer only knows the installation, so the remedy stays generic.
const UNCERTAIN_PLAY_WRITE: &str = "could not confirm the write; a backup was retained beside the config file; check before retrying";

fn external_play_error(error: ExternalPlayError) -> WireError {
    match error {
        ExternalPlayError::Refused(code) => WireError::new(code),
        ExternalPlayError::Uncertain { .. } => {
            WireError::with_message(Code::Io, UNCERTAIN_PLAY_WRITE)
        }
        // Publication was confirmed; only the process start failed. The
        // renderer must not claim the config was not written.
        ExternalPlayError::NotStarted { code } => WireError::with_message(
            code,
            "the profile config was written, but the game did not start",
        ),
    }
}

fn counts_dto(counts: ConfigCounts) -> ConfigProjectCountsDto {
    ConfigProjectCountsDto {
        data: counts.data,
        content: counts.content,
        groundcover: counts.groundcover,
        fallback_archives: counts.fallback_archives,
    }
}

fn selected_config_installation(workspace: &mut Workspace) -> Result<u64, WireError> {
    workspace
        .game_config_scope()?
        .installation_id
        .ok_or_else(|| WireError::new(Code::StalePlan))
}

/// The selected installation identity, or `None` when the selection is not an
/// OpenMW installation. Used only to advance the process-local review
/// generation; a scope read failure leaves the previous generation in place.
fn selected_config_scope(workspace: &mut Workspace) -> Option<u64> {
    workspace
        .game_config_scope()
        .ok()
        .and_then(|scope| scope.installation_id)
}

fn parse_review_id(value: &str) -> Result<u64, WireError> {
    SelectionId::parse(value).map(|id| id.get())
}

/// Lower-case hex of the native bytes. A Linux path may not be UTF-8, and the
/// review must stay reversible without a lossy substitution.
#[cfg(unix)]
fn native_hex(value: &std::ffi::OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;

    value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Four-digit lower-case hex per UTF-16 code unit; unpaired surrogates survive.
#[cfg(windows)]
fn native_hex(value: &std::ffi::OsStr) -> String {
    use std::os::windows::ffi::OsStrExt;

    value
        .encode_wide()
        .map(|unit| format!("{unit:04x}"))
        .collect()
}

#[cfg(unix)]
const NATIVE_ENCODING: &str = "unixHex";
#[cfg(windows)]
const NATIVE_ENCODING: &str = "windowsUtf16Hex";

fn launch_payload(review: &ExternalLaunchPreview) -> (Vec<String>, String, &'static str) {
    let utf8_argv: Option<Vec<&str>> = review.argv().iter().map(|arg| arg.to_str()).collect();
    if let (Some(argv), Some(cwd)) = (utf8_argv, review.working_directory().to_str()) {
        return (
            argv.into_iter().map(str::to_owned).collect(),
            cwd.to_owned(),
            "utf8",
        );
    }
    (
        review
            .argv()
            .iter()
            .map(|arg| native_hex(arg.as_os_str()))
            .collect(),
        native_hex(review.working_directory().as_os_str()),
        NATIVE_ENCODING,
    )
}

impl DesktopState {
    /// Run one OpenMW operation under the workspace lock, with the review
    /// store locked inside it. Keeping the workspace guard for the whole
    /// preview/apply makes review consumption and the backend check atomic.
    fn with_game_reviews<T>(
        &self,
        run: impl FnOnce(&mut Workspace, &mut GameReviews) -> Result<T, WireError>,
    ) -> Envelope<T> {
        let mut guard = match self.open_workspace() {
            Ok(guard) => guard,
            Err(error) => return Envelope::error(error),
        };
        let Some(workspace) = guard.as_mut() else {
            return Envelope::error(WireError::new(Code::Storage));
        };
        let mut reviews = match self.game_reviews.lock() {
            Ok(reviews) => reviews,
            Err(_) => return Envelope::error(WireError::new(Code::Storage)),
        };
        // Bring the generation up to date before the closure mints a plan, and
        // again afterwards so a registration's selection change is recorded.
        reviews.observe(selected_config_scope(workspace));
        let outcome = run(workspace, &mut reviews);
        reviews.observe(selected_config_scope(workspace));
        match outcome {
            Ok(result) => Envelope::ok(result),
            Err(error) => Envelope::error(error),
        }
    }

    fn config_status(&self) -> Envelope<GameConfigStatusDto> {
        self.with_game_reviews(|workspace, reviews| {
            let scope = workspace.game_config_scope()?;
            Ok(GameConfigStatusDto {
                installation_id: scope.installation_id.map(|id| id.to_string()),
                profile_id: scope.profile_id.map(|id| id.to_string()),
                config_label: scope.config_label,
                program_label: reviews
                    .program
                    .as_ref()
                    .map(|program| label(program.path())),
            })
        })
    }

    #[cfg(test)]
    fn register_config_installation(&self, selection_id: &str) -> Envelope<()> {
        let selection = match SelectionId::parse(selection_id) {
            Ok(selection) => selection,
            Err(error) => return Envelope::error(error),
        };
        self.with_game_reviews(|workspace, _| workspace.register_config_installation(selection))
    }

    fn review_config_bind(
        &self,
        installation_id: &str,
        selection_id: &str,
    ) -> Envelope<ConfigBindReviewDto> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        let selection = match SelectionId::parse(selection_id) {
            Ok(selection) => selection,
            Err(error) => return Envelope::error(error),
        };
        self.with_game_reviews(|workspace, reviews| {
            if selected_config_installation(workspace)? != installation {
                return Err(WireError::new(Code::StalePlan));
            }
            // Consumed before the backend preview: a refused pick is not
            // replayable, and a second preview of the same handle is invalid.
            let destination = workspace.take_game_config(selection)?;
            let review = workspace
                .config_bind_preview(ConfigBindRequest {
                    installation_id: installation,
                    destination,
                })
                .map_err(config_error)?;
            let label = label(review.destination());
            let bytes = review.bytes();
            let plan_id = reviews.push_bind(installation, review);
            Ok(ConfigBindReviewDto {
                plan_id,
                label,
                bytes,
            })
        })
    }

    fn apply_config_bind(&self, plan_id: &str) -> Envelope<()> {
        self.with_game_reviews(|workspace, reviews| {
            let plan = reviews.take_bind(plan_id)?;
            if plan.generation != reviews.generation
                || selected_config_installation(workspace)? != plan.installation_id
            {
                return Err(WireError::new(Code::StalePlan));
            }
            workspace
                .config_bind_apply(plan.review)
                .map_err(config_error)?;
            Ok(())
        })
    }

    fn review_config_project(
        &self,
        installation_id: &str,
        profile_id: &str,
    ) -> Envelope<ConfigProjectReviewDto> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        let profile = match parse_review_id(profile_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        self.with_game_reviews(|workspace, reviews| {
            if selected_config_installation(workspace)? != installation {
                return Err(WireError::new(Code::StalePlan));
            }
            let review = workspace
                .config_project_preview(ConfigProjectRequest {
                    installation_id: installation,
                    profile_id: profile,
                    fallback_archives: None,
                })
                .map_err(config_error)?;
            let counts = counts_dto(review.managed());
            let plan_id = reviews.push_project(
                installation,
                review,
                #[cfg(test)]
                counts,
            );
            Ok(ConfigProjectReviewDto { plan_id, counts })
        })
    }

    #[cfg(test)]
    fn apply_config_project(&self, plan_id: &str) -> Envelope<ConfigProjectCountsDto> {
        self.with_game_reviews(|workspace, reviews| {
            let plan = reviews.take_project(plan_id)?;
            if plan.generation != reviews.generation
                || selected_config_installation(workspace)? != plan.installation_id
            {
                return Err(WireError::new(Code::StalePlan));
            }
            workspace
                .config_project_apply(plan.review)
                .map_err(config_error)?;
            Ok(plan.counts)
        })
    }

    fn review_external_launch(
        &self,
        installation_id: &str,
        selection_id: Option<&str>,
    ) -> Envelope<ExternalLaunchReviewDto> {
        let installation = match parse_review_id(installation_id) {
            Ok(id) => id,
            Err(error) => return Envelope::error(error),
        };
        let selection = match selection_id {
            Some(value) => match SelectionId::parse(value) {
                Ok(selection) => Some(selection),
                Err(error) => return Envelope::error(error),
            },
            None => None,
        };
        self.with_game_reviews(|workspace, reviews| {
            if selected_config_installation(workspace)? != installation {
                return Err(WireError::new(Code::StalePlan));
            }
            let executable = match selection {
                // The pick handle is consumed by its review.
                Some(selection) => workspace.take_external_program(selection)?,
                None => {
                    let Some(program) = reviews.program.clone() else {
                        return Err(WireError::new(Code::MissingPrerequisite));
                    };
                    // A replaced engine is not the reviewed one; make the user
                    // pick it again instead of starting a different file.
                    if !workspace.external_program_current(&program) {
                        reviews.program = None;
                        return Err(WireError::with_message(
                            Code::MissingPrerequisite,
                            "the remembered program changed; choose it again",
                        ));
                    }
                    program.path().to_owned()
                }
            };
            let review = workspace
                .external_launch_preview(ExternalLaunchRequest {
                    installation_id: installation,
                    executable,
                })
                .map_err(|code| WireError::new(code))?;
            // Remember the engine that was actually reviewed, so a later Play
            // reuses it without a picker.
            reviews.program = Some(review.program());
            let (argv, cwd, encoding) = launch_payload(&review);
            let plan_id = reviews.push_launch(installation, review);
            Ok(ExternalLaunchReviewDto {
                plan_id,
                argv,
                cwd,
                encoding,
            })
        })
    }

    #[cfg(test)]
    fn apply_external_launch(&self, plan_id: &str) -> Envelope<GameStartedDto> {
        self.with_game_reviews(|workspace, reviews| {
            let plan = reviews.take_launch(plan_id)?;
            if plan.generation != reviews.generation
                || selected_config_installation(workspace)? != plan.installation_id
            {
                return Err(WireError::new(Code::StalePlan));
            }
            let started = workspace
                .external_launch_apply(plan.review)
                .map_err(|code| WireError::new(code))?;
            Ok(GameStartedDto { pid: started.pid })
        })
    }

    fn apply_external_play(
        &self,
        project_plan_id: &str,
        launch_plan_id: &str,
    ) -> Envelope<GameStartedDto> {
        self.with_game_reviews(|workspace, reviews| {
            let (project, launch) = reviews.take_play(project_plan_id, launch_plan_id)?;
            if project.generation != reviews.generation
                || launch.generation != reviews.generation
                || project.installation_id != launch.installation_id
                || selected_config_installation(workspace)? != project.installation_id
            {
                return Err(WireError::new(Code::StalePlan));
            }
            let started = workspace
                .external_play_apply(project.review, launch.review)
                .map_err(external_play_error)?;
            Ok(GameStartedDto { pid: started.pid })
        })
    }
}

fn finish_game_pick(
    state: &DesktopState,
    kind: GamePick,
    picked: Picked,
) -> Envelope<Option<SelectionDto>> {
    let path = match picked {
        Picked::Path(path) => path,
        Picked::Cancelled => return Envelope::ok(None),
        Picked::Failed(code) => return Envelope::error(WireError::new(code)),
    };
    let selected_label = label(&path);
    let program = if matches!(kind, GamePick::Program) {
        external_program_identity(&path).ok()
    } else {
        None
    };
    match state.remember(kind.purpose(), path) {
        Ok(selection_id) => {
            if let Some(program) = program {
                state.remember_external_program(program);
            }
            Envelope::ok(Some(SelectionDto {
                selection_id: selection_id.to_string(),
                label: selected_label,
            }))
        }
        Err(error) => Envelope::error(error),
    }
}

#[tauri::command]
pub async fn pick_game_config(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick_game_file(&app, GamePick::Config).await;
    finish_game_pick(&app.state(), GamePick::Config, picked)
}

#[tauri::command]
pub async fn pick_external_program(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick_game_file(&app, GamePick::Program).await;
    finish_game_pick(&app.state(), GamePick::Program, picked)
}

#[tauri::command]
pub async fn pick_tool_executable(app: AppHandle) -> Envelope<Option<SelectionDto>> {
    let picked = pick_game_file(&app, GamePick::ToolProgram).await;
    finish_game_pick(&app.state(), GamePick::ToolProgram, picked)
}

#[tauri::command(async)]
pub fn game_config_status(state: State<'_, DesktopState>) -> Envelope<GameConfigStatusDto> {
    state.config_status()
}

#[tauri::command(async)]
pub fn config_bind_preview(
    installation_id: String,
    selection_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ConfigBindReviewDto> {
    state.review_config_bind(&installation_id, &selection_id)
}

#[tauri::command(async)]
pub fn config_bind_apply(plan_id: String, state: State<'_, DesktopState>) -> Envelope<()> {
    state.apply_config_bind(&plan_id)
}

#[tauri::command(async)]
pub fn config_project_preview(
    installation_id: String,
    profile_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<ConfigProjectReviewDto> {
    state.review_config_project(&installation_id, &profile_id)
}

#[tauri::command(async)]
pub fn external_launch_preview(
    installation_id: String,
    selection_id: Option<String>,
    state: State<'_, DesktopState>,
) -> Envelope<ExternalLaunchReviewDto> {
    state.review_external_launch(&installation_id, selection_id.as_deref())
}

#[tauri::command(async)]
pub fn game_play_apply(
    project_plan_id: String,
    launch_plan_id: String,
    state: State<'_, DesktopState>,
) -> Envelope<GameStartedDto> {
    state.apply_external_play(&project_plan_id, &launch_plan_id)
}

#[cfg(test)]
#[path = "openmw_commands_tests.rs"]
mod openmw_commands_tests;

#[cfg(test)]
#[path = "status_commands_tests.rs"]
mod status_commands_tests;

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
                .set_title("Choose the game installation folder")
                .pick_folder(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        Purpose::Archive => {
            app.dialog()
                .file()
                .set_title("Choose a mod archive")
                .add_filter(
                    "Mod archives",
                    &[
                        "zip", "7z", "rar", "tar", "tar.gz", "tgz", "tar.bz2", "tbz2", "tar.xz",
                        "txz",
                    ],
                )
                .add_filter("All files", &["*"])
                .pick_file(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        Purpose::Relocate
        | Purpose::ConfigInstallation
        | Purpose::GameConfig
        | Purpose::ExternalProgram => return Picked::Failed(Code::InvalidRequest),
    }
    await_native(receiver).await
}

async fn pick_game_file(app: &AppHandle, kind: GamePick) -> Picked {
    let (sender, receiver) = mpsc::channel();
    let dialog = app.dialog().file();
    match kind {
        #[cfg(test)]
        GamePick::Installation => {
            dialog
                .set_title("Choose the game folder")
                .pick_folder(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        GamePick::Config => {
            dialog
                .set_title("Choose the game config file")
                .pick_file(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        GamePick::Program => {
            dialog
                .set_title("Choose the game program")
                .pick_file(move |selected| {
                    let _ = sender.send(selected);
                });
        }
        GamePick::ToolProgram => {
            dialog
                .set_title("Choose a tool executable")
                .pick_file(move |selected| {
                    let _ = sender.send(selected);
                });
        }
    }
    await_native(receiver).await
}

/// A save dialog names a path that need not exist. It is the native way to
/// choose a directory Marduk will create, unlike `pick_folder`, which only
/// returns existing directories.
async fn pick_new_location(app: &AppHandle) -> Picked {
    let (sender, receiver) = mpsc::channel();
    app.dialog()
        .file()
        .set_title("Choose the new game folder")
        .save_file(move |selected| {
            let _ = sender.send(selected);
        });
    await_native(receiver).await
}

async fn pick_support_export(app: &AppHandle) -> Picked {
    let (sender, receiver) = mpsc::channel();
    app.dialog()
        .file()
        .set_title("Choose where to export the support snapshot")
        .add_filter("Text file", &["txt"])
        .save_file(move |selected| {
            let _ = sender.send(selected);
        });
    await_native(receiver).await
}

/// The dialog callback runs on the main thread; waiting on a blocking pool
/// thread keeps the async command off the UI thread without a busy loop.
async fn await_native(receiver: mpsc::Receiver<Option<FilePath>>) -> Picked {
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
    game_key: Option<&str>,
    picked: Picked,
) -> Envelope<Option<SelectionDto>> {
    let path = match picked {
        Picked::Path(path) => path,
        Picked::Cancelled => return Envelope::ok(None),
        Picked::Failed(code) => return Envelope::error(WireError::new(code)),
    };
    let label = label(&path);
    let state = app.state::<DesktopState>();
    match state.remember_for(purpose, game_key, path) {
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
    use marduk_workspace::Op;
    use serde_json::json;

    fn state() -> (tempfile::TempDir, DesktopState) {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().to_path_buf(), None);
        (dir, state)
    }

    #[test]
    fn games_returns_the_frozen_catalog_without_an_installation() {
        let dir = tempfile::tempdir().unwrap();
        let envelope = Envelope::ok(marduk_workspace::game_catalog_at(dir.path()));
        let value = serde_json::to_value(envelope).unwrap();
        let golden: serde_json::Value =
            serde_json::from_str(include_str!("../../src/transport/fixtures/games.json")).unwrap();
        assert_eq!(value, golden);
    }

    #[test]
    fn support_export_preview_requires_the_picked_destination_exactly_once() {
        let (dir, state) = state();
        let snapshot: SupportSnapshot = match state.dispatch(Request::support_snapshot()) {
            Envelope::Ok { result } => result,
            Envelope::Error { error } => panic!("snapshot failed: {}", error.code.as_str()),
        };
        let destination = dir.path().join("support.txt");
        let text = destination.to_str().unwrap().to_owned();

        // A renderer string that was never returned by the picker is refused.
        let envelope =
            support_export_preview_authorized(&state, snapshot.snapshot_id.clone(), text.clone());
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("an unpicked destination must not be reviewed"),
        }

        // A different spelling does not match the one recorded by the picker,
        // and consuming it means the recorded destination must be picked again.
        state.remember_support_export(text.clone());
        let envelope = support_export_preview_authorized(
            &state,
            snapshot.snapshot_id.clone(),
            format!("{text}-other"),
        );
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("a mismatched destination must not be reviewed"),
        }
        let envelope =
            support_export_preview_authorized(&state, snapshot.snapshot_id.clone(), text.clone());
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("an authorization is consumed once"),
        }

        // The exact picker result is accepted, and is consumed by the review.
        state.remember_support_export(text.clone());
        let envelope =
            support_export_preview_authorized(&state, snapshot.snapshot_id.clone(), text.clone());
        assert!(
            matches!(envelope, Envelope::Ok { .. }),
            "the exact picked destination must be accepted"
        );
        let envelope = support_export_preview_authorized(&state, snapshot.snapshot_id, text);
        match envelope {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { .. } => panic!("the picker authorization is one use"),
        }
    }

    #[test]
    fn status_result_decodes_into_the_desktop_dto_with_receipts() {
        let (_dir, state) = state();
        let envelope: Envelope<WorkspaceStatusDto> =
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
        assert!(status.pending_transfers.is_empty());
        let wire = serde_json::to_value(Envelope::ok(status)).unwrap();
        assert_eq!(wire["result"]["pendingTransfers"], json!([]));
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

        let profile: Envelope<ProfileView> =
            state.dispatch(Request::new(Op::ProfileView, json!({ "profileId": "1" })));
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

#[cfg(test)]
mod archive_command_tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn result<T: DeserializeOwned>(state: &DesktopState, request: Request) -> T {
        match state.dispatch(request) {
            Envelope::Ok { result } => result,
            Envelope::Error { error } => panic!("desktop request failed: {error:?}"),
        }
    }

    #[test]
    fn trusted_main_window_exposes_the_archive_picker() {
        let capability: Value =
            serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(capability["windows"], json!(["main"]));
        assert!(
            capability["permissions"]
                .as_array()
                .unwrap()
                .contains(&json!("allow-pick-archive")),
            "the active desktop picker must be callable as pick_archive"
        );
    }

    #[test]
    fn archive_drop_hits_css_coordinates_on_a_scaled_display() {
        let position = tauri::PhysicalPosition::new(180.0, 90.0);
        #[cfg(target_os = "linux")]
        let expected = (180.0, 90.0);
        #[cfg(not(target_os = "linux"))]
        let expected = (90.0, 45.0);
        assert_eq!(archive_drop_css_position(position, 2.0), expected);
    }

    #[test]
    fn local_archive_drop_shares_picker_review() {
        let dir = tempfile::tempdir().unwrap();
        let app_data = dir.path().join("app");
        let state = DesktopState::new(app_data.clone(), None);
        let game = dir.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        let game_selection = state.remember(Purpose::Installation, game).unwrap();
        let registered: Value = result(
            &state,
            Request::setup_from_selection(&game_selection.to_string()),
        );
        let installation = registered["installation"]["id"].as_str().unwrap();
        let created: Value = result(
            &state,
            Request::create_profile(installation, "Archive test"),
        );
        let profile = created["profile"]["id"].as_str().unwrap();
        let _: ProfileView = result(&state, Request::select_profile(installation, profile));
        let status: Value = result(&state, Request::status());
        if status["availability"]["import"]["available"] != true {
            return;
        }
        let at = status["profile"]["revision"].as_str().unwrap();
        let published_mods = || fs::read_dir(app_data.join("mods")).unwrap().count();

        let source = dir.path().join("private-source-directory");
        fs::create_dir(&source).unwrap();
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/archive/tests/fixtures/m2");
        for (original, name) in [
            ("payload.zip", "First.ZIP"),
            ("payload-solid.7z", "Solid.7Z"),
            ("payload.tar", "Plain.TAR"),
            ("payload.tar.gz", "Gzip.TAR.GZ"),
            ("payload.tar.bz2", "Bzip.TAR.BZ2"),
            ("payload.tar.xz", "Xz.TAR.XZ"),
            ("payload-solid.7z", "Misnamed.txt"),
        ] {
            fs::copy(fixtures.join(original), source.join(name)).unwrap();
        }
        fs::copy(fixtures.join("truncated.7z"), source.join("Broken.7Z")).unwrap();
        let rar = fixtures.with_file_name("rar");
        fs::copy(rar.join("stored-rar4.rar"), source.join("Ordinary.RAR")).unwrap();
        fs::copy(rar.join("stored-rar5.rar"), source.join("Renamed.txt")).unwrap();
        fs::copy(rar.join("incomplete-rar5.rar"), source.join("Broken.RAR")).unwrap();
        fs::write(source.join("Disguised.ZIP"), b"Rar!\x1a\x07\x01\x00").unwrap();

        // Stand in for OS callbacks at the existing Rust selection broker.
        let complete = |name: &str| {
            let path = source.join(name);
            let selection = SelectionDto {
                label: label(&path),
                selection_id: state.remember(Purpose::Archive, path).unwrap().to_string(),
            };
            assert_eq!(
                serde_json::to_value(&selection).unwrap(),
                json!({ "selectionId": selection.selection_id, "label": name })
            );
            selection
        };
        let preview = |selection_id: &str, name: &str, revision: &str| {
            Request::import_preview(
                Some(selection_id),
                None,
                profile,
                revision,
                json!({ "kind": "append", "name": name }),
            )
        };
        let data_role = marduk_workspace::Role::Data;
        let checked = |selection: &SelectionDto, revision: &str, mapping: Value| {
            let review: Value = result(
                &state,
                preview(&selection.selection_id, &selection.label, revision),
            );
            assert_eq!(review["profileId"], profile);
            assert_eq!(review["expectedRevision"], revision);
            assert_eq!(review["mapping"], mapping);
            assert_eq!(
                review["files"],
                json!([{ "role": data_role, "path": "textures/winner.dds" }])
            );
            assert_eq!(review["archiveSha256"].as_str().unwrap().len(), 64);
            assert!(!review.to_string().contains("private-source-directory"));
            review
        };
        let discard = |review: &Value| {
            let id = review["id"].as_str().unwrap();
            let discarded: Value = result(&state, Request::import_discard(id));
            assert_eq!(discarded, json!({ "discarded": true }));
            assert!(matches!(
                state.dispatch::<Snapshot>(Request::import_apply(id)),
                Envelope::Error { error } if error.code == Code::ImportNotPrepared
            ));
        };

        let forged = source.join("First.ZIP");
        assert!(matches!(
            state.dispatch::<Prepared>(preview(forged.to_str().unwrap(), "Forged", at)),
            Envelope::Error { error } if error.code == Code::InvalidRequest
        ));
        for name in [
            "First.ZIP",
            "Solid.7Z",
            "Plain.TAR",
            "Gzip.TAR.GZ",
            "Bzip.TAR.BZ2",
            "Xz.TAR.XZ",
            "Misnamed.txt",
        ] {
            let picked = complete(name);
            let review = checked(&picked, at, json!(data_role));
            assert_eq!(published_mods(), 0, "{name} still awaits Apply");
            discard(&review);
            assert_eq!(published_mods(), 0);
        }
        for name in ["Ordinary.RAR", "Renamed.txt"] {
            let review = checked(&complete(name), at, json!("none"));
            assert_eq!(published_mods(), 0);
            discard(&review);
        }
        for name in ["Broken.RAR", "Disguised.ZIP"] {
            let selection = complete(name);
            assert!(matches!(
                state.dispatch::<Prepared>(preview(&selection.selection_id, name, at)),
                Envelope::Error { error } if error.code == Code::InvalidContainer
            ));
        }

        let first = complete("Ordinary.RAR");
        let first = checked(&first, at, json!("none"));
        assert_eq!(published_mods(), 0);
        let applied: Value = result(&state, Request::import_apply(first["id"].as_str().unwrap()));
        let revision = applied["revision"].as_str().unwrap();
        let broken = complete("Broken.7Z");
        assert!(matches!(
            state.dispatch::<Prepared>(preview(&broken.selection_id, &broken.label, revision)),
            Envelope::Error { error } if error.code == Code::InvalidContainer
        ));
        let last = complete("Solid.7Z");
        let last = checked(&last, revision, json!(data_role));
        assert_ne!(last["id"], first["id"]);
        assert_ne!(last["archiveSha256"], first["archiveSha256"]);
        assert_eq!(published_mods(), 1);
        discard(&last);
        let current: Value = result(&state, Request::status());
        assert_eq!(current["profile"]["members"], applied["members"]);
        assert_eq!(applied["members"][0]["displayName"], "Ordinary.RAR");
        assert_eq!(
            fs::read(
                app_data
                    .join("mods")
                    .join(applied["members"][0]["modId"].as_str().unwrap())
                    .join("textures/winner.dds")
            )
            .unwrap(),
            b"b\n"
        );
        assert_eq!(published_mods(), 1);
        assert_eq!(fs::read_dir(&source).unwrap().count(), 12);
    }
}
