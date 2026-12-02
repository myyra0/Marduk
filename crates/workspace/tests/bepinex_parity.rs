mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::Path;

use marduk_core::root_identity::DataRoot;
use marduk_games::titles::title;
use marduk_games::{DeployCapability, LaunchCapability};
use serde_json::json;
use zip_fixture::{ClassicZip, Record};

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

#[test]
fn reclassified_and_core_bepinex_titles_resolve_bepinex_behaviour() {
    let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
    for (key, expected_launch) in [
        ("Lethal_Company", Some("Lethal Company.exe")),
        ("Valheim", None),
        ("graveyard_keeper_2", Some("GraveyardKeeper2.exe")),
        ("Ultrakill", Some("ULTRAKILL.exe")),
        ("Green_Hell", Some("GH.exe")),
        ("Infection_Free_Zone", Some("Infection Free Zone.exe")),
        (
            "Tainted_Grail_The_Fall_of_Avalon",
            Some("Fall of Avalon.exe"),
        ),
    ] {
        let game = title(key).unwrap_or_else(|_| panic!("missing title {key}"));
        assert_eq!(game.behaviour().tag(), "bepinex", "{key}");
        assert_eq!(game.layout().data, DataRoot::Install, "{key}");
        assert_eq!(game.deploy(), DeployCapability::Files, "{key}");
        match expected_launch {
            Some(exe) => assert_eq!(game.launch(), LaunchCapability::InRoot(exe), "{key}"),
            None => assert_eq!(game.launch(), LaunchCapability::None, "{key}"),
        }
        let caps = game
            .behaviour()
            .capabilities(&game.socket_meta(), &mut intern);
        assert_eq!(
            caps.wine_dll_overrides,
            &[("winhttp", "native,builtin"), ("version", "native,builtin")],
            "{key}"
        );
        if key == "Valheim" {
            assert_eq!(
                caps.native_launch_wrappers,
                &["start_game_bepinex.sh", "run_bepinex.sh"]
            );
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_e2e {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use marduk_platform::DEPLOYMENT_MARKER;
    use marduk_platform::linux_view::{self, ViewPlan};
    use marduk_platform::steam::{RUNTIME_ENTRY_POINT, RUNTIME_SANDBOX, SteamProbe};
    use marduk_workspace::{Purpose, Workspace};
    use serde_json::Value;
    use support::{ok, read};

    fn script(path: &Path, body: &str) {
        put(path, format!("#!/bin/sh\n{body}\n").as_bytes());
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn setup_valheim_steam(temp: &Path) -> (Workspace, PathBuf, PathBuf, Value) {
        let app = temp.join("app");
        let client = temp.join("Steam");
        let root = client.join("steamapps/common/Valheim");
        put(&root.join("valheim.exe"), b"MZ valheim");
        put(
            &client.join("steamapps/appmanifest_892970.acf"),
            br#""AppState" { "appid" "892970" "installdir" "Valheim" }"#,
        );
        let mut workspace = Workspace::open(&app).unwrap();
        let scan = workspace
            .proof()
            .scan_installations_for("Valheim", &[client])
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let candidate = &scan.candidates[0];
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        (workspace, app, root, setup)
    }

    fn import_mod(workspace: &mut Workspace, archive: &Path, bytes: &[u8], name: &str) -> Value {
        put(archive, bytes);
        let status = ok(workspace, "status", json!({}));
        let preview = ok(
            workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": status["profile"]["id"],
                "at": status["profile"]["revision"],
                "target": { "kind": "append", "name": name },
            }),
        );
        ok(
            workspace,
            "import_apply",
            json!({ "importId": preview["id"] }),
        )
    }

    #[test]
    fn thunderstore_pack_and_meta_ini_package_id_deploy_and_restore() {
        let temp = tempfile::tempdir().unwrap();
        let (mut workspace, app, root, setup) = setup_valheim_steam(temp.path());
        let installation_id = setup["installation"]["id"].clone();

        let pack_zip = zip(&[
            ("BepInExPack_Valheim/BepInEx/core/BepInEx.dll", b"core-dll"),
            (
                "BepInExPack_Valheim/start_game_bepinex.sh",
                b"#!/bin/sh\nexec \"$@\"\n",
            ),
            (
                "BepInExPack_Valheim/manifest.json",
                br#"{"name":"BepInExPack_Valheim"}"#,
            ),
            ("BepInExPack_Valheim/icon.png", b"png-bytes"),
        ]);
        let after_pack = import_mod(
            &mut workspace,
            &temp.path().join("pack.zip"),
            &pack_zip,
            "BepInExPack_Valheim",
        );
        let pack_mod_id = after_pack["members"][0]["modId"]
            .as_str()
            .unwrap()
            .to_owned();
        let pack_member_id = after_pack["members"][0]["id"].clone();

        // manifest.json and icon.png were ignored during import.
        let pack_dir = app.join("mods").join(&pack_mod_id);
        assert!(!pack_dir.join("manifest.json").exists());
        assert!(!pack_dir.join("icon.png").exists());
        assert!(pack_dir.join("BepInEx/core/BepInEx.dll").is_file());
        assert!(pack_dir.join("start_game_bepinex.sh").is_file());

        let mod_zip = zip(&[("CoolMod.dll", b"cool-mod-dll")]);
        let after_mod = import_mod(
            &mut workspace,
            &temp.path().join("cool.zip"),
            &mod_zip,
            "CoolMod",
        );
        let cool_mod_id = after_mod["members"][1]["modId"]
            .as_str()
            .unwrap()
            .to_owned();
        let cool_member_id = after_mod["members"][1]["id"].clone();

        // Persist Thunderstore metadata in mods/<mod_id>/meta.ini.
        put(
            &app.join("mods").join(&cool_mod_id).join("meta.ini"),
            b"[General]\npackage_id = Author-CoolMod\n",
        );

        // Also test unsafe package_id is rejected rather than allowing path traversal.
        let unsafe_zip = zip(&[("UnsafeMod.dll", b"unsafe-mod-dll")]);
        let after_unsafe = import_mod(
            &mut workspace,
            &temp.path().join("unsafe.zip"),
            &unsafe_zip,
            "UnsafeMod",
        );
        let unsafe_mod_id = after_unsafe["members"][2]["modId"]
            .as_str()
            .unwrap()
            .to_owned();
        let unsafe_member_id = after_unsafe["members"][2]["id"].clone();
        put(
            &app.join("mods").join(&unsafe_mod_id).join("meta.ini"),
            b"[General]\npackage_id=../evil\n",
        );

        let ordered = ok(
            &mut workspace,
            "order",
            json!({
                "atRevision": after_unsafe["revision"],
                "memberIds": [pack_member_id, cool_member_id, unsafe_member_id],
            }),
        );

        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": ordered["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let files: Vec<(String, String)> = preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| {
                (
                    f["target"]["role"].as_str().unwrap().to_owned(),
                    f["target"]["path"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        assert!(
            files.contains(&("game_root".to_owned(), "start_game_bepinex.sh".to_owned())),
            "expected start_game_bepinex.sh at game_root: {files:?}"
        );
        assert!(
            files.contains(&("data".to_owned(), "BepInEx/core/BepInEx.dll".to_owned())),
            "expected BepInEx/core/BepInEx.dll at data: {files:?}"
        );
        assert!(
            files.contains(&(
                "data".to_owned(),
                "BepInEx/plugins/Author-CoolMod/CoolMod.dll".to_owned()
            )),
            "expected Author-CoolMod namespace: {files:?}"
        );
        assert!(
            files.contains(&(
                "data".to_owned(),
                "BepInEx/plugins/UnsafeMod.dll".to_owned()
            )),
            "unsafe package_id should be ignored cleanly: {files:?}"
        );
        assert!(
            !files.iter().any(|(_, p)| p.ends_with("meta.ini")),
            "meta.ini must never be deployed as a mod payload: {files:?}"
        );

        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert!(root.join(DEPLOYMENT_MARKER).is_file());
        assert_eq!(
            read(&root.join("start_game_bepinex.sh")),
            b"#!/bin/sh\nexec \"$@\"\n"
        );
        assert_eq!(read(&root.join("BepInEx/core/BepInEx.dll")), b"core-dll");
        assert_eq!(
            read(&root.join("BepInEx/plugins/Author-CoolMod/CoolMod.dll")),
            b"cool-mod-dll"
        );
        assert_eq!(
            read(&root.join("BepInEx/plugins/UnsafeMod.dll")),
            b"unsafe-mod-dll"
        );
        assert!(!root.join("meta.ini").exists());
        assert!(
            !root
                .join("BepInEx/plugins/Author-CoolMod/meta.ini")
                .exists()
        );

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(!root.join("start_game_bepinex.sh").exists());
        assert!(!root.join("BepInEx/core/BepInEx.dll").exists());
        assert!(
            !root
                .join("BepInEx/plugins/Author-CoolMod/CoolMod.dll")
                .exists()
        );
        assert!(!root.join("BepInEx/plugins/UnsafeMod.dll").exists());
    }

    #[test]
    fn valheim_native_view_command_wraps_start_game_bepinex_script() {
        let temp = tempfile::tempdir().unwrap();
        let view_root = temp.path().join("view");
        let root_view = view_root.join("root");
        put(
            &root_view.join("start_game_bepinex.sh"),
            b"#!/bin/sh\nexec \"$@\"\n",
        );
        put(
            &root_view.join("run_bepinex.sh"),
            b"#!/bin/sh\nexec \"$@\"\n",
        );

        let valheim = title("Valheim").unwrap();
        let mut intern = |s: &str| Box::leak(s.to_owned().into_boxed_str()) as &'static str;
        let caps = valheim
            .behaviour()
            .capabilities(&valheim.socket_meta(), &mut intern);

        let plan = ViewPlan {
            game_root: PathBuf::from("/games/Valheim"),
            data_name: String::new(),
            working_directory: PathBuf::from("/games/Valheim"),
            executable: PathBuf::from("/games/Valheim/valheim.x86_64"),
            executable_is_native: true,
            view_root: view_root.clone(),
            output_directory: temp.path().join("output"),
            settings: Vec::new(),
            overlay: Vec::new(),
            wine_dll_overrides: Vec::new(),
            native_launch_wrappers: caps
                .native_launch_wrappers
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            launch_args: Vec::new(),
        };

        let cmd = linux_view::command(Path::new("bwrap"), &plan);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let tail = &args[args.len() - 3..];
        assert_eq!(
            tail,
            [
                "/bin/sh",
                "/games/Valheim/start_game_bepinex.sh",
                "/games/Valheim/valheim.x86_64",
            ],
            "native Valheim launch must prefer start_game_bepinex.sh: {args:?}"
        );

        let mut proton_plan = plan;
        proton_plan.executable_is_native = false;
        proton_plan.executable = PathBuf::from("/games/Valheim/valheim.exe");
        let non_native_cmd = linux_view::command(Path::new("bwrap"), &proton_plan);
        let non_native_args: Vec<String> = non_native_cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            !non_native_args.iter().any(|a| a == "/bin/sh"),
            "non-native launch must not wrap with /bin/sh: {non_native_args:?}"
        );
    }

    #[test]
    fn native_bepinex_workspace_launch_executes_wrapper_with_namespaced_plugins() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let games = app.join("games");
        fs::create_dir_all(&games).unwrap();
        fs::write(
            games.join("native_bepinex.json"),
            json!({
                "id": "native_bepinex",
                "name": "Native BepInEx",
                "behaviour": "bepinex",
                "folder": "NativeBepInEx",
                "exe": "player.x86_64"
            })
            .to_string(),
        )
        .unwrap();

        let game = temp.path().join("NativeBepInEx");
        script(&game.join("player.x86_64"), "exit 0");

        let bin = temp.path().join("bin");
        let argv_log = temp.path().join("bwrap_argv");
        let wrapper = bin.join("bwrap");
        script(
            &wrapper,
            &format!(
                r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *"exit 0"*) exit 0;;
  *)
    printf '%s\n' "$@" > '{}'
    exit 0
    ;;
esac"#,
                argv_log.display()
            ),
        );

        let mut workspace = Workspace::open(&app).unwrap();
        workspace.proof().set_view_wrapper(wrapper);
        let selection = workspace
            .remember_selection_for(Purpose::Installation, Some("native_bepinex"), game.clone())
            .unwrap();
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": selection.to_string(), "gameKey": "native_bepinex" }),
        );
        let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();

        let mod_zip = zip(&[
            (
                "BepInExPack/start_game_bepinex.sh",
                b"#!/bin/sh\nexec \"$@\"\n",
            ),
            ("CoolMod.dll", b"cool-dll"),
        ]);
        let after_import = import_mod(
            &mut workspace,
            &temp.path().join("native_pack.zip"),
            &mod_zip,
            "NativePack",
        );
        let mod_id = after_import["members"][0]["modId"]
            .as_str()
            .unwrap()
            .to_owned();
        let member_id = after_import["members"][0]["id"].clone();
        put(
            &app.join("mods").join(&mod_id).join("meta.ini"),
            b"package_id=Author-NativeMod\n",
        );

        let ordered = ok(
            &mut workspace,
            "order",
            json!({
                "atRevision": after_import["revision"],
                "memberIds": [member_id],
            }),
        );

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
        assert!(view_root.join("start_game_bepinex.sh").is_file());
        assert_eq!(
            read(&view_root.join("BepInEx/plugins/Author-NativeMod/CoolMod.dll")),
            b"cool-dll"
        );

        for _ in 0..200 {
            let status = ok(
                &mut workspace,
                "launch_status",
                json!({ "launchId": launch_id }),
            );
            if status["launch"]["state"] == json!("exited") {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        let logged: Vec<String> = fs::read_to_string(&argv_log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        assert_eq!(
            &logged[logged.len() - 3..],
            &[
                "/bin/sh".to_owned(),
                game.join("start_game_bepinex.sh")
                    .to_string_lossy()
                    .into_owned(),
                game.join("player.x86_64").to_string_lossy().into_owned(),
            ],
            "bwrap command should wrap native exe with start_game_bepinex.sh: {logged:?}"
        );

        let cleaned = ok(
            &mut workspace,
            "launch_cleanup",
            json!({ "launchId": launch_id }),
        );
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    }

    #[test]
    fn reclassified_windows_bepinex_title_forwards_wine_dll_overrides_under_proton() {
        const APP: u32 = 1229490;
        const KEY: &str = "Ultrakill";
        const EXE: &str = "ULTRAKILL.exe";
        const RUNTIME: u32 = 4183110;

        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let root = client.join("steamapps/common/ULTRAKILL");
        put(&root.join(EXE), b"MZ ultrakill");
        put(
            &client.join(format!("steamapps/appmanifest_{APP}.acf")),
            format!(r#""AppState" {{ "appid" "{APP}" "installdir" "ULTRAKILL" }}"#).as_bytes(),
        );
        put(
            &client.join(format!("steamapps/appmanifest_{RUNTIME}.acf")),
            format!(r#""AppState" {{ "appid" "{RUNTIME}" "installdir" "SteamLinuxRuntime" }}"#)
                .as_bytes(),
        );
        let runtime = client.join("steamapps/common/SteamLinuxRuntime");
        script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
        let env_log = temp.path().join("proton_env");
        script(
            &runtime.join(RUNTIME_ENTRY_POINT),
            &format!(
                "printf '%s\\n' \"$WINEDLLOVERRIDES\" > '{}'",
                env_log.display()
            ),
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
        put(
            &tool.join("compatibilitytool.vdf"),
            br#""compatibilitytools" { "compat_tools" { "fixture-proton" { "install_path" "." "from_oslist" "windows" "to_oslist" "linux" } } }"#,
        );
        put(
            &client.join("config/config.vdf"),
            format!(
                r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{APP}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#,
            )
            .as_bytes(),
        );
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
        let home = temp.path().join("home");
        put(&home.join(".steam/steam.pid"), b"4242\n");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(home.join(".steam/steam.pipe"))
                .status()
                .unwrap()
                .success()
        );
        let proc_root = temp.path().join("proc");
        put(&proc_root.join("4242/comm"), b"steam\n");

        let mut workspace = Workspace::open(&app).unwrap();
        workspace.proof().set_steam_route_inputs(
            vec![client.clone()],
            SteamProbe {
                home,
                proc_root,
                extra_tool_paths: Vec::new(),
            },
        );
        let scan = workspace
            .proof()
            .scan_installations_for(KEY, &[client])
            .unwrap();
        let candidate = &scan.candidates[0];
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();
        let rev = setup["profile"]["revision"].as_str().unwrap().to_owned();

        let intent = ok(
            &mut workspace,
            "launch_preview",
            json!({
                "installationId": installation_id,
                "atRevision": rev,
                "executable": { "kind": "game" },
            }),
        );
        let launch_id = intent["launchId"].as_str().unwrap().to_owned();
        ok(
            &mut workspace,
            "launch_apply",
            json!({ "launchId": launch_id }),
        );
        for _ in 0..200 {
            if ok(
                &mut workspace,
                "launch_status",
                json!({ "launchId": launch_id }),
            )["launch"]["state"]
                == json!("exited")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let overrides = fs::read_to_string(&env_log).unwrap();
        assert!(
            overrides.contains("winhttp=n,b") && overrides.contains("version=n,b"),
            "Proton launch must forward BepInEx WINEDLLOVERRIDES: {overrides:?}"
        );
        let cleaned = ok(
            &mut workspace,
            "launch_cleanup",
            json!({ "launchId": launch_id }),
        );
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    }
}
