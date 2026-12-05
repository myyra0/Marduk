//! A catalog written by the previous layout is refused intact.
//!
//! The fixture is built with raw SQLite, not with the current opener: opening
//! the tree's own catalog would only prove that the opener accepts what it
//! created. The v7 shape carries a marker row and a recognizable table so any
//! migration, reseed or rewrite is observable afterwards.

use std::any::type_name_of_val;
use std::fs;
use std::path::Path;

use marduk_core::import::ImportError;
use marduk_storage::Catalog;
use rusqlite::{Connection, OpenFlags};

/// Recognizable bytes stored only in the previous layout's table.
const MARKER: &[u8] = b"m2-v7-previous-layout-marker\x00\xff\x01";
const PREVIOUS_SCHEMA_VERSION: i64 = 7;

fn build_previous_catalog(root: &Path) {
    let path = root.join("catalog.sqlite3");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE catalog_identity (
                 singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                 id BLOB NOT NULL CHECK (length(id) = 16)
             ) STRICT;
             INSERT INTO catalog_identity VALUES (1, zeroblob(16));
             CREATE TABLE profiles (
                 id INTEGER PRIMARY KEY,
                 revision INTEGER NOT NULL
             ) STRICT;
             INSERT INTO profiles VALUES (1, 42);
             CREATE TABLE previous_layout_marker (
                 singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                 body BLOB NOT NULL
             ) STRICT;
             -- Parents the additive recovery-proof script references, so the
             -- current opener sees a complete previous layout.
             CREATE TABLE deployment_plans (id INTEGER PRIMARY KEY);
             CREATE TABLE operations (id INTEGER PRIMARY KEY);
             CREATE TABLE operation_steps (
                 operation_id INTEGER NOT NULL,
                 ordinal INTEGER NOT NULL,
                 PRIMARY KEY (operation_id, ordinal)
             );",
        )
        .unwrap();
    connection
        .execute(
            "INSERT INTO previous_layout_marker VALUES (1, ?1)",
            [MARKER],
        )
        .unwrap();
    connection
        .pragma_update(None, "user_version", PREVIOUS_SCHEMA_VERSION)
        .unwrap();
    drop(connection);
}

fn read_entries(catalog: &Path) -> (i64, Vec<(String, i64)>, Vec<u8>, i64) {
    let connection =
        Connection::open_with_flags(catalog, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    let names: Vec<(String, String)> = {
        let mut statement = connection
            .prepare(
                "SELECT type, name FROM sqlite_schema \
                 WHERE name NOT LIKE 'sqlite_%' ORDER BY name",
            )
            .unwrap();
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let entries: Vec<(String, i64)> = names
        .into_iter()
        .map(|(kind, name)| {
            let count = if kind == "table" {
                connection
                    .query_row(
                        &format!("SELECT count(*) FROM \"{}\"", name.replace('"', "\"\"")),
                        [],
                        |row| row.get(0),
                    )
                    .unwrap_or(-1)
            } else {
                0
            };
            (format!("{kind}:{name}"), count)
        })
        .collect();
    let marker: Vec<u8> = connection
        .query_row(
            "SELECT body FROM previous_layout_marker WHERE singleton = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let revision: i64 = connection
        .query_row("SELECT revision FROM profiles WHERE id = 1", [], |row| {
            row.get(0)
        })
        .unwrap();
    (version, entries, marker, revision)
}

#[test]
fn previous_catalog_is_refused_without_modification() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("catalog");
    fs::create_dir(&root).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    }
    build_previous_catalog(&root);

    let catalog = root.join("catalog.sqlite3");
    let before_bytes = fs::read(&catalog).unwrap();
    let (version, entries, marker, revision) = read_entries(&catalog);
    assert_eq!(version, PREVIOUS_SCHEMA_VERSION);
    assert_eq!(marker, MARKER);
    assert_eq!(revision, 42);
    assert!(
        entries
            .iter()
            .any(|(name, _)| name == "table:previous_layout_marker"),
        "the fixture carries the previous layout's marker table"
    );

    // The real catalog entry point is the oracle: it must refuse a previous
    // nonempty layout rather than migrate, reseed or adopt it.
    let refusal = match Catalog::open(&root) {
        Ok(_) => panic!("the current opener accepted a previous catalog layout"),
        Err(refusal) => refusal,
    };
    assert_eq!(
        type_name_of_val(&refusal),
        "marduk_core::import::ImportError",
        "the refusal is a typed import error, not a panic or a bare string"
    );
    assert_eq!(
        refusal,
        ImportError::UnsupportedCatalog,
        "a previous catalog layout is reported as an unsupported catalog, not an I/O failure"
    );

    // The exact bytes and the SQLite entries are unchanged: no migration, no
    // profile seed, no marker or table rewrite.
    assert_eq!(
        fs::read(&catalog).unwrap(),
        before_bytes,
        "the refused catalog file was modified"
    );
    assert!(
        !root.join("catalog.sqlite3-wal").exists(),
        "a refused open must not configure the old catalog into WAL"
    );
    assert!(
        !root.join("catalog.sqlite3-shm").exists(),
        "a refused open must not create shared-memory bookkeeping"
    );
    let (after_version, after_entries, after_marker, after_revision) = read_entries(&catalog);
    assert_eq!(after_version, version);
    assert_eq!(after_entries, entries);
    assert_eq!(after_marker, MARKER);
    assert_eq!(after_revision, revision);
}

#[test]
fn version_nine_catalog_is_refused_without_modification() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("catalog");
    fs::create_dir(&root).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let path = root.join("catalog.sqlite3");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE previous_layout_marker (
                 singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                 body BLOB NOT NULL
             ) STRICT;
             INSERT INTO previous_layout_marker VALUES (1, x'7639');",
        )
        .unwrap();
    connection.pragma_update(None, "user_version", 9).unwrap();
    drop(connection);
    let before = fs::read(&path).unwrap();
    let refusal = match Catalog::open(&root) {
        Ok(_) => panic!("a version 9 catalog is refused"),
        Err(refusal) => refusal,
    };
    assert_eq!(
        refusal,
        ImportError::UnsupportedCatalog,
        "a version 9 catalog is reported as an unsupported catalog, not an I/O failure"
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    let check = Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let version: i64 = check
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(version, 9);
}

#[test]
fn retired_generated_file_backups_are_refused_intact() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("catalog");
    drop(Catalog::open(&root).unwrap());
    let path = root.join("catalog.sqlite3");
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS deployed_file_writes (
                id INTEGER PRIMARY KEY,
                operation_id INTEGER NOT NULL,
                role TEXT NOT NULL,
                path TEXT NOT NULL,
                original_bytes BLOB,
                written_sha256 BLOB NOT NULL
             ) STRICT;
             INSERT INTO deployed_file_writes
             VALUES (1, 1, 'game_root', 'Game/marduk.me3', x'707265696d616765', zeroblob(32));",
        )
        .unwrap();
    drop(connection);
    let before = fs::read(&path).unwrap();

    assert!(matches!(
        Catalog::open(&root),
        Err(ImportError::UnsupportedCatalog)
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
}
