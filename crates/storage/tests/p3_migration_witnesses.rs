//! Upgrade witnesses for the per-title store identity.
//!
//! A catalog written at v17 has verified Steam installations but no recorded
//! app id. These observations are additive; the frozen replay test stays
//! byte-identical.

use marduk_storage::operation_journal::OperationJournal;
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
        21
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
