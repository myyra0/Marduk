#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_games::GameTarget;
use marduk_games::features::re_engine::pak::{
    ENTRY_SIZE_V4, HASH_OFFSET_V4, PAK_HEADER_SIZE, PAK_MAGIC, hash_filepath,
};
use marduk_games::features::re_engine::tex::{TEX_MAGIC, V10_HEADER_SIZE, V34_HEADER_SIZE};
use marduk_workspace::{Code, Workspace};
use rusqlite::Connection;
use serde_json::{Value, json};
use support::{err, expect_code, ok, read};
use zip_fixture::{ClassicZip, Record};

const RE2_ID: &str = "resident_evil_2";
const RE2_STEAM: u32 = 883710;
const RE2_EXE: &str = "re2.exe";

const PROBE_OK_AND_RUN: &str = r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *"exit 0"*) exit 0;;
  *)
    for arg in "$@"; do last="$arg"; done
    exec "$last"
    ;;
esac"#;

fn put(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn synthetic_v10_tex(extension: u32, mip_count: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&TEX_MAGIC.to_le_bytes());
    out.extend_from_slice(&extension.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.extend_from_slice(&64u16.to_le_bytes());
    out.push(1);
    out.push(0);
    out.push(mip_count);
    out.push(1);
    out.extend_from_slice(&71u32.to_le_bytes());
    out.extend_from_slice(&(-1i32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), V10_HEADER_SIZE);

    let mut offset = (V10_HEADER_SIZE + (mip_count as usize) * 16) as u64;
    for _ in 0..mip_count {
        out.extend_from_slice(&offset.to_le_bytes());
        out.extend_from_slice(&256u32.to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        offset += payload.len() as u64;
    }
    out.extend_from_slice(payload);
    out
}

fn synthetic_pak_v4_with_payload(entries: &[(u32, u32)], trailing_payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&PAK_MAGIC.to_le_bytes());
    out.push(4);
    out.push(0);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(out.len(), PAK_HEADER_SIZE);

    for &(hl, hu) in entries {
        let mut entry = vec![0u8; ENTRY_SIZE_V4];
        entry[HASH_OFFSET_V4..HASH_OFFSET_V4 + 4].copy_from_slice(&hl.to_le_bytes());
        entry[HASH_OFFSET_V4 + 4..HASH_OFFSET_V4 + 8].copy_from_slice(&hu.to_le_bytes());
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(trailing_payload);
    out
}

fn fake_wrapper(bin: &Path, body: &str) -> PathBuf {
    let path = bin.join("bwrap");
    fs::create_dir_all(bin).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

struct Re2Fixture {
    temp: tempfile::TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
    installation_id: String,
    pak_original: Vec<u8>,
}

impl Re2Fixture {
    fn new(beta_key: Option<&str>) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let steamapps = client.join("steamapps");
        let game = steamapps.join("common").join(RE2_ID);
        put(&game.join(RE2_EXE), b"#!/bin/sh\nexit 0\n");
        fs::set_permissions(game.join(RE2_EXE), fs::Permissions::from_mode(0o755)).unwrap();

        let manifest = match beta_key {
            Some(key) => format!(
                r#""AppState" {{ "appid" "{RE2_STEAM}" "installdir" "{RE2_ID}" "UserConfig" {{ "BetaKey" "{key}" }} }}"#
            ),
            None => format!(r#""AppState" {{ "appid" "{RE2_STEAM}" "installdir" "{RE2_ID}" }}"#),
        };
        put(
            &steamapps.join(format!("appmanifest_{RE2_STEAM}.acf")),
            manifest.as_bytes(),
        );

        let stm_hash = hash_filepath("natives/stm/test.tex.34");
        let x64_hash = hash_filepath("natives/x64/test.tex.10");
        let pak_original =
            synthetic_pak_v4_with_payload(&[stm_hash, x64_hash], b"PAK_PAYLOAD_BODY");
        put(&game.join("re_chunk_000.pak"), &pak_original);

        let mut workspace = Workspace::open(&app).unwrap();
        let scan = workspace
            .proof()
            .scan_installations_for(RE2_ID, &[client])
            .unwrap();
        assert!(scan.issues.is_empty(), "{:?}", scan.issues);
        let [candidate] = scan.candidates.as_slice() else {
            panic!("expected one Steam candidate, got {scan:?}");
        };
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": candidate.selection_id }),
        );
        let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();
        Self {
            temp,
            app,
            game,
            workspace,
            installation_id,
            pak_original,
        }
    }

    fn import_mod(&mut self, tex_bytes: &[u8]) -> Value {
        let archive = self.temp.path().join("re2-mod.zip");
        let zip = ClassicZip::new(&[
            Record::file(b"Mod/natives/x64/test.tex.10", tex_bytes),
            Record::file(b"dinput8.dll", b"dinput8-proxy-bytes"),
            Record::file(b"autorun.LUA", b"print('hello')"),
        ]);
        fs::write(&archive, zip.bytes).unwrap();
        let status = ok(&mut self.workspace, "status", json!({}));
        let prepared = ok(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": status["profile"]["id"],
                "at": status["profile"]["revision"],
                "target": { "kind": "append", "name": "RE2 Mod" },
            }),
        );
        let imported = ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        );
        let member_id = imported["members"][0]["id"].as_str().unwrap().to_owned();
        ok(
            &mut self.workspace,
            "order",
            json!({
                "atRevision": imported["revision"],
                "memberIds": [member_id],
            }),
        )
    }

    fn pak_entry_hash(&self, entry_index: usize) -> Vec<u8> {
        let pak = read(&self.game.join("re_chunk_000.pak"));
        let start = PAK_HEADER_SIZE + entry_index * ENTRY_SIZE_V4 + HASH_OFFSET_V4;
        pak[start..start + 8].to_vec()
    }
}

#[test]
fn linux_hardlink_deploy_and_restore_convert_tex_place_gameroot_and_patch_pak() {
    let mut fixture = Re2Fixture::new(None);
    let tex_bytes = synthetic_v10_tex(10, 1, b"PIXELDATA");
    let ordered = fixture.import_mod(&tex_bytes);

    let preview = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": ordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    let plan_id = preview["id"].as_str().unwrap().to_owned();
    let op = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan_id }),
    );
    assert_eq!(op["phase"], json!("completed"));

    // Converted v34 texture at natives/STM/test.tex.34 (not natives/x64/test.tex.10)
    let deployed_tex = fixture.game.join("natives/STM/test.tex.34");
    assert!(deployed_tex.is_file());
    assert!(!fixture.game.join("natives/x64/test.tex.10").exists());
    let deployed_bytes = read(&deployed_tex);
    assert_eq!(
        deployed_bytes.len(),
        V34_HEADER_SIZE + 16 + b"PIXELDATA".len()
    );
    assert_eq!(
        u32::from_le_bytes(deployed_bytes[0..4].try_into().unwrap()),
        TEX_MAGIC
    );
    assert_eq!(
        u32::from_le_bytes(deployed_bytes[4..8].try_into().unwrap()),
        34
    );

    // dinput8.dll at game root and lowercase autorun.lua in reframework/autorun/
    assert_eq!(
        read(&fixture.game.join("dinput8.dll")),
        b"dinput8-proxy-bytes"
    );
    assert_eq!(
        read(&fixture.game.join("reframework/autorun/autorun.lua")),
        b"print('hello')"
    );

    // Entry 0 (natives/stm/test.tex.34) zeroed; entry 1 (natives/x64/test.tex.10) untouched
    assert_eq!(fixture.pak_entry_hash(0), vec![0u8; 8]);
    assert_ne!(fixture.pak_entry_hash(1), vec![0u8; 8]);
    assert!(fixture.game.join(".mm_pak_restore.json").is_file());

    // Restore removes deployed files, clears .mm_pak_restore.json, and restores exact PAK bytes
    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert!(!deployed_tex.exists());
    assert!(!fixture.game.join("dinput8.dll").exists());
    assert!(
        !fixture
            .game
            .join("reframework/autorun/autorun.lua")
            .exists()
    );
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original
    );
}

#[test]
fn non_rt_branch_keeps_x64_tex_v10_and_patches_x64_pak_entry() {
    let mut fixture = Re2Fixture::new(Some("dx11_non-rt"));
    let tex_bytes = synthetic_v10_tex(10, 1, b"PIXELDATA");
    let ordered = fixture.import_mod(&tex_bytes);

    let preview = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": ordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );

    assert_eq!(
        read(&fixture.game.join("natives/x64/test.tex.10")),
        tex_bytes
    );
    assert!(!fixture.game.join("natives/STM/test.tex.34").exists());
    // Entry 1 (x64) zeroed; entry 0 (stm) untouched
    assert_ne!(fixture.pak_entry_hash(0), vec![0u8; 8]);
    assert_eq!(fixture.pak_entry_hash(1), vec![0u8; 8]);

    ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original
    );
}

#[test]
fn private_view_launch_mounts_transformed_files_patches_pak_and_restores_on_cleanup() {
    let mut fixture = Re2Fixture::new(None);
    let tex_bytes = synthetic_v10_tex(10, 1, b"PIXELDATA");
    let ordered = fixture.import_mod(&tex_bytes);

    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    fixture.workspace.proof().set_settings_roles(Vec::new());

    // Keep child alive briefly so we can inspect active launch state before exit
    let flag = fixture.temp.path().join("launched.txt");
    let script = format!("#!/bin/sh\nprintf ok > '{}'\nsleep 0.25\n", flag.display());
    fs::write(fixture.game.join(RE2_EXE), script).unwrap();
    fs::set_permissions(
        fixture.game.join(RE2_EXE),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();

    let intent = ok(
        &mut fixture.workspace,
        "launch_preview",
        json!({
            "installationId": fixture.installation_id,
            "atRevision": ordered["revision"],
            "executable": { "kind": "game" },
        }),
    );
    let launch_id = intent["launchId"].as_str().unwrap().to_owned();

    ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": launch_id }),
    );

    let view_root = fixture.app.join("views").join(&launch_id).join("root");
    assert_eq!(read(&view_root.join("dinput8.dll")), b"dinput8-proxy-bytes");
    let view_tex = read(&view_root.join("natives/STM/test.tex.34"));
    assert_eq!(u32::from_le_bytes(view_tex[4..8].try_into().unwrap()), 34);
    assert_eq!(
        read(&view_root.join("reframework/autorun/autorun.lua")),
        b"print('hello')"
    );
    assert!(!view_root.join("natives/x64/test.tex.10").exists());

    // Both game root PAK and private view PAK are zeroed during active launch
    assert_eq!(fixture.pak_entry_hash(0), vec![0u8; 8]);
    let view_pak = read(&view_root.join("re_chunk_000.pak"));
    let start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
    assert_eq!(&view_pak[start..start + 8], &[0u8; 8]);

    for _ in 0..400 {
        let status = ok(
            &mut fixture.workspace,
            "launch_status",
            json!({ "launchId": launch_id }),
        );
        if status["launch"]["state"] == json!("exited") {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    let cleaned = ok(
        &mut fixture.workspace,
        "launch_cleanup",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    // Exact PAK bytes restored and failsafe manifest removed
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original
    );
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());
    // PAK was not falsely captured as a newly-created output
    assert!(
        !fixture
            .app
            .join("profiles/1/output/re_chunk_000.pak")
            .exists()
    );
}

#[test]
fn re_pak_restore_heals_stranded_zeroed_pak_from_failsafe_manifest() {
    let mut fixture = Re2Fixture::new(None);

    // Manually zero entry 0 in re_chunk_000.pak and write .mm_pak_restore.json
    let pak_path = fixture.game.join("re_chunk_000.pak");
    let mut patched = fixture.pak_original.clone();
    let offset = PAK_HEADER_SIZE + HASH_OFFSET_V4;
    let orig_hex: String = patched[offset..offset + 8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    patched[offset..offset + 8].fill(0);
    fs::write(&pak_path, &patched).unwrap();

    let manifest = json!({
        "paks": {
            "re_chunk_000.pak": {
                offset.to_string(): orig_hex
            }
        }
    });
    fs::write(
        fixture.game.join(".mm_pak_restore.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let restored_count = fixture.workspace.re_pak_restore().unwrap();
    assert_eq!(restored_count, 1);
    assert_eq!(read(&pak_path), fixture.pak_original);
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());

    // Calling again when clean is a safe 0-count no-op
    assert_eq!(fixture.workspace.re_pak_restore().unwrap(), 0);
}

#[test]
fn re_pak_restore_refuses_titles_without_re_pak_restore_capability() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let game = temp.path().join("Skyrim Special Edition");
    fs::create_dir_all(game.join("Data")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    let mut workspace = Workspace::open(&app).unwrap();
    ok(&mut workspace, "setup", json!({ "gameDir": game }));

    let err = workspace.re_pak_restore().unwrap_err();
    assert_eq!(err.code, Code::UnsupportedTarget);
}

#[test]
fn spawn_refusal_and_spawning_reconcile_restore_pak_patches() {
    let mut fixture = Re2Fixture::new(None);
    let tex_bytes = synthetic_v10_tex(10, 1, b"PIXELDATA");
    let ordered = fixture.import_mod(&tex_bytes);

    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_view_wrapper(wrapper.clone());
    fixture.workspace.proof().set_settings_roles(Vec::new());

    // 1. Spawn refusal: preview succeeds, then wrapper disappears before spawn_route.
    let intent = ok(
        &mut fixture.workspace,
        "launch_preview",
        json!({
            "installationId": fixture.installation_id,
            "atRevision": ordered["revision"],
            "executable": { "kind": "game" },
        }),
    );
    let failed_launch_id = intent["launchId"].as_str().unwrap().to_owned();
    fs::remove_file(&wrapper).unwrap();

    let refusal = err(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": failed_launch_id }),
    );
    assert_ne!(refusal["code"], json!("Ok"));
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original,
        "spawn failure must immediately roll back PAK patches"
    );
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());

    let cleaned = ok(
        &mut fixture.workspace,
        "launch_cleanup",
        json!({ "launchId": failed_launch_id }),
    );
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    // 2. Crash during Spawning: simulate active launch interrupted at spawn_state = 'spawning',
    // reopen Workspace, and verify reconcile via launch_status restores the PAK immediately.
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let intent2 = ok(
        &mut fixture.workspace,
        "launch_preview",
        json!({
            "installationId": fixture.installation_id,
            "atRevision": ordered["revision"],
            "executable": { "kind": "game" },
        }),
    );
    let crashed_launch_id = intent2["launchId"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": crashed_launch_id }),
    );
    assert_eq!(fixture.pak_entry_hash(0), vec![0u8; 8]);

    {
        let conn = Connection::open(fixture.app.join("catalog.sqlite3")).unwrap();
        conn.execute(
            "UPDATE private_views SET spawn_state = 'spawning', pid = NULL, pgid = NULL, started_at = NULL WHERE id = ?1",
            [crashed_launch_id.parse::<i64>().unwrap()],
        )
        .unwrap();
    }

    let mut reopened = Workspace::open(&fixture.app).unwrap();
    let status = ok(
        &mut reopened,
        "launch_status",
        json!({ "launchId": crashed_launch_id }),
    );
    assert_eq!(status["launch"]["state"], json!("failed"));
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original,
        "reconcile of interrupted Spawning launch must restore PAK bytes"
    );
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());
    let _ = expect_code;
}
