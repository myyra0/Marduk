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
        let (ordered, _) = self.import_zip_records(
            "re2-mod.zip",
            "RE2 Mod",
            &[
                Record::file(b"Mod/natives/x64/test.tex.10", tex_bytes),
                Record::file(b"dinput8.dll", b"dinput8-proxy-bytes"),
                Record::file(b"autorun.LUA", b"print('hello')"),
            ],
        );
        ordered
    }

    fn import_zip_records(
        &mut self,
        zip_name: &str,
        mod_name: &str,
        records: &[Record<'_>],
    ) -> (Value, (String, u64)) {
        let archive = self.temp.path().join(zip_name);
        let zip = ClassicZip::new(records);
        fs::write(&archive, zip.bytes).unwrap();
        let status = ok(&mut self.workspace, "status", json!({}));
        let prepared = ok(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": status["profile"]["id"],
                "at": status["profile"]["revision"],
                "target": { "kind": "append", "name": mod_name },
            }),
        );
        let imported = ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        );
        let member = imported["members"].as_array().unwrap().last().unwrap();
        let member_id = member["id"].as_str().unwrap().to_owned();
        let mod_id = member["modId"].as_str().unwrap().parse::<u64>().unwrap();
        let mut all_members: Vec<String> = imported["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["id"].as_str().unwrap().to_owned())
            .collect();
        if !all_members.contains(&member_id) {
            all_members.push(member_id.clone());
        }
        let ordered = ok(
            &mut self.workspace,
            "order",
            json!({
                "atRevision": imported["revision"],
                "memberIds": all_members,
            }),
        );
        (ordered, (member_id, mod_id))
    }

    fn pak_entry_hash(&self, entry_index: usize) -> Vec<u8> {
        let pak = read(&self.game.join("re_chunk_000.pak"));
        let start = PAK_HEADER_SIZE + entry_index * ENTRY_SIZE_V4 + HASH_OFFSET_V4;
        pak[start..start + 8].to_vec()
    }
}

#[test]
fn file_index_and_export_show_the_routed_texture_with_its_original_source() {
    let mut fixture = Re2Fixture::new(None);
    fixture.import_mod(&synthetic_v10_tex(10, 1, b"PIXELS"));
    let status = ok(&mut fixture.workspace, "status", json!({}));
    let index = ok(
        &mut fixture.workspace,
        "file_index",
        json!({
            "installationId": fixture.installation_id,
            "profileId": status["profile"]["id"],
        }),
    );
    let rows = index["loose"].as_array().unwrap();
    assert!(
        rows.iter().any(|row| {
            row["target"]["path"] == "natives/STM/test.tex.34"
                && row["winner"]["source"] == "natives/x64/test.tex.10"
        }),
        "{rows:?}"
    );
    assert!(
        !rows
            .iter()
            .any(|row| row["target"]["path"] == "natives/x64/test.tex.10")
    );
    let output = fixture.temp.path().join("export");
    fs::create_dir(&output).unwrap();
    let export = ok(
        &mut fixture.workspace,
        "file_map_export",
        json!({ "scope": index["scope"], "outputDir": output }),
    );
    let map: Value =
        serde_json::from_slice(&read(Path::new(export["path"].as_str().unwrap()))).unwrap();
    assert!(map["files"].as_array().unwrap().iter().any(|row| {
        row["target"]["path"] == "natives/STM/test.tex.34"
            && row["winner"]["source"] == "natives/x64/test.tex.10"
    }));
    assert!(!fixture.game.join("natives").exists());
    assert!(
        !fixture
            .app
            .join("profiles")
            .join(status["profile"]["id"].as_str().unwrap())
            .join("re_transforms")
            .exists()
    );
}

#[test]
fn deploy_apply_refuses_an_edited_texture_behind_a_reviewed_conversion() {
    let mut fixture = Re2Fixture::new(None);
    let original = synthetic_v10_tex(10, 1, b"OLD_PIXELS");
    let replacement = synthetic_v10_tex(10, 1, b"NEW_PIXELS");
    let (ordered, (_, mod_id)) = fixture.import_zip_records(
        "transform.zip",
        "Transform",
        &[Record::file(b"Mod/natives/x64/test.tex.10", &original)],
    );
    let plan = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": ordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    let source = fixture
        .app
        .join("mods")
        .join(mod_id.to_string())
        .join("natives/x64/test.tex.10");
    put(&source, &replacement);
    fixture.workspace = Workspace::open(&fixture.app).unwrap();
    let error = err(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(error["code"], "StalePlan");
    assert!(!fixture.game.join("natives/STM/test.tex.34").exists());
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        fixture.pak_original
    );
    let fresh = ok(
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
        json!({ "planId": fresh["id"] }),
    );
    assert!(read(&fixture.game.join("natives/STM/test.tex.34")).ends_with(b"NEW_PIXELS"));
}

#[test]
fn routed_file_override_selects_the_original_source_from_the_collision() {
    let mut fixture = Re2Fixture::new(None);
    let (_, (source_member, source_mod)) = fixture.import_zip_records(
        "old.zip",
        "Old texture",
        &[Record::file(
            b"Mod/natives/x64/test.tex.10",
            &synthetic_v10_tex(10, 1, b"PINNED_PIXELS"),
        )],
    );
    let (_, (native_member, _)) = fixture.import_zip_records(
        "new.zip",
        "Native texture",
        &[Record::file(b"Mod/natives/STM/test.tex.34", b"NATIVE")],
    );
    let status = ok(&mut fixture.workspace, "status", json!({}));
    let index = ok(
        &mut fixture.workspace,
        "file_index",
        json!({
            "installationId": fixture.installation_id,
            "profileId": status["profile"]["id"],
        }),
    );
    let [row] = index["loose"].as_array().unwrap().as_slice() else {
        panic!("expected a single routed conflict: {index}");
    };
    assert_eq!(row["target"]["path"], "natives/STM/test.tex.34");
    assert_eq!(row["candidates"].as_array().unwrap().len(), 2);
    assert_eq!(row["winner"]["memberId"], native_member);
    let rule = ok(
        &mut fixture.workspace,
        "file_mutation_preview",
        json!({
            "scope": index["scope"],
            "changes": [{
                "kind": "set_override",
                "target": row["target"],
                "origin": {
                    "memberId": source_member, "modId": source_mod.to_string(),
                    "source": "natives/x64/test.tex.10",
                },
            }],
        }),
    );
    ok(
        &mut fixture.workspace,
        "file_mutation_apply",
        json!({ "installationId": fixture.installation_id, "planId": rule["planId"] }),
    );
    let status = ok(&mut fixture.workspace, "status", json!({}));
    let plan = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": status["profile"]["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    assert_eq!(plan["files"][0]["winner"], source_member);
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert!(read(&fixture.game.join("natives/STM/test.tex.34")).ends_with(b"PINNED_PIXELS"));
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

#[test]
fn retargeted_entries_merge_by_member_priority_across_and_within_mods() {
    let mut fixture = Re2Fixture::new(None);
    let stm_foo_hash = hash_filepath("natives/stm/foo.tex.34");
    let pak_original = synthetic_pak_v4_with_payload(&[stm_foo_hash], b"PAK_BODY");
    put(&fixture.game.join("re_chunk_000.pak"), &pak_original);

    let low_v10 = synthetic_v10_tex(10, 1, b"LOW_V10_");
    let high_v34 = b"HIGH_V34_BYTES";

    let (_, (m_x64, _)) = fixture.import_zip_records(
        "mod-x64.zip",
        "Mod X64",
        &[Record::file(b"Mod/natives/x64/foo.tex.10", &low_v10)],
    );
    let (ordered, (m_stm, _)) = fixture.import_zip_records(
        "mod-stm.zip",
        "Mod STM",
        &[Record::file(b"Mod/natives/STM/foo.tex.34", high_v34)],
    );

    // 1. Mod STM (higher priority) beats Mod X64 on deploy and launch.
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
    assert_eq!(read(&fixture.game.join("natives/STM/foo.tex.34")), high_v34);
    assert_eq!(fixture.pak_entry_hash(0), vec![0u8; 8]);
    ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(read(&fixture.game.join("re_chunk_000.pak")), pak_original);

    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    fixture.workspace.proof().set_settings_roles(Vec::new());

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
    assert_eq!(read(&view_root.join("natives/STM/foo.tex.34")), high_v34);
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
    ok(
        &mut fixture.workspace,
        "launch_cleanup",
        json!({ "launchId": launch_id }),
    );

    // 2. Reorder so Mod X64 is higher priority -> converted v34 wins over Mod STM.
    let reordered = ok(
        &mut fixture.workspace,
        "order",
        json!({
            "atRevision": ordered["revision"],
            "memberIds": [m_stm, m_x64],
        }),
    );
    let preview2 = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": reordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": preview2["id"] }),
    );
    let deployed = read(&fixture.game.join("natives/STM/foo.tex.34"));
    assert_eq!(u32::from_le_bytes(deployed[4..8].try_into().unwrap()), 34);
    assert!(deployed.ends_with(b"LOW_V10_"));
    ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );

    // 3. Single mod shipping both natives/x64/foo.tex.10 and natives/STM/foo.tex.34
    // merges cleanly (native RT file wins without InvalidPath).
    let mut same_mod_fixture = Re2Fixture::new(None);
    put(
        &same_mod_fixture.game.join("re_chunk_000.pak"),
        &pak_original,
    );
    let (same_ordered, _) = same_mod_fixture.import_zip_records(
        "dual-branch.zip",
        "Dual Branch Mod",
        &[
            Record::file(b"Mod/natives/x64/foo.tex.10", &low_v10),
            Record::file(b"Mod/natives/STM/foo.tex.34", high_v34),
        ],
    );
    let same_preview = ok(
        &mut same_mod_fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": same_ordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    ok(
        &mut same_mod_fixture.workspace,
        "deploy_apply",
        json!({ "planId": same_preview["id"] }),
    );
    assert_eq!(
        read(&same_mod_fixture.game.join("natives/STM/foo.tex.34")),
        high_v34
    );
}

#[test]
fn stale_re_transforms_do_not_shadow_live_mod_files_across_previews() {
    let mut fixture = Re2Fixture::new(None);
    let stale_v10 = synthetic_v10_tex(10, 1, b"STALE_V10_PAYLOAD");
    let (ordered, (_, mod_id)) = fixture.import_zip_records(
        "stale-test.zip",
        "Stale Test Mod",
        &[Record::file(b"Mod/natives/x64/test.tex.10", &stale_v10)],
    );

    // Preview once (stages re_transforms/.../natives/STM/test.tex.34), do NOT apply.
    let _first_preview = ok(
        &mut fixture.workspace,
        "deploy_preview",
        json!({
            "atRevision": ordered["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );

    // Replace mod contents on disk with pre-converted natives/STM/test.tex.34.
    let mod_root = fixture.app.join("mods").join(mod_id.to_string());
    fs::remove_file(mod_root.join("natives/x64/test.tex.10")).unwrap();
    let live_v34 = b"LIVE_V34_REPLACEMENT_BYTES";
    put(&mod_root.join("natives/STM/test.tex.34"), live_v34);

    // Re-preview and apply: must deploy live_v34, never stale re_transforms bytes.
    let second_preview = ok(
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
        json!({ "planId": second_preview["id"] }),
    );

    assert_eq!(
        read(&fixture.game.join("natives/STM/test.tex.34")),
        live_v34
    );
}

#[test]
fn dlc_pak_archives_are_scanned_and_invalidated_on_deploy_and_launch() {
    let mut fixture = Re2Fixture::new(None);
    let dlc_hash = hash_filepath("natives/stm/dlc_asset.tex.34");
    let dlc_pak_original = synthetic_pak_v4_with_payload(&[dlc_hash], b"DLC_PAK_BODY");
    let dlc_pak_path = fixture.game.join("dlc/re_dlc_stm_001.pak");
    put(&dlc_pak_path, &dlc_pak_original);

    let tex_bytes = synthetic_v10_tex(10, 1, b"DLC_TEX_DATA");
    let (ordered, _) = fixture.import_zip_records(
        "dlc-mod.zip",
        "DLC Mod",
        &[Record::file(
            b"Mod/natives/x64/dlc_asset.tex.10",
            &tex_bytes,
        )],
    );

    // 1. Deploy + restore patches and restores dlc/re_dlc_stm_001.pak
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
    let offset = PAK_HEADER_SIZE + HASH_OFFSET_V4;
    assert_eq!(
        &read(&dlc_pak_path)[offset..offset + 8],
        &[0u8; 8],
        "DLC PAK entry must be zeroed during deploy"
    );
    ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(read(&dlc_pak_path), dlc_pak_original);
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());

    // 2. Launch + cleanup patches both game root & view_root/root DLC PAK, then restores
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    fixture.workspace.proof().set_settings_roles(Vec::new());

    let flag = fixture.temp.path().join("dlc_launched.txt");
    let script = format!("#!/bin/sh\nprintf ok > '{}'\nsleep 0.2\n", flag.display());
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

    assert_eq!(&read(&dlc_pak_path)[offset..offset + 8], &[0u8; 8]);
    let view_dlc_pak = fixture
        .app
        .join("views")
        .join(&launch_id)
        .join("root/dlc/re_dlc_stm_001.pak");
    assert_eq!(&read(&view_dlc_pak)[offset..offset + 8], &[0u8; 8]);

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
    assert_eq!(read(&dlc_pak_path), dlc_pak_original);
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());
}

#[test]
fn restore_and_launch_cleanup_tolerate_steam_updated_or_deleted_paks() {
    // 1. Steam overwrites patched PAK with a new update while deployed -> restore still succeeds.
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
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": preview["id"] }),
    );
    assert_eq!(fixture.pak_entry_hash(0), vec![0u8; 8]);

    let steam_updated_pak = synthetic_pak_v4_with_payload(
        &[
            hash_filepath("natives/stm/other_new.tex.34"),
            hash_filepath("natives/stm/test.tex.34"),
        ],
        b"UPDATED_STEAM_PAK",
    );
    put(&fixture.game.join("re_chunk_000.pak"), &steam_updated_pak);

    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert!(!fixture.game.join("natives/STM/test.tex.34").exists());
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        steam_updated_pak
    );

    // 1b. Steam replaces PAK with a new archive whose slot at offset 0 happens to be zeroed
    // (`expected_sha256` mismatch protects Steam's archive from having old hash bytes written).
    put(
        &fixture.game.join("re_chunk_000.pak"),
        &fixture.pak_original,
    );
    let preview_sha = ok(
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
        json!({ "planId": preview_sha["id"] }),
    );
    let steam_zero_slot_pak =
        synthetic_pak_v4_with_payload(&[(0, 0), hash_filepath("natives/stm/other.tex.34")], b"NEW");
    put(&fixture.game.join("re_chunk_000.pak"), &steam_zero_slot_pak);
    let restored_sha = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored_sha["operation"]["phase"], json!("completed"));
    assert_eq!(
        read(&fixture.game.join("re_chunk_000.pak")),
        steam_zero_slot_pak,
        "expected_sha256 mismatch must prevent overwriting Steam's new PAK"
    );
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());

    // 2. Steam deletes patched PAK while launched -> launch_cleanup still succeeds cleanly.
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_AND_RUN);
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    fixture.workspace.proof().set_settings_roles(Vec::new());

    put(
        &fixture.game.join("re_chunk_000.pak"),
        &fixture.pak_original,
    );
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
    fs::remove_file(fixture.game.join("re_chunk_000.pak")).unwrap();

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
    assert!(!fixture.game.join(".mm_pak_restore.json").exists());

    // 3. re_pak_restore heals remaining zeroed PAK even when an earlier entry in
    // .mm_pak_restore.json is missing or Steam-modified.
    let pak_b_path = fixture.game.join("dlc/re_dlc_stm_002.pak");
    let pak_b_original =
        synthetic_pak_v4_with_payload(&[hash_filepath("natives/stm/test.tex.34")], b"PAK_B");
    let offset = PAK_HEADER_SIZE + HASH_OFFSET_V4;
    let orig_hex: String = pak_b_original[offset..offset + 8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    let mut pak_b_zeroed = pak_b_original.clone();
    pak_b_zeroed[offset..offset + 8].fill(0);
    put(&pak_b_path, &pak_b_zeroed);

    let manifest = json!({
        "paks": {
            "re_chunk_000.pak": {
                offset.to_string(): orig_hex
            },
            "dlc/re_dlc_stm_002.pak": {
                offset.to_string(): orig_hex
            }
        }
    });
    fs::write(
        fixture.game.join(".mm_pak_restore.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let healed = fixture.workspace.re_pak_restore().unwrap();
    assert_eq!(healed, 1);
    assert_eq!(read(&pak_b_path), pak_b_original);
}
