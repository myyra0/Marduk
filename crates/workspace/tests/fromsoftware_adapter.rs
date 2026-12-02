//! P23 synthetic installs; the fake Steam runtime records argv without launching a game.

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

const ER: &str = "elden_ring";
const ER_APP: u32 = 1245620;
const ER_EXE: &str = "Game/eldenring.exe";
const NR_EXE: &str = "Game/nightreign.exe";
const STUB: &str = "Game/start_protected_game.exe";
const EXE_BYTES: &[u8] = b"not an executable";
const MOD: [(&str, &[u8]); 2] = [
    ("mod/regulation.bin", b"opaque binder fixture"),
    ("mod/parts/example.partsbnd.dcx", b"opaque parts fixture"),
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

fn scan(workspace: &mut Workspace, client: &Path, key: &str) -> Vec<String> {
    let scan = workspace
        .proof()
        .scan_installations_for(key, &[client.into()]);
    assert!(scan.is_ok(), "{key}: registered Steam scan: {scan:?}");
    let scan = scan.unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    scan.candidates
        .into_iter()
        .map(|candidate| {
            assert_eq!(candidate.game_key, key);
            candidate.selection_id
        })
        .collect()
}

fn setup(
    workspace: &mut Workspace,
    client: &Path,
    root: &Path,
    key: &str,
    app: u32,
    exe: &str,
) -> Value {
    put(&root.join(exe), EXE_BYTES);
    manifest(client, app, root.file_name().unwrap().to_str().unwrap());
    let picks = scan(workspace, client, key);
    assert_eq!(picks.len(), 1, "{key}: exact Steam install");
    ok(workspace, "setup", json!({ "selectionId": picks[0] }))
}

fn launch_args(status: &Value) -> Value {
    json!({
        "installationId": status["installation"]["id"], "atRevision": status["profile"]["revision"],
        "executable": { "kind": "game" },
    })
}

#[test]
fn elden_ring_deploys_structured_paths_and_restores_after_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/ELDEN RING");
    let mut workspace = Workspace::open(&app).unwrap();
    let status = setup(&mut workspace, &client, &root, ER, ER_APP, ER_EXE);
    let original = b"previous mod/regulation.bin";
    let vanilla = b"vanilla Game/regulation.bin";
    put(&root.join(MOD[0].0), original);
    put(&root.join("Game/regulation.bin"), vanilla);

    let archive = temp.path().join("structured.zip");
    let records = MOD.map(|(path, bytes)| Record::file(path.as_bytes(), bytes));
    put(&archive, &ClassicZip::new(&records).bytes);
    let import = ok(
        &mut workspace,
        "import_preview",
        json!({
            "archive": archive, "profileId": status["profile"]["id"], "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": "Structured ER mod" },
        }),
    );
    let imported = ok(
        &mut workspace,
        "import_apply",
        json!({ "importId": import["id"] }),
    );
    let profile = ok(
        &mut workspace,
        "order",
        json!({ "atRevision": imported["revision"], "memberIds": [imported["members"][0]["id"]] }),
    );
    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({ "atRevision": profile["revision"], "mode": "linux_hardlink", "settings": "assets_only" }),
    );
    assert_eq!(preview["blockers"], json!([]));
    assert_eq!(
        preview["files"],
        json!([]),
        "me3 serves the library directly"
    );

    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["kind"], "deploy");
    assert_eq!(applied["phase"], "completed");
    assert!(root.join(DEPLOYMENT_MARKER).is_file());
    let mod_id = imported["members"].as_array().unwrap().last().unwrap()["modId"]
        .as_str()
        .unwrap();
    let library = app.join("mods").join(mod_id);

    drop(workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    let reopened = ok(&mut workspace, "status", json!({}));
    assert!(applied["generationId"].is_string());
    assert_eq!(reopened["activeGenerationId"], applied["generationId"]);
    for (path, bytes) in MOD {
        let relative = path.strip_prefix("mod/").unwrap_or(path);
        assert_eq!(fs::read(library.join(relative)).unwrap(), bytes, "{path}");
        assert!(
            !root.join(relative).exists(),
            "{path} staged at install root"
        );
        if relative != "regulation.bin" {
            assert!(
                !root.join("Game").join(relative).exists(),
                "{path} under Game/"
            );
        }
    }
    assert_eq!(fs::read(root.join("Game/regulation.bin")).unwrap(), vanilla);
    let profile = fs::read(root.join("Game/marduk.me3")).unwrap();
    let profile = String::from_utf8(profile).unwrap();
    assert!(
        profile.contains(&library.display().to_string()),
        "{profile}"
    );

    let restore = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": status["installation"]["id"] }),
    );
    assert_eq!(restore["operation"]["kind"], "restore");
    assert_eq!(restore["operation"]["phase"], "completed");
    assert!(ok(&mut workspace, "status", json!({}))["activeGenerationId"].is_null());
    assert_eq!(fs::read(root.join(MOD[0].0)).unwrap(), original);
    assert!(!root.join(MOD[1].0).exists());
    assert!(!root.join("Game/marduk.me3").exists());
    assert_eq!(fs::read(root.join("Game/regulation.bin")).unwrap(), vanilla);
    assert_eq!(fs::read(root.join(ER_EXE)).unwrap(), EXE_BYTES);
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn elden_ring_scan_rejects_wrong_app_sibling_and_missing_nested_executable() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let common = client.join("steamapps/common");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    let wrong_app = common.join("Wrong App");
    put(&wrong_app.join(ER_EXE), EXE_BYTES);
    manifest(&client, 2622380, "Wrong App");
    assert!(scan(&mut workspace, &client, ER).is_empty());

    let wrong_exe = common.join("Wrong Executable");
    put(&wrong_exe.join(NR_EXE), EXE_BYTES);
    manifest(&client, ER_APP, "Wrong Executable");
    assert!(scan(&mut workspace, &client, ER).is_empty());

    fs::remove_file(wrong_exe.join(NR_EXE)).unwrap();
    put(&wrong_exe.join(STUB), EXE_BYTES);
    put(&wrong_exe.join("eldenring.exe"), EXE_BYTES);
    assert!(scan(&mut workspace, &client, ER).is_empty());
    assert_eq!(
        ok(&mut workspace, "list_installations", json!({})),
        json!([])
    );
}

fn script(path: &Path, body: &str) {
    put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn proton_fixture(workspace: &mut Workspace, client: &Path, temp: &Path, app: u32) {
    const RUNTIME: u32 = 4183110;
    let runtime = client.join("steamapps/common/SteamLinuxRuntime");
    manifest(client, RUNTIME, "SteamLinuxRuntime");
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
        r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{app}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#,
    ).as_bytes());
    fs::create_dir_all(tool.join("files/share/fonts")).unwrap();
    let compat = client.join(format!("steamapps/compatdata/{app}"));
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
fn dark_souls_play_uses_the_exact_nested_vanilla_executable() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Dark Souls");
    let exe = root.join("DATA/DARKSOULS.exe");
    let mut workspace = Workspace::open(&app).unwrap();
    let status = setup(
        &mut workspace,
        &client,
        &root,
        "darksouls",
        211420,
        "DATA/DARKSOULS.exe",
    );
    proton_fixture(&mut workspace, &client, temp.path(), 211420);
    let log = temp.path().join("argv");
    put(&root.join("DARKSOULS.exe"), b"wrong location");
    fs::remove_file(&exe).unwrap();
    expect_code(
        &err(&mut workspace, "launch_preview", launch_args(&status)),
        "TargetUnavailable",
    );
    assert!(!log.exists());
    put(&exe, EXE_BYTES);

    let preview = ok(&mut workspace, "launch_preview", launch_args(&status));
    assert_eq!(
        preview["executable"],
        json!({ "kind": "game", "path": exe })
    );
    assert_eq!(preview["workingDirectory"], json!(root));
    assert_eq!(preview["gameRoot"], json!(root));
    assert_eq!(preview["dataRoot"], json!(root));
    assert_eq!(preview["settings"], json!([]));
    assert!(!log.exists());

    let id = preview["launchId"].as_str().unwrap();
    let args = json!({ "launchId": id });
    ok(&mut workspace, "launch_apply", args.clone());
    let record = PrivateViewStore::open(&app)
        .unwrap()
        .get(id.parse().unwrap())
        .unwrap()
        .unwrap();
    let view = record.view_root.unwrap().join("root");
    let exited = (0..100).any(|_| {
        if ok(&mut workspace, "launch_status", args.clone())["launch"]["state"] == "exited" {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
        false
    });
    assert!(exited, "synthetic runtime did not exit");
    let argv = fs::read_to_string(log).unwrap();
    let sandbox = client
        .join("steamapps/common/SteamLinuxRuntime")
        .join(RUNTIME_SANDBOX);
    let proton = client.join("compatibilitytools.d/fixture-proton/proton");
    assert_eq!(
        argv.lines().collect::<Vec<_>>(),
        [
            "--verb=waitforexitandrun",
            "--",
            sandbox.to_str().unwrap(),
            "--die-with-parent",
            "--dev-bind",
            "/",
            "/",
            "--bind",
            view.to_str().unwrap(),
            root.to_str().unwrap(),
            "--chdir",
            root.to_str().unwrap(),
            "--",
            proton.to_str().unwrap(),
            "waitforexitandrun",
            exe.to_str().unwrap(),
        ]
    );
}

#[test]
fn elden_ring_and_nightreign_refuse_play_without_me3() {
    for (key, app, exe) in [(ER, ER_APP, ER_EXE), ("nightreign", 2622380, NR_EXE)] {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common").join(key);
        let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
        let status = setup(&mut workspace, &client, &root, key, app, exe);
        put(&root.join(STUB), EXE_BYTES);
        proton_fixture(&mut workspace, &client, temp.path(), app);
        assert_eq!(
            status["modes"],
            json!({
                "physical": "linux_hardlink",
                "managed": "linux_private_view",
            }),
            "{key}"
        );
        expect_code(
            &err(&mut workspace, "launch_preview", launch_args(&status)),
            "MissingPrerequisite",
        );
        assert_eq!(
            ok(&mut workspace, "status", json!({}))["unresolvedLaunches"],
            json!([]),
            "{key}"
        );
        assert!(!temp.path().join("argv").exists(), "{key}: no launch");
    }
}
