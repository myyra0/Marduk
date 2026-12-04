#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_games::features::re_engine::pak::{
    hash_filepath, ENTRY_SIZE_V4, HASH_OFFSET_V4, PAK_HEADER_SIZE, PAK_MAGIC,
};
use marduk_games::GameTarget;
use marduk_workspace::{Code, Workspace};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use support::{err, expect_code, ok};
use zip_fixture::{ClassicZip, Record};

const RE2_ID: &str = "resident_evil_2";
const RE2_STEAM: u32 = 883710;
const RE2_EXE: &str = "re2.exe";
const MAIN_PAK: &str = "re_chunk_000.pak";
const REPAIR_RECORD: &str = ".mm_pak_restore.json";
const HASH_START: usize = PAK_HEADER_SIZE + HASH_OFFSET_V4;
const LOOSE_PATHS: [&str; 2] = ["natives/STM/test.tex.34", "dinput8.dll"];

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
    out.extend_from_slice(&marduk_games::features::re_engine::tex::TEX_MAGIC.to_le_bytes());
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
    let mut offset = (marduk_games::features::re_engine::tex::V10_HEADER_SIZE
        + (mip_count as usize) * 16) as u64;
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
    for &(hl, hu) in entries {
        let mut entry = vec![0u8; ENTRY_SIZE_V4];
        entry[HASH_OFFSET_V4..HASH_OFFSET_V4 + 4].copy_from_slice(&hl.to_le_bytes());
        entry[HASH_OFFSET_V4 + 4..HASH_OFFSET_V4 + 8].copy_from_slice(&hu.to_le_bytes());
        out.extend_from_slice(&entry);
    }
    out.extend_from_slice(trailing_payload);
    out
}

fn fake_wrapper(bin: &Path) -> PathBuf {
    let path = bin.join("bwrap");
    fs::create_dir_all(bin).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{PROBE_OK_AND_RUN}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn set_native_launch_proof(workspace: &mut Workspace, wrapper: PathBuf) {
    workspace.proof().set_game_target(GameTarget::Native);
    workspace.proof().set_view_wrapper(wrapper);
    workspace.proof().set_settings_roles(Vec::new());
}

fn patched(original: &[u8]) -> Vec<u8> {
    let mut bytes = original.to_vec();
    bytes[HASH_START..HASH_START + 8].fill(0);
    bytes
}

fn loose_present(root: &Path) -> bool {
    LOOSE_PATHS
        .iter()
        .any(|relative| root.join(relative).exists())
}

fn hash_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unprivileged() -> bool {
    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skip: root can bypass archive mode bits");
        return false;
    }
    true
}

fn await_exit(workspace: &mut Workspace, launch_id: &str) {
    for _ in 0..400 {
        let status = ok(workspace, "launch_status", json!({ "launchId": launch_id }));
        if status["launch"]["state"] == "exited" {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("proof child did not exit");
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
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("Steam");
        let steamapps = client.join("steamapps");
        let game = steamapps.join("common").join(RE2_ID);
        put(&game.join(RE2_EXE), b"#!/bin/sh\nexit 0\n");
        fs::set_permissions(game.join(RE2_EXE), fs::Permissions::from_mode(0o755)).unwrap();
        put(
            &steamapps.join(format!("appmanifest_{RE2_STEAM}.acf")),
            format!(r#""AppState" {{ "appid" "{RE2_STEAM}" "installdir" "{RE2_ID}" }}"#).as_bytes(),
        );
        let pak_original = synthetic_pak_v4_with_payload(
            &[
                hash_filepath("natives/stm/test.tex.34"),
                hash_filepath("natives/x64/test.tex.10"),
            ],
            b"PAK_PAYLOAD_BODY",
        );
        put(&game.join(MAIN_PAK), &pak_original);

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

    fn import_records(&mut self, zip_name: &str, mod_name: &str, records: &[Record<'_>]) -> Value {
        let archive = self.temp.path().join(zip_name);
        fs::write(&archive, ClassicZip::new(records).bytes).unwrap();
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
        let members: Vec<String> = imported["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|member| member["id"].as_str().unwrap().to_owned())
            .collect();
        ok(
            &mut self.workspace,
            "order",
            json!({ "atRevision": imported["revision"], "memberIds": members }),
        )
    }

    fn import_texture(&mut self) -> Value {
        self.import_records(
            "texture.zip",
            "Texture",
            &[Record::file(
                b"Mod/natives/x64/test.tex.10",
                &synthetic_v10_tex(10, 1, b"PIXELDATA"),
            )],
        )
    }

    fn import_plain(&mut self) -> Value {
        self.import_records(
            "plain.zip",
            "Plain",
            &[Record::file(b"dinput8.dll", b"dinput8-proxy-bytes")],
        )
    }

    fn deploy_preview(&mut self, ordered: &Value) -> Value {
        ok(
            &mut self.workspace,
            "deploy_preview",
            json!({
                "atRevision": ordered["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        )
    }

    fn launch_preview(&mut self, ordered: &Value) -> Value {
        ok(
            &mut self.workspace,
            "launch_preview",
            json!({
                "installationId": self.installation_id,
                "atRevision": ordered["revision"],
                "executable": { "kind": "game" },
            }),
        )
    }

    fn with_wrapper(&mut self) -> PathBuf {
        let wrapper = fake_wrapper(&self.temp.path().join("bin"));
        set_native_launch_proof(&mut self.workspace, wrapper.clone());
        wrapper
    }

    fn seed_launch_row(&self, launch_id: &str, pak_rel: &str, original: &[u8], offset: u64) {
        let digest: [u8; 32] = Sha256::digest(original).into();
        Connection::open(self.app.join("catalog.sqlite3"))
            .unwrap()
            .execute(
                "INSERT INTO binary_patches \
                 (scope_kind, scope_id, pak_rel, expected_sha256, offset, original, \
                  replacement, reviewed_len, file_identity) \
                 VALUES ('launch', ?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
                params![
                    launch_id.parse::<i64>().unwrap(),
                    pak_rel,
                    digest.as_slice(),
                    i64::try_from(offset).unwrap(),
                    &original[offset as usize..offset as usize + 8],
                    &[0u8; 8][..],
                    i64::try_from(original.len()).unwrap(),
                ],
            )
            .unwrap();
    }

    fn seed_mirror(&self, pak_rel: &str, original: &[u8], offset: u64) {
        let hash = &original[offset as usize..offset as usize + 8];
        let digest: [u8; 32] = Sha256::digest(original).into();
        let manifest = json!({
            "paks": { pak_rel: { offset.to_string(): hash_hex(hash) } },
            "builds": { pak_rel: {
                "reviewed_len": original.len(),
                "sha256": hash_hex(&digest),
            } },
        });
        fs::write(
            self.game.join(REPAIR_RECORD),
            serde_json::to_vec_pretty(&manifest).unwrap(),
        )
        .unwrap();
    }

    fn reopen(&mut self) {
        self.workspace = Workspace::open(&self.app).unwrap();
    }

    fn deploy_rows(&self) -> i64 {
        Connection::open(self.app.join("catalog.sqlite3"))
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM binary_patches WHERE scope_kind = 'deploy'",
                [],
                |row| row.get(0),
            )
            .unwrap()
    }

    fn launch_rows(&self, launch_id: &str) -> i64 {
        Connection::open(self.app.join("catalog.sqlite3"))
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM binary_patches WHERE scope_kind = 'launch' AND scope_id = ?1",
                [launch_id.parse::<i64>().unwrap()],
                |row| row.get(0),
            )
            .unwrap()
    }
}

#[test]
fn legacy_preview_with_archive_effects_requires_a_seal() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    Connection::open(fixture.app.join("catalog.sqlite3"))
        .unwrap()
        .execute(
            "DELETE FROM archive_reviews WHERE plan_id = ?1",
            [plan["id"].as_str().unwrap().parse::<i64>().unwrap()],
        )
        .unwrap();

    let error = err(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    expect_code(&error, "StalePlan");
    assert_eq!(
        fs::read(fixture.game.join(MAIN_PAK)).unwrap(),
        fixture.pak_original
    );
    assert!(!loose_present(&fixture.game));
    assert_eq!(fixture.deploy_rows(), 0);
}

#[test]
fn deploy_apply_refuses_a_second_archive_scope() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    fixture.with_wrapper();
    let launch = fixture.launch_preview(&ordered);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();
    fixture.seed_launch_row(&launch_id, "extra.pak", &[0x41; 16], 0);

    let error = err(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    expect_code(&error, "Busy");
    assert_eq!(
        fs::read(fixture.game.join(MAIN_PAK)).unwrap(),
        fixture.pak_original
    );
    assert!(!loose_present(&fixture.game));
}

#[test]
fn truncated_patched_slot_skips_and_manual_repair_heals_after_length_restored() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    let applied = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(applied["phase"], "completed", "{applied}");
    let pak = fixture.game.join(MAIN_PAK);
    let patched_bytes = patched(&fixture.pak_original);
    assert_eq!(fs::read(&pak).unwrap(), patched_bytes);
    assert!(fixture.deploy_rows() > 0);
    assert!(fixture.game.join(REPAIR_RECORD).exists());

    // Truncated below the reviewed prefix but still holding the patched slot.
    let truncated = patched_bytes[..HASH_START + 8].to_vec();
    fs::write(&pak, &truncated).unwrap();
    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed", "{restored}");
    assert_eq!(fs::read(&pak).unwrap(), truncated);
    assert_eq!(fixture.deploy_rows(), 0, "journal rows retire");
    let mirror: Value =
        serde_json::from_slice(&fs::read(fixture.game.join(REPAIR_RECORD)).unwrap()).unwrap();
    assert!(
        mirror["paks"][MAIN_PAK][HASH_START.to_string()].is_string(),
        "a short archive keeps its mirror entry: {mirror}"
    );

    fs::write(&pak, &patched_bytes).unwrap();
    let healed = fixture
        .workspace
        .re_pak_restore_for(fixture.installation_id.parse::<u64>().unwrap())
        .unwrap();
    assert!(healed > 0);
    assert_eq!(fs::read(&pak).unwrap(), fixture.pak_original);
    assert!(!fixture.game.join(REPAIR_RECORD).exists());
}

#[test]
fn shorter_self_consistent_build_skips_and_keeps_the_mirror_until_settled() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    let pak = fixture.game.join(MAIN_PAK);
    let shorter =
        synthetic_pak_v4_with_payload(&[hash_filepath("natives/stm/test.tex.34")], b"SHORT");
    assert!(shorter.len() < fixture.pak_original.len());
    fs::write(&pak, &shorter).unwrap();

    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed", "{restored}");
    assert_eq!(fs::read(&pak).unwrap(), shorter);
    assert_eq!(fixture.deploy_rows(), 0);
    let mirror: Value =
        serde_json::from_slice(&fs::read(fixture.game.join(REPAIR_RECORD)).unwrap()).unwrap();
    assert!(mirror["paks"][MAIN_PAK][HASH_START.to_string()].is_string());

    fs::write(&pak, &fixture.pak_original).unwrap();
    fixture
        .workspace
        .re_pak_restore_for(fixture.installation_id.parse::<u64>().unwrap())
        .unwrap();
    assert_eq!(fs::read(&pak).unwrap(), fixture.pak_original);
    assert!(!fixture.game.join(REPAIR_RECORD).exists());
}

#[test]
fn full_length_steam_update_skips_and_removes_the_old_mirror_entry() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    let pak = fixture.game.join(MAIN_PAK);
    let updated = synthetic_pak_v4_with_payload(
        &[
            hash_filepath("natives/stm/other_new.tex.34"),
            hash_filepath("natives/stm/test.tex.34"),
        ],
        b"UPDATED_STEAM_PAK_LONGER",
    );
    assert!(updated.len() >= fixture.pak_original.len());
    fs::write(&pak, &updated).unwrap();

    let restored = ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed", "{restored}");
    assert_eq!(fs::read(&pak).unwrap(), updated);
    assert_eq!(fixture.deploy_rows(), 0);
    assert!(!fixture.game.join(REPAIR_RECORD).exists());
}

#[test]
fn read_only_journaled_restore_blocks_and_retries() {
    if !unprivileged() {
        return;
    }
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    let pak = fixture.game.join(MAIN_PAK);
    let patched_bytes = patched(&fixture.pak_original);
    fs::set_permissions(&pak, fs::Permissions::from_mode(0o444)).unwrap();

    let error = err(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );
    expect_code(&error, "Io");
    assert_eq!(fs::read(&pak).unwrap(), patched_bytes);
    assert!(fixture.deploy_rows() > 0);
    assert!(fixture.game.join(REPAIR_RECORD).exists());

    fs::set_permissions(&pak, fs::Permissions::from_mode(0o644)).unwrap();
    let restored = ok(
        &mut fixture.workspace,
        "recover",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(restored["phase"], "completed", "{restored}");
    assert_eq!(fs::read(&pak).unwrap(), fixture.pak_original);
    assert_eq!(fixture.deploy_rows(), 0);
    assert!(!fixture.game.join(REPAIR_RECORD).exists());
}

#[test]
fn manifest_only_manual_repair_blocks_on_an_unreadable_archive_and_retries() {
    if !unprivileged() {
        return;
    }
    let mut fixture = Re2Fixture::new();
    let pak = fixture.game.join(MAIN_PAK);
    let patched = patched(&fixture.pak_original);
    fs::write(&pak, &patched).unwrap();
    fixture.seed_mirror(MAIN_PAK, &fixture.pak_original, HASH_START as u64);
    fs::set_permissions(&pak, fs::Permissions::from_mode(0o444)).unwrap();
    let installation = fixture.installation_id.parse::<u64>().unwrap();

    let error = fixture
        .workspace
        .re_pak_restore_for(installation)
        .unwrap_err();
    assert_eq!(error.code, Code::Io);
    assert_eq!(fs::read(&pak).unwrap(), patched);
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert_eq!(fixture.deploy_rows(), 0);

    fs::set_permissions(&pak, fs::Permissions::from_mode(0o644)).unwrap();
    let restored = fixture.workspace.re_pak_restore_for(installation).unwrap();
    assert!(restored > 0);
    assert_eq!(fs::read(&pak).unwrap(), fixture.pak_original);
    assert!(!fixture.game.join(REPAIR_RECORD).exists());
}

#[test]
fn reopen_between_preview_and_apply_uses_the_stored_seals() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    fixture.reopen();
    let applied = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(applied["phase"], "completed", "{applied}");
    assert_eq!(
        fs::read(fixture.game.join(MAIN_PAK)).unwrap(),
        patched(&fixture.pak_original)
    );
    ok(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": fixture.installation_id }),
    );

    let wrapper = fixture.with_wrapper();
    let launch = fixture.launch_preview(&ordered);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();
    fixture.reopen();
    set_native_launch_proof(&mut fixture.workspace, wrapper);
    let launched = ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": launch_id }),
    );
    assert!(launched["launch"]["pid"].is_u64(), "{launched}");
    await_exit(&mut fixture.workspace, &launch_id);
}

#[test]
fn deploy_replay_after_hook_failure_reports_recorded_status_without_writing() {
    if !unprivileged() {
        return;
    }
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    let pak = fixture.game.join(MAIN_PAK);
    fs::set_permissions(&pak, fs::Permissions::from_mode(0o444)).unwrap();

    let error = err(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    expect_code(&error, "Io");
    let loose = fixture.game.join("natives/STM/test.tex.34");
    let before = fs::metadata(&loose).unwrap();

    let replay = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(replay["phase"], "applying", "{replay}");
    assert_eq!(replay["blocker"]["code"], "Io", "{replay}");
    let after = fs::metadata(&loose).unwrap();
    assert_eq!(
        (before.dev(), before.ino(), before.modified().unwrap()),
        (after.dev(), after.ino(), after.modified().unwrap()),
        "replay must not place the loose file again"
    );

    fs::set_permissions(&pak, fs::Permissions::from_mode(0o644)).unwrap();
    let recovered = ok(
        &mut fixture.workspace,
        "recover",
        json!({ "installationId": fixture.installation_id }),
    );
    assert_eq!(recovered["phase"], "rolled_back", "{recovered}");
    assert!(!loose_present(&fixture.game));
    assert_eq!(fs::read(&pak).unwrap(), fixture.pak_original);
}

#[test]
fn manual_repair_refuses_live_unconfirmed_and_blocked_launches() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    fixture.with_wrapper();
    let launch = fixture.launch_preview(&ordered);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();
    let installation = fixture.installation_id.parse::<u64>().unwrap();
    let pak = fixture.game.join(MAIN_PAK);
    let patched_bytes = patched(&fixture.pak_original);
    fs::write(&pak, &patched_bytes).unwrap();
    fixture.seed_launch_row(
        &launch_id,
        MAIN_PAK,
        &fixture.pak_original,
        HASH_START as u64,
    );
    fixture.seed_mirror(MAIN_PAK, &fixture.pak_original, HASH_START as u64);

    for (spawn, state, cleanup, pid, pgid, started) in [
        ("spawning", "prepared", "pending", None, None, None),
        (
            "spawned",
            "running",
            "pending",
            Some(1),
            Some(1),
            Some("start"),
        ),
        ("previewed", "prepared", "blocked", None, None, None),
        ("failed", "failed", "blocked", None, None, None),
    ] {
        Connection::open(fixture.app.join("catalog.sqlite3"))
            .unwrap()
            .execute(
                "UPDATE private_views SET spawn_state = ?1, launch_state = ?2, \
                 cleanup_state = ?3, pid = ?4, pgid = ?5, started_at = ?6 WHERE id = ?7",
                params![
                    spawn,
                    state,
                    cleanup,
                    pid,
                    pgid,
                    started,
                    launch_id.parse::<i64>().unwrap()
                ],
            )
            .unwrap();
        let error = fixture
            .workspace
            .re_pak_restore_for(installation)
            .unwrap_err();
        assert_eq!(error.code, Code::Busy, "{spawn}/{state}/{cleanup}");
        assert_eq!(fs::read(&pak).unwrap(), patched_bytes);
        let mirror: Value =
            serde_json::from_slice(&fs::read(fixture.game.join(REPAIR_RECORD)).unwrap()).unwrap();
        assert!(
            mirror["paks"][MAIN_PAK][HASH_START.to_string()].is_string(),
            "manual repair removed the mirror entry: {mirror}"
        );
        assert_eq!(fixture.launch_rows(&launch_id), 1);
        assert_eq!(fixture.deploy_rows(), 0);
    }
}

#[test]
fn launch_reapply_settles_an_archive_cut_before_reviewing_again() {
    let mut fixture = Re2Fixture::new();
    let ordered = fixture.import_texture();
    fixture.with_wrapper();
    let launch = fixture.launch_preview(&ordered);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();

    let extra = fixture.game.join("extra.pak");
    let original = vec![0x41u8; 64];
    let mut cut = original.clone();
    cut[16..24].fill(0);
    fs::write(&extra, &cut).unwrap();
    fixture.seed_launch_row(&launch_id, "extra.pak", &original, 16);

    ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(
        fs::read(&extra).unwrap(),
        original,
        "the pre-reservation cut is undone before re-Apply"
    );
    assert_eq!(fixture.launch_rows(&launch_id), 1);
}

#[test]
fn launch_cleanup_with_no_rows_leaves_an_active_deployment_mirror() {
    let mut fixture = Re2Fixture::new();
    let plain = fixture.import_plain();
    fixture.with_wrapper();
    let launch = fixture.launch_preview(&plain);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();
    assert_eq!(fixture.launch_rows(&launch_id), 0);

    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    let applied = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(applied["phase"], "completed", "{applied}");
    let pak = fixture.game.join(MAIN_PAK);
    let patched = patched(&fixture.pak_original);
    assert_eq!(fs::read(&pak).unwrap(), patched);
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert!(fixture.deploy_rows() > 0);

    let cleaned = ok(
        &mut fixture.workspace,
        "launch_cleanup",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(cleaned["cleanup"]["state"], "complete", "{cleaned}");
    assert_eq!(
        fs::read(&pak).unwrap(),
        patched,
        "launch cleanup must not settle the deployment's archive edits"
    );
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert!(fixture.deploy_rows() > 0);
}

#[test]
fn launch_status_reconcile_with_no_rows_leaves_an_active_deployment_mirror() {
    let mut fixture = Re2Fixture::new();
    let plain = fixture.import_plain();
    fixture.with_wrapper();
    let launch = fixture.launch_preview(&plain);
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "launch_apply",
        json!({ "launchId": launch_id }),
    );
    await_exit(&mut fixture.workspace, &launch_id);
    assert_eq!(fixture.launch_rows(&launch_id), 0);

    let ordered = fixture.import_texture();
    let plan = fixture.deploy_preview(&ordered);
    let applied = ok(
        &mut fixture.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(applied["phase"], "completed", "{applied}");
    let pak = fixture.game.join(MAIN_PAK);
    let patched = patched(&fixture.pak_original);
    assert_eq!(fs::read(&pak).unwrap(), patched);
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert!(fixture.deploy_rows() > 0);

    let status = ok(
        &mut fixture.workspace,
        "launch_status",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(status["launch"]["state"], "exited", "{status}");
    assert_eq!(
        fs::read(&pak).unwrap(),
        patched,
        "reconcile must not settle the deployment's archive edits"
    );
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert!(fixture.deploy_rows() > 0);

    let cleaned = ok(
        &mut fixture.workspace,
        "launch_cleanup",
        json!({ "launchId": launch_id }),
    );
    assert_eq!(cleaned["cleanup"]["state"], "complete", "{cleaned}");
    assert_eq!(fs::read(&pak).unwrap(), patched);
    assert!(fixture.game.join(REPAIR_RECORD).exists());
    assert!(fixture.deploy_rows() > 0);
}
