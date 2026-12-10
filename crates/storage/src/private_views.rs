//! Durable records for bound-route private launches.
//!
//! One record owns the reviewed launch intent, the reservation that is written
//! before the spawn, the prepared-view manifest capture compares against, and
//! the separately reported launch and cleanup states. It is bound to the
//! launching installation, profile and revision; a later live selection change
//! never re-binds a recorded launch. `docs/contracts/m2-deployment-and-launch.md`
//! owns the wire behavior this store makes durable.

use std::fs::File;
use std::path::{Path, PathBuf};

use marduk_core::deployment::DeployError;
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_platform::steam::ProtonRoute;
use marduk_platform::{GateError, WriterGate, WriterGuard};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, TransactionBehavior};

use crate::operation_journal::{
    decode_identity_blob, decode_locator, decode_root, encode_identity_blob, encode_locator,
    encode_root,
};

/// The durable token for the Linux bound-route private view mode.
pub const MODE: &str = "linux_private_view";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchState {
    Prepared,
    Running,
    Exited,
    CaptureFailed,
    Failed,
}

impl LaunchState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Running => "running",
            Self::Exited => "exited",
            Self::CaptureFailed => "capture_failed",
            Self::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "prepared" => Some(Self::Prepared),
            "running" => Some(Self::Running),
            "exited" => Some(Self::Exited),
            "capture_failed" => Some(Self::CaptureFailed),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnState {
    /// The reviewed intent exists and no reservation was written.
    Previewed,
    /// The durable reservation exists; the spawn receipt is not recorded.
    Spawning,
    /// The spawn receipt exists.
    Spawned,
    /// A receipt was refused. It is terminal and never replayed.
    Failed,
}

impl SpawnState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Previewed => "previewed",
            Self::Spawning => "spawning",
            Self::Spawned => "spawned",
            Self::Failed => "failed",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "previewed" => Some(Self::Previewed),
            "spawning" => Some(Self::Spawning),
            "spawned" => Some(Self::Spawned),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupState {
    Pending,
    Complete,
    Blocked,
}

impl CleanupState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Complete => "complete",
            Self::Blocked => "blocked",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(Self::Pending),
            "complete" => Some(Self::Complete),
            "blocked" => Some(Self::Blocked),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrivateViewSettings {
    pub role: String,
    pub source: PathBuf,
    pub view: PathBuf,
}

/// One prepared view file: its view-relative byte path, length, mtime and the
/// device/inode it carried at preparation. The path is bytes because a game
/// tree has no UTF-8 guarantee; a `linked/` entry uses the identity to tell an
/// unchanged mod link from a name a tool replaced with a new inode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub path: Vec<u8>,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: u32,
    pub dev: u64,
    pub ino: u64,
}

/// Which installation root a persisted overlay binding targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoredOverlayRoot {
    Data,
    GameRoot,
    UserData,
}

/// One reviewed library binding: the overlay row's root and target, the live
/// library file's durable identity, its length and SHA-256. Preview records the
/// live bytes; Apply re-reads them and refuses when any field moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchBinding {
    pub root: StoredOverlayRoot,
    pub relative: String,
    pub identity: NativeIdentity,
    pub len: u64,
    pub sha256: [u8; 32],
}

/// One capture-owned output file recorded after capture wrote it into the
/// launching profile's output role. `identity`, `sha256` and `len` are the
/// exact bytes promotion reviews; ownership is the recorded launch, never a
/// comparison against other files under the profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaptureOutput {
    /// The stable wire role token: `data`, `plugin_settings` or `game_ini`.
    pub role: String,
    /// Role-relative path of the captured file.
    pub path: String,
    pub identity: NativeIdentity,
    pub sha256: [u8; 32],
    pub len: u64,
}

/// The reviewed launch intent a new row records before any view exists.
#[derive(Clone, Debug)]
pub struct NewPrivateView {
    pub installation_id: u64,
    pub locator: PathBuf,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    pub game_key: String,
    pub profile_id: u64,
    pub revision: [u8; 32],
    /// The route this launch is bound to: `linux_private_view` or `windows_usvfs`.
    pub mode: String,
    pub executable_kind: String,
    pub executable: PathBuf,
    pub working_directory: PathBuf,
    pub game_root: PathBuf,
    pub data_root: PathBuf,
    pub output_directory: PathBuf,
    /// The verified runtime artifact directory, for the Windows route only.
    pub runtime: Option<PathBuf>,
    /// Hex SHA-256 of the loaded runtime DLL, for the Windows route only.
    pub runtime_hash: Option<String>,
    /// The reviewed Steam Play route for a Windows executable target. A native
    /// Linux launch records `None`; the USVFS route uses `runtime` instead.
    pub steam_route: Option<ProtonRoute>,
    /// The live library fingerprints reviewed at Preview, in overlay order.
    pub binding: Vec<LaunchBinding>,
    /// Canonical digest of the archive edits reviewed at Preview. `None` means
    /// the reviewed route has no archive effects.
    pub archive_seal: Option<[u8; 32]>,
}

#[derive(Clone, Debug)]
pub struct PrivateViewRecord {
    pub id: u64,
    pub installation_id: u64,
    pub locator: PathBuf,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    pub game_key: String,
    pub profile_id: u64,
    pub revision: [u8; 32],
    pub executable_kind: String,
    pub executable: PathBuf,
    pub executable_review: Option<Vec<u8>>,
    pub working_directory: PathBuf,
    pub game_root: PathBuf,
    pub data_root: PathBuf,
    pub mode: String,
    pub view_root: Option<PathBuf>,
    pub output_directory: PathBuf,
    pub runtime: Option<PathBuf>,
    pub runtime_hash: Option<String>,
    pub steam_route: Option<ProtonRoute>,
    pub binding: Vec<LaunchBinding>,
    pub archive_seal: Option<[u8; 32]>,
    pub settings: Vec<PrivateViewSettings>,
    pub launch_state: LaunchState,
    pub spawn_state: SpawnState,
    pub pid: Option<u32>,
    pub pgid: Option<u32>,
    pub started_at: Option<String>,
    pub exit_observed: bool,
    pub cleanup_state: CleanupState,
    pub cleanup_reason: Option<String>,
    pub manifest: Vec<ManifestEntry>,
    pub captured: bool,
}

/// One recorded launch that is not fully settled, as the store reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnresolvedLaunch {
    pub id: u64,
    pub launch: String,
    pub cleanup: String,
}

pub struct PrivateViewStore {
    root: PathBuf,
    _root_handle: File,
    _catalog: marduk_platform::PrivateFile,
    connection: Connection,
    gate: WriterGate,
}

impl PrivateViewStore {
    /// Open the shared catalog and apply the private-view migration under the
    /// view lease.
    pub fn open(app_data: &Path) -> Result<Self, DeployError> {
        let root_handle =
            marduk_platform::open_private_directory(app_data).map_err(|_| DeployError::Io)?;
        let gate =
            WriterGate::open_at(&root_handle, crate::schema::VIEW_LOCK_FILE).map_err(gate_error)?;
        let catalog =
            marduk_platform::open_or_create_private_file(&root_handle, crate::schema::CATALOG_FILE)
                .map_err(|_| DeployError::Io)?;
        let path = catalog.path(&root_handle).map_err(|_| DeployError::Io)?;
        let mut connection = Connection::open_with_flags(&path, OpenFlags::default())
            .map_err(|_| DeployError::Io)?;
        crate::schema::verify_pinned(app_data, &root_handle, &catalog)
            .map_err(|_| DeployError::Io)?;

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
            _catalog: catalog,
            connection,
            gate,
        })
    }

    fn lock(&self) -> Result<WriterGuard, DeployError> {
        self.gate.try_lock().map_err(gate_error)
    }

    fn immediate(&mut self) -> Result<rusqlite::Transaction<'_>, DeployError> {
        self.connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| DeployError::Io)
    }

    /// Record the reviewed intent, its id-derived view root and the settings
    /// role mapping in one durable write. The reservation follows separately.
    pub fn create(
        &mut self,
        new: &NewPrivateView,
        settings: &[(String, PathBuf)],
    ) -> Result<(u64, PathBuf, Vec<PrivateViewSettings>), DeployError> {
        self.create_with_executable_review(new, settings, None)
    }

    pub fn create_with_executable_review(
        &mut self,
        new: &NewPrivateView,
        settings: &[(String, PathBuf)],
        executable_review: Option<&[u8]>,
    ) -> Result<(u64, PathBuf, Vec<PrivateViewSettings>), DeployError> {
        let _guard = self.lock()?;
        let root = self.root.clone();
        let transaction = self.immediate()?;
        transaction
            .execute(
                "INSERT INTO private_views \
                 (installation_id, location, installation, data, game_key, profile_id, revision, \
                  mode, executable_kind, executable, working_directory, game_root, data_root, \
                  output_directory, runtime, runtime_hash, steam_route, binding, launch_state, \
                  spawn_state, cleanup_state, manifest, created_at, archive_seal, tool_review) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, \
                         ?15, ?16, ?17, ?18, 'prepared', 'previewed', 'pending', ?19, ?20, ?21, ?22)",
                params![
                    sql_id(new.installation_id)?,
                    encode_locator(&new.locator).as_slice(),
                    encode_root(&new.installation).as_slice(),
                    encode_root(&new.data).as_slice(),
                    new.game_key,
                    sql_id(new.profile_id)?,
                    new.revision.as_slice(),
                    new.mode,
                    new.executable_kind,
                    encode_locator(&new.executable).as_slice(),
                    encode_locator(&new.working_directory).as_slice(),
                    encode_locator(&new.game_root).as_slice(),
                    encode_locator(&new.data_root).as_slice(),
                    encode_locator(&new.output_directory).as_slice(),
                    new.runtime.as_deref().map(|path| encode_locator(path)),
                    new.runtime_hash,
                    new.steam_route.as_ref().map(ProtonRoute::encode),
                    encode_bindings(&new.binding),
                    encode_manifest(&[]),
                    timestamp(),
                    new.archive_seal.as_ref().map(|seal| seal.as_slice()),
                    executable_review,
                ],
            )
            .map_err(|_| DeployError::Io)?;
        let id = positive(transaction.last_insert_rowid())?;
        let view_root = root.join("views").join(id.to_string());
        transaction
            .execute(
                "UPDATE private_views SET view_root = ?1 WHERE id = ?2",
                params![encode_locator(&view_root).as_slice(), sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        let mut mappings = Vec::with_capacity(settings.len());
        for (ordinal, (role, source)) in settings.iter().enumerate() {
            let mapping = PrivateViewSettings {
                role: role.clone(),
                source: source.clone(),
                view: view_root.join("settings").join(role),
            };
            transaction
                .execute(
                    "INSERT INTO private_view_settings (launch_id, role, source, view, ordinal) \
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        sql_id(id)?,
                        mapping.role,
                        encode_locator(&mapping.source).as_slice(),
                        encode_locator(&mapping.view).as_slice(),
                        i64::try_from(ordinal).map_err(|_| DeployError::Io)?,
                    ],
                )
                .map_err(|_| DeployError::Io)?;
            mappings.push(mapping);
        }
        transaction.commit().map_err(|_| DeployError::Io)?;
        Ok((id, view_root, mappings))
    }

    /// Record the complete prepared manifest before a reservation is written.
    pub fn mark_prepared(
        &mut self,
        id: u64,
        manifest: &[ManifestEntry],
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let changed = self
            .connection
            .execute(
                "UPDATE private_views SET manifest = ?1, launch_state = 'prepared' \
                 WHERE id = ?2 AND spawn_state = 'previewed'",
                params![encode_manifest(manifest), sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(DeployError::Io)
        }
    }

    /// The durable reservation. It precedes the spawn and is never replayed.
    pub fn mark_spawning(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let changed = self
            .connection
            .execute(
                "UPDATE private_views SET spawn_state = 'spawning' \
                 WHERE id = ?1 AND spawn_state = 'previewed'",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(DeployError::Busy)
        }
    }

    /// The spawn receipt. `pid` is the wrapper and `pgid` its managed group.
    pub fn mark_spawned(
        &mut self,
        id: u64,
        pid: u32,
        pgid: u32,
        started_at: &str,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let changed = self
            .connection
            .execute(
                "UPDATE private_views SET spawn_state = 'spawned', launch_state = 'running', \
                 pid = ?1, pgid = ?2, started_at = ?3 \
                 WHERE id = ?4 AND spawn_state = 'spawning'",
                params![i64::from(pid), i64::from(pgid), started_at, sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(DeployError::Io)
        }
    }

    /// A definite refused spawn. The route either never created the child or
    /// refused it before it was observed in the view, so this is not replayable
    /// and the prepared view may be cleaned.
    pub fn mark_spawn_refused(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET spawn_state = 'failed', launch_state = 'failed' \
                 WHERE id = ?1 AND spawn_state = 'spawning'",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// A preparation failure that never attempted a spawn. The record stays
    /// retryable and discardable.
    pub fn mark_failed(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET launch_state = 'failed' WHERE id = ?1",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Refuse the reservation and preserve the record as unprovable work.
    pub fn mark_uncertain(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET spawn_state = 'failed', launch_state = 'failed', \
                 cleanup_state = 'blocked', cleanup_reason = 'spawn_uncertain' WHERE id = ?1",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    pub fn record_reconcile(
        &mut self,
        id: u64,
        launch_state: LaunchState,
        exit_observed: bool,
        cleanup_state: CleanupState,
        cleanup_reason: Option<&str>,
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET launch_state = ?1, exit_observed = ?2, \
                 cleanup_state = ?3, cleanup_reason = ?4 WHERE id = ?5",
                params![
                    launch_state.as_str(),
                    i64::from(exit_observed),
                    cleanup_state.as_str(),
                    cleanup_reason,
                    sql_id(id)?,
                ],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    pub fn mark_capture_failed(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET launch_state = 'capture_failed', \
                 cleanup_state = 'blocked', cleanup_reason = 'capture_failed' WHERE id = ?1",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Record the capture-owned outputs and the captured flag in one durable
    /// write. The flag is set only when every row is present, so a cut either
    /// leaves the capture pending or records the complete set.
    pub fn mark_captured(
        &mut self,
        id: u64,
        captures: &[CaptureOutput],
    ) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        let transaction = self.immediate()?;
        for capture in captures {
            transaction
                .execute(
                    "INSERT INTO capture_outputs (launch_id, role, path, identity, sha256, len) \
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        sql_id(id)?,
                        capture.role,
                        capture.path,
                        encode_identity_blob(&capture.identity),
                        capture.sha256.as_slice(),
                        i64::try_from(capture.len).map_err(|_| DeployError::Io)?,
                    ],
                )
                .map_err(|_| DeployError::Io)?;
        }
        let changed = transaction
            .execute(
                "UPDATE private_views SET captured = 1 WHERE id = ?1 AND captured = 0",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        if changed != 1 {
            return Err(DeployError::Io);
        }
        transaction.commit().map_err(|_| DeployError::Io)
    }

    /// The capture-owned outputs of one recorded launch, in role/path order.
    /// Nothing is observed or inferred here; a missing row is not an output.
    pub fn captures(&mut self, id: u64) -> Result<Vec<CaptureOutput>, DeployError> {
        Ok(self
            .query_captures(
                "SELECT launch_id, role, path, identity, sha256, len FROM capture_outputs \
                 WHERE launch_id = ?1 ORDER BY role, path",
                [sql_id(id)?],
            )?
            .into_iter()
            .map(|(_, capture)| capture)
            .collect())
    }

    /// Newest published receipt for each Data path of the owning profile.
    pub fn profile_data_captures(
        &self,
        installation: u64,
        profile: u64,
    ) -> Result<Vec<(u64, CaptureOutput)>, DeployError> {
        self.query_captures(
            "SELECT c.launch_id, c.role, c.path, c.identity, c.sha256, c.len \
             FROM capture_outputs c WHERE c.rowid IN (\
                 SELECT max(o.rowid) FROM capture_outputs o JOIN private_views v \
                 ON v.id = o.launch_id WHERE v.installation_id = ?1 AND v.profile_id = ?2 \
                 AND v.captured = 1 AND o.role = 'data' GROUP BY o.path\
             ) ORDER BY c.path",
            [sql_id(installation)?, sql_id(profile)?],
        )
    }

    pub fn has_active_profile_view(
        &self,
        installation: u64,
        profile: u64,
    ) -> Result<bool, DeployError> {
        self.connection.query_row(
            "SELECT EXISTS(SELECT 1 FROM private_views WHERE installation_id = ?1 AND profile_id = ?2 \
             AND spawn_state IN ('spawning', 'spawned') AND cleanup_state != 'complete')",
            [sql_id(installation)?, sql_id(profile)?],
            |row| row.get(0),
        ).map_err(|_| DeployError::Io)
    }

    fn query_captures(
        &self,
        sql: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<(u64, CaptureOutput)>, DeployError> {
        let mut statement = self.connection.prepare(sql).map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map(args, |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Vec<u8>>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, i64>(5)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut captures = Vec::new();
        for row in rows {
            let (launch, role, path, identity, sha256, len) = row.map_err(|_| DeployError::Io)?;
            captures.push((
                u64::try_from(launch).map_err(|_| DeployError::Io)?,
                CaptureOutput {
                    role,
                    path,
                    identity: decode_identity_blob(&identity)?,
                    sha256: sha256.try_into().map_err(|_| DeployError::Io)?,
                    len: u64::try_from(len).map_err(|_| DeployError::Io)?,
                },
            ));
        }
        Ok(captures)
    }

    pub fn mark_blocked(&mut self, id: u64, reason: &str) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET cleanup_state = 'blocked', cleanup_reason = ?1 \
                 WHERE id = ?2",
                params![reason, sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    pub fn mark_complete(&mut self, id: u64) -> Result<(), DeployError> {
        let _guard = self.lock()?;
        self.connection
            .execute(
                "UPDATE private_views SET cleanup_state = 'complete', cleanup_reason = NULL \
                 WHERE id = ?1",
                [sql_id(id)?],
            )
            .map_err(|_| DeployError::Io)?;
        Ok(())
    }

    /// Whether any recorded launch of this installation is not fully settled.
    ///
    /// A prepared view, a running or capture-failed launch, an in-flight spawn
    /// and a pending/blocked cleanup all name work that must finish before the
    /// recorded roots may change. A completed cleanup is settled whatever its
    /// earlier launch state, so finishing or discarding a launch clears it.
    pub fn unresolved_for_installation(
        &mut self,
        installation_id: u64,
    ) -> Result<bool, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let unresolved: bool = read
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM private_views \
                 WHERE installation_id = ?1 AND cleanup_state != 'complete' AND ( \
                   launch_state IN ('prepared', 'running', 'capture_failed') \
                   OR spawn_state = 'spawning' \
                   OR cleanup_state IN ('pending', 'blocked')))",
                [sql_id(installation_id)?],
                |row| row.get(0),
            )
            .map_err(|_| DeployError::Io)?;
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(unresolved)
    }

    /// Every recorded launch of this installation that is not fully settled,
    /// in id order. This is a read: it never reconciles or writes a record.
    pub fn unresolved_launches(
        &mut self,
        installation_id: u64,
    ) -> Result<Vec<UnresolvedLaunch>, DeployError> {
        let read = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let mut statement = read
            .prepare(
                "SELECT id, launch_state, cleanup_state FROM private_views \
                 WHERE installation_id = ?1 AND cleanup_state != 'complete' AND ( \
                   launch_state IN ('prepared', 'running', 'capture_failed') \
                   OR spawn_state = 'spawning' \
                   OR cleanup_state IN ('pending', 'blocked')) \
                 ORDER BY id",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(installation_id)?], |row| {
                let id: i64 = row.get(0)?;
                Ok((id, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
            })
            .map_err(|_| DeployError::Io)?;
        let mut launches = Vec::new();
        for row in rows {
            let (id, launch, cleanup) = row.map_err(|_| DeployError::Io)?;
            launches.push(UnresolvedLaunch {
                id: positive(id)?,
                launch,
                cleanup,
            });
        }
        drop(statement);
        read.commit().map_err(|_| DeployError::Io)?;
        Ok(launches)
    }

    pub fn get(&mut self, id: u64) -> Result<Option<PrivateViewRecord>, DeployError> {
        let transaction = self.connection.transaction().map_err(|_| DeployError::Io)?;
        let record = transaction
            .query_row(
                "SELECT id, installation_id, location, installation, data, game_key, profile_id, \
                 revision, executable_kind, executable, working_directory, game_root, data_root, \
                 view_root, output_directory, launch_state, spawn_state, pid, pgid, started_at, \
                 exit_observed, cleanup_state, cleanup_reason, manifest, captured, mode, \
                 runtime, runtime_hash, binding, steam_route, tool_review, archive_seal \
                 FROM private_views WHERE id = ?1",
                [sql_id(id)?],
                |row| {
                    let id: i64 = row.get(0)?;
                    let installation_id: i64 = row.get(1)?;
                    let launch_state: String = row.get(15)?;
                    let spawn_state: String = row.get(16)?;
                    let cleanup_state: String = row.get(21)?;
                    let pid: Option<i64> = row.get(17)?;
                    let pgid: Option<i64> = row.get(18)?;
                    let manifest: Vec<u8> = row.get(23)?;
                    let captured: i64 = row.get(24)?;
                    let runtime: Option<Vec<u8>> = row.get(26)?;
                    let binding: Option<Vec<u8>> = row.get(28)?;
                    let steam_route: Option<Vec<u8>> = row.get(29)?;
                    Ok(RawRecord {
                        id,
                        installation_id,
                        locator: row.get(2)?,
                        installation: row.get(3)?,
                        data: row.get(4)?,
                        game_key: row.get(5)?,
                        profile_id: row.get(6)?,
                        revision: row.get(7)?,
                        executable_kind: row.get(8)?,
                        executable: row.get(9)?,
                        executable_review: row.get(30)?,
                        working_directory: row.get(10)?,
                        game_root: row.get(11)?,
                        data_root: row.get(12)?,
                        view_root: row.get(13)?,
                        output_directory: row.get(14)?,
                        mode: row.get(25)?,
                        runtime,
                        runtime_hash: row.get(27)?,
                        steam_route,
                        binding,
                        launch_state,
                        spawn_state,
                        pid,
                        pgid,
                        started_at: row.get(19)?,
                        exit_observed: row.get(20)?,
                        cleanup_state,
                        cleanup_reason: row.get(22)?,
                        manifest,
                        captured,
                        archive_seal: row.get(31)?,
                    })
                },
            )
            .optional()
            .map_err(|_| DeployError::Io)?;
        let Some(raw) = record else {
            transaction.commit().map_err(|_| DeployError::Io)?;
            return Ok(None);
        };
        let mut statement = transaction
            .prepare(
                "SELECT role, source, view FROM private_view_settings \
                 WHERE launch_id = ?1 ORDER BY ordinal",
            )
            .map_err(|_| DeployError::Io)?;
        let rows = statement
            .query_map([sql_id(id)?], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                ))
            })
            .map_err(|_| DeployError::Io)?;
        let mut settings = Vec::new();
        for row in rows {
            let (role, source, view) = row.map_err(|_| DeployError::Io)?;
            settings.push(PrivateViewSettings {
                role,
                source: decode_locator(&source).ok_or(DeployError::Io)?,
                view: decode_locator(&view).ok_or(DeployError::Io)?,
            });
        }
        drop(statement);
        transaction.commit().map_err(|_| DeployError::Io)?;
        raw.finish(settings)
    }
}

struct RawRecord {
    id: i64,
    installation_id: i64,
    locator: Vec<u8>,
    installation: Vec<u8>,
    data: Vec<u8>,
    game_key: String,
    profile_id: i64,
    revision: Vec<u8>,
    executable_kind: String,
    executable: Vec<u8>,
    executable_review: Option<Vec<u8>>,
    working_directory: Vec<u8>,
    game_root: Vec<u8>,
    data_root: Vec<u8>,
    view_root: Option<Vec<u8>>,
    output_directory: Vec<u8>,
    mode: String,
    runtime: Option<Vec<u8>>,
    runtime_hash: Option<String>,
    steam_route: Option<Vec<u8>>,
    binding: Option<Vec<u8>>,
    launch_state: String,
    spawn_state: String,
    pid: Option<i64>,
    pgid: Option<i64>,
    started_at: Option<String>,
    exit_observed: i64,
    cleanup_state: String,
    cleanup_reason: Option<String>,
    manifest: Vec<u8>,
    captured: i64,
    archive_seal: Option<Vec<u8>>,
}

impl RawRecord {
    fn finish(
        self,
        settings: Vec<PrivateViewSettings>,
    ) -> Result<Option<PrivateViewRecord>, DeployError> {
        let pid = self
            .pid
            .map(u32::try_from)
            .transpose()
            .map_err(|_| DeployError::Io)?;
        let pgid = self
            .pgid
            .map(u32::try_from)
            .transpose()
            .map_err(|_| DeployError::Io)?;
        Ok(Some(PrivateViewRecord {
            id: positive(self.id)?,
            installation_id: positive(self.installation_id)?,
            locator: decode_locator(&self.locator).ok_or(DeployError::Io)?,
            installation: decode_root(&self.installation)?,
            data: decode_root(&self.data)?,
            game_key: self.game_key,
            profile_id: positive(self.profile_id)?,
            revision: self.revision.try_into().map_err(|_| DeployError::Io)?,
            executable_kind: self.executable_kind,
            executable: decode_locator(&self.executable).ok_or(DeployError::Io)?,
            executable_review: self.executable_review,
            working_directory: decode_locator(&self.working_directory).ok_or(DeployError::Io)?,
            game_root: decode_locator(&self.game_root).ok_or(DeployError::Io)?,
            data_root: decode_locator(&self.data_root).ok_or(DeployError::Io)?,
            mode: self.mode,
            view_root: self
                .view_root
                .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
                .transpose()?,
            output_directory: decode_locator(&self.output_directory).ok_or(DeployError::Io)?,
            runtime: self
                .runtime
                .map(|blob| decode_locator(&blob).ok_or(DeployError::Io))
                .transpose()?,
            runtime_hash: self.runtime_hash,
            steam_route: match self.steam_route {
                Some(blob) => Some(ProtonRoute::decode(&blob).ok_or(DeployError::Io)?),
                None => None,
            },
            binding: match self.binding {
                Some(blob) => decode_bindings(&blob)?,
                // A row written before the binding column has no reviewed live
                // bytes; Apply compares against them and reports `StalePlan`.
                None => Vec::new(),
            },
            settings,
            launch_state: LaunchState::parse(&self.launch_state).ok_or(DeployError::Io)?,
            spawn_state: SpawnState::parse(&self.spawn_state).ok_or(DeployError::Io)?,
            pid,
            pgid,
            started_at: self.started_at,
            exit_observed: self.exit_observed == 1,
            cleanup_state: CleanupState::parse(&self.cleanup_state).ok_or(DeployError::Io)?,
            cleanup_reason: self.cleanup_reason,
            manifest: decode_manifest(&self.manifest)?,
            captured: self.captured == 1,
            archive_seal: self
                .archive_seal
                .map(|seal| seal.try_into().map_err(|_| DeployError::Io))
                .transpose()?,
        }))
    }
}

fn gate_error(error: GateError) -> DeployError {
    match error {
        GateError::Busy => DeployError::Busy,
        GateError::Unavailable | GateError::Io => DeployError::Io,
    }
}

fn sql_id(value: u64) -> Result<i64, DeployError> {
    if value == 0 || value > i64::MAX as u64 {
        return Err(DeployError::Io);
    }
    Ok(value as i64)
}

fn positive(value: i64) -> Result<u64, DeployError> {
    let value = u64::try_from(value).map_err(|_| DeployError::Io)?;
    if value == 0 {
        return Err(DeployError::Io);
    }
    Ok(value)
}

fn timestamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}

const BINDINGS_V2_MAGIC: &[u8; 4] = b"MBL2";

fn encode_bindings(entries: &[LaunchBinding]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(BINDINGS_V2_MAGIC);
    out.extend_from_slice(&u32::try_from(entries.len()).unwrap_or(0).to_le_bytes());
    for entry in entries {
        let root = match entry.root {
            StoredOverlayRoot::Data => 0u8,
            StoredOverlayRoot::GameRoot => 1u8,
            StoredOverlayRoot::UserData => 2u8,
        };
        out.push(root);
        out.extend_from_slice(
            &u32::try_from(entry.relative.len())
                .unwrap_or(0)
                .to_le_bytes(),
        );
        out.extend_from_slice(entry.relative.as_bytes());
        let identity = encode_identity_blob(&entry.identity);
        out.extend_from_slice(&u32::try_from(identity.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&identity);
        out.extend_from_slice(&entry.len.to_le_bytes());
        out.extend_from_slice(&entry.sha256);
    }
    out
}

fn decode_bindings(blob: &[u8]) -> Result<Vec<LaunchBinding>, DeployError> {
    let mut cursor = Cursor { bytes: blob };
    let v2 = blob.starts_with(BINDINGS_V2_MAGIC);
    if v2 {
        cursor.take(BINDINGS_V2_MAGIC.len())?;
    }
    let count = cursor.u32()?;
    let mut entries = Vec::new();
    for _ in 0..count {
        let root = if v2 {
            match cursor.take(1)?[0] {
                0 => StoredOverlayRoot::Data,
                1 => StoredOverlayRoot::GameRoot,
                2 => StoredOverlayRoot::UserData,
                _ => return Err(DeployError::Io),
            }
        } else {
            // Rows persisted before StoredOverlayRoot only ever recorded Data overlays.
            StoredOverlayRoot::Data
        };
        let relative_len = cursor.u32()? as usize;
        let relative = std::str::from_utf8(cursor.take(relative_len)?)
            .map_err(|_| DeployError::Io)?
            .to_owned();
        let identity_len = cursor.u32()? as usize;
        let identity = decode_identity_blob(cursor.take(identity_len)?)?;
        let len = cursor.u64()?;
        let sha256: [u8; 32] = cursor.take(32)?.try_into().map_err(|_| DeployError::Io)?;
        entries.push(LaunchBinding {
            root,
            relative,
            identity,
            len,
            sha256,
        });
    }
    if !cursor.bytes.is_empty() {
        return Err(DeployError::Io);
    }
    Ok(entries)
}

fn encode_manifest(entries: &[ManifestEntry]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&u32::try_from(entries.len()).unwrap_or(0).to_le_bytes());
    for entry in entries {
        out.extend_from_slice(&u32::try_from(entry.path.len()).unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&entry.path);
        out.extend_from_slice(&entry.len.to_le_bytes());
        out.extend_from_slice(&entry.mtime.to_le_bytes());
        out.extend_from_slice(&entry.mtime_nsec.to_le_bytes());
        out.extend_from_slice(&entry.dev.to_le_bytes());
        out.extend_from_slice(&entry.ino.to_le_bytes());
    }
    out
}

fn decode_manifest(blob: &[u8]) -> Result<Vec<ManifestEntry>, DeployError> {
    let mut cursor = Cursor { bytes: blob };
    let count = cursor.u32()?;
    let mut entries = Vec::new();
    for _ in 0..count {
        let path_len = cursor.u32()? as usize;
        let path = cursor.take(path_len)?.to_vec();
        let len = cursor.u64()?;
        let mtime = cursor.i64()?;
        let mtime_nsec = cursor.u32()?;
        let dev = cursor.u64()?;
        let ino = cursor.u64()?;
        entries.push(ManifestEntry {
            path,
            len,
            mtime,
            mtime_nsec,
            dev,
            ino,
        });
    }
    if !cursor.bytes.is_empty() {
        return Err(DeployError::Io);
    }
    Ok(entries)
}

struct Cursor<'a> {
    bytes: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn take(&mut self, len: usize) -> Result<&'a [u8], DeployError> {
        if self.bytes.len() < len {
            return Err(DeployError::Io);
        }
        let (taken, rest) = self.bytes.split_at(len);
        self.bytes = rest;
        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32, DeployError> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes(
            bytes.try_into().map_err(|_| DeployError::Io)?,
        ))
    }

    fn u64(&mut self) -> Result<u64, DeployError> {
        let bytes = self.take(8)?;
        Ok(u64::from_le_bytes(
            bytes.try_into().map_err(|_| DeployError::Io)?,
        ))
    }

    fn i64(&mut self) -> Result<i64, DeployError> {
        let bytes = self.take(8)?;
        Ok(i64::from_le_bytes(
            bytes.try_into().map_err(|_| DeployError::Io)?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_identity(ino: u64) -> NativeIdentity {
        NativeIdentity::Linux {
            fs_magic: 0x9123_683e,
            fs_id: [1; 16],
            tree_id: Some(1),
            ino,
            birth: (100, 0),
        }
    }

    #[test]
    fn bindings_round_trip_overlay_roots_and_default_legacy_blobs_to_data() {
        let entries = vec![
            LaunchBinding {
                root: StoredOverlayRoot::Data,
                relative: "example.esp".to_owned(),
                identity: sample_identity(10),
                len: 128,
                sha256: [0xaa; 32],
            },
            LaunchBinding {
                root: StoredOverlayRoot::GameRoot,
                relative: "dinput8.dll".to_owned(),
                identity: sample_identity(11),
                len: 256,
                sha256: [0xbb; 32],
            },
        ];
        let encoded = encode_bindings(&entries);
        assert_eq!(decode_bindings(&encoded).unwrap(), entries);

        let mut legacy = Vec::new();
        legacy.extend_from_slice(&1u32.to_le_bytes());
        let rel = b"legacy.esp";
        legacy.extend_from_slice(&(rel.len() as u32).to_le_bytes());
        legacy.extend_from_slice(rel);
        let id = encode_identity_blob(&entries[0].identity);
        legacy.extend_from_slice(&(id.len() as u32).to_le_bytes());
        legacy.extend_from_slice(&id);
        legacy.extend_from_slice(&entries[0].len.to_le_bytes());
        legacy.extend_from_slice(&entries[0].sha256);

        let decoded_legacy = decode_bindings(&legacy).unwrap();
        assert_eq!(decoded_legacy.len(), 1);
        assert_eq!(decoded_legacy[0].root, StoredOverlayRoot::Data);
        assert_eq!(decoded_legacy[0].relative, "legacy.esp");
    }
}
