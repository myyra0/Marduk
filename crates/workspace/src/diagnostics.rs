//! Local support diagnostics: one immutable, reviewed snapshot.
//!
//! `support_snapshot` renders bounded redacted UTF-8 text from allowlisted
//! system facts, workspace counts and the tail of the active session log. A
//! later append, rotation or view filter never changes a snapshot that was
//! already returned: local export and native clipboard Copy use the stored
//! bytes. `support_export_preview` binds one snapshot id and a normalized
//! destination; `support_export_apply` publishes exactly the reviewed bytes and
//! refuses a destination whose identity changed after review. `support_clear`
//! removes only inactive manager-owned session logs, never the active writer,
//! the recovery journal or a lookalike user file.
//!
//! Contract: `docs/contracts/support-diagnostics.md` (M3-A03 frozen local
//! slice). Remote sharing belongs to M4-A03 and is not reachable here.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_core::root_identity::{Fingerprint, RootIdentity};
use sha2::{Digest, Sha256};

use crate::{
    Code, SupportClearResult, SupportExportApplyRequest, SupportExportHistory,
    SupportExportHistoryEntry, SupportExportPreview, SupportExportPreviewRequest,
    SupportExportState, SupportExported, SupportFacts, SupportLogTail, SupportSnapshot, WireError,
    Workspace,
};

/// Largest session-log tail a snapshot includes, in bytes.
pub const SUPPORT_LOG_TAIL_BYTES: usize = 65_536;
/// Largest final snapshot payload, in bytes. The truncation notice is counted
/// inside this cap, as it is inside the log-tail budget.
pub const SUPPORT_SNAPSHOT_BYTES: usize = 131_072;
/// How many reviewed snapshots stay addressable for export. A refresh always
/// creates a new id; the oldest evicted id is a stale plan.
pub const SUPPORT_SNAPSHOTS_KEPT: usize = 8;
/// How many reviewed export plans the in-memory history keeps, newest first.
/// Process death loses the whole list.
pub const SUPPORT_EXPORT_HISTORY_KEPT: usize = 8;
/// Manager-owned inactive rotated logs kept on disk. Retention runs after a
/// successful rotation and once from [`Workspace::open`], and removes only the
/// oldest owned `session-<unix>.log` files.
pub const SUPPORT_LOG_HISTORY_KEPT: usize = 8;

/// Every manager-owned session log starts with this line. Ownership is proven
/// by the header, never by a filename or an age.
const LOG_HEADER: &str = "# marduk session log v1";
/// Active session log rotation threshold in bytes.
const SESSION_LOG_ROTATE_BYTES: u64 = 1_048_576;
/// Longest record one dispatch may append, excluding its newline.
const SESSION_LOG_RECORD_BYTES: usize = 128;
/// `app-data` is the only root role a snapshot discloses.
const ROOT_ROLE: &str = "app-data";

/// In-memory review state. Snapshots are never persisted; reopening the
/// workspace therefore makes every earlier id stale.
pub(crate) struct SupportState {
    next_snapshot: u64,
    next_plan: u64,
    snapshots: VecDeque<SupportSnapshot>,
    plan: Option<ExportPlan>,
    history: VecDeque<SupportExportHistoryEntry>,
}

impl Default for SupportState {
    fn default() -> Self {
        Self {
            next_snapshot: 1,
            next_plan: 1,
            snapshots: VecDeque::new(),
            plan: None,
            history: VecDeque::new(),
        }
    }
}

impl SupportState {
    fn snapshot_id(&mut self) -> String {
        let id = self.next_snapshot;
        self.next_snapshot = self.next_snapshot.wrapping_add(1);
        super::decimal(id)
    }

    fn plan_id(&mut self) -> u64 {
        let id = self.next_plan;
        self.next_plan = self.next_plan.wrapping_add(1);
        id
    }

    fn store(&mut self, snapshot: SupportSnapshot) {
        while self.snapshots.len() >= SUPPORT_SNAPSHOTS_KEPT {
            self.snapshots.pop_front();
        }
        self.snapshots.push_back(snapshot);
    }

    fn snapshot(&self, id: &str) -> Option<&SupportSnapshot> {
        self.snapshots
            .iter()
            .find(|snapshot| snapshot.snapshot_id == id)
    }

    /// Insert one reviewed plan newest first, replacing an entry for the same
    /// plan and evicting the oldest beyond the frozen bound.
    fn record_review(&mut self, entry: SupportExportHistoryEntry) {
        self.history
            .retain(|existing| existing.plan_id != entry.plan_id);
        self.history.push_front(entry);
        while self.history.len() > SUPPORT_EXPORT_HISTORY_KEPT {
            self.history.pop_back();
        }
    }

    /// Move one recorded plan to a new state. A `published` plan is terminal:
    /// a repeat apply cannot downgrade a confirmed publication.
    fn settle(&mut self, plan_id: &str, state: SupportExportState) {
        let Some(entry) = self
            .history
            .iter_mut()
            .find(|entry| entry.plan_id == plan_id)
        else {
            return;
        };
        if entry.state != SupportExportState::Published {
            entry.state = state;
        }
    }
}

/// One reviewed export. It exists only after a preview and records the exact
/// snapshot bytes and the destination identity that was reviewed.
struct ExportPlan {
    id: u64,
    snapshot_id: String,
    destination: PathBuf,
    destination_text: String,
    bytes: u64,
    sha256: [u8; 32],
    /// `None` when the destination was absent at review.
    existing: Option<Fingerprint>,
    /// Identity of the reviewed parent directory.
    parent_identity: RootIdentity,
}

struct LogRead {
    content: String,
    tail_bytes: u64,
    omitted_bytes: u64,
}

impl Workspace {
    /// Render and store one immutable snapshot.
    pub(crate) fn support_snapshot(&mut self) -> Result<SupportSnapshot, WireError> {
        let facts = self.support_facts();
        let log_path = self.app_data.join("logs").join("session.log");
        let (text, log, redactions) = render_snapshot(&log_path, &facts);
        let snapshot_id = self.support.snapshot_id();
        let snapshot = SupportSnapshot {
            snapshot_id,
            bytes: text.len() as u64,
            text,
            facts,
            log,
            redactions,
        };
        self.support.store(snapshot.clone());
        Ok(snapshot)
    }

    /// Bind one stored snapshot to a normalized export destination.
    pub(crate) fn support_export_preview(
        &mut self,
        args: SupportExportPreviewRequest,
    ) -> Result<SupportExportPreview, WireError> {
        let snapshot = self
            .support
            .snapshot(&args.snapshot_id)
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        let bytes = snapshot.bytes;
        let sha256: [u8; 32] = Sha256::digest(snapshot.text.as_bytes()).into();

        let destination = normalize_destination(&args.destination)?;
        let parent = validate_destination_parent(&destination)?;
        let parent_identity = observe_parent(parent)?;
        let destination_text = destination
            .to_str()
            .ok_or_else(|| WireError::new(Code::InvalidPath))?
            .to_owned();
        let existing = match fs::symlink_metadata(&destination) {
            Ok(metadata) if metadata.file_type().is_file() => {
                Some(observe_destination(&destination)?)
            }
            Ok(_) => return Err(WireError::new(Code::TargetCollision)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let replaces = existing.is_some();
        let plan_id = self.support.plan_id();
        let plan_id_text = super::decimal(plan_id);
        self.support.plan = Some(ExportPlan {
            id: plan_id,
            snapshot_id: args.snapshot_id.clone(),
            destination,
            destination_text: destination_text.clone(),
            bytes,
            sha256,
            existing,
            parent_identity,
        });
        self.support.record_review(SupportExportHistoryEntry {
            plan_id: plan_id_text.clone(),
            snapshot_id: args.snapshot_id.clone(),
            destination: destination_text.clone(),
            bytes,
            sha256: super::hex(&sha256),
            state: SupportExportState::Reviewed,
        });
        Ok(SupportExportPreview {
            plan_id: plan_id_text,
            snapshot_id: args.snapshot_id,
            destination: destination_text,
            bytes,
            sha256: super::hex(&sha256),
            replaces,
        })
    }

    /// Publish the exact reviewed bytes to the reviewed destination.
    pub(crate) fn support_export_apply(
        &mut self,
        args: SupportExportApplyRequest,
    ) -> Result<SupportExported, WireError> {
        let plan_id = super::parse_id(&args.plan_id)?;
        let plan = match self.support.plan.take() {
            Some(plan) if plan.id == plan_id => plan,
            Some(plan) => {
                self.support.plan = Some(plan);
                self.support
                    .settle(&args.plan_id, SupportExportState::Refused);
                return Err(WireError::new(Code::StalePlan));
            }
            None => {
                self.support
                    .settle(&args.plan_id, SupportExportState::Refused);
                return Err(WireError::new(Code::StalePlan));
            }
        };
        // The attempt may reach the destination from here on.
        self.support
            .settle(&args.plan_id, SupportExportState::Attempted);
        match self.publish_export(&plan) {
            Ok(exported) => {
                self.support
                    .settle(&args.plan_id, SupportExportState::Published);
                Ok(exported)
            }
            Err(error) => {
                let state = if is_pre_write_refusal(error.code) {
                    SupportExportState::Refused
                } else {
                    SupportExportState::Attempted
                };
                self.support.settle(&args.plan_id, state);
                self.support.plan = Some(plan);
                Err(error)
            }
        }
    }

    /// Read the bounded in-memory export history, newest first.
    ///
    /// Nothing here reads the filesystem: the list is only what preview and
    /// apply recorded in this process.
    pub(crate) fn support_exports(&mut self) -> Result<SupportExportHistory, WireError> {
        Ok(SupportExportHistory {
            entries: self.support.history.iter().cloned().collect(),
        })
    }

    /// Remove inactive manager-owned session logs; never the active writer.
    pub(crate) fn support_clear(&mut self) -> Result<SupportClearResult, WireError> {
        let directory = self.app_data.join("logs");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(SupportClearResult {
                    removed: 0,
                    retained: 0,
                });
            }
            Err(_) => {
                return Ok(SupportClearResult {
                    removed: 0,
                    retained: 0,
                });
            }
        };
        let mut removed = 0u64;
        let mut retained = 0u64;
        for entry in entries.flatten() {
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let path = entry.path();
            let active = entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.eq_ignore_ascii_case("session.log"));
            if !owned_log(&path) {
                continue;
            }
            if active {
                // The active writer is never a clear candidate, and is counted
                // as a deliberately retained manager-owned log.
                retained += 1;
                continue;
            }
            // A permission or removal failure is skipped: it is not a deletion.
            if fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        Ok(SupportClearResult { removed, retained })
    }

    /// Allowlisted facts only. Counts are best-effort integers; no name, path
    /// or document content crosses this boundary.
    fn support_facts(&mut self) -> SupportFacts {
        let records = self.journal.installations().unwrap_or_default();
        let installations = records.len() as u64;
        let mut profiles = 0u64;
        for record in &records {
            if let Ok(headers) = self.catalog.profile_headers(record.id) {
                profiles += headers.len() as u64;
            }
        }
        let selected = self.journal.selected_installation().ok().flatten();
        let pending_operation = selected
            .as_ref()
            .is_some_and(|selected| selected.pending.is_some());
        let mut mods = 0u64;
        let mut enabled_mods = 0u64;
        if let Some(selected) = &selected {
            if let Ok(Some(profile)) = self.catalog.selected_profile(selected.id) {
                if let Ok(view) = self.catalog.profile_view(profile) {
                    for row in view.rows {
                        if row.kind == marduk_storage::library::ProfileRowKind::Mod {
                            mods += 1;
                            if row.enabled {
                                enabled_mods += 1;
                            }
                        }
                    }
                }
            }
        }
        let mut unresolved_launches = 0u64;
        for record in &records {
            if let Ok(launches) = self.views.unresolved_launches(record.id) {
                unresolved_launches += launches.len() as u64;
            }
        }
        SupportFacts {
            app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            os: Some(std::env::consts::OS.to_owned()),
            arch: Some(std::env::consts::ARCH.to_owned()),
            root_role: ROOT_ROLE.to_owned(),
            installations,
            profiles,
            mods,
            enabled_mods,
            pending_operation,
            unresolved_launches,
        }
    }

    fn publish_export(&mut self, plan: &ExportPlan) -> Result<SupportExported, WireError> {
        let text = self
            .support
            .snapshot(&plan.snapshot_id)
            .map(|snapshot| snapshot.text.clone())
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if text.len() as u64 != plan.bytes
            || <[u8; 32]>::from(Sha256::digest(text.as_bytes())) != plan.sha256
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let parent = validate_destination_parent(&plan.destination)?;
        if observe_parent(parent)? != plan.parent_identity {
            return Err(WireError::new(Code::StalePlan));
        }
        recheck_destination(plan)?;

        let leaf = plan
            .destination
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| WireError::new(Code::InvalidPath))?;
        let staging = self.diagnostic_stage_path(plan.id);
        let result = (|| {
            write_stage(&staging, text.as_bytes())?;
            let conflict = if plan.existing.is_some() {
                super::outputs::OutputConflictChoice::Replace
            } else {
                super::outputs::OutputConflictChoice::Refuse
            };
            super::outputs::publish_checked(
                &staging,
                parent,
                leaf,
                plan.bytes,
                &plan.sha256,
                conflict,
            )
        })();
        let _ = fs::remove_file(&staging);
        result?;
        Ok(SupportExported {
            plan_id: super::decimal(plan.id),
            snapshot_id: plan.snapshot_id.clone(),
            destination: plan.destination_text.clone(),
            bytes: plan.bytes,
            sha256: super::hex(&plan.sha256),
        })
    }

    fn diagnostic_stage_path(&self, plan_id: u64) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        self.app_data.join(format!(
            ".marduk-support-{plan_id}-{}-{nonce}.tmp",
            std::process::id()
        ))
    }
}

/// A refusal the export path raises before it starts publishing. Every other
/// apply error may have reached the destination and stays `attempted`.
fn is_pre_write_refusal(code: Code) -> bool {
    matches!(
        code,
        Code::StalePlan
            | Code::InvalidPath
            | Code::TargetCollision
            | Code::TargetUnavailable
            | Code::InvalidRequest
            | Code::UnsupportedTarget
            | Code::MissingPrerequisite
    )
}

/// Append one bounded `<op> <outcome>` record to the active session log.
///
/// A logging or rotation failure is discarded: it never changes the request
/// result. A file without the owner header is a user file and is left
/// untouched, and the active log is rotated before a record would reach the
/// threshold.
pub(crate) fn record_session_log(app_data: &Path, op: &str, outcome: &str) {
    let _ = try_record_session_log(app_data, op, outcome);
}

fn try_record_session_log(app_data: &Path, op: &str, outcome: &str) -> std::io::Result<()> {
    let directory = app_data.join("logs");
    fs::create_dir_all(&directory)?;
    let active = directory.join("session.log");

    let mut line = format!("{op} {outcome}");
    line.truncate(SESSION_LOG_RECORD_BYTES);
    line.push('\n');

    match fs::symlink_metadata(&active) {
        Ok(metadata) if metadata.file_type().is_file() => {
            let len = metadata.len();
            // An existing empty or headerless file is a user file. Never claim
            // it by writing a header, append to it, or rotate it.
            if len == 0 || !owned_log(&active) {
                return Ok(());
            }
            if len.saturating_add(line.len() as u64) >= SESSION_LOG_ROTATE_BYTES {
                rotate_session_log(&directory, &active)?;
                prune_session_history(app_data);
                return create_session_log(&active, &line);
            }
            append_session_line(&active, &line)
        }
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            create_session_log(&active, &line)
        }
        Err(error) => Err(error),
    }
}

/// Create the active log and its owner header. `create_new` proves ownership;
/// if another writer won the race, this record is dropped instead of being
/// appended to a file this call did not create.
fn create_session_log(active: &Path, line: &str) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.create_new(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(active) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
        Err(error) => return Err(error),
    };
    file.write_all(format!("{LOG_HEADER}\n").as_bytes())?;
    file.write_all(line.as_bytes())?;
    file.flush()
}

/// Append to an existing owned log. There is no create here, so a file that
/// disappears is left absent rather than being silently recreated.
fn append_session_line(active: &Path, line: &str) -> std::io::Result<()> {
    let mut file = OpenOptions::new().append(true).open(active)?;
    file.write_all(line.as_bytes())?;
    file.flush()
}

/// Keep at most [`SUPPORT_LOG_HISTORY_KEPT`] inactive manager-owned rotated
/// logs, oldest numeric stamp first.
///
/// Only a regular `session-<digits>.log` file that carries the owner header is
/// a candidate; the active writer, lookalikes, unparseable or overflowing
/// names and non-file entries are never removed. Retention is best-effort: a
/// scan or removal failure is skipped and never blocks a request or startup.
pub(crate) fn prune_session_history(app_data: &Path) {
    let directory = app_data.join("logs");
    let Ok(entries) = fs::read_dir(&directory) else {
        return;
    };
    let mut owned: Vec<(u64, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // `file_type` does not follow a link, so a symlink or directory is
        // never a candidate even when its name matches.
        if !file_type.is_file() {
            continue;
        }
        let Some(stamp) = entry.file_name().to_str().and_then(rotated_stamp) else {
            continue;
        };
        let path = entry.path();
        if owned_log(&path) {
            owned.push((stamp, path));
        }
    }
    if owned.len() <= SUPPORT_LOG_HISTORY_KEPT {
        return;
    }
    // Numeric order, then the name, so equal stamps prune deterministically.
    owned.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
    let excess = owned.len() - SUPPORT_LOG_HISTORY_KEPT;
    for (_, path) in owned.into_iter().take(excess) {
        let _ = fs::remove_file(path);
    }
}

/// The numeric stamp of a rotated log name, or `None` for any other spelling
/// and for a value that does not fit `u64`.
fn rotated_stamp(name: &str) -> Option<u64> {
    let stamp = name.strip_prefix("session-")?.strip_suffix(".log")?;
    if stamp.is_empty() || !stamp.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    stamp.parse().ok()
}

/// Rename the active log to `session-<unix>.log` without replacing an existing
/// owned log. A colliding stamp moves forward deterministically.
fn rotate_session_log(directory: &Path, active: &Path) -> std::io::Result<()> {
    let mut stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    loop {
        let rotated = directory.join(format!("session-{stamp}.log"));
        match fs::symlink_metadata(&rotated) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return fs::rename(active, rotated);
            }
            Ok(_) => stamp = stamp.wrapping_add(1),
            Err(error) => return Err(error),
        }
    }
}

/// Normalize one client destination without following links.
fn normalize_destination(value: &str) -> Result<PathBuf, WireError> {
    if value.is_empty() {
        return Err(WireError::new(Code::InvalidPath));
    }
    let path =
        std::path::absolute(Path::new(value)).map_err(|_| WireError::new(Code::InvalidPath))?;
    if !path.is_absolute()
        || path.file_name().is_none()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(WireError::new(Code::InvalidPath));
    }
    Ok(path)
}

/// Refuse a destination whose parent chain is missing or contains a link.
///
/// Every ancestor must be a real directory as reported by `symlink_metadata`,
/// so no component of the reviewed parent chain is followed.
fn validate_destination_parent(destination: &Path) -> Result<&Path, WireError> {
    let parent = destination
        .parent()
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    for ancestor in parent.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => return Err(WireError::new(Code::InvalidPath)),
            Err(_) => return Err(WireError::new(Code::InvalidPath)),
        }
    }
    Ok(parent)
}

/// Identity of a directory whose chain was just checked without links.
fn observe_parent(parent: &Path) -> Result<RootIdentity, WireError> {
    marduk_platform::effects::directory_identity(parent)
        .map_err(|_| WireError::new(Code::InvalidPath))
}

/// Refuse a destination whose identity changed, disappeared or appeared after
/// the preview.
fn recheck_destination(plan: &ExportPlan) -> Result<(), WireError> {
    let live = fs::symlink_metadata(&plan.destination);
    match plan.existing.as_ref() {
        Some(reviewed) => match live {
            Ok(metadata) if metadata.file_type().is_file() => {
                let current = observe_destination(&plan.destination)
                    .map_err(|_| WireError::new(Code::StalePlan))?;
                if &current == reviewed {
                    Ok(())
                } else {
                    Err(WireError::new(Code::StalePlan))
                }
            }
            _ => Err(WireError::new(Code::StalePlan)),
        },
        None => match live {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Ok(_) => Err(WireError::new(Code::TargetCollision)),
            Err(_) => Err(WireError::new(Code::Io)),
        },
    }
}

/// Observe a reviewed destination the application does not own. Linux reads
/// the file once and reports its identity, length, digest and metadata; other
/// platforms use the checked fingerprint. Any refusal leaves the destination
/// untouched.
fn observe_destination(path: &Path) -> Result<Fingerprint, WireError> {
    #[cfg(target_os = "linux")]
    let observed = marduk_platform::effects::observe_external_file(path);
    #[cfg(not(target_os = "linux"))]
    let observed = marduk_platform::effects::fingerprint_path(path);
    observed.map_err(|_| WireError::new(Code::Io))
}

/// Write reviewed bytes to a fresh app-owned staging file.
fn write_stage(path: &Path, bytes: &[u8]) -> Result<(), WireError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|_| WireError::new(Code::Io))?;
    file.write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(|_| WireError::new(Code::Io))
}

/// Render the final text within both budgets. Redaction can grow a line, so a
/// snapshot that exceeds the payload cap is re-read with a smaller tail.
fn render_snapshot(path: &Path, facts: &SupportFacts) -> (String, SupportLogTail, u64) {
    let mut budget = SUPPORT_LOG_TAIL_BYTES;
    loop {
        let rendered = render_with_budget(path, facts, budget);
        if rendered.0.len() <= SUPPORT_SNAPSHOT_BYTES || budget == 0 {
            return rendered;
        }
        budget = budget.saturating_sub(8 * 1024);
    }
}

fn render_with_budget(
    path: &Path,
    facts: &SupportFacts,
    budget: usize,
) -> (String, SupportLogTail, u64) {
    let mut effective = budget;
    loop {
        let (source, read) = match read_log_tail(path, effective) {
            Ok(Some(read)) => ("session", Some(read)),
            Ok(None) => ("none", None),
            Err(_) => ("none", None),
        };
        let (tail, notice, tail_bytes, omitted, truncated, redactions) = match read {
            Some(read) => {
                let (content, redactions) = redact_log(&read.content);
                let truncated = read.omitted_bytes > 0;
                let notice = if truncated {
                    truncation_notice(read.omitted_bytes)
                } else {
                    String::new()
                };
                (
                    content,
                    notice,
                    read.tail_bytes,
                    read.omitted_bytes,
                    truncated,
                    redactions,
                )
            }
            None => (String::new(), String::new(), 0, 0, false, 0),
        };
        // Redaction and lossy decoding can expand the rendered tail beyond the
        // raw bytes that were read. Shrink the raw read until the notice and
        // the final rendered tail fit the same budget.
        if tail.len().saturating_add(notice.len()) > budget && effective > 0 {
            let overflow = tail.len() + notice.len() - budget;
            let next = effective.saturating_sub(overflow.max(1));
            // A large expansion can exceed the whole read at once; halving
            // keeps a useful suffix instead of collapsing to an empty tail.
            effective = if next == 0 { effective / 2 } else { next };
            continue;
        }
        let log = SupportLogTail {
            source: source.to_owned(),
            tail_bytes,
            omitted_bytes: omitted,
            truncated,
        };
        let text = render_text(facts, &log, &notice, &tail);
        return (text, log, redactions);
    }
}

/// Read the bounded tail of one log. The tail starts at a UTF-8 scalar
/// boundary; a leading split scalar is trimmed, while interior invalid bytes
/// become U+FFFD. The truncation notice is counted inside the tail budget.
fn read_log_tail(path: &Path, budget: usize) -> std::io::Result<Option<LogRead>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() {
        return Ok(None);
    }
    // Only a manager-owned log header makes this file the active session log.
    // A same-named user file is not read into a snapshot.
    if !owned_log(path) {
        return Ok(None);
    }
    let len = metadata.len();
    if len == 0 || budget == 0 {
        return Ok(Some(LogRead {
            content: String::new(),
            tail_bytes: 0,
            omitted_bytes: len,
        }));
    }
    let mut effective = budget;
    for _ in 0..4 {
        let (read, omitted) = read_tail_once(path, len, effective)?;
        if omitted == 0 {
            return Ok(Some(read));
        }
        let next = budget.saturating_sub(truncation_notice(omitted).len());
        if next == effective {
            return Ok(Some(read));
        }
        effective = next;
    }
    let (read, _) = read_tail_once(path, len, effective)?;
    Ok(Some(read))
}

fn read_tail_once(path: &Path, len: u64, budget: usize) -> std::io::Result<(LogRead, u64)> {
    let start = len.saturating_sub(budget as u64);
    let mut file = fs::File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity((len - start) as usize);
    file.take(len - start).read_to_end(&mut bytes)?;
    let mut trim = 0usize;
    while trim < bytes.len() && bytes[trim] & 0xC0 == 0x80 {
        trim += 1;
    }
    let content = String::from_utf8_lossy(&bytes[trim..]).into_owned();
    let tail_bytes = (bytes.len() - trim) as u64;
    let omitted = start + trim as u64;
    Ok((
        LogRead {
            content,
            tail_bytes,
            omitted_bytes: omitted,
        },
        omitted,
    ))
}

fn truncation_notice(omitted: u64) -> String {
    format!("[log truncated: {omitted} bytes omitted]\n")
}

fn render_text(facts: &SupportFacts, log: &SupportLogTail, notice: &str, tail: &str) -> String {
    let mut text = String::new();
    text.push_str("marduk support snapshot v1\n");
    if let Some(app) = &facts.app_version {
        let _ = writeln!(text, "app: {app}");
    }
    if let Some(os) = &facts.os {
        let _ = writeln!(text, "os: {os}");
    }
    if let Some(arch) = &facts.arch {
        let _ = writeln!(text, "arch: {arch}");
    }
    let _ = writeln!(text, "root: {}", facts.root_role);
    let _ = writeln!(text, "installations: {}", facts.installations);
    let _ = writeln!(text, "profiles: {}", facts.profiles);
    let _ = writeln!(text, "mods: {}", facts.mods);
    let _ = writeln!(text, "enabled-mods: {}", facts.enabled_mods);
    let _ = writeln!(
        text,
        "pending: {}",
        if facts.pending_operation {
            "one"
        } else {
            "none"
        }
    );
    let _ = writeln!(text, "unresolved-launches: {}", facts.unresolved_launches);
    let _ = writeln!(text, "log: {}", log.source);
    let _ = writeln!(text, "log-bytes: {}", log.tail_bytes);
    let _ = writeln!(text, "log-omitted: {}", log.omitted_bytes);
    text.push_str("--- log ---\n");
    text.push_str(notice);
    text.push_str(tail);
    text
}

fn owned_log(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut line = String::new();
    let mut reader = std::io::BufReader::new(file).take(128);
    if std::io::BufRead::read_line(&mut reader, &mut line).is_err() {
        return false;
    }
    line.trim_end_matches(['\r', '\n']) == LOG_HEADER
}

/// Redact one bounded log tail. Credentials and URL userinfo are replaced by
/// `[redacted]`; an absolute path token consumes the rest of its line as
/// `<path>`, so no partial user path survives.
fn redact_log(text: &str) -> (String, u64) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0u64;
    for line in text.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, true),
            None => (line, false),
        };
        let (body, userinfo) = redact_userinfo(body);
        let (body, bearer) = redact_bearer(&body);
        let (body, credentials) = redact_credentials(&body);
        let (body, paths) = redact_paths(&body);
        out.push_str(&body);
        if newline {
            out.push('\n');
        }
        count += userinfo + bearer + credentials + paths;
    }
    (out, count)
}

/// `scheme://user:password@host` becomes `scheme://[redacted]@host`.
fn redact_userinfo(line: &str) -> (String, u64) {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    let mut count = 0u64;
    let mut i = 0usize;
    while i + 3 <= bytes.len() {
        if line.is_char_boundary(i) && &bytes[i..i + 3] == b"://" {
            let start = i + 3;
            let mut at = start;
            while at < bytes.len() {
                match bytes[at] {
                    b'@' => break,
                    b'/' | b'?' | b'#' => {
                        at = bytes.len();
                        break;
                    }
                    byte if byte.is_ascii_whitespace() => {
                        at = bytes.len();
                        break;
                    }
                    _ => at += 1,
                }
            }
            if at < bytes.len() && bytes[at] == b'@' && at > start {
                out.push_str(&line[cursor..start]);
                out.push_str("[redacted]");
                cursor = at;
                count += 1;
                i = at + 1;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&line[cursor..]);
    (out, count)
}

/// `Bearer <value>` becomes `Bearer [redacted]`.
fn redact_bearer(line: &str) -> (String, u64) {
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    let mut count = 0u64;
    let mut i = 0usize;
    while i < bytes.len() {
        if !line.is_char_boundary(i) || !boundary_before(line, i) {
            i += 1;
            continue;
        }
        if !lower[i..].starts_with("bearer") {
            i += 1;
            continue;
        }
        let after = i + "bearer".len();
        if after < bytes.len() && !bytes[after].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let mut start = after;
        while start < bytes.len() && bytes[start].is_ascii_whitespace() {
            start += 1;
        }
        if start >= bytes.len() {
            break;
        }
        let mut end = start;
        while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
            end += 1;
        }
        out.push_str(&line[cursor..start]);
        out.push_str("[redacted]");
        cursor = end;
        count += 1;
        i = end;
    }
    out.push_str(&line[cursor..]);
    (out, count)
}

/// `token=value`, `password: value` and the other frozen credential keys are
/// replaced by `[redacted]`.
fn redact_credentials(line: &str) -> (String, u64) {
    const KEYS: [&str; 6] = [
        "api_key", "api-key", "apikey", "password", "secret", "token",
    ];
    let lower = line.to_ascii_lowercase();
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut cursor = 0usize;
    let mut count = 0u64;
    let mut i = 0usize;
    while i < bytes.len() {
        if !line.is_char_boundary(i) || !boundary_before(line, i) {
            i += 1;
            continue;
        }
        let rest = &lower[i..];
        let Some(key) = KEYS.iter().find(|key| rest.starts_with(**key)) else {
            i += 1;
            continue;
        };
        let mut separator = i + key.len();
        while separator < bytes.len() && matches!(bytes[separator], b' ' | b'\t') {
            separator += 1;
        }
        if separator >= bytes.len() || !matches!(bytes[separator], b'=' | b':') {
            i += 1;
            continue;
        }
        let mut start = separator + 1;
        while start < bytes.len() && matches!(bytes[start], b' ' | b'\t') {
            start += 1;
        }
        if start >= bytes.len() {
            break;
        }
        let end = if matches!(bytes[start], b'"' | b'\'') {
            let quote = bytes[start];
            let mut end = start + 1;
            while end < bytes.len() && bytes[end] != quote {
                end += 1;
            }
            if end < bytes.len() { end + 1 } else { end }
        } else {
            let mut end = start;
            while end < bytes.len()
                && !bytes[end].is_ascii_whitespace()
                && !matches!(bytes[end], b',' | b';' | b')' | b']' | b'}')
            {
                end += 1;
            }
            end
        };
        if end == start {
            i = start;
            continue;
        }
        out.push_str(&line[cursor..start]);
        out.push_str("[redacted]");
        cursor = end;
        count += 1;
        i = end;
    }
    out.push_str(&line[cursor..]);
    (out, count)
}

/// An absolute POSIX, drive-letter or UNC path token becomes `<path>`. The
/// replacement runs to the line end so a path containing spaces cannot leave a
/// readable suffix behind.
fn redact_paths(line: &str) -> (String, u64) {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !line.is_char_boundary(i) || !boundary_before(line, i) {
            i += 1;
            continue;
        }
        let rest = &bytes[i..];
        let posix = rest.first() == Some(&b'/')
            && rest.get(1).is_some_and(|byte| !byte.is_ascii_whitespace())
            && line.as_bytes().get(i.wrapping_sub(1)) != Some(&b':');
        let drive = rest.len() >= 3
            && rest[0].is_ascii_alphabetic()
            && rest[1] == b':'
            && matches!(rest[2], b'\\' | b'/');
        let unc = rest.starts_with(b"\\\\");
        if posix || drive || unc {
            let mut out = String::with_capacity(line.len());
            out.push_str(&line[..i]);
            out.push_str("<path>");
            return (out, 1);
        }
        i += 1;
    }
    (line.to_owned(), 0)
}

fn boundary_before(line: &str, index: usize) -> bool {
    line[..index].chars().next_back().map_or(true, |previous| {
        previous.is_whitespace()
            || matches!(
                previous,
                '"' | '\'' | '(' | '[' | '{' | '<' | '=' | ',' | ';' | ':'
            )
    })
}
