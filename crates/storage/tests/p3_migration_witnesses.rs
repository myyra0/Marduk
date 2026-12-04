//! Upgrade witnesses for the per-title store identity.
//!
//! A catalog written at v17 has verified Steam installations but no recorded
//! app id. These observations are additive; the frozen replay test stays
//! byte-identical.

use marduk_storage::operation_journal::{BinaryPatchScope, OperationJournal};
use rusqlite::{Connection, OptionalExtension};

fn seed_v17(db: &Connection) {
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
        include_str!("../migrations/0010_file_edits.sql"),
        include_str!("../migrations/0011_game_root.sql"),
        include_str!("../migrations/0012_capture_outputs.sql"),
        include_str!("../migrations/0013_save_changes.sql"),
        include_str!("../migrations/0014_preview_parents.sql"),
        include_str!("../migrations/0015_preview_discards.sql"),
        include_str!("../migrations/0016_openmw_config_bindings.sql"),
    ] {
        db.execute_batch(sql).unwrap();
    }
    db.execute_batch(
        "INSERT INTO installations (id, selected, location, installation, data, game_key, steamapps)
             VALUES (7, 1, X'00', X'01', X'02', 'skyrim_se', X'03');
         INSERT INTO installations (id, selected, location, installation, data, game_key, steamapps)
             VALUES (8, 0, X'04', X'05', X'06', 'morrowind_openmw', X'07');
         INSERT INTO installations (id, selected, location, installation, data, game_key, steamapps)
             VALUES (9, 0, X'08', X'09', X'0a', 'skyrim_se', NULL);
         INSERT INTO installations (id, selected, location, installation, data, game_key, steamapps)
             VALUES (10, 0, X'0b', X'0c', X'0d', 'unknown_game', X'0e');
         PRAGMA user_version = 17;",
    )
    .unwrap();
}

fn app_id(db: &Connection, installation: i64) -> Option<i64> {
    db.query_row(
        "SELECT steam_app_id FROM installations WHERE id = ?1",
        [installation],
        |row| row.get::<_, Option<i64>>(0),
    )
    .optional()
    .unwrap()
    .flatten()
}

#[test]
fn v17_steam_rows_gain_their_historical_app_id() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    seed_v17(&db);
    drop(db);

    let _journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(&path).unwrap();
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        22
    );
    assert_eq!(app_id(&db, 7), Some(489_830));
    assert_eq!(app_id(&db, 8), Some(22_320));
    assert_eq!(
        app_id(&db, 9),
        None,
        "a manual registration never gains a library id"
    );
    assert_eq!(
        app_id(&db, 10),
        None,
        "a key outside the built-in list records no guessed id"
    );
}

#[test]
fn schema_22_gains_archive_reviews_and_private_view_seal() {
    let dir = tempfile::tempdir().unwrap();
    drop(OperationJournal::open(dir.path()).unwrap());
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    db.pragma_update(None, "foreign_keys", 0).unwrap();
    // A schema-22 catalog from before the review tables existed.
    db.execute_batch(
        "DROP TABLE archive_reviews;
         ALTER TABLE private_views DROP COLUMN archive_seal;
         INSERT INTO private_views
             (id, installation_id, location, installation, data, game_key, profile_id,
              revision, mode, executable_kind, executable, working_directory, game_root,
              data_root, output_directory, launch_state, spawn_state, cleanup_state,
              manifest, created_at)
             VALUES (1, 1, X'00', X'01', X'02', 'skyrim_se', 1, zeroblob(32),
                     'linux_private_view', 'game', X'00', X'00', X'00', X'00', X'00',
                     'prepared', 'previewed', 'pending', X'00000000', 'now');",
    )
    .unwrap();
    drop(db);

    let _journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(&path).unwrap();
    let has_reviews: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema \
             WHERE type = 'table' AND name = 'archive_reviews')",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(has_reviews);
    let columns: Vec<String> = db
        .prepare("PRAGMA table_info(private_views)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(columns.iter().any(|name| name == "archive_seal"));
    let seal: Option<Vec<u8>> = db
        .query_row(
            "SELECT archive_seal FROM private_views WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(seal, None, "a legacy private view reads with no seal");
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        22,
        "the additive archive tables must not renumber the catalog"
    );
}

#[test]
fn binary_patch_rows_gain_reviewed_evidence_and_keep_legacy_bytes() {
    let dir = tempfile::tempdir().unwrap();
    drop(OperationJournal::open(dir.path()).unwrap());
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
    // A schema-22 catalog from before the evidence columns existed.
    db.execute_batch(
        "DROP TABLE binary_patches;
         CREATE TABLE binary_patches (
             id INTEGER PRIMARY KEY AUTOINCREMENT CHECK (id > 0),
             scope_kind TEXT NOT NULL CHECK (scope_kind IN ('deploy', 'launch')),
             scope_id INTEGER NOT NULL CHECK (scope_id > 0),
             pak_rel TEXT NOT NULL,
             expected_sha256 BLOB NOT NULL CHECK (length(expected_sha256) = 32),
             offset INTEGER NOT NULL CHECK (offset >= 0),
             original BLOB NOT NULL,
             replacement BLOB NOT NULL,
             UNIQUE (scope_kind, scope_id, pak_rel, offset)
         ) STRICT;
         INSERT INTO binary_patches
             (scope_kind, scope_id, pak_rel, expected_sha256, offset, original, replacement)
             VALUES ('deploy', 1, 're_chunk_000.pak', zeroblob(32), 16, X'0102030405060708', zeroblob(8));",
    )
    .unwrap();
    drop(db);

    let mut journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(&path).unwrap();
    let columns: Vec<String> = db
        .prepare("PRAGMA table_info(binary_patches)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(columns.iter().any(|name| name == "reviewed_len"));
    assert!(columns.iter().any(|name| name == "file_identity"));
    assert_eq!(
        db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        22,
        "the additive evidence must not renumber the catalog"
    );
    drop(db);

    let rows = journal
        .binary_patches_for(BinaryPatchScope::Deploy, 1)
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].original, vec![1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(rows[0].reviewed_len, None);
    assert_eq!(rows[0].file_identity, None);
}
