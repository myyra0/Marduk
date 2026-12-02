//! FromSoftware me3 deploy/launch parity; the fake Steam runtime records argv.

#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_platform::steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe};
use marduk_workspace::Workspace;
use serde_json::{Value, json};
use support::{err, expect_code, ok, read};
use zip_fixture::{ClassicZip, Record};

const ER: &str = "elden_ring";
const ER_APP: u32 = 1245620;
const ER_EXE: &str = "Game/eldenring.exe";
const EXE_BYTES: &[u8] = b"not an executable";

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    ClassicZip::new(
        &files
            .iter()
            .map(|(path, bytes)| Record::file(path.as_bytes(), bytes))
            .collect::<Vec<_>>(),
    )
    .bytes
}

fn manifest(client: &Path, app: u32, folder: &str) {
    put(
        &client.join(format!("steamapps/appmanifest_{app}.acf")),
        format!(r#""AppState" {{ "appid" "{app}" "installdir" "{folder}" }}"#).as_bytes(),
    );
}

struct Fixture {
    workspace: Workspace,
    temp: tempfile::TempDir,
    app: PathBuf,
    root: PathBuf,
    setup: Value,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common/ELDEN RING");
        put(&root.join(ER_EXE), EXE_BYTES);
        manifest(&client, ER_APP, "ELDEN RING");
        let mut workspace = Workspace::open(&app).unwrap();
        let scan = workspace
            .proof()
            .scan_installations_for(ER, &[client])
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let [candidate] = scan.candidates.as_slice() else {
            panic!("expected one Elden Ring candidate: {scan:?}");
        };
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        Self {
            workspace,
            temp,
            app,
            root,
            setup,
        }
    }

    fn import(&mut self, name: &str, files: &[(&str, &[u8])]) -> Value {
        let archive = self.temp.path().join(format!("{name}.zip"));
        put(&archive, &zip(files));
        let status = ok(&mut self.workspace, "status", json!({}));
        let prepared = ok(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": status["profile"]["id"],
                "at": status["profile"]["revision"],
                "target": { "kind": "append", "name": name },
            }),
        );
        ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        )
    }

    fn deploy(&mut self) -> Value {
        let preview = self.deploy_preview();
        let applied = ok(
            &mut self.workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        applied
    }

    fn deploy_preview(&mut self) -> Value {
        let status = ok(&mut self.workspace, "status", json!({}));
        ok(
            &mut self.workspace,
            "deploy_preview",
            json!({
                "atRevision": status["profile"]["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        )
    }

    fn launch_args(&mut self) -> Value {
        let status = ok(&mut self.workspace, "status", json!({}));
        json!({
            "installationId": status["installation"]["id"],
            "atRevision": status["profile"]["revision"],
            "executable": { "kind": "game" },
        })
    }
}

#[test]
fn obstructed_generated_profile_does_not_publish_eml_proxies() {
    let mut fixture = Fixture::new();
    fixture.import(
        "EmlLoader",
        &[
            ("dinput8.dll", b"eml-proxy"),
            ("mod_loader_config.ini", b"eml-config"),
        ],
    );
    let plan = fixture.deploy_preview();
    let profile = fixture.root.join("Game/marduk.me3");
    fs::create_dir(&profile).unwrap();
    err(
        &mut fixture.workspace,
        "deploy_apply",
        json!({"planId": plan["id"]}),
    );
    assert!(!fixture.root.join("Game/dinput8.dll").exists());
    assert!(ok(&mut fixture.workspace, "status", json!({}))["activeGenerationId"].is_null());
}

#[test]
fn interrupted_me3_and_eml_publication_rolls_back_together() {
    let mut fixture = Fixture::new();
    fixture.import(
        "EmlLoader",
        &[
            ("dinput8.dll", b"eml-proxy"),
            ("mod_loader_config.ini", b"eml-config"),
        ],
    );
    let profile = fixture.root.join("Game/marduk.me3");
    put(&profile, b"original profile");
    let plan = fixture.deploy_preview();
    let request = marduk_workspace::Request::new(
        marduk_workspace::Op::DeployApply,
        json!({"planId": plan["id"]}),
    );
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.workspace.dispatch_streaming(request, |progress| {
            if progress.phase == "applying" && fixture.root.join("Game/dinput8.dll").exists() {
                assert_ne!(read(&profile), b"original profile");
                panic!("cut after publishing me3 and its proxy but before generation publication");
            }
        })
    }));
    assert!(interrupted.is_err());
    assert!(fixture.root.join("Game/dinput8.dll").exists());
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&fixture.app).unwrap();
    let recovered = ok(
        &mut workspace,
        "recover",
        json!({"installationId": fixture.setup["installation"]["id"]}),
    );
    assert_eq!(recovered["phase"], "rolled_back");
    assert_eq!(read(&profile), b"original profile");
    assert!(!fixture.root.join("Game/dinput8.dll").exists());
}

#[test]
fn restore_retains_an_edited_me3_profile_and_reinstates_the_original() {
    let mut fixture = Fixture::new();
    fixture.import("Assets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    let profile = fixture.root.join("Game/marduk.me3");
    put(&profile, b"original profile");
    fixture.deploy();
    put(&profile, b"user edit");
    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({"installationId": fixture.setup["installation"]["id"]}),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert_eq!(read(&profile), b"original profile");
    assert!(
        restored["operation"]["retainedFiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|receipt| {
                receipt["role"] == "game_root"
                    && receipt["path"]
                        .as_str()
                        .is_some_and(|path| read(Path::new(path)) == b"user edit")
            })
    );
}

fn proton_fixture(workspace: &mut Workspace, client: &Path, temp: &Path, app: u32) {
    const RUNTIME: u32 = 4183110;
    let runtime = client.join("steamapps/common/SteamLinuxRuntime");
    manifest(client, RUNTIME, "SteamLinuxRuntime");
    let script = |path: &Path, body: &str| {
        put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
    script(
        &runtime.join(RUNTIME_ENTRY_POINT),
        &format!("printf '%s\\n' \"$@\" > '{}'", temp.join("argv").display()),
    );

    let tool = client.join("compatibilitytools.d/fixture-proton");
    script(&tool.join("proton"), "exit 0");
    put(
        &tool.join("toolmanifest.vdf"),
        format!(
            r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME}" }}"#,
        )
        .as_bytes(),
    );
    put(&tool.join("compatibilitytool.vdf"), br#""compatibilitytools" { "compat_tools" { "fixture-proton" { "install_path" "." "from_oslist" "windows" "to_oslist" "linux" } } }"#);
    put(
        &client.join("config/config.vdf"),
        format!(
            r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{app}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#,
        )
        .as_bytes(),
    );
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
fn deploy_writes_eml_proxies_and_marduk_me3_without_staging_assets_in_the_game() {
    let mut fixture = Fixture::new();
    fixture.import(
        "LowAssets",
        &[
            ("Nexus-1234/MyMod/chr/low.chrbnd.dcx", b"low-chrbnd"),
            ("Nexus-1234/MyMod/README.txt", b"readme"),
        ],
    );
    let high = fixture.import(
        "HighAssets",
        &[("mod/parts/high.partsbnd.dcx", b"high-partsbnd")],
    );
    let camera = fixture.import(
        "Camera",
        &[
            ("mods/Camera.dll", b"camera-dll"),
            ("mods/Camera/config.ini", b"camera-config"),
        ],
    );
    fixture.import(
        "EmlLoader",
        &[
            ("dinput8.dll", b"eml-proxy"),
            ("mod_loader_config.ini", b"eml-config"),
        ],
    );

    fixture.deploy();

    assert_eq!(read(&fixture.root.join("Game/dinput8.dll")), b"eml-proxy");
    assert_eq!(
        read(&fixture.root.join("Game/mod_loader_config.ini")),
        b"eml-config"
    );
    assert_eq!(
        read(&fixture.root.join("Game/mods/Camera.dll")),
        b"camera-dll"
    );
    assert_eq!(
        read(&fixture.root.join("Game/mods/Camera/config.ini")),
        b"camera-config"
    );
    for path in [
        "chr/low.chrbnd.dcx",
        "parts/high.partsbnd.dcx",
        "Game/chr/low.chrbnd.dcx",
        "Game/parts/high.partsbnd.dcx",
    ] {
        assert!(!fixture.root.join(path).exists(), "{path} staged in game");
    }

    let profile = String::from_utf8(read(&fixture.root.join("Game/marduk.me3"))).unwrap();
    assert!(profile.contains("profileVersion = \"v1\""), "{profile}");
    assert!(profile.contains("game = \"eldenring\""), "{profile}");
    assert!(profile.contains("start_online = false"), "{profile}");
    assert!(profile.contains("disable_arxan = true"), "{profile}");
    assert!(profile.contains("mem_patch = false"), "{profile}");
    assert!(profile.contains("load_after"), "{profile}");
    assert!(!profile.contains("[[natives]]"), "{profile}");
    let high_id = high["members"].as_array().unwrap().last().unwrap()["modId"]
        .as_str()
        .unwrap();
    assert!(
        profile.contains(&format!("{}/mods/{high_id}", fixture.app.display())),
        "high asset package missing from {profile}"
    );
    let camera_id = camera["members"].as_array().unwrap().last().unwrap()["modId"]
        .as_str()
        .unwrap();
    assert!(
        !profile.contains(&format!("{}/mods/{camera_id}", fixture.app.display())),
        "DLL-only mod must go through EML, not a package:\n{profile}"
    );

    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.setup["installation"]["id"] }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    for path in [
        "Game/dinput8.dll",
        "Game/mod_loader_config.ini",
        "Game/mods/Camera.dll",
        "Game/marduk.me3",
    ] {
        assert!(!fixture.root.join(path).exists(), "{path} survived Restore");
    }
}

#[test]
fn play_refuses_without_a_proven_me3_runtime_and_never_starts_the_vanilla_exe() {
    let mut fixture = Fixture::new();
    fixture.import("HighAssets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();

    let args = fixture.launch_args();
    let refusal = err(&mut fixture.workspace, "launch_preview", args);
    expect_code(&refusal, "MissingPrerequisite");
    assert_eq!(
        ok(&mut fixture.workspace, "status", json!({}))["unresolvedLaunches"],
        json!([])
    );
}

#[test]
fn play_spawns_me3_for_the_deployed_profile_through_the_deploy_route() {
    let mut fixture = Fixture::new();
    let client = fixture.temp.path().join("Steam");
    proton_fixture(&mut fixture.workspace, &client, fixture.temp.path(), ER_APP);
    fixture.import("HighAssets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();

    let me3 = fixture.temp.path().join("me3");
    put(
        &me3,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
            fixture.temp.path().join("me3-argv").display()
        )
        .as_bytes(),
    );
    fs::set_permissions(&me3, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.workspace.proof().set_me3_program(me3.clone());

    let args = fixture.launch_args();
    let preview = ok(&mut fixture.workspace, "launch_preview", args.clone());
    let id = preview["launchId"].as_str().unwrap();
    assert_eq!(preview["executable"]["path"], me3.to_str().unwrap());
    fixture
        .workspace
        .proof()
        .set_me3_program(fixture.temp.path().join("other-me3"));
    ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": id }),
    );
    let exited = (0..100).any(|_| {
        if ok(
            &mut fixture.workspace,
            "launch_status",
            json!({ "launchId": id }),
        )["launch"]["state"]
            == "exited"
        {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
        false
    });
    assert!(exited, "me3 fixture did not exit");
    let argv = fs::read_to_string(fixture.temp.path().join("me3-argv")).unwrap();
    let profile = fixture.root.join("Game/marduk.me3");
    assert_eq!(
        argv.lines().collect::<Vec<_>>(),
        ["launch", "-g", "eldenring", "-p", profile.to_str().unwrap()]
    );
}

#[test]
fn play_refuses_the_selected_profile_when_a_different_profile_is_deployed() {
    let mut fixture = Fixture::new();
    let client = fixture.temp.path().join("Steam");
    proton_fixture(&mut fixture.workspace, &client, fixture.temp.path(), ER_APP);
    let me3 = fixture.temp.path().join("me3");
    put(&me3, b"#!/bin/sh\nexit 0\n");
    fs::set_permissions(&me3, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.workspace.proof().set_me3_program(me3);
    fixture.import("Assets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();
    let copied = ok(
        &mut fixture.workspace,
        "copy_profile",
        json!({"profileId": fixture.setup["profile"]["id"], "name": "Profile B"}),
    );
    ok(
        &mut fixture.workspace,
        "select_profile",
        json!({"installationId": fixture.setup["installation"]["id"], "profileId": copied["profile"]["id"]}),
    );
    let args = fixture.launch_args();
    expect_code(
        &err(&mut fixture.workspace, "launch_preview", args),
        "StalePlan",
    );
}

#[test]
fn apply_refuses_a_replaced_me3_executable_even_with_identical_bytes() {
    let mut fixture = Fixture::new();
    let client = fixture.temp.path().join("Steam");
    proton_fixture(&mut fixture.workspace, &client, fixture.temp.path(), ER_APP);
    let me3 = fixture.temp.path().join("me3");
    let bytes = b"#!/bin/sh\nexit 0\n";
    put(&me3, bytes);
    fs::set_permissions(&me3, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.workspace.proof().set_me3_program(me3.clone());
    fixture.import("Assets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();
    let args = fixture.launch_args();
    let preview = ok(&mut fixture.workspace, "launch_preview", args);
    let replacement = me3.with_extension("new");
    put(&replacement, bytes);
    fs::set_permissions(&replacement, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(replacement, me3).unwrap();
    expect_code(
        &err(
            &mut fixture.workspace,
            "launch_apply",
            json!({"launchId": preview["launchId"]}),
        ),
        "StalePlan",
    );
}

#[test]
fn apply_refuses_an_edited_deployed_me3_profile() {
    let mut fixture = Fixture::new();
    let client = fixture.temp.path().join("Steam");
    proton_fixture(&mut fixture.workspace, &client, fixture.temp.path(), ER_APP);
    let me3 = fixture.temp.path().join("me3");
    put(&me3, b"#!/bin/sh\nexit 0\n");
    fs::set_permissions(&me3, fs::Permissions::from_mode(0o755)).unwrap();
    fixture.workspace.proof().set_me3_program(me3);
    fixture.import("Assets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();
    let args = fixture.launch_args();
    let preview = ok(&mut fixture.workspace, "launch_preview", args);
    put(&fixture.root.join("Game/marduk.me3"), b"changed");
    expect_code(
        &err(
            &mut fixture.workspace,
            "launch_apply",
            json!({"launchId": preview["launchId"]}),
        ),
        "StalePlan",
    );
}

#[test]
fn me3_apply_uses_the_preview_program_after_path_changes() {
    let mut fixture = Fixture::new();
    let client = fixture.temp.path().join("Steam");
    proton_fixture(&mut fixture.workspace, &client, fixture.temp.path(), ER_APP);
    fixture.import("Assets", &[("mod/parts/a.partsbnd.dcx", b"parts")]);
    fixture.deploy();
    let approved = fixture.temp.path().join("approved/me3");
    let decoy = fixture.temp.path().join("decoy/me3");
    let ran = fixture.temp.path().join("ran");
    for (program, text) in [(&approved, "approved"), (&decoy, "decoy")] {
        put(
            program,
            format!("#!/bin/sh\nprintf %s {text} > '{}'\n", ran.display()).as_bytes(),
        );
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    }
    drop(fixture.workspace);
    for (mode, program) in [("preview", &approved), ("apply", &decoy)] {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "me3_apply_path_child"])
            .env("MARDUK_ME3_PATH_TEST_ROOT", fixture.temp.path())
            .env("MARDUK_ME3_PATH_TEST_MODE", mode)
            .env("HOME", fixture.temp.path().join("home"))
            .env("PATH", program.parent().unwrap())
            .status()
            .unwrap();
        assert!(status.success());
    }
    assert_eq!(read(&ran), b"approved");
}

#[test]
fn me3_apply_path_child() {
    let Some(root) = std::env::var_os("MARDUK_ME3_PATH_TEST_ROOT").map(PathBuf::from) else {
        return;
    };
    let mut ws = Workspace::open(&root.join("app")).unwrap();
    ws.proof().set_steam_route_inputs(
        vec![root.join("Steam")],
        SteamProbe {
            home: root.join("home"),
            proc_root: root.join("proc"),
            extra_tool_paths: Vec::new(),
        },
    );
    if std::env::var("MARDUK_ME3_PATH_TEST_MODE").unwrap() == "preview" {
        let status = ok(&mut ws, "status", json!({}));
        let preview = ok(
            &mut ws,
            "launch_preview",
            json!({
                "installationId": status["installation"]["id"], "atRevision": status["profile"]["revision"],
                "executable": {"kind": "game"}
            }),
        );
        assert_eq!(
            preview["executable"]["path"],
            root.join("approved/me3").to_str().unwrap()
        );
        put(
            &root.join("launch-id"),
            preview["launchId"].as_str().unwrap().as_bytes(),
        );
        return;
    }
    let id = fs::read_to_string(root.join("launch-id")).unwrap();
    ok(&mut ws, "launch_apply", json!({"launchId": id}));
    assert!((0..100).any(|_| {
        let exited =
            ok(&mut ws, "launch_status", json!({"launchId": id}))["launch"]["state"] == "exited";
        if !exited {
            std::thread::sleep(Duration::from_millis(20));
        }
        exited
    }));
}
