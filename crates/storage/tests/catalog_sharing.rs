//! One catalog must remain openable by both storage front doors after shared
//! schema ownership was introduced.

use marduk_core::ids::ProfileId;
use marduk_core::recovery::Journal;
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_storage::Catalog;
use marduk_storage::operation_journal::OperationJournal;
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
    assert_eq!(version, 11);
}

#[test]
fn v10_catalog_upgrades_without_replacing_existing_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite3");
    let db = Connection::open(&path).unwrap();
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
    drop(db);

    let catalog = Catalog::open(dir.path()).unwrap();
    assert_eq!(catalog.selected_profile(7).unwrap(), Some(13));
    let _journal = OperationJournal::open(dir.path()).unwrap();
    let db = Connection::open(path).unwrap();
    for (sql, expected) in [
        ("PRAGMA user_version", 11),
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
