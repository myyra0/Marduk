//! Status responses carry the durable receipts and catalogue refusals the
//! renderer needs, on every command that returns a workspace status.

use marduk_workspace::Op;
use serde_json::json;

use super::*;

#[track_caller]
fn ok<T>(envelope: Envelope<T>) -> T {
    match envelope {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("expected success, got {error:?}"),
    }
}

#[test]
fn select_installation_keeps_receipts_and_catalogue_issues() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    // A refused user title file is reported as a status issue at open.
    std::fs::create_dir_all(app.join("games")).unwrap();
    std::fs::write(app.join("games/broken.json"), b"{ not a title }").unwrap();
    let game = app.join("Skyrim Special Edition");
    std::fs::create_dir_all(game.join("Data")).unwrap();
    std::fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    let state = DesktopState::new(app.to_path_buf(), None);

    let setup: WorkspaceStatusDto = ok(state.dispatch(Request::new(
        Op::Setup,
        json!({ "gameDir": game.to_str().unwrap() }),
    )));
    assert_eq!(setup.catalogue_issues.len(), 1);
    assert_eq!(setup.catalogue_issues[0].file, "broken.json");
    assert!(!setup.catalogue_issues[0].reason.is_empty());
    let installation = setup.status.installation.as_ref().unwrap().id.clone();
    let source = setup.status.profile.as_ref().unwrap().id.clone();
    let target: ProfileView = ok(state.dispatch(Request::create_profile(&installation, "Target")));
    let target_id = target.profile.id.clone();

    let view: ProfileView = ok(state.dispatch(Request::profile_view(&source)));
    let edited: ProfileView = ok(state.dispatch(Request::edit_modlist(
        &source,
        &view.modlist_at,
        json!({ "kind": "create_empty", "name": "Stone" }),
    )));
    let member = edited.rows.last().unwrap().member_id.clone();
    let mod_id = edited.rows.last().unwrap().mod_id.clone().unwrap();
    let asset = app.join("mods").join(&mod_id).join("textures/stone.dds");
    std::fs::create_dir_all(asset.parent().unwrap()).unwrap();
    std::fs::write(&asset, b"stone").unwrap();

    let transfer = json!({
        "sourceProfileId": source,
        "sourceMemberId": member,
        "targetProfileId": target_id,
        "action": { "kind": "move", "method": "copy" },
    });
    let preview: ProfileTransferPreview = ok(state.dispatch(Request::new(
        Op::ProfileTransferPreview,
        json!({ "installationId": installation, "transfer": transfer }),
    )));
    // Refusing the source write leaves the committed target's receipt.
    let modlist = app.join("profiles").join(&source).join("modlist.toml");
    #[cfg(unix)]
    let restricted = modlist.parent().unwrap().to_path_buf();
    #[cfg(windows)]
    let restricted = modlist.clone();
    let original = std::fs::metadata(&restricted).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    std::fs::set_permissions(&restricted, readonly).unwrap();
    let applied: Envelope<ProfileTransferOutcome> = state.dispatch(Request::new(
        Op::ProfileTransferApply,
        json!({
            "installationId": installation,
            "action": {
                "kind": "apply",
                "planId": preview.plan_id,
                "transfer": transfer,
            },
        }),
    ));
    std::fs::set_permissions(&restricted, original).unwrap();
    match applied {
        Envelope::Ok {
            result: ProfileTransferOutcome::TargetCommittedSourcePending { .. },
        } => {}
        other => panic!("the refused source write must keep a receipt: {other:?}"),
    }

    let selected: WorkspaceStatusDto = ok(state.dispatch(Request::new(
        Op::SelectInstallation,
        json!({ "installationId": installation }),
    )));
    assert_eq!(selected.pending_transfers.len(), 1);
    assert_eq!(selected.pending_transfers[0].source_member_id, member);
    assert_eq!(selected.catalogue_issues.len(), 1);
    assert_eq!(selected.catalogue_issues[0].file, "broken.json");
}
