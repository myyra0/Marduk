//! Title-scoped discovery and picking. A scan or manual handle proves one
//! title's layout; setup may confirm that title but never retarget it.

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{Code, Envelope, Purpose, Workspace};
use serde_json::{Value, json};
use support::{err, expect_code, ok, send};

fn skyrim_at(root: PathBuf) -> PathBuf {
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("SkyrimSE.exe"), b"fixture\n").unwrap();
    root
}

fn openmw_at(root: PathBuf) -> PathBuf {
    fs::create_dir_all(root.join("Data Files")).unwrap();
    fs::write(root.join("Morrowind.exe"), b"fixture\n").unwrap();
    root
}

fn steam_client(client: &Path, title: &str, app_id: u32, game: impl FnOnce(PathBuf) -> PathBuf) {
    let steamapps = client.join("steamapps");
    game(steamapps.join("common").join(title));
    fs::write(
        steamapps.join(format!("appmanifest_{app_id}.acf")),
        format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{title}" }}"#),
    )
    .unwrap();
}

fn scan(workspace: &mut Workspace, game_key: &str, client: &Path) -> Value {
    let scan = workspace
        .proof()
        .scan_installations_for(game_key, &[client.to_path_buf()])
        .unwrap();
    serde_json::to_value(scan).unwrap()
}

fn list(workspace: &mut Workspace) -> Value {
    ok(workspace, "list_installations", json!({}))
}

#[test]
fn scan_is_scoped_to_each_builtin_title() {
    let temp = tempfile::tempdir().unwrap();
    let skyrim_client = temp.path().join("skyrim-client");
    steam_client(&skyrim_client, "Skyrim Special Edition", 489830, skyrim_at);
    let openmw_client = temp.path().join("openmw-client");
    steam_client(&openmw_client, "Morrowind", 22320, openmw_at);

    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let skyrim = scan(&mut workspace, "skyrim_se", &skyrim_client);
    assert_eq!(skyrim["issues"], json!([]));
    assert_eq!(skyrim["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(skyrim["candidates"][0]["gameKey"], "skyrim_se");

    let openmw = scan(&mut workspace, "morrowind_openmw", &openmw_client);
    assert_eq!(openmw["issues"], json!([]));
    assert_eq!(openmw["candidates"].as_array().unwrap().len(), 1);
    assert_eq!(openmw["candidates"][0]["gameKey"], "morrowind_openmw");

    // A title's scan never admits another title's Steam library.
    let wrong_skyrim = scan(&mut workspace, "skyrim_se", &openmw_client);
    assert_eq!(wrong_skyrim["candidates"], json!([]));
    let wrong_openmw = scan(&mut workspace, "morrowind_openmw", &skyrim_client);
    assert_eq!(wrong_openmw["candidates"], json!([]));

    let unknown = err(
        &mut workspace,
        "scan_installations",
        json!({ "gameKey": "not_a_title" }),
    );
    expect_code(&unknown, "TargetUnavailable");
}

#[test]
fn manual_pick_binds_each_title_to_its_own_layout() {
    let temp = tempfile::tempdir().unwrap();
    let skyrim = skyrim_at(temp.path().join("Skyrim Special Edition"));
    let openmw = openmw_at(temp.path().join("Morrowind"));
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let skyrim_pick = workspace
        .remember_selection_for(Purpose::Installation, Some("skyrim_se"), skyrim)
        .unwrap()
        .to_string();
    let skyrim_setup = ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": skyrim_pick, "gameKey": "skyrim_se" }),
    );
    assert!(skyrim_setup["installation"]["id"].is_string());

    let openmw_pick = workspace
        .remember_selection_for(Purpose::Installation, Some("morrowind_openmw"), openmw)
        .unwrap()
        .to_string();
    let openmw_setup = ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": openmw_pick, "gameKey": "morrowind_openmw" }),
    );
    assert!(openmw_setup["installation"]["id"].is_string());

    let listed = list(&mut workspace);
    assert_eq!(listed.as_array().unwrap().len(), 2);
    assert_eq!(listed[0]["gameKey"], "skyrim_se");
    assert_eq!(listed[1]["gameKey"], "morrowind_openmw");
}

#[test]
fn a_handle_for_one_title_registers_nothing_for_another() {
    let temp = tempfile::tempdir().unwrap();
    let skyrim = skyrim_at(temp.path().join("Skyrim Special Edition"));
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let pick = workspace
        .remember_selection_for(Purpose::Installation, Some("skyrim_se"), skyrim)
        .unwrap()
        .to_string();
    let refusal = err(
        &mut workspace,
        "setup",
        json!({ "selectionId": pick, "gameKey": "morrowind_openmw" }),
    );
    expect_code(&refusal, "TargetUnavailable");
    assert_eq!(list(&mut workspace), json!([]));

    // The refused handle was consumed; replay stays inert.
    match send(
        &mut workspace,
        "setup",
        json!({ "selectionId": pick, "gameKey": "skyrim_se" }),
    ) {
        Envelope::Error { error } => assert_eq!(error.code, Code::InvalidRequest),
        Envelope::Ok { result } => panic!("a consumed cross-title handle was replayed: {result}"),
    }
    assert_eq!(list(&mut workspace), json!([]));
}

#[test]
fn a_scan_handle_for_one_title_registers_nothing_for_another() {
    let temp = tempfile::tempdir().unwrap();
    let openmw_client = temp.path().join("openmw-client");
    steam_client(&openmw_client, "Morrowind", 22320, openmw_at);
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let scan = scan(&mut workspace, "morrowind_openmw", &openmw_client);
    let pick = scan["candidates"][0]["selectionId"]
        .as_str()
        .unwrap()
        .to_owned();
    let refusal = err(
        &mut workspace,
        "setup",
        json!({ "selectionId": pick, "gameKey": "skyrim_se" }),
    );
    expect_code(&refusal, "TargetUnavailable");
    assert_eq!(list(&mut workspace), json!([]));
}
