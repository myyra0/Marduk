mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use marduk_workspace::{GameCapabilities, game_catalog, game_catalog_at};
use serde_json::{Value, json};
use support::{Fixture, expect_code, expect_ok};
use zip_fixture::{ClassicZip, Record};

#[test]
fn games_returns_the_builtin_capability_catalog_without_an_installation() {
    let mut fixture = Fixture::new();
    let result = expect_ok(fixture.send("games", json!({})));
    let typed: Vec<GameCapabilities> = serde_json::from_value(result.clone()).unwrap();
    assert_eq!(typed.len(), 144);
    assert_eq!(serde_json::to_value(typed).unwrap(), result);
    assert!(
        result
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["source"] == "builtin")
    );
}

#[test]
fn games_lists_user_metadata_without_shadowing_or_installation_authority() {
    use marduk_workspace::{Purpose, Workspace};
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let games = directory.path().join("games");
    fs::create_dir(&games).unwrap();
    let user = json!({
        "name": "Daffy",
        "id": "daffy",
        "behaviour": "plain_files",
        "folder": "Daffy",
        "exe": "bin/daffy.exe",
        "saves": {"kind": "documents", "roots": [
            {"relative": "My Games/Daffy/Saves", "extensions": ["sav"]}
        ]}
    });
    fs::write(games.join("daffy.json"), user.to_string()).unwrap();
    fs::write(games.join("bad.json"), "{ incomplete").unwrap();
    fs::write(
        games.join("SKYRIM_SE.json"),
        json!({
            "name": "Not Skyrim", "id": "SKYRIM_SE", "behaviour": "plain_files",
            "folder": "Impostor", "exe": "impostor.exe"
        })
        .to_string(),
    )
    .unwrap();
    let mut workspace = Workspace::open(directory.path()).unwrap();
    let result = support::ok(&mut workspace, "games", json!({}));
    let entries = result.as_array().unwrap();
    assert_eq!(entries.len(), game_catalog().len() + 1);
    assert_eq!(
        entries.last().unwrap(),
        &json!({
            "key": "daffy", "displayName": "Daffy", "source": "user", "deploy": "files",
            "launch": "in_root", "plugin": "none", "settings": "none", "save": "documents",
            "archive": "none", "availability": "not_evaluated"
        })
    );
    assert_eq!(
        entries
            .iter()
            .find(|entry| entry["key"] == "skyrim_se")
            .unwrap()["source"],
        "builtin"
    );
    let install = directory.path().join("Daffy");
    fs::create_dir_all(install.join("bin")).unwrap();
    fs::write(install.join("bin/daffy.exe"), "").unwrap();
    let selection_id = workspace
        .remember_selection_for(Purpose::Installation, Some("daffy"), install.clone())
        .expect("user catalogue title admits manual selection");
    let setup = support::ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": selection_id.to_string(), "gameKey": "daffy" }),
    );
    assert!(setup["installation"]["id"].is_string());
    let listed = support::ok(&mut workspace, "list_installations", json!({}));
    assert_eq!(listed[0]["gameKey"], "daffy");
}

#[test]
fn user_socket_json_in_app_data_binds_behaviour_and_allows_setup_and_import() {
    use marduk_workspace::{Purpose, Workspace};
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let app = directory.path().join("app");
    let games = app.join("games");
    fs::create_dir_all(&games).unwrap();
    fs::write(
        games.join("custom_ue5.json"),
        json!({
            "id": "custom_ue5",
            "name": "Custom UE5",
            "behaviour": "ue5",
            "folder": "CustomUE5",
            "exe": "CustomUE5.exe",
            "data": "CustomUE5",
            "steam": 999999
        })
        .to_string(),
    )
    .unwrap();
    let mut workspace = Workspace::open(&app).unwrap();
    let entries = support::ok(&mut workspace, "games", json!({}));
    assert!(entries.as_array().unwrap().iter().any(|entry| {
        entry["key"] == "custom_ue5"
            && entry["displayName"] == "Custom UE5"
            && entry["source"] == "user"
            && entry["deploy"] == "files"
            && entry["launch"] == "in_root"
    }));

    let install = directory.path().join("CustomUE5");
    fs::create_dir_all(install.join("CustomUE5")).unwrap();
    fs::write(install.join("CustomUE5.exe"), b"").unwrap();
    let selection = workspace
        .remember_selection_for(Purpose::Installation, Some("custom_ue5"), install.clone())
        .expect("user socket without explicit store lockout admits manual selection");
    let registered = support::ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": selection.to_string(), "gameKey": "custom_ue5" }),
    );
    assert!(registered["installation"]["id"].is_string());
    let listed = support::ok(&mut workspace, "list_installations", json!({}));
    assert_eq!(listed[0]["gameKey"], "custom_ue5");

    let profile = support::ok(&mut workspace, "status", json!({}))["profile"].clone();
    let archive = directory.path().join("mod.zip");
    fs::write(
        &archive,
        &ClassicZip::new(&[Record::file(b"Content/Paks/test.pak", b"pak")]).bytes,
    )
    .unwrap();
    let preview = support::ok(
        &mut workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile["id"],
            "at": profile["revision"],
            "target": { "kind": "append", "name": "TestPak" },
        }),
    );
    assert_eq!(
        preview["files"],
        json!([{ "role": "data", "path": "Content/Paks/test.pak" }])
    );
}

#[test]
fn status_reports_refused_user_files_without_dropping_valid_rows() {
    use marduk_workspace::Workspace;
    use std::fs;

    let directory = tempfile::tempdir().unwrap();
    let games = directory.path().join("games");
    fs::create_dir(&games).unwrap();
    let valid = json!({
        "name": "Daffy",
        "id": "daffy",
        "behaviour": "plain_files",
        "folder": "Daffy",
        "exe": "bin/daffy.exe"
    });
    fs::write(games.join("daffy.json"), valid.to_string()).unwrap();
    fs::write(games.join("bad.json"), "{ incomplete").unwrap();
    let mut workspace = Workspace::open(directory.path()).unwrap();

    let status = support::ok(&mut workspace, "status", json!({}));
    let issues = status["catalogueIssues"].as_array().unwrap();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0]["file"], "bad.json");
    assert!(
        !issues[0]["reason"]
            .as_str()
            .unwrap_or_default()
            .contains(directory.path().to_str().unwrap()),
        "issue must not carry the app-data path: {:?}",
        issues[0]
    );

    let entries = support::ok(&mut workspace, "games", json!({}));
    let entries = entries.as_array().unwrap();
    assert_eq!(entries.len(), game_catalog().len() + 1);
    assert!(
        entries
            .iter()
            .any(|entry| entry["key"] == "daffy" && entry["source"] == "user")
    );
}

#[test]
fn catalogue_can_be_read_before_storage_exists() {
    let temp = tempfile::tempdir().unwrap();
    let absent_root = temp.path().join("absent");
    assert_eq!(game_catalog_at(&absent_root), game_catalog());
    assert!(!absent_root.exists());
}

#[test]
fn games_response_matches_the_onboarding_fixture() {
    let mut fixture = Fixture::new();
    let response = fixture.send("games", json!({}));
    let golden: Value = serde_json::from_str(include_str!(
        "../../../app/src/transport/fixtures/games.json"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(response).unwrap(), golden);
}

#[test]
fn games_rejects_arguments_instead_of_selecting_or_filtering() {
    let mut fixture = Fixture::new();
    let error = support::expect_error(fixture.send("games", json!({"gameKey": "skyrim_se"})));
    expect_code(&error, "InvalidRequest");
}
