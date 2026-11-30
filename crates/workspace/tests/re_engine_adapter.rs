//! Synthetic retail RE4 install. The runtime fixture records argv, not a game launch.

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
use marduk_workspace::{Envelope, Workspace};
use serde_json::{Value, json};
use support::{err, expect_code, ok, send};
use zip_fixture::{ClassicZip, Record};

const KEY: &str = "resident_evil_4";
const RETAIL: u32 = 2050650;
const DEMO: u32 = 2231770;
const EXE: &str = "re4.exe";
const MOD: [(&str, &[u8]); 3] = [
    ("natives/foo.dll", b"mod native"),
    ("pak_mods/foo.pak", b"mod pak"),
    ("reframework/autorun/foo.lua", b"mod script"),
];
const ORIGINAL_NATIVE: &[u8] = b"original native";
const ORIGINAL_PAK: &[u8] = b"official pak";
const ORIGINAL_EXE: &[u8] = b"MZ fixture";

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
    let scan = workspace
        .proof()
        .scan_installations_for(KEY, &[client.to_path_buf()])
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    scan.candidates
        .into_iter()
        .map(|candidate| {
            assert_eq!(candidate.game_key, KEY);
            candidate.selection_id
        })
        .collect()
}

fn setup(workspace: &mut Workspace, client: &Path, root: &Path) -> Value {
    put(&root.join(EXE), ORIGINAL_EXE);
    manifest(client, RETAIL, root.file_name().unwrap().to_str().unwrap());
    let picks = scan(workspace, client);
    assert_eq!(picks.len(), 1);
    ok(workspace, "setup", json!({ "selectionId": picks[0] }))
}

fn import(workspace: &mut Workspace, base: &Path, status: &Value) -> Value {
    let records = MOD.map(|(path, bytes)| Record::file(path.as_bytes(), bytes));
    import_records(workspace, base, status, &records)
}

fn import_records(
    workspace: &mut Workspace,
    base: &Path,
    status: &Value,
    records: &[Record<'_>],
) -> Value {
    let archive = base.join("structured.zip");
    put(&archive, &ClassicZip::new(records).bytes);
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": archive, "profileId": status["profile"]["id"],
            "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": "Structured RE mod" },
        }),
    );
    let imported = ok(
        workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    ok(
        workspace,
        "order",
        json!({ "atRevision": imported["revision"], "memberIds": [imported["members"][0]["id"]] }),
    )["revision"]
        .clone()
}

fn deploy_args(revision: &Value, settings: &str) -> Value {
    json!({ "atRevision": revision, "mode": "linux_hardlink", "settings": settings })
}

fn launch_args(status: &Value, revision: &Value) -> Value {
    json!({
        "installationId": status["installation"]["id"], "atRevision": revision,
        "executable": { "kind": "game" },
    })
}

#[test]
fn structured_mod_deploys_at_install_root_and_restores_from_the_journal() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Resident Evil 4");
    let mut workspace = Workspace::open(&app).unwrap();
    let status = setup(&mut workspace, &client, &root);
    put(&root.join(MOD[0].0), ORIGINAL_NATIVE);
    put(&root.join("re_chunk_000.pak"), ORIGINAL_PAK);
    let revision = import(&mut workspace, temp.path(), &status);

    expect_code(
        &err(
            &mut workspace,
            "deploy_preview",
            deploy_args(&revision, "full"),
        ),
        "UnsupportedTarget",
    );
    let preview = send(
        &mut workspace,
        "deploy_preview",
        deploy_args(&revision, "assets_only"),
    );
    assert!(
        matches!(preview, Envelope::Ok { .. }),
        "RE file deploy preview: {preview:?}"
    );
    let preview = support::expect_ok(preview);
    assert_eq!(preview["blockers"], json!([]));
    assert_eq!(preview["files"].as_array().unwrap().len(), MOD.len());
    for (index, (path, _)) in MOD.iter().enumerate() {
        let file = preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["target"]["path"] == *path)
            .unwrap();
        assert_eq!(file["target"]["role"], "data");
        assert_eq!(file["needsBackup"], index == 0);
    }
    let apply = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(apply["kind"], "deploy");
    assert_eq!(apply["phase"], "completed");
    assert!(
        apply["retained"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["slot"] == "displaced")
    );
    for (path, bytes) in MOD {
        assert_eq!(fs::read(root.join(path)).unwrap(), bytes);
    }
    assert!(root.join(DEPLOYMENT_MARKER).is_file());
    assert_eq!(
        fs::read(root.join("re_chunk_000.pak")).unwrap(),
        ORIGINAL_PAK
    );
    expect_code(
        &err(
            &mut workspace,
            "launch_preview",
            launch_args(&status, &revision),
        ),
        "Busy",
    );

    drop(workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    let reopened = ok(&mut workspace, "status", json!({}));
    assert!(apply["generationId"].is_string());
    assert_eq!(reopened["activeGenerationId"], apply["generationId"]);
    let restore = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": status["installation"]["id"] }),
    );
    assert_eq!(restore["operation"]["kind"], "restore");
    assert_eq!(restore["operation"]["phase"], "completed");
    assert!(ok(&mut workspace, "status", json!({}))["activeGenerationId"].is_null());
    assert_eq!(fs::read(root.join(MOD[0].0)).unwrap(), ORIGINAL_NATIVE);
    assert_eq!(fs::read(root.join(EXE)).unwrap(), ORIGINAL_EXE);
    assert_eq!(
        fs::read(root.join("re_chunk_000.pak")).unwrap(),
        ORIGINAL_PAK
    );
    for (path, _) in &MOD[1..] {
        assert!(!root.join(path).exists(), "{path} survived Restore");
    }
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn steam_scan_refuses_demo_app_id_and_wrong_title_executable() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let common = client.join("steamapps/common");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();

    put(
        &common.join("Chainsaw Demo").join(EXE),
        b"same executable basename",
    );
    manifest(&client, DEMO, "Chainsaw Demo");
    assert!(scan(&mut workspace, &client).is_empty());

    put(&common.join("Wrong Title/re3.exe"), b"wrong title");
    put(&common.join("Wrong Title/re_chunk_000.pak"), ORIGINAL_PAK);
    manifest(&client, RETAIL, "Wrong Title");
    assert!(scan(&mut workspace, &client).is_empty());
    assert_eq!(
        ok(&mut workspace, "list_installations", json!({})),
        json!([])
    );
}

#[test]
fn install_as_data_refuses_a_mod_parent_in_the_deployment_marker_namespace() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Resident Evil 4");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let status = setup(&mut workspace, &client, &root);
    let marker = DEPLOYMENT_MARKER.to_ascii_uppercase();
    let path = format!("{marker}/foo.dll");
    let revision = import_records(
        &mut workspace,
        temp.path(),
        &status,
        &[Record::file(path.as_bytes(), b"mod")],
    );
    expect_code(
        &err(
            &mut workspace,
            "deploy_preview",
            deploy_args(&revision, "assets_only"),
        ),
        "UnsupportedTarget",
    );
    assert!(!root.join(marker).exists());
    assert!(!root.join(DEPLOYMENT_MARKER).exists());
}

#[test]
fn managed_play_refuses_when_the_registered_executable_is_missing() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("Steam");
    let mut workspace = Workspace::open(&temp.path().join("app")).unwrap();
    let root = client.join("steamapps/common/Resident Evil 4");
    let status = setup(&mut workspace, &client, &root);
    fs::remove_file(root.join(EXE)).unwrap();
    put(&root.join("Data").join(EXE), b"nested decoy");
    expect_code(
        &err(
            &mut workspace,
            "launch_preview",
            launch_args(&status, &status["profile"]["revision"]),
        ),
        "TargetUnavailable",
    );
}

fn script(path: &Path, body: &str) {
    put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn proton_fixture(workspace: &mut Workspace, client: &Path, temp: &Path, log: &Path) {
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
        r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{RETAIL}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#,
    ).as_bytes());
    fs::create_dir_all(tool.join("files/share/fonts")).unwrap();
    fs::create_dir_all(client.join(format!("steamapps/compatdata/{RETAIL}/pfx"))).unwrap();
    put(
        &client.join(format!("steamapps/compatdata/{RETAIL}/config_info")),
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
        vec![client.to_path_buf()],
        SteamProbe {
            home,
            proc_root,
            extra_tool_paths: Vec::new(),
        },
    );
}

#[test]
fn managed_play_reviews_the_root_exe_and_passes_exact_argv_without_settings() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Resident Evil 4");
    let log = temp.path().join("argv");
    let mut workspace = Workspace::open(&app).unwrap();
    let status = setup(&mut workspace, &client, &root);
    let revision = import(&mut workspace, temp.path(), &status);
    proton_fixture(&mut workspace, &client, temp.path(), &log);
    put(&root.join(MOD[0].0), ORIGINAL_NATIVE);

    let preview = send(
        &mut workspace,
        "launch_preview",
        launch_args(&status, &revision),
    );
    assert!(
        matches!(preview, Envelope::Ok { .. }),
        "RE managed Play preview: {preview:?}"
    );
    let preview = support::expect_ok(preview);
    let exe = root.join(EXE);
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
    for (path, bytes) in MOD {
        assert_eq!(fs::read(view.join(path)).unwrap(), bytes);
    }
    assert_eq!(fs::read(root.join(MOD[0].0)).unwrap(), ORIGINAL_NATIVE);
    assert!(!root.join(MOD[1].0).exists());
    assert!(!root.join(MOD[2].0).exists());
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

    put(&view.join("reframework/generated.txt"), b"private output");
    let cleanup = ok(&mut workspace, "launch_cleanup", args);
    assert_eq!(cleanup["cleanup"]["state"], "complete", "{cleanup}");
    let output = Path::new(preview["outputDirectory"].as_str().unwrap());
    assert_eq!(
        fs::read(output.join("reframework/generated.txt")).unwrap(),
        b"private output"
    );
    for (path, _) in MOD {
        assert!(
            !output.join(path).exists(),
            "{path} was captured from an unchanged mod link"
        );
    }
    assert!(!view.exists());
    let promote = ok(
        &mut workspace,
        "output_promote_preview",
        json!({
            "installationId": status["installation"]["id"], "launchId": id,
            "profileId": status["profile"]["id"], "at": revision, "role": "data",
            "path": "reframework/generated.txt", "target": { "kind": "new", "name": "Generated" },
            "conflict": "refuse",
        }),
    );
    assert!(promote["planId"].is_string(), "{promote}");
    assert_eq!(promote["files"][0]["source"], "reframework/generated.txt");
}

#[test]
fn managed_play_replaces_the_vanilla_spelling_for_a_mixed_case_winner() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Resident Evil 4");
    let log = temp.path().join("argv");
    let mut workspace = Workspace::open(&app).unwrap();
    let status = setup(&mut workspace, &client, &root);
    let revision = import_records(
        &mut workspace,
        temp.path(),
        &status,
        &[Record::file(b"natives/Foo.dll", b"mod native")],
    );
    proton_fixture(&mut workspace, &client, temp.path(), &log);
    put(&root.join("natives/foo.dll"), ORIGINAL_NATIVE);

    let preview = support::expect_ok(send(
        &mut workspace,
        "launch_preview",
        launch_args(&status, &revision),
    ));
    let id = preview["launchId"].as_str().unwrap();
    ok(&mut workspace, "launch_apply", json!({ "launchId": id }));
    let record = PrivateViewStore::open(&app)
        .unwrap()
        .get(id.parse().unwrap())
        .unwrap()
        .unwrap();
    let view = record.view_root.unwrap().join("root");
    assert_eq!(
        fs::read(view.join("natives/foo.dll")).unwrap(),
        b"mod native",
        "the winner takes the vanilla spelling the game reads"
    );
    assert!(
        !view.join("natives/Foo.dll").exists(),
        "the archive spelling is not published as a second name"
    );
    assert_eq!(
        fs::read(root.join("natives/foo.dll")).unwrap(),
        ORIGINAL_NATIVE
    );
}

#[test]
fn managed_play_records_the_one_on_disk_executable_spelling() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let client = temp.path().join("Steam");
    let root = client.join("steamapps/common/Resident Evil 4");
    let log = temp.path().join("argv");
    let mut workspace = Workspace::open(&app).unwrap();

    put(&root.join("RE4.EXE"), ORIGINAL_EXE);
    manifest(&client, RETAIL, root.file_name().unwrap().to_str().unwrap());
    let picks = scan(&mut workspace, &client);
    assert_eq!(picks.len(), 1);
    let status = ok(&mut workspace, "setup", json!({ "selectionId": picks[0] }));
    let revision = status["profile"]["revision"].clone();
    proton_fixture(&mut workspace, &client, temp.path(), &log);

    let preview = support::expect_ok(send(
        &mut workspace,
        "launch_preview",
        launch_args(&status, &revision),
    ));
    let exe = root.join("RE4.EXE");
    assert_eq!(
        preview["executable"],
        json!({ "kind": "game", "path": exe })
    );
    let id = preview["launchId"].as_str().unwrap();
    ok(&mut workspace, "launch_apply", json!({ "launchId": id }));
    let record = PrivateViewStore::open(&app)
        .unwrap()
        .get(id.parse().unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(record.executable, exe);
    assert_eq!(record.working_directory, root);
}
