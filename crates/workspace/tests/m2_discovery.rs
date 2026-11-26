use std::{
    fs,
    path::{Path, PathBuf},
};

use marduk_platform::DEPLOYMENT_MARKER;
use marduk_workspace::{Code, Envelope, Purpose, Request, Workspace};
use serde_json::{Value, json};

const TITLE: &str = "Skyrim Special Edition";

fn game_at(root: PathBuf) -> PathBuf {
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("SkyrimSE.exe"), b"fixture\n").unwrap();
    root
}

fn steam_game(library: &Path) -> PathBuf {
    let steamapps = library.join("steamapps");
    let game = game_at(steamapps.join("common").join(TITLE));
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    game
}

fn send(workspace: &mut Workspace, op: &str, args: Value) -> Envelope<Value> {
    let request: Request = serde_json::from_value(json!({ "op": op, "args": args })).unwrap();
    workspace.dispatch(request)
}

fn ok(workspace: &mut Workspace, op: &str, args: Value) -> Value {
    match send(workspace, op, args) {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("{op} failed: {error:?}"),
    }
}

fn list(workspace: &mut Workspace) -> Value {
    ok(workspace, "list_installations", json!({}))
}

fn browse(workspace: &mut Workspace, path: &Path) -> String {
    workspace
        .remember_selection(Purpose::Installation, path.to_path_buf())
        .unwrap()
        .to_string()
}

fn scan_one(workspace: &mut Workspace, client: PathBuf) -> String {
    let scan = workspace.proof().scan_installations(&[client]).unwrap();
    let scan = serde_json::to_value(scan).unwrap();
    let candidates = scan["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["gameKey"], "skyrim_se");
    assert_eq!(scan["issues"], json!([]));
    candidates[0]["selectionId"].as_str().unwrap().to_owned()
}

#[test]
fn scan_then_browse_reuses_verified_installation() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("steam");
    let a = steam_game(&client);
    let b = game_at(temp.path().join("manual"));
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let picked = scan_one(&mut workspace, client);
    assert_eq!(list(&mut workspace), json!([]));
    let scanned = ok(&mut workspace, "setup", json!({ "selectionId": picked }));
    let picked = browse(&mut workspace, &a);
    let browsed = ok(&mut workspace, "setup", json!({ "selectionId": picked }));
    let a_id = scanned["installation"]["id"].as_str().unwrap();
    assert_eq!(browsed["installation"]["id"], a_id);
    assert_eq!(list(&mut workspace).as_array().unwrap().len(), 1);

    let manual = ok(&mut workspace, "setup", json!({ "gameDir": b }));
    let b_id = manual["installation"]["id"].as_str().unwrap();
    assert_ne!(a_id, b_id);
    let installations = list(&mut workspace);
    assert_eq!(installations.as_array().unwrap().len(), 2);
    assert_eq!(installations[0]["id"], a_id);
    assert_eq!(installations[1]["id"], b_id);
    assert_eq!(installations[0]["gameKey"], "skyrim_se");
    assert_eq!(installations[1]["gameKey"], "skyrim_se");
    assert!(!a.join(DEPLOYMENT_MARKER).exists());
    assert!(!b.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn scan_token_does_not_rebind_replaced_installation() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("steam");
    let game = steam_game(&client);
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let picked = scan_one(&mut workspace, client);
    fs::rename(&game, temp.path().join("original")).unwrap();
    game_at(game.clone());

    match send(&mut workspace, "setup", json!({ "selectionId": picked })) {
        Envelope::Error { error } => assert_eq!(error.code, Code::TargetUnavailable),
        Envelope::Ok { result } => panic!("scan token accepted a replacement: {result}"),
    }
    assert_eq!(list(&mut workspace), json!([]));
    assert!(!game.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn selection_change_discards_old_installation_token() {
    let temp = tempfile::tempdir().unwrap();
    let a = game_at(temp.path().join("first"));
    let b = game_at(temp.path().join("second"));
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let registered_b = ok(&mut workspace, "setup", json!({ "gameDir": b }));
    let registered_a = ok(&mut workspace, "setup", json!({ "gameDir": a }));
    let a_id = &registered_a["installation"]["id"];
    let b_id = &registered_b["installation"]["id"];

    let consumed = browse(&mut workspace, &a);
    ok(&mut workspace, "setup", json!({ "selectionId": consumed }));
    let old = browse(&mut workspace, &a);
    let selected = ok(
        &mut workspace,
        "select_installation",
        json!({ "installationId": b_id }),
    );
    assert_eq!(&selected["installation"]["id"], b_id);

    for token in [old, consumed] {
        match send(&mut workspace, "setup", json!({ "selectionId": token })) {
            Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
            Envelope::Ok { result } => panic!("invalid installation token was accepted: {result}"),
        }
    }
    let installations = list(&mut workspace);
    assert_eq!(installations.as_array().unwrap().len(), 2);
    assert_eq!(&installations[0]["id"], b_id);
    assert_eq!(installations[0]["selected"], true);
    assert_eq!(&installations[1]["id"], a_id);
    assert_eq!(installations[1]["selected"], false);
}

#[test]
fn unavailable_installation_stays_registered() {
    let temp = tempfile::tempdir().unwrap();
    let a = game_at(temp.path().join("first"));
    let b = game_at(temp.path().join("second"));
    let app = temp.path().join("app");
    let mut workspace = Workspace::open(&app).unwrap();
    let registered_a = ok(&mut workspace, "setup", json!({ "gameDir": a }));
    let registered_b = ok(&mut workspace, "setup", json!({ "gameDir": b }));
    assert_eq!(registered_b["availability"]["target"]["available"], true);
    let a_id = &registered_a["installation"]["id"];
    let b_id = &registered_b["installation"]["id"];
    fs::rename(&a, temp.path().join("disconnected")).unwrap();

    let selected = ok(
        &mut workspace,
        "select_installation",
        json!({ "installationId": a_id }),
    );
    assert_eq!(selected["installation"], registered_a["installation"]);
    assert_eq!(selected["availability"]["target"]["available"], false);
    drop(workspace);

    let mut workspace = Workspace::open(&app).unwrap();
    let installations = list(&mut workspace);
    assert_eq!(installations.as_array().unwrap().len(), 2);
    assert_eq!(&installations[0]["id"], a_id);
    assert_eq!(
        installations[0]["label"],
        registered_a["installation"]["label"]
    );
    assert_eq!(installations[0]["selected"], true);
    assert_eq!(installations[0]["target"]["available"], false);
    let selected = ok(
        &mut workspace,
        "select_installation",
        json!({ "installationId": b_id }),
    );
    assert_eq!(selected["installation"], registered_b["installation"]);
    assert_eq!(
        selected["availability"]["target"],
        registered_b["availability"]["target"]
    );
    assert!(!a.exists());
}

#[cfg(target_os = "linux")]
#[test]
fn settings_use_only_the_verified_steam_library() {
    fn seed_settings(root: &Path) -> PathBuf {
        let user = root.join("steamapps/compatdata/489830/pfx/drive_c/users/steamuser");
        fs::create_dir_all(user.join("AppData/Local").join(TITLE)).unwrap();
        let ini = user.join("Documents/My Games").join(TITLE);
        fs::create_dir_all(&ini).unwrap();
        ini
    }

    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    let library = temp.path().join("library");
    let game = steam_game(&library);
    let stale_ini = seed_settings(&client);
    fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#,
            library.to_str().unwrap()
        ),
    )
    .unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let picked = scan_one(&mut workspace, client);
    ok(&mut workspace, "setup", json!({ "selectionId": picked }));
    assert_eq!(list(&mut workspace)[0]["settings"]["available"], false);

    let ini = seed_settings(&library);
    assert_eq!(list(&mut workspace)[0]["settings"]["available"], true);
    let picked = browse(&mut workspace, &game);
    ok(&mut workspace, "setup", json!({ "selectionId": picked }));
    assert_eq!(list(&mut workspace)[0]["settings"]["available"], true);

    fs::remove_dir(&ini).unwrap();
    assert_eq!(list(&mut workspace)[0]["settings"]["available"], false);
    assert!(!ini.exists());
    assert!(stale_ini.is_dir());
}

#[test]
fn setup_args_require_one_identity_and_library_only_with_a_path() {
    let temp = tempfile::tempdir().unwrap();
    let library = temp.path().join("library");
    let game = steam_game(&library);
    let steamapps = library.join("steamapps");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    for args in [
        json!({}),
        json!({ "gameDir": game, "selectionId": "1" }),
        json!({ "selectionId": "1", "steamLibrary": steamapps }),
        json!({ "steamLibrary": steamapps }),
        json!({ "gameDir": game, "steamLibrary": "" }),
    ] {
        match send(&mut workspace, "setup", args.clone()) {
            Envelope::Error { error } => assert_eq!(
                error.code,
                Code::InvalidRequest,
                "arguments: {args}, got {error:?}"
            ),
            Envelope::Ok { result } => {
                panic!("invalid setup arguments were accepted: {args} -> {result}")
            }
        }
    }
    assert_eq!(list(&mut workspace), json!([]));
}

#[test]
fn unknown_installation_selection_is_invalid_request() {
    let temp = tempfile::tempdir().unwrap();
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    for id in ["999", "0", "01", "abc", ""] {
        match send(
            &mut workspace,
            "select_installation",
            json!({ "installationId": id }),
        ) {
            Envelope::Error { error } => assert_eq!(
                error.code,
                Code::InvalidRequest,
                "unknown or malformed id {id:?}"
            ),
            Envelope::Ok { result } => panic!("unknown id {id:?} selected {result}"),
        }
    }
}

#[test]
fn selection_change_keeps_archive_tokens() {
    let temp = tempfile::tempdir().unwrap();
    let a = game_at(temp.path().join("first"));
    let b = game_at(temp.path().join("second"));
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let registered_a = ok(&mut workspace, "setup", json!({ "gameDir": a }));
    let archive = temp.path().join("mods.zip");
    fs::write(&archive, b"not a zip").unwrap();
    let token = browse_archive(&mut workspace, &archive);
    let registered_b = ok(&mut workspace, "setup", json!({ "gameDir": b }));
    let a_id = registered_a["installation"]["id"].as_str().unwrap();
    let b_id = registered_b["installation"]["id"].as_str().unwrap();
    assert_ne!(a_id, b_id, "the second setup selected a new registration");
    let installations = list(&mut workspace);
    let selected = installations
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == b_id)
        .expect("B is registered");
    assert_eq!(selected["selected"], true, "B is the selected registration");

    let at_revision = ok(&mut workspace, "status", json!({}))["profile"]["revision"]
        .as_str()
        .expect("B has a Default profile")
        .to_owned();
    let preview = |workspace: &mut Workspace| {
        send(
            workspace,
            "import_preview",
            json!({
                "selectionId": token,
                "profileId": b_id,
                "at": at_revision,
                "target": { "kind": "append", "name": "Example" },
            }),
        )
    };
    let first = match preview(&mut workspace) {
        Envelope::Error { error } => error.code,
        Envelope::Ok { result } => panic!("an invalid archive was admitted: {result}"),
    };
    // A qualified stage consumed the picker and refuses the replay; an
    // unqualified stage refuses before the handle is consumed, so the handle
    // is still available for another preview.
    let expected = match first {
        Code::UnsupportedContainer | Code::InvalidContainer => Code::InvalidRequest,
        Code::StageUnavailable => Code::StageUnavailable,
        other => panic!("unexpected first preview result: {other:?}"),
    };
    match preview(&mut workspace) {
        Envelope::Error { error } => assert_eq!(error.code, expected),
        Envelope::Ok { result } => panic!("a consumed archive handle was replayed: {result}"),
    }
}

fn browse_archive(workspace: &mut Workspace, path: &Path) -> String {
    workspace
        .remember_selection(Purpose::Archive, path.to_path_buf())
        .unwrap()
        .to_string()
}

#[test]
fn scan_mints_at_most_32_candidates() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("steam");
    let client_apps = client.join("steamapps");
    fs::create_dir_all(&client_apps).unwrap();
    let mut entries = String::new();
    for index in 0..33 {
        let library = temp.path().join(format!("library-{index}"));
        let steamapps = library.join("steamapps");
        let title = format!("Game {index}");
        game_at(steamapps.join("common").join(&title));
        fs::write(
            steamapps.join("appmanifest_489830.acf"),
            format!(r#""AppState" {{ "appid" "489830" "installdir" "{title}" }}"#),
        )
        .unwrap();
        entries.push_str(&format!(
            r#""{index}" {{ "path" "{}" }}"#,
            library.to_str().unwrap().replace('\\', "\\\\")
        ));
    }
    fs::write(
        client_apps.join("libraryfolders.vdf"),
        format!(r#""libraryfolders" {{ {entries} }}"#),
    )
    .unwrap();

    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let scan = workspace
        .proof()
        .scan_installations(&[client])
        .expect("scan succeeds");
    let scan = serde_json::to_value(scan).unwrap();
    let candidates = scan["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 32);
    let mut handles: Vec<&str> = candidates
        .iter()
        .map(|candidate| candidate["selectionId"].as_str().unwrap())
        .collect();
    handles.sort_unstable();
    handles.dedup();
    assert_eq!(handles.len(), 32, "every candidate keeps its own handle");

    // Consuming one changes selection, which by contract invalidates the other
    // outstanding installation handles; the bound is about issuance.
    let picked = candidates[0]["selectionId"].as_str().unwrap().to_owned();
    ok(&mut workspace, "setup", json!({ "selectionId": picked }));
    assert_eq!(list(&mut workspace).as_array().unwrap().len(), 1);
}
