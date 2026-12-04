//! One catalog must remain openable by both storage front doors after shared
//! schema ownership was introduced.

use marduk_core::ids::ProfileId;
use marduk_core::recovery::Journal;
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_storage::Catalog;
use marduk_storage::operation_journal::OperationJournal;
use marduk_storage::private_views::{CaptureOutput, NewPrivateView, PrivateViewStore};
use rusqlite::Connection;
use tempfile::TempDir;

fn root(id: u8) -> RootIdentity {
    RootIdentity::from_adapter_evidence(NativeIdentity::Windows {
        volume_serial: 71,
        file_id: [id; 16],
        creation_100ns: 201,
    })
}

fn revision(catalog: &mut Catalog) -> marduk_core::ids::ProfileRevision {
    let selected = catalog.selected_profile(1).unwrap().unwrap();
    catalog.snapshot(ProfileId::new(selected)).unwrap().revision
}

fn seed(catalog: &mut Catalog) -> marduk_core::ids::ProfileId {
    catalog.proof_seed_installation();
    if let Some(selected) = catalog.selected_profile(1).unwrap() {
        return ProfileId::new(selected);
    }
    let view = catalog.create_profile(1, "Default", &[]).unwrap();
    ProfileId::new(view.header.id)
}

fn launch(profile_id: u64) -> NewPrivateView {
    NewPrivateView {
        installation_id: 1,
        locator: "/game".into(),
        installation: root(1),
        data: root(2),
        game_key: "skyrim_se".to_owned(),
        profile_id,
        revision: [3; 32],
        mode: "linux_private_view".to_owned(),
        executable_kind: "game".to_owned(),
        executable: "/game/SkyrimSE.exe".into(),
        working_directory: "/game".into(),
        game_root: "/game".into(),
        data_root: "/game/Data".into(),
        output_directory: "/app/profiles/1/output".into(),
        runtime: None,
        runtime_hash: None,
        steam_route: None,
        binding: Vec::new(),
        archive_seal: None,
    }
}

fn capture(role: &str, path: &str, byte: u8) -> CaptureOutput {
    CaptureOutput {
        role: role.to_owned(),
        path: path.to_owned(),
        identity: NativeIdentity::Windows {
            volume_serial: 71,
            file_id: [byte; 16],
            creation_100ns: 201,
        },
        sha256: [byte; 32],
        len: u64::from(byte),
    }
}

#[test]
fn capture_receipt_and_flag_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let profile = {
        let mut catalog = Catalog::open(dir.path()).unwrap();
        seed(&mut catalog)
    };
    let mut store = PrivateViewStore::open(dir.path()).unwrap();
    let empty = store.create(&launch(profile.get()), &[]).unwrap().0;
    store
        .mark_captured(empty, &[])
        .expect("an empty capture still records the flag");
    let populated = store.create(&launch(profile.get()), &[]).unwrap().0;
    let data = capture("data", "textures/a.dds", 9);
    let settings = capture("plugin_settings", "plugins.txt", 10);
    store
        .mark_captured(populated, &[settings.clone(), data.clone()])
        .unwrap();

    // The launch is already captured, so the flag update affects no row and
    // the write fails. The receipt insert must roll back with it; a partial
    // receipt would let List report a file the flag never committed.
    let late = capture("data", "textures/late.dds", 11);
    assert!(store.mark_captured(populated, &[late]).is_err());
    assert_eq!(
        store.captures(populated).unwrap(),
        vec![data.clone(), settings.clone()]
    );
    drop(store);

    let mut reopened = PrivateViewStore::open(dir.path()).unwrap();
    let empty_record = reopened.get(empty).unwrap().unwrap();
    assert!(empty_record.captured, "an empty capture commits its flag");
    assert!(reopened.captures(empty).unwrap().is_empty());
    let record = reopened.get(populated).unwrap().unwrap();
    assert!(record.captured);
    assert_eq!(reopened.captures(populated).unwrap(), vec![data, settings]);
}

#[test]
fn catalog_and_journal_share_one_schema() {
    let dir: TempDir = tempfile::tempdir().unwrap();

    let mut catalog = Catalog::open(dir.path()).unwrap();
    seed(&mut catalog);
    let first_token = revision(&mut catalog);
    drop(catalog);

    let mut journal = OperationJournal::open(dir.path()).unwrap();
    journal
        .select_verified_installation(std::path::Path::new("synthetic"), &root(1), &root(2))
        .unwrap();
    assert!(journal.root_state(&root(2)).unwrap().pending.is_none());
    drop(journal);

    let mut catalog = Catalog::open(dir.path()).unwrap();
    let profile = seed(&mut catalog);
    assert_eq!(
        revision(&mut catalog),
        first_token,
        "the reopened catalog keeps one profile with its exact token"
    );
    let headers = catalog.profile_headers(1).unwrap();
    assert_eq!(headers.len(), 1, "seeding is idempotent");
    assert_eq!(headers[0].id, profile.get());
    drop(catalog);

    let mut journal = OperationJournal::open(dir.path()).unwrap();
    assert!(journal.root_state(&root(2)).unwrap().pending.is_none());

    let db = Connection::open(dir.path().join("catalog.sqlite3")).unwrap();
    let version: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 22);
}

fn seed_v10(db: &Connection) {
    for sql in [
        include_str!("../migrations/0001_library.sql"),
        include_str!("../migrations/0002_operations.sql"),
        include_str!("../migrations/0003_deployment_mode.sql"),
        include_str!("../migrations/0004_private_views.sql"),
        include_str!("../migrations/0005_usvfs_mode.sql"),
        include_str!("../migrations/0006_launch_binding.sql"),
        include_str!("../migrations/0007_plan_settings.sql"),
        include_str!("../migrations/0008_steam_route.sql"),
        include_str!("../migrations/0009_settings_roles.sql"),
        include_str!("../migrations/v2_recovery_proofs.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch(
        "CREATE TABLE catalog_identity (singleton INTEGER PRIMARY KEY, id BLOB NOT NULL) STRICT;
         INSERT INTO catalog_identity VALUES (1, X'0123456789abcdef0123456789abcdef');
         INSERT INTO installations (id, selected, location, installation, data, game_key)
             VALUES (7, 1, X'00', X'01', X'02', 'skyrim_se');
         INSERT INTO profiles VALUES (13, 7, X'03', 1, 0);
         INSERT INTO profile_selections VALUES (7, 13);
         INSERT INTO mods VALUES (23, X'04');
         UPDATE id_allocator SET high_water = 23 WHERE name = 'mod';
         PRAGMA user_version = 10;",
    )
    .unwrap();
}

fn seed_v15(db: &Connection) {
    seed_v10(db);
    for sql in [
        include_str!("../migrations/0010_file_edits.sql"),
        include_str!("../migrations/0011_game_root.sql"),
        include_str!("../migrations/0012_capture_outputs.sql"),
        include_str!("../migrations/0013_save_changes.sql"),
        include_str!("../migrations/0014_preview_parents.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.pragma_update(None, "user_version", 15).unwrap();
}

#[test]
fn v15_catalog_gains_the_discard_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    seed_v15(&db);
    let tables: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema \
             WHERE type = 'table' AND name = 'plan_preview_discards'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(tables, 0, "the v15 parent format has no discard table");
    drop(db);

    let _journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(path).unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        22
    );
    for table in ["plan_preview_parents", "plan_preview_discards"] {
        let count: i64 = db
            .query_row(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 1, "{table} missing after the v15 upgrade");
    }
}

#[test]
fn v10_catalog_upgrades_without_replacing_existing_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    seed_v10(&db);
    drop(db);

    let catalog = Catalog::open(dir.path()).unwrap();
    assert_eq!(catalog.selected_profile(7).unwrap(), Some(13));
    let _journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(path).unwrap();
    for (sql, expected) in [
        ("PRAGMA user_version", 22),
        ("SELECT count(*) FROM file_edit_steps", 0),
        (
            "SELECT count(*) FROM mods WHERE id = 23 AND directory_identity = X'04'",
            1,
        ),
        (
            "SELECT count(*) FROM installations WHERE id = 7 AND data = X'02'",
            1,
        ),
        (
            "SELECT count(*) FROM catalog_identity WHERE id = X'0123456789abcdef0123456789abcdef'",
            1,
        ),
        ("SELECT high_water FROM id_allocator WHERE name = 'mod'", 23),
    ] {
        assert_eq!(
            db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap(),
            expected,
            "{sql}"
        );
    }
}

#[test]
fn v11_catalog_keeps_sealed_rows_through_game_root_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    seed_v10(&db);
    db.execute_batch(include_str!("../migrations/0010_file_edits.sql"))
        .unwrap();
    // Opaque evidence sentinels isolate the SQL migration from the journal
    // decoders: no identity, ordinal, backup reference or proof is regenerated.
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA user_version = 11;
         INSERT INTO deployment_plans (id, installation_id, profile_id, revision, installation, data)
             VALUES (31, 7, 13, zeroblob(32), X'01', X'02');
         INSERT INTO plan_intents (rowid, plan_id, ordinal, role, path, parent, leaf,
             source_id, source_path, source_identity, source_sha, source_len, original)
             VALUES (34, 31, 0, 'data', 'a.dds', X'02', 'a.dds',
                     23, 'a.dds', X'05', zeroblob(32), 13, X'00');
         INSERT INTO operations (id, plan_id, installation_id, installation, data, kind, phase)
             VALUES (37, 31, 7, X'01', X'02', 'deploy', 'applying');
         INSERT INTO operation_steps (operation_id, ordinal, target, output, original_observation,
             step_pre_observation, displaced_ref, phase)
             VALUES (37, 0, X'0005', X'06', X'00', X'00', X'07', 'attempting');
         INSERT INTO plan_proofs VALUES (31, zeroblob(32));
         INSERT INTO operation_proofs VALUES (37, X'08', zeroblob(32));
         INSERT INTO displacement_observations VALUES (41, 37, 0, 0, X'07', X'09', 1);
         INSERT INTO root_leases (data, installation, pending_op) VALUES (X'02', X'01', 37);",
    )
    .unwrap();
    drop(db);

    drop(OperationJournal::open(dir.path()).unwrap());
    let db = Connection::open(path).unwrap();
    for (sql, expected) in [
        ("PRAGMA user_version", 22),
        ("SELECT count(*) FROM pragma_foreign_key_check", 0),
        (
            "SELECT count(*) FROM deployment_plans WHERE id = 31 AND profile_id = 13",
            1,
        ),
        (
            "SELECT count(*) FROM plan_intents WHERE rowid = 34 AND plan_id = 31 AND ordinal = 0
          AND role = 'data' AND parent = X'02' AND original = X'00' AND source_identity = X'05'",
            1,
        ),
        (
            "SELECT count(*) FROM operations WHERE id = 37 AND plan_id = 31 AND phase = 'applying'",
            1,
        ),
        (
            "SELECT count(*) FROM operation_steps WHERE operation_id = 37 AND ordinal = 0
          AND target = X'0005' AND output = X'06' AND displaced_ref = X'07'
          AND role = 'data' AND phase = 'attempting'",
            1,
        ),
        (
            "SELECT count(*) FROM plan_proofs WHERE plan_id = 31 AND intents_sha = zeroblob(32)",
            1,
        ),
        (
            "SELECT count(*) FROM operation_proofs WHERE operation_id = 37
          AND location = X'08' AND intents_sha = zeroblob(32)",
            1,
        ),
        (
            "SELECT count(*) FROM displacement_observations WHERE seq = 41 AND operation_id = 37
          AND ordinal = 0 AND reported_ref = X'07' AND evidence = X'09' AND slot_state = 1",
            1,
        ),
        (
            "SELECT count(*) FROM root_leases WHERE data = X'02' AND pending_op = 37",
            1,
        ),
    ] {
        assert_eq!(
            db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap(),
            expected,
            "{sql}"
        );
    }
}

#[test]
fn v12_catalog_keeps_private_view_rows_through_capture_output_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    seed_v10(&db);
    db.execute_batch(include_str!("../migrations/0010_file_edits.sql"))
        .unwrap();
    db.execute_batch(include_str!("../migrations/0011_game_root.sql"))
        .unwrap();
    // Opaque sentinels stand in for the encoded roots, binding and manifest.
    // The v13 script only adds `capture_outputs`; it must not decode or rewrite
    // any of these private-view rows.
    db.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA user_version = 12;
         INSERT INTO private_views
             (id, installation_id, location, installation, data, game_key, profile_id,
              revision, mode, executable_kind, executable, working_directory, game_root,
              data_root, view_root, output_directory, runtime, runtime_hash, launch_state,
              spawn_state, pid, pgid, started_at, exit_observed, cleanup_state,
              cleanup_reason, manifest, captured, created_at, binding, steam_route)
             VALUES (41, 7, X'AA', X'01', X'02', 'skyrim_se', 13, zeroblob(32),
                     'linux_private_view', 'game', X'0A', X'0B', X'0C', X'0D', X'0E',
                     X'0F', NULL, NULL, 'exited', 'failed', NULL, NULL, NULL, 1,
                     'complete', NULL, X'1000', 1, '17', X'0500', NULL);
         INSERT INTO private_view_settings (launch_id, role, source, view, ordinal)
             VALUES (41, 'PluginSettings', X'11', X'12', 0);",
    )
    .unwrap();
    drop(db);

    drop(OperationJournal::open(dir.path()).unwrap());
    let db = Connection::open(path).unwrap();
    for (sql, expected) in [
        ("PRAGMA user_version", 22),
        ("SELECT count(*) FROM pragma_foreign_key_check", 0),
        ("SELECT count(*) FROM capture_outputs", 0),
        (
            "SELECT count(*) FROM pragma_table_info('capture_outputs')",
            6,
        ),
        (
            "SELECT count(*) FROM private_views WHERE id = 41 AND installation_id = 7
          AND profile_id = 13 AND location = X'AA' AND binding = X'0500'
          AND manifest = X'1000' AND captured = 1",
            1,
        ),
        (
            "SELECT count(*) FROM private_view_settings WHERE launch_id = 41
          AND role = 'PluginSettings' AND source = X'11' AND view = X'12' AND ordinal = 0",
            1,
        ),
    ] {
        assert_eq!(
            db.query_row(sql, [], |row| row.get::<_, i64>(0)).unwrap(),
            expected,
            "{sql}"
        );
    }
}

#[cfg(windows)]
#[test]
fn catalog_root_pin_and_native_stage_coexist() {
    let dir: TempDir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    // The catalog's pinned app root shares write, so the stage can bind the
    // same directory while the catalog stays open.
    let stage = marduk_platform::library_stage::NativeStage::open(dir.path())
        .expect("native stage must open beside the catalog root pin");
    drop(stage);
    drop(catalog);
}

#[cfg(windows)]
#[test]
fn catalog_and_journal_open_together() {
    let dir: TempDir = tempfile::tempdir().unwrap();
    let catalog = Catalog::open(dir.path()).unwrap();
    let journal = OperationJournal::open(dir.path()).unwrap();
    drop(journal);
    drop(catalog);
}
