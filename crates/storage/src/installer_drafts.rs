//! Storage boundary for [installer drafts and review](../../../docs/contracts/m3-installer-sessions.md).
//!
//! A saved draft is a profile-owned v1 document plus the exact admitted archive
//! bytes beside it. It binds the installation, profile revision, archive digest,
//! parser version, the resolved files seal and the user's stable option IDs, so
//! reopening a changed input or profile is a typed refusal rather than a silent
//! replay. Reviewed plans keep their own ordered children and terminal outcomes;
//! publication goes through the existing import seam one child at a time.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::import::{ImportError, ImportId, ImportTarget, SelectiveMapping};
use marduk_core::installer::{
    InstallerError, InstallerFormat, InstallerProfile, InstallerView, OptionId,
};
use marduk_core::targets::{RelativePath, RootRole};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::Catalog;

const DRAFTS_DIR: &str = "installer-drafts";
const DOCUMENT_VERSION: u32 = 1;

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
    error: Option<String>,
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
const COMPLETE: &str = "complete";
const PENDING: &str = "pending";
const FAILED: &str = "failed";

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
                    error: decode_error(row.error.as_deref()),
                }
            }
            UNSTARTED => InstallerChildOutcome::Unstarted,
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

/// Record a terminal child error by its stable code. Parameterised errors are
/// recorded without their display path; replay returns the same kind, and an
/// unknown code is refused as `Storage` rather than guessed.
fn encode_error(error: &ImportError) -> &'static str {
    match error {
        ImportError::InvalidName => "invalid_name",
        ImportError::StalePlan => "stale_plan",
        ImportError::MemberNotFound => "member_not_found",
        ImportError::Busy => "busy",
        ImportError::UnknownImport => "unknown_import",
        ImportError::ImportNotPrepared => "import_not_prepared",
        ImportError::StageChanged => "stage_changed",
        ImportError::StageUnavailable => "stage_unavailable",
        ImportError::ProfileLocked => "profile_locked",
        ImportError::ProfileInUse => "profile_in_use",
        ImportError::UnsupportedTarget => "unsupported_target",
        ImportError::InvalidRequest => "invalid_request",
        ImportError::UnknownProfile => "unknown_profile",
        ImportError::TargetUnavailable => "target_unavailable",
        ImportError::InvalidPath => "invalid_path",
        ImportError::UnsupportedInstaller => "unsupported_installer",
        ImportError::Io => "io",
        ImportError::UnsupportedCatalog => "unsupported_catalog",
        ImportError::InvalidProfileFile { .. }
        | ImportError::ProfileUncertain { .. }
        | ImportError::Archive(_)
        | ImportError::Storage => "storage",
    }
}

fn decode_error(code: Option<&str>) -> ImportError {
    match code {
        Some("invalid_name") => ImportError::InvalidName,
        Some("stale_plan") => ImportError::StalePlan,
        Some("member_not_found") => ImportError::MemberNotFound,
        Some("busy") => ImportError::Busy,
        Some("unknown_import") => ImportError::UnknownImport,
        Some("import_not_prepared") => ImportError::ImportNotPrepared,
        Some("stage_changed") => ImportError::StageChanged,
        Some("stage_unavailable") => ImportError::StageUnavailable,
        Some("profile_locked") => ImportError::ProfileLocked,
        Some("profile_in_use") => ImportError::ProfileInUse,
        Some("unsupported_target") => ImportError::UnsupportedTarget,
        Some("invalid_request") => ImportError::InvalidRequest,
        Some("unknown_profile") => ImportError::UnknownProfile,
        Some("target_unavailable") => ImportError::TargetUnavailable,
        Some("invalid_path") => ImportError::InvalidPath,
        Some("unsupported_installer") => ImportError::UnsupportedInstaller,
        Some("io") => ImportError::Io,
        Some("unsupported_catalog") => ImportError::UnsupportedCatalog,
        _ => ImportError::Storage,
    }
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

fn write_archive(
    directory: &Path,
    handle: &File,
    name: &str,
    bytes: &[u8],
) -> Result<(), DraftError> {
    crate::profile_files::write_checked_sibling(&directory.join(name), bytes)
        .map_err(|_| storage())?;
    marduk_platform::effects::sync_bound_directory(handle, directory).map_err(|_| storage())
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
        let mut bytes = Vec::new();
        input
            .read_to_end(&mut bytes)
            .map_err(|_| DraftError::Import(ImportError::Io))?;
        if crate::profile_files::sha256(&bytes) != archive.sha256 {
            return Err(DraftError::Import(ImportError::StageChanged));
        }
        let profile_path = self
            .profile_path_for(scope.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, handle) = open_drafts(&profile_path, true)?.ok_or_else(storage)?;
        let id = self
            .allocate_installer_identity()
            .map_err(DraftError::Import)?;
        write_archive(&directory, &handle, &draft_archive_name(id), &bytes)?;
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
            let mut bytes = Vec::new();
            reader
                .read_to_end(&mut bytes)
                .map_err(|_| DraftError::Import(ImportError::Io))?;
            if crate::profile_files::sha256(&bytes) != expected {
                return Err(DraftError::Import(ImportError::StageChanged));
            }
            write_archive(&directory, &handle, &archive_name, &bytes)?;
        } else {
            let bytes = crate::profile_files::read_checked(&archive_path)
                .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
            if crate::profile_files::sha256(&bytes) != expected {
                return Err(DraftError::Import(ImportError::StageChanged));
            }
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
        let mut archive = marduk_platform::open_private_file(&archive_path)
            .map_err(|_| DraftError::Import(ImportError::StageChanged))?;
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
        let mut archive = marduk_platform::open_private_file(&archive_path)
            .map_err(|_| DraftError::MissingInput)?;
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
        let mut archive = marduk_platform::open_private_file(&archive_path)
            .map_err(|_| DraftError::MissingInput)?;
        let view = evaluate(&mut archive, &installer_profile, &choices)?;
        Ok((file.to_draft()?, view))
    }

    pub fn close_installer_draft(
        &mut self,
        _key: InstallerDraftKey,
        _at: DraftRevision,
    ) -> Result<(), DraftError> {
        Err(DraftError::Import(ImportError::Storage))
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

        let (profile, installation, expected_revision, archive_sha256, draft_binding, bytes) =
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
                    let bytes = crate::profile_files::read_checked(
                        &directory.join(draft_archive_name(key.id.get())),
                    )
                    .map_err(|_| DraftError::MissingInput)?;
                    let archive_sha256 = hex32(&file.sha256)?;
                    if crate::profile_files::sha256(&bytes) != archive_sha256 {
                        return Err(DraftError::Import(ImportError::StageChanged));
                    }
                    (
                        key.profile,
                        file.installation,
                        current,
                        archive_sha256,
                        Some(DraftBinding {
                            id: key.id.get(),
                            revision: at.get(),
                        }),
                        bytes,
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
                    let mut bytes = Vec::new();
                    input
                        .read_to_end(&mut bytes)
                        .map_err(|_| DraftError::Import(ImportError::Io))?;
                    if crate::profile_files::sha256(&bytes) != archive_sha256 {
                        return Err(DraftError::Import(ImportError::StageChanged));
                    }
                    (
                        scope.profile,
                        installation,
                        expected_revision,
                        archive_sha256,
                        None,
                        bytes,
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
        write_archive(&directory, &handle, &plan_archive_name(id), &bytes)?;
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
            if let Some(binding) = &document.draft {
                let draft = read_draft_file(&directory, binding.id)?;
                if draft.profile != document.profile || draft.revision != binding.revision {
                    return Err(DraftError::StaleDraft);
                }
                if hex32(&document.archive_sha256)? != hex32(&draft.sha256)? {
                    return Err(DraftError::StaleDraft);
                }
            }
            if document.started {
                return plan_rows(&document);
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
        let archive =
            crate::profile_files::read_checked(&directory.join(plan_archive_name(key.id.get())))
                .map_err(|_| storage())?;
        let archive_sha256 = hex32(&document.archive_sha256)?;
        if crate::profile_files::sha256(&archive) != archive_sha256 {
            return Err(DraftError::Import(ImportError::StageChanged));
        }

        for position in 0..document.children.len() {
            let target = child_target(&document.children[position])?;
            let mapping = child_mapping(&document.children[position])?;
            let current = self
                .profile_token(key.profile)
                .map_err(DraftError::Import)?;
            let plan = marduk_core::import::BeginImport {
                profile: key.profile,
                expected_revision: current,
                target: target.clone(),
            };
            let prepared =
                match self.prepare_import_selected(archive.as_slice(), plan, archive_sha256, |_| {
                    Ok(mapping.clone())
                }) {
                    Ok(prepared) => prepared,
                    Err(error) => {
                        let row = &mut document.children[position];
                        row.status = FAILED.to_owned();
                        row.import = None;
                        row.error = Some(encode_error(&error).to_owned());
                        self.persist_plan(key, &document)?;
                        break;
                    }
                };
            match self.publish_import(prepared.id) {
                Ok(snapshot) => {
                    after_commit(prepared.id).map_err(DraftError::Import)?;
                    let Some(receipt) = self.published_receipt(prepared.id)? else {
                        let row = &mut document.children[position];
                        row.status = FAILED.to_owned();
                        row.import = Some(prepared.id.get());
                        row.error = Some(encode_error(&ImportError::Storage).to_owned());
                        self.persist_plan(key, &document)?;
                        break;
                    };
                    debug_assert_eq!(receipt.revision, snapshot.revision);
                    let row = &mut document.children[position];
                    row.status = COMPLETE.to_owned();
                    row.import = Some(receipt.import.get());
                    row.receipt_member = Some(receipt.member.get());
                    row.receipt_mod = Some(receipt.mod_id.get());
                    row.revision = Some(receipt.revision.to_hex());
                    row.error = None;
                    self.persist_plan(key, &document)?;
                }
                Err(error) => {
                    let row = &mut document.children[position];
                    row.status = FAILED.to_owned();
                    row.import = Some(prepared.id.get());
                    row.error = Some(encode_error(&error).to_owned());
                    self.persist_plan(key, &document)?;
                    break;
                }
            }
        }
        plan_rows(&document)
    }

    /// Read/reconcile by plan ID without claiming a new publication. An
    /// unconfirmed import intent with no exact receipt is `ImportNotPrepared`.
    pub fn installer_plan_outcome(
        &mut self,
        key: InstallerPlanKey,
    ) -> Result<Option<Vec<InstallerChildResult>>, DraftError> {
        let profile_path = self
            .profile_path_for(key.profile.get())
            .map_err(DraftError::Import)?;
        let (directory, _handle) = open_drafts(&profile_path, false)?.ok_or_else(storage)?;
        let document = read_plan_file(&directory, key.id.get())?;
        if document.profile != key.profile.get() {
            return Err(storage());
        }
        if !document.started {
            return Ok(None);
        }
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
        self.deployment_inputs(profile)
            .map_err(DraftError::Import)?
            .inventory
            .ok_or_else(storage)
    }

    /// The profile context an installer evaluation binds: installed mod names
    /// with their enabled bit, and every enabled Data-relative file.
    fn installer_inputs(
        &mut self,
        profile: ProfileId,
    ) -> Result<(InstallerProfile, [u8; 32]), DraftError> {
        let named = self.named_profile(profile).map_err(DraftError::Import)?;
        let inputs = self
            .deployment_inputs(profile)
            .map_err(DraftError::Import)?;
        let seal = inputs.inventory.ok_or_else(storage)?;
        let mut mods = BTreeMap::new();
        for member in &named.snapshot.members {
            if let Some(name) = named.names.get(&member.id) {
                mods.insert(name.clone(), member.enabled);
            }
        }
        let mut files = Vec::new();
        for manifest in inputs.manifests.values() {
            for file in manifest {
                if file.root == RootRole::Data {
                    files.push((file.relative.clone(), true));
                }
            }
        }
        files.sort_by(|left, right| left.0.as_str().cmp(right.0.as_str()));
        files.dedup_by(|left, right| left.0 == right.0);
        Ok((
            InstallerProfile {
                mods,
                files,
                flags: BTreeMap::new(),
            },
            seal,
        ))
    }
}
