mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::Path;

use marduk_core::root_identity::DataRoot;
use marduk_games::titles::title;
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
fn unreal_titles_expose_expected_behaviours_and_layouts() {
    assert_eq!(title("Palworld").unwrap().behaviour().tag(), "ue5");
    assert_eq!(
        title("oblivion_remastered").unwrap().behaviour().tag(),
        "oblivion_remastered"
    );
    assert_eq!(title("Kingdom_Hearts_3").unwrap().behaviour().tag(), "ue5");
    assert_eq!(
        title("Kingdom_Hearts_3").unwrap().layout().data,
        DataRoot::Child("KINGDOM HEARTS III/Content/Paks/~mods")
    );
    assert_eq!(
        title("marvel_rivals").unwrap().behaviour().tag(),
        "marvel_rivals"
    );
    assert_eq!(
        title("Voices_Of_The_Void").unwrap().behaviour().tag(),
        "voices_of_the_void"
    );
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

    struct ProtonHarness {
        client: PathBuf,
        probe: SteamProbe,
        env_log: PathBuf,
        argv_log: PathBuf,
    }

    fn setup_steam_proton(
        temp: &Path,
        app_id: u32,
        install_dir: &str,
        exe_rel: &str,
    ) -> (ProtonHarness, PathBuf) {
        const RUNTIME: u32 = 4183110;
        let client = temp.join("Steam");
        let root = client.join("steamapps/common").join(install_dir);
        put(&root.join(exe_rel), b"MZ game");
        put(
            &client.join(format!("steamapps/appmanifest_{app_id}.acf")),
            format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{install_dir}" }}"#)
                .as_bytes(),
        );
        put(
            &client.join(format!("steamapps/appmanifest_{RUNTIME}.acf")),
            format!(r#""AppState" {{ "appid" "{RUNTIME}" "installdir" "SteamLinuxRuntime" }}"#)
                .as_bytes(),
        );
        let runtime = client.join("steamapps/common/SteamLinuxRuntime");
        script(&runtime.join(RUNTIME_SANDBOX), "exit 0");
        let env_log = temp.join("proton_env");
        let argv_log = temp.join("proton_argv");
        script(
            &runtime.join(RUNTIME_ENTRY_POINT),
            &format!(
                "printf '%s\\n' \"$WINEDLLOVERRIDES\" > '{}'\nprintf '%s\\n' \"$@\" > '{}'",
                env_log.display(),
                argv_log.display()
            ),
        );
        let tool = client.join("compatibilitytools.d/fixture-proton");
        script(&tool.join("proton"), "exit 0");
        put(
            &tool.join("toolmanifest.vdf"),
            format!(
                r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME}" }}"#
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
                r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "{app_id}" {{ "CompatToolMapping" {{ "0" {{ "name" "fixture-proton" }} }} }} }} }} }} }} }}"#
            )
            .as_bytes(),
        );
        fs::create_dir_all(tool.join("files/share/fonts")).unwrap();
        let compat = client.join(format!("steamapps/compatdata/{app_id}"));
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
        (
            ProtonHarness {
                client,
                probe: SteamProbe {
                    home,
                    proc_root,
                    extra_tool_paths: Vec::new(),
                },
                env_log,
                argv_log,
            },
            root,
        )
    }

    fn setup_steam_title(
        temp: &Path,
        key: &str,
        app_id: u32,
        install_dir: &str,
        exe_rel: &str,
    ) -> (Workspace, PathBuf, PathBuf, Value, ProtonHarness) {
        let app = temp.join("app");
        let (harness, root) = setup_steam_proton(temp, app_id, install_dir, exe_rel);
        let mut workspace = Workspace::open(&app).unwrap();
        workspace
            .proof()
            .set_steam_route_inputs(vec![harness.client.clone()], harness.probe.clone());
        let scan = workspace
            .proof()
            .scan_installations_for(key, &[harness.client.clone()])
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let candidate = &scan.candidates[0];
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        (workspace, app, root, setup, harness)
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

    fn wait_launch_exited(workspace: &mut Workspace, launch_id: &str) {
        for _ in 0..200 {
            let status = ok(workspace, "launch_status", json!({ "launchId": launch_id }));
            if status["launch"]["state"] == json!("exited") {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("launch {launch_id} did not exit in time");
    }

    #[test]
    fn palworld_deploys_paks_and_ue4ss_on_hardlink_and_restores_cleanly() {
        let temp = tempfile::tempdir().unwrap();
        let (mut workspace, _app, root, setup, _harness) = setup_steam_title(
            temp.path(),
            "Palworld",
            1623730,
            "Palworld",
            "Pal/Binaries/Win64/Palworld-Win64-Shipping.exe",
        );
        let installation_id = setup["installation"]["id"].clone();
        fs::create_dir_all(root.join("Pal")).unwrap();

        let mod_zip = zip(&[
            ("Mod/Paks/my_mod.pak", b"pak-bytes"),
            ("Mod/Paks/my_mod.utoc", b"utoc-bytes"),
            ("Mod/Paks/my_mod.ucas", b"ucas-bytes"),
            ("UE4SS/Mods/Test/main.lua", b"print('hi')"),
        ]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("pal_mod.zip"),
            &mod_zip,
            "PalMod",
        );

        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": after["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert!(root.join(DEPLOYMENT_MARKER).is_file());
        assert_eq!(
            read(&root.join("Pal/Content/Paks/~mods/my_mod.pak")),
            b"pak-bytes"
        );
        assert_eq!(
            read(&root.join("Pal/Content/Paks/~mods/my_mod.utoc")),
            b"utoc-bytes"
        );
        assert_eq!(
            read(&root.join("Pal/Content/Paks/~mods/my_mod.ucas")),
            b"ucas-bytes"
        );
        assert_eq!(
            read(&root.join("Pal/Binaries/Win64/ue4ss/Mods/Test/main.lua")),
            b"print('hi')"
        );

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(!root.join("Pal/Content/Paks/~mods/my_mod.pak").exists());
        assert!(!root.join("Pal/Content/Paks/~mods/my_mod.utoc").exists());
        assert!(!root.join("Pal/Content/Paks/~mods/my_mod.ucas").exists());
        assert!(
            !root
                .join("Pal/Binaries/Win64/ue4ss/Mods/Test/main.lua")
                .exists()
        );
    }

    #[test]
    fn launchable_ue5_title_populates_private_view_overlay() {
        let temp = tempfile::tempdir().unwrap();
        let (mut workspace, app, root, setup, _harness) = setup_steam_title(
            temp.path(),
            "The_Blood_of_Dawnwalker",
            3751260,
            "The Blood of Dawnwalker",
            "Dawnwalker/Binaries/Win64/Dawnwalker.exe",
        );
        let installation_id = setup["installation"]["id"].clone();
        fs::create_dir_all(root.join("Dawnwalker")).unwrap();

        let mod_zip = zip(&[
            ("Mod/Paks/patch.pak", b"pak-bytes"),
            ("Mod/Paks/patch.utoc", b"utoc-bytes"),
            ("Mod/Paks/patch.ucas", b"ucas-bytes"),
            ("UE4SS/Mods/Test/main.lua", b"print('ue5')"),
        ]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("ue5_mod.zip"),
            &mod_zip,
            "Ue5Mod",
        );

        let intent = ok(
            &mut workspace,
            "launch_preview",
            json!({
                "installationId": installation_id,
                "atRevision": after["revision"],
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
        assert_eq!(
            read(&view_root.join("Dawnwalker/Content/Paks/~mods/patch.pak")),
            b"pak-bytes"
        );
        assert_eq!(
            read(&view_root.join("Dawnwalker/Content/Paks/~mods/patch.utoc")),
            b"utoc-bytes"
        );
        assert_eq!(
            read(&view_root.join("Dawnwalker/Content/Paks/~mods/patch.ucas")),
            b"ucas-bytes"
        );
        assert_eq!(
            read(&view_root.join("Dawnwalker/Binaries/Win64/ue4ss/Mods/Test/main.lua")),
            b"print('ue5')"
        );

        wait_launch_exited(&mut workspace, &launch_id);
        let cleaned = ok(
            &mut workspace,
            "launch_cleanup",
            json!({ "launchId": launch_id }),
        );
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    }

    #[test]
    fn oblivion_remastered_routes_writes_plugins_txt_and_launches_without_appdata_settings() {
        let temp = tempfile::tempdir().unwrap();
        let (mut workspace, app, root, setup, harness) = setup_steam_title(
            temp.path(),
            "oblivion_remastered",
            2623190,
            "Oblivion Remastered",
            "OblivionRemastered/Binaries/Win64/OblivionRemastered-Win64-Shipping.exe",
        );
        let installation_id = setup["installation"]["id"].clone();
        let profile_id = setup["profile"]["id"].as_str().unwrap().to_owned();
        fs::create_dir_all(root.join("OblivionRemastered")).unwrap();

        let mod_zip = zip(&[
            ("Mod.esp", b"esp-bytes"),
            ("Mod.pak", b"pak-bytes"),
            ("Movies/intro.bk2", b"bk2-bytes"),
            ("obse64_loader.exe", b"obse-bytes"),
        ]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("obv_mod.zip"),
            &mod_zip,
            "ObvMod",
        );

        // Hardlink deploy writes routed targets + Content/Dev/ObvData/Data/Plugins.txt.
        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": after["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert_eq!(
            read(&root.join("OblivionRemastered/Content/Dev/ObvData/Data/Mod.esp")),
            b"esp-bytes"
        );
        assert_eq!(
            read(&root.join("OblivionRemastered/Content/Paks/~mods/Mod.pak")),
            b"pak-bytes"
        );
        assert_eq!(
            read(&root.join("OblivionRemastered/Content/Movies/Modern/intro.bk2")),
            b"bk2-bytes"
        );
        assert_eq!(
            read(&root.join("OblivionRemastered/Binaries/Win64/obse64_loader.exe")),
            b"obse-bytes"
        );
        assert_eq!(
            read(&root.join("OblivionRemastered/Content/Dev/ObvData/Data/Plugins.txt")),
            b"Mod.esp\n"
        );

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(
            !root
                .join("OblivionRemastered/Content/Dev/ObvData/Data/Mod.esp")
                .exists()
        );
        assert!(
            !root
                .join("OblivionRemastered/Content/Dev/ObvData/Data/Plugins.txt")
                .exists()
        );
        assert!(
            !root
                .join("OblivionRemastered/Content/Paks/~mods/Mod.pak")
                .exists()
        );
        assert!(
            !root
                .join("OblivionRemastered/Content/Movies/Modern/intro.bk2")
                .exists()
        );
        assert!(
            !root
                .join("OblivionRemastered/Binaries/Win64/obse64_loader.exe")
                .exists()
        );

        // Populate profile loadorder.txt (with vanilla + active + disabled) and verify private-view launch
        // succeeds without AppData settings and exposes unstarred active-only Plugins.txt.
        put(
            &app.join("profiles").join(&profile_id).join("loadorder.txt"),
            b"*Oblivion.esm\nDisabled.esp\n*Mod.esp\n",
        );

        let intent = ok(
            &mut workspace,
            "launch_preview",
            json!({
                "installationId": installation_id,
                "atRevision": after["revision"],
                "executable": { "kind": "game" },
            }),
        );
        assert!(intent["settings"].as_array().unwrap().is_empty());
        let launch_id = intent["launchId"].as_str().unwrap().to_owned();
        ok(
            &mut workspace,
            "launch_apply",
            json!({ "launchId": launch_id }),
        );

        let view_root = app.join("views").join(&launch_id).join("root");
        assert_eq!(
            read(&view_root.join("OblivionRemastered/Content/Dev/ObvData/Data/Mod.esp")),
            b"esp-bytes"
        );
        assert_eq!(
            read(&view_root.join("OblivionRemastered/Content/Paks/~mods/Mod.pak")),
            b"pak-bytes"
        );
        assert_eq!(
            read(&view_root.join("OblivionRemastered/Content/Movies/Modern/intro.bk2")),
            b"bk2-bytes"
        );
        assert_eq!(
            read(&view_root.join("OblivionRemastered/Binaries/Win64/obse64_loader.exe")),
            b"obse-bytes"
        );
        assert_eq!(
            read(&view_root.join("OblivionRemastered/Content/Dev/ObvData/Data/Plugins.txt")),
            b"Oblivion.esm\nMod.esp\n"
        );

        wait_launch_exited(&mut workspace, &launch_id);
        let overrides = fs::read_to_string(&harness.env_log).unwrap();
        assert!(
            overrides.contains("dwmapi=n,b") && overrides.contains("winmm=n,b"),
            "missing Oblivion Remastered WINEDLLOVERRIDES: {overrides:?}"
        );
        let cleaned = ok(
            &mut workspace,
            "launch_cleanup",
            json!({ "launchId": launch_id }),
        );
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    }

    #[test]
    fn kingdom_hearts_3_routes_direct_pak_to_data_and_ue4ss_to_game_root() {
        let temp = tempfile::tempdir().unwrap();
        let (harness, root) = setup_steam_proton(
            temp.path(),
            2552450,
            "KINGDOM HEARTS III",
            "KINGDOM HEARTS III/Binaries/Win64/KINGDOM HEARTS III.exe",
        );
        fs::create_dir_all(root.join("KINGDOM HEARTS III/Content/Paks/~mods")).unwrap();
        let app = temp.path().join("app");
        let mut workspace = Workspace::open(&app).unwrap();
        workspace
            .proof()
            .set_steam_route_inputs(vec![harness.client.clone()], harness.probe.clone());
        let scan = workspace
            .proof()
            .scan_installations_for("Kingdom_Hearts_3", &[harness.client.clone()])
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": scan.candidates[0].selection_id }),
        );
        let installation_id = setup["installation"]["id"].clone();

        let mod_zip = zip(&[("a.pak", b"kh3-pak"), ("ue4ss/UE4SS.dll", b"ue4ss-dll")]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("kh3_mod.zip"),
            &mod_zip,
            "Kh3Mod",
        );

        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": after["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert_eq!(
            read(&root.join("KINGDOM HEARTS III/Content/Paks/~mods/a.pak")),
            b"kh3-pak"
        );
        assert!(
            !root
                .join("KINGDOM HEARTS III/Content/Paks/~mods/Content")
                .exists()
        );
        assert_eq!(
            read(&root.join("KINGDOM HEARTS III/Binaries/Win64/ue4ss/UE4SS.dll")),
            b"ue4ss-dll"
        );

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(
            !root
                .join("KINGDOM HEARTS III/Content/Paks/~mods/a.pak")
                .exists()
        );
        assert!(
            !root
                .join("KINGDOM HEARTS III/Binaries/Win64/ue4ss/UE4SS.dll")
                .exists()
        );
        assert!(
            !root
                .join("KINGDOM HEARTS III/Binaries/Win64/ue4ss")
                .exists()
        );
    }

    #[test]
    fn marvel_rivals_routes_asi_and_skips_user_config_inis() {
        let temp = tempfile::tempdir().unwrap();
        let (mut workspace, _app, root, setup, _harness) = setup_steam_title(
            temp.path(),
            "marvel_rivals",
            2767030,
            "MarvelRivals",
            "MarvelGame/Marvel/Binaries/Win64/Marvel-Win64-Shipping.exe",
        );
        let installation_id = setup["installation"]["id"].clone();
        fs::create_dir_all(root.join("MarvelGame/Marvel")).unwrap();

        let mod_zip = zip(&[
            ("LooseBypass.asi", b"asi-bytes"),
            ("Engine.ini", b"[SystemSettings]\n"),
            ("hero.pak", b"pak-bytes"),
        ]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("mr_mod.zip"),
            &mod_zip,
            "MarvelMod",
        );

        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": after["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let preview_paths: Vec<String> = preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["target"]["path"].as_str().unwrap().to_owned())
            .collect();
        assert!(
            preview_paths.contains(&"Binaries/Win64/plugins/LooseBypass.asi".to_owned()),
            "{preview_paths:?}"
        );
        assert!(
            preview_paths.contains(&"Content/Paks/~mods/hero.pak".to_owned()),
            "{preview_paths:?}"
        );
        assert!(
            !preview_paths.iter().any(|p| p.ends_with("Engine.ini")),
            "Engine.ini must be skipped from preview/deploy: {preview_paths:?}"
        );

        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert_eq!(
            read(&root.join("MarvelGame/Marvel/Binaries/Win64/plugins/LooseBypass.asi")),
            b"asi-bytes"
        );
        assert_eq!(
            read(&root.join("MarvelGame/Marvel/Content/Paks/~mods/hero.pak")),
            b"pak-bytes"
        );
        assert!(!root.join("MarvelGame/Marvel/Engine.ini").exists());

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(
            !root
                .join("MarvelGame/Marvel/Binaries/Win64/plugins/LooseBypass.asi")
                .exists()
        );
        assert!(
            !root
                .join("MarvelGame/Marvel/Content/Paks/~mods/hero.pak")
                .exists()
        );
    }

    #[test]
    fn voices_of_the_void_routes_shimloader_and_passes_launch_args() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let root = temp.path().join("Voices of the Void");
        put(
            &root.join("WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe"),
            b"MZ votv",
        );

        let mut workspace = Workspace::open(&app).unwrap();
        let selection = workspace
            .remember_selection_for(
                Purpose::Installation,
                Some("Voices_Of_The_Void"),
                root.clone(),
            )
            .unwrap();
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": selection.to_string(), "gameKey": "Voices_Of_The_Void" }),
        );
        let installation_id = setup["installation"]["id"].clone();

        let mod_zip = zip(&[
            ("mod/Scripts/main.lua", b"lua-bytes"),
            ("pak/cool.pak", b"pak-bytes"),
            ("cfg/Author-Mod.cfg", b"cfg-bytes"),
            ("overlay/Asset.uasset", b"asset-bytes"),
        ]);
        let after = import_mod(
            &mut workspace,
            &temp.path().join("votv_mod.zip"),
            &mod_zip,
            "VotvMod",
        );
        let mod_id = after["members"][0]["modId"].as_str().unwrap().to_owned();
        put(
            &app.join("mods").join(&mod_id).join("meta.ini"),
            b"[General]\npackage_id=Author-VotVMod\n",
        );

        let preview = ok(
            &mut workspace,
            "deploy_preview",
            json!({
                "atRevision": after["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        );
        let applied = ok(
            &mut workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
        assert_eq!(applied["phase"], "completed");
        assert_eq!(
            read(&root.join(
                "WindowsNoEditor/VotV/Marduk/shimloader/mod/Author-VotVMod/Scripts/main.lua"
            )),
            b"lua-bytes"
        );
        assert_eq!(
            read(&root.join("WindowsNoEditor/VotV/Marduk/shimloader/pak/Author-VotVMod/cool.pak")),
            b"pak-bytes"
        );
        assert_eq!(
            read(&root.join("WindowsNoEditor/VotV/Marduk/shimloader/cfg/Author-Mod.cfg")),
            b"cfg-bytes"
        );
        assert_eq!(
            read(&root.join(
                "WindowsNoEditor/VotV/Marduk/shimloader/overlay/Author-VotVMod/Asset.uasset"
            )),
            b"asset-bytes"
        );

        let restored = ok(
            &mut workspace,
            "restore",
            json!({ "installationId": installation_id }),
        );
        assert_eq!(restored["operation"]["phase"], "completed");
        assert!(
            !root
                .join("WindowsNoEditor/VotV/Marduk/shimloader/mod/Author-VotVMod/Scripts/main.lua")
                .exists()
        );

        // Verify ViewPlan + private-view launch command argv carries --{mod,pak,cfg,overlay}-dir.
        let votv = title("Voices_Of_The_Void").unwrap();
        let launch_args = votv
            .behaviour()
            .launch_args(&votv.socket_meta(), &root.to_string_lossy());
        let plan = ViewPlan {
            game_root: root.clone(),
            data_name: "WindowsNoEditor/VotV".to_owned(),
            working_directory: root.clone(),
            executable: root.join("WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe"),
            executable_is_native: false,
            view_root: temp.path().join("view"),
            output_directory: temp.path().join("output"),
            settings: Vec::new(),
            overlay: Vec::new(),
            wine_dll_overrides: vec![("dwmapi".to_owned(), "native,builtin".to_owned())],
            native_launch_wrappers: Vec::new(),
            launch_args,
        };
        let cmd = linux_view::command(Path::new("bwrap"), &plan);
        let argv: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        for flag in ["--mod-dir", "--pak-dir", "--cfg-dir", "--overlay-dir"] {
            assert!(argv.iter().any(|a| a == flag), "missing {flag} in {argv:?}");
        }

        // Also test full workspace private-view launch under Proton argv capture.
        let (harness, steam_root) = setup_steam_proton(
            &temp.path().join("votv_steam"),
            999999,
            "Voices of the Void",
            "WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe",
        );
        let mut steam_ws = Workspace::open(&temp.path().join("votv_steam/app")).unwrap();
        steam_ws
            .proof()
            .set_steam_route_inputs(vec![harness.client.clone()], harness.probe.clone());
        let votv_json = json!({
            "name": "Voices of the Void (Steam)",
            "id": "custom_votv_steam",
            "behaviour": "voices_of_the_void",
            "folder": "Voices of the Void",
            "exe": "WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe",
            "data": "WindowsNoEditor/VotV",
            "steam": 999999
        });
        put(
            &temp
                .path()
                .join("votv_steam/app/games/custom_votv_steam.json"),
            votv_json.to_string().as_bytes(),
        );
        let mut steam_ws = Workspace::open(&temp.path().join("votv_steam/app")).unwrap();
        steam_ws
            .proof()
            .set_steam_route_inputs(vec![harness.client.clone()], harness.probe.clone());
        let scan = steam_ws
            .proof()
            .scan_installations_for("custom_votv_steam", &[harness.client.clone()])
            .unwrap();
        let setup_steam = ok(
            &mut steam_ws,
            "setup",
            json!({ "selectionId": scan.candidates[0].selection_id }),
        );
        let intent = ok(
            &mut steam_ws,
            "launch_preview",
            json!({
                "installationId": setup_steam["installation"]["id"],
                "atRevision": setup_steam["profile"]["revision"],
                "executable": { "kind": "game" },
            }),
        );
        let launch_id = intent["launchId"].as_str().unwrap().to_owned();
        ok(
            &mut steam_ws,
            "launch_apply",
            json!({ "launchId": launch_id }),
        );
        wait_launch_exited(&mut steam_ws, &launch_id);
        let proton_argv: Vec<String> = fs::read_to_string(&harness.argv_log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        for flag in ["--mod-dir", "--pak-dir", "--cfg-dir", "--overlay-dir"] {
            let pos = proton_argv.iter().position(|a| a == flag);
            assert!(
                pos.is_some(),
                "missing {flag} in proton argv: {proton_argv:?}"
            );
            let val = &proton_argv[pos.unwrap() + 1];
            assert!(
                val.starts_with(&steam_root.to_string_lossy().into_owned()),
                "unexpected {flag} path {val:?}"
            );
        }
        let cleaned = ok(
            &mut steam_ws,
            "launch_cleanup",
            json!({ "launchId": launch_id }),
        );
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    }
}
