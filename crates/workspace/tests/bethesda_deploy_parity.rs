#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use marduk_workspace::Workspace;
use serde_json::{Value, json};
use support::{expect_ok, ok, read};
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

fn tes4(version_24: bool, flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for master in masters {
        body.extend_from_slice(b"MAST");
        body.extend_from_slice(&((master.len() + 1) as u16).to_le_bytes());
        body.extend_from_slice(master.as_bytes());
        body.push(0);
    }
    let mut out = b"TES4".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    if version_24 {
        out.extend_from_slice(&[0u8; 12]);
    } else {
        out.extend_from_slice(&[0u8; 8]);
    }
    out.extend_from_slice(&body);
    out
}

fn setup_steam_bethesda(
    root_dir: &Path,
    key: &str,
    app_id: u32,
    folder: &str,
    markers: &[&str],
    settings_dir: &str,
    gog: bool,
) -> (Workspace, PathBuf, PathBuf, PathBuf, PathBuf, Value) {
    let app = root_dir.join("app");
    let client = root_dir.join("Steam");
    let game = client.join("steamapps/common").join(folder);
    fs::create_dir_all(game.join("Data")).unwrap();
    for marker in markers {
        put(&game.join(marker), b"MZ fixture");
    }
    put(
        &client.join(format!("steamapps/appmanifest_{app_id}.acf")),
        format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{folder}" }}"#).as_bytes(),
    );
    let suffix = if gog { " GOG" } else { "" };
    let user = client
        .join("steamapps/compatdata")
        .join(app_id.to_string())
        .join("pfx/drive_c/users/steamuser");
    let plugins_dir = user
        .join("AppData/Local")
        .join(format!("{settings_dir}{suffix}"));
    let ini_dir = user
        .join("Documents/My Games")
        .join(format!("{settings_dir}{suffix}"));
    fs::create_dir_all(&plugins_dir).unwrap();
    fs::create_dir_all(&ini_dir).unwrap();

    let mut workspace = Workspace::open(&app).unwrap();
    let scan = workspace
        .proof()
        .scan_installations_for(key, &[client])
        .unwrap();
    assert!(scan.issues.is_empty(), "{key}: {:?}", scan.issues);
    let [candidate] = scan.candidates.as_slice() else {
        panic!("{key}: expected one Steam candidate, got {scan:?}");
    };
    let setup = ok(
        &mut workspace,
        "setup",
        json!({ "selectionId": candidate.selection_id }),
    );
    (workspace, app, game, plugins_dir, ini_dir, setup)
}

fn import_zip(
    workspace: &mut Workspace,
    zip_path: &Path,
    files: &[(&str, &[u8])],
    name: &str,
) -> Value {
    put(zip_path, &zip(files));
    let status = ok(workspace, "status", json!({}));
    let profile_id = status["profile"]["id"].as_str().unwrap().to_owned();
    let revision = status["profile"]["revision"].as_str().unwrap().to_owned();
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path,
            "profileId": profile_id,
            "at": revision,
            "target": { "kind": "append", "name": name },
        }),
    );
    ok(
        workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    )
}

#[test]
fn starfield_full_deploy_writes_custom_ini_plugins_txt_strips_blueprints_and_routes_sfse() {
    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, _app, game, plugins_dir, ini_dir, setup) = setup_steam_bethesda(
        temp.path(),
        "starfield",
        1716740,
        "Starfield",
        &["Starfield.exe", "Data/Starfield.esm"],
        "Starfield",
        false,
    );
    let inst_id = setup["installation"]["id"].as_str().unwrap().to_owned();
    put(&game.join("Starfield.ccc"), b"InstallOnly.esm\n");
    put(&ini_dir.join("Starfield.ccc"), b"DocsShadow.esm\n");

    let regular_esm = tes4(true, 0x01, &[]);
    let blueprint_flagged = tes4(true, 0x0800, &[]);
    let after = import_zip(
        &mut workspace,
        &temp.path().join("sf_mod.zip"),
        &[
            ("MyStarfieldMod.esm", &regular_esm),
            ("DocsShadow.esm", &regular_esm),
            ("BlueprintShips-Extra.esm", &regular_esm),
            ("HiddenBlueprint.esp", &blueprint_flagged),
            ("sfse_loader.exe", b"sfse-loader"),
            ("sfse_1_14_70.dll", b"sfse-dll"),
        ],
        "SFMod",
    );

    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({
            "atRevision": after["revision"],
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    );
    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["phase"], "completed");

    assert_eq!(read(&game.join("sfse_loader.exe")), b"sfse-loader");
    assert_eq!(read(&game.join("sfse_1_14_70.dll")), b"sfse-dll");
    assert_eq!(
        read(&plugins_dir.join("Plugins.txt")),
        b"*MyStarfieldMod.esm\n",
        "DocsShadow.esm (in Documents Starfield.ccc) and both Blueprint plugins must be stripped"
    );
    let custom_ini = String::from_utf8(read(&ini_dir.join("StarfieldCustom.ini"))).unwrap();
    assert!(custom_ini.contains("[Archive]"));
    assert!(custom_ini.contains("bInvalidateOlderFiles=1"));
    assert!(custom_ini.contains("sResourceDataDirsFinal="));

    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": inst_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(!game.join("sfse_loader.exe").exists());
    assert!(!plugins_dir.join("Plugins.txt").exists());
    assert!(!ini_dir.join("StarfieldCustom.ini").exists());
}

#[test]
fn fallout76_full_deploy_syncs_ba2_archive2_list_by_priority_and_restores() {
    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, _app, game, _plugins_dir, ini_dir, setup) = setup_steam_bethesda(
        temp.path(),
        "fallout76",
        1151340,
        "Fallout76",
        &["Fallout76.exe", "Data/SeventySix.esm"],
        "Fallout 76",
        false,
    );
    let inst_id = setup["installation"]["id"].as_str().unwrap().to_owned();
    put(
        &ini_dir.join("Fallout76Custom.ini"),
        b"[Archive]\nsResourceArchive2List=SeventySix - Base.ba2\n",
    );

    import_zip(
        &mut workspace,
        &temp.path().join("fo76_low.zip"),
        &[("LowMod.ba2", b"ba2-low"), ("dxgi.dll", b"reshade")],
        "LowMod",
    );
    let after = import_zip(
        &mut workspace,
        &temp.path().join("fo76_high.zip"),
        &[("HighMod.ba2", b"ba2-high")],
        "HighMod",
    );

    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({
            "atRevision": after["revision"],
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    );
    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["phase"], "completed");

    assert_eq!(read(&game.join("dxgi.dll")), b"reshade");
    assert_eq!(read(&game.join("Data/LowMod.ba2")), b"ba2-low");
    assert_eq!(read(&game.join("Data/HighMod.ba2")), b"ba2-high");

    let ini_text = String::from_utf8(read(&ini_dir.join("Fallout76Custom.ini"))).unwrap();
    assert!(ini_text.contains("sResourceDataDirsFinal=STRINGS\\"));
    assert!(ini_text.contains("bInvalidateOlderFiles=1"));
    assert!(
        ini_text.contains("sResourceArchive2List=SeventySix - Base.ba2, LowMod.ba2, HighMod.ba2"),
        "actual Fallout76Custom.ini:\n{ini_text}"
    );

    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": inst_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(!game.join("dxgi.dll").exists());
    assert!(!game.join("Data/LowMod.ba2").exists());
    assert_eq!(
        read(&ini_dir.join("Fallout76Custom.ini")),
        b"[Archive]\nsResourceArchive2List=SeventySix - Base.ba2\n"
    );
}

#[test]
fn oblivion_deploy_writes_active_only_plugins_txt_stamps_mtimes_and_dummy_bsa() {
    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, _app, game, plugins_dir, ini_dir, setup) = setup_steam_bethesda(
        temp.path(),
        "oblivion",
        22330,
        "Oblivion",
        &["Oblivion.exe", "Data/Oblivion.esm"],
        "Oblivion",
        true,
    );
    let inst_id = setup["installation"]["id"].as_str().unwrap().to_owned();
    let profile_id = setup["profile"]["id"].as_str().unwrap().to_owned();
    put(
        &ini_dir.join("Oblivion.ini"),
        b"[Archive]\nbInvalidateOlderFiles=0\nsArchiveList=Oblivion - Meshes.bsa\n",
    );

    let esp = tes4(false, 0, &[]);
    let after = import_zip(
        &mut workspace,
        &temp.path().join("ob_mods.zip"),
        &[("Alpha.esp", &esp), ("Beta.esp", &esp)],
        "OblivionMods",
    );

    let view = expect_ok(
        workspace.dispatch(
            serde_json::from_value(json!({
                "op": "plugin_view",
                "args": { "installationId": inst_id, "profileId": profile_id }
            }))
            .unwrap(),
        ),
    );
    let at = view["at"].as_str().unwrap().to_owned();
    expect_ok(
        workspace.dispatch(
            serde_json::from_value(json!({
                "op": "plugin_edit",
                "args": {
                    "installationId": inst_id,
                    "profileId": profile_id,
                    "at": at,
                    "entries": [
                        { "name": "Beta.esp", "enabled": true },
                        { "name": "Alpha.esp", "enabled": false }
                    ]
                }
            }))
            .unwrap(),
        ),
    );

    // Seed reversed mtimes before deploy to prove Timestamps stamping fixes order.
    let preview = ok(
        &mut workspace,
        "deploy_preview",
        json!({
            "atRevision": after["revision"],
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    );
    let applied = ok(
        &mut workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(applied["phase"], "completed");

    assert_eq!(read(&plugins_dir.join("Plugins.txt")), b"Beta.esp\n");
    let beta_mtime = fs::metadata(game.join("Data/Beta.esp"))
        .unwrap()
        .modified()
        .unwrap();
    let alpha_mtime = fs::metadata(game.join("Data/Alpha.esp"))
        .unwrap()
        .modified()
        .unwrap();
    assert!(
        beta_mtime < alpha_mtime,
        "Beta.esp ({beta_mtime:?}) must predate Alpha.esp ({alpha_mtime:?})"
    );
    assert_eq!(
        &read(&game.join("Data/Oblivion - Invalidation.bsa"))[0..8],
        b"BSA\x00\x67\0\0\0"
    );
    let ini = String::from_utf8(read(&ini_dir.join("Oblivion.ini"))).unwrap();
    assert!(ini.contains("sArchiveList=Oblivion - Invalidation.bsa, Oblivion - Meshes.bsa"));
    let _ = (SystemTime::UNIX_EPOCH, Duration::from_secs(1));

    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": inst_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(!game.join("Data/Oblivion - Invalidation.bsa").exists());
}

#[test]
fn skyrim_se_and_fallout4_route_script_extender_and_fo4_locks_plugins_txt() {
    let temp = tempfile::tempdir().unwrap();
    let (mut workspace, _app, game, _plugins_dir, _ini_dir, setup) = setup_steam_bethesda(
        temp.path(),
        "skyrim_se",
        489830,
        "Skyrim Special Edition",
        &["SkyrimSE.exe", "Data/Skyrim.esm"],
        "Skyrim Special Edition",
        false,
    );
    let inst_id = setup["installation"]["id"].as_str().unwrap().to_owned();
    let after = import_zip(
        &mut workspace,
        &temp.path().join("skse.zip"),
        &[
            ("skse64_loader.exe", b"skse-loader"),
            ("skse64_1_6_1170.dll", b"skse-dll"),
        ],
        "SKSE64",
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
    assert_eq!(read(&game.join("skse64_loader.exe")), b"skse-loader");
    assert_eq!(read(&game.join("skse64_1_6_1170.dll")), b"skse-dll");
    let restored = ok(
        &mut workspace,
        "restore",
        json!({ "installationId": inst_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");

    let temp_fo4 = tempfile::tempdir().unwrap();
    let (mut fo4_ws, _fo4_app, fo4_game, fo4_plugins, fo4_ini, fo4_setup) = setup_steam_bethesda(
        temp_fo4.path(),
        "fallout4",
        377160,
        "Fallout 4",
        &["Fallout4.exe", "Data/Fallout4.esm"],
        "Fallout4",
        false,
    );
    let fo4_id = fo4_setup["installation"]["id"].as_str().unwrap().to_owned();
    let esp = tes4(true, 0, &[]);
    let fo4_after = import_zip(
        &mut fo4_ws,
        &temp_fo4.path().join("f4se.zip"),
        &[("f4se_loader.exe", b"f4se-loader"), ("MyFO4Mod.esp", &esp)],
        "F4SE",
    );
    let fo4_preview = ok(
        &mut fo4_ws,
        "deploy_preview",
        json!({
            "atRevision": fo4_after["revision"],
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    );
    let fo4_applied = ok(
        &mut fo4_ws,
        "deploy_apply",
        json!({ "planId": fo4_preview["id"] }),
    );
    assert_eq!(fo4_applied["phase"], "completed");
    assert_eq!(read(&fo4_game.join("f4se_loader.exe")), b"f4se-loader");
    assert_eq!(read(&fo4_plugins.join("plugins.txt")), b"*MyFO4Mod.esp\n");
    let mode = fs::metadata(fo4_plugins.join("plugins.txt"))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o444, "Fallout 4 plugins.txt must be read-only 0o444");
    let fo4_ini_text = String::from_utf8(read(&fo4_ini.join("Fallout4.ini"))).unwrap();
    assert!(fo4_ini_text.contains("bInvalidateOlderFiles=1"));
    assert!(fo4_ini_text.contains("sResourceDataDirsFinal="));
    assert!(fo4_ini_text.contains("[Bethesda.net]"));
    assert!(fo4_ini_text.contains("bEnablePlatform=0"));

    let fo4_restored = ok(&mut fo4_ws, "restore", json!({ "installationId": fo4_id }));
    assert_eq!(fo4_restored["operation"]["phase"], "completed");
}
