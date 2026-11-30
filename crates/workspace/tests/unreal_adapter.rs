//! P25 synthetic Steam install; game, loader and Proton binaries are not run.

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

const KEY: &str = "Crash_Bandicoot_4";
const APP: u32 = 1378990;
const FOLDER: &str = "Crash Bandicoot 4";
const PROJECT: &str = "Lava";
const EXE: &str = "Lava/Binaries/Win64/CrashBandicoot4.exe";
const EXE_BYTES: &[u8] = b"synthetic player marker";
const DECOY: &str = "Lava/Binaries/Win64/OtherEdition.exe";
const ORIGINAL: &[u8] = b"previous movie";
const PACK: [(&str, &[u8]); 2] = [
    ("Content/Movies/Fixture.mp4", b"opaque movie bytes"),
    (
        "Binaries/Win64/ue4ss/Mods/Fixture/Scripts/main.lua",
        b"opaque script bytes",
    ),
];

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

fn scan(workspace: &mut Workspace, client: &Path) -> Vec<String> {
    let result = workspace
        .proof()
        .scan_installations_for(KEY, &[client.into()]);
    assert!(result.is_ok(), "{KEY}: registered Steam scan: {result:?}");
    let scan = result.unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    scan.candidates
        .into_iter()
        .map(|candidate| {
            assert_eq!(candidate.game_key, KEY);
            candidate.selection_id
        })
        .collect()
}

fn import(workspace: &mut Workspace, base: &Path, status: &Value) -> Value {
    let archive = base.join("structured.zip");
    let records = PACK.map(|(path, bytes)| Record::file(path.as_bytes(), bytes));
    put(&archive, &ClassicZip::new(&records).bytes);
    let preview = ok(
        workspace,
        "import_preview",
        json!({
            "archive": archive, "profileId": status["profile"]["id"], "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": "Structured project files" },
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
        json!({ "atRevision": imported["revision"], "memberIds": [imported["members"][0]["id"]] }),
    )["revision"]
        .clone()
}

fn script(path: &Path, body: &str) {
    put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn recording_runtime(workspace: &mut Workspace, client: &Path, temp: &Path) {
    const RUNTIME: u32 = 4183110;
    manifest(client, RUNTIME, "SteamLinuxRuntime");
    let runtime = client.join("steamapps/common/SteamLinuxRuntime");
    script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
    script(
        &runtime.join(RUNTIME_ENTRY_POINT),
        &format!("printf '%s\\n' \"$@\" > '{}'", temp.join("argv").display()),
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
            tool.display(),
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
fn structured_project_files_deploy_restore_and_play_the_exact_shipping_executable() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common").join(FOLDER);
    let data = root.join(PROJECT);
    let exe = root.join(EXE);
    let movie = data.join(PACK[0].0);
    let script = data.join(PACK[1].0);
    let mut workspace = Workspace::open(&app).unwrap();
    put(&exe, EXE_BYTES);
    manifest(&client, APP, FOLDER);
    let picks = scan(&mut workspace, &client);
    assert_eq!(picks.len(), 1, "exact Steam app and shipping executable");
    let status = ok(&mut workspace, "setup", json!({ "selectionId": picks[0] }));
    let installation = &status["installation"]["id"];
    put(&movie, ORIGINAL);
    let revision = import(&mut workspace, temp.path(), &status);
    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({ "atRevision": revision, "mode": "linux_hardlink", "settings": "assets_only" }),
    );
    assert_eq!(preview["blockers"], json!([]));
    let files = preview["files"].as_array().unwrap();
    assert_eq!(files.len(), PACK.len());
    for (index, (path, _)) in PACK.iter().enumerate() {
        let file = files
            .iter()
            .find(|file| file["target"] == json!({ "role": "data", "path": path }))
            .unwrap_or_else(|| panic!("missing project target {path}: {files:?}"));
        assert_eq!(file["needsBackup"], index == 0, "{path}");
    }
    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["phase"], "completed");
    assert!(root.join(DEPLOYMENT_MARKER).is_file());
    drop(workspace);

    let mut workspace = Workspace::open(&app).unwrap();
    assert!(applied["generationId"].is_string());
    assert_eq!(
        ok(&mut workspace, "status", json!({}))["activeGenerationId"],
        applied["generationId"]
    );
    for (path, bytes) in PACK {
        assert_eq!(fs::read(data.join(path)).unwrap(), bytes, "{path}");
        assert!(!root.join(path).exists(), "wrote outside project: {path}");
    }
    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": installation }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(ok(&mut workspace, "status", json!({}))["activeGenerationId"].is_null());
    assert_eq!(fs::read(&movie).unwrap(), ORIGINAL);
    assert!(!script.exists());
    assert_eq!(fs::read(&exe).unwrap(), EXE_BYTES);
    assert!(!root.join(DEPLOYMENT_MARKER).exists());

    recording_runtime(&mut workspace, &client, temp.path());
    let launch = json!({
        "installationId": installation, "atRevision": revision, "executable": { "kind": "game" },
    });
    fs::remove_file(&exe).unwrap();
    put(&root.join(DECOY), EXE_BYTES);
    put(&root.join("CrashBandicoot4.exe"), EXE_BYTES);
    expect_code(
        &err(&mut workspace, "launch_preview", launch.clone()),
        "TargetUnavailable",
    );
    let log = temp.path().join("argv");
    assert!(!log.exists());

    put(&exe, EXE_BYTES);
    let intent = ok(&mut workspace, "launch_preview", launch);
    assert_eq!(intent["executable"], json!({ "kind": "game", "path": exe }));
    assert_eq!(intent["workingDirectory"], json!(root));
    assert_eq!(intent["gameRoot"], json!(root));
    assert_eq!(intent["dataRoot"], json!(data));
    assert_eq!(intent["settings"], json!([]));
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
        .join(PROJECT);
    for (path, bytes) in PACK {
        assert_eq!(fs::read(view.join(path)).unwrap(), bytes, "{path}");
    }
    let exited = (0..100).any(|_| {
        if ok(&mut workspace, "launch_status", args.clone())["launch"]["state"] == "exited" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
        false
    });
    assert!(exited, "synthetic runtime did not exit");
    let argv = fs::read_to_string(log).unwrap();
    let argv: Vec<_> = argv.lines().collect();
    let proton = client.join("compatibilitytools.d/fixture-proton/proton");
    assert!(
        argv.ends_with(&[
            "--",
            proton.to_str().unwrap(),
            "waitforexitandrun",
            exe.to_str().unwrap()
        ]),
        "expected exact shipping executable, not a wrapper or loader: {argv:?}",
    );
    assert_eq!(
        ok(&mut workspace, "launch_cleanup", args)["cleanup"]["state"],
        "complete"
    );
    assert_eq!(fs::read(&movie).unwrap(), ORIGINAL);
    assert!(!script.exists());
}

#[test]
fn steam_scan_refuses_wrong_store_identity_and_nonmatching_shipping_executables() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let common = client.join("steamapps/common");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    put(&common.join("Wrong App").join(EXE), EXE_BYTES);
    manifest(&client, 996580, "Wrong App");
    assert!(scan(&mut workspace, &client).is_empty(), "wrong Steam app");

    let wrong = common.join(FOLDER);
    put(&wrong.join(DECOY), EXE_BYTES);
    put(&wrong.join("CrashBandicoot4.exe"), EXE_BYTES);
    put(&wrong.join(PROJECT).join(PACK[1].0), PACK[1].1);
    manifest(&client, APP, FOLDER);
    assert!(
        scan(&mut workspace, &client).is_empty(),
        "no exact shipping executable"
    );
    assert_eq!(
        ok(&mut workspace, "list_installations", json!({})),
        json!([])
    );
}
