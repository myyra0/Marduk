//! P28: synthetic Steam installs and a recording runtime, not runtime qualification.

#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Duration};

use marduk_platform::{
    DEPLOYMENT_MARKER,
    steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe},
};
use marduk_storage::private_views::PrivateViewStore;
use marduk_workspace::Workspace;
use serde_json::{Value, json};
use support::{err, expect_code, ok};
use zip_fixture::{ClassicZip, Record};

const KEY: &str = "Planet_Zoo";
const APP: u32 = 703080;
const FOLDER: &str = "Planet Zoo";
const EXE: &str = "PlanetZoo.exe";
const DATA: &str = "win64/ovldata";
const REPLACED: &str = "animals/fixture.ovl";
const ADDED: &str = "animals/fixture.ovs";
const OLD: &[u8] = b"original";
const NEW: &[u8] = b"replacement";
const COMPANION: &[u8] = b"companion";

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn manifest(client: &Path, app: u32, folder: &str) {
    put(
        &client.join(format!("steamapps/appmanifest_{app}.acf")),
        format!(r#""AppState" {{ "appid" "{app}" "installdir" "{folder}" }}"#).as_bytes(),
    );
}

fn scan(workspace: &mut Workspace, client: &Path, key: &str) -> Vec<String> {
    let result = workspace
        .proof()
        .scan_installations_for(key, &[client.into()]);
    let scan = result.unwrap_or_else(|error| panic!("{key}: Steam scan refused: {error:?}"));
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    scan.candidates
        .into_iter()
        .map(|candidate| {
            assert_eq!(candidate.game_key, key);
            candidate.selection_id
        })
        .collect()
}

fn import(workspace: &mut Workspace, temp: &Path, status: &Value) -> Value {
    let archive = temp.join("structured.zip");
    put(
        &archive,
        &ClassicZip::new(&[
            Record::file(REPLACED.as_bytes(), NEW),
            Record::file(ADDED.as_bytes(), COMPANION),
        ])
        .bytes,
    );
    let preview = ok(
        workspace,
        "import_preview",
        json!({
            "archive": archive, "profileId": status["profile"]["id"], "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": "Structured ovldata files" },
        }),
    );
    let imported = ok(
        workspace,
        "import_apply",
        json!({ "importId": preview["id"] }),
    );
    ok(
        workspace,
        "order",
        json!({
            "atRevision": imported["revision"], "memberIds": [imported["members"][0]["id"]],
        }),
    )["revision"]
        .clone()
}

fn script(path: &Path, body: &str) {
    put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn recording_runtime(workspace: &mut Workspace, client: &Path, temp: &Path, log: &Path) {
    const RUNTIME: u32 = 4183110;
    manifest(client, RUNTIME, "SteamLinuxRuntime");
    let runtime = client.join("steamapps/common/SteamLinuxRuntime");
    script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
    script(
        &runtime.join(RUNTIME_ENTRY_POINT),
        &format!("printf '%s\\n' \"$@\" > '{}'", log.display()),
    );
    let tool = client.join("compatibilitytools.d/fixture-proton");
    script(&tool.join("proton"), "exit 0");
    put(&tool.join("toolmanifest.vdf"), format!(
        r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME}" }}"#,
    ).as_bytes());
    put(&tool.join("compatibilitytool.vdf"), br#""compatibilitytools" { "compat_tools" { "fixture-proton" { "install_path" "." "from_oslist" "windows" "to_oslist" "linux" } } }"#);
    put(&client.join("config/config.vdf"), format!(
        r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{APP}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#,
    ).as_bytes());
    fs::create_dir_all(tool.join("files/share/fonts")).unwrap();
    let compat = client.join(format!("steamapps/compatdata/{APP}"));
    fs::create_dir_all(compat.join("pfx")).unwrap();
    put(
        &compat.join("config_info"),
        format!(
            "Synthetic-1\n/run/host{}/files/share/fonts/\n",
            tool.display()
        )
        .as_bytes(),
    );
    let home = temp.join("home");
    put(&home.join(".steam/steam.pid"), b"4242\n");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(home.join(".steam/steam.pipe"))
            .status()
            .unwrap()
            .success()
    );
    let proc_root = temp.join("proc");
    put(&proc_root.join("4242/comm"), b"steam\n");
    workspace.proof().set_steam_route_inputs(
        vec![client.into()],
        SteamProbe {
            home,
            proc_root,
            extra_tool_paths: Vec::new(),
        },
    );
}

#[test]
fn standard_definition_deploys_restores_and_plays_exact_exe() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common").join(FOLDER);
    let data = root.join(DATA);
    let exe = root.join(EXE);
    put(&exe, b"player marker");
    put(&data.join(REPLACED), OLD);
    put(&data.join("animals/stock.ovl"), b"unrelated stock");
    manifest(&client, APP, FOLDER);

    let mut workspace = Workspace::open(&app).unwrap();
    let picks = scan(&mut workspace, &client, KEY);
    assert_eq!(picks.len(), 1);
    let status = ok(&mut workspace, "setup", json!({ "selectionId": picks[0] }));
    let installation = &status["installation"]["id"];
    let revision = import(&mut workspace, temp.path(), &status);
    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({
            "atRevision": revision, "mode": "linux_hardlink", "settings": "assets_only"
        }),
    );
    assert_eq!(preview["blockers"], json!([]));
    let files = preview["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for (path, backup) in [(REPLACED, true), (ADDED, false)] {
        let target = json!({ "role": "data", "path": path });
        let file = files.iter().find(|file| file["target"] == target).unwrap();
        assert_eq!(file["needsBackup"], backup, "{path}");
    }
    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["phase"], "completed");
    assert!(applied["generationId"].is_string());
    assert!(root.join(DEPLOYMENT_MARKER).is_file());
    drop(workspace);

    let mut workspace = Workspace::open(&app).unwrap();
    assert_eq!(
        ok(&mut workspace, "status", json!({}))["activeGenerationId"],
        applied["generationId"]
    );
    assert_eq!(fs::read(data.join(REPLACED)).unwrap(), NEW);
    assert_eq!(fs::read(data.join(ADDED)).unwrap(), COMPANION);
    assert!(!root.join("animals").exists());
    let restore = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": installation }),
    );
    assert_eq!(restore["operation"]["phase"], "completed");
    assert!(ok(&mut workspace, "status", json!({}))["activeGenerationId"].is_null());
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
    assert_eq!(fs::read(data.join(REPLACED)).unwrap(), OLD);
    assert!(!data.join(ADDED).exists());

    let log = temp.path().join("argv");
    recording_runtime(&mut workspace, &client, temp.path(), &log);
    let launch = json!({
        "installationId": installation, "atRevision": revision, "executable": { "kind": "game" },
    });
    fs::remove_file(&exe).unwrap();
    put(&data.join(EXE), b"right name, wrong root");
    put(&root.join("PlanetZoo.profile.exe"), b"other build");
    expect_code(
        &err(&mut workspace, "launch_preview", launch.clone()),
        "TargetUnavailable",
    );
    assert!(!log.exists());

    put(&exe, b"player marker");
    let intent = ok(&mut workspace, "launch_preview", launch);
    assert_eq!(intent["executable"], json!({ "kind": "game", "path": exe }));
    assert_eq!(intent["workingDirectory"], json!(root));
    assert_eq!(intent["dataRoot"], json!(data));
    assert!(!log.exists());
    let id = intent["launchId"].as_str().unwrap();
    let args = json!({ "launchId": id });
    ok(&mut workspace, "launch_apply", args.clone());
    let view = PrivateViewStore::open(&app)
        .unwrap()
        .get(id.parse().unwrap())
        .unwrap()
        .unwrap()
        .view_root
        .unwrap()
        .join("root")
        .join(DATA);
    assert_eq!(fs::read(view.join(REPLACED)).unwrap(), NEW);
    assert_eq!(fs::read(view.join(ADDED)).unwrap(), COMPANION);

    let exited = (0..100).any(|_| {
        if ok(&mut workspace, "launch_status", args.clone())["launch"]["state"] == "exited" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
        false
    });
    assert!(exited, "recording runtime did not exit");
    let argv = fs::read_to_string(log).unwrap();
    let proton = client.join("compatibilitytools.d/fixture-proton/proton");
    assert!(
        argv.lines().collect::<Vec<_>>().ends_with(&[
            "--",
            proton.to_str().unwrap(),
            "waitforexitandrun",
            exe.to_str().unwrap(),
        ]),
        "wrong executable: {argv:?}"
    );
    assert_eq!(
        ok(&mut workspace, "launch_cleanup", args)["cleanup"]["state"],
        "complete"
    );
    assert_eq!(fs::read(data.join(REPLACED)).unwrap(), OLD);
    assert!(!data.join(ADDED).exists());
    assert_eq!(
        fs::read(data.join("animals/stock.ovl")).unwrap(),
        b"unrelated stock"
    );
    assert_eq!(fs::read(exe).unwrap(), b"player marker");
}

#[test]
fn standard_scan_refuses_wrong_app_and_edition_marker() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common").join(FOLDER);
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    fs::create_dir_all(root.join(DATA)).unwrap();
    put(&root.join(EXE), b"right exe");
    manifest(&client, 493340, FOLDER);
    assert!(scan(&mut workspace, &client, KEY).is_empty(), "wrong AppID");

    fs::remove_file(root.join(EXE)).unwrap();
    put(&root.join("PlanetZoo.profile.exe"), b"other build");
    put(&root.join(DATA).join(EXE), b"wrong root");
    manifest(&client, APP, FOLDER);
    assert!(
        scan(&mut workspace, &client, KEY).is_empty(),
        "missing exact marker"
    );
    assert_eq!(
        ok(&mut workspace, "list_installations", json!({})),
        json!([])
    );
}

#[test]
fn root_definition_without_a_reviewed_router_cannot_deploy_or_play() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/swkotor");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    put(&root.join("swkotor2.exe"), b"sequel");
    manifest(&client, 32370, "swkotor");
    assert!(scan(&mut workspace, &client, "KOTOR").is_empty());
    put(&root.join("swkotor.exe"), b"player");
    let picks = scan(&mut workspace, &client, "KOTOR");
    assert_eq!(picks.len(), 1);
    let status = ok(&mut workspace, "setup", json!({ "selectionId": picks[0] }));
    let at = &status["profile"]["revision"];
    expect_code(
        &err(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": at, "mode": "linux_hardlink", "settings": "assets_only",
            }),
        ),
        "UnsupportedTarget",
    );
    expect_code(
        &err(
            &mut workspace,
            "launch_preview",
            json!({
                "installationId": status["installation"]["id"], "atRevision": at,
                "executable": { "kind": "game" },
            }),
        ),
        "MissingPrerequisite",
    );
    assert!(!root.join("Override").exists());
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn empire_at_war_uses_distinct_markers_but_cannot_register_two_shared_root_owners() {
    const BASE: &str = "starwarsempireatwar_base";
    const EXPANSION: &str = "starwarsempireatwar_foc";
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Star Wars Empire at War");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    manifest(&client, 32470, "Star Wars Empire at War");
    fs::create_dir_all(root.join("GameData/Data")).unwrap();
    fs::create_dir_all(root.join("corruption/Data")).unwrap();
    put(&root.join("corruption/StarWarsG.exe"), b"expansion");
    assert!(
        scan(&mut workspace, &client, BASE).is_empty(),
        "sibling marker"
    );
    let expansion = scan(&mut workspace, &client, EXPANSION);
    assert_eq!(expansion.len(), 1);
    let owner = ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": expansion[0] }),
    );

    put(&root.join("GameData/StarWarsG.exe"), b"base");
    let base = scan(&mut workspace, &client, BASE);
    assert_eq!(base.len(), 1);
    expect_code(
        &err(&mut workspace, "setup", json!({ "selectionId": base[0] })),
        "TargetCollision",
    );
    let after = ok(&mut workspace, "status", json!({}));
    assert_eq!(after["installation"], owner["installation"]);
    assert_eq!(
        ok(&mut workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
