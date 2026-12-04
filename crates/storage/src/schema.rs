//! Single owner of the catalog file, connection PRAGMAs, schema migrations and
//! seed rows. Both the library catalog and the operation journal open the same
//! `catalog.sqlite3` through this module.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, TransactionBehavior};

pub(crate) const CATALOG_FILE: &str = "catalog.sqlite3";
pub(crate) const LOCK_FILE: &str = "library.lock";
pub(crate) const JOURNAL_LOCK_FILE: &str = "journal.lock";
/// Cross-client lease taken before the library gate for a deployment or
/// recovery call. It is app-owned; the installation directory is never used as
/// a lock location.
pub(crate) const ROOT_LOCK_FILE: &str = "root.lock";
/// Cross-client lease for private-launch records. It never blocks a physical
/// deployment lease; the two record kinds own different work.
pub(crate) const VIEW_LOCK_FILE: &str = "views.lock";
pub(crate) const MIGRATION_VERSION: i64 = 22;

const BUSY_TIMEOUT: Duration = Duration::from_secs(5);
const SCHEMA_V1: &str = include_str!("../migrations/0001_library.sql");
const SCHEMA_V2: &str = include_str!("../migrations/0002_operations.sql");
const SCHEMA_V3: &str = include_str!("../migrations/0003_deployment_mode.sql");
const SCHEMA_V4: &str = include_str!("../migrations/0004_private_views.sql");
const SCHEMA_V5: &str = include_str!("../migrations/0005_usvfs_mode.sql");
const SCHEMA_V6: &str = include_str!("../migrations/0006_launch_binding.sql");
const SCHEMA_V7: &str = include_str!("../migrations/0007_plan_settings.sql");
/// No statement: version 8 records that the catalog was created for editable
/// profile documents and direct mod folders. It has no conversion from an
/// earlier layout.
const SCHEMA_V8: &str = "-- fresh M2 file-backed layout (no migration statement)";
const SCHEMA_V9: &str = include_str!("../migrations/0008_steam_route.sql");
const SCHEMA_V10: &str = include_str!("../migrations/0009_settings_roles.sql");
const SCHEMA_V11: &str = include_str!("../migrations/0010_file_edits.sql");
const SCHEMA_V12: &str = include_str!("../migrations/0011_game_root.sql");
const SCHEMA_V13: &str = include_str!("../migrations/0012_capture_outputs.sql");
const SCHEMA_V14: &str = include_str!("../migrations/0013_save_changes.sql");
const SCHEMA_V15: &str = include_str!("../migrations/0014_preview_parents.sql");
const SCHEMA_V16: &str = include_str!("../migrations/0015_preview_discards.sql");
const SCHEMA_V17: &str = include_str!("../migrations/0016_openmw_config_bindings.sql");
const SCHEMA_V18: &str = include_str!("../migrations/0017_steam_app_id.sql");
const SCHEMA_V19: &str = include_str!("../migrations/0018_config_writes.sql");
const SCHEMA_V20: &str = include_str!("../migrations/0019_config_write_intent.sql");
const SCHEMA_V21: &str = include_str!("../migrations/0020_user_data_and_tools.sql");
const SCHEMA_V22: &str = include_str!("../migrations/0021_deploy_copy_intents.sql");
/// Additive recovery records that are re-applied on every open. The script
/// must stay idempotent (`IF NOT EXISTS`, guarded copies) because it is not
/// version-gated; the schema version stays at 2.
const RECOVERY_PROOFS: &str = include_str!("../migrations/v2_recovery_proofs.sql");
/// Additive definition records. Idempotent, so a schema-20 catalog gains the
/// table on open without a layout-version change.
const DEFINITION_RECORDS: &str = include_str!("../migrations/installation_definitions.sql");
/// Additive binary patch records. Idempotent, so a schema-20 catalog gains the
/// table on open without a layout-version change.
const BINARY_PATCHES: &str = include_str!("../migrations/binary_patches.sql");
/// Additive archive review seals keyed by deployment plan. Idempotent on
/// schema-20 catalogs.
const ARCHIVE_REVIEWS: &str = include_str!("../migrations/archive_reviews.sql");
/// Additive journaled file-write records. Idempotent, so a schema-20 catalog gains
/// the table on open without a layout-version change.
const DEPLOYED_FILE_WRITES: &str = include_str!("../migrations/deployed_file_writes.sql");
/// Additive GameRoot preview-parent records. Idempotent on schema-20 catalogs.
const GAME_PREVIEW_PARENTS: &str = include_str!("../migrations/game_preview_parents.sql");
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SchemaError {
    /// The file is a catalog written by a layout this build does not own.
    UnsupportedLayout,
    /// Any other refusal, including an I/O or SQLite failure.
    Failed,
}

impl From<rusqlite::Error> for SchemaError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Failed
    }
}

/// Configure, migrate to the current schema and read the PRAGMAs back from the
/// live connection.
///
/// Refuse unsupported layouts before configuration or migration.
pub(crate) fn prepare(connection: &mut Connection) -> Result<[u8; 16], SchemaError> {
    admit_layout(connection)?;
    configure(connection)?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    migrate(&transaction)?;
    transaction.execute_batch(RECOVERY_PROOFS)?;
    transaction.execute_batch(DEFINITION_RECORDS)?;
    transaction.execute_batch(BINARY_PATCHES)?;
    upgrade_binary_patch_evidence(&transaction)?;
    transaction.execute_batch(ARCHIVE_REVIEWS)?;
    upgrade_private_view_archive_seal(&transaction)?;
    transaction.execute_batch(DEPLOYED_FILE_WRITES)?;
    transaction.execute_batch(GAME_PREVIEW_PARENTS)?;
    let id = catalog_id(&transaction)?;
    transaction.commit()?;
    verify_pragmas(connection)?;
    Ok(id)
}

/// Add the reviewed-prefix and native-identity evidence to a binary patch
/// table created before those columns existed. The table is additive and not
/// version-gated, so the upgrade inspects the live columns instead of assuming
/// a schema generation.
fn upgrade_binary_patch_evidence(connection: &Connection) -> Result<(), SchemaError> {
    let mut statement = connection.prepare("PRAGMA table_info(binary_patches)")?;
    let names: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<_, _>>()?;
    drop(statement);
    if !names.iter().any(|name| name == "reviewed_len") {
        connection.execute(
            "ALTER TABLE binary_patches ADD COLUMN reviewed_len INTEGER",
            [],
        )?;
    }
    if !names.iter().any(|name| name == "file_identity") {
        connection.execute(
            "ALTER TABLE binary_patches ADD COLUMN file_identity BLOB",
            [],
        )?;
    }
    Ok(())
}

/// Add the launch archive review seal to a private-view table created before
/// the column existed. The private-view schema is version-gated, so an existing
/// catalog is upgraded in place without changing `user_version`.
fn upgrade_private_view_archive_seal(connection: &Connection) -> Result<(), SchemaError> {
    let mut statement = connection.prepare("PRAGMA table_info(private_views)")?;
    let names: Vec<String> = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<_, _>>()?;
    drop(statement);
    if !names.iter().any(|name| name == "archive_seal") {
        connection.execute("ALTER TABLE private_views ADD COLUMN archive_seal BLOB", [])?;
    }
    Ok(())
}

/// Re-prove the catalog leaf and the pinned root after SQLite opened the
/// pathname itself, and again after [`prepare`] ran on the live connection.
pub(crate) fn verify_pinned(
    root: &Path,
    root_handle: &File,
    catalog: &marduk_platform::PrivateFile,
) -> Result<(), marduk_core::root_identity::RootError> {
    catalog.verify(root_handle)?;
    crate::library::verify_root_path(root, root_handle)
}

/// Whether this file is a catalog this build may own.
///
/// Versions 10 and up are admitted predecessors; version 9 remains refused.
fn admit_layout(connection: &Connection) -> Result<(), SchemaError> {
    let version = user_version(connection)?;
    if (10..=MIGRATION_VERSION).contains(&version) {
        return Ok(());
    }
    if version != 0 {
        return Err(SchemaError::UnsupportedLayout);
    }
    let objects: i64 = connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    if objects != 0 {
        return Err(SchemaError::UnsupportedLayout);
    }
    Ok(())
}

fn catalog_id(transaction: &Connection) -> Result<[u8; 16], SchemaError> {
    let initialized = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name = 'catalog_identity')",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    if !initialized {
        let mut id = [0; 16];
        getrandom::fill(&mut id).map_err(|_| SchemaError::Failed)?;
        transaction.execute_batch(
            "CREATE TABLE catalog_identity (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                id BLOB NOT NULL CHECK (length(id) = 16)
            ) STRICT;",
        )?;
        transaction.execute(
            "INSERT INTO catalog_identity VALUES (1, ?1)",
            [id.as_slice()],
        )?;
    }
    // An initialized catalog with missing or invalid identity is not a new catalog.
    Ok(transaction.query_row(
        "SELECT id FROM catalog_identity WHERE singleton = 1",
        [],
        |row| row.get(0),
    )?)
}

/// Reconfigure an existing connection and re-verify the required PRAGMAs
/// without running migrations or writing seed rows.
pub(crate) fn reconfigure(connection: &Connection) -> Result<(), SchemaError> {
    configure(connection)?;
    verify_pragmas(connection)
}

fn configure(connection: &Connection) -> Result<(), SchemaError> {
    connection.busy_timeout(BUSY_TIMEOUT)?;
    connection.pragma_update(None, "foreign_keys", 1)?;
    connection.pragma_update(None, "synchronous", 2)?;
    // `journal_mode` cannot change inside a transaction; the returned value is
    // the mode SQLite actually selected.
    let _: String =
        connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
    Ok(())
}

fn migrate(connection: &Connection) -> Result<(), SchemaError> {
    let version = user_version(connection)?;
    if version < 0 || version > MIGRATION_VERSION {
        return Err(SchemaError::Failed);
    }

    if version < 1 {
        connection.execute_batch(SCHEMA_V1)?;
    }

    if version < 2 {
        connection.execute_batch(SCHEMA_V2)?;
        connection.pragma_update(None, "user_version", 2)?;
    }

    if version < 3 {
        connection.execute_batch(SCHEMA_V3)?;
        connection.pragma_update(None, "user_version", 3)?;
    }

    if version < 4 {
        connection.execute_batch(SCHEMA_V4)?;
        connection.pragma_update(None, "user_version", 4)?;
    }

    if version < 5 {
        connection.execute_batch(SCHEMA_V5)?;
        connection.pragma_update(None, "user_version", 5)?;
    }

    if version < 6 {
        connection.execute_batch(SCHEMA_V6)?;
        connection.pragma_update(None, "user_version", 6)?;
    }

    if version < 7 {
        connection.execute_batch(SCHEMA_V7)?;
        connection.pragma_update(None, "user_version", 7)?;
    }

    if version < 8 {
        connection.execute_batch(SCHEMA_V8)?;
        connection.pragma_update(None, "user_version", 8)?;
    }

    if version < 9 {
        connection.execute_batch(SCHEMA_V9)?;
        connection.pragma_update(None, "user_version", 9)?;
    }

    if version < 10 {
        connection.execute_batch(SCHEMA_V10)?;
        connection.pragma_update(None, "user_version", 10)?;
    }

    if version < 11 {
        connection.execute_batch(SCHEMA_V11)?;
        connection.pragma_update(None, "user_version", 11)?;
    }

    if version < 12 {
        connection.execute_batch(SCHEMA_V12)?;
        connection.pragma_update(None, "user_version", 12)?;
    }

    if version < 13 {
        connection.execute_batch(SCHEMA_V13)?;
        connection.pragma_update(None, "user_version", 13)?;
    }

    if version < 14 {
        connection.execute_batch(SCHEMA_V14)?;
        connection.pragma_update(None, "user_version", 14)?;
    }

    if version < 15 {
        connection.execute_batch(SCHEMA_V15)?;
        connection.pragma_update(None, "user_version", 15)?;
    }

    if version < 16 {
        connection.execute_batch(SCHEMA_V16)?;
        connection.pragma_update(None, "user_version", 16)?;
    }

    if version < 17 {
        connection.execute_batch(SCHEMA_V17)?;
        connection.pragma_update(None, "user_version", 17)?;
    }

    if version < 18 {
        connection.execute_batch(SCHEMA_V18)?;
        connection.pragma_update(None, "user_version", 18)?;
    }

    if version < 19 {
        connection.execute_batch(SCHEMA_V19)?;
        connection.pragma_update(None, "user_version", 19)?;
    }

    if version < 20 {
        connection.execute_batch(SCHEMA_V20)?;
        connection.pragma_update(None, "user_version", 20)?;
    }
    if version < 21 {
        connection.execute_batch(SCHEMA_V21)?;
        connection.pragma_update(None, "user_version", 21)?;
    }
    if version < 22 {
        connection.execute_batch(SCHEMA_V22)?;
        connection.pragma_update(None, "user_version", 22)?;
    }

    if user_version(connection)? != MIGRATION_VERSION {
        return Err(SchemaError::Failed);
    }
    Ok(())
}

fn verify_pragmas(connection: &Connection) -> Result<(), SchemaError> {
    let foreign_keys: i64 =
        connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    let journal_mode: String =
        connection.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    let synchronous: i64 = connection.pragma_query_value(None, "synchronous", |row| row.get(0))?;
    if foreign_keys != 1 || !journal_mode.eq_ignore_ascii_case("wal") || synchronous != 2 {
        return Err(SchemaError::Failed);
    }
    Ok(())
}

pub(crate) fn user_version(connection: &Connection) -> Result<i64, SchemaError> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(Into::into)
}
