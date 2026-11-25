//! Production refusal coverage for stage rows the adapter cannot prove. The
//! frozen oracle lives in `library_contract.rs` and is not modified here.
//!
//! The seeded row is unprovable on every volume class: an unqualified volume
//! refuses it through the unavailable adapter, a qualified volume refuses it in
//! the native re-observation. Neither may publish or mutate profile state.

use marduk_core::ids::ProfileId;
use marduk_core::import::{ImportError, ImportId};
use marduk_storage::Catalog;

#[test]
fn production_discard_and_reconcile_leave_unprovable_stage_rows_untouched() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut catalog = Catalog::open(root).expect("open production catalog");
    catalog.proof_seed_installation();
    catalog.create_profile(1, "Fixture", &[]).unwrap();

    assert_eq!(catalog.reconcile().unwrap(), Vec::<ImportId>::new());

    // Seed a row that only a stage adapter could have produced, with evidence
    // no adapter can prove, and check that it is refused.
    {
        let connection = rusqlite::Connection::open(root.join("catalog.sqlite3")).unwrap();
        connection
            .execute(
                "INSERT INTO imports \
                 (id, profile_id, expected_revision, target, display_name, state, owner, archive_sha) \
                 VALUES (42, 1, zeroblob(32), 'append', 'Orphan', 'prepared', x'01', ?1)",
                [vec![0_u8; 32]],
            )
            .unwrap();
    }

    let id = ImportId::try_from_u64(42).unwrap();
    assert!(matches!(
        catalog.discard_import(id),
        Err(ImportError::StageUnavailable | ImportError::StageChanged)
    ));
    assert_eq!(catalog.reconcile().unwrap(), Vec::<ImportId>::new());
    assert!(!root.join("revisions").join("42").exists());

    let connection = rusqlite::Connection::open(root.join("catalog.sqlite3")).unwrap();
    let (state, result_revision): (String, Option<Vec<u8>>) = connection
        .query_row(
            "SELECT state, result_revision FROM imports WHERE id = 42",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_ne!(state, "committed");
    assert_eq!(result_revision, None);

    let installed: i64 = connection
        .query_row(
            "SELECT count(*) FROM imports WHERE state = 'committed'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(installed, 0);

    let named = catalog.named_profile(ProfileId::new(1)).unwrap();
    assert_eq!(
        Some(named.snapshot.revision),
        catalog
            .selected_profile(1)
            .unwrap()
            .map(|_| catalog.profile_token(ProfileId::new(1)).unwrap())
    );
    assert!(named.snapshot.members.is_empty());
}
