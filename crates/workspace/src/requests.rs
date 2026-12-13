//! Typed [`Request`] constructors shared by every frontend.
//!
//! The argument structs beside each handler remain the decode oracle; this
//! module is the one encode owner, so the CLI and the desktop commands cannot
//! drift from the wire shape. Nothing here validates: a malformed id still
//! reaches the decoder and gets its typed refusal.

use serde_json::{Value, json};

use crate::{
    FileIndexRequest, FileMapExportRequest, FileMutationApplyRequest, FileMutationPreviewRequest,
    FilePreviewRequest, GroupApplyRequest, GroupPreviewRequest, Op, OutputConflictChoice,
    ProfileTransferApplyRequest, ProfileTransferPreviewRequest, Request, SaveChangeApplyRequest,
    SaveChangePreviewRequest, SaveEntriesRequest, SaveScope,
};

impl Request {
    fn none(op: Op) -> Self {
        Self {
            op,
            args: json!({}),
        }
    }

    pub fn setup_from_selection(selection_id: &str) -> Self {
        Self {
            op: Op::Setup,
            args: json!({ "selectionId": selection_id }),
        }
    }

    /// The desktop route with the title the client selected. The handle stays
    /// bound to its own title; this key only lets setup refuse a mismatch.
    pub fn setup_from_selection_for(selection_id: &str, game_key: &str) -> Self {
        Self {
            op: Op::Setup,
            args: json!({ "selectionId": selection_id, "gameKey": game_key }),
        }
    }

    /// The CLI names a path; the desktop handle route is
    /// [`Self::setup_from_selection`].
    pub fn setup_from_path(game_dir: &str, steam_library: Option<&str>) -> Self {
        let mut args = json!({ "gameDir": game_dir });
        if let Some(library) = steam_library {
            args["steamLibrary"] = json!(library);
        }
        Self {
            op: Op::Setup,
            args,
        }
    }

    pub fn status() -> Self {
        Self::none(Op::Status)
    }

    pub fn games() -> Self {
        Self::none(Op::Games)
    }

    pub fn scan_installations() -> Self {
        Self::none(Op::ScanInstallations)
    }

    /// Scope the read-only Steam scan to one catalogue title.
    pub fn scan_installations_for(game_key: &str) -> Self {
        Self {
            op: Op::ScanInstallations,
            args: json!({ "gameKey": game_key }),
        }
    }

    pub fn list_installations() -> Self {
        Self::none(Op::ListInstallations)
    }

    pub fn select_installation(installation_id: &str) -> Self {
        Self {
            op: Op::SelectInstallation,
            args: json!({ "installationId": installation_id }),
        }
    }

    /// Review a configuration-only rebind or a relocation. `destination` uses
    /// the shared `{kind, gameDir | selectionId}` shape.
    pub fn game_reconfigure_preview(installation_id: &str, at: &str, destination: Value) -> Self {
        Self {
            op: Op::GameReconfigurePreview,
            args: json!({
                "installationId": installation_id,
                "at": at,
                "destination": destination,
            }),
        }
    }

    pub fn game_reconfigure_apply(installation_id: &str, plan_id: &str) -> Self {
        Self {
            op: Op::GameReconfigureApply,
            args: json!({ "installationId": installation_id, "planId": plan_id }),
        }
    }

    pub fn list_profiles(installation_id: &str) -> Self {
        Self {
            op: Op::ListProfiles,
            args: json!({ "installationId": installation_id }),
        }
    }

    pub fn profile_view(profile_id: &str) -> Self {
        Self {
            op: Op::ProfileView,
            args: json!({ "profileId": profile_id }),
        }
    }

    pub fn select_profile(installation_id: &str, profile_id: &str) -> Self {
        Self {
            op: Op::SelectProfile,
            args: json!({ "installationId": installation_id, "profileId": profile_id }),
        }
    }

    pub fn create_profile(installation_id: &str, name: &str) -> Self {
        Self {
            op: Op::CreateProfile,
            args: json!({ "installationId": installation_id, "name": name }),
        }
    }

    pub fn copy_profile(profile_id: &str, name: &str) -> Self {
        Self {
            op: Op::CopyProfile,
            args: json!({ "profileId": profile_id, "name": name }),
        }
    }

    pub fn edit_profile(profile_id: &str, at: &str, patch: Value) -> Self {
        Self {
            op: Op::EditProfile,
            args: json!({ "profileId": profile_id, "at": at, "patch": patch }),
        }
    }

    pub fn remove_profile(profile_id: &str, at: &str) -> Self {
        Self {
            op: Op::RemoveProfile,
            args: json!({ "profileId": profile_id, "at": at }),
        }
    }

    pub fn edit_modlist(profile_id: &str, at: &str, edit: Value) -> Self {
        Self {
            op: Op::EditModlist,
            args: json!({ "profileId": profile_id, "at": at, "edit": edit }),
        }
    }

    pub fn group_preview(args: &GroupPreviewRequest) -> Self {
        Self::new(Op::GroupPreview, json!(args))
    }

    pub fn group_apply(args: &GroupApplyRequest) -> Self {
        Self::new(Op::GroupApply, json!(args))
    }

    pub fn profile_transfer_preview(args: &ProfileTransferPreviewRequest) -> Self {
        Self::new(Op::ProfileTransferPreview, json!(args))
    }

    pub fn profile_transfer_apply(args: &ProfileTransferApplyRequest) -> Self {
        Self::new(Op::ProfileTransferApply, json!(args))
    }

    pub fn file_index(args: &FileIndexRequest) -> Self {
        Self::new(Op::FileIndex, json!(args))
    }

    pub fn archive_view(installation_id: &str, profile_id: &str) -> Self {
        Self::new(
            Op::ArchiveView,
            json!({
                "installationId": installation_id, "profileId": profile_id,
            }),
        )
    }

    pub fn light_flags_preview(args: &crate::LightFlagReviewRequest) -> Self {
        Self::new(Op::LightFlagsPreview, json!(args))
    }

    pub fn light_flags_apply(installation_id: &str, plan_id: &str) -> Self {
        Self::new(
            Op::LightFlagsApply,
            json!({ "installationId": installation_id, "planId": plan_id }),
        )
    }

    pub fn groundcover_view(installation_id: &str, profile_id: &str) -> Self {
        Self::new(
            Op::GroundcoverView,
            json!({ "installationId": installation_id, "profileId": profile_id }),
        )
    }

    pub fn groundcover_edit(
        installation_id: &str,
        request: &crate::GroundcoverEditRequest,
    ) -> Self {
        Self::new(
            Op::GroundcoverEdit,
            json!({ "installationId": installation_id, "request": request }),
        )
    }

    pub fn file_map_export(args: &FileMapExportRequest) -> Self {
        Self::new(Op::FileMapExport, json!(args))
    }

    pub fn file_mutation_preview(args: &FileMutationPreviewRequest) -> Self {
        Self::new(Op::FileMutationPreview, json!(args))
    }

    pub fn file_mutation_apply(args: &FileMutationApplyRequest) -> Self {
        Self::new(Op::FileMutationApply, json!(args))
    }

    pub fn file_preview(args: &FilePreviewRequest) -> Self {
        Self::new(Op::FilePreview, json!(args))
    }

    pub fn plugin_view(installation_id: &str, profile_id: &str) -> Self {
        Self {
            op: Op::PluginView,
            args: json!({ "installationId": installation_id, "profileId": profile_id }),
        }
    }

    pub fn plugin_edit(
        installation_id: &str,
        profile_id: &str,
        at: &str,
        entries: Vec<Value>,
    ) -> Self {
        Self {
            op: Op::PluginEdit,
            args: json!({
                "installationId": installation_id,
                "profileId": profile_id,
                "at": at,
                "entries": entries,
            }),
        }
    }

    /// A key is present only when its argument is: the decoder refuses a kind
    /// that carries an unrelated id.
    pub fn open_folder(
        kind: &str,
        installation_id: Option<&str>,
        profile_id: Option<&str>,
        mod_id: Option<&str>,
    ) -> Self {
        let mut args = json!({ "kind": kind });
        if let Some(value) = installation_id {
            args["installationId"] = json!(value);
        }
        if let Some(value) = profile_id {
            args["profileId"] = json!(value);
        }
        if let Some(value) = mod_id {
            args["modId"] = json!(value);
        }
        Self {
            op: Op::OpenFolder,
            args,
        }
    }

    /// Exactly one of the two selection keys is provided by a frontend; the
    /// decoder refuses both or neither.
    pub fn import_preview(
        selection_id: Option<&str>,
        archive: Option<&str>,
        profile_id: &str,
        at: &str,
        target: Value,
    ) -> Self {
        let mut args = json!({ "profileId": profile_id, "at": at, "target": target });
        if let Some(archive) = archive {
            args["archive"] = json!(archive);
        }
        if let Some(selection_id) = selection_id {
            args["selectionId"] = json!(selection_id);
        }
        Self {
            op: Op::ImportPreview,
            args,
        }
    }

    pub fn reinstall_preview(
        selection_id: Option<&str>,
        archive: Option<&str>,
        profile_id: &str,
        at: &str,
        member_id: &str,
    ) -> Self {
        let mut args = json!({ "profileId": profile_id, "at": at, "memberId": member_id });
        if let Some(archive) = archive {
            args["archive"] = json!(archive);
        }
        if let Some(selection_id) = selection_id {
            args["selectionId"] = json!(selection_id);
        }
        Self {
            op: Op::ReinstallPreview,
            args,
        }
    }

    pub fn import_apply(import_id: &str) -> Self {
        Self {
            op: Op::ImportApply,
            args: json!({ "importId": import_id }),
        }
    }

    pub fn import_discard(import_id: &str) -> Self {
        Self {
            op: Op::ImportDiscard,
            args: json!({ "importId": import_id }),
        }
    }

    pub fn order(at_revision: &str, member_ids: Vec<String>) -> Self {
        Self {
            op: Op::Order,
            args: json!({ "atRevision": at_revision, "memberIds": member_ids }),
        }
    }

    pub fn deploy_preview(at_revision: &str, mode: &str, settings: &str) -> Self {
        Self {
            op: Op::DeployPreview,
            args: json!({ "atRevision": at_revision, "mode": mode, "settings": settings }),
        }
    }

    pub fn deploy_apply(plan_id: &str) -> Self {
        Self {
            op: Op::DeployApply,
            args: json!({ "planId": plan_id }),
        }
    }

    pub fn restore(installation_id: &str) -> Self {
        Self {
            op: Op::Restore,
            args: json!({ "installationId": installation_id }),
        }
    }

    pub fn recover(installation_id: &str) -> Self {
        Self {
            op: Op::Recover,
            args: json!({ "installationId": installation_id }),
        }
    }

    pub fn operation(operation_id: &str) -> Self {
        Self {
            op: Op::Operation,
            args: json!({ "operationId": operation_id }),
        }
    }

    pub fn launch_preview(
        installation_id: &str,
        at_revision: &str,
        executable_kind: &str,
        executable_id: Option<&str>,
    ) -> Self {
        Self::launch_preview_with_arguments(
            installation_id,
            at_revision,
            executable_kind,
            executable_id,
            &[],
        )
    }

    pub fn launch_preview_with_arguments(
        installation_id: &str,
        at_revision: &str,
        executable_kind: &str,
        executable_id: Option<&str>,
        arguments: &[String],
    ) -> Self {
        Self {
            op: Op::LaunchPreview,
            args: json!({
                "installationId": installation_id,
                "atRevision": at_revision,
                "executable": {
                    "kind": executable_kind,
                    "id": executable_id,
                    "arguments": arguments,
                },
            }),
        }
    }

    pub fn launch_apply(launch_id: &str) -> Self {
        Self {
            op: Op::LaunchApply,
            args: json!({ "launchId": launch_id }),
        }
    }

    pub fn launch_status(launch_id: &str) -> Self {
        Self {
            op: Op::LaunchStatus,
            args: json!({ "launchId": launch_id }),
        }
    }

    /// Unresolved launches for one installation, independent of selection.
    pub fn launch_list(installation_id: &str) -> Self {
        Self {
            op: Op::LaunchList,
            args: json!({ "installationId": installation_id }),
        }
    }

    pub fn launch_cleanup(launch_id: &str) -> Self {
        Self {
            op: Op::LaunchCleanup,
            args: json!({ "launchId": launch_id }),
        }
    }

    pub fn launch_discard(launch_id: &str) -> Self {
        Self {
            op: Op::LaunchDiscard,
            args: json!({ "launchId": launch_id }),
        }
    }

    /// The bundled and persisted custom tools for one installation.
    pub fn launch_tools(installation_id: &str) -> Self {
        Self {
            op: Op::LaunchTools,
            args: json!({ "installationId": installation_id }),
        }
    }

    /// Review one local tool run. `executable` is an absolute picked file; the
    /// workspace never searches PATH or another directory.
    pub fn tool_preview(
        installation_id: &str,
        at_revision: &str,
        executable: &str,
        mode: &str,
        marker: &str,
        destination: &str,
        conflict: OutputConflictChoice,
    ) -> Self {
        Self {
            op: Op::ToolPreview,
            args: json!({
                "installationId": installation_id,
                "atRevision": at_revision,
                "executable": executable,
                "mode": mode,
                "marker": marker,
                "destination": destination,
                "conflict": conflict,
            }),
        }
    }

    pub fn tool_apply(installation_id: &str, plan_id: &str) -> Self {
        Self {
            op: Op::ToolApply,
            args: json!({ "installationId": installation_id, "planId": plan_id }),
        }
    }

    /// Review one local wizard install from a previously supplied artifact
    /// directory. The directory and release are named exactly; nothing is
    /// fetched or executed.
    pub fn local_wizard_preview(
        installation_id: &str,
        at_revision: &str,
        wizard: &str,
        artifact: &str,
        version: &str,
        distribution: &str,
    ) -> Self {
        Self {
            op: Op::LocalWizardPreview,
            args: json!({
                "installationId": installation_id,
                "atRevision": at_revision,
                "wizard": wizard,
                "artifact": artifact,
                "version": version,
                "distribution": distribution,
            }),
        }
    }

    pub fn local_wizard_apply(installation_id: &str, plan_id: &str) -> Self {
        Self {
            op: Op::LocalWizardApply,
            args: json!({ "installationId": installation_id, "planId": plan_id }),
        }
    }

    /// Open one admitted archive as an installer draft. Exactly one of the two
    /// selection keys is provided; the decoder refuses both or neither.
    pub fn installer_open(
        selection_id: Option<&str>,
        archive: Option<&str>,
        profile_id: &str,
        at: &str,
    ) -> Self {
        let mut args = json!({ "profileId": profile_id, "at": at });
        if let Some(archive) = archive {
            args["archive"] = json!(archive);
        }
        if let Some(selection_id) = selection_id {
            args["selectionId"] = json!(selection_id);
        }
        Self {
            op: Op::InstallerOpen,
            args,
        }
    }

    pub fn installer_get(session_id: &str) -> Self {
        Self {
            op: Op::InstallerGet,
            args: json!({ "sessionId": session_id }),
        }
    }

    /// `desired` is the explicit state for the stable option ID.
    pub fn installer_update(
        session_id: &str,
        at: &str,
        step: u16,
        group: u16,
        option: u16,
        desired: bool,
    ) -> Self {
        Self {
            op: Op::InstallerUpdate,
            args: json!({
                "sessionId": session_id,
                "at": at,
                "option": { "step": step, "group": group, "option": option },
                "desired": desired,
            }),
        }
    }

    /// Reopen a saved draft. A replacement selection is only used when the
    /// saved archive bytes are absent.
    pub fn installer_resume(
        profile_id: &str,
        draft_id: &str,
        selection_id: Option<&str>,
        archive: Option<&str>,
    ) -> Self {
        let mut args = json!({ "profileId": profile_id, "draftId": draft_id });
        if let Some(archive) = archive {
            args["archive"] = json!(archive);
        }
        if let Some(selection_id) = selection_id {
            args["selectionId"] = json!(selection_id);
        }
        Self {
            op: Op::InstallerResume,
            args,
        }
    }

    /// One explicit review target per child, in publication order.
    pub fn installer_preview(session_id: &str, at: &str, targets: Vec<Value>) -> Self {
        Self {
            op: Op::InstallerPreview,
            args: json!({ "sessionId": session_id, "at": at, "targets": targets }),
        }
    }

    pub fn installer_apply(plan_id: &str) -> Self {
        Self {
            op: Op::InstallerApply,
            args: json!({ "planId": plan_id }),
        }
    }

    /// Remove only this draft's owned resources after checking the revision.
    pub fn installer_close(session_id: &str, at: &str) -> Self {
        Self {
            op: Op::InstallerClose,
            args: json!({ "sessionId": session_id, "at": at }),
        }
    }

    pub fn save_locations(scope: &SaveScope) -> Self {
        Self::new(Op::SaveLocations, json!(scope))
    }

    pub fn save_entries(args: &SaveEntriesRequest) -> Self {
        Self::new(Op::SaveEntries, json!(args))
    }

    pub fn save_change_preview(args: &SaveChangePreviewRequest) -> Self {
        Self::new(Op::SaveChangePreview, json!(args))
    }

    pub fn save_change_apply(args: &SaveChangeApplyRequest) -> Self {
        Self::new(Op::SaveChangeApply, json!(args))
    }

    pub fn support_snapshot() -> Self {
        Self::none(Op::SupportSnapshot)
    }

    /// Bind one reviewed snapshot to the normalized destination the native
    /// picker returned. The path never becomes a second collection.
    pub fn support_export_preview(snapshot_id: &str, destination: &str) -> Self {
        Self {
            op: Op::SupportExportPreview,
            args: json!({ "snapshotId": snapshot_id, "destination": destination }),
        }
    }

    pub fn support_export_apply(plan_id: &str) -> Self {
        Self {
            op: Op::SupportExportApply,
            args: json!({ "planId": plan_id }),
        }
    }

    /// Read the bounded in-memory export history. No argument names a path or
    /// a snapshot; the entries are what this process already reviewed.
    pub fn support_exports() -> Self {
        Self::none(Op::SupportExports)
    }

    pub fn support_clear() -> Self {
        Self::none(Op::SupportClear)
    }
}
