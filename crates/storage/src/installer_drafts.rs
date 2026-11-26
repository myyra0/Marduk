//! Storage boundary for [installer drafts and review](../../../docs/contracts/m3-installer-sessions.md).
//!
//! A saved draft is a profile-owned v1 document plus the exact admitted archive
//! bytes beside it. It binds the installation, profile revision, archive digest,
//! parser version, the resolved files seal and the user's stable option IDs, so
//! reopening a changed input or profile is a typed refusal rather than a silent
//! replay. Reviewed plans keep their own ordered children and terminal outcomes;
//! publication goes through the existing import seam one child at a time.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::import::{
    ArchiveError, ImportError, ImportId, ImportTarget, LimitKind, SelectiveMapping,
};
use marduk_core::installer::{
    InstallerError, InstallerFormat, InstallerProfile, InstallerView, OptionId,
};
use marduk_core::targets::{RelativePath, RootRole};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Catalog;

const DRAFTS_DIR: &str = "installer-drafts";
const DOCUMENT_VERSION: u32 = 1;
/// Mirrors the archive-admission ceiling; a draft document never accepts a
/// larger archive than the staging boundary will admit.
const MAX_ARCHIVE_BYTES: u64 = 5 << 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstallerDraftId(u64);

impl InstallerDraftId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DraftRevision(u64);

impl DraftRevision {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstallPlanId(u64);

impl InstallPlanId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerScope {
    pub installation: u64,
    pub profile: ProfileId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerDraftKey {
    pub profile: ProfileId,
    pub id: InstallerDraftId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerPlanKey {
    pub profile: ProfileId,
    pub id: InstallPlanId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerArchive {
    pub format: InstallerFormat,
    pub sha256: [u8; 32],
    pub parser_version: u32,
}

/// Data in the profile-owned v1 draft (see I02.3). Its admitted source is
/// the checked sibling `<id>.archive`, not a pathname returned by an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerDraft {
    pub key: InstallerDraftKey,
    pub installation: u64,
    pub archive: InstallerArchive,
    pub profile_revision: ProfileRevision,
    pub files_seal: [u8; 32],
    pub at: DraftRevision,
    pub choices: BTreeMap<OptionId, bool>,
}

pub enum InstallerPlanSource<'a> {
    Draft {
        key: InstallerDraftKey,
        at: DraftRevision,
    },
    /// Trusted adapter input after admission; no durable draft is needed.
    Admitted {
        scope: InstallerScope,
        expected_revision: ProfileRevision,
        archive_sha256: [u8; 32],
        input: &'a mut dyn Read,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerChild {
    pub target: ImportTarget,
    pub mapping: SelectiveMapping,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerChildren {
    Single(InstallerChild),
    /// Declared independent children, in publication order.
    Independent(Vec<InstallerChild>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedInstallerPlan {
    pub key: InstallerPlanKey,
    pub children: InstallerChildren,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerChildReceipt {
    pub import: ImportId,
    pub member: MemberId,
    pub mod_id: ModId,
    pub revision: ProfileRevision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerChildOutcome {
    Complete(InstallerChildReceipt),
    /// The exact import receipt proves target commit; source work is not confirmed.
    TargetCommittedSourcePending(InstallerChildReceipt),
    Failed {
        import: Option<ImportId>,
        error: ImportError,
    },
    Unstarted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerChildResult {
    pub index: usize,
    pub target: ImportTarget,
    pub outcome: InstallerChildOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftError {
    MissingInput,
    StaleDraft,
    OptionUnavailable(OptionId),
    TargetCollision { first: usize, second: usize },
    Installer(InstallerError),
    Import(ImportError),
}

fn storage() -> DraftError {
    DraftError::Import(ImportError::Storage)
}

fn hex32(value: &str) -> Result<[u8; 32], DraftError> {
    ProfileRevision::parse_hex(value)
        .map(|revision| *revision.as_bytes())
        .ok_or_else(storage)
}

fn hex(bytes: &[u8; 32]) -> String {
    ProfileRevision::from_bytes(*bytes).to_hex()
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct ChoiceRow {
    step: u16,
    group: u16,
    option: u16,
    desired: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct DraftFile {
    version: u32,
    id: u64,
    profile: u64,
    installation: u64,
    format: String,
    sha256: String,
    parser_version: u32,
    profile_revision: String,
    files_seal: String,
    revision: u64,
    choices: Vec<ChoiceRow>,
}

impl DraftFile {
    fn to_draft(&self) -> Result<InstallerDraft, DraftError> {
        let format = match self.format.as_str() {
            "fomod" => InstallerFormat::Fomod,
            "bain" => InstallerFormat::Bain,
            _ => return Err(storage()),
        };
        let mut choices = BTreeMap::new();
        for row in &self.choices {
            choices.insert(
                OptionId {
                    step: row.step,
                    group: row.group,
                    option: row.option,
                },
                row.desired,
            );
        }
        Ok(InstallerDraft {
            key: InstallerDraftKey {
                profile: ProfileId::new(self.profile),
                id: InstallerDraftId::new(self.id),
            },
            installation: self.installation,
            archive: InstallerArchive {
                format,
                sha256: hex32(&self.sha256)?,
                parser_version: self.parser_version,
            },
            profile_revision: ProfileRevision::parse_hex(&self.profile_revision)
                .ok_or_else(storage)?,
            files_seal: hex32(&self.files_seal)?,
            at: DraftRevision::new(self.revision),
            choices,
        })
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct DraftBinding {
    id: u64,
    revision: u64,
}

#[derive(Debug, Serialize, Deserialize)]
struct PlanChildFile {
    index: usize,
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target_member: Option<u64>,
    label: String,
    targets_by_entry: Vec<Vec<String>>,
    status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    import: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    receipt_member: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    receipt_mod: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<PlanError>,
}

#[derive(Debug, Serialize, Deserialize)]
struct PlanFile {
    version: u32,
    id: u64,
    profile: u64,
    installation: u64,
    expected_revision: String,
    archive_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    draft: Option<DraftBinding>,
    #[serde(default)]
    started: bool,
    children: Vec<PlanChildFile>,
}

const UNSTARTED: &str = "unstarted";
const STARTED: &str = "started";
const COMPLETE: &str = "complete";
const PENDING: &str = "pending";
const FAILED: &str = "failed";

/// A structured child/profile refusal, durable across reconnect. It keeps the
/// fields a user or reviewer needs instead of flattening every case to
/// `Storage`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PlanError {
    kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retained_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    second: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    archive: Option<String>,
}

impl PlanError {
    fn unit(kind: &str) -> Self {
        Self {
            kind: kind.to_owned(),
            path: None,
            retained_output: None,
            index: None,
            first: None,
            second: None,
            limit: None,
            archive: None,
        }
    }
}

fn limit_kind(value: LimitKind) -> &'static str {
    match value {
        LimitKind::ArchiveBytes => "archive_bytes",
        LimitKind::DirectoryBytes => "directory_bytes",
        LimitKind::Entries => "entries",
        LimitKind::FileBytes => "file_bytes",
        LimitKind::TotalBytes => "total_bytes",
        LimitKind::DecoderMemory => "decoder_memory",
    }
}

fn parse_limit(value: &str) -> LimitKind {
    match value {
        "directory_bytes" => LimitKind::DirectoryBytes,
        "entries" => LimitKind::Entries,
        "file_bytes" => LimitKind::FileBytes,
        "total_bytes" => LimitKind::TotalBytes,
        "decoder_memory" => LimitKind::DecoderMemory,
        _ => LimitKind::ArchiveBytes,
    }
}

fn archive_error(error: &ArchiveError) -> PlanError {
    let (kind, index, first, second, limit) = match error {
        ArchiveError::InvalidContainer => ("invalid_container", None, None, None, None),
        ArchiveError::UnsupportedContainer => ("unsupported_container", None, None, None, None),
        ArchiveError::DuplicateRawName => ("duplicate_raw_name", None, None, None, None),
        ArchiveError::UnsupportedEntry { index } => {
            ("unsupported_entry", Some(*index), None, None, None)
        }
        ArchiveError::UnsafeName { index } => ("unsafe_name", Some(*index), None, None, None),
        ArchiveError::ConflictingNames { first, second } => {
            ("conflicting_names", None, Some(*first), Some(*second), None)
        }
        ArchiveError::LimitExceeded { kind } => {
            ("limit_exceeded", None, None, None, Some(limit_kind(*kind)))
        }
        ArchiveError::CorruptEntry { index } => ("corrupt_entry", Some(*index), None, None, None),
        ArchiveError::MissingEntry { index } => ("missing_entry", Some(*index), None, None, None),
        ArchiveError::Io => ("io", None, None, None, None),
    };
    PlanError {
        kind: "archive".to_owned(),
        path: None,
        retained_output: None,
        index,
        first,
        second,
        limit: limit.map(str::to_owned),
        archive: Some(kind.to_owned()),
    }
}

fn encode_error(error: &ImportError) -> PlanError {
    let unit = |kind| PlanError::unit(kind);
    match error {
        ImportError::InvalidName => unit("invalid_name"),
        ImportError::StalePlan => unit("stale_plan"),
        ImportError::MemberNotFound => unit("member_not_found"),
        ImportError::Busy => unit("busy"),
        ImportError::UnknownImport => unit("unknown_import"),
        ImportError::ImportNotPrepared => unit("import_not_prepared"),
        ImportError::StageChanged => unit("stage_changed"),
        ImportError::StageUnavailable => unit("stage_unavailable"),
        ImportError::ProfileLocked => unit("profile_locked"),
        ImportError::ProfileInUse => unit("profile_in_use"),
        ImportError::UnsupportedTarget => unit("unsupported_target"),
        ImportError::InvalidRequest => unit("invalid_request"),
        ImportError::UnknownProfile => unit("unknown_profile"),
        ImportError::TargetUnavailable => unit("target_unavailable"),
        ImportError::InvalidPath => unit("invalid_path"),
        ImportError::UnsupportedInstaller => unit("unsupported_installer"),
        ImportError::Io => unit("io"),
        ImportError::Storage => unit("storage"),
        ImportError::UnsupportedCatalog => unit("unsupported_catalog"),
        ImportError::InvalidProfileFile { path } => PlanError {
            path: Some(path.clone()),
            ..unit("invalid_profile_file")
        },
        ImportError::ProfileUncertain {
            path,
            retained_output,
        } => PlanError {
            path: Some(path.clone()),
            retained_output: Some(retained_output.clone()),
            ..unit("profile_uncertain")
        },
        ImportError::Archive(error) => archive_error(error),
    }
}

fn decode_error(error: Option<PlanError>) -> ImportError {
    let Some(error) = error else {
        return ImportError::Storage;
    };
    match error.kind.as_str() {
        "invalid_name" => ImportError::InvalidName,
        "member_not_found" => ImportError::MemberNotFound,
        "busy" => ImportError::Busy,
        "unknown_import" => ImportError::UnknownImport,
        "import_not_prepared" => ImportError::ImportNotPrepared,
        "stage_changed" => ImportError::StageChanged,
        "stage_unavailable" => ImportError::StageUnavailable,
        "profile_locked" => ImportError::ProfileLocked,
        "profile_in_use" => ImportError::ProfileInUse,
        "unsupported_target" => ImportError::UnsupportedTarget,
        "invalid_request" => ImportError::InvalidRequest,
        "unknown_profile" => ImportError::UnknownProfile,
        "target_unavailable" => ImportError::TargetUnavailable,
        "invalid_path" => ImportError::InvalidPath,
        "unsupported_installer" => ImportError::UnsupportedInstaller,
        "io" => ImportError::Io,
        "unsupported_catalog" => ImportError::UnsupportedCatalog,
        "invalid_profile_file" => ImportError::InvalidProfileFile {
            path: error.path.unwrap_or_default(),
        },
        "profile_uncertain" => ImportError::ProfileUncertain {
            path: error.path.unwrap_or_default(),
            retained_output: error.retained_output.unwrap_or_default(),
        },
        "archive" => {
            let index = error.index.unwrap_or(0);
            let first = error.first.unwrap_or(0);
            let second = error.second.unwrap_or(0);
            let archive = match error.archive.as_deref() {
                Some("unsupported_container") => ArchiveError::UnsupportedContainer,
                Some("duplicate_raw_name") => ArchiveError::DuplicateRawName,
                Some("unsupported_entry") => ArchiveError::UnsupportedEntry { index },
                Some("unsafe_name") => ArchiveError::UnsafeName { index },
                Some("conflicting_names") => ArchiveError::ConflictingNames { first, second },
                Some("limit_exceeded") => ArchiveError::LimitExceeded {
                    kind: parse_limit(error.limit.as_deref().unwrap_or("")),
                },
                Some("corrupt_entry") => ArchiveError::CorruptEntry { index },
                Some("missing_entry") => ArchiveError::MissingEntry { index },
                Some("io") => ArchiveError::Io,
                _ => ArchiveError::InvalidContainer,
            };
            ImportError::Archive(archive)
        }
        _ => ImportError::Storage,
    }
}

fn child_target(row: &PlanChildFile) -> Result<ImportTarget, DraftError> {
    match row.kind.as_str() {
        "append" => Ok(ImportTarget::Append {
            display_name: row.display_name.clone().ok_or_else(storage)?,
        }),
        "replace" => Ok(ImportTarget::Replace {
            member: MemberId::new(row.target_member.ok_or_else(storage)?),
        }),
        _ => Err(storage()),
    }
}

fn child_mapping(row: &PlanChildFile) -> Result<SelectiveMapping, DraftError> {
    let mut targets_by_entry = Vec::with_capacity(row.targets_by_entry.len());
    for group in &row.targets_by_entry {
        let mut targets = Vec::with_capacity(group.len());
        for target in group {
            targets.push(RelativePath::parse(target).map_err(|_| storage())?);
        }
        targets_by_entry.push(targets);
    }
    Ok(SelectiveMapping {
        label: row.label.clone(),
        targets_by_entry,
    })
}

fn receipt(row: &PlanChildFile) -> Result<InstallerChildReceipt, DraftError> {
    Ok(InstallerChildReceipt {
        import: ImportId::try_from_u64(row.import.ok_or_else(storage)?)
            .map_err(DraftError::Import)?,
        member: MemberId::new(row.receipt_member.ok_or_else(storage)?),
        mod_id: ModId::new(row.receipt_mod.ok_or_else(storage)?),
        revision: ProfileRevision::parse_hex(row.revision.as_deref().ok_or_else(storage)?)
            .ok_or_else(storage)?,
    })
}

fn set_receipt(row: &mut PlanChildFile, status: &str, receipt: InstallerChildReceipt) {
    row.status = status.to_owned();
    row.import = Some(receipt.import.get());
    row.receipt_member = Some(receipt.member.get());
    row.receipt_mod = Some(receipt.mod_id.get());
    row.revision = Some(receipt.revision.to_hex());
    row.error = None;
}

/// Reconcile the single child that was recorded as started before its outcome
/// was written. A committed receipt is reported with its exact import ID; a
/// missing receipt is `ImportNotPrepared`, and later children are never
/// started by this path.
fn reconcile_started(
    mut document: PlanFile,
    directory: &Path,
    handle: &File,
    catalog: &Catalog,
) -> Result<PlanFile, DraftError> {
    let Some(position) = document
        .children
        .iter()
        .position(|child| child.status == STARTED)
    else {
        return Ok(document);
    };
    let target = child_target(&document.children[position])?;
    let import = ImportId::try_from_u64(
        document.children[position]
            .import
            .ok_or(DraftError::Import(ImportError::ImportNotPrepared))?,
    )
    .map_err(DraftError::Import)?;
    if let Some(receipt) = catalog.published_receipt(import)? {
        set_receipt(&mut document.children[position], COMPLETE, receipt);
        let rendered = render_document(&document)?;
        write_document(
            directory,
            handle,
            &plan_name(document.id),
            rendered.as_bytes(),
        )?;
        return Ok(document);
    }
    if catalog.import_state(import)?.as_deref() == Some("committed") {
        if let Some(receipt) = catalog.partial_receipt(import, &target)? {
            set_receipt(&mut document.children[position], PENDING, receipt);
            let rendered = render_document(&document)?;
            write_document(
                directory,
                handle,
                &plan_name(document.id),
                rendered.as_bytes(),
            )?;
            return Ok(document);
        }
    }
    Err(DraftError::Import(ImportError::ImportNotPrepared))
}

fn plan_rows(doc: &PlanFile) -> Result<Vec<InstallerChildResult>, DraftError> {
    let mut rows = Vec::with_capacity(doc.children.len());
    for row in &doc.children {
        let outcome = match row.status.as_str() {
            COMPLETE => InstallerChildOutcome::Complete(receipt(row)?),
            PENDING => InstallerChildOutcome::TargetCommittedSourcePending(receipt(row)?),
            FAILED => {
                let import = match row.import {
                    Some(id) => Some(ImportId::try_from_u64(id).map_err(DraftError::Import)?),
                    None => None,
                };
                InstallerChildOutcome::Failed {
                    import,
                    error: decode_error(row.error.clone()),
                }
            }
            UNSTARTED => InstallerChildOutcome::Unstarted,
            STARTED => {
                return Err(DraftError::Import(ImportError::ImportNotPrepared));
            }
            _ => return Err(storage()),
        };
        rows.push(InstallerChildResult {
            index: row.index,
            target: child_target(row)?,
            outcome,
        });
    }
    Ok(rows)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum TargetKey {
    Append(String),
    Replace(MemberId),
}

fn target_key(target: &ImportTarget) -> TargetKey {
    match target {
        ImportTarget::Append { display_name } => TargetKey::Append(display_name.clone()),
        ImportTarget::Replace { member } => TargetKey::Replace(*member),
    }
}

fn plan_child(index: usize, child: &InstallerChild) -> PlanChildFile {
    let (kind, display_name, target_member) = match &child.target {
        ImportTarget::Append { display_name } => ("append", Some(display_name.clone()), None),
        ImportTarget::Replace { member } => ("replace", None, Some(member.get())),
    };
    PlanChildFile {
        index,
        kind: kind.to_owned(),
        display_name,
        target_member,
        label: child.mapping.label.clone(),
        targets_by_entry: child
            .mapping
            .targets_by_entry
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|target| target.as_str().to_owned())
                    .collect()
            })
            .collect(),
        status: UNSTARTED.to_owned(),
        import: None,
        receipt_member: None,
        receipt_mod: None,
        revision: None,
        error: None,
    }
}

/// Open the profile's draft directory, optionally creating it.
fn open_drafts(profile_path: &Path, create: bool) -> Result<Option<(PathBuf, File)>, DraftError> {
    let handle = marduk_platform::open_private_directory(profile_path).map_err(|_| storage())?;
    let child = if create {
        marduk_platform::open_private_child_directory(&handle, DRAFTS_DIR)
    } else {
        marduk_platform::open_private_child_directory_existing(&handle, DRAFTS_DIR)
    };
    match child {
        Ok(child) => {
            let path =
                marduk_platform::private_child_path(&handle, DRAFTS_DIR).map_err(|_| storage())?;
            Ok(Some((path, child)))
        }
        Err(_) if !create => Ok(None),
        Err(_) => Err(storage()),
    }
}

fn read_document<T: for<'de> Deserialize<'de>>(
    directory: &Path,
    name: &str,
) -> Result<T, DraftError> {
    let bytes = crate::profile_files::read_checked(&directory.join(name))
        .map_err(|_| DraftError::MissingInput)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| storage())?;
    toml::from_str(text).map_err(|_| storage())
}

fn render_document<T: Serialize>(document: &T) -> Result<String, DraftError> {
    toml::to_string(document).map_err(|_| storage())
}

/// Create a fresh document name or replace an existing one through the checked
/// sibling exchange, retaining the prior bytes until the reread confirms.
fn write_document(
    directory: &Path,
    handle: &File,
    name: &str,
    bytes: &[u8],
) -> Result<(), DraftError> {
    let path = directory.join(name);
    if std::fs::symlink_metadata(&path).is_err() {
        crate::profile_files::write_checked_sibling(&path, bytes).map_err(|_| storage())?;
        marduk_platform::effects::sync_bound_directory(handle, directory).map_err(|_| storage())?;
        return Ok(());
    }
    let nonce = crate::profile_files::nonce();
    let temp = format!(".{name}.{nonce}.tmp");
    let retain = format!(".{name}.{nonce}.old");
    crate::profile_files::write_checked_sibling(&directory.join(&temp), bytes)
        .map_err(|_| storage())?;
    let published =
        match marduk_platform::effects::publish_document(handle, directory, name, &temp, &retain) {
            Ok((outcome, retained)) => (outcome, retained.to_owned()),
            Err(_) => {
                let _ = std::fs::remove_file(directory.join(&temp));
                return Err(storage());
            }
        };
    let confirmed = crate::profile_files::read_checked(&path)
        .map(|published| published == bytes)
        .unwrap_or(false);
    if published.0 == marduk_platform::effects::DocumentPublish::Published && confirmed {
        let _ = marduk_platform::effects::discard_document_retain(handle, directory, &published.1);
        Ok(())
    } else {
        Err(storage())
    }
}

fn limit_error() -> DraftError {
    DraftError::Import(ImportError::Archive(ArchiveError::LimitExceeded {
        kind: LimitKind::ArchiveBytes,
    }))
}

/// Hash a stream without retaining its bytes, refusing past the archive cap.
fn hash_stream(reader: &mut dyn Read) -> Result<[u8; 32], DraftError> {
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|_| DraftError::Import(ImportError::Archive(ArchiveError::Io)))?;
        if read == 0 {
            break;
        }
        total = total.checked_add(read as u64).ok_or_else(limit_error)?;
        if total > MAX_ARCHIVE_BYTES {
            return Err(limit_error());
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().into())
}

/// Copy one admitted archive into its checked sibling while hashing it, so a
/// draft never holds the whole archive in memory.
fn write_archive_stream(
    reader: &mut dyn Read,
    directory: &Path,
    handle: &File,
    name: &str,
) -> Result<[u8; 32], DraftError> {
    let path = directory.join(name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|_| storage())?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(_) => {
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(DraftError::Import(ImportError::Archive(ArchiveError::Io)));
            }
        };
        if read == 0 {
            break;
        }
        total = match total.checked_add(read as u64) {
            Some(total) if total <= MAX_ARCHIVE_BYTES => total,
            _ => {
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(limit_error());
            }
        };
        hasher.update(&buffer[..read]);
        if file.write_all(&buffer[..read]).is_err() {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(storage());
        }
    }
    if file.sync_all().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(storage());
    }
    drop(file);
    marduk_platform::effects::sync_bound_directory(handle, directory).map_err(|_| storage())?;
    Ok(hasher.finalize().into())
}

/// Open a private archive and prove its digest before any consumer reads it.
/// The returned handle is positioned at the start.
fn open_verified_archive(path: &Path, expected: [u8; 32]) -> Result<File, DraftError> {
    let mut file = marduk_platform::open_private_file(path)
        .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
    if hash_stream(&mut file)? != expected {
        return Err(DraftError::Import(ImportError::StageChanged));
    }
    file.seek(SeekFrom::Start(0))
        .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
    Ok(file)
}

/// Stream an archive into a new checked sibling, removing it if the declared
/// digest does not match.
fn store_archive(
    reader: &mut dyn Read,
    directory: &Path,
    handle: &File,
    name: &str,
    expected: [u8; 32],
) -> Result<(), DraftError> {
    let actual = write_archive_stream(reader, directory, handle, name)?;
    if actual != expected {
        let _ = std::fs::remove_file(directory.join(name));
        return Err(DraftError::Import(ImportError::StageChanged));
    }
    Ok(())
}

fn draft_name(id: u64) -> String {
    format!("{id}.toml")
}

fn draft_archive_name(id: u64) -> String {
    format!("{id}.archive")
}

fn plan_name(id: u64) -> String {
    format!("{id}.plan.toml")
}

fn plan_archive_name(id: u64) -> String {
    format!("{id}.plan.archive")
}

fn read_draft_file(directory: &Path, id: u64) -> Result<DraftFile, DraftError> {
    let file: DraftFile = read_document(directory, &draft_name(id))?;
    if file.version != DOCUMENT_VERSION || file.id != id {
        return Err(DraftError::MissingInput);
    }
    Ok(file)
}

fn read_plan_file(directory: &Path, id: u64) -> Result<PlanFile, DraftError> {
    let file: PlanFile = read_document(directory, &plan_name(id))?;
    if file.version != DOCUMENT_VERSION || file.id != id {
        return Err(storage());
    }
    Ok(file)
}

/// A draft is in flight while a plan that binds it records a started child
/// whose outcome has not been terminally written.
fn draft_in_flight(directory: &Path, profile: u64, id: u64) -> Result<bool, DraftError> {
    let entries = std::fs::read_dir(directory).map_err(|_| storage())?;
    for entry in entries {
        let entry = entry.map_err(|_| storage())?;
        let name = match entry.file_name().into_string() {
            Ok(name) => name,
            Err(_) => continue,
        };
        if !name.ends_with(".plan.toml") {
            continue;
        }
        let bytes = std::fs::read(entry.path()).map_err(|_| storage())?;
        let Ok(plan) =
            toml::from_str::<PlanFile>(std::str::from_utf8(&bytes).map_err(|_| storage())?)
        else {
            continue;
        };
        if plan.profile != profile || plan.draft.as_ref().map(|draft| draft.id) != Some(id) {
            continue;
        }
        if plan.children.iter().any(|child| child.status == STARTED) {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Catalog {
    /// Save admitted XML FOMOD choices; other formats refuse with
    /// `Import(ImportError::UnsupportedInstaller)`.
    pub fn save_installer_draft(
        &mut self,
        scope: InstallerScope,
        expected_revision: ProfileRevision,
        archive: InstallerArchive,
        choices: BTreeMap<OptionId, bool>,
        mut input: impl Read,
    ) -> Result<InstallerDraft, DraftError> {
        if archive.format != InstallerFormat::Fomod {
            return Err(DraftError::Import(ImportError::UnsupportedInstaller));
        }
        let _guard = self.lock().map_err(DraftError::Import)?;
        let installation = self
            .profile_installation_id(scope.profile.get())
            .map_err(DraftError::Import)?;
        if installation != scope.installation {
            return Err(DraftError::Import(ImportError::InvalidRequest));
        }
        if self
            .profile_token(scope.profile)
            .map_err(DraftError::Import)?
            != expected_revision
        {
            return Err(DraftError::Import(ImportError::StalePlan));
        }
        let files_seal = self.files_seal(scope.profile)?;
        let profile_path = self
            .profile_path_for(scope.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) = open_drafts(&profile_path, true)?.ok_or_else(storage)?;
        let id = self
            .allocate_installer_identity()
            .map_err(DraftError::Import)?;
        store_archive(
            &mut input,
            &directory,
            &handle,
            &draft_archive_name(id),
            archive.sha256,
        )?;
        let document = DraftFile {
            version: DOCUMENT_VERSION,
            id,
            profile: scope.profile.get(),
            installation,
            format: "fomod".to_owned(),
            sha256: hex(&archive.sha256),
            parser_version: archive.parser_version,
            profile_revision: expected_revision.to_hex(),
            files_seal: hex(&files_seal),
            revision: 1,
            choices: choices
                .iter()
                .map(|(option, desired)| ChoiceRow {
                    step: option.step,
                    group: option.group,
                    option: option.option,
                    desired: *desired,
                })
                .collect(),
        };
        let rendered = render_document(&document)?;
        write_document(&directory, &handle, &draft_name(id), rendered.as_bytes())?;
        document.to_draft()
    }

    pub fn get_installer_draft(
        &mut self,
        key: InstallerDraftKey,
    ) -> Result<InstallerDraft, DraftError> {
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, _handle) =
            open_drafts(&profile_path, false)?.ok_or(DraftError::MissingInput)?;
        let file = read_draft_file(&directory, key.id.get())?;
        if file.profile != key.profile.get() {
            return Err(storage());
        }
        file.to_draft()
    }

    /// Evaluate the verified private bytes. A successful reopen issues a new
    /// revision. The replacement reader is used only if the original is absent.
    pub fn resume_installer_draft(
        &mut self,
        key: InstallerDraftKey,
        parser_version: u32,
        mut replacement: Option<&mut dyn Read>,
        evaluate: impl FnOnce(
            &mut File,
            &InstallerProfile,
            &BTreeMap<OptionId, bool>,
        ) -> Result<InstallerView, DraftError>,
    ) -> Result<(InstallerDraft, InstallerView), DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) =
            open_drafts(&profile_path, false)?.ok_or(DraftError::MissingInput)?;
        let mut file = read_draft_file(&directory, key.id.get())?;
        if file.profile != key.profile.get() {
            return Err(storage());
        }
        if file.parser_version != parser_version {
            return Err(DraftError::StaleDraft);
        }
        let saved_revision =
            ProfileRevision::parse_hex(&file.profile_revision).ok_or_else(storage)?;
        if self
            .profile_token(key.profile)
            .map_err(DraftError::Import)?
            != saved_revision
        {
            return Err(DraftError::StaleDraft);
        }
        let (installer_profile, files_seal) = self.installer_inputs(key.profile)?;
        if files_seal != hex32(&file.files_seal)? {
            return Err(DraftError::StaleDraft);
        }
        let archive_name = draft_archive_name(key.id.get());
        let archive_path = directory.join(&archive_name);
        let expected = hex32(&file.sha256)?;
        if std::fs::symlink_metadata(&archive_path).is_err() {
            let Some(reader) = replacement.as_mut() else {
                return Err(DraftError::MissingInput);
            };
            store_archive(reader, &directory, &handle, &archive_name, expected)?;
        }

        let choices: BTreeMap<OptionId, bool> = file
            .choices
            .iter()
            .map(|row| {
                (
                    OptionId {
                        step: row.step,
                        group: row.group,
                        option: row.option,
                    },
                    row.desired,
                )
            })
            .collect();
        let mut archive = open_verified_archive(&archive_path, expected)?;
        let view = evaluate(&mut archive, &installer_profile, &choices)?;

        file.revision = file.revision.checked_add(1).ok_or_else(storage)?;
        let rendered = render_document(&file)?;
        write_document(
            &directory,
            &handle,
            &draft_name(key.id.get()),
            rendered.as_bytes(),
        )?;
        Ok((file.to_draft()?, view))
    }

    pub fn update_installer_draft(
        &mut self,
        key: InstallerDraftKey,
        at: DraftRevision,
        option: OptionId,
        desired: bool,
        parser_version: u32,
        evaluate: impl Fn(
            &mut File,
            &InstallerProfile,
            &BTreeMap<OptionId, bool>,
        ) -> Result<InstallerView, DraftError>,
    ) -> Result<(InstallerDraft, InstallerView), DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) =
            open_drafts(&profile_path, false)?.ok_or(DraftError::MissingInput)?;
        let mut file = read_draft_file(&directory, key.id.get())?;
        if file.profile != key.profile.get() {
            return Err(storage());
        }
        if file.revision != at.get() || file.parser_version != parser_version {
            return Err(DraftError::StaleDraft);
        }
        let saved_revision =
            ProfileRevision::parse_hex(&file.profile_revision).ok_or_else(storage)?;
        if self
            .profile_token(key.profile)
            .map_err(DraftError::Import)?
            != saved_revision
        {
            return Err(DraftError::StaleDraft);
        }
        let (installer_profile, files_seal) = self.installer_inputs(key.profile)?;
        if files_seal != hex32(&file.files_seal)? {
            return Err(DraftError::StaleDraft);
        }
        let archive_path = directory.join(draft_archive_name(key.id.get()));
        let expected = hex32(&file.sha256)?;
        let mut archive = open_verified_archive(&archive_path, expected)?;
        let mut choices: BTreeMap<OptionId, bool> = file
            .choices
            .iter()
            .map(|row| {
                (
                    OptionId {
                        step: row.step,
                        group: row.group,
                        option: row.option,
                    },
                    row.desired,
                )
            })
            .collect();
        let current = evaluate(&mut archive, &installer_profile, &choices)?;
        if !current.visible.contains(&option) {
            return Err(DraftError::OptionUnavailable(option));
        }
        choices.insert(option, desired);
        archive
            .seek(SeekFrom::Start(0))
            .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
        let view = evaluate(&mut archive, &installer_profile, &choices)?;
        file.choices = choices
            .iter()
            .map(|(option, desired)| ChoiceRow {
                step: option.step,
                group: option.group,
                option: option.option,
                desired: *desired,
            })
            .collect();
        file.revision = file.revision.checked_add(1).ok_or_else(storage)?;
        let rendered = render_document(&file)?;
        write_document(
            &directory,
            &handle,
            &draft_name(key.id.get()),
            rendered.as_bytes(),
        )?;
        Ok((file.to_draft()?, view))
    }

    /// Remove one saved draft document after checking its exact revision and
    /// that no publication is in flight. The admitted archive and sibling
    /// drafts stay; plan receipts are never touched.
    pub fn close_installer_draft(
        &mut self,
        key: InstallerDraftKey,
        at: DraftRevision,
    ) -> Result<(), DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) =
            open_drafts(&profile_path, false)?.ok_or(DraftError::MissingInput)?;
        let file = read_draft_file(&directory, key.id.get())?;
        if file.profile != key.profile.get() {
            return Err(storage());
        }
        if file.revision != at.get() {
            return Err(DraftError::StaleDraft);
        }
        if draft_in_flight(&directory, key.profile.get(), key.id.get())? {
            return Err(DraftError::Import(ImportError::Busy));
        }
        std::fs::remove_file(directory.join(draft_name(key.id.get()))).map_err(|_| storage())?;
        marduk_platform::effects::sync_bound_directory(&handle, &directory)
            .map_err(|_| storage())?;
        Ok(())
    }

    /// Mappings come from trusted installer evaluation, not wire input.
    pub fn preview_installer_plan(
        &mut self,
        source: InstallerPlanSource<'_>,
        children: InstallerChildren,
    ) -> Result<ReviewedInstallerPlan, DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let list = match &children {
            InstallerChildren::Single(child) => vec![child.clone()],
            InstallerChildren::Independent(children) => children.clone(),
        };
        if list.is_empty() {
            return Err(DraftError::Import(ImportError::InvalidRequest));
        }
        let mut seen: BTreeMap<TargetKey, usize> = BTreeMap::new();
        for (index, child) in list.iter().enumerate() {
            if let Some(first) = seen.insert(target_key(&child.target), index) {
                return Err(DraftError::TargetCollision {
                    first,
                    second: index,
                });
            }
        }

        enum ArchiveSource<'a> {
            Draft(PathBuf),
            Admitted(&'a mut dyn Read),
        }

        let (profile, installation, expected_revision, archive_sha256, draft_binding, source) =
            match source {
                InstallerPlanSource::Draft { key, at } => {
                    let profile_path = self
                        .profile_path_for(key.profile.get())
                        .map_err(DraftError::Import)?;
                    let (directory, _handle) =
                        open_drafts(&profile_path, false)?.ok_or(DraftError::MissingInput)?;
                    let file = read_draft_file(&directory, key.id.get())?;
                    if file.profile != key.profile.get() {
                        return Err(storage());
                    }
                    if file.revision != at.get() {
                        return Err(DraftError::StaleDraft);
                    }
                    let saved_revision =
                        ProfileRevision::parse_hex(&file.profile_revision).ok_or_else(storage)?;
                    let current = self
                        .profile_token(key.profile)
                        .map_err(DraftError::Import)?;
                    if current != saved_revision {
                        return Err(DraftError::StaleDraft);
                    }
                    let (_, files_seal) = self.installer_inputs(key.profile)?;
                    if files_seal != hex32(&file.files_seal)? {
                        return Err(DraftError::StaleDraft);
                    }
                    (
                        key.profile,
                        file.installation,
                        current,
                        hex32(&file.sha256)?,
                        Some(DraftBinding {
                            id: key.id.get(),
                            revision: at.get(),
                        }),
                        ArchiveSource::Draft(directory.join(draft_archive_name(key.id.get()))),
                    )
                }
                InstallerPlanSource::Admitted {
                    scope,
                    expected_revision,
                    archive_sha256,
                    input,
                } => {
                    let installation = self
                        .profile_installation_id(scope.profile.get())
                        .map_err(DraftError::Import)?;
                    if installation != scope.installation {
                        return Err(DraftError::Import(ImportError::InvalidRequest));
                    }
                    if self
                        .profile_token(scope.profile)
                        .map_err(DraftError::Import)?
                        != expected_revision
                    {
                        return Err(DraftError::Import(ImportError::StalePlan));
                    }
                    (
                        scope.profile,
                        installation,
                        expected_revision,
                        archive_sha256,
                        None,
                        ArchiveSource::Admitted(input),
                    )
                }
            };

        let profile_path = self
            .profile_path_for(profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) = open_drafts(&profile_path, true)?.ok_or_else(storage)?;
        let id = self
            .allocate_installer_identity()
            .map_err(DraftError::Import)?;
        match source {
            ArchiveSource::Draft(path) => {
                let mut archive = marduk_platform::open_private_file(&path)
                    .map_err(|_| DraftError::MissingInput)?;
                store_archive(
                    &mut archive,
                    &directory,
                    &handle,
                    &plan_archive_name(id),
                    archive_sha256,
                )?;
            }
            ArchiveSource::Admitted(input) => {
                store_archive(
                    input,
                    &directory,
                    &handle,
                    &plan_archive_name(id),
                    archive_sha256,
                )?;
            }
        }
        let document = PlanFile {
            version: DOCUMENT_VERSION,
            id,
            profile: profile.get(),
            installation,
            expected_revision: expected_revision.to_hex(),
            archive_sha256: hex(&archive_sha256),
            draft: draft_binding,
            started: false,
            children: list
                .iter()
                .enumerate()
                .map(|(index, child)| plan_child(index, child))
                .collect(),
        };
        let rendered = render_document(&document)?;
        write_document(&directory, &handle, &plan_name(id), rendered.as_bytes())?;
        Ok(ReviewedInstallerPlan {
            key: InstallerPlanKey {
                profile,
                id: InstallPlanId::new(id),
            },
            children,
        })
    }

    pub fn apply_installer_plan(
        &mut self,
        key: InstallerPlanKey,
    ) -> Result<Vec<InstallerChildResult>, DraftError> {
        self.proof_apply_installer_plan(key, |_| Ok(()))
    }

    /// Proof seam after an import commits and before its plan outcome is written.
    #[doc(hidden)]
    pub fn proof_apply_installer_plan(
        &mut self,
        key: InstallerPlanKey,
        after_commit: impl FnMut(ImportId) -> Result<(), ImportError>,
    ) -> Result<Vec<InstallerChildResult>, DraftError> {
        self.proof_apply_installer_plan_at_boundaries(key, |_| {}, after_commit)
    }

    /// Also observe the gaps after claim and after writing a prior child outcome.
    #[doc(hidden)]
    pub fn proof_apply_installer_plan_at_boundaries(
        &mut self,
        key: InstallerPlanKey,
        mut before_child: impl FnMut(usize),
        mut after_commit: impl FnMut(ImportId) -> Result<(), ImportError>,
    ) -> Result<Vec<InstallerChildResult>, DraftError> {
        let mut document = {
            let _guard = self.lock().map_err(DraftError::Import)?;
            let profile_path = self
                .profile_path_for(key.profile.get())
                .map_err(DraftError::Import)?;
            let (directory, handle) = open_drafts(&profile_path, false)?.ok_or_else(storage)?;
            let mut document = read_plan_file(&directory, key.id.get())?;
            if document.profile != key.profile.get() {
                return Err(storage());
            }
            if document.started {
                let reconciled = reconcile_started(document, &directory, &handle, self)?;
                return plan_rows(&reconciled);
            }
            if let Some(binding) = &document.draft {
                let draft = read_draft_file(&directory, binding.id)?;
                if draft.profile != document.profile || draft.revision != binding.revision {
                    return Err(DraftError::StaleDraft);
                }
                if hex32(&document.archive_sha256)? != hex32(&draft.sha256)? {
                    return Err(DraftError::StaleDraft);
                }
                let (_, files_seal) = self.installer_inputs(key.profile)?;
                if files_seal != hex32(&draft.files_seal)? {
                    return Err(DraftError::StaleDraft);
                }
            }
            let expected =
                ProfileRevision::parse_hex(&document.expected_revision).ok_or_else(storage)?;
            if self
                .profile_token(key.profile)
                .map_err(DraftError::Import)?
                != expected
            {
                return Err(DraftError::Import(ImportError::StalePlan));
            }
            document.started = true;
            let rendered = render_document(&document)?;
            write_document(
                &directory,
                &handle,
                &plan_name(key.id.get()),
                rendered.as_bytes(),
            )?;
            document
        };

        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, _handle) = open_drafts(&profile_path, false)?.ok_or_else(storage)?;
        let archive_sha256 = hex32(&document.archive_sha256)?;
        let mut archive = open_verified_archive(
            &directory.join(plan_archive_name(key.id.get())),
            archive_sha256,
        )?;
        let mut expected =
            ProfileRevision::parse_hex(&document.expected_revision).ok_or_else(storage)?;

        for position in 0..document.children.len() {
            before_child(position);
            let target = child_target(&document.children[position])?;
            let mapping = child_mapping(&document.children[position])?;
            let plan = marduk_core::import::BeginImport {
                profile: key.profile,
                expected_revision: expected,
                target: target.clone(),
            };
            archive
                .seek(SeekFrom::Start(0))
                .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
            let prepared =
                match self.prepare_import_selected(&mut archive, plan, archive_sha256, |_| {
                    Ok(mapping.clone())
                }) {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        let row = &mut document.children[position];
                        row.status = FAILED.to_owned();
                        row.import = None;
                        row.error = Some(encode_error(&error));
                        self.persist_plan(key, &document)?;
                        break;
                    }
                };
            {
                let row = &mut document.children[position];
                row.status = STARTED.to_owned();
                row.import = Some(prepared.id.get());
            }
            self.persist_plan(key, &document)?;

            let committed = match self.publish_import(prepared.id) {
                Ok(snapshot) => {
                    after_commit(prepared.id).map_err(DraftError::Import)?;
                    Some(snapshot)
                }
                Err(error) => {
                    if self.published_receipt(prepared.id)?.is_none() {
                        if self.import_state(prepared.id)?.as_deref() == Some("committed") {
                            if let Some(receipt) = self.partial_receipt(prepared.id, &target)? {
                                set_receipt(&mut document.children[position], PENDING, receipt);
                                self.persist_plan(key, &document)?;
                                break;
                            }
                        }
                        let row = &mut document.children[position];
                        row.status = FAILED.to_owned();
                        row.import = Some(prepared.id.get());
                        row.error = Some(encode_error(&error));
                        self.persist_plan(key, &document)?;
                        break;
                    }
                    None
                }
            };
            let receipt = match self.published_receipt(prepared.id)? {
                Some(receipt) => receipt,
                None => {
                    if let Some(receipt) = self.partial_receipt(prepared.id, &target)? {
                        set_receipt(&mut document.children[position], PENDING, receipt);
                        self.persist_plan(key, &document)?;
                        break;
                    }
                    let row = &mut document.children[position];
                    row.status = FAILED.to_owned();
                    row.import = Some(prepared.id.get());
                    row.error = Some(encode_error(&ImportError::Storage));
                    self.persist_plan(key, &document)?;
                    break;
                }
            };
            if let Some(snapshot) = committed {
                debug_assert_eq!(receipt.revision, snapshot.revision);
            }
            set_receipt(&mut document.children[position], COMPLETE, receipt);
            expected = receipt.revision;
            self.persist_plan(key, &document)?;
        }
        plan_rows(&document)
    }

    /// Read/reconcile by plan ID without claiming a new publication. An
    /// unconfirmed import intent with no exact receipt is `ImportNotPrepared`.
    pub fn installer_plan_outcome(
        &mut self,
        key: InstallerPlanKey,
    ) -> Result<Option<Vec<InstallerChildResult>>, DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) = open_drafts(&profile_path, false)?.ok_or_else(storage)?;
        let document = read_plan_file(&directory, key.id.get())?;
        if document.profile != key.profile.get() {
            return Err(storage());
        }
        if !document.started {
            return Ok(None);
        }
        let document = reconcile_started(document, &directory, &handle, self)?;
        plan_rows(&document).map(Some)
    }

    fn persist_plan(
        &mut self,
        key: InstallerPlanKey,
        document: &PlanFile,
    ) -> Result<(), DraftError> {
        let _guard = self.lock().map_err(DraftError::Import)?;
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) = open_drafts(&profile_path, false)?.ok_or_else(storage)?;
        let rendered = render_document(document)?;
        write_document(
            &directory,
            &handle,
            &plan_name(key.id.get()),
            rendered.as_bytes(),
        )
    }

    fn import_state(&self, id: ImportId) -> Result<Option<String>, DraftError> {
        let value = i64::try_from(id.get()).map_err(|_| storage())?;
        self.connection()
            .query_row("SELECT state FROM imports WHERE id = ?1", [value], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| storage())
    }

    /// A receipt rebuilt from a committed row and the exact child target, used
    /// when the normal result-membership join cannot name the member.
    fn partial_receipt(
        &self,
        id: ImportId,
        target: &ImportTarget,
    ) -> Result<Option<InstallerChildReceipt>, DraftError> {
        let value = i64::try_from(id.get()).map_err(|_| storage())?;
        let row: Option<(Option<i64>, Option<Vec<u8>>)> = self
            .connection()
            .query_row(
                "SELECT mod_id, result_revision FROM imports WHERE id = ?1",
                [value],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|_| storage())?;
        let Some((Some(mod_id), Some(result))) = row else {
            return Ok(None);
        };
        let revision: [u8; 32] = result.try_into().map_err(|_| storage())?;
        let member = match target {
            ImportTarget::Replace { member } => {
                Some(i64::try_from(member.get()).map_err(|_| storage())?)
            }
            ImportTarget::Append { .. } => self
                .connection()
                .query_row(
                    "SELECT member_id FROM import_result_members \
                     WHERE import_id = ?1 AND mod_id = ?2 LIMIT 1",
                    [value, mod_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|_| storage())?,
        };
        let Some(member) = member else {
            return Ok(None);
        };
        Ok(Some(InstallerChildReceipt {
            import: id,
            member: MemberId::new(u64::try_from(member).map_err(|_| storage())?),
            mod_id: ModId::new(u64::try_from(mod_id).map_err(|_| storage())?),
            revision: ProfileRevision::from_bytes(revision),
        }))
    }

    /// The receipt of the member this import produced, from the committed row
    /// and its immutable result membership.
    fn published_receipt(&self, id: ImportId) -> Result<Option<InstallerChildReceipt>, DraftError> {
        let value = i64::try_from(id.get()).map_err(|_| storage())?;
        let row: Option<(i64, Option<Vec<u8>>, i64)> = self
            .connection()
            .query_row(
                "SELECT mod_id, result_revision, id FROM imports WHERE id = ?1 AND state = 'committed'",
                [value],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|_| storage())?;
        let Some((mod_id, result, _)) = row else {
            return Ok(None);
        };
        let revision: [u8; 32] = match result {
            Some(bytes) => bytes.try_into().map_err(|_| storage())?,
            None => return Ok(None),
        };
        let member: Option<i64> = self
            .connection()
            .query_row(
                "SELECT member_id FROM import_result_members \
                 WHERE import_id = ?1 AND mod_id = ?2 LIMIT 1",
                [value, mod_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|_| storage())?;
        let member = member.ok_or_else(storage)?;
        Ok(Some(InstallerChildReceipt {
            import: id,
            member: MemberId::new(u64::try_from(member).map_err(|_| storage())?),
            mod_id: ModId::new(u64::try_from(mod_id).map_err(|_| storage())?),
            revision: ProfileRevision::from_bytes(revision),
        }))
    }

    fn files_seal(&mut self, profile: ProfileId) -> Result<[u8; 32], DraftError> {
        self.installer_inventory(profile)
            .map_err(DraftError::Import)?
            .inventory
            .ok_or_else(storage)
    }

    /// The profile context an installer evaluation binds: installed mod names
    /// with their enabled bit, and every Data-relative file from enabled and
    /// disabled folders. A path present only in a disabled mod is `Inactive`;
    /// an enabled contribution wins the same path.
    fn installer_inputs(
        &mut self,
        profile: ProfileId,
    ) -> Result<(InstallerProfile, [u8; 32]), DraftError> {
        let named = self.named_profile(profile).map_err(DraftError::Import)?;
        let inputs = self
            .installer_inventory(profile)
            .map_err(DraftError::Import)?;
        let seal = inputs.inventory.ok_or_else(storage)?;
        let enabled: BTreeSet<ModId> = named
            .snapshot
            .members
            .iter()
            .filter(|member| member.enabled)
            .map(|member| member.mod_id)
            .collect();
        let mut mods = BTreeMap::new();
        for member in &named.snapshot.members {
            if let Some(name) = named.names.get(&member.id) {
                mods.entry(name.clone())
                    .and_modify(|active| *active |= member.enabled)
                    .or_insert(member.enabled);
            }
        }
        let mut files: BTreeMap<String, (RelativePath, bool)> = BTreeMap::new();
        for (mod_id, manifest) in &inputs.manifests {
            let active = enabled.contains(mod_id);
            for file in manifest {
                if file.root != RootRole::Data {
                    continue;
                }
                files
                    .entry(file.relative.as_str().to_owned())
                    .and_modify(|(_, value)| *value |= active)
                    .or_insert((file.relative.clone(), active));
            }
        }
        Ok((
            InstallerProfile {
                mods,
                files: files.into_values().collect(),
                flags: BTreeMap::new(),
            },
            seal,
        ))
    }
}
