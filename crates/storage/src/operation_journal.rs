//! SQLite operation journal for deployment and restore recovery.
//!
//! This store owns durable plans, the exclusive per-root lease, operation and
//! step phases, and committed generations in the existing `catalog.sqlite3`.
//! Evidence uses checked encodings. Native locators are kept separately from
//! effect identities and are not diagnostic or wire values.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::path::{Path, PathBuf};

use marduk_core::deployment::{
    BoundTarget, DeployError, DeploymentMode, DeploymentPlan, DeploymentSettings, FileIntent,
    GenerationId, IntentPayload, OperationId, OperationKind, OperationStatus, Phase, PlanId,
    PreState, SettingsDigest, SettingsPayload, SettingsRecord, SettingsRoots, SourceRef,
};
use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::recovery::{
    Artifact, BackupRef, BackupSlot, CapturePhase, CaptureRecord, CaptureSource, Claim, Evidence,
    Finalize, GenerationRecord, Journal, Observation, PreImage, PreparedStep, RootState, StageRef,
    StepDirection, StepOutput, StepPhase, StepRecord, StepSpec, matches_post, matches_pre,
    matches_step_state,
};
use marduk_core::root_identity::{
    FileMetadata, Fingerprint, NativeIdentity, RootError, RootIdentity, UnsupportedReason,
};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_platform::steam::SettingsPaths;
use marduk_platform::{GateError, WriterGate, WriterGuard};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use sha2::{Digest, Sha256};

mod file_edits;
mod preview_parents;
mod save_changes;
pub use file_edits::{FileEdit, FileEditBinding};
pub use preview_parents::PreviewParent;
pub use save_changes::{
    SaveChangeKind, SaveError, SaveOutcome, SaveOutcomeReason, SaveOutcomeStatus, SavePlanStep,
    validate_save_plan,
};

pub struct OperationJournal {
    root: PathBuf,
    /// Pins the verified app-owned root for this journal's lifetime. The
    /// pathname placement and the leaf/sidecar substitution residual are owned by
    /// `docs/contracts/m1-recovery.md` (catalog file containment).
    _root_handle: File,
    /// Pins the catalog leaf across bootstrap and reopen.
    catalog: marduk_platform::PrivateFile,
    connection: Connection,
    gate: WriterGate,
}

/// The selected installation pair and its authoritative lease state.
///
/// The locator is retained so callers can reopen and re-verify the native
/// pair. It is never a wire value, and it grants no write authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedInstallation {
    pub id: u64,
    pub locator: PathBuf,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    pub game_key: String,
    /// The library that owned the verified Steam manifest, when one was bound.
    pub steamapps: Option<PathBuf>,
    pub steam_app_id: Option<u32>,
    pub pending: Option<OperationStatus>,
    pub active_generation: Option<u64>,
}

/// One persisted installation row, selected or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallationRecord {
    pub id: u64,
    pub locator: PathBuf,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    pub game_key: String,
    pub steamapps: Option<PathBuf>,
    pub steam_app_id: Option<u32>,
    pub selected: bool,
    /// Opaque revision of the recorded binding. A reviewed change is refused
    /// when this token no longer matches the row it was previewed against.
    pub revision: [u8; 32],
}

/// Where a recorded definition was selected from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredDefinitionSource {
    BuiltIn,
    UserLocal,
    VerifiedCache,
}

impl StoredDefinitionSource {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "built_in",
            Self::UserLocal => "user_local",
            Self::VerifiedCache => "verified_cache",
        }
    }

    fn parse(value: &str) -> Result<Self, DeployError> {
        match value {
            "built_in" => Ok(Self::BuiltIn),
            "user_local" => Ok(Self::UserLocal),
            "verified_cache" => Ok(Self::VerifiedCache),
            _ => Err(DeployError::Io),
        }
    }
}

/// The selected definition pin and the admitted document retained beside it.
///
/// The pin is exact identity: source, key and content digest. The locator is
/// only the source revalidation input, and `document` is the bytes admitted at
/// selection, so a later drift or disappearance preserves the last known-good
/// route without adopting the new source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredDefinition {
    pub installation_id: u64,
    pub source: StoredDefinitionSource,
    pub key: String,
    pub sha256: [u8; 32],
    pub locator: Option<PathBuf>,
    pub document: Option<Vec<u8>>,
}

/// The reviewed `openmw.cfg` association of one OpenMW installation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigBinding {
    pub destination: PathBuf,
    pub parent_identity: RootIdentity,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigDocumentEvidence {
    pub identity: NativeIdentity,
    pub len: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigWriteState {
    Pending,
    Confirmed,
    NotApplied,
    Restored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigWriteRecord {
    pub id: u64,
    pub installation_id: u64,
    pub destination: PathBuf,
    pub parent_identity: RootIdentity,
    pub original: Option<ConfigDocumentEvidence>,
    pub output: ConfigDocumentEvidence,
    /// Whether `output` describes an observed staged object. A pre-stage intent
    /// row carries the rendered length and digest but the live pre-image
    /// identity as a placeholder, and is never classified from `output`.
    pub staged: bool,
    /// The destination-side sibling an interrupted stage may have left.
    pub staged_path: Option<PathBuf>,
    /// The retained sibling's own identity, which on Windows differs from the
    /// live original used for reconciliation.
    pub retained: Option<ConfigDocumentEvidence>,
    /// The sibling that holds the displaced pre-image.
    pub retained_path: Option<PathBuf>,
    pub state: ConfigWriteState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryPatchScope {
    Deploy,
    Launch,
}

impl BinaryPatchScope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deploy => "deploy",
            Self::Launch => "launch",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "deploy" => Some(Self::Deploy),
            "launch" => Some(Self::Launch),
            _ => None,
        }
    }
}

/// An outstanding archive-edit scope for one installation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArchiveScope {
    pub kind: BinaryPatchScope,
    pub id: u64,
}

/// One behaviour-generated `Data`/`GameRoot` file write persisted for restore.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeployedFileWriteRecord {
    pub role: RootRole,
    pub path: String,
    pub original_bytes: Option<Vec<u8>>,
    pub written_sha256: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryPatchRecord {
    pub pak_rel: String,
    pub expected_sha256: [u8; 32],
    pub offset: u64,
    pub original: Vec<u8>,
    pub replacement: Vec<u8>,
    /// Reviewed prefix length for a record written with build evidence. Legacy
    /// rows leave this `None` and are decoded by the engine's PAK adapter.
    pub reviewed_len: Option<u64>,
    /// Native identity of the file at record time for a new record.
    pub file_identity: Option<RootIdentity>,
}

/// Game key used by the path-only selection shape. A scanned registration
/// passes its verified key through the metadata call instead.
const DEFAULT_GAME_KEY: &str = "skyrim_se";

impl OperationJournal {
    pub fn installation_tools(
        &self,
        installation: u64,
    ) -> Result<Vec<(u64, String, PathBuf)>, DeployError> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, executable FROM installation_tools WHERE installation_id = ?1 ORDER BY id",
        ).map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(installation)?], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        rows.map(|row| {
            let (id, name, path) = row.map_err(|_| DeployError::Io)?;
            Ok((
                positive(id)?,
                name,
                decode_locator(&path).ok_or(DeployError::Io)?,
            ))
        })
        .collect()
    }

    pub fn add_installation_tool(
        &mut self,
        installation: u64,
        name: &str,
        executable: &Path,
    ) -> Result<u64, DeployError> {
        let _guard = self.gate.try_lock().map_err(gate_error)?;
        self.connection.execute(
            "INSERT INTO installation_tools (installation_id, name, executable) VALUES (?1, ?2, ?3)",
            params![sql_id(installation)?, name, encode_locator(executable)],
        ).map_err(|_| DeployError::Io)?;
        positive(self.connection.last_insert_rowid())
    }

    pub fn user_data(
        &self,
        selected: &SelectedInstallation,
    ) -> Result<Option<(String, PathBuf, RootIdentity)>, DeployError> {
        let row: Option<(String, Vec<u8>, Vec<u8>, Vec<u8>)> = self.connection.query_row(
            "SELECT runtime, location, identity, installation_root FROM installation_user_data WHERE installation_id = ?1",
            [sql_id(selected.id)?],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        ).optional().map_err(|_| DeployError::Io)?;
        row.map(|(runtime, path, identity, installation)| {
            if decode_root(&installation)? != selected.installation {
                return Err(DeployError::TargetUnavailable);
            }
            Ok((
                runtime,
                decode_locator(&path).ok_or(DeployError::Io)?,
                decode_root(&identity)?,
            ))
        })
        .transpose()
    }

    /// Another installation already binding the same verified user-data
    /// directory or identity. Two physical owners would publish into one
    /// profile and restore each other's files.
    pub fn user_data_owner_other_than(
        &self,
        installation: u64,
        path: &Path,
        identity: &RootIdentity,
    ) -> Result<Option<u64>, DeployError> {
        let row: Option<i64> = self
            .connection
            .query_row(
                "SELECT installation_id FROM installation_user_data
                 WHERE installation_id != ?1 AND (location = ?2 OR identity = ?3)
                 LIMIT 1",
                params![
                    sql_id(installation)?,
                    encode_locator(path),
                    encode_root(identity)
                ],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        row.map(positive).transpose()
    }

    pub fn bind_user_data(
        &mut self,
        selected: &SelectedInstallation,
        runtime: &str,
        path: &Path,
        identity: &RootIdentity,
    ) -> Result<(), DeployError> {
        let _guard = self.gate.try_lock().map_err(gate_error)?;
        self.connection
            .execute(
                "INSERT INTO installation_user_data VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    sql_id(selected.id)?,
                    encode_root(&selected.installation),
                    runtime,
                    encode_locator(path),
                    encode_root(identity)
                ],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }
    /// Open (and migrate) the shared catalog under the application data root.
    pub fn open(app_data: &Path) -> Result<Self, DeployError> {
        let root_handle =
            marduk_platform::open_private_directory(app_data).map_err(|_| DeployError::Io)?;
        let library_gate =
            WriterGate::open_at(&root_handle, crate::schema::LOCK_FILE).map_err(gate_error)?;
        let gate = WriterGate::open_at(&root_handle, crate::schema::JOURNAL_LOCK_FILE)
            .map_err(gate_error)?;
        let catalog =
            marduk_platform::open_or_create_private_file(&root_handle, crate::schema::CATALOG_FILE)
                .map_err(|_| DeployError::Io)?;
        let path = catalog.path(&root_handle).map_err(|_| DeployError::Io)?;
        // SQLite resolves this pathname itself, including the sidecar names it
        // derives from it. Prove the leaf and root before and after the open;
        // the residual same-privilege substitution window is documented on
        // `marduk_platform::PrivateFile`.
        let mut connection = Connection::open_with_flags(&path, OpenFlags::default())
            .map_err(|_| DeployError::Io)?;
        crate::schema::verify_pinned(app_data, &root_handle, &catalog)
            .map_err(|_| DeployError::Io)?;

        let _library = library_gate.try_lock().map_err(gate_error)?;
        let _guard = gate.try_lock().map_err(gate_error)?;
        crate::schema::prepare(&mut connection).map_err(|error| match error {
            crate::schema::SchemaError::UnsupportedLayout => DeployError::UnsupportedCatalog,
            crate::schema::SchemaError::Failed => DeployError::Io,
        })?;
        crate::schema::verify_pinned(app_data, &root_handle, &catalog)
            .map_err(|_| DeployError::Io)?;

        Ok(Self {
            root: app_data.to_path_buf(),
            _root_handle: root_handle,
            catalog,
            connection,
            gate,
        })
    }

    /// Persist the verified Setup pair. A pending operation keeps its recorded
    /// locator and metadata; a different pair cannot silently replace the lease.
    ///
    /// This call keeps the path-only shape used by existing clients. It
    /// selects the default game and no Steam metadata.
    pub fn select_verified_installation(
        &mut self,
        locator: &Path,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<SelectedInstallation, DeployError> {
        self.store_verified_installation(locator, DEFAULT_GAME_KEY, None, None, installation, data)
    }

    #[allow(clippy::too_many_arguments)]
    fn store_verified_installation(
        &mut self,
        locator: &Path,
        game_key: &str,
        steamapps: Option<&Path>,
        steam_app_id: Option<u32>,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<SelectedInstallation, DeployError> {
        self.store_verified_installation_definition(
            locator,
            game_key,
            steamapps,
            steam_app_id,
            installation,
            data,
            None,
        )
    }

    pub fn select_verified_steam_installation(
        &mut self,
        locator: &Path,
        game_key: &str,
        steam: (&Path, u32),
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<SelectedInstallation, DeployError> {
        self.store_verified_installation_definition(
            locator,
            game_key,
            Some(steam.0),
            Some(steam.1),
            installation,
            data,
            None,
        )
    }

    /// Persist a verified Setup pair together with the exact selected
    /// definition in one transaction. A refused definition leaves no row.
    pub fn select_verified_definition_installation(
        &mut self,
        locator: &Path,
        game_key: &str,
        steamapps: Option<&Path>,
        installation: &RootIdentity,
        data: &RootIdentity,
        definition: &StoredDefinition,
    ) -> Result<SelectedInstallation, DeployError> {
        self.store_verified_installation_definition(
            locator,
            game_key,
            steamapps,
            None,
            installation,
            data,
            Some(definition),
        )
    }

    /// Persist a verified Setup pair with its game key and optional verified
    /// Steam library. Switching away from a pending or active installation is
    /// allowed; an existing row for the same pair keeps its original identity,
    /// locator and metadata while it owns recorded recovery work.
    pub fn select_verified_game_installation(
        &mut self,
        locator: &Path,
        game_key: &str,
        steamapps: Option<&Path>,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<SelectedInstallation, DeployError> {
        self.store_verified_installation_definition(
            locator,
            game_key,
            steamapps,
            None,
            installation,
            data,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn store_verified_installation_definition(
        &mut self,
        locator: &Path,
        game_key: &str,
        steamapps: Option<&Path>,
        steam_app_id: Option<u32>,
        installation: &RootIdentity,
        data: &RootIdentity,
        definition: Option<&StoredDefinition>,
    ) -> Result<SelectedInstallation, DeployError> {
        let _guard = self.lock()?;
        let installation_blob = encode_root(installation);
        let data_blob = encode_root(data);
        let location = encode_locator(locator);
        let steamapps_blob = steamapps.map(encode_locator);

        let transaction = self.immediate()?;
        // One physical installation is one registration. Its data directory is
        // a derived view, not a second owner: a definition that declares a
        // different data root under the same installation cannot add a row,
        // because the install-wide deployment marker would have two claimants.
        let second_data_root: Option<Vec<u8>> = transaction
            .query_row(
                "SELECT data FROM installations \
                 WHERE installation = ?1 AND data != ?2",
                params![installation_blob.as_slice(), data_blob.as_slice()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        if second_data_root.is_some() {
            return Err(DeployError::InstallationConflict);
        }
        // One title owns a physical pair. A different title claiming it is a
        // registration conflict, decided before the selection bit changes so
        // the existing row and the current selection stay untouched.
        let recorded_game: Option<String> = transaction
            .query_row(
                "SELECT game_key FROM installations WHERE installation = ?1 AND data = ?2",
                params![installation_blob.as_slice(), data_blob.as_slice()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        if recorded_game.is_some_and(|recorded| recorded != game_key) {
            return Err(DeployError::InstallationConflict);
        }
        // A lease belongs to the data directory. A different installation root
        // claiming a leased data directory is a rebind, never a second owner.
        let lease: Option<(Vec<u8>, Option<i64>, Option<i64>)> = transaction
            .query_row(
                "SELECT installation, pending_op, active_generation FROM root_leases \
                 WHERE data = ?1",
                [data_blob.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;

        let keep_metadata = match lease {
            Some((recorded, pending, active)) => {
                if recorded != installation_blob {
                    return Err(if pending.is_some() {
                        DeployError::Busy
                    } else if active.is_some() {
                        DeployError::ActiveDeployment
                    } else {
                        DeployError::TargetUnavailable
                    });
                }
                pending.is_some() || active.is_some()
            }
            None => false,
        };

        transaction
            .execute(
                "UPDATE installations SET selected = 0 WHERE selected = 1",
                [],
            )
            .map_err(|_| DeployError::Io)?;
        if keep_metadata {
            // The row already exists for this pair; the conflict arm only
            // restores its selection bit and leaves locator and metadata alone.
            transaction
                .execute(
                    "INSERT INTO installations \
                     (selected, location, installation, data, game_key, steamapps, steam_app_id) \
                     VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (installation, data) DO UPDATE SET selected = 1",
                    params![
                        location.as_slice(),
                        installation_blob.as_slice(),
                        data_blob.as_slice(),
                        game_key,
                        steamapps_blob.as_deref(),
                        steam_app_id.map(i64::from)
                    ],
                )
                .map_err(|_| DeployError::Io)?;
        } else {
            transaction
                .execute(
                    "INSERT INTO installations \
                     (selected, location, installation, data, game_key, steamapps, steam_app_id) \
                     VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6) \
                     ON CONFLICT (installation, data) DO UPDATE SET \
                       selected = 1, location = excluded.location, \
                       steamapps = COALESCE(excluded.steamapps, installations.steamapps), \
                       steam_app_id = COALESCE(excluded.steam_app_id, installations.steam_app_id)",
                    params![
                        location.as_slice(),
                        installation_blob.as_slice(),
                        data_blob.as_slice(),
                        game_key,
                        steamapps_blob.as_deref(),
                        steam_app_id.map(i64::from)
                    ],
                )
                .map_err(|_| DeployError::Io)?;
        }
        let selected = read_selected(&transaction)?.ok_or(DeployError::Io)?;
        if let Some(definition) = definition {
            write_definition(&transaction, selected.id, definition)?;
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(selected)
    }

    /// Every persisted installation, ordered by ascending stable id.
    pub fn installations(&mut self) -> Result<Vec<InstallationRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT i.id, i.location, i.installation, i.data, i.game_key, i.steamapps, \
                 i.selected, i.steam_app_id, d.source, d.key, d.sha256 \
                 FROM installations AS i \
                 LEFT JOIN installation_definitions AS d ON d.installation_id = i.id \
                 ORDER BY i.id",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<Vec<u8>>>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, Option<i64>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<Vec<u8>>>(10)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut records = Vec::new();
        for row in rows {
            let (
                id,
                location,
                installation,
                data,
                game_key,
                steamapps,
                selected,
                steam_app_id,
                source,
                key,
                sha256,
            ) = row.map_err(|_| DeployError::Io)?;
            let id = positive(id)?;
            let steamapps = steamapps
                .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
                .transpose()?;
            let steam_app_id = optional_steam_app_id(steam_app_id)?;
            let definition = decode_definition_identity(source, key, sha256)?;
            let revision = installation_revision(
                id,
                &location,
                &installation,
                &data,
                &game_key,
                steamapps.as_deref(),
                steam_app_id,
                definition
                    .as_ref()
                    .map(|(source, key, sha)| (source.as_str(), key.as_str(), sha)),
            );
            records.push(InstallationRecord {
                id,
                locator: decode_locator(&location).ok_or(DeployError::Io)?,
                installation: decode_root(&installation)?,
                data: decode_root(&data)?,
                game_key,
                steamapps,
                steam_app_id,
                selected: selected == 1,
                revision,
            });
        }
        drop(statement);
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(records)
    }

    /// The opaque revision of one recorded installation binding, or `None`
    /// when no row has that id.
    pub fn installation_revision(&mut self, id: u64) -> Result<Option<[u8; 32]>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let row: Option<(
            Vec<u8>,
            Vec<u8>,
            Vec<u8>,
            String,
            Option<Vec<u8>>,
            Option<i64>,
            Option<String>,
            Option<String>,
            Option<Vec<u8>>,
        )> = read
            .query_row(
                "SELECT i.location, i.installation, i.data, i.game_key, i.steamapps, \
                 i.steam_app_id, d.source, d.key, d.sha256 \
                 FROM installations AS i \
                 LEFT JOIN installation_definitions AS d ON d.installation_id = i.id \
                 WHERE i.id = ?1",
                [sql_id(id)?],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                        row.get(8)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        let Some((
            location,
            installation,
            data,
            game_key,
            steamapps,
            steam_app_id,
            source,
            key,
            sha256,
        )) = row
        else {
            return Ok(None);
        };
        let steamapps = steamapps
            .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
            .transpose()?;
        let definition = decode_definition_identity(source, key, sha256)?;
        Ok(Some(installation_revision(
            id,
            &location,
            &installation,
            &data,
            &game_key,
            steamapps.as_deref(),
            optional_steam_app_id(steam_app_id)?,
            definition
                .as_ref()
                .map(|(source, key, sha)| (source.as_str(), key.as_str(), sha)),
        )))
    }

    /// The selected definition of one installation, when one was recorded.
    pub fn installation_definition(
        &mut self,
        installation_id: u64,
    ) -> Result<Option<StoredDefinition>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let definition = read_definition(&read, sql_id(installation_id)?)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(definition)
    }

    /// Every recorded selected definition, ordered by installation id.
    pub fn definitions(&mut self) -> Result<Vec<StoredDefinition>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT installation_id, source, key, sha256, locator, document \
                 FROM installation_definitions ORDER BY installation_id",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([], definition_from_row)
            .map_err(|_| DeployError::Io)?;
        let mut definitions = Vec::new();
        for row in rows {
            definitions.push(row.map_err(|_| DeployError::Io)?);
        }
        drop(statement);
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(definitions)
    }

    /// Publish a reviewed definition for an existing installation, updating the
    /// game key and re-proved identity pair in the same transaction.
    pub fn publish_definition(
        &mut self,
        installation_id: u64,
        game_key: &str,
        installation: &RootIdentity,
        data: &RootIdentity,
        definition: &StoredDefinition,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let installation_blob = encode_root(installation);
        let data_blob = encode_root(data);
        let changed = transaction
            .execute(
                "UPDATE installations SET game_key = ?1, installation = ?2, data = ?3 \
                 WHERE id = ?4",
                params![
                    game_key,
                    installation_blob.as_slice(),
                    data_blob.as_slice(),
                    sql_id(installation_id)?
                ],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::TargetUnavailable);
        }
        write_definition(&transaction, installation_id, definition)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// The reviewed config association of one installation, when one exists.
    pub fn config_binding(
        &mut self,
        installation_id: u64,
    ) -> Result<Option<ConfigBinding>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let binding = read_config_binding(&read, sql_id(installation_id)?)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(binding)
    }

    /// Read an installation's config write records in increasing ID order.
    pub fn config_writes(
        &mut self,
        installation_id: u64,
    ) -> Result<Vec<ConfigWriteRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let records = read_config_writes(&read, Some(sql_id(installation_id)?))?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(records)
    }

    /// Every unresolved config write, across installations, in increasing ID
    /// order. Restart reconciliation uses this before any command is served.
    pub fn pending_config_writes(&mut self) -> Result<Vec<ConfigWriteRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let records = read_config_writes(&read, None)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(records)
    }

    /// Commit one config write intent before any destination-side sibling is
    /// created. The rendered length and digest are known from the review; the
    /// output identity stays the original's identity until
    /// [`Self::set_config_write_staged`] records the observed staged object.
    /// Both sibling locators are durable here, so an interrupted stage or
    /// publication never leaves an unjournaled sibling.
    pub fn record_config_intent(
        &mut self,
        installation_id: u64,
        destination: &Path,
        parent_identity: &RootIdentity,
        original: &ConfigDocumentEvidence,
        rendered_len: u64,
        rendered_sha256: &[u8; 32],
        staged_path: &Path,
        retained_path: &Path,
        retained: Option<&ConfigDocumentEvidence>,
    ) -> Result<u64, DeployError> {
        if !destination.is_absolute() || !staged_path.is_absolute() || !retained_path.is_absolute()
        {
            return Err(DeployError::InvalidPath);
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "INSERT INTO openmw_config_writes \
                 (installation_id, destination, parent_identity, original_identity, \
                  original_len, original_sha256, output_identity, output_len, \
                  output_sha256, staged, staged_path, retained_path, retained_identity, \
                  retained_len, retained_sha256, state) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, ?10, ?11, ?12, ?13, ?14, 'pending')",
                params![
                    sql_id(installation_id)?,
                    encode_locator(destination),
                    encode_root(parent_identity),
                    encode_identity_blob(&original.identity),
                    sql_nonnegative(original.len)?,
                    original.sha256.as_slice(),
                    encode_identity_blob(&original.identity),
                    sql_nonnegative(rendered_len)?,
                    rendered_sha256.as_slice(),
                    encode_locator(staged_path),
                    encode_locator(retained_path),
                    retained.map(|evidence| encode_identity_blob(&evidence.identity)),
                    retained
                        .map(|evidence| sql_nonnegative(evidence.len))
                        .transpose()?,
                    retained.map(|evidence| evidence.sha256.as_slice()),
                ],
            )
            .map_err(|_| DeployError::Io)?;
        let id = positive(transaction.last_insert_rowid())?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(id)
    }

    /// Record the observed staged object, making the row's output evidence
    /// authoritative for confirmation.
    pub fn set_config_write_staged(
        &mut self,
        id: u64,
        staged: &ConfigDocumentEvidence,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let changed = transaction
            .execute(
                "UPDATE openmw_config_writes SET output_identity = ?2, output_len = ?3, \
                 output_sha256 = ?4, staged = 1 WHERE id = ?1 AND state = 'pending'",
                params![
                    sql_id(id)?,
                    encode_identity_blob(&staged.identity),
                    sql_nonnegative(staged.len)?,
                    staged.sha256.as_slice(),
                ],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Record the retained sibling's own identity after publication created it.
    pub fn set_config_write_retained_evidence(
        &mut self,
        id: u64,
        retained: &ConfigDocumentEvidence,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let changed = transaction
            .execute(
                "UPDATE openmw_config_writes SET retained_identity = ?2, retained_len = ?3, \
                 retained_sha256 = ?4 WHERE id = ?1 AND state = 'pending'",
                params![
                    sql_id(id)?,
                    encode_identity_blob(&retained.identity),
                    sql_nonnegative(retained.len)?,
                    retained.sha256.as_slice(),
                ],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Record the exchange sibling that now holds the displaced pre-image.
    pub fn set_config_write_retained(
        &mut self,
        id: u64,
        retained_path: &Path,
    ) -> Result<(), DeployError> {
        if !retained_path.is_absolute() {
            return Err(DeployError::InvalidPath);
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let changed = transaction
            .execute(
                "UPDATE openmw_config_writes SET retained_path = ?2 \
                 WHERE id = ?1 AND state = 'pending'",
                params![sql_id(id)?, encode_locator(retained_path)],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Settle every confirmed generation of one installation as restored in a
    /// single transaction. A partial settle would leave a generation that the
    /// next Restore could mistake for the active baseline.
    pub fn restore_config_writes(&mut self, installation_id: u64) -> Result<usize, DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let changed = transaction
            .execute(
                "UPDATE openmw_config_writes SET state = 'restored' \
                 WHERE installation_id = ?1 AND state = 'confirmed'",
                [sql_id(installation_id)?],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(changed)
    }

    /// Move one write record to a settled state.
    pub fn set_config_write_state(
        &mut self,
        id: u64,
        state: ConfigWriteState,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let changed = transaction
            .execute(
                "UPDATE openmw_config_writes SET state = ?2 WHERE id = ?1",
                params![sql_id(id)?, config_write_state_text(state)],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Replace one installation's config association after comparing the
    /// reviewed installation revision and prior binding in the same immediate
    /// transaction. One row per installation; the old association is replaced,
    /// never duplicated.
    pub fn bind_config(
        &mut self,
        installation_id: u64,
        expected_revision: [u8; 32],
        expected_prior: Option<&ConfigBinding>,
        destination: &Path,
        parent_identity: &RootIdentity,
    ) -> Result<(), DeployError> {
        if !destination.is_absolute() {
            return Err(DeployError::InvalidPath);
        }
        let _guard = self.lock()?;
        let id = sql_id(installation_id)?;
        let transaction = self.immediate()?;
        let row: Option<(
            Vec<u8>,
            Vec<u8>,
            Vec<u8>,
            String,
            Option<Vec<u8>>,
            Option<i64>,
        )> = transaction
            .query_row(
                "SELECT location, installation, data, game_key, steamapps, steam_app_id \
                 FROM installations WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        let Some((location, installation, data, game_key, steamapps, steam_app_id)) = row else {
            return Err(DeployError::TargetUnavailable);
        };
        let steamapps = steamapps
            .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
            .transpose()?;
        let definition = read_definition(&transaction, id)?;
        let revision = installation_revision(
            installation_id,
            &location,
            &installation,
            &data,
            &game_key,
            steamapps.as_deref(),
            optional_steam_app_id(steam_app_id)?,
            definition.as_ref().map(|definition| {
                (
                    definition.source.as_str(),
                    definition.key.as_str(),
                    &definition.sha256,
                )
            }),
        );
        if revision != expected_revision {
            return Err(DeployError::StalePlan);
        }
        let prior = read_config_binding(&transaction, id)?;
        if prior.as_ref() != expected_prior {
            return Err(DeployError::StalePlan);
        }
        transaction
            .execute(
                "INSERT INTO openmw_config_bindings \
                 (installation_id, destination, parent_identity) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (installation_id) DO UPDATE SET \
                   destination = excluded.destination, \
                   parent_identity = excluded.parent_identity",
                params![
                    id,
                    encode_locator(destination),
                    encode_root(parent_identity)
                ],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Publish one reviewed installation binding change.
    ///
    /// The expected revision, the pending/active lease state and the new
    /// locator/identities are checked and written in one immediate transaction.
    /// The row keeps its stable id and game key; the caller supplies the
    /// binding's `steamapps` so a moved Steam root records its new library.
    /// The selection bit is not part of the revision. A different physical
    /// installation that another row already owns is refused.
    pub fn reconfigure_installation(
        &mut self,
        id: u64,
        expected_revision: [u8; 32],
        locator: &Path,
        installation: &RootIdentity,
        data: &RootIdentity,
        steam: Option<(&Path, u32)>,
    ) -> Result<SelectedInstallation, DeployError> {
        let _guard = self.lock()?;
        let id = sql_id(id)?;
        let transaction = self.immediate()?;
        let row: Option<(
            Vec<u8>,
            Vec<u8>,
            Vec<u8>,
            String,
            Option<Vec<u8>>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
        )> = transaction
            .query_row(
                "SELECT i.location, i.installation, i.data, i.game_key, i.steamapps, \
                 l.pending_op, l.active_generation, i.steam_app_id \
                 FROM installations i \
                 LEFT JOIN root_leases l \
                   ON l.data = i.data AND l.installation = i.installation \
                 WHERE i.id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        let Some((
            location,
            recorded_installation,
            recorded_data,
            game_key,
            recorded_steamapps,
            pending,
            active,
            steam_app_id,
        )) = row
        else {
            return Err(DeployError::TargetUnavailable);
        };
        let recorded_id = positive(id)?;
        let recorded_steamapps = recorded_steamapps
            .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
            .transpose()?;
        let definition = read_definition(&transaction, id)?;
        let revision = installation_revision(
            recorded_id,
            &location,
            &recorded_installation,
            &recorded_data,
            &game_key,
            recorded_steamapps.as_deref(),
            optional_steam_app_id(steam_app_id)?,
            definition.as_ref().map(|definition| {
                (
                    definition.source.as_str(),
                    definition.key.as_str(),
                    &definition.sha256,
                )
            }),
        );
        if revision != expected_revision {
            return Err(DeployError::StalePlan);
        }
        if pending.is_some() {
            return Err(DeployError::Busy);
        }
        if active.is_some() {
            return Err(DeployError::ActiveDeployment);
        }
        let location = encode_locator(locator);
        let installation = encode_root(installation);
        let data = encode_root(data);
        let steamapps = steam.map(|(steamapps, _)| encode_locator(steamapps));
        let steam_app_id = steam.map(|(_, app_id)| i64::from(app_id));
        transaction
            .execute(
                "UPDATE installations SET location = ?1, installation = ?2, data = ?3, \
                 steamapps = ?4, steam_app_id = ?5 WHERE id = ?6",
                params![
                    location.as_slice(),
                    installation.as_slice(),
                    data.as_slice(),
                    steamapps.as_deref(),
                    steam_app_id,
                    id
                ],
            )
            .map_err(|error| match error {
                rusqlite::Error::SqliteFailure(code, _)
                    if code.code == rusqlite::ErrorCode::ConstraintViolation =>
                {
                    DeployError::TargetUnavailable
                }
                _ => DeployError::Io,
            })?;
        let selected = read_installation(&transaction, Some(id))?.ok_or(DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(selected)
    }

    /// Change only the selection bit of an existing registration. `None` means
    /// no row has that id.
    pub fn select_installation(
        &mut self,
        id: u64,
    ) -> Result<Option<SelectedInstallation>, DeployError> {
        let _guard = self.lock()?;
        let id = sql_id(id)?;
        let transaction = self.immediate()?;
        let exists: bool = transaction
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM installations WHERE id = ?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        if !exists {
            return Ok(None);
        }
        transaction
            .execute(
                "UPDATE installations SET selected = 0 WHERE selected = 1",
                [],
            )
            .map_err(|_| DeployError::Io)?;
        transaction
            .execute("UPDATE installations SET selected = 1 WHERE id = ?1", [id])
            .map_err(|_| DeployError::Io)?;
        let selected = read_selected(&transaction)?.ok_or(DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(Some(selected))
    }

    /// Read the selected installation, its locator and the lease state.
    ///
    /// This is the restart read for clients: it reports recorded work but never
    /// resumes or retries it.
    pub fn selected_installation(&mut self) -> Result<Option<SelectedInstallation>, DeployError> {
        // The lease row and the pending operation must come from one snapshot:
        // a concurrent finalize cannot leave this answer terminal-as-pending
        // with a stale generation.
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let selected = read_selected(&read)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(selected)
    }

    /// One recorded installation by stable ID, with its locator and lease state.
    ///
    /// Restore and Recover route by this record, never by the current selection.
    pub fn installation(&mut self, id: u64) -> Result<Option<SelectedInstallation>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let found = read_installation(&read, Some(sql_id(id)?))?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(found)
    }
}

fn read_selected(connection: &Connection) -> Result<Option<SelectedInstallation>, DeployError> {
    read_installation(connection, None)
}

fn config_write_state_text(state: ConfigWriteState) -> &'static str {
    match state {
        ConfigWriteState::Pending => "pending",
        ConfigWriteState::Confirmed => "confirmed",
        ConfigWriteState::NotApplied => "not_applied",
        ConfigWriteState::Restored => "restored",
    }
}

fn parse_config_write_state(value: &str) -> Result<ConfigWriteState, DeployError> {
    match value {
        "pending" => Ok(ConfigWriteState::Pending),
        "confirmed" => Ok(ConfigWriteState::Confirmed),
        "not_applied" => Ok(ConfigWriteState::NotApplied),
        "restored" => Ok(ConfigWriteState::Restored),
        _ => Err(DeployError::Io),
    }
}

type ConfigWriteRow = (
    i64,
    i64,
    Vec<u8>,
    Vec<u8>,
    Option<Vec<u8>>,
    Option<i64>,
    Option<Vec<u8>>,
    Vec<u8>,
    i64,
    Vec<u8>,
    Option<Vec<u8>>,
    String,
    bool,
    Option<Vec<u8>>,
    Option<Vec<u8>>,
    Option<i64>,
    Option<Vec<u8>>,
);

fn read_config_writes(
    connection: &Connection,
    installation_id: Option<i64>,
) -> Result<Vec<ConfigWriteRecord>, DeployError> {
    let mut statement = connection
        .prepare(
            "SELECT id, installation_id, destination, parent_identity, \
             original_identity, original_len, original_sha256, output_identity, \
             output_len, output_sha256, retained_path, state, staged, staged_path, \
             retained_identity, retained_len, retained_sha256 \
             FROM openmw_config_writes \
             WHERE (installation_id = ?1) OR (?1 IS NULL AND state = 'pending') \
             ORDER BY id",
        )
        .map_err(|_| DeployError::Io)?;
    let rows = statement
        .query_map([installation_id], |row| {
            Ok::<ConfigWriteRow, rusqlite::Error>((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
                row.get(10)?,
                row.get(11)?,
                row.get(12)?,
                row.get(13)?,
                row.get(14)?,
                row.get(15)?,
                row.get(16)?,
            ))
        })
        .map_err(|_| DeployError::Io)?;
    let mut records = Vec::new();
    for row in rows {
        let (
            id,
            installation_id,
            destination,
            parent_identity,
            original_identity,
            original_len,
            original_sha256,
            output_identity,
            output_len,
            output_sha256,
            retained_path,
            state,
            staged,
            staged_path,
            retained_identity,
            retained_len,
            retained_sha256,
        ) = row.map_err(|_| DeployError::Io)?;
        let original = match (original_identity, original_len, original_sha256) {
            (None, None, None) => None,
            (Some(identity), Some(len), Some(digest)) => Some(ConfigDocumentEvidence {
                identity: decode_identity_blob(&identity)?,
                len: nonnegative(len)?,
                sha256: sha(&digest)?,
            }),
            _ => return Err(DeployError::Io),
        };
        let retained = match (retained_identity, retained_len, retained_sha256) {
            (None, None, None) => None,
            (Some(identity), Some(len), Some(digest)) => Some(ConfigDocumentEvidence {
                identity: decode_identity_blob(&identity)?,
                len: nonnegative(len)?,
                sha256: sha(&digest)?,
            }),
            _ => return Err(DeployError::Io),
        };
        records.push(ConfigWriteRecord {
            id: positive(id)?,
            installation_id: positive(installation_id)?,
            destination: decode_locator(&destination).ok_or(DeployError::Io)?,
            parent_identity: decode_root(&parent_identity)?,
            original,
            output: ConfigDocumentEvidence {
                identity: decode_identity_blob(&output_identity)?,
                len: nonnegative(output_len)?,
                sha256: sha(&output_sha256)?,
            },
            staged,
            staged_path: staged_path
                .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
                .transpose()?,
            retained,
            retained_path: retained_path
                .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
                .transpose()?,
            state: parse_config_write_state(&state)?,
        });
    }
    Ok(records)
}

fn read_config_binding(
    connection: &Connection,
    installation_id: i64,
) -> Result<Option<ConfigBinding>, DeployError> {
    let row: Option<(Vec<u8>, Vec<u8>)> = connection
        .query_row(
            "SELECT destination, parent_identity FROM openmw_config_bindings \
             WHERE installation_id = ?1",
            [installation_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    row.map(|(destination, parent_identity)| {
        Ok(ConfigBinding {
            destination: decode_locator(&destination).ok_or(DeployError::Io)?,
            parent_identity: decode_root(&parent_identity)?,
        })
    })
    .transpose()
}

fn read_installation(
    connection: &Connection,
    id: Option<i64>,
) -> Result<Option<SelectedInstallation>, DeployError> {
    let row: Option<(
        i64,
        Vec<u8>,
        Vec<u8>,
        Vec<u8>,
        String,
        Option<Vec<u8>>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
    )> = connection
        .query_row(
            "SELECT i.id, i.location, i.installation, i.data, i.game_key, i.steamapps, \
             l.pending_op, l.active_generation, i.steam_app_id \
             FROM installations i \
             LEFT JOIN root_leases l \
               ON l.data = i.data AND l.installation = i.installation \
             WHERE (i.selected = 1 AND ?1 IS NULL) OR i.id = ?1",
            [id],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                ))
            },
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    let Some((
        id,
        location,
        installation,
        data,
        game_key,
        steamapps,
        pending,
        active,
        steam_app_id,
    )) = row
    else {
        return Ok(None);
    };

    let locator = decode_locator(&location).ok_or(DeployError::Io)?;
    let installation = decode_root(&installation)?;
    let data = decode_root(&data)?;
    let pending = pending
        .map(|operation| {
            let id = OperationId::try_from_u64(row_id(operation)?)?;
            read_status(connection, id)?.ok_or(DeployError::Io)
        })
        .transpose()?;
    let active_generation = active.map(row_id).transpose()?;

    Ok(Some(SelectedInstallation {
        id: positive(id)?,
        locator,
        installation,
        data,
        game_key,
        steamapps: steamapps
            .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
            .transpose()?,
        steam_app_id: optional_steam_app_id(steam_app_id)?,
        pending,
        active_generation,
    }))
}

impl OperationJournal {
    /// Whether a pending or active deployment still publishes this exact
    /// library source, so replacing its name would detach the public target.
    pub fn source_in_use(&mut self, mod_id: u64, source: &str) -> Result<bool, DeployError> {
        let in_use: bool = self
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM plan_intents AS intent \
                 JOIN operations AS op ON op.plan_id = intent.plan_id \
                 WHERE intent.source_id = ?1 AND intent.source_path = ?2 \
                   AND (op.phase NOT IN ('completed', 'rolled_back', 'cancelled') \
                        OR EXISTS (SELECT 1 FROM root_leases AS lease \
                                   JOIN generations AS gen ON gen.id = lease.active_generation \
                                   WHERE gen.deploy_op = op.id)))",
                params![i64::try_from(mod_id).map_err(|_| DeployError::Io)?, source],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        Ok(in_use)
    }

    fn lock(&self) -> Result<WriterGuard, DeployError> {
        self.gate.try_lock().map_err(gate_error)
    }

    fn immediate(&mut self) -> Result<Transaction<'_>, DeployError> {
        self.connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DeployError::Io)
    }

    /// The observations behind the retained refs reported by operation status.
    pub fn unexpected_displacements(
        &mut self,
        op: OperationId,
    ) -> Result<Vec<(BackupRef, Evidence)>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let steps = read_steps(&read, op)?;
        owned_displacements(&read, op, &steps)
    }

    pub fn operation_settings_paths(
        &self,
        op: OperationId,
    ) -> Result<Option<SettingsPaths>, DeployError> {
        let (plugins, ini): (Option<Vec<u8>>, Option<Vec<u8>>) = self
            .connection
            .query_row(
                "SELECT o.plugins_location, o.ini_location FROM operations o WHERE o.id = ?1",
                [sql_id(op.get())?],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|_| DeployError::Io)?;
        match (plugins, ini) {
            (None, None) => Ok(None),
            (Some(plugins), Some(ini)) => Ok(Some(SettingsPaths {
                plugins: decode_locator(&plugins).ok_or(DeployError::TargetUnavailable)?,
                ini: decode_locator(&ini).ok_or(DeployError::TargetUnavailable)?,
            })),
            _ => Err(DeployError::Io),
        }
    }

    /// The profile an active generation was deployed from, read from the
    /// recorded plan rather than the live selection.
    pub fn active_profile(
        &mut self,
        data: &RootIdentity,
    ) -> Result<Option<ProfileId>, DeployError> {
        let blob = encode_root(data);
        let row: Option<i64> = self
            .connection
            .query_row(
                "SELECT plan.profile_id FROM root_leases AS lease \
                 JOIN generations AS gen ON gen.id = lease.active_generation \
                 JOIN operations AS deploy ON deploy.id = gen.deploy_op \
                 JOIN deployment_plans AS plan ON plan.id = deploy.plan_id \
                 WHERE lease.data = ?1",
                [blob.as_slice()],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        row.map(|value| {
            let value = u64::try_from(value).map_err(|_| DeployError::Io)?;
            Ok(ProfileId::new(value))
        })
        .transpose()
    }

    /// Persist a batch of binary patches for a deploy operation or private launch.
    pub fn record_binary_patches(
        &mut self,
        scope: BinaryPatchScope,
        scope_id: u64,
        patches: &[BinaryPatchRecord],
    ) -> Result<(), DeployError> {
        if patches.is_empty() {
            return Ok(());
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let scope_kind = scope.as_str();
        let scope_id = sql_id(scope_id)?;
        for patch in patches {
            let identity = patch.file_identity.as_ref().map(encode_root);
            let existing: Option<(
                Vec<u8>,
                Vec<u8>,
                Vec<u8>,
                Option<i64>,
                Option<Vec<u8>>,
            )> = transaction
                .query_row(
                    "SELECT expected_sha256, original, replacement, reviewed_len, file_identity \
                     FROM binary_patches \
                     WHERE scope_kind = ?1 AND scope_id = ?2 AND pak_rel = ?3 AND offset = ?4",
                    params![
                        scope_kind,
                        scope_id,
                        patch.pak_rel,
                        sql_nonnegative(patch.offset)?,
                    ],
                    |row| {
                        Ok((
                            row.get(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get(3)?,
                            row.get(4)?,
                        ))
                    },
                )
                .optional()
                .map_err(|_| DeployError::Io)?;
            let requested_len = patch.reviewed_len.map(sql_nonnegative).transpose()?;
            if let Some((expected, original, replacement, reviewed_len, recorded_identity)) =
                existing
            {
                if expected.as_slice() != patch.expected_sha256
                    || original != patch.original
                    || replacement != patch.replacement
                    || reviewed_len != requested_len
                    || recorded_identity.as_deref() != identity.as_deref()
                {
                    // The recorded originals are the only rollback source. A
                    // second intent for the same range is a refusal, never a
                    // replacement of the known pre-image.
                    return Err(DeployError::RecoveryConflict);
                }
                continue;
            }
            transaction
                .execute(
                    "INSERT INTO binary_patches \
                     (scope_kind, scope_id, pak_rel, expected_sha256, offset, original, replacement, reviewed_len, file_identity) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        scope_kind,
                        scope_id,
                        patch.pak_rel,
                        patch.expected_sha256.as_slice(),
                        sql_nonnegative(patch.offset)?,
                        patch.original.as_slice(),
                        patch.replacement.as_slice(),
                        patch.reviewed_len.map(sql_nonnegative).transpose()?,
                        identity.as_deref(),
                    ],
                )
                .map_err(|_| DeployError::Io)?;
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// Read all recorded binary patches for a scope in insertion order.
    pub fn binary_patches_for(
        &mut self,
        scope: BinaryPatchScope,
        scope_id: u64,
    ) -> Result<Vec<BinaryPatchRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT pak_rel, expected_sha256, offset, original, replacement, \
                        reviewed_len, file_identity \
                 FROM binary_patches WHERE scope_kind = ?1 AND scope_id = ?2 ORDER BY id",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map(params![scope.as_str(), sql_id(scope_id)?], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, Option<i64>>(5)?,
                    row.get::<_, Option<Vec<u8>>>(6)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut patches = Vec::new();
        for row in rows {
            let (pak_rel, sha_blob, offset, original, replacement, reviewed_len, identity) =
                row.map_err(|_| DeployError::Io)?;
            patches.push(BinaryPatchRecord {
                pak_rel,
                expected_sha256: sha(&sha_blob)?,
                offset: nonnegative(offset)?,
                original,
                replacement,
                reviewed_len: reviewed_len.map(nonnegative).transpose()?,
                file_identity: identity
                    .map(|blob| decode_root(&blob))
                    .transpose()?,
            });
        }
        drop(statement);
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(patches)
    }

    /// Delete all recorded binary patches for a scope once restored or rolled back.
    pub fn clear_binary_patches(
        &mut self,
        scope: BinaryPatchScope,
        scope_id: u64,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "DELETE FROM binary_patches WHERE scope_kind = ?1 AND scope_id = ?2",
                params![scope.as_str(), sql_id(scope_id)?],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// Whether any other archive-edit scope still records rows for an
    /// installation. Active deployments count as owners: a mirror entry cannot
    /// be attributed to a scope that has none.
    pub fn archive_scope_present_for_installation(
        &mut self,
        installation_id: u64,
        scope: BinaryPatchScope,
        scope_id: u64,
    ) -> Result<bool, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let present: bool = read
            .query_row(
                "SELECT EXISTS( \
                   SELECT 1 FROM binary_patches AS b \
                   LEFT JOIN operations AS o \
                     ON b.scope_kind = 'deploy' AND o.id = b.scope_id \
                   LEFT JOIN private_views AS v \
                     ON b.scope_kind = 'launch' AND v.id = b.scope_id \
                   WHERE NOT (b.scope_kind = ?2 AND b.scope_id = ?3) \
                     AND ((b.scope_kind = 'deploy' AND o.installation_id = ?1) \
                       OR (b.scope_kind = 'launch' AND v.installation_id = ?1)))",
                params![
                    sql_id(installation_id)?,
                    scope.as_str(),
                    sql_id(scope_id)?,
                ],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(present)
    }

    /// Persist the canonical archive review seal for one deployment plan.
    pub fn record_archive_review(
        &mut self,
        plan_id: PlanId,
        seal: [u8; 32],
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "INSERT INTO archive_reviews (plan_id, seal) VALUES (?1, ?2) \
                 ON CONFLICT(plan_id) DO UPDATE SET seal = excluded.seal",
                params![sql_id(plan_id.get())?, seal.as_slice()],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// Read the review seal recorded for one deployment plan.
    pub fn archive_review(&mut self, plan_id: PlanId) -> Result<Option<[u8; 32]>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let seal: Option<Vec<u8>> = read
            .query_row(
                "SELECT seal FROM archive_reviews WHERE plan_id = ?1",
                [sql_id(plan_id.get())?],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        seal.map(|seal| seal.try_into().map_err(|_| DeployError::Io))
            .transpose()
    }

    /// The first archive-edit scope that still owns an installation's bytes.
    ///
    /// A deploy scope counts while its operation is pending. A launch scope
    /// counts until its private view is cleaned up. A completed active
    /// deployment is settled work, not an outstanding edit.
    pub fn outstanding_archive_scope(
        &mut self,
        installation_id: u64,
    ) -> Result<Option<ArchiveScope>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let found: Option<(String, i64)> = read
            .query_row(
                "SELECT b.scope_kind, b.scope_id FROM binary_patches AS b \
                 LEFT JOIN operations AS o \
                   ON b.scope_kind = 'deploy' AND o.id = b.scope_id \
                 LEFT JOIN private_views AS v \
                   ON b.scope_kind = 'launch' AND v.id = b.scope_id \
                 WHERE ((b.scope_kind = 'deploy' AND o.installation_id = ?1 \
                         AND o.phase IN ('preparing', 'prepared', 'applying', \
                                         'rolling_back', 'restoring')) \
                     OR (b.scope_kind = 'launch' AND v.installation_id = ?1 \
                         AND v.cleanup_state != 'complete')) \
                 ORDER BY b.id LIMIT 1",
                [sql_id(installation_id)?],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        found
            .map(|(kind, id)| {
                Ok(ArchiveScope {
                    kind: BinaryPatchScope::parse(&kind).ok_or(DeployError::Io)?,
                    id: nonnegative(id)?,
                })
            })
            .transpose()
    }

    /// Read all recorded deployed file writes for a deploy operation in insertion order.
    pub fn deployed_file_writes_for(
        &mut self,
        op: OperationId,
    ) -> Result<Vec<DeployedFileWriteRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT role, path, original_bytes, written_sha256 \
                 FROM deployed_file_writes WHERE operation_id = ?1 ORDER BY id",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(op.get())?], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<Vec<u8>>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut writes = Vec::new();
        for row in rows {
            let (role, path, original_bytes, written_sha) = row.map_err(|_| DeployError::Io)?;
            let role = RootRole::from_token(&role).ok_or(DeployError::Io)?;
            writes.push(DeployedFileWriteRecord {
                role,
                path,
                original_bytes,
                written_sha256: sha(&written_sha)?,
            });
        }
        drop(statement);
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(writes)
    }

    /// Delete all recorded deployed file writes for a deploy operation once restored.
    pub fn clear_deployed_file_writes(&mut self, op: OperationId) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        transaction
            .execute(
                "DELETE FROM deployed_file_writes WHERE operation_id = ?1",
                [sql_id(op.get())?],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// The deploy operation that produced an operation's plan (the operation
    /// itself for `Deploy`, or the generation's `deploy_op` for `Restore`).
    pub fn operation_deploy_op(
        &mut self,
        op: OperationId,
    ) -> Result<Option<OperationId>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let Some(row) = load_operation(&read, op)? else {
            return Ok(None);
        };
        let deploy_op = match row.kind {
            OperationKind::Deploy => Some(op),
            OperationKind::Restore => {
                let Some(generation) = row.from_generation else {
                    return Ok(None);
                };
                let deploy_id: Option<i64> = read
                    .query_row(
                        "SELECT deploy_op FROM generations WHERE id = ?1",
                        [generation],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|_| DeployError::Io)?;
                deploy_id
                    .map(|id| row_id(id).and_then(OperationId::try_from_u64))
                    .transpose()?
            }
        };
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(deploy_op)
    }

    /// The profile whose plan produced an operation (`Deploy` or `Restore`).
    pub fn operation_profile(&mut self, op: OperationId) -> Result<Option<ProfileId>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let Some(row) = load_operation(&read, op)? else {
            return Ok(None);
        };
        let plan_id = match row.kind {
            OperationKind::Deploy => row.plan_id,
            OperationKind::Restore => {
                let Some(generation) = row.from_generation else {
                    return Ok(None);
                };
                read.query_row(
                    "SELECT o.plan_id FROM generations g JOIN operations o ON o.id = g.deploy_op \
                     WHERE g.id = ?1",
                    [generation],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .optional()
                .map_err(|_| DeployError::Io)?
                .flatten()
            }
        };
        let Some(plan_id) = plan_id else {
            return Ok(None);
        };
        let profile: Option<i64> = read
            .query_row(
                "SELECT profile_id FROM deployment_plans WHERE id = ?1",
                [plan_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        profile
            .map(|value| Ok(ProfileId::new(nonnegative(value)?)))
            .transpose()
    }

    pub fn deploy_revision(&self, op: OperationId) -> Result<[u8; 32], DeployError> {
        let revision: Vec<u8> = self
            .connection
            .query_row(
                "SELECT plan.revision FROM deployment_plans plan \
             JOIN operations op ON op.plan_id = plan.id \
             WHERE op.id = ?1 AND op.kind = 'deploy' AND op.phase = 'completed'",
                [sql_id(op.get())?],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        sha(&revision)
    }
}

impl Journal for OperationJournal {
    fn reopen(&mut self) -> Result<(), DeployError> {
        marduk_platform::verify_private_directory(&self.root, &self._root_handle)
            .map_err(|_| DeployError::Io)?;
        self.catalog
            .verify(&self._root_handle)
            .map_err(|_| DeployError::Io)?;
        let path = self
            .catalog
            .path(&self._root_handle)
            .map_err(|_| DeployError::Io)?;
        let connection = Connection::open_with_flags(&path, OpenFlags::default())
            .map_err(|_| DeployError::Io)?;
        self.catalog
            .verify(&self._root_handle)
            .map_err(|_| DeployError::Io)?;
        marduk_platform::verify_private_directory(&self.root, &self._root_handle)
            .map_err(|_| DeployError::Io)?;
        crate::schema::reconfigure(&connection).map_err(|_| DeployError::Io)?;
        self.connection = connection;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn save_plan_full(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        inventory: Option<[u8; 32]>,
        installation: RootIdentity,
        data: RootIdentity,
        settings_roots: Option<SettingsRoots>,
        settings_seal: Option<[u8; 32]>,
        mode: DeploymentMode,
        settings: DeploymentSettings,
        intents: Vec<FileIntent>,
    ) -> Result<DeploymentPlan, DeployError> {
        self.save_plan_full_with_preview_parents(
            profile,
            revision,
            inventory,
            installation,
            data,
            settings_roots,
            settings_seal,
            mode,
            settings,
            intents,
            Vec::new(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn save_plan_full_with_preview_parents(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        inventory: Option<[u8; 32]>,
        installation: RootIdentity,
        data: RootIdentity,
        settings_roots: Option<SettingsRoots>,
        settings_seal: Option<[u8; 32]>,
        mode: DeploymentMode,
        settings: DeploymentSettings,
        mut intents: Vec<FileIntent>,
        preview_parents: Vec<(RelativePath, RootIdentity)>,
    ) -> Result<DeploymentPlan, DeployError> {
        intents.sort_by_cached_key(|intent| {
            let target = &intent.target.target;
            (
                bound_role_tag(target.root),
                target
                    .relative
                    .as_str()
                    .split('/')
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>(),
            )
        });
        let mut native_targets = BTreeSet::new();
        for intent in &intents {
            if !native_targets.insert((
                encode_root(&intent.target.parent),
                intent.target.leaf.to_ascii_lowercase(),
            )) {
                return Err(DeployError::InvalidPath);
            }
        }
        let _guard = self.lock()?;
        let installation_blob = encode_root(&installation);
        let data_blob = encode_root(&data);
        let plugins_root = settings_roots
            .as_ref()
            .map(|roots| encode_root(&roots.plugins));
        let ini_root = settings_roots.as_ref().map(|roots| encode_root(&roots.ini));

        let transaction = self.immediate()?;
        let installation_id = ensure_installation(&transaction, &installation_blob, &data_blob)?;
        transaction
            .execute(
                "INSERT INTO deployment_plans \
                 (installation_id, profile_id, revision, inventory, installation, data, mode, settings, \
                  plugins_root, ini_root, settings_seal) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    installation_id,
                    sql_id(profile.get())?,
                    revision.as_bytes().as_slice(),
                    inventory.as_ref().map(|value| value.as_slice()),
                    installation_blob.as_slice(),
                    data_blob.as_slice(),
                    mode.as_str(),
                    settings.as_str(),
                    plugins_root.as_deref(),
                    ini_root.as_deref(),
                    settings_seal.as_ref().map(|value| value.as_slice())
                ],
            )
            .map_err(|_| DeployError::Io)?;
        let plan_value = transaction.last_insert_rowid();
        let id = PlanId::try_from_u64(row_id(plan_value)?)?;
        let plan = DeploymentPlan {
            id,
            profile,
            revision,
            inventory,
            installation,
            data,
            settings_roots,
            settings_seal,
            mode,
            settings,
            intents,
        };

        for (ordinal, intent) in plan.intents.iter().enumerate() {
            let ordinal = i64::try_from(ordinal).map_err(|_| DeployError::Io)?;
            write_intent(&transaction, plan_value, ordinal, intent)?;
        }
        transaction
            .execute(
                "INSERT INTO plan_proofs (plan_id, intents_sha) VALUES (?1, ?2)",
                params![plan_value, plan_digest(&plan)?.as_slice()],
            )
            .map_err(|_| DeployError::Io)?;
        preview_parents::record_plan_preview_parents(&transaction, plan_value, &preview_parents)?;
        transaction.commit().map_err(|_| DeployError::Io)?;

        Ok(plan)
    }

    fn plan(&mut self, id: PlanId) -> Result<Option<DeploymentPlan>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        read_plan(&read, id)
    }

    fn operation_mode(&mut self, op: OperationId) -> Result<DeploymentMode, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        load_operation(&read, op)?
            .map(|row| row.mode)
            .ok_or(DeployError::UnknownOperation)
    }

    fn operation_settings(
        &mut self,
        op: OperationId,
    ) -> Result<Option<SettingsRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let row = load_operation(&read, op)?.ok_or(DeployError::UnknownOperation)?;
        let (Some(plugins), Some(ini)) = (row.plugins_root, row.ini_root) else {
            return Ok(None);
        };
        let plan_id = match row.kind {
            OperationKind::Deploy => row.plan_id,
            OperationKind::Restore => {
                let generation = row.from_generation.ok_or(DeployError::Io)?;
                read.query_row(
                    "SELECT o.plan_id FROM generations g JOIN operations o ON o.id = g.deploy_op \
                     WHERE g.id = ?1",
                    [generation],
                    |row| row.get::<_, Option<i64>>(0),
                )
                .optional()
                .map_err(|_| DeployError::Io)?
                .flatten()
            }
        }
        .ok_or(DeployError::Io)?;
        let profile: i64 = read
            .query_row(
                "SELECT profile_id FROM deployment_plans WHERE id = ?1",
                [plan_id],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        Ok(Some(SettingsRecord {
            roots: SettingsRoots {
                plugins: decode_root(&plugins)?,
                ini: decode_root(&ini)?,
            },
            profile: ProfileId::new(nonnegative(profile)?),
        }))
    }

    fn record_capture(
        &mut self,
        op: OperationId,
        capture: CaptureRecord,
    ) -> Result<(), DeployError> {
        if !capture.role.is_settings() {
            return Err(DeployError::UnsupportedTarget);
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let op_value = sql_id(op.get())?;
        load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        let (sha, len, identity) = match &capture.source {
            Some(source) => (
                Some(source.sha256.as_slice()),
                Some(sql_nonnegative(source.len)?),
                Some(encode_root(&source.identity)),
            ),
            None => (None, None, None),
        };
        transaction
            .execute(
                "INSERT INTO operation_captures \
                 (operation_id, role, leaf, phase, source_sha256, source_len, source_identity, retained) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
                 ON CONFLICT (operation_id, role, leaf) DO UPDATE SET \
                     phase = excluded.phase, source_sha256 = excluded.source_sha256, \
                     source_len = excluded.source_len, source_identity = excluded.source_identity, \
                     retained = excluded.retained",
                params![
                    op_value,
                    capture.role.as_str(),
                    capture.leaf,
                    capture.phase.as_str(),
                    sha,
                    len,
                    identity.as_deref(),
                    capture.retained
                ],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn captures(&mut self, op: OperationId) -> Result<Vec<CaptureRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT role, leaf, phase, source_sha256, source_len, source_identity, retained \
                 FROM operation_captures WHERE operation_id = ?1 ORDER BY role, leaf",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(op.get())?], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<Vec<u8>>>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<Vec<u8>>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut captures = Vec::new();
        for row in rows {
            let (role, leaf, phase, sha_blob, len, identity, retained) =
                row.map_err(|_| DeployError::Io)?;
            let source = match (sha_blob, len, identity) {
                (Some(sha_blob), Some(len), Some(identity)) => Some(CaptureSource {
                    identity: decode_root(&identity)?,
                    sha256: sha(&sha_blob)?,
                    len: nonnegative(len)?,
                }),
                (None, None, None) => None,
                _ => return Err(DeployError::Io),
            };
            captures.push(CaptureRecord {
                role: RootRole::from_token(&role).ok_or(DeployError::Io)?,
                leaf,
                phase: CapturePhase::parse(&phase).ok_or(DeployError::Io)?,
                source,
                retained,
            });
        }
        Ok(captures)
    }

    fn claimed(&mut self, id: PlanId) -> Result<Option<OperationStatus>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        match operation_for_plan(&read, sql_id(id.get())?)? {
            Some(op) => read_status(&read, op),
            None => Ok(None),
        }
    }

    fn root_state(&mut self, data: &RootIdentity) -> Result<RootState, DeployError> {
        let data_blob = encode_root(data);
        let row: Option<(Option<i64>, Option<i64>)> = self
            .connection
            .query_row(
                "SELECT pending_op, active_generation FROM root_leases WHERE data = ?1",
                [data_blob.as_slice()],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        let Some((pending, active)) = row else {
            return Ok(RootState {
                pending: None,
                active: None,
            });
        };
        Ok(RootState {
            pending: pending
                .map(row_id)
                .transpose()?
                .map(OperationId::try_from_u64)
                .transpose()?,
            active: active
                .map(row_id)
                .transpose()?
                .map(GenerationId::try_from_u64)
                .transpose()?,
        })
    }

    fn verify_pending_pair(
        &mut self,
        op: OperationId,
        installation: &RootIdentity,
        data: &RootIdentity,
    ) -> Result<Option<Vec<u8>>, DeployError> {
        let location: Option<Vec<u8>> = self.connection.query_row(
            "SELECT p.location FROM operations o
             JOIN root_leases l ON l.pending_op = o.id AND l.data = o.data AND l.installation = o.installation
             JOIN installations i ON i.id = o.installation_id AND i.data = o.data AND i.installation = o.installation
             JOIN operation_proofs p ON p.operation_id = o.id AND p.location = i.location
             WHERE o.id = ?1 AND o.installation = ?2 AND o.data = ?3",
            params![sql_id(op.get())?, encode_root(installation), encode_root(data)],
            |row| row.get(0),
        ).optional().map_err(|_| DeployError::Io)?;
        location
            .filter(|location| valid_locator(location))
            .map(Some)
            .ok_or(DeployError::TargetUnavailable)
    }

    fn claim(&mut self, claim: Claim) -> Result<OperationId, DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;

        let (
            installation_blob,
            data_blob,
            installation_id,
            kind,
            plan_id,
            from_generation,
            mode,
            plugins_root,
            ini_root,
        ) = match &claim {
            Claim::Deploy(plan) => {
                let plan_value = sql_id(plan.id.get())?;
                if let Some(op) = operation_for_plan(&transaction, plan_value)? {
                    read_status(&transaction, op)?;
                    return Ok(op);
                }
                if read_plan(&transaction, plan.id)?.as_ref() != Some(plan) {
                    return Err(DeployError::StalePlan);
                }
                (
                    encode_root(&plan.installation),
                    encode_root(&plan.data),
                    ensure_installation(
                        &transaction,
                        &encode_root(&plan.installation),
                        &encode_root(&plan.data),
                    )?,
                    "deploy",
                    Some(plan_value),
                    None,
                    plan.mode,
                    plan.settings_roots
                        .as_ref()
                        .map(|roots| encode_root(&roots.plugins)),
                    plan.settings_roots
                        .as_ref()
                        .map(|roots| encode_root(&roots.ini)),
                )
            }
            Claim::Restore {
                installation,
                data,
                generation,
                settings,
            } => {
                let generation_value = sql_id(generation.get())?;
                let stored: Option<(
                    Vec<u8>,
                    Vec<u8>,
                    String,
                    Option<Vec<u8>>,
                    Option<Vec<u8>>,
                    i64,
                )> = transaction
                    .query_row(
                        "SELECT g.data, g.installation, o.mode, g.plugins_root, g.ini_root, \
                                    o.plan_id \
                             FROM generations g JOIN operations o ON o.id = g.deploy_op \
                             WHERE g.id = ?1",
                        [generation_value],
                        |row| {
                            Ok((
                                row.get(0)?,
                                row.get(1)?,
                                row.get(2)?,
                                row.get(3)?,
                                row.get(4)?,
                                row.get(5)?,
                            ))
                        },
                    )
                    .optional()
                    .map_err(|_| DeployError::Io)?;
                let Some((
                    stored_data,
                    stored_installation,
                    stored_mode,
                    stored_plugins,
                    stored_ini,
                    deploy_plan,
                )) = stored
                else {
                    return Err(DeployError::UnknownOperation);
                };
                if stored_data != encode_root(data)
                    || stored_installation != encode_root(installation)
                {
                    return Err(DeployError::TargetUnavailable);
                }
                let stored_settings = match (stored_plugins.clone(), stored_ini.clone()) {
                    (Some(plugins), Some(ini)) => Some(SettingsRoots {
                        plugins: decode_root(&plugins)?,
                        ini: decode_root(&ini)?,
                    }),
                    (None, None) => None,
                    _ => return Err(DeployError::Io),
                };
                if stored_settings != settings.as_ref().map(|settings| settings.roots.clone()) {
                    return Err(DeployError::StalePlan);
                }
                let record = match stored_settings.clone() {
                    Some(roots) => Some(SettingsRecord {
                        roots,
                        profile: ProfileId::new(nonnegative(
                            transaction
                                .query_row(
                                    "SELECT profile_id FROM deployment_plans WHERE id = ?1",
                                    [deploy_plan],
                                    |row| row.get(0),
                                )
                                .map_err(|_| DeployError::Io)?,
                        )?),
                    }),
                    None => None,
                };
                if settings.as_ref() != record.as_ref() {
                    return Err(DeployError::StalePlan);
                }
                let plugins_root = stored_plugins;
                let ini_root = stored_ini;
                (
                    encode_root(installation),
                    encode_root(data),
                    ensure_installation(
                        &transaction,
                        &encode_root(installation),
                        &encode_root(data),
                    )?,
                    "restore",
                    None,
                    Some(generation_value),
                    parse_mode(&stored_mode)?,
                    plugins_root,
                    ini_root,
                )
            }
        };

        let lease = load_or_create_lease(&transaction, &data_blob, &installation_blob)?;
        if lease.installation != installation_blob {
            return Err(DeployError::TargetUnavailable);
        }
        if lease.pending.is_some() {
            return Err(DeployError::Busy);
        }

        match kind {
            "deploy" => {
                if lease.active.is_some() {
                    return Err(DeployError::ActiveDeployment);
                }
            }
            "restore" => {
                if lease.active != from_generation {
                    return Err(DeployError::NoActiveDeployment);
                }
            }
            _ => return Err(DeployError::Io),
        }

        let location: Vec<u8> = transaction
            .query_row(
                "SELECT location FROM installations WHERE id = ?1",
                [installation_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| DeployError::Io)?
            .filter(|location: &Vec<u8>| valid_locator(location))
            .ok_or(DeployError::TargetUnavailable)?;
        transaction
            .execute(
                "INSERT INTO operations \
                 (plan_id, installation_id, installation, data, kind, phase, from_generation, \
                  mode, plugins_root, ini_root) \
                 VALUES (?1, ?2, ?3, ?4, ?5, 'preparing', ?6, ?7, ?8, ?9)",
                params![
                    plan_id,
                    installation_id,
                    installation_blob.as_slice(),
                    data_blob.as_slice(),
                    kind,
                    from_generation,
                    mode.as_str(),
                    plugins_root.as_deref(),
                    ini_root.as_deref()
                ],
            )
            .map_err(|_| DeployError::Io)?;
        let op_value = transaction.last_insert_rowid();
        let op = OperationId::try_from_u64(row_id(op_value)?)?;
        if plugins_root.is_some() {
            // Restore retains its originating deploy's locators. The verified
            // binding cache also covers pre-v12 generations with no locators.
            transaction
                .execute(
                    "UPDATE operations SET (plugins_location, ini_location) = (
                         SELECT coalesce(deploy.plugins_location, loc.plugins_location),
                                coalesce(deploy.ini_location, loc.ini_location)
                         FROM settings_root_locators loc
                         LEFT JOIN generations g ON g.id = ?2
                         LEFT JOIN operations deploy ON deploy.id = g.deploy_op
                         WHERE loc.plugins_root = ?3 AND loc.ini_root = ?4
                     ) WHERE id = ?1",
                    params![op_value, from_generation, plugins_root, ini_root],
                )
                .map_err(|_| DeployError::Io)?;
        }
        transaction
            .execute(
                "INSERT INTO operation_proofs (operation_id, location) VALUES (?1, ?2)",
                params![op_value, location],
            )
            .map_err(|_| DeployError::Io)?;

        let changed = transaction
            .execute(
                "UPDATE root_leases SET pending_op = ?1 \
                 WHERE data = ?2 AND pending_op IS NULL",
                params![op_value, data_blob.as_slice()],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Busy);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(op)
    }

    fn seal(&mut self, op: OperationId, steps: Vec<PreparedStep>) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let row = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if row.phase != Phase::Preparing || !pending_is(&transaction, &row.data, op)? {
            return Err(DeployError::Io);
        }
        let op_value = sql_id(op.get())?;

        let mut ordered: Vec<_> = steps.iter().collect();
        ordered.sort_by_key(|step| step.ordinal);
        let digest = steps_digest(ordered)?;

        for step in &steps {
            let generated =
                deploy_generated(&transaction, row.kind, row.from_generation, step.ordinal);
            let expected_mode = if step.spec.target.target.root.is_settings()
                || matches!(step.spec.output, StepOutput::Settings(_))
                || generated
            {
                DeploymentMode::Copy
            } else {
                row.mode
            };
            if step.op != op
                || step.direction != StepDirection::Forward
                || step.mode != expected_mode
                || (step.spec.pre != step.step_pre.observation
                    && !(step.mode == DeploymentMode::LinuxHardlink
                        && same_identity(&step.spec.pre, &step.step_pre.observation)))
            {
                return Err(DeployError::Io);
            }
            transaction
                .execute(
                    "INSERT INTO operation_steps \
                     (operation_id, ordinal, target, output, original_observation, \
                      original_backup, step_pre_observation, step_pre_backup, spec_pre, \
                      stage_ref, stage_fingerprint, displaced_ref, phase) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'ready')",
                    params![
                        op_value,
                        i64::from(step.ordinal),
                        encode_bound(&step.spec.target)?,
                        encode_output(&step.spec.output),
                        encode_pre_state(&step.spec.original.observation),
                        step.spec.original.backup.map(encode_backup),
                        encode_pre_state(&step.step_pre.observation),
                        step.step_pre.backup.map(encode_backup),
                        encode_pre_state(&step.spec.pre),
                        step.staged.as_ref().map(|(at, _)| encode_stage(*at)),
                        step.staged.as_ref().map(|(_, fp)| encode_fingerprint(fp)),
                        encode_backup(step.retain)
                    ],
                )
                .map_err(|_| DeployError::Io)?;
        }

        if transaction.execute(
            "UPDATE operation_proofs SET intents_sha = ?1 WHERE operation_id = ?2 AND intents_sha IS NULL",
            params![digest.as_slice(), op_value],
        ).map_err(|_| DeployError::Io)? != 1 {
            return Err(DeployError::Io);
        }
        let changed = transaction
            .execute(
                "UPDATE operations SET phase = 'prepared' \
                 WHERE id = ?1 AND phase = 'preparing'",
                [op_value],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        read_steps(&transaction, op)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn set_phase(&mut self, op: OperationId, from: Phase, to: Phase) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let row = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if !matches!(
            (row.kind, from, to),
            (OperationKind::Deploy, Phase::Prepared, Phase::Applying)
                | (OperationKind::Deploy, Phase::Applying, Phase::RollingBack)
                | (OperationKind::Restore, Phase::Prepared, Phase::Restoring)
        ) || row.phase != from
            || !pending_is(&transaction, &row.data, op)?
            || read_displacement(&transaction, op)?.is_some()
        {
            return Err(DeployError::Io);
        }
        read_steps(&transaction, op)?;
        let changed = transaction
            .execute(
                "UPDATE operations SET phase = ?1 WHERE id = ?2 AND phase = ?3 \
                 AND EXISTS (SELECT 1 FROM root_leases WHERE pending_op = ?2)",
                params![phase_text(to), sql_id(op.get())?, phase_text(from)],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn record_step(
        &mut self,
        op: OperationId,
        ordinal: u32,
        from: StepPhase,
        to: StepPhase,
        evidence: Option<Evidence>,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let operation = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        let op_value = sql_id(op.get())?;
        let (phase, pre, stage, undo, target, output): (
            String,
            Vec<u8>,
            Option<Vec<u8>>,
            Option<Vec<u8>>,
            Vec<u8>,
            Vec<u8>,
        ) = transaction
            .query_row(
                "SELECT phase, step_pre_observation, stage_fingerprint, undo, target, output \
                 FROM operation_steps WHERE operation_id = ?1 AND ordinal = ?2",
                params![op_value, ordinal],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .map_err(|_| DeployError::Io)?;
        if parse_step_phase(&phase)? != from
            || !pending_is(&transaction, &operation.data, op)?
            || read_displacement(&transaction, op)?.is_some()
        {
            return Err(DeployError::Io);
        }
        let pre = decode_pre_state(&pre)?;
        let stage = stage.as_deref().map(decode_fingerprint).transpose()?;
        let target = decode_bound(&target)?;
        let output = decode_output(&output)?;
        let mode = if target.target.root.is_settings()
            || matches!(output, StepOutput::Settings(_))
            || deploy_generated(
                &transaction,
                operation.kind,
                operation.from_generation,
                ordinal,
            ) {
            DeploymentMode::Copy
        } else {
            operation.mode
        };
        // A restore step starts from the managed publication and may have been
        // edited in place; a rollback of a forward deploy step (no undo) starts
        // from that step's unmanaged original and is compared exactly.
        let pre_is_publication = operation.kind == OperationKind::Restore;
        use StepPhase::{Applied, Attempting, Ready, UndoAttempting, Undone};
        let legal = match (operation.phase, from, to, evidence.as_ref()) {
            (Phase::Applying | Phase::Restoring, Ready, Attempting, None) => true,
            (Phase::Restoring, Applied, Attempting, Some(evidence)) => matches_step_state(
                &pre,
                stage.as_ref(),
                false,
                mode,
                pre_is_publication,
                evidence,
            ),
            (Phase::Applying | Phase::Restoring, Attempting, Applied, Some(evidence)) => {
                matches_step_state(&pre, stage.as_ref(), true, mode, false, evidence)
            }
            (Phase::RollingBack, Attempting | Applied, UndoAttempting, None) => undo.is_some(),
            (Phase::RollingBack, UndoAttempting, Undone, Some(evidence)) => undo
                .as_deref()
                .map(decode_prepared)
                .transpose()?
                .as_ref()
                .is_some_and(|undo| matches_post(undo, evidence)),
            (Phase::RollingBack, Ready | Attempting, Undone, Some(evidence)) => {
                undo.is_none()
                    && matches_step_state(&pre, stage.as_ref(), false, mode, false, evidence)
            }
            _ => false,
        };
        if !legal {
            return Err(DeployError::Io);
        }
        let evidence = evidence.map(|evidence| encode_evidence(&evidence));
        let changed = transaction
            .execute(
                "UPDATE operation_steps SET phase = ?1, observed = ?2 \
                 WHERE operation_id = ?3 AND ordinal = ?4 AND phase = ?5 \
                 AND EXISTS (SELECT 1 FROM root_leases WHERE pending_op = ?3)",
                params![
                    step_phase_text(to),
                    evidence.as_deref(),
                    sql_id(op.get())?,
                    i64::from(ordinal),
                    step_phase_text(from)
                ],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn block(&mut self, op: OperationId, error: Option<DeployError>) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let row = load_operation(&self.connection, op)?.ok_or(DeployError::UnknownOperation)?;
        if row.phase.is_terminal() || !pending_is(&self.connection, &row.data, op)? {
            return Err(DeployError::UnknownOperation);
        }
        let changed = self
            .connection
            .execute(
                "UPDATE operations SET blocker = ?1 WHERE id = ?2",
                params![error.map(|error| error.as_str()), sql_id(op.get())?],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::UnknownOperation);
        }
        Ok(())
    }

    fn block_displacement(
        &mut self,
        op: OperationId,
        step: &PreparedStep,
        at: BackupRef,
        evidence: &Evidence,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let operation = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if !pending_is(&transaction, &operation.data, op)? {
            return Err(DeployError::UnknownOperation);
        }
        let row = read_steps(&transaction, op)?
            .into_iter()
            .find(|row| row.prepared.ordinal == step.ordinal)
            .ok_or(DeployError::Io)?;
        let sealed = match step.direction {
            StepDirection::Forward => step == &row.prepared,
            StepDirection::Undo => row.undo.as_ref() == Some(step),
        };
        if !sealed || operation.phase.is_terminal() {
            return Err(DeployError::Io);
        }
        let op_value = sql_id(op.get())?;
        write_displacement(
            &transaction,
            op_value,
            step,
            at,
            evidence,
            SlotState::Displaced,
        )?;
        transaction
            .execute(
                "UPDATE operations SET blocker = 'recovery_conflict' WHERE id = ?1",
                [op_value],
            )
            .map_err(|_| DeployError::Io)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn record_unreadable_retain(
        &mut self,
        op: OperationId,
        step: &PreparedStep,
        at: BackupRef,
        evidence: &Evidence,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let operation = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if !pending_is(&transaction, &operation.data, op)? || operation.phase.is_terminal() {
            return Err(DeployError::UnknownOperation);
        }
        let row = read_steps(&transaction, op)?
            .into_iter()
            .find(|row| row.prepared.ordinal == step.ordinal)
            .ok_or(DeployError::Io)?;
        let sealed = match step.direction {
            StepDirection::Forward => step == &row.prepared,
            StepDirection::Undo => row.undo.as_ref() == Some(step),
        };
        if !sealed {
            return Err(DeployError::Io);
        }
        write_displacement(
            &transaction,
            sql_id(op.get())?,
            step,
            at,
            evidence,
            SlotState::Unknown,
        )?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn record_readable_slot(
        &mut self,
        op: OperationId,
        step: &PreparedStep,
        at: BackupRef,
        evidence: &Evidence,
    ) -> Result<(), DeployError> {
        // Normal recovery inspects many clean slots; only a slot that already
        // has history can be superseded, so avoid a write transaction for the
        // common case.
        if !has_slot_history(&self.connection, op, step, at)? {
            return Ok(());
        }
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let operation = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if !pending_is(&transaction, &operation.data, op)? || operation.phase.is_terminal() {
            return Err(DeployError::UnknownOperation);
        }
        let row = read_steps(&transaction, op)?
            .into_iter()
            .find(|row| row.prepared.ordinal == step.ordinal)
            .ok_or(DeployError::Io)?;
        let sealed = match step.direction {
            StepDirection::Forward => step == &row.prepared,
            StepDirection::Undo => row.undo.as_ref() == Some(step),
        };
        if !sealed {
            return Err(DeployError::Io);
        }
        write_readable_slot(&transaction, sql_id(op.get())?, step, at, evidence)?;
        transaction.commit().map_err(|_| DeployError::Io)
    }

    fn has_unresolved_displacement(&mut self, op: OperationId) -> Result<bool, DeployError> {
        Ok(read_displacement(&self.connection, op)?.is_some())
    }

    fn finish(&mut self, op: OperationId, how: Finalize) -> Result<OperationStatus, DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let row = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if !pending_is(&transaction, &row.data, op)? {
            return Err(DeployError::UnknownOperation);
        }
        let steps = read_steps(&transaction, op)?;
        if read_displacement(&transaction, op)?.is_some() {
            return Err(DeployError::RecoveryConflict);
        }
        let op_value = sql_id(op.get())?;
        let data_blob = row.data.clone();

        match how {
            Finalize::DeployCommitted => {
                if row.kind != OperationKind::Deploy
                    || row.phase != Phase::Applying
                    || row.blocker.is_some()
                    || !steps.iter().all(|step| step.phase == StepPhase::Applied)
                {
                    return Err(DeployError::Io);
                }
                transaction
                    .execute(
                        "INSERT INTO generations \
                         (deploy_op, data, installation, plugins_root, ini_root) \
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![
                            op_value,
                            row.data.as_slice(),
                            row.installation.as_slice(),
                            row.plugins_root.as_deref(),
                            row.ini_root.as_deref()
                        ],
                    )
                    .map_err(|_| DeployError::Io)?;
                let generation_value = transaction.last_insert_rowid();
                let changed = transaction
                    .execute(
                        "UPDATE operations SET phase = 'completed', result_generation = ?1 \
                         WHERE id = ?2 AND phase = 'applying'",
                        params![generation_value, op_value],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
                let changed = transaction
                    .execute(
                        "UPDATE root_leases SET pending_op = NULL, active_generation = ?1 \
                         WHERE data = ?2 AND pending_op = ?3 AND active_generation IS NULL",
                        params![generation_value, data_blob.as_slice(), op_value],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
            }
            Finalize::RestoreCompleted => {
                if row.kind != OperationKind::Restore
                    || row.phase != Phase::Restoring
                    || row.blocker.is_some()
                    || !steps.iter().all(|step| step.phase == StepPhase::Applied)
                {
                    return Err(DeployError::Io);
                }
                let changed = transaction
                    .execute(
                        "UPDATE operations SET phase = 'completed' \
                         WHERE id = ?1 AND phase = 'restoring'",
                        [op_value],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
                let changed = transaction
                    .execute(
                        "UPDATE root_leases SET pending_op = NULL, active_generation = NULL \
                         WHERE data = ?1 AND pending_op = ?2 AND active_generation = ?3",
                        params![data_blob.as_slice(), op_value, row.from_generation],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
            }
            Finalize::RolledBack => {
                if row.kind != OperationKind::Deploy
                    || row.phase != Phase::RollingBack
                    || row.blocker.is_some()
                    || !steps.iter().all(|step| step.phase == StepPhase::Undone)
                {
                    return Err(DeployError::Io);
                }
                let changed = transaction
                    .execute(
                        "UPDATE operations SET phase = 'rolled_back', blocker = NULL \
                         WHERE id = ?1 AND phase = 'rolling_back'",
                        [op_value],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
                clear_pending(&transaction, &data_blob, op)?;
            }
            Finalize::Cancelled => {
                if !matches!(row.phase, Phase::Preparing | Phase::Prepared) {
                    return Err(DeployError::Io);
                }
                let changed = transaction
                    .execute(
                        "UPDATE operations SET phase = 'cancelled', blocker = NULL \
                         WHERE id = ?1 AND phase IN ('preparing', 'prepared')",
                        [op_value],
                    )
                    .map_err(|_| DeployError::Io)?;
                if changed != 1 {
                    return Err(DeployError::Io);
                }
                clear_pending(&transaction, &data_blob, op)?;
            }
        }

        let status = read_status(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok(status)
    }

    fn status(&mut self, op: OperationId) -> Result<Option<OperationStatus>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        read_status(&read, op)
    }

    fn steps(&mut self, op: OperationId) -> Result<Vec<StepRecord>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        read_steps(&read, op)
    }

    fn generation(&mut self, id: GenerationId) -> Result<GenerationRecord, DeployError> {
        let generation_value = sql_id(id.get())?;
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let row: Option<(i64, Vec<u8>, Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>)> = read
            .query_row(
                "SELECT deploy_op, data, installation, plugins_root, ini_root \
                 FROM generations WHERE id = ?1",
                [generation_value],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        let Some((deploy, data, installation, plugins_root, ini_root)) = row else {
            return Err(DeployError::UnknownOperation);
        };
        let deploy = OperationId::try_from_u64(row_id(deploy)?)?;

        let operation = load_operation(&read, deploy)?.ok_or(DeployError::UnknownOperation)?;
        if operation.data != data
            || operation.installation != installation
            || operation.result_generation != Some(generation_value)
            || operation.plugins_root != plugins_root
            || operation.ini_root != ini_root
        {
            return Err(DeployError::Io);
        }
        if operation.kind != OperationKind::Deploy || operation.phase != Phase::Completed {
            return Err(DeployError::Io);
        }
        let plan_id = operation.plan_id.ok_or(DeployError::Io)?;
        let profile: i64 = read
            .query_row(
                "SELECT profile_id FROM deployment_plans WHERE id = ?1",
                [plan_id],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        let settings = match (plugins_root, ini_root) {
            (Some(plugins), Some(ini)) => Some(SettingsRecord {
                roots: SettingsRoots {
                    plugins: decode_root(&plugins)?,
                    ini: decode_root(&ini)?,
                },
                profile: ProfileId::new(nonnegative(profile)?),
            }),
            (None, None) => None,
            _ => return Err(DeployError::Io),
        };

        Ok(GenerationRecord {
            id,
            deploy,
            mode: operation.mode,
            profile: ProfileId::new(nonnegative(profile)?),
            settings,
            steps: read_steps(&read, deploy)?,
        })
    }

    fn record_undo(
        &mut self,
        op: OperationId,
        ordinal: u32,
        undo: PreparedStep,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        let op_value = sql_id(op.get())?;
        let operation = load_operation(&transaction, op)?.ok_or(DeployError::UnknownOperation)?;
        if operation.kind != OperationKind::Deploy
            || operation.phase != Phase::RollingBack
            || !pending_is(&transaction, &operation.data, op)?
            || read_displacement(&transaction, op)?.is_some()
        {
            return Err(DeployError::UnknownOperation);
        }
        let row = read_steps(&transaction, op)?
            .into_iter()
            .find(|row| row.prepared.ordinal == ordinal)
            .ok_or(DeployError::UnknownOperation)?;
        if row.undo.is_some() || !matches!(row.phase, StepPhase::Attempting | StepPhase::Applied) {
            return Err(DeployError::Io);
        }
        validate_undo(&row.prepared, &undo)?;
        let encoded = encode_prepared(&undo)?;
        let changed = transaction
            .execute(
                "UPDATE operation_steps SET undo = ?1 \
                 WHERE operation_id = ?2 AND ordinal = ?3 AND undo IS NULL",
                params![encoded.as_slice(), op_value, i64::from(ordinal)],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }
}

fn gate_error(error: GateError) -> DeployError {
    match error {
        GateError::Busy => DeployError::Busy,
        GateError::Unavailable | GateError::Io => DeployError::Io,
    }
}

fn ensure_installation(
    connection: &Connection,
    installation: &[u8],
    data: &[u8],
) -> Result<i64, DeployError> {
    let existing: Option<i64> = connection
        .query_row(
            "SELECT id FROM installations WHERE installation = ?1 AND data = ?2",
            params![installation, data],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    if let Some(id) = existing {
        return Ok(id);
    }
    connection
        .execute(
            "INSERT INTO installations (selected, location, installation, data, game_key) \
             VALUES (0, ?1, ?2, ?3, ?4)",
            params![empty_locator(), installation, data, DEFAULT_GAME_KEY],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(connection.last_insert_rowid())
}

struct LeaseRow {
    installation: Vec<u8>,
    pending: Option<i64>,
    active: Option<i64>,
}

fn load_or_create_lease(
    connection: &Connection,
    data: &[u8],
    installation: &[u8],
) -> Result<LeaseRow, DeployError> {
    let row: Option<(Vec<u8>, Option<i64>, Option<i64>)> = connection
        .query_row(
            "SELECT installation, pending_op, active_generation FROM root_leases \
             WHERE data = ?1",
            [data],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    if let Some((installation, pending, active)) = row {
        return Ok(LeaseRow {
            installation,
            pending,
            active,
        });
    }
    connection
        .execute(
            "INSERT INTO root_leases (data, installation) VALUES (?1, ?2)",
            params![data, installation],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(LeaseRow {
        installation: installation.to_vec(),
        pending: None,
        active: None,
    })
}

struct OperationRow {
    kind: OperationKind,
    phase: Phase,
    from_generation: Option<i64>,
    result_generation: Option<i64>,
    blocker: Option<String>,
    installation: Vec<u8>,
    data: Vec<u8>,
    plan_id: Option<i64>,
    mode: DeploymentMode,
    plugins_root: Option<Vec<u8>>,
    ini_root: Option<Vec<u8>>,
}

fn load_operation(
    connection: &Connection,
    op: OperationId,
) -> Result<Option<OperationRow>, DeployError> {
    let row: Option<(
        String,
        String,
        Option<i64>,
        Option<i64>,
        Option<String>,
        Vec<u8>,
        Vec<u8>,
        Option<i64>,
        String,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    )> = connection
        .query_row(
            "SELECT kind, phase, from_generation, result_generation, blocker, \
                  installation, data, plan_id, mode, plugins_root, ini_root \
             FROM operations WHERE id = ?1",
            [sql_id(op.get())?],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                    row.get(10)?,
                ))
            },
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    let Some((
        kind,
        phase,
        from_generation,
        result_generation,
        blocker,
        installation,
        data,
        plan_id,
        mode,
        plugins_root,
        ini_root,
    )) = row
    else {
        return Ok(None);
    };
    let kind = parse_kind(&kind)?;
    let phase = parse_phase(&phase)?;
    if !match kind {
        OperationKind::Deploy => {
            phase != Phase::Restoring
                && plan_id.is_some()
                && from_generation.is_none()
                && result_generation.is_some() == (phase == Phase::Completed)
        }
        OperationKind::Restore => {
            !matches!(
                phase,
                Phase::Applying | Phase::RollingBack | Phase::RolledBack
            ) && plan_id.is_none()
                && from_generation.is_some()
                && result_generation.is_none()
        }
    } {
        return Err(DeployError::Io);
    }
    Ok(Some(OperationRow {
        kind,
        phase,
        from_generation,
        result_generation,
        blocker,
        installation,
        data,
        plan_id,
        mode: parse_mode(&mode)?,
        plugins_root,
        ini_root,
    }))
}

fn read_status(
    connection: &Connection,
    op: OperationId,
) -> Result<Option<OperationStatus>, DeployError> {
    let Some(row) = load_operation(connection, op)? else {
        return Ok(None);
    };
    let steps = read_steps(connection, op)?;
    let latest = latest_observations(connection, op)?;
    // Any slot with history is decided by its latest observation, never by an
    // earlier step or apply-time observation for the same slot.
    let recorded: BTreeSet<BackupRef> = latest.iter().map(|slot| slot.at).collect();
    let mut retained = BTreeSet::new();
    for row in &steps {
        retained.extend(row.prepared.spec.original.backup);
        retained.extend(row.prepared.step_pre.backup);
        if let Some(undo) = &row.undo {
            retained.extend(undo.step_pre.backup);
        }
        let confirmed = row
            .evidence
            .as_ref()
            .is_some_and(|evidence| observed_retention(&evidence.retained));
        // The canonical retain is known only when the step's own evidence
        // observed it and no later slot history exists. History is applied
        // below from its latest observation only.
        let settled = if row.phase == StepPhase::Undone {
            row.undo.as_ref().unwrap_or(&row.prepared)
        } else {
            &row.prepared
        };
        if confirmed && !recorded.contains(&settled.retain) {
            retained.insert(settled.retain);
        }
    }
    // Only a latest observation that positively read an artifact is
    // advertised; an unreadable slot is not known.
    retained.extend(
        latest
            .iter()
            .filter(|slot| unresolved(slot) && observed_retention(&slot.evidence.retained))
            .map(|slot| slot.at),
    );
    let unresolved = latest.iter().any(unresolved);
    let generation = match (row.kind, row.phase) {
        (OperationKind::Deploy, Phase::Completed) => row.result_generation,
        (OperationKind::Restore, Phase::Completed) => None,
        _ => row.result_generation.or(row.from_generation),
    };
    Ok(Some(OperationStatus {
        id: op,
        kind: row.kind,
        phase: row.phase,
        generation: generation
            .map(row_id)
            .transpose()?
            .map(GenerationId::try_from_u64)
            .transpose()?,
        blocker: if unresolved {
            Some(DeployError::RecoveryConflict)
        } else {
            row.blocker.as_deref().map(parse_error).transpose()?
        },
        retained: retained.into_iter().collect(),
    }))
}

fn read_steps(connection: &Connection, op: OperationId) -> Result<Vec<StepRecord>, DeployError> {
    let operation = load_operation(connection, op)?.ok_or(DeployError::UnknownOperation)?;
    let (kind, deploy) = step_context(connection, op)?;
    let digest: Option<Vec<u8>> = connection
        .query_row(
            "SELECT intents_sha FROM operation_proofs WHERE operation_id = ?1",
            [sql_id(op.get())?],
            |row| row.get(0),
        )
        .map_err(|_| DeployError::Io)?;
    let approved = operation
        .plan_id
        .map(|plan| {
            let plan = read_plan(connection, PlanId::try_from_u64(row_id(plan)?)?)?
                .ok_or(DeployError::Io)?;
            if encode_root(&plan.installation) != operation.installation
                || encode_root(&plan.data) != operation.data
            {
                return Err(DeployError::Io);
            }
            Ok(plan.intents)
        })
        .transpose()?;
    let bindings = deploy
        .map(|deploy| deploy_bindings(connection, deploy))
        .transpose()?;
    let rows = {
        let mut statement = connection
            .prepare(
                "SELECT operation_id, ordinal, target, output, original_observation, \
                 original_backup, step_pre_observation, step_pre_backup, spec_pre, stage_ref, \
                 stage_fingerprint, displaced_ref, phase, observed, undo \
                 FROM operation_steps WHERE operation_id = ?1 ORDER BY ordinal ASC",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(op.get())?], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, Option<Vec<u8>>>(5)?,
                    row.get::<_, Vec<u8>>(6)?,
                    row.get::<_, Option<Vec<u8>>>(7)?,
                    row.get::<_, Option<Vec<u8>>>(8)?,
                    row.get::<_, Option<Vec<u8>>>(9)?,
                    row.get::<_, Option<Vec<u8>>>(10)?,
                    row.get::<_, Vec<u8>>(11)?,
                    row.get::<_, String>(12)?,
                    row.get::<_, Option<Vec<u8>>>(13)?,
                    row.get::<_, Option<Vec<u8>>>(14)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| DeployError::Io)?
    };

    let mut steps = Vec::with_capacity(rows.len());
    for (
        owner,
        ordinal,
        target,
        output,
        original_observation,
        original_backup,
        step_pre_observation,
        step_pre_backup,
        spec_pre,
        stage_ref,
        stage_fingerprint,
        displaced_ref,
        phase,
        observed,
        undo,
    ) in rows
    {
        if OperationId::try_from_u64(row_id(owner)?)? != op {
            return Err(DeployError::Io);
        }
        let ordinal = u32::try_from(ordinal).map_err(|_| DeployError::Io)?;
        let target = decode_bound(&target)?;
        let original_observation = decode_pre_state(&original_observation)?;
        let original_backup = original_backup.as_deref().map(decode_backup).transpose()?;
        let expected_original = match &original_observation {
            PreState::Absent => None,
            PreState::Regular(_) => Some(match kind {
                OperationKind::Deploy => BackupRef::from_record(
                    op,
                    ordinal,
                    StepDirection::Forward,
                    BackupSlot::Original,
                ),
                OperationKind::Restore => bindings
                    .as_ref()
                    .and_then(|bindings| bindings.get(&ordinal))
                    .and_then(|binding| binding.original_backup)
                    .ok_or(DeployError::Io)?,
            }),
        };
        if original_backup != expected_original {
            return Err(DeployError::Io);
        }
        if kind == OperationKind::Restore {
            let binding = bindings
                .as_ref()
                .and_then(|bindings| bindings.get(&ordinal))
                .ok_or(DeployError::Io)?;
            if binding.target != target || binding.original != original_observation {
                return Err(DeployError::Io);
            }
        }

        let step_pre_observation = decode_pre_state(&step_pre_observation)?;
        let step_pre_backup = step_pre_backup.as_deref().map(decode_backup).transpose()?;
        // Rows written before the reviewed pre-state was stored separately
        // used the step pre-image as the reviewed state.
        let spec_pre = spec_pre
            .as_deref()
            .map(decode_pre_state)
            .transpose()?
            .unwrap_or_else(|| step_pre_observation.clone());
        if step_pre_backup.is_some_and(|at| {
            at != BackupRef::from_record(op, ordinal, StepDirection::Forward, BackupSlot::Step)
        }) || step_pre_backup.is_none() != matches!(step_pre_observation, PreState::Absent)
        {
            return Err(DeployError::Io);
        }
        let staged = match (stage_ref.as_deref(), stage_fingerprint.as_deref()) {
            (Some(at), Some(fingerprint)) => {
                let at = decode_stage(at)?;
                if at != StageRef::from_record(op, ordinal, StepDirection::Forward) {
                    return Err(DeployError::Io);
                }
                Some((at, decode_fingerprint(fingerprint)?))
            }
            (None, None) => None,
            _ => return Err(DeployError::Io),
        };
        let retain = decode_backup(&displaced_ref)?;
        if retain
            != BackupRef::from_record(op, ordinal, StepDirection::Forward, BackupSlot::Displaced)
        {
            return Err(DeployError::Io);
        }
        let output = decode_output(&output)?;
        match (&kind, &original_observation, &output) {
            (OperationKind::Deploy, _, StepOutput::Source(_) | StepOutput::Settings(_)) => {}
            (OperationKind::Restore, PreState::Absent, StepOutput::Absent) => {}
            (OperationKind::Restore, PreState::Regular(_), StepOutput::Original(at))
                if Some(*at) == expected_original => {}
            _ => return Err(DeployError::Io),
        }

        let prepared = PreparedStep {
            op,
            ordinal,
            direction: StepDirection::Forward,
            mode: if target.target.root.is_settings()
                || matches!(output, StepOutput::Settings(_))
                || deploy_generated(connection, kind, operation.from_generation, ordinal)
            {
                DeploymentMode::Copy
            } else {
                operation.mode
            },
            spec: StepSpec {
                target,
                original: PreImage {
                    observation: original_observation,
                    backup: original_backup,
                },
                pre: spec_pre,
                output,
            },
            step_pre: PreImage {
                observation: step_pre_observation,
                backup: step_pre_backup,
            },
            staged,
            retain,
        };
        if !stage_matches_output(&prepared, &prepared.spec.original.observation) {
            return Err(DeployError::Io);
        }
        if let Some(approved) = &approved {
            let intent = approved.get(ordinal as usize).ok_or(DeployError::Io)?;
            if !marduk_core::deployment::same_bound_target(&prepared.spec.target, &intent.target)
                || prepared.spec.original.observation != intent.original
                || prepared.spec.pre != intent.original
                || prepared.spec.output != intent.output()?
                || !intent.check_stage_metadata(&prepared)
            {
                return Err(DeployError::Io);
            }
        } else if !prepared.spec.target.target.root.is_settings()
            && !prepared_restore_is_generated(connection, kind, operation.from_generation, ordinal)
            && bindings
                .as_ref()
                .and_then(|bindings| bindings.get(&ordinal))
                .is_none_or(|binding| {
                    binding.managed != prepared.spec.pre
                        && !(operation.mode == DeploymentMode::LinuxHardlink
                            && same_identity(&binding.managed, &prepared.spec.pre))
                })
        {
            return Err(DeployError::Io);
        }
        let undo = undo
            .as_deref()
            .map(decode_prepared)
            .transpose()?
            .map(|undo| {
                validate_undo(&prepared, &undo)?;
                Ok::<PreparedStep, DeployError>(undo)
            })
            .transpose()?;
        let phase = parse_step_phase(&phase)?;
        let evidence = observed.as_deref().map(decode_evidence).transpose()?;
        use StepPhase::{Applied, Attempting, Ready, UndoAttempting, Undone};
        let valid_evidence = match (phase, &evidence, &undo) {
            (Ready, None, None) | (Attempting, None, _) | (UndoAttempting, None, Some(_)) => true,
            (Attempting, Some(evidence), None) if kind == OperationKind::Restore => {
                matches_pre(&prepared, evidence)
            }
            (Applied, Some(evidence), _) => matches_post(&prepared, evidence),
            (Undone, Some(evidence), Some(undo)) => matches_post(undo, evidence),
            (Undone, Some(evidence), None) => matches_pre(&prepared, evidence),
            _ => false,
        };
        let valid_phase = match operation.phase {
            Phase::Preparing | Phase::Prepared | Phase::Cancelled => phase == Ready,
            Phase::Applying | Phase::Restoring => matches!(phase, Ready | Attempting | Applied),
            Phase::RollingBack => true,
            Phase::Completed => phase == Applied,
            Phase::RolledBack => phase == Undone,
        };
        if !valid_evidence
            || !valid_phase
            || (undo.is_some()
                && !matches!(operation.phase, Phase::RollingBack | Phase::RolledBack))
        {
            return Err(DeployError::Io);
        }
        steps.push(StepRecord {
            prepared,
            phase,
            evidence,
            undo,
        });
    }
    match digest {
        Some(digest)
            if operation.phase != Phase::Preparing
                && digest == steps_digest(steps.iter().map(|row| &row.prepared))?
                && approved
                    .as_ref()
                    .map(Vec::len)
                    .or_else(|| bindings.as_ref().map(BTreeMap::len))
                    == Some(steps.len()) =>
        {
            Ok(steps)
        }
        None if steps.is_empty()
            && matches!(operation.phase, Phase::Preparing | Phase::Cancelled) =>
        {
            Ok(steps)
        }
        _ => Err(DeployError::Io),
    }
}

fn step_context(
    connection: &Connection,
    op: OperationId,
) -> Result<(OperationKind, Option<OperationId>), DeployError> {
    let row = load_operation(connection, op)?.ok_or(DeployError::UnknownOperation)?;
    let deploy = match row.kind {
        OperationKind::Deploy => None,
        OperationKind::Restore => {
            let from_generation = row.from_generation.ok_or(DeployError::Io)?;
            let deploy: i64 = connection
                .query_row(
                    "SELECT g.deploy_op FROM generations g JOIN operations d ON d.id = g.deploy_op
                     WHERE g.id = ?1 AND g.data = ?2 AND g.installation = ?3
                     AND d.data = g.data AND d.installation = g.installation
                     AND d.result_generation = g.id AND d.kind = 'deploy' AND d.phase = 'completed'",
                    params![from_generation, row.data, row.installation],
                    |row| row.get(0),
                )
                .map_err(|_| DeployError::Io)?;
            Some(OperationId::try_from_u64(row_id(deploy)?)?)
        }
    };
    Ok((row.kind, deploy))
}

#[derive(Clone)]
struct DeployBinding {
    target: BoundTarget,
    original: PreState,
    original_backup: Option<BackupRef>,
    managed: PreState,
}

fn prepared_restore_is_generated(
    connection: &Connection,
    kind: OperationKind,
    from_generation: Option<i64>,
    ordinal: u32,
) -> bool {
    deploy_generated(connection, kind, from_generation, ordinal)
}

fn deploy_generated(
    connection: &Connection,
    kind: OperationKind,
    from_generation: Option<i64>,
    ordinal: u32,
) -> bool {
    if kind != OperationKind::Restore {
        return false;
    }
    let Some(generation) = from_generation else {
        return false;
    };
    let output: Option<Vec<u8>> = connection
        .query_row(
            "SELECT s.output FROM operation_steps s \
             JOIN generations g ON g.deploy_op = s.operation_id \
             WHERE g.id = ?1 AND s.ordinal = ?2",
            params![generation, i64::from(ordinal)],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    output
        .and_then(|blob| decode_output(&blob).ok())
        .is_some_and(|output| matches!(output, StepOutput::Settings(_)))
}

fn deploy_bindings(
    connection: &Connection,
    deploy: OperationId,
) -> Result<BTreeMap<u32, DeployBinding>, DeployError> {
    read_steps(connection, deploy)?
        .into_iter()
        .map(|row| {
            let step = row.prepared;
            let (_, managed) = step.staged.ok_or(DeployError::Io)?;
            Ok((
                step.ordinal,
                DeployBinding {
                    target: step.spec.target,
                    original: step.spec.original.observation,
                    original_backup: step.spec.original.backup,
                    managed: PreState::Regular(managed),
                },
            ))
        })
        .collect()
}

fn stage_matches_output(step: &PreparedStep, original: &PreState) -> bool {
    match (&step.spec.output, &step.staged, original) {
        (StepOutput::Absent, None, _) => true,
        (StepOutput::Source(source), Some((_, fp)), _) => {
            fp.len == source.len && fp.sha256 == source.sha256
        }
        (StepOutput::Settings(digest), Some((_, fp)), _) => {
            fp.len == digest.len && fp.sha256 == digest.sha256
        }
        (StepOutput::Original(_), Some((_, fp)), PreState::Regular(original)) => {
            fp.len == original.len
                && fp.sha256 == original.sha256
                && fp.metadata == original.metadata
        }
        _ => false,
    }
}

fn plan_digest(plan: &DeploymentPlan) -> Result<[u8; 32], DeployError> {
    let mut digest = Sha256::new();
    digest.update(b"marduk-plan-v4");
    digest.update(plan.profile.get().to_le_bytes());
    digest.update(plan.revision.as_bytes());
    digest.update(plan.mode.as_str().as_bytes());
    digest.update(plan.settings.as_str().as_bytes());
    match &plan.inventory {
        Some(inventory) => {
            digest.update([1]);
            digest.update(inventory);
        }
        None => digest.update([0]),
    }
    match &plan.settings_roots {
        Some(roots) => {
            digest.update([1]);
            hash_record(&mut digest, &encode_root(&roots.plugins));
            hash_record(&mut digest, &encode_root(&roots.ini));
        }
        None => digest.update([0]),
    }
    match &plan.settings_seal {
        Some(seal) => {
            digest.update([1]);
            digest.update(seal);
        }
        None => digest.update([0]),
    }
    hash_record(&mut digest, &encode_root(&plan.installation));
    hash_record(&mut digest, &encode_root(&plan.data));
    for intent in &plan.intents {
        hash_record(&mut digest, &encode_bound(&intent.target)?);
        match &intent.payload {
            IntentPayload::Library(source) => {
                digest.update([0]);
                hash_record(&mut digest, &encode_source(source));
            }
            IntentPayload::Settings(payload) | IntentPayload::LockedSettings(payload) => {
                digest.update([
                    if matches!(intent.payload, IntentPayload::LockedSettings(_)) {
                        2
                    } else {
                        1
                    },
                ]);
                hash_record(&mut digest, &payload.bytes);
                digest.update(payload.sha256);
                digest.update(payload.len.to_le_bytes());
            }
            IntentPayload::Timestamped {
                source,
                unix_seconds,
            } => {
                digest.update([3, u8::from(source.is_some())]);
                if let Some(source) = source {
                    hash_record(&mut digest, &encode_source(source));
                }
                digest.update(unix_seconds.to_le_bytes());
            }
        }
        hash_record(&mut digest, &encode_pre_state(&intent.original));
    }
    Ok(digest.finalize().into())
}

fn steps_digest<'a>(
    steps: impl IntoIterator<Item = &'a PreparedStep>,
) -> Result<[u8; 32], DeployError> {
    let mut digest = Sha256::new();
    digest.update(b"marduk-seal-v2");
    for step in steps {
        hash_record(&mut digest, &encode_prepared(step)?);
        hash_record(&mut digest, &encode_backup(step.alternate_displacement()));
    }
    Ok(digest.finalize().into())
}

fn hash_record(digest: &mut Sha256, bytes: &[u8]) {
    digest.update((bytes.len() as u64).to_le_bytes());
    digest.update(bytes);
}

fn direction_tag(direction: StepDirection) -> i64 {
    match direction {
        StepDirection::Forward => 0,
        StepDirection::Undo => 1,
    }
}

pub(crate) fn has_prepared_artifacts(
    connection: &Connection,
    op: OperationId,
    ordinal: u32,
    direction: StepDirection,
) -> Result<bool, DeployError> {
    connection
        .query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM operation_steps
                 WHERE operation_id = ?1 AND ordinal = ?2 AND (?3 = 0 OR undo IS NOT NULL)
                 UNION ALL
                 SELECT 1 FROM displacement_observations
                 WHERE operation_id = ?1 AND ordinal = ?2 AND direction = ?3
                 UNION ALL
                 SELECT 1 FROM displacement_evidence
                 WHERE operation_id = ?1 AND ordinal = ?2 AND direction = ?3
                 UNION ALL
                 SELECT 1 FROM unexpected_displacements
                 WHERE operation_id = ?1 AND ordinal = ?2 AND direction = ?3
             )",
            params![
                i64::try_from(op.get()).map_err(|_| DeployError::Io)?,
                ordinal,
                direction_tag(direction)
            ],
            |row| row.get(0),
        )
        .map_err(|_| DeployError::Io)
}

fn write_displacement(
    transaction: &Transaction<'_>,
    op: i64,
    step: &PreparedStep,
    at: BackupRef,
    evidence: &Evidence,
    state: SlotState,
) -> Result<(), DeployError> {
    transaction
        .execute(
            "INSERT INTO displacement_observations
             (operation_id, ordinal, direction, reported_ref, evidence, slot_state)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                op,
                i64::from(step.ordinal),
                direction_tag(step.direction),
                encode_backup(at),
                encode_evidence(evidence),
                state as i64
            ],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(())
}

/// Keep a readable, expected inspection of a slot only when that slot already
/// has history and its latest row is unreadable. A slot that was never
/// reported needs no row, and a positive displacement report stays
/// authoritative until an operator reviews it.
fn write_readable_slot(
    transaction: &Transaction<'_>,
    op: i64,
    step: &PreparedStep,
    at: BackupRef,
    evidence: &Evidence,
) -> Result<(), DeployError> {
    transaction
        .execute(
            "INSERT INTO displacement_observations
             (operation_id, ordinal, direction, reported_ref, evidence, slot_state)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE ?7 = (
             SELECT slot_state FROM displacement_observations
             WHERE operation_id = ?1 AND ordinal = ?2 AND direction = ?3
               AND reported_ref = ?4
             ORDER BY seq DESC LIMIT 1
         )",
            params![
                op,
                i64::from(step.ordinal),
                direction_tag(step.direction),
                encode_backup(at),
                encode_evidence(evidence),
                SlotState::Readable as i64,
                SlotState::Unknown as i64
            ],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotState {
    /// Inspected and readable with no unexpected artifact.
    Readable = 0,
    /// A displacement report that requires operator review.
    Displaced = 1,
    /// The slot could not be read; it is not a known retention.
    Unknown = 2,
}

/// Whether a slot already has durable history, so a clean inspection must be
/// appended to supersede it.
fn has_slot_history(
    connection: &Connection,
    op: OperationId,
    step: &PreparedStep,
    at: BackupRef,
) -> Result<bool, DeployError> {
    connection
        .query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM displacement_observations
                 WHERE operation_id = ?1 AND ordinal = ?2 AND direction = ?3
                   AND reported_ref = ?4
             )",
            params![
                sql_id(op.get())?,
                i64::from(step.ordinal),
                direction_tag(step.direction),
                encode_backup(at)
            ],
            |row| row.get::<_, i64>(0),
        )
        .map(|exists| exists != 0)
        .map_err(|_| DeployError::Io)
}

/// An artifact the journal actually observed, as opposed to an unreadable slot.
fn observed_retention(artifact: &Artifact) -> bool {
    matches!(artifact, Artifact::Regular(_) | Artifact::Unsupported(_))
}

struct LatestObservation {
    ordinal: u32,
    direction: i64,
    at: BackupRef,
    evidence: Evidence,
    state: SlotState,
    /// A positive displacement report for this exact slot at any point in its
    /// history. Append-only, so a later readable observation cannot erase it.
    latched: bool,
}

/// The latest inspection of every exact slot (ordinal, direction, reported
/// ref) plus that slot's positive displacement latch. Earlier history stays
/// durable; only the positive report is latched, so later readability changes
/// the current state without clearing operator review.
fn latest_observations(
    connection: &Connection,
    op: OperationId,
) -> Result<Vec<LatestObservation>, DeployError> {
    let mut query = connection
        .prepare(
            "SELECT d.ordinal, d.direction, d.reported_ref, d.evidence, d.slot_state,
                    EXISTS (
                        SELECT 1 FROM displacement_observations AS report
                        WHERE report.operation_id = d.operation_id
                          AND report.ordinal = d.ordinal
                          AND report.direction = d.direction
                          AND report.reported_ref = d.reported_ref
                          AND report.slot_state = 1
                    )
             FROM displacement_observations AS d
             JOIN (
                 SELECT ordinal, direction, reported_ref, MAX(seq) AS seq
                 FROM displacement_observations WHERE operation_id = ?1
                 GROUP BY ordinal, direction, reported_ref
             ) AS latest ON latest.seq = d.seq
             WHERE d.operation_id = ?1
             ORDER BY d.ordinal, d.direction, d.reported_ref",
        )
        .map_err(|_| DeployError::Io)?;
    let rows = query
        .query_map([sql_id(op.get())?], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
                row.get::<_, Vec<u8>>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, i64>(5)?,
            ))
        })
        .map_err(|_| DeployError::Io)?;
    let mut observations = Vec::new();
    for row in rows {
        let (ordinal, direction, at, evidence, state, latched) =
            row.map_err(|_| DeployError::Io)?;
        observations.push(LatestObservation {
            ordinal: u32::try_from(ordinal).map_err(|_| DeployError::Io)?,
            direction,
            at: decode_backup(&at)?,
            evidence: decode_evidence(&evidence)?,
            state: match state {
                0 => SlotState::Readable,
                1 => SlotState::Displaced,
                2 => SlotState::Unknown,
                _ => return Err(DeployError::Io),
            },
            latched: latched != 0,
        });
    }
    Ok(observations)
}

/// Whether a slot requires operator review. A positive displacement report
/// stays latched; otherwise only the latest observation decides, so an
/// unreadable slot is unresolved and a readable expected slot is settled.
fn unresolved(observation: &LatestObservation) -> bool {
    observation.latched || observation.state != SlotState::Readable
}

fn read_displacement(connection: &Connection, op: OperationId) -> Result<Option<()>, DeployError> {
    Ok(latest_observations(connection, op)?
        .iter()
        .any(unresolved)
        .then_some(()))
}

fn owned_displacements(
    connection: &Connection,
    op: OperationId,
    steps: &[StepRecord],
) -> Result<Vec<(BackupRef, Evidence)>, DeployError> {
    let mut owned = Vec::new();
    for latest in latest_observations(connection, op)? {
        if !unresolved(&latest) {
            continue;
        }
        let row = steps
            .iter()
            .find(|row| row.prepared.ordinal == latest.ordinal)
            .ok_or(DeployError::Io)?;
        let step = match latest.direction {
            0 => &row.prepared,
            1 => row.undo.as_ref().ok_or(DeployError::Io)?,
            _ => return Err(DeployError::Io),
        };
        // A forged reference remains a blocker but is not an owned location.
        if latest.at.operation() == op
            && latest.at.ordinal() == latest.ordinal
            && latest.at.direction() == step.direction
            && (latest.at == step.retain
                || latest.at == step.alternate_displacement()
                || Some(latest.at) == step.stage_displacement())
        {
            owned.push((latest.at, latest.evidence));
        }
    }
    Ok(owned)
}

fn validate_undo(forward: &PreparedStep, undo: &PreparedStep) -> Result<(), DeployError> {
    let expected_post = match &forward.staged {
        Some((_, fingerprint)) => PreState::Regular(fingerprint.clone()),
        None => PreState::Absent,
    };
    let PreState::Regular(_) = undo.spec.pre else {
        return Err(DeployError::Io);
    };
    if undo.op != forward.op
        || undo.ordinal != forward.ordinal
        || undo.direction != StepDirection::Undo
        || undo.mode != forward.mode
        || !marduk_core::deployment::same_bound_target(&undo.spec.target, &forward.spec.target)
        || undo.spec.pre != expected_post
        || !stage_matches_output(undo, &forward.spec.pre)
        || !valid_pre_image(&undo.spec.original)
        || undo.spec.original.observation != forward.spec.original.observation
        || undo.spec.original.backup != forward.spec.original.backup
        || !valid_pre_image(&undo.step_pre)
        || undo.step_pre.observation != undo.spec.pre
        || undo.retain
            != BackupRef::from_record(
                undo.op,
                undo.ordinal,
                StepDirection::Undo,
                BackupSlot::Displaced,
            )
        || undo.step_pre.backup.is_some_and(|at| {
            at != BackupRef::from_record(
                undo.op,
                undo.ordinal,
                StepDirection::Undo,
                BackupSlot::Step,
            )
        })
        || undo.step_pre.backup.is_none() != matches!(undo.step_pre.observation, PreState::Absent)
    {
        return Err(DeployError::Io);
    }
    match (&undo.spec.output, &undo.staged) {
        (StepOutput::Absent, None) if matches!(forward.spec.pre, PreState::Absent) => {}
        (StepOutput::Original(at), Some((stage, _)))
            if matches!(forward.spec.pre, PreState::Regular(_))
                && Some(*at) == forward.step_pre.backup
                && *stage == StageRef::from_record(undo.op, undo.ordinal, StepDirection::Undo) => {}
        _ => return Err(DeployError::Io),
    }
    Ok(())
}

fn read_plan(connection: &Connection, id: PlanId) -> Result<Option<DeploymentPlan>, DeployError> {
    let key = sql_id(id.get())?;
    let row: Option<(
        i64,
        Vec<u8>,
        Option<Vec<u8>>,
        Vec<u8>,
        Vec<u8>,
        String,
        String,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
        Option<Vec<u8>>,
    )> = connection
        .query_row(
            "SELECT profile_id, revision, inventory, installation, data, mode, settings, \
                    plugins_root, ini_root, settings_seal \
             FROM deployment_plans WHERE id = ?1",
            [key],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                    row.get(8)?,
                    row.get(9)?,
                ))
            },
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    let Some((
        profile,
        revision,
        inventory,
        installation,
        data,
        mode,
        settings,
        plugins_root,
        ini_root,
        settings_seal,
    )) = row
    else {
        return Ok(None);
    };
    let revision: [u8; 32] = revision.try_into().map_err(|_| DeployError::Io)?;
    let inventory: Option<[u8; 32]> = inventory
        .map(|value| value.try_into().map_err(|_| DeployError::Io))
        .transpose()?;
    let settings_roots = match (plugins_root, ini_root) {
        (Some(plugins), Some(ini)) => Some(SettingsRoots {
            plugins: decode_root(&plugins)?,
            ini: decode_root(&ini)?,
        }),
        (None, None) => None,
        _ => return Err(DeployError::Io),
    };
    let settings_seal = settings_seal
        .map(|value| value.try_into().map_err(|_| DeployError::Io))
        .transpose()?;
    let plan = DeploymentPlan {
        id,
        profile: ProfileId::new(nonnegative(profile)?),
        revision: ProfileRevision::from_bytes(revision),
        inventory,
        installation: decode_root(&installation)?,
        data: decode_root(&data)?,
        settings_roots,
        settings_seal,
        mode: parse_mode(&mode)?,
        settings: parse_settings(&settings)?,
        intents: read_intents(connection, key)?,
    };
    let digest: Vec<u8> = connection
        .query_row(
            "SELECT intents_sha FROM plan_proofs WHERE plan_id = ?1",
            [key],
            |row| row.get(0),
        )
        .map_err(|_| DeployError::Io)?;
    if digest != plan_digest(&plan)? {
        return Err(DeployError::StalePlan);
    }
    Ok(Some(plan))
}

fn read_intents(connection: &Connection, plan: i64) -> Result<Vec<FileIntent>, DeployError> {
    let rows = {
        let mut statement = connection
            .prepare(
                "SELECT role, path, parent, leaf, source_id, source_path, source_identity, \
                 source_sha, source_len, payload, original, ordinal, read_only, unix_mtime FROM plan_intents \
                 WHERE plan_id = ?1 ORDER BY ordinal ASC",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([plan], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<Vec<u8>>>(6)?,
                    row.get::<_, Option<Vec<u8>>>(7)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, Option<Vec<u8>>>(9)?,
                    row.get::<_, Vec<u8>>(10)?,
                    row.get::<_, i64>(11)?,
                    row.get::<_, bool>(12)?,
                    row.get::<_, Option<i64>>(13)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|_| DeployError::Io)?
    };

    let mut intents = Vec::with_capacity(rows.len());
    for (
        role,
        path,
        parent,
        leaf,
        source_id,
        source_path,
        source_identity,
        source_sha,
        source_len,
        payload,
        original,
        ordinal,
        read_only,
        unix_mtime,
    ) in rows
    {
        let role = RootRole::from_token(&role).ok_or(DeployError::Io)?;
        if usize::try_from(ordinal).ok() != Some(intents.len()) {
            return Err(DeployError::Io);
        }
        let source = source_id
            .map(|id| {
                Ok::<_, DeployError>(SourceRef {
                    mod_id: marduk_core::ids::ModId::new(positive(id)?),
                    path: RelativePath::parse(source_path.as_deref().ok_or(DeployError::Io)?)
                        .map_err(|_| DeployError::Io)?,
                    identity: decode_root(source_identity.as_deref().ok_or(DeployError::Io)?)?,
                    sha256: sha(&source_sha.ok_or(DeployError::Io)?)?,
                    len: nonnegative(source_len.ok_or(DeployError::Io)?)?,
                })
            })
            .transpose()?;
        let payload = match (source, payload, read_only, unix_mtime) {
            (source, None, false, Some(mtime)) if role == RootRole::Data => {
                IntentPayload::Timestamped {
                    source,
                    unix_seconds: nonnegative(mtime)?,
                }
            }
            (Some(source), None, false, None) if !role.is_settings() => {
                IntentPayload::Library(source)
            }
            (None, Some(bytes), read_only, None)
                if !read_only || role == RootRole::PluginSettings =>
            {
                let len = bytes.len() as u64;
                let sha256 = Sha256::digest(&bytes).into();
                let payload = SettingsPayload { bytes, sha256, len };
                if read_only {
                    IntentPayload::LockedSettings(payload)
                } else {
                    IntentPayload::Settings(payload)
                }
            }
            _ => return Err(DeployError::Io),
        };
        intents.push(FileIntent {
            target: BoundTarget {
                target: TargetFile {
                    root: role,
                    relative: RelativePath::parse(&path).map_err(|_| DeployError::Io)?,
                },
                parent: decode_root(&parent)?,
                leaf,
            },
            payload,
            original: decode_pre_state(&original)?,
        });
    }
    Ok(intents)
}

fn write_intent(
    connection: &Connection,
    plan: i64,
    ordinal: i64,
    intent: &FileIntent,
) -> Result<(), DeployError> {
    let source = intent
        .source()
        .map(|source| {
            Ok::<_, DeployError>((
                sql_id(source.mod_id.get())?,
                source.path.as_str(),
                encode_root(&source.identity),
                source.sha256,
                sql_nonnegative(source.len)?,
            ))
        })
        .transpose()?;
    let unix_mtime = match intent.payload {
        IntentPayload::Timestamped { unix_seconds, .. } => Some(sql_nonnegative(unix_seconds)?),
        _ => None,
    };
    connection
        .execute(
            "INSERT INTO plan_intents \
             (plan_id, ordinal, role, path, parent, leaf, source_id, source_path, \
               source_identity, source_sha, source_len, payload, original, read_only, unix_mtime) \
              VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                plan,
                ordinal,
                intent.target.target.root.as_str(),
                intent.target.target.relative.as_str(),
                encode_root(&intent.target.parent),
                intent.target.leaf,
                source.as_ref().map(|source| source.0),
                source.as_ref().map(|source| source.1),
                source.as_ref().map(|source| source.2.as_slice()),
                source.as_ref().map(|source| source.3.as_slice()),
                source.as_ref().map(|source| source.4),
                intent.settings_bytes(),
                encode_pre_state(&intent.original),
                matches!(intent.payload, IntentPayload::LockedSettings(_)),
                unix_mtime,
            ],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(())
}

fn operation_for_plan(
    connection: &Connection,
    plan: i64,
) -> Result<Option<OperationId>, DeployError> {
    let op: Option<i64> = connection
        .query_row(
            "SELECT id FROM operations WHERE plan_id = ?1",
            [plan],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    op.map(row_id)
        .transpose()?
        .map(OperationId::try_from_u64)
        .transpose()
}

fn pending_is(connection: &Connection, data: &[u8], op: OperationId) -> Result<bool, DeployError> {
    let found: Option<i64> = connection
        .query_row(
            "SELECT 1 FROM root_leases l JOIN operations o
             ON o.id = l.pending_op AND o.data = l.data AND o.installation = l.installation
             WHERE l.data = ?1 AND l.pending_op = ?2",
            params![data, sql_id(op.get())?],
            |row| row.get(0),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    Ok(found.is_some())
}

fn clear_pending(connection: &Connection, data: &[u8], op: OperationId) -> Result<(), DeployError> {
    let changed = connection
        .execute(
            "UPDATE root_leases SET pending_op = NULL \
             WHERE data = ?1 AND pending_op = ?2",
            params![data, sql_id(op.get())?],
        )
        .map_err(|_| DeployError::Io)?;
    if changed != 1 {
        return Err(DeployError::Io);
    }
    Ok(())
}

fn valid_pre_image(image: &PreImage) -> bool {
    matches!(
        (&image.observation, &image.backup),
        (PreState::Absent, None) | (PreState::Regular(_), Some(_))
    )
}

fn phase_text(phase: Phase) -> &'static str {
    match phase {
        Phase::Preparing => "preparing",
        Phase::Prepared => "prepared",
        Phase::Applying => "applying",
        Phase::RollingBack => "rolling_back",
        Phase::Restoring => "restoring",
        Phase::Completed => "completed",
        Phase::RolledBack => "rolled_back",
        Phase::Cancelled => "cancelled",
    }
}

fn parse_phase(value: &str) -> Result<Phase, DeployError> {
    match value {
        "preparing" => Ok(Phase::Preparing),
        "prepared" => Ok(Phase::Prepared),
        "applying" => Ok(Phase::Applying),
        "rolling_back" => Ok(Phase::RollingBack),
        "restoring" => Ok(Phase::Restoring),
        "completed" => Ok(Phase::Completed),
        "rolled_back" => Ok(Phase::RolledBack),
        "cancelled" => Ok(Phase::Cancelled),
        _ => Err(DeployError::Io),
    }
}

fn parse_kind(value: &str) -> Result<OperationKind, DeployError> {
    match value {
        "deploy" => Ok(OperationKind::Deploy),
        "restore" => Ok(OperationKind::Restore),
        _ => Err(DeployError::Io),
    }
}

fn parse_mode(value: &str) -> Result<DeploymentMode, DeployError> {
    DeploymentMode::parse(value).ok_or(DeployError::Io)
}

fn parse_settings(value: &str) -> Result<DeploymentSettings, DeployError> {
    DeploymentSettings::parse(value).ok_or(DeployError::Io)
}

/// The two states name the same durable inode. A hardlink session uses this
/// for a public name that was edited in place since it was published.
fn same_identity(left: &PreState, right: &PreState) -> bool {
    match (left, right) {
        (PreState::Regular(left), PreState::Regular(right)) => left.identity == right.identity,
        (PreState::Absent, PreState::Absent) => true,
        _ => false,
    }
}

fn step_phase_text(phase: StepPhase) -> &'static str {
    match phase {
        StepPhase::Ready => "ready",
        StepPhase::Attempting => "attempting",
        StepPhase::Applied => "applied",
        StepPhase::UndoAttempting => "undo_attempting",
        StepPhase::Undone => "undone",
    }
}

fn parse_step_phase(value: &str) -> Result<StepPhase, DeployError> {
    match value {
        "ready" => Ok(StepPhase::Ready),
        "attempting" => Ok(StepPhase::Attempting),
        "applied" => Ok(StepPhase::Applied),
        "undo_attempting" => Ok(StepPhase::UndoAttempting),
        "undone" => Ok(StepPhase::Undone),
        _ => Err(DeployError::Io),
    }
}

fn parse_error(value: &str) -> Result<DeployError, DeployError> {
    match value {
        "stale_plan" => Ok(DeployError::StalePlan),
        "active_deployment" => Ok(DeployError::ActiveDeployment),
        "busy" => Ok(DeployError::Busy),
        "target_unavailable" => Ok(DeployError::TargetUnavailable),
        "unsupported_target" => Ok(DeployError::UnsupportedTarget),
        "invalid_path" => Ok(DeployError::InvalidPath),
        "recovery_conflict" => Ok(DeployError::RecoveryConflict),
        "io" => Ok(DeployError::Io),
        "unknown_operation" => Ok(DeployError::UnknownOperation),
        "no_active_deployment" => Ok(DeployError::NoActiveDeployment),
        _ => Err(DeployError::Io),
    }
}

fn sql_id(value: u64) -> Result<i64, DeployError> {
    if value == 0 || value > i64::MAX as u64 {
        return Err(DeployError::Io);
    }
    Ok(value as i64)
}

fn sql_nonnegative(value: u64) -> Result<i64, DeployError> {
    i64::try_from(value).map_err(|_| DeployError::Io)
}

fn row_id(value: i64) -> Result<u64, DeployError> {
    u64::try_from(value).map_err(|_| DeployError::Io)
}

fn positive(value: i64) -> Result<u64, DeployError> {
    let value = u64::try_from(value).map_err(|_| DeployError::Io)?;
    if value == 0 {
        return Err(DeployError::Io);
    }
    Ok(value)
}

fn optional_steam_app_id(value: Option<i64>) -> Result<Option<u32>, DeployError> {
    value
        .map(|value| {
            u32::try_from(value)
                .ok()
                .filter(|value| *value > 0)
                .ok_or(DeployError::Io)
        })
        .transpose()
}

fn nonnegative(value: i64) -> Result<u64, DeployError> {
    u64::try_from(value).map_err(|_| DeployError::Io)
}

fn sha(blob: &[u8]) -> Result<[u8; 32], DeployError> {
    blob.try_into().map_err(|_| DeployError::Io)
}

/// Revision of one recorded installation binding, over the exact stored
/// columns. The selection bit is not part of it: selecting a row is not a
/// configuration change.
#[allow(clippy::too_many_arguments)]
fn installation_revision(
    id: u64,
    location: &[u8],
    installation: &[u8],
    data: &[u8],
    game_key: &str,
    steamapps: Option<&Path>,
    steam_app_id: Option<u32>,
    definition: Option<(&str, &str, &[u8; 32])>,
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"marduk.installation.v1\0");
    hasher.update(id.to_le_bytes());
    for blob in [location, installation, data] {
        hasher.update((blob.len() as u64).to_le_bytes());
        hasher.update(blob);
    }
    hasher.update((game_key.len() as u64).to_le_bytes());
    hasher.update(game_key.as_bytes());
    match steamapps {
        Some(path) => {
            let blob = encode_locator(path);
            hasher.update([1u8]);
            hasher.update((blob.len() as u64).to_le_bytes());
            hasher.update(blob);
        }
        None => hasher.update([0u8]),
    }
    match steam_app_id {
        Some(app_id) => {
            hasher.update([1u8]);
            hasher.update(app_id.to_le_bytes());
        }
        None => hasher.update([0u8]),
    }
    match definition {
        Some((source, key, sha256)) => {
            hasher.update([1u8]);
            for value in [source, key] {
                hasher.update((value.len() as u64).to_le_bytes());
                hasher.update(value.as_bytes());
            }
            hasher.update(sha256);
        }
        None => hasher.update([0u8]),
    }
    hasher.finalize().into()
}

fn decode_definition_identity(
    source: Option<String>,
    key: Option<String>,
    sha256: Option<Vec<u8>>,
) -> Result<Option<(StoredDefinitionSource, String, [u8; 32])>, DeployError> {
    match (source, key, sha256) {
        (None, None, None) => Ok(None),
        (Some(source), Some(key), Some(sha256)) => Ok(Some((
            StoredDefinitionSource::parse(&source)?,
            key,
            sha(&sha256)?,
        ))),
        _ => Err(DeployError::Io),
    }
}

fn write_definition(
    connection: &Connection,
    installation_id: u64,
    definition: &StoredDefinition,
) -> Result<(), DeployError> {
    let existing: Option<(String, Vec<u8>)> = connection
        .query_row(
            "SELECT source, sha256 FROM installation_definitions \
             WHERE key = ?1 AND installation_id != ?2",
            params![definition.key, sql_id(installation_id)?],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|_| DeployError::Io)?;
    if let Some((source, sha256)) = existing
        && (source != definition.source.as_str() || sha(&sha256)? != definition.sha256)
    {
        return Err(DeployError::InstallationConflict);
    }
    connection
        .execute(
            "INSERT INTO installation_definitions \
             (installation_id, source, key, sha256, locator, document) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT (installation_id) DO UPDATE SET \
               source = excluded.source, key = excluded.key, sha256 = excluded.sha256, \
               locator = excluded.locator, document = excluded.document",
            params![
                sql_id(installation_id)?,
                definition.source.as_str(),
                definition.key,
                definition.sha256.as_slice(),
                definition.locator.as_deref().map(encode_locator).as_deref(),
                definition.document.as_deref(),
            ],
        )
        .map_err(|_| DeployError::Io)?;
    Ok(())
}

fn definition_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredDefinition> {
    let installation_id: i64 = row.get(0)?;
    if installation_id <= 0 {
        return Err(rusqlite::Error::IntegralValueOutOfRange(0, installation_id));
    }
    let source: String = row.get(1)?;
    let sha256: Vec<u8> = row.get(3)?;
    let locator: Option<Vec<u8>> = row.get(4)?;
    let source = StoredDefinitionSource::parse(&source).map_err(|_| {
        rusqlite::Error::InvalidColumnType(1, "source".into(), rusqlite::types::Type::Text)
    })?;
    let sha256 = sha(&sha256).map_err(|_| {
        rusqlite::Error::InvalidColumnType(3, "sha256".into(), rusqlite::types::Type::Blob)
    })?;
    let locator = locator
        .map(|blob| {
            decode_locator(&blob).ok_or_else(|| {
                rusqlite::Error::InvalidColumnType(4, "locator".into(), rusqlite::types::Type::Blob)
            })
        })
        .transpose()?;
    Ok(StoredDefinition {
        installation_id: installation_id as u64,
        source,
        key: row.get(2)?,
        sha256,
        locator,
        document: row.get(5)?,
    })
}

fn read_definition(
    connection: &Connection,
    installation_id: i64,
) -> Result<Option<StoredDefinition>, DeployError> {
    connection
        .query_row(
            "SELECT installation_id, source, key, sha256, locator, document \
             FROM installation_definitions WHERE installation_id = ?1",
            [installation_id],
            definition_from_row,
        )
        .optional()
        .map_err(|_| DeployError::Io)
}

#[cfg(unix)]
fn empty_locator() -> Vec<u8> {
    vec![0]
}

#[cfg(windows)]
fn empty_locator() -> Vec<u8> {
    vec![1]
}

#[cfg(unix)]
fn valid_locator(location: &[u8]) -> bool {
    decode_locator(location).is_some()
}

#[cfg(windows)]
fn valid_locator(location: &[u8]) -> bool {
    decode_locator(location).is_some()
}

#[cfg(unix)]
pub(crate) fn encode_locator(locator: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut blob = vec![0u8];
    blob.extend_from_slice(locator.as_os_str().as_bytes());
    blob
}

#[cfg(windows)]
pub(crate) fn encode_locator(locator: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut blob = vec![1u8];
    for unit in locator.as_os_str().encode_wide() {
        blob.extend_from_slice(&unit.to_le_bytes());
    }
    blob
}

#[cfg(unix)]
pub(crate) fn decode_locator(location: &[u8]) -> Option<PathBuf> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    match location {
        [0, path @ ..] if !path.is_empty() && !path.contains(&0) => {
            Some(PathBuf::from(OsStr::from_bytes(path)))
        }
        _ => None,
    }
}

#[cfg(windows)]
pub(crate) fn decode_locator(location: &[u8]) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    match location {
        [1, path @ ..]
            if !path.is_empty()
                && path.len() % 2 == 0
                && path.chunks_exact(2).all(|unit| unit != [0, 0]) =>
        {
            let units = path
                .chunks_exact(2)
                .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
                .collect::<Vec<_>>();
            Some(PathBuf::from(OsString::from_wide(&units)))
        }
        _ => None,
    }
}

// Portable evidence encoding. Every blob is length-prefixed and rejected on a
// short read, unknown tag or trailing bytes. The first tag is the identity
// domain (Linux or Windows); there is no separate format version and no
// installed base to migrate.
pub fn encode_root(root: &RootIdentity) -> Vec<u8> {
    let mut out = Vec::new();
    encode_identity(&mut out, root.evidence());
    out
}

/// Encode one object identity for a launch binding. Callers own the surrounding
/// record; the blob holds only the identity tag and its fields.
pub(crate) fn encode_identity_blob(identity: &NativeIdentity) -> Vec<u8> {
    let mut out = Vec::new();
    encode_identity(&mut out, identity);
    out
}

/// Decode one identity blob written by [`encode_identity_blob`].
pub(crate) fn decode_identity_blob(blob: &[u8]) -> Result<NativeIdentity, DeployError> {
    let mut reader = Reader::new(blob);
    let identity = decode_identity(&mut reader)?;
    reader.finish()?;
    Ok(identity)
}

fn encode_identity(out: &mut Vec<u8>, identity: &NativeIdentity) {
    match identity {
        NativeIdentity::Linux {
            fs_magic,
            fs_id,
            tree_id,
            ino,
            birth,
        } => {
            out.push(0);
            out.extend_from_slice(&fs_magic.to_le_bytes());
            out.extend_from_slice(fs_id);
            match tree_id {
                Some(tree_id) => {
                    out.push(1);
                    out.extend_from_slice(&tree_id.to_le_bytes());
                }
                None => out.push(0),
            }
            out.extend_from_slice(&ino.to_le_bytes());
            out.extend_from_slice(&birth.0.to_le_bytes());
            out.extend_from_slice(&birth.1.to_le_bytes());
        }
        NativeIdentity::Windows {
            volume_serial,
            file_id,
            creation_100ns,
        } => {
            out.push(1);
            out.extend_from_slice(&volume_serial.to_le_bytes());
            out.extend_from_slice(file_id);
            out.extend_from_slice(&creation_100ns.to_le_bytes());
        }
    }
}

pub(crate) fn decode_root(blob: &[u8]) -> Result<RootIdentity, DeployError> {
    let mut reader = Reader::new(blob);
    let identity = decode_identity(&mut reader)?;
    reader.finish()?;
    Ok(RootIdentity::from_adapter_evidence(identity))
}

fn decode_identity(reader: &mut Reader<'_>) -> Result<NativeIdentity, DeployError> {
    match reader.u8()? {
        0 => Ok(NativeIdentity::Linux {
            fs_magic: reader.u64()?,
            fs_id: reader.array()?,
            tree_id: match reader.u8()? {
                0 => None,
                1 => Some(reader.u64()?),
                _ => return Err(DeployError::Io),
            },
            ino: reader.u64()?,
            birth: (reader.i64()?, reader.u32()?),
        }),
        1 => Ok(NativeIdentity::Windows {
            volume_serial: reader.u64()?,
            file_id: reader.array()?,
            creation_100ns: reader.i64()?,
        }),
        _ => Err(DeployError::Io),
    }
}

fn encode_fingerprint(fingerprint: &Fingerprint) -> Vec<u8> {
    let mut out = Vec::new();
    encode_identity(&mut out, &fingerprint.identity);
    out.extend_from_slice(&fingerprint.len.to_le_bytes());
    out.extend_from_slice(&fingerprint.sha256);
    encode_metadata(&mut out, &fingerprint.metadata);
    out
}

fn decode_fingerprint(blob: &[u8]) -> Result<Fingerprint, DeployError> {
    let mut reader = Reader::new(blob);
    let fingerprint = Fingerprint {
        identity: decode_identity(&mut reader)?,
        len: reader.u64()?,
        sha256: reader.array()?,
        metadata: decode_metadata(&mut reader)?,
    };
    reader.finish()?;
    Ok(fingerprint)
}

fn encode_metadata(out: &mut Vec<u8>, metadata: &FileMetadata) {
    match metadata {
        FileMetadata::Linux {
            mode,
            uid,
            gid,
            mtime,
            nlink,
        } => {
            out.push(0);
            out.extend_from_slice(&mode.to_le_bytes());
            out.extend_from_slice(&uid.to_le_bytes());
            out.extend_from_slice(&gid.to_le_bytes());
            out.extend_from_slice(&mtime.0.to_le_bytes());
            out.extend_from_slice(&mtime.1.to_le_bytes());
            out.extend_from_slice(&nlink.to_le_bytes());
        }
        FileMetadata::Windows {
            attributes,
            last_write_100ns,
            links,
            security_sha256,
        } => {
            out.push(1);
            out.extend_from_slice(&attributes.to_le_bytes());
            out.extend_from_slice(&last_write_100ns.to_le_bytes());
            out.extend_from_slice(&links.to_le_bytes());
            out.extend_from_slice(security_sha256);
        }
    }
}

fn decode_metadata(reader: &mut Reader<'_>) -> Result<FileMetadata, DeployError> {
    match reader.u8()? {
        0 => Ok(FileMetadata::Linux {
            mode: reader.u32()?,
            uid: reader.u32()?,
            gid: reader.u32()?,
            mtime: (reader.i64()?, reader.u32()?),
            nlink: reader.u64()?,
        }),
        1 => Ok(FileMetadata::Windows {
            attributes: reader.u32()?,
            last_write_100ns: reader.i64()?,
            links: reader.u32()?,
            security_sha256: reader.array()?,
        }),
        _ => Err(DeployError::Io),
    }
}

fn encode_pre_state(state: &PreState) -> Vec<u8> {
    let mut out = Vec::new();
    match state {
        PreState::Absent => out.push(0),
        PreState::Regular(fingerprint) => {
            out.push(1);
            put_blob(&mut out, &encode_fingerprint(fingerprint));
        }
    }
    out
}

fn decode_pre_state(blob: &[u8]) -> Result<PreState, DeployError> {
    let mut reader = Reader::new(blob);
    let state = match reader.u8()? {
        0 => PreState::Absent,
        1 => PreState::Regular(reader.fingerprint()?),
        _ => return Err(DeployError::Io),
    };
    reader.finish()?;
    Ok(state)
}

fn bound_role_tag(role: RootRole) -> u8 {
    match role {
        RootRole::Data => 0,
        RootRole::PluginSettings => 1,
        RootRole::GameIni => 2,
        RootRole::GameRoot => 3,
        RootRole::UserData => 4,
    }
}

fn encode_bound(target: &BoundTarget) -> Result<Vec<u8>, DeployError> {
    let mut out = Vec::new();
    out.push(bound_role_tag(target.target.root));
    put_string(&mut out, target.target.relative.as_str());
    put_blob(&mut out, &encode_root(&target.parent));
    put_string(&mut out, &target.leaf);
    Ok(out)
}

fn decode_bound(blob: &[u8]) -> Result<BoundTarget, DeployError> {
    let mut reader = Reader::new(blob);
    let root = match reader.u8()? {
        0 => RootRole::Data,
        1 => RootRole::PluginSettings,
        2 => RootRole::GameIni,
        3 => RootRole::GameRoot,
        4 => RootRole::UserData,
        _ => return Err(DeployError::Io),
    };
    let relative = RelativePath::parse(reader.string()?).map_err(|_| DeployError::Io)?;
    let parent_blob = reader.sized()?;
    let parent = decode_root(parent_blob)?;
    let leaf = reader.string()?.to_owned();
    reader.finish()?;
    Ok(BoundTarget {
        target: TargetFile { root, relative },
        parent,
        leaf,
    })
}

fn encode_output(output: &StepOutput) -> Vec<u8> {
    let mut out = Vec::new();
    match output {
        StepOutput::Source(source) => {
            out.push(0);
            put_blob(&mut out, &encode_source(source));
        }
        StepOutput::Original(at) => {
            out.push(1);
            put_blob(&mut out, &encode_backup(*at));
        }
        StepOutput::Absent => out.push(2),
        StepOutput::Settings(digest) => {
            out.push(3);
            out.extend_from_slice(&digest.sha256);
            out.extend_from_slice(&digest.len.to_le_bytes());
        }
    }
    out
}

fn decode_output(blob: &[u8]) -> Result<StepOutput, DeployError> {
    let mut reader = Reader::new(blob);
    let output = match reader.u8()? {
        0 => StepOutput::Source(reader.source()?),
        1 => StepOutput::Original(reader.backup()?),
        2 => StepOutput::Absent,
        3 => StepOutput::Settings(SettingsDigest {
            sha256: reader.array()?,
            len: reader.u64()?,
        }),
        _ => return Err(DeployError::Io),
    };
    reader.finish()?;
    Ok(output)
}

fn encode_source(source: &SourceRef) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&source.mod_id.get().to_le_bytes());
    put_string(&mut out, source.path.as_str());
    put_blob(&mut out, &encode_root(&source.identity));
    out.extend_from_slice(&source.sha256);
    out.extend_from_slice(&source.len.to_le_bytes());
    out
}

fn encode_backup(at: BackupRef) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&at.operation().get().to_le_bytes());
    out.extend_from_slice(&at.ordinal().to_le_bytes());
    out.push(match at.direction() {
        StepDirection::Forward => 0,
        StepDirection::Undo => 1,
    });
    out.push(match at.slot() {
        BackupSlot::Original => 0,
        BackupSlot::Step => 1,
        BackupSlot::Displaced => 2,
        BackupSlot::AlternateDisplaced => 3,
        BackupSlot::StageDisplaced => 4,
    });
    out
}

fn decode_backup(blob: &[u8]) -> Result<BackupRef, DeployError> {
    let mut reader = Reader::new(blob);
    let operation = OperationId::try_from_u64(reader.u64()?)?;
    let ordinal = reader.u32()?;
    let direction = match reader.u8()? {
        0 => StepDirection::Forward,
        1 => StepDirection::Undo,
        _ => return Err(DeployError::Io),
    };
    let slot = match reader.u8()? {
        0 => BackupSlot::Original,
        1 => BackupSlot::Step,
        2 => BackupSlot::Displaced,
        3 => BackupSlot::AlternateDisplaced,
        4 => BackupSlot::StageDisplaced,
        _ => return Err(DeployError::Io),
    };
    reader.finish()?;
    Ok(BackupRef::from_record(operation, ordinal, direction, slot))
}

fn encode_stage(at: StageRef) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&at.operation().get().to_le_bytes());
    out.extend_from_slice(&at.ordinal().to_le_bytes());
    out.push(match at.direction() {
        StepDirection::Forward => 0,
        StepDirection::Undo => 1,
    });
    out
}

fn decode_stage(blob: &[u8]) -> Result<StageRef, DeployError> {
    let mut reader = Reader::new(blob);
    let operation = OperationId::try_from_u64(reader.u64()?)?;
    let ordinal = reader.u32()?;
    let direction = match reader.u8()? {
        0 => StepDirection::Forward,
        1 => StepDirection::Undo,
        _ => return Err(DeployError::Io),
    };
    reader.finish()?;
    Ok(StageRef::from_record(operation, ordinal, direction))
}

fn encode_evidence(evidence: &Evidence) -> Vec<u8> {
    let mut out = Vec::new();
    encode_observation(&mut out, &evidence.target);
    encode_artifact(&mut out, &evidence.stage);
    encode_artifact(&mut out, &evidence.retained);
    out
}

fn decode_evidence(blob: &[u8]) -> Result<Evidence, DeployError> {
    let mut reader = Reader::new(blob);
    let evidence = Evidence {
        target: decode_observation(&mut reader)?,
        stage: decode_artifact(&mut reader)?,
        retained: decode_artifact(&mut reader)?,
    };
    reader.finish()?;
    Ok(evidence)
}

fn encode_observation(out: &mut Vec<u8>, observation: &Observation) {
    match observation {
        Observation::Absent => out.push(0),
        Observation::Regular(fingerprint) => {
            out.push(1);
            put_blob(out, &encode_fingerprint(fingerprint));
        }
        Observation::Unavailable(error) => {
            out.push(2);
            encode_root_error(out, error);
        }
    }
}

fn decode_observation(reader: &mut Reader<'_>) -> Result<Observation, DeployError> {
    match reader.u8()? {
        0 => Ok(Observation::Absent),
        1 => Ok(Observation::Regular(reader.fingerprint()?)),
        2 => Ok(Observation::Unavailable(decode_root_error(reader)?)),
        _ => Err(DeployError::Io),
    }
}

fn encode_artifact(out: &mut Vec<u8>, artifact: &Artifact) {
    match artifact {
        Artifact::Absent => out.push(0),
        Artifact::Regular(fingerprint) => {
            out.push(1);
            put_blob(out, &encode_fingerprint(fingerprint));
        }
        Artifact::Unsupported(reason) => {
            out.push(2);
            out.push(reason_tag(*reason));
        }
        Artifact::Unavailable => out.push(3),
    }
}

fn decode_artifact(reader: &mut Reader<'_>) -> Result<Artifact, DeployError> {
    match reader.u8()? {
        0 => Ok(Artifact::Absent),
        1 => Ok(Artifact::Regular(reader.fingerprint()?)),
        2 => Ok(Artifact::Unsupported(decode_reason(reader.u8()?)?)),
        3 => Ok(Artifact::Unavailable),
        _ => Err(DeployError::Io),
    }
}

fn encode_root_error(out: &mut Vec<u8>, error: &RootError) {
    match error {
        RootError::TargetUnavailable => out.push(0),
        RootError::MissingParent => out.push(1),
        RootError::AmbiguousName => out.push(2),
        RootError::OutsideBoundary => out.push(3),
        RootError::UnsupportedTarget(reason) => {
            out.push(4);
            out.push(reason_tag(*reason));
        }
        RootError::Io => out.push(5),
    }
}

fn decode_root_error(reader: &mut Reader<'_>) -> Result<RootError, DeployError> {
    Ok(match reader.u8()? {
        0 => RootError::TargetUnavailable,
        1 => RootError::MissingParent,
        2 => RootError::AmbiguousName,
        3 => RootError::OutsideBoundary,
        4 => RootError::UnsupportedTarget(decode_reason(reader.u8()?)?),
        5 => RootError::Io,
        _ => return Err(DeployError::Io),
    })
}

fn reason_tag(reason: UnsupportedReason) -> u8 {
    match reason {
        UnsupportedReason::ObjectKind => 0,
        UnsupportedReason::Metadata => 1,
        UnsupportedReason::Sharing => 2,
        UnsupportedReason::Configuration => 3,
    }
}

fn decode_reason(value: u8) -> Result<UnsupportedReason, DeployError> {
    match value {
        0 => Ok(UnsupportedReason::ObjectKind),
        1 => Ok(UnsupportedReason::Metadata),
        2 => Ok(UnsupportedReason::Sharing),
        3 => Ok(UnsupportedReason::Configuration),
        _ => Err(DeployError::Io),
    }
}

fn encode_prepared(step: &PreparedStep) -> Result<Vec<u8>, DeployError> {
    let mut out = Vec::new();
    out.extend_from_slice(&step.op.get().to_le_bytes());
    out.extend_from_slice(&step.ordinal.to_le_bytes());
    out.push(match step.direction {
        StepDirection::Forward => 0,
        StepDirection::Undo => 1,
    });
    out.push(match step.mode {
        DeploymentMode::Copy => 0,
        DeploymentMode::LinuxHardlink => 1,
    });
    put_blob(&mut out, &encode_bound(&step.spec.target)?);
    out.extend_from_slice(&encode_pre_image(&step.spec.original));
    put_blob(&mut out, &encode_pre_state(&step.spec.pre));
    put_blob(&mut out, &encode_output(&step.spec.output));
    out.extend_from_slice(&encode_pre_image(&step.step_pre));
    match &step.staged {
        Some((at, fingerprint)) => {
            out.push(1);
            put_blob(&mut out, &encode_stage(*at));
            put_blob(&mut out, &encode_fingerprint(fingerprint));
        }
        None => out.push(0),
    }
    put_blob(&mut out, &encode_backup(step.retain));
    Ok(out)
}

fn decode_prepared(blob: &[u8]) -> Result<PreparedStep, DeployError> {
    let mut reader = Reader::new(blob);
    let op = OperationId::try_from_u64(reader.u64()?)?;
    let ordinal = reader.u32()?;
    let direction = match reader.u8()? {
        0 => StepDirection::Forward,
        1 => StepDirection::Undo,
        _ => return Err(DeployError::Io),
    };
    let mode = match reader.u8()? {
        0 => DeploymentMode::Copy,
        1 => DeploymentMode::LinuxHardlink,
        _ => return Err(DeployError::Io),
    };
    let target = decode_bound(reader.sized()?)?;
    let original = decode_pre_image(&mut reader)?;
    let pre = decode_pre_state(reader.sized()?)?;
    let output = decode_output(reader.sized()?)?;
    let step_pre = decode_pre_image(&mut reader)?;
    let staged = match reader.u8()? {
        0 => None,
        1 => Some((decode_stage(reader.sized()?)?, reader.fingerprint()?)),
        _ => return Err(DeployError::Io),
    };
    let retain = decode_backup(reader.sized()?)?;
    reader.finish()?;
    Ok(PreparedStep {
        op,
        ordinal,
        direction,
        mode,
        spec: StepSpec {
            target,
            original,
            pre,
            output,
        },
        step_pre,
        staged,
        retain,
    })
}

fn encode_pre_image(image: &PreImage) -> Vec<u8> {
    let mut out = Vec::new();
    put_blob(&mut out, &encode_pre_state(&image.observation));
    match image.backup {
        Some(at) => {
            out.push(1);
            put_blob(&mut out, &encode_backup(at));
        }
        None => out.push(0),
    }
    out
}

fn decode_pre_image(reader: &mut Reader<'_>) -> Result<PreImage, DeployError> {
    let state = reader.sized()?;
    let observation = decode_pre_state(state)?;
    let backup = match reader.u8()? {
        0 => None,
        1 => Some(decode_backup(reader.sized()?)?),
        _ => return Err(DeployError::Io),
    };
    if !valid_pre_image(&PreImage {
        observation: observation.clone(),
        backup,
    }) {
        return Err(DeployError::Io);
    }
    Ok(PreImage {
        observation,
        backup,
    })
}

fn put_blob(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value);
}

fn put_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn take(&mut self, len: usize) -> Result<&'a [u8], DeployError> {
        let end = self.position.checked_add(len).ok_or(DeployError::Io)?;
        let slice = self.bytes.get(self.position..end).ok_or(DeployError::Io)?;
        self.position = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, DeployError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, DeployError> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| DeployError::Io)?,
        ))
    }

    fn u64(&mut self) -> Result<u64, DeployError> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| DeployError::Io)?,
        ))
    }

    fn i64(&mut self) -> Result<i64, DeployError> {
        Ok(i64::from_le_bytes(
            self.take(8)?.try_into().map_err(|_| DeployError::Io)?,
        ))
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DeployError> {
        self.take(N)?.try_into().map_err(|_| DeployError::Io)
    }

    fn string(&mut self) -> Result<&'a str, DeployError> {
        let len = usize::try_from(self.u32()?).map_err(|_| DeployError::Io)?;
        std::str::from_utf8(self.take(len)?).map_err(|_| DeployError::Io)
    }

    fn sized(&mut self) -> Result<&'a [u8], DeployError> {
        let len = usize::try_from(self.u32()?).map_err(|_| DeployError::Io)?;
        self.take(len)
    }

    fn fingerprint(&mut self) -> Result<Fingerprint, DeployError> {
        decode_fingerprint(self.sized()?)
    }

    fn source(&mut self) -> Result<SourceRef, DeployError> {
        let blob = self.sized()?;
        let mut reader = Reader::new(blob);
        let mod_id = marduk_core::ids::ModId::new(reader.u64()?);
        let path = RelativePath::parse(reader.string()?).map_err(|_| DeployError::Io)?;
        let identity = decode_root(reader.sized()?)?;
        let source = SourceRef {
            mod_id,
            path,
            identity,
            sha256: reader.array()?,
            len: reader.u64()?,
        };
        reader.finish()?;
        Ok(source)
    }

    fn backup(&mut self) -> Result<BackupRef, DeployError> {
        decode_backup(self.sized()?)
    }

    fn finish(&self) -> Result<(), DeployError> {
        if self.position == self.bytes.len() {
            Ok(())
        } else {
            Err(DeployError::Io)
        }
    }
}

#[cfg(test)]
mod identity_codec_tests {
    use super::{decode_root, encode_root};
    use marduk_core::deployment::DeployError;
    use marduk_core::root_identity::{NativeIdentity, RootIdentity};

    fn linux(tree: Option<u64>) -> RootIdentity {
        RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
            fs_magic: 0x9123_4567_89ab_cdef,
            fs_id: [7u8; 16],
            tree_id: tree,
            ino: 9_000_000_001,
            birth: (-1234, 5678),
        })
    }

    fn windows() -> RootIdentity {
        RootIdentity::from_adapter_evidence(NativeIdentity::Windows {
            volume_serial: 0xfeed_face,
            file_id: [3u8; 16],
            creation_100ns: 132_000_000_000,
        })
    }

    #[test]
    fn identity_codec_round_trips_both_domains() {
        for root in [linux(Some(11)), linux(None), windows()] {
            let encoded = encode_root(&root);
            assert_eq!(decode_root(&encoded).unwrap(), root);
        }
    }

    #[test]
    fn identity_codec_refuses_malformed_blobs() {
        let valid = encode_root(&linux(Some(11)));
        asserts_io_err(&[]);
        asserts_io_err(&[0]);
        asserts_io_err(&[1]);
        asserts_io_err(&[2]);
        asserts_io_err(&valid[..valid.len() - 1]);
        // Unknown tree marker.
        let mut unknown_tree = valid.clone();
        let marker = 1 + 8 + 16;
        unknown_tree[marker] = 2;
        asserts_io_err(&unknown_tree);
        // Unknown identity tag.
        let mut unknown_tag = valid;
        unknown_tag[0] = 2;
        asserts_io_err(&unknown_tag);
    }

    #[test]
    fn identity_codec_refuses_trailing_bytes() {
        let mut blob = encode_root(&windows());
        blob.push(0);
        asserts_io_err(&blob);
        let mut blob = encode_root(&linux(None));
        blob.extend_from_slice(&[1, 2, 3]);
        asserts_io_err(&blob);
    }

    fn asserts_io_err(blob: &[u8]) {
        assert_eq!(decode_root(blob), Err(DeployError::Io), "{blob:?}");
    }
}
