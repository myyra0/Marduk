#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_core::targets::RootRole;
use marduk_games::GameTarget;
use marduk_workspace::Workspace;
use serde_json::{Value, json};
use support::{err, expect_code, ok};
use zip_fixture::{ClassicZip, Record};

const PROBE_OK_NOOP: &str = r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *) exit 0;;
esac"#;

fn setup_skyrim(root: &Path) -> PathBuf {
    let game = root.join("Skyrim Special Edition");
    fs::create_dir_all(game.join("Data")).unwrap();
    let exe = game.join("SkyrimSE.exe");
    fs::write(&exe, b"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    game
}

fn fake_wrapper(bin: &Path) -> PathBuf {
    let path = bin.join("bwrap");
    fs::create_dir_all(bin).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{PROBE_OK_NOOP}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn import_and_enable(
    workspace: &mut Workspace,
    archive_path: &Path,
    records: &[Record<'_>],
    name: &str,
) -> (Value, u64) {
    fs::write(archive_path, ClassicZip::new(records).bytes).unwrap();
    let status = ok(workspace, "status", json!({}));
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": archive_path,
            "profileId": status["profile"]["id"],
            "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": name },
        }),
    );
    let imported = ok(
        workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    let member_id = imported["members"][0]["id"].as_str().unwrap().to_owned();
    let mod_id: u64 = imported["members"][0]["modId"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let ordered = ok(
        workspace,
        "order",
        json!({
            "atRevision": imported["revision"],
            "memberIds": [member_id],
        }),
    );
    (ordered, mod_id)
}

#[test]
fn gameroot_and_data_overlays_resolve_to_distinct_view_roots() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let game = setup_skyrim(temp.path());
    let wrapper = fake_wrapper(&temp.path().join("bin"));

    let mut workspace = Workspace::open(&app).unwrap();
    workspace.proof().set_game_target(GameTarget::Native);
    workspace.proof().set_view_wrapper(wrapper);
    workspace.proof().set_settings_roles(Vec::new());

    let setup = ok(&mut workspace, "setup", json!({ "gameDir": game }));
    let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();

    let (ordered, mod_id) = import_and_enable(
        &mut workspace,
        &temp.path().join("gameroot.zip"),
        &[
            Record::file(b"example.esp", b"data plugin bytes"),
            Record::file(b"dinput8.dll", b"gameroot proxy bytes"),
        ],
        "GameRoot + Data",
    );
    workspace
        .proof()
        .set_target_root(mod_id, "dinput8.dll", RootRole::GameRoot);

    let intent = ok(
        &mut workspace,
        "launch_preview",
        json!({
            "installationId": installation_id,
            "atRevision": ordered["revision"],
            "executable": { "kind": "game" },
        }),
    );
    let launch_id = intent["launchId"].as_str().unwrap().to_owned();
    ok(
        &mut workspace,
        "launch_apply",
        json!({ "launchId": launch_id }),
    );

    let view_root = app.join("views").join(&launch_id).join("root");
    let linked_dll = view_root.join("dinput8.dll");
    let linked_esp = view_root.join("Data/example.esp");
    assert!(
        linked_dll.is_file(),
        "GameRoot file missing from shadow root"
    );
    assert!(linked_esp.is_file(), "Data file missing from shadow Data");
    assert_eq!(fs::read(&linked_dll).unwrap(), b"gameroot proxy bytes");
    assert_eq!(fs::read(&linked_esp).unwrap(), b"data plugin bytes");

    let mod_dir = app.join("mods").join(mod_id.to_string());
    let dll_meta = fs::symlink_metadata(&linked_dll).unwrap();
    let src_dll_meta = fs::symlink_metadata(mod_dir.join("dinput8.dll")).unwrap();
    assert_eq!(
        (dll_meta.dev(), dll_meta.ino()),
        (src_dll_meta.dev(), src_dll_meta.ino())
    );

    let esp_meta = fs::symlink_metadata(&linked_esp).unwrap();
    let src_esp_meta = fs::symlink_metadata(mod_dir.join("example.esp")).unwrap();
    assert_eq!(
        (esp_meta.dev(), esp_meta.ino()),
        (src_esp_meta.dev(), src_esp_meta.ino())
    );

    assert!(!game.join("dinput8.dll").exists());
    assert!(!game.join("Data/example.esp").exists());

    for _ in 0..400 {
        let status = ok(
            &mut workspace,
            "launch_status",
            json!({ "launchId": launch_id }),
        );
        if status["launch"]["state"] == json!("exited") {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let cleaned = ok(
        &mut workspace,
        "launch_cleanup",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    let output = app.join("profiles/1/output");
    assert!(!output.join("dinput8.dll").exists());
    assert!(!output.join("Data/dinput8.dll").exists());
    assert!(!output.join("Data/example.esp").exists());
}

#[test]
fn plugin_settings_target_in_resolved_entries_still_refuses() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let game = setup_skyrim(temp.path());
    let wrapper = fake_wrapper(&temp.path().join("bin"));

    let mut workspace = Workspace::open(&app).unwrap();
    workspace.proof().set_game_target(GameTarget::Native);
    workspace.proof().set_view_wrapper(wrapper);
    workspace.proof().set_settings_roles(Vec::new());

    let setup = ok(&mut workspace, "setup", json!({ "gameDir": game }));
    let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();

    let (ordered, mod_id) = import_and_enable(
        &mut workspace,
        &temp.path().join("settings.zip"),
        &[Record::file(b"plugins.txt", b"*Example.esp\n")],
        "Settings Target",
    );
    workspace
        .proof()
        .set_target_root(mod_id, "plugins.txt", RootRole::PluginSettings);

    let refusal = err(
        &mut workspace,
        "launch_preview",
        json!({
            "installationId": installation_id,
            "atRevision": ordered["revision"],
            "executable": { "kind": "game" },
        }),
    );
    expect_code(&refusal, "UnsupportedTarget");
}
