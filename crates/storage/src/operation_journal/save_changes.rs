//! D01.2 checked local save changes.
//!
//! A reviewed child is bound to its exact source object, parent directory and
//! destination directory. Copy and Move publish a verified target before any
//! source cleanup; the removal itself is a separate durable step. Remove renames
//! the reviewed entry to a journal-owned sibling before deleting it. Recovery
//! rereads the recorded identities and never adopts or re-copies an unproven
//! artifact.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use marduk_core::root_identity::{Fingerprint, RootIdentity};
use marduk_platform::effects::{self, CopyError};
use rusqlite::params;

use super::{decode_locator, decode_root, encode_locator, encode_root, sql_id, OperationJournal};

pub const STAGE_PREFIX: &str = ".marduk-save-";
pub const REMOVE_PREFIX: &str = ".marduk-save-remove-";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveChangeKind {
    Copy,
    Move,
    Remove,
}

impl SaveChangeKind {
    fn token(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Move => "move",
            Self::Remove => "remove",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "copy" => Some(Self::Copy),
            "move" => Some(Self::Move),
            "remove" => Some(Self::Remove),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcomeStatus {
    Applied,
    CleanupPending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcomeReason {
    SourceChanged,
    CleanupFailed,
    TargetUnavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveOutcome {
    pub status: SaveOutcomeStatus,
    pub reason: Option<SaveOutcomeReason>,
}

impl SaveOutcome {
    fn applied() -> Self {
        Self {
            status: SaveOutcomeStatus::Applied,
            reason: None,
        }
    }

    fn pending(reason: SaveOutcomeReason) -> Self {
        Self {
            status: SaveOutcomeStatus::CleanupPending,
            reason: Some(reason),
        }
    }
}

/// One reviewed child supplied by the workspace after preview.
#[derive(Clone, Debug)]
pub struct SavePlanStep {
    pub kind: SaveChangeKind,
    pub source_directory: PathBuf,
    pub source_parent_identity: RootIdentity,
    pub source_leaf: String,
    pub source_identity: RootIdentity,
    pub source_sha256: [u8; 32],
    pub destination_directory: Option<PathBuf>,
    pub destination_parent_identity: Option<RootIdentity>,
    pub destination_leaf: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveError {
    TargetCollision,
    InvalidPath,
    StalePlan,
    Io,
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepStatus {
    Ready,
    TargetStaged,
    TargetConfirmed,
    SourceRemoving,
    Done,
    CleanupPending,
}

impl StepStatus {
    fn token(self) -> &'static str {
        match self {
            Self::Ready => "ready",
            Self::TargetStaged => "target_staged",
            Self::TargetConfirmed => "target_confirmed",
            Self::SourceRemoving => "source_removing",
            Self::Done => "done",
            Self::CleanupPending => "cleanup_pending",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "ready" => Some(Self::Ready),
            "target_staged" => Some(Self::TargetStaged),
            "target_confirmed" => Some(Self::TargetConfirmed),
            "source_removing" => Some(Self::SourceRemoving),
            "done" => Some(Self::Done),
            "cleanup_pending" => Some(Self::CleanupPending),
            _ => None,
        }
    }
}

struct StepRow {
    ordinal: usize,
    kind: SaveChangeKind,
    source_directory: PathBuf,
    source_parent_identity: RootIdentity,
    source_leaf: String,
    source_identity: RootIdentity,
    source_sha256: [u8; 32],
    destination_directory: Option<PathBuf>,
    destination_parent_identity: Option<RootIdentity>,
    destination_leaf: Option<String>,
    stage_slot: String,
    published_identity: Option<RootIdentity>,
    published_sha256: Option<[u8; 32]>,
    removed_slot: String,
    status: StepStatus,
}

impl StepRow {
    fn source_path(&self) -> PathBuf {
        self.source_directory.join(&self.source_leaf)
    }

    fn destination_path(&self) -> Option<PathBuf> {
        Some(
            self.destination_directory.as_ref()?.join(
                self.destination_leaf
                    .as_ref()
                    .expect("a destination directory owns a leaf"),
            ),
        )
    }

    fn stage_path(&self) -> Option<PathBuf> {
        let directory = self.destination_directory.as_ref()?;
        Some(directory.join(&self.stage_slot))
    }

    fn removed_path(&self) -> PathBuf {
        self.source_directory.join(&self.removed_slot)
    }
}

fn storage(_: rusqlite::Error) -> SaveError {
    SaveError::Storage
}

fn sha(bytes: &[u8]) -> Result<[u8; 32], SaveError> {
    bytes.try_into().map_err(|_| SaveError::Storage)
}

fn optional_sha(value: Option<Vec<u8>>) -> Result<Option<[u8; 32]>, SaveError> {
    value.map(|bytes| sha(&bytes)).transpose()
}

fn identity_path(bytes: &[u8]) -> Result<RootIdentity, SaveError> {
    decode_root(bytes).map_err(|_| SaveError::Storage)
}

fn optional_identity(bytes: Option<Vec<u8>>) -> Result<Option<RootIdentity>, SaveError> {
    bytes.map(|blob| identity_path(&blob)).transpose()
}

fn optional_path(bytes: Option<Vec<u8>>) -> Result<Option<PathBuf>, SaveError> {
    bytes
        .map(|blob| decode_locator(&blob).ok_or(SaveError::Storage))
        .transpose()
}

fn observe(path: &Path) -> Result<Option<Fingerprint>, SaveError> {
    match effects::fingerprint_path(path) {
        Ok(fingerprint) => Ok(Some(fingerprint)),
        Err(_) => match fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            _ => Err(SaveError::Io),
        },
    }
}

fn matches_source(row: &StepRow, path: &Path) -> Result<bool, SaveError> {
    let Some(fingerprint) = observe(path)? else {
        return Ok(false);
    };
    Ok(
        RootIdentity::from_adapter_evidence(fingerprint.identity) == row.source_identity
            && fingerprint.sha256 == row.source_sha256,
    )
}

fn matches_published(row: &StepRow, path: &Path) -> Result<bool, SaveError> {
    let (Some(identity), Some(sha256)) = (&row.published_identity, row.published_sha256) else {
        return Ok(false);
    };
    let Some(fingerprint) = observe(path)? else {
        return Ok(false);
    };
    Ok(
        &RootIdentity::from_adapter_evidence(fingerprint.identity) == identity
            && fingerprint.sha256 == sha256,
    )
}

fn require_source(row: &StepRow) -> Result<(), SaveError> {
    if matches_source(row, &row.source_path())? {
        Ok(())
    } else {
        Err(SaveError::StalePlan)
    }
}

fn directory_matches(path: &Path, expected: &RootIdentity) -> bool {
    effects::directory_identity(path).is_ok_and(|live| &live == expected)
}

fn source_directory_matches(row: &StepRow) -> bool {
    directory_matches(&row.source_directory, &row.source_parent_identity)
}

/// A Remove has no destination directory; every other kind compares the live
/// parent with the identity recorded at review.
fn destination_directory_matches(row: &StepRow) -> bool {
    match row.destination_directory.as_ref() {
        None => true,
        Some(directory) => row
            .destination_parent_identity
            .as_ref()
            .is_some_and(|expected| directory_matches(directory, expected)),
    }
}

fn require_destination(row: &StepRow) -> Result<(), SaveError> {
    let directory = row
        .destination_directory
        .as_ref()
        .ok_or(SaveError::InvalidPath)?;
    let expected = row
        .destination_parent_identity
        .as_ref()
        .ok_or(SaveError::InvalidPath)?;
    let live = effects::directory_identity(directory).map_err(|_| SaveError::StalePlan)?;
    if &live != expected {
        return Err(SaveError::StalePlan);
    }
    let target = row.destination_path().ok_or(SaveError::InvalidPath)?;
    match fs::symlink_metadata(&target) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SaveError::Io),
        Ok(_) => Err(SaveError::TargetCollision),
    }
}

fn prevalidate_row(row: &StepRow) -> Result<(), SaveError> {
    let live =
        effects::directory_identity(&row.source_directory).map_err(|_| SaveError::StalePlan)?;
    if live != row.source_parent_identity || !matches_source(row, &row.source_path())? {
        return Err(SaveError::StalePlan);
    }
    if row.kind != SaveChangeKind::Remove {
        require_destination(row)?;
    }
    Ok(())
}

/// Revalidate one reviewed plan before any journal row or effect exists.
pub fn validate_save_plan(steps: &[SavePlanStep]) -> Result<(), SaveError> {
    for step in steps {
        let row = StepRow {
            ordinal: 0,
            kind: step.kind,
            source_directory: step.source_directory.clone(),
            source_parent_identity: step.source_parent_identity.clone(),
            source_leaf: step.source_leaf.clone(),
            source_identity: step.source_identity.clone(),
            source_sha256: step.source_sha256,
            destination_directory: step.destination_directory.clone(),
            destination_parent_identity: step.destination_parent_identity.clone(),
            destination_leaf: step.destination_leaf.clone(),
            stage_slot: String::new(),
            published_identity: None,
            published_sha256: None,
            removed_slot: String::new(),
            status: StepStatus::Ready,
        };
        prevalidate_row(&row)?;
    }
    Ok(())
}

fn copy_error(error: CopyError) -> SaveError {
    match error {
        CopyError::DestinationExists => SaveError::TargetCollision,
        CopyError::TargetUnavailable => SaveError::StalePlan,
        CopyError::Sharing | CopyError::Unsupported(_) | CopyError::Io => SaveError::Io,
    }
}

fn publish_error(error: io::Error) -> SaveError {
    if error.kind() == io::ErrorKind::AlreadyExists {
        SaveError::TargetCollision
    } else {
        SaveError::Io
    }
}

/// An optional `:N` selects a one-based step within the batch.
fn cut(point: &str, step: Option<usize>) {
    let Ok(requested) = std::env::var("MARDUK_TEST_SAVE_CUT_POINT") else {
        return;
    };
    if requested == point
        || requested.split_once(':').is_some_and(|(name, ordinal)| {
            name == point
                && ordinal
                    .parse::<usize>()
                    .ok()
                    .is_some_and(|n| Some(n) == step)
        })
    {
        std::process::exit(42);
    }
}

impl OperationJournal {
    /// Persist the reviewed batch and return its stable id.
    pub fn create_save_batch(
        &mut self,
        installation: u64,
        profile: u64,
        steps: &[SavePlanStep],
    ) -> Result<i64, SaveError> {
        if steps.is_empty() {
            return Err(SaveError::InvalidPath);
        }
        let tx = self.immediate().map_err(|_| SaveError::Storage)?;
        tx.execute(
            "INSERT INTO save_change_batches (installation_id, profile_id) VALUES (?1, ?2)",
            params![
                sql_id(installation).map_err(|_| SaveError::Storage)?,
                sql_id(profile).map_err(|_| SaveError::Storage)?
            ],
        )
        .map_err(storage)?;
        let id = tx.last_insert_rowid();
        for (ordinal, step) in steps.iter().enumerate() {
            let stage_slot = format!("{STAGE_PREFIX}{id}-{ordinal}.stage");
            let removed_slot = format!("{REMOVE_PREFIX}{id}-{ordinal}.remove");
            tx.execute(
                "INSERT INTO save_change_steps (batch_id, ordinal, kind, source_directory, \
                 source_parent_identity, source_leaf, source_identity, source_sha256, \
                 destination_directory, destination_parent_identity, destination_leaf, \
                 stage_slot, removed_slot, status) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'ready')",
                params![
                    id,
                    ordinal as i64,
                    step.kind.token(),
                    encode_locator(&step.source_directory),
                    encode_root(&step.source_parent_identity),
                    step.source_leaf,
                    encode_root(&step.source_identity),
                    step.source_sha256.as_slice(),
                    step.destination_directory
                        .as_ref()
                        .map(|path| encode_locator(path)),
                    step.destination_parent_identity.as_ref().map(encode_root),
                    step.destination_leaf,
                    stage_slot,
                    removed_slot,
                ],
            )
            .map_err(storage)?;
        }
        tx.commit().map_err(storage)?;
        Ok(id)
    }

    /// Complete one existing batch. A live cleanup failure is an outcome, not a
    /// plan error: the verified target and retained source stay in place.
    pub fn apply_save_batch(
        &mut self,
        batch: i64,
        steps: &[SavePlanStep],
        fail_removal: Option<u32>,
    ) -> Result<(Vec<SaveOutcome>, bool), SaveError> {
        if self.save_batch(batch)?.len() != steps.len() {
            return Err(SaveError::StalePlan);
        }
        let mut rows = self.save_batch(batch)?;
        prevalidate(&rows)?;
        for row in rows.iter_mut() {
            let ordinal = row.ordinal;
            publish_target(self, batch, ordinal, row)?;
        }
        let mut outcomes = Vec::with_capacity(rows.len());
        for row in rows.iter_mut() {
            let ordinal = row.ordinal;
            if row.status == StepStatus::Done {
                outcomes.push(SaveOutcome::applied());
                continue;
            }
            if row.kind == SaveChangeKind::Copy {
                outcomes.push(SaveOutcome::applied());
                continue;
            }
            outcomes.push(cleanup_source(self, batch, ordinal, row, fail_removal)?);
        }
        let complete = rows.iter().all(|row| row.status == StepStatus::Done);
        if complete {
            self.delete_save_batch(batch)?;
        }
        Ok((outcomes, complete))
    }

    /// Reconcile interrupted save batches before any command is served.
    pub fn recover_save_changes(&mut self) -> Result<(), SaveError> {
        let batches: Vec<i64> = {
            let mut query = self
                .connection
                .prepare("SELECT id FROM save_change_batches ORDER BY id")
                .map_err(storage)?;
            query
                .query_map([], |row| row.get::<_, i64>(0))
                .map_err(storage)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(storage)?
        };
        for batch in batches {
            let rows = self.save_batch(batch)?;
            for mut row in rows.into_iter() {
                let ordinal = row.ordinal;
                match row.status {
                    StepStatus::Done => self.delete_save_step(batch, ordinal)?,
                    StepStatus::Ready | StepStatus::TargetStaged => {
                        // Dropping a `ready`/`target_staged` row is only safe
                        // while both reviewed parents are still the recorded
                        // directories. A mismatch leaves the row for a later
                        // open and writes no path: the stage may no longer be
                        // ours.
                        if source_directory_matches(&row) && destination_directory_matches(&row) {
                            discard_stage(&row)?;
                            self.delete_save_step(batch, ordinal)?;
                        }
                    }
                    StepStatus::TargetConfirmed
                    | StepStatus::SourceRemoving
                    | StepStatus::CleanupPending => {
                        // A required parent-identity mismatch settles the row
                        // `cleanup_pending` (a Copy requires only its
                        // destination parent); unlike `ready`/`target_staged`,
                        // a published target or unremoved source may still
                        // exist, so the row is kept. Neither branch writes a
                        // path.
                        // A Copy's verified target is its whole effect; its
                        // source is never a cleanup candidate.
                        let copy = row.kind == SaveChangeKind::Copy;
                        let directories_match = destination_directory_matches(&row)
                            && (copy || source_directory_matches(&row));
                        let target_matches = row.kind == SaveChangeKind::Remove
                            || matches_published(
                                &row,
                                &row.destination_path().ok_or(SaveError::Storage)?,
                            )?;
                        if !directories_match || !target_matches {
                            row.status = StepStatus::CleanupPending;
                            self.settle_save_step(batch, ordinal, &row)?;
                            continue;
                        }
                        if copy {
                            self.delete_save_step(batch, ordinal)?;
                            continue;
                        }
                        let outcome = cleanup_source(self, batch, ordinal, &mut row, None)?;
                        if outcome.status == SaveOutcomeStatus::Applied {
                            self.delete_save_step(batch, ordinal)?;
                        }
                    }
                }
            }
            if self.save_batch(batch)?.is_empty() {
                self.delete_save_batch(batch)?;
            }
        }
        Ok(())
    }

    fn save_batch(&self, batch: i64) -> Result<Vec<StepRow>, SaveError> {
        let mut query = self
            .connection
            .prepare(
                "SELECT kind, source_directory, source_parent_identity, source_leaf, \
                 source_identity, source_sha256, destination_directory, \
                 destination_parent_identity, destination_leaf, stage_slot, \
                 published_identity, published_sha256, removed_slot, status, ordinal \
                 FROM save_change_steps WHERE batch_id = ?1 ORDER BY ordinal",
            )
            .map_err(storage)?;
        let rows = query
            .query_map([batch], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Vec<u8>>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, Vec<u8>>(4)?,
                    row.get::<_, Vec<u8>>(5)?,
                    row.get::<_, Option<Vec<u8>>>(6)?,
                    row.get::<_, Option<Vec<u8>>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, String>(9)?,
                    row.get::<_, Option<Vec<u8>>>(10)?,
                    row.get::<_, Option<Vec<u8>>>(11)?,
                    row.get::<_, String>(12)?,
                    row.get::<_, String>(13)?,
                    row.get::<_, i64>(14)?,
                ))
            })
            .map_err(storage)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(storage)?;
        rows.into_iter()
            .map(|row| {
                let kind = SaveChangeKind::parse(&row.0).ok_or(SaveError::Storage)?;
                let source_directory = decode_locator(&row.1).ok_or(SaveError::Storage)?;
                let source_parent_identity = identity_path(&row.2)?;
                let source_identity = identity_path(&row.4)?;
                let source_sha256 = sha(&row.5)?;
                let destination_directory = optional_path(row.6)?;
                let destination_parent_identity = optional_identity(row.7)?;
                let status = StepStatus::parse(&row.13).ok_or(SaveError::Storage)?;
                Ok(StepRow {
                    ordinal: usize::try_from(row.14).map_err(|_| SaveError::Storage)?,
                    kind,
                    source_directory,
                    source_parent_identity,
                    source_leaf: row.3,
                    source_identity,
                    source_sha256,
                    destination_directory,
                    destination_parent_identity,
                    destination_leaf: row.8,
                    stage_slot: row.9,
                    published_identity: optional_identity(row.10)?,
                    published_sha256: optional_sha(row.11)?,
                    removed_slot: row.12,
                    status,
                })
            })
            .collect()
    }

    fn set_save_step(
        &self,
        batch: i64,
        ordinal: usize,
        status: StepStatus,
        published_identity: Option<&RootIdentity>,
        published_sha256: Option<[u8; 32]>,
    ) -> Result<(), SaveError> {
        let affected = self
            .connection
            .execute(
                "UPDATE save_change_steps SET status = ?1, published_identity = ?2, \
                 published_sha256 = ?3 WHERE batch_id = ?4 AND ordinal = ?5",
                params![
                    status.token(),
                    published_identity.map(encode_root),
                    published_sha256.as_ref().map(|bytes| bytes.as_slice()),
                    batch,
                    ordinal as i64,
                ],
            )
            .map_err(storage)?;
        if affected == 1 {
            Ok(())
        } else {
            Err(SaveError::Storage)
        }
    }

    fn settle_save_step(&self, batch: i64, ordinal: usize, row: &StepRow) -> Result<(), SaveError> {
        self.set_save_step(
            batch,
            ordinal,
            row.status,
            row.published_identity.as_ref(),
            row.published_sha256,
        )
    }

    fn delete_save_step(&mut self, batch: i64, ordinal: usize) -> Result<(), SaveError> {
        self.connection
            .execute(
                "DELETE FROM save_change_steps WHERE batch_id = ?1 AND ordinal = ?2",
                params![batch, ordinal as i64],
            )
            .map_err(storage)?;
        Ok(())
    }

    fn delete_save_batch(&mut self, batch: i64) -> Result<(), SaveError> {
        let tx = self.immediate().map_err(|_| SaveError::Storage)?;
        tx.execute("DELETE FROM save_change_steps WHERE batch_id = ?1", [batch])
            .map_err(storage)?;
        tx.execute("DELETE FROM save_change_batches WHERE id = ?1", [batch])
            .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(())
    }
}

fn prevalidate(rows: &[StepRow]) -> Result<(), SaveError> {
    for row in rows {
        match row.status {
            StepStatus::Ready => prevalidate_row(row)?,
            StepStatus::TargetStaged => require_source(row)?,
            _ => {}
        }
    }
    Ok(())
}

fn publish_target(
    journal: &OperationJournal,
    batch: i64,
    ordinal: usize,
    row: &mut StepRow,
) -> Result<(), SaveError> {
    if row.kind == SaveChangeKind::Remove {
        if row.status == StepStatus::Ready {
            require_source(row)?;
            row.status = StepStatus::TargetConfirmed;
            row.published_identity = Some(row.source_identity.clone());
            row.published_sha256 = Some(row.source_sha256);
            journal.settle_save_step(batch, ordinal, row)?;
            cut("after_target_confirmed", Some(ordinal + 1));
        }
        return Ok(());
    }
    if row.status != StepStatus::Ready && row.status != StepStatus::TargetStaged {
        return Ok(());
    }
    let directory = row
        .destination_directory
        .as_ref()
        .ok_or(SaveError::InvalidPath)?;
    let stage_path = row.stage_path().ok_or(SaveError::InvalidPath)?;
    if row.status == StepStatus::Ready {
        require_destination(row)?;
        require_source(row)?;
        let source = row.source_path();
        let (_, sha256) = match effects::copy_file(&source, &stage_path) {
            Ok(copied) => copied,
            Err(error) => {
                // The stage name belongs to this journal row; a partial or
                // leftover file there must not block the retained plan's retry.
                let _ = fs::remove_file(&stage_path);
                return Err(copy_error(error));
            }
        };
        if sha256 != row.source_sha256 {
            let _ = fs::remove_file(&stage_path);
            return Err(SaveError::StalePlan);
        }
        let fingerprint = observe(&stage_path)?.ok_or(SaveError::Io)?;
        row.published_identity = Some(RootIdentity::from_adapter_evidence(fingerprint.identity));
        row.published_sha256 = Some(fingerprint.sha256);
        row.status = StepStatus::TargetStaged;
        journal.settle_save_step(batch, ordinal, row)?;
    }
    let handle = effects::open_directory(directory).map_err(|_| SaveError::Io)?;
    let target = row.destination_path().ok_or(SaveError::InvalidPath)?;
    effects::publish(
        &handle,
        &row.stage_slot,
        &handle,
        row.destination_leaf
            .as_deref()
            .ok_or(SaveError::InvalidPath)?,
        &stage_path,
        &target,
    )
    .map_err(publish_error)?;
    effects::sync_bound_directory(&handle, directory).map_err(|_| SaveError::Io)?;
    cut("after_target_published", Some(ordinal + 1));
    if !matches_published(row, &target)? {
        return Err(SaveError::Io);
    }
    row.status = StepStatus::TargetConfirmed;
    journal.settle_save_step(batch, ordinal, row)?;
    cut("after_target_confirmed", Some(ordinal + 1));
    if row.kind == SaveChangeKind::Copy {
        // A copy's verified target is its whole effect. No source cleanup step
        // exists, so the row settles immediately.
        row.status = StepStatus::Done;
        journal.settle_save_step(batch, ordinal, row)?;
    }
    Ok(())
}

fn cleanup_source(
    journal: &OperationJournal,
    batch: i64,
    ordinal: usize,
    row: &mut StepRow,
    fail_removal: Option<u32>,
) -> Result<SaveOutcome, SaveError> {
    if row.status == StepStatus::Done {
        return Ok(SaveOutcome::applied());
    }
    if row.kind != SaveChangeKind::Remove {
        let target = row.destination_path().ok_or(SaveError::InvalidPath)?;
        if !matches_published(row, &target)? {
            row.status = StepStatus::CleanupPending;
            journal.settle_save_step(batch, ordinal, row)?;
            return Ok(SaveOutcome::pending(SaveOutcomeReason::TargetUnavailable));
        }
    }
    let source = row.source_path();
    let removed = row.removed_path();
    let handle = effects::open_directory(&row.source_directory).map_err(|_| SaveError::Io)?;

    if let Some(fingerprint) = observe(&removed)? {
        let identity = RootIdentity::from_adapter_evidence(fingerprint.identity);
        if identity == row.source_identity && fingerprint.sha256 == row.source_sha256 {
            if fs::remove_file(&removed).is_err() {
                return pending(
                    journal,
                    batch,
                    ordinal,
                    row,
                    SaveOutcomeReason::CleanupFailed,
                );
            }
            effects::sync_bound_directory(&handle, &row.source_directory)
                .map_err(|_| SaveError::Io)?;
            row.status = StepStatus::Done;
            journal.settle_save_step(batch, ordinal, row)?;
            cut("after_source_removed", Some(ordinal + 1));
            return Ok(SaveOutcome::applied());
        }
        return pending(
            journal,
            batch,
            ordinal,
            row,
            SaveOutcomeReason::CleanupFailed,
        );
    }

    match observe(&source)? {
        None => {
            // The source is already gone; only an empty owned slot or a
            // completed deletion reaches here.
            row.status = StepStatus::Done;
            journal.settle_save_step(batch, ordinal, row)?;
            Ok(SaveOutcome::applied())
        }
        Some(fingerprint) => {
            let identity = RootIdentity::from_adapter_evidence(fingerprint.identity);
            if identity != row.source_identity || fingerprint.sha256 != row.source_sha256 {
                return pending(
                    journal,
                    batch,
                    ordinal,
                    row,
                    SaveOutcomeReason::SourceChanged,
                );
            }
            cut("before_source_remove", Some(ordinal + 1));
            if fail_removal == Some(ordinal as u32 + 1) {
                return pending(
                    journal,
                    batch,
                    ordinal,
                    row,
                    SaveOutcomeReason::CleanupFailed,
                );
            }
            row.status = StepStatus::SourceRemoving;
            journal.settle_save_step(batch, ordinal, row)?;
            if effects::move_noreplace_in(
                &handle,
                &row.source_directory,
                &row.source_leaf,
                &row.removed_slot,
            )
            .is_err()
            {
                return pending(
                    journal,
                    batch,
                    ordinal,
                    row,
                    SaveOutcomeReason::CleanupFailed,
                );
            }
            effects::sync_bound_directory(&handle, &row.source_directory)
                .map_err(|_| SaveError::Io)?;
            if fs::remove_file(&removed).is_err() {
                return pending(
                    journal,
                    batch,
                    ordinal,
                    row,
                    SaveOutcomeReason::CleanupFailed,
                );
            }
            effects::sync_bound_directory(&handle, &row.source_directory)
                .map_err(|_| SaveError::Io)?;
            row.status = StepStatus::Done;
            journal.settle_save_step(batch, ordinal, row)?;
            cut("after_source_removed", Some(ordinal + 1));
            Ok(SaveOutcome::applied())
        }
    }
}

fn pending(
    journal: &OperationJournal,
    batch: i64,
    ordinal: usize,
    row: &mut StepRow,
    reason: SaveOutcomeReason,
) -> Result<SaveOutcome, SaveError> {
    row.status = StepStatus::CleanupPending;
    journal.settle_save_step(batch, ordinal, row)?;
    Ok(SaveOutcome::pending(reason))
}

fn discard_stage(row: &StepRow) -> Result<(), SaveError> {
    let Some(path) = row.stage_path() else {
        return Ok(());
    };
    match fs::remove_file(&path) {
        Ok(()) => effects::sync_directory(
            row.destination_directory
                .as_ref()
                .ok_or(SaveError::Storage)?,
        )
        .map_err(|_| SaveError::Io),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(SaveError::Io),
    }
}
