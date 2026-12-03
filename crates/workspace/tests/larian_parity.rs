#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "support/proton_fixture.rs"]
mod proton_fixture;
mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;

use proton_fixture::{SteamFixture, put, script};
use serde_json::{Value, json};
use support::{err, expect_code, ok, read};
use zip_fixture::{ClassicZip, Record};

const USER: &str = "drive_c/users/steamuser/AppData/Local/Larian Studios/Baldur's Gate 3";
const LSX: &str = "PlayerProfiles/Public/modsettings.lsx";
const UUID: &str = "48d76cfc-3534-46f6-991a-d8a62a89ba21";
const BASE: &[u8] = br#"<save>
<version major="4" minor="8" revision="0" build="100"/>
<region id="ModuleSettings"><node id="root"><children><node id="Mods"><children>
<node id="ModuleShortDesc">
<attribute id="Folder" type="LSString" value="GustavX"/>
<attribute id="Name" type="LSString" value="GustavX"/>
<attribute id="UUID" type="guid" value="cb555efe-2d9e-131f-8195-a89329d218ea"/>
<attribute id="Version64" type="int64" value="1"/>
</node></children></node></children></node></region></save>
"#;

fn fixture(user_root: bool) -> SteamFixture {
    SteamFixture::new(
        "baldursgate3",
        1086940,
        "Baldur's Gate 3",
        "bin/bg3.exe",
        true,
        user_root.then_some(USER),
    )
}

fn pak(name: &str, content: &[u8]) -> Vec<u8> {
    // v18 with a single uncompressed member and an LZ4 literals-only index.
    let mut row = [0; 272];
    row[..name.len()].copy_from_slice(name.as_bytes());
    row[256..260].copy_from_slice(&40u32.to_le_bytes());
    row[264..268].copy_from_slice(&(content.len() as u32).to_le_bytes());
    row[268..272].copy_from_slice(&(content.len() as u32).to_le_bytes());
    let mut bytes = vec![0; 40];
    bytes[..4].copy_from_slice(b"LSPK");
    bytes[4..8].copy_from_slice(&18u32.to_le_bytes());
    bytes[8..16].copy_from_slice(&(40 + content.len() as u64).to_le_bytes());
    bytes[16..20].copy_from_slice(&283u32.to_le_bytes());
    bytes[20] = 1;
    bytes.extend_from_slice(content);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&275u32.to_le_bytes());
    bytes.extend_from_slice(&[0xf0, 255, 2]);
    bytes.extend_from_slice(&row);
    bytes
}

fn import(f: &mut SteamFixture, title: &str, files: &[(&str, &[u8])]) {
    let zip = ClassicZip::new(
        &files
            .iter()
            .map(|(path, bytes)| Record::file(path.as_bytes(), bytes))
            .collect::<Vec<_>>(),
    );
    let archive = f.temp.path().join(format!("{title}.zip"));
    put(&archive, &zip.bytes);
    let status = ok(&mut f.workspace, "status", json!({}));
    let review = ok(
        &mut f.workspace,
        "import_preview",
        json!({
            "archive": archive, "profileId": status["profile"]["id"],
            "at": status["profile"]["revision"], "target": { "kind": "append", "name": title },
        }),
    );
    ok(
        &mut f.workspace,
        "import_apply",
        json!({ "importId": review["id"] }),
    );
}

fn deploy_args(f: &mut SteamFixture) -> Value {
    json!({ "atRevision": f.revision(), "mode": "linux_hardlink", "settings": "assets_only" })
}

#[test]
fn deploy_and_restore_mixed_roots_and_modsettings_after_reopen() {
    let mut f = fixture(true);
    let user = f.prefix.join(USER);
    put(&user.join(LSX), BASE);
    put(&user.join("Mods/Authored.PAK"), b"original pak");
    put(
        &f.game.join("Data/Generated/texture.dds"),
        b"original loose",
    );
    let lsx = format!(
        r#"<save><node id="ModuleInfo"><attribute id="Name" value="Listed &amp; Escaped"/><attribute id="Folder" value="TestModule"/><attribute id="UUID" value="{UUID}"/><attribute id="Version64" value="7"/></node></save>"#
    );
    let listed = pak("Mods/TestModule/meta.lsx", lsx.as_bytes());
    let unlisted = pak("Public/GustavX/asset.lsf", b"override");
    import(
        &mut f,
        "mixed",
        &[
            ("Mods/Authored.PAK", &listed),
            ("Override.pak", &unlisted),
            ("Generated/texture.dds", b"new loose"),
        ],
    );
    let args = deploy_args(&mut f);
    let preview = ok(&mut f.workspace, "deploy_preview", args);
    assert!(
        preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["target"] == json!({"role":"user_data","path":"Mods/Authored.PAK"}))
    );
    assert_eq!(preview["userData"][0]["path"], LSX);
    assert_eq!(read(&user.join(LSX)), BASE);
    f.reopen();
    let applied = ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId": preview["id"]}),
    );
    assert_eq!(applied["phase"], "completed");
    assert_eq!(read(&user.join("Mods/Authored.PAK")), listed);
    assert_eq!(read(&user.join("Mods/Override.pak")), unlisted);
    assert!(!f.game.join("Mods").exists());
    assert_eq!(
        read(&f.game.join("Data/Generated/texture.dds")),
        b"new loose"
    );
    let profile = fs::read_to_string(user.join(LSX)).unwrap();
    assert!(profile.contains(UUID) && profile.contains("Listed &amp; Escaped"));
    assert_eq!(profile.matches("id=\"ModuleShortDesc\"").count(), 2);
    f.reopen();
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({"installationId": f.game_id}),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert_eq!(read(&user.join(LSX)), BASE);
    assert_eq!(read(&user.join("Mods/Authored.PAK")), b"original pak");
    assert_eq!(
        read(&f.game.join("Data/Generated/texture.dds")),
        b"original loose"
    );
    assert!(!user.join("Mods/Override.pak").exists());
}

#[test]
fn missing_user_root_refuses_before_game_writes() {
    let mut f = fixture(false);
    import(
        &mut f,
        "override",
        &[(
            "Override.pak",
            &pak("Public/GustavX/asset.lsf", b"override"),
        )],
    );
    let args = deploy_args(&mut f);
    expect_code(
        &err(&mut f.workspace, "deploy_preview", args),
        "TargetUnavailable",
    );
    assert!(!f.prefix.join(USER).exists());
    assert!(!f.game.join("Mods").exists());
}

#[test]
fn declared_bin_files_stay_in_bin_and_proton_applies_dwrite_override() {
    let mut f = fixture(true);
    import(&mut f, "bin-data", &[("bin/fixture.bin", b"bin payload")]);
    let args = f.launch_args(json!({"kind":"game"}));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    let launch_id = &plan["launchId"];
    ok(
        &mut f.workspace,
        "launch_apply",
        json!({"launchId":launch_id}),
    );
    assert!(
        f.launch_log()
            .lines()
            .any(|line| line.split(';').any(|dll| dll == "DWrite=n,b"))
    );
    let id = launch_id.as_str().unwrap();
    assert_eq!(
        read(&f.app.join(format!("views/{id}/root/bin/fixture.bin"))),
        b"bin payload"
    );
    assert!(!f.game.join("bin/fixture.bin").exists());
}

#[test]
fn private_game_view_maps_user_paks_to_the_verified_proton_directory() {
    let mut f = fixture(true);
    let user = f.prefix.join(USER);
    let package = pak("Public/GustavX/asset.lsf", b"override");
    import(&mut f, "override", &[("Wrap/Override.pak", &package)]);
    let args = f.launch_args(json!({"kind":"game"}));
    let plan = ok(&mut f.workspace, "launch_preview", args);
    let id = plan["launchId"].as_str().unwrap();
    ok(&mut f.workspace, "launch_apply", json!({"launchId":id}));
    assert_eq!(plan["settings"][0]["source"], json!(user));
    assert_eq!(
        read(
            &f.app
                .join(format!("views/{id}/settings/UserData/Mods/Override.pak"))
        ),
        package
    );
    assert!(!user.join("Mods/Override.pak").exists());
    assert!(
        !f.app
            .join(format!("views/{id}/root/Mods/Override.pak"))
            .exists()
    );
}

#[test]
fn recovery_reverses_the_generated_profile_and_paks_after_a_cut() {
    let mut f = fixture(true);
    let user = f.prefix.join(USER);
    let live = user.join(LSX);
    put(&live, BASE);
    let meta = format!(
        r#"<save><node id="ModuleInfo"><attribute id="Name" value="Listed"/><attribute id="Folder" value="TestModule"/><attribute id="UUID" value="{UUID}"/></node></save>"#
    );
    let listed = pak("Mods/TestModule/meta.lsx", meta.as_bytes());
    import(&mut f, "listed", &[("Listed.pak", &listed)]);
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    let request = marduk_workspace::Request::new(
        marduk_workspace::Op::DeployApply,
        json!({"planId":plan["id"]}),
    );
    let interrupted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.workspace.dispatch_streaming(request, |progress| {
            if progress.phase == "applying" && read(&live) != BASE {
                panic!("cut after generated profile publication");
            }
        })
    }));
    assert!(interrupted.is_err());
    assert_ne!(read(&live), BASE);
    f.reopen();
    let recovered = ok(
        &mut f.workspace,
        "recover",
        json!({"installationId":f.game_id}),
    );
    assert_eq!(recovered["phase"], "rolled_back");
    assert_eq!(read(&live), BASE);
    assert!(!user.join("Mods/Listed.pak").exists());
}

#[test]
fn restore_refuses_a_replaced_user_root_without_writing_to_it() {
    let mut f = fixture(true);
    let user = f.prefix.join(USER);
    import(
        &mut f,
        "override",
        &[(
            "Override.pak",
            &pak("Public/GustavX/asset.lsf", b"override"),
        )],
    );
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId":plan["id"]}),
    );
    let moved = user.with_extension("original");
    fs::rename(&user, &moved).unwrap();
    put(&user.join("Mods/Override.pak"), b"other directory");
    f.reopen();
    let args = json!({"installationId":f.game_id});
    expect_code(&err(&mut f.workspace, "restore", args), "TargetUnavailable");
    assert_eq!(read(&user.join("Mods/Override.pak")), b"other directory");
    assert!(moved.join("Mods/Override.pak").exists());
}

#[test]
fn package_dependencies_precede_priority_in_the_generated_order() {
    const MASTER: &str = "aabbccdd-0123-4567-890a-112233445566";
    let mut f = fixture(true);
    let live = f.prefix.join(USER).join(LSX);
    put(&live, BASE);
    let dependent = format!(
        r#"<save><node id="ModuleInfo"><attribute id="Name" value="Dependent"/><attribute id="Folder" value="Dependent"/><attribute id="UUID" value="{UUID}"/></node><node id="Dependencies"><children><node id="ModuleShortDesc"><attribute id="UUID" value="{MASTER}"/></node></children></node></save>"#
    );
    let master = format!(
        r#"<save><node id="ModuleInfo"><attribute id="Name" value="Master"/><attribute id="Folder" value="Master"/><attribute id="UUID" value="{MASTER}"/></node></save>"#
    );
    import(
        &mut f,
        "dependent",
        &[(
            "Dependent.pak",
            &pak("Mods/Dependent/meta.lsx", dependent.as_bytes()),
        )],
    );
    import(
        &mut f,
        "master",
        &[(
            "Master.pak",
            &pak("Mods/Master/meta.lsx", master.as_bytes()),
        )],
    );
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId":plan["id"]}),
    );
    let lsx = fs::read_to_string(live).unwrap();
    assert!(lsx.find(MASTER).unwrap() < lsx.find(UUID).unwrap());
}

#[test]
fn native_build_uses_xdg_user_data_even_with_a_proton_directory_present() {
    const CHILD: &str = "MARDUK_BG3_NATIVE_USER_TEST";
    let Some(xdg) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "native_build_uses_xdg_user_data_even_with_a_proton_directory_present",
            ])
            .env(CHILD, temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let user = std::path::Path::new(&xdg).join("Larian Studios/Baldur's Gate 3");
    fs::create_dir_all(&user).unwrap();
    let mut f = SteamFixture::new(
        "baldursgate3",
        1086940,
        "Baldur's Gate 3",
        "bin/bg3",
        false,
        Some(USER),
    );
    proton_fixture::script(&f.game.join("bin/bg3"), "exit 0");
    let package = pak("Public/GustavX/asset.lsf", b"override");
    import(&mut f, "override", &[("Override.pak", &package)]);
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId":plan["id"]}),
    );
    assert_eq!(read(&user.join("Mods/Override.pak")), package);
    assert!(!f.prefix.join(USER).join("Mods/Override.pak").exists());
    ok(
        &mut f.workspace,
        "restore",
        json!({"installationId":f.game_id}),
    );
    assert!(!user.join("Mods/Override.pak").exists());
}

#[test]
fn restore_retains_the_game_rewritten_profile_and_restores_the_original() {
    let mut f = fixture(true);
    let root = f.prefix.join(USER);
    let live = root.join(LSX);
    put(&live, BASE);
    let meta = format!(
        r#"<save><node id="ModuleInfo"><attribute id="Name" value="Listed"/><attribute id="Folder" value="TestModule"/><attribute id="UUID" value="{UUID}"/></node></save>"#
    );
    import(
        &mut f,
        "listed",
        &[(
            "Listed.pak",
            &pak("Mods/TestModule/meta.lsx", meta.as_bytes()),
        )],
    );
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId":plan["id"]}),
    );
    let replacement = live.with_extension("tmp");
    put(&replacement, b"game rewrite");
    fs::rename(replacement, &live).unwrap();
    f.reopen();
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({"installationId":f.game_id}),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert_eq!(read(&live), BASE);
    assert!(
        restored["operation"]["retainedFiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| {
                entry["role"] == "user_data"
                    && entry["path"].as_str().is_some_and(|path| {
                        fs::read(path).is_ok_and(|bytes| bytes == b"game rewrite")
                    })
            })
    );
}

#[test]
fn a_second_installation_cannot_bind_the_same_native_user_data_root() {
    const CHILD: &str = "MARDUK_BG3_SHARED_USER_TEST";
    let Some(xdg) = std::env::var_os(CHILD) else {
        let temp = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "a_second_installation_cannot_bind_the_same_native_user_data_root",
            ])
            .env(CHILD, temp.path())
            .env("XDG_DATA_HOME", temp.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let user = std::path::Path::new(&xdg).join("Larian Studios/Baldur's Gate 3");
    fs::create_dir_all(&user).unwrap();
    let mut f = SteamFixture::new(
        "baldursgate3",
        1086940,
        "Baldur's Gate 3",
        "bin/bg3",
        false,
        None,
    );
    script(&f.game.join("bin/bg3"), "exit 0");
    let package = pak("Public/GustavX/asset.lsf", b"first override");
    import(&mut f, "first", &[("Override.pak", &package)]);
    let args = deploy_args(&mut f);
    let plan = ok(&mut f.workspace, "deploy_preview", args);
    ok(
        &mut f.workspace,
        "deploy_apply",
        json!({"planId": plan["id"]}),
    );

    let client = f.temp.path().join("Steam2");
    let game = client.join("steamapps/common/Baldur's Gate 3");
    script(&game.join("bin/bg3"), "exit 0");
    put(
        &client.join("steamapps/appmanifest_1086940.acf"),
        br#""AppState" { "appid" "1086940" "installdir" "Baldur's Gate 3" }"#,
    );
    let scan = f
        .workspace
        .proof()
        .scan_installations_for("baldursgate3", std::slice::from_ref(&client))
        .unwrap();
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    let [candidate] = scan.candidates.as_slice() else {
        panic!("{scan:?}")
    };
    ok(
        &mut f.workspace,
        "setup",
        json!({"selectionId": candidate.selection_id}),
    );
    let package = pak("Public/GustavX/other.lsf", b"second override");
    import(&mut f, "second", &[("Second.pak", &package)]);
    let args = deploy_args(&mut f);
    let refusal = err(&mut f.workspace, "deploy_preview", args);
    expect_code(&refusal, "Busy");
    assert!(!user.join("Mods/Second.pak").exists());

    // The refusal is scoped to the second installation; the recorded first
    // installation still reopens and restores its own deployment.
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({"installationId": f.game_id}),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    assert!(!user.join("Mods/Override.pak").exists());
}
