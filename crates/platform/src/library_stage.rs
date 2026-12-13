//! Verified private-library staging.
//!
//! One concrete adapter issues opaque [`NativeReceipt`]s. Storage consumes the
//! receipt; no caller can construct a receipt, and an unqualified volume yields
//! a typed refusal instead of a fake success. Availability is recorded in
//! `docs/research/m1-native-results.md`; the refusal rule is owned by
//! `docs/contracts/m1-recovery.md`.
//!
//! The archive snapshot, admitted member set and staged payload are all inside
//! one owned revision directory. Publication never reopens a caller-selected
//! ZIP path.
//!
//! On Windows the library root, `revisions/` and every bound revision are opened
//! as no-follow directory handles that deny delete sharing, and every child
//! operation is a relative `NtCreateFile` (or handle disposition) beneath one of
//! those handles. The verified directory names therefore cannot be renamed or
//! replaced while the stage is bound. Payload and archive-entry operations are
//! handle-relative; bookkeeping re-opens (`reverify_revisions`,
//! `verify_revision_path`, `sync_dir`) are pathname-based and re-proved
//! immediately. The remaining residual is inside a revision: a same-privilege
//! process can still add, delete or rewrite payload files between the last
//! re-proof and receipt issuance, which the next re-observe detects. See
//! `docs/contracts/m1-recovery.md`.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

use marduk_archive::{admit_archive_file, M1_ZIP_LIMITS};
use marduk_core::import::{
    ArchiveError, ImportAllocation, ImportError, ImportId, ImportMapping, LimitKind,
    OutputSelection, PayloadFile, SelectiveMapping, StageEvidence,
};
use marduk_core::root_identity::{RootError, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use sha2::{Digest, Sha256};

use crate::WriterGuard;

const ARCHIVE_FILE: &str = "archive";
const PAYLOAD_DIR: &str = "payload";

/// Opaque qualified issuance. Only [`NativeStage`] can build one.
pub struct NativeReceipt {
    evidence: StageEvidence,
    mapping: String,
}

impl NativeReceipt {
    pub fn evidence(&self) -> &StageEvidence {
        &self.evidence
    }

    pub fn mapping(&self) -> &str {
        &self.mapping
    }
}

/// The one concrete native library adapter.
pub struct NativeStage {
    tree: fsops::StagingTree,
}

impl NativeStage {
    /// Connect only volumes with recorded runtime evidence; everything else is
    /// `StageUnavailable` (`docs/research/m1-native-results.md`). The catalog
    /// root alone is not the staging boundary: `revisions/` is bound by a live
    /// no-follow handle.
    pub fn open(root: &Path) -> Result<Self, ImportError> {
        if !fsops::qualified(root) {
            return Err(ImportError::StageUnavailable);
        }
        let tree = fsops::bind(root).map_err(|_| ImportError::StageUnavailable)?;
        Ok(Self { tree })
    }

    /// Take a bounded private snapshot, admit it, stream its members and record
    /// durable evidence. The live writer guard is the caller's library lease.
    pub fn stage(
        &mut self,
        guard: &WriterGuard,
        allocation: ImportAllocation,
        input: &mut dyn Read,
        record_owner: &mut dyn FnMut(&RootIdentity) -> Result<(), ImportError>,
    ) -> Result<NativeReceipt, ImportError> {
        self.stage_mapped(guard, allocation, input, identity_mapping, record_owner)
    }

    /// Stage with a caller-supplied layout mapper. The mapper sees admitted
    /// entries only; it returns one selected label and one Data-relative target
    /// per source index.
    pub fn stage_mapped(
        &mut self,
        guard: &WriterGuard,
        allocation: ImportAllocation,
        input: &mut dyn Read,
        mut map: impl FnMut(&[RelativePath]) -> Result<ImportMapping, ImportError>,
        record_owner: &mut dyn FnMut(&RootIdentity) -> Result<(), ImportError>,
    ) -> Result<NativeReceipt, ImportError> {
        // The legacy seam converts one target per entry into a singleton
        // reviewed group; extraction and evidence stay one implementation.
        self.stage_outputs(
            guard,
            allocation,
            input,
            None,
            OutputSelection::Legacy,
            |entries| {
                map(entries).map(|mapping| SelectiveMapping {
                    label: mapping.label,
                    targets_by_entry: mapping
                        .targets
                        .into_iter()
                        .map(|target| vec![target])
                        .collect(),
                })
            },
            record_owner,
        )
    }

    /// Stage only reviewed outputs. The archive snapshot digest is checked
    /// against `expected_archive_sha256` before the mapper runs, so a different
    /// same-length archive is `StalePlan` and no output is written.
    pub fn stage_selected(
        &mut self,
        guard: &WriterGuard,
        allocation: ImportAllocation,
        input: &mut dyn Read,
        expected_archive_sha256: [u8; 32],
        map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
        record_owner: &mut dyn FnMut(&RootIdentity) -> Result<(), ImportError>,
    ) -> Result<NativeReceipt, ImportError> {
        self.stage_outputs(
            guard,
            allocation,
            input,
            Some(expected_archive_sha256),
            OutputSelection::Reviewed,
            map,
            record_owner,
        )
    }

    fn stage_outputs(
        &mut self,
        _guard: &WriterGuard,
        allocation: ImportAllocation,
        input: &mut dyn Read,
        expected_archive_sha256: Option<[u8; 32]>,
        selection: OutputSelection,
        map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
        record_owner: &mut dyn FnMut(&RootIdentity) -> Result<(), ImportError>,
    ) -> Result<NativeReceipt, ImportError> {
        let name = allocation.id.get().to_string();
        let revision = self
            .tree
            .create_revision(&name)
            .map_err(fsops::stage_error)?;
        let owner = revision.identity().clone();
        record_owner(&owner)?;
        // The caller's ownership write can take time; re-prove the bound tree
        // before the first archive byte is written.
        self.tree
            .reverify_revision(&name, &revision)
            .map_err(fsops::stage_error)?;

        // Every byte below is written relative to the revision handle opened
        // above; a racing path swap cannot redirect the archive or payload.
        let archive_sha256 = copy_archive(&revision, input)?;
        if let Some(expected) = expected_archive_sha256 {
            if archive_sha256 != expected {
                return Err(ImportError::StalePlan);
            }
        }
        let (mapping, files) = extract(&revision, selection, map)?;
        let evidence = StageEvidence {
            allocation,
            archive_sha256,
            files,
            owner,
        };
        self.tree
            .reverify_revision(&name, &revision)
            .map_err(fsops::stage_error)?;
        verify_tree(&revision, &evidence)?;
        flush(&revision, &evidence)?;
        // The revision entry itself is new, so persist the `revisions/` directory
        // before the receipt can claim a durable stage.
        self.tree.sync_revisions().map_err(fsops::stage_error)?;
        // The receipt is issued only after the bound handles and their paths are
        // re-observed unchanged; content checks alone are not boundary evidence.
        self.tree
            .reverify_revision(&name, &revision)
            .map_err(fsops::stage_error)?;
        Ok(NativeReceipt { evidence, mapping })
    }

    /// Re-open the exact owned revision directory and re-verify the archive and
    /// payload against persisted evidence. SQL is not proof of a payload entry.
    pub fn reobserve(
        &mut self,
        _guard: &WriterGuard,
        evidence: &StageEvidence,
    ) -> Result<(), ImportError> {
        let name = evidence.allocation.id.get().to_string();
        // A destroyed stage is unavailable, not changed: there is no object
        // left whose shape could disagree with the receipt.
        if self
            .tree
            .open_revision(&name)
            .map_err(fsops::stage_error)?
            .is_none()
        {
            return Err(ImportError::StageUnavailable);
        }
        let revision = self.tree.reobserve(&name).map_err(fsops::stage_error)?;
        if revision.identity() != &evidence.owner {
            return Err(ImportError::StageChanged);
        }
        verify_tree(&revision, evidence)?;
        self.tree
            .reverify_revision(&name, &revision)
            .map_err(fsops::stage_error)
    }

    /// Reclaim only a fully re-verified owned stage. Changed or unavailable data
    /// is preserved. Returns whether a directory was actually removed.
    pub fn reclaim(
        &mut self,
        _guard: &WriterGuard,
        evidence: &StageEvidence,
    ) -> Result<bool, ImportError> {
        let name = evidence.allocation.id.get().to_string();
        let revision = match self.tree.open_revision(&name) {
            Ok(Some(revision)) => revision,
            Ok(None) => return Ok(false),
            Err(error) => return Err(fsops::stage_error(error)),
        };
        if revision.identity() != &evidence.owner {
            return Err(ImportError::StageChanged);
        }
        self.tree
            .reverify_revision(&name, &revision)
            .map_err(fsops::stage_error)?;

        verify_tree(&revision, evidence)?;

        revision
            .remove_relative_file(&[ARCHIVE_FILE])
            .map_err(|_| ImportError::Storage)?;
        for file in &evidence.files {
            revision
                .remove_relative_file(&payload_components(file.target.relative.as_str()))
                .map_err(|_| ImportError::Storage)?;
        }
        prune(&revision, evidence)?;
        // Windows deletes an object only when every open handle shares delete;
        // the pinned revision handle denies delete sharing, so it must go before
        // the bound `revisions/` handle removes the name.
        drop(revision);
        match self.tree.remove_revision_dir(&name) {
            Ok(true) => {}
            Ok(false) => return Err(ImportError::StageChanged),
            Err(_) => return Err(ImportError::Storage),
        }
        self.tree
            .sync_revisions()
            .map_err(|_| ImportError::Storage)?;
        self.tree.sync_root().map_err(|_| ImportError::Storage)?;
        Ok(true)
    }

    /// Reclaim a reservation whose stage receipt is incomplete, for example an
    /// import refused before admission or a process killed while streaming.
    ///
    /// The reservation owns `revisions/<id>` from the committed catalog row.
    /// A recorded owner proves the bound directory is the one this import
    /// created, and only that proof allows the tree below the name to be
    /// removed wholesale; there is no receipt to re-observe. Without one, no
    /// entry below the name is ever opened, enumerated or removed: the name
    /// goes only when a single non-recursive directory remove succeeds, so a
    /// directory that is not empty stays quarantined with every byte intact.
    /// Returns whether a directory was actually removed.
    pub fn reclaim_reservation(
        &mut self,
        _guard: &WriterGuard,
        id: ImportId,
        owner: Option<&RootIdentity>,
    ) -> Result<bool, ImportError> {
        let name = id.get().to_string();
        let revision = match self.tree.open_revision(&name).map_err(fsops::stage_error)? {
            Some(revision) => revision,
            None => return Ok(false),
        };
        if let Some(expected) = owner {
            if revision.identity() != expected {
                return Err(ImportError::StageChanged);
            }
            self.tree
                .reverify_revision(&name, &revision)
                .map_err(fsops::stage_error)?;
            remove_staged_tree(&revision, &mut Vec::new())?;
        }

        // Windows removes the name only after the pinned revision handle, which
        // denies delete sharing, is dropped. For an unowned revision this is
        // the only removal: the name, and only while it is empty. A file that
        // arrives before the remove makes it refuse, and the directory is
        // quarantined untouched.
        drop(revision);
        match self.tree.remove_revision_dir(&name) {
            Ok(true) => {}
            Ok(false) => return Err(ImportError::StageChanged),
            Err(_) => return Err(ImportError::Storage),
        }
        self.tree
            .sync_revisions()
            .map_err(|_| ImportError::Storage)?;
        self.tree.sync_root().map_err(|_| ImportError::Storage)?;
        Ok(true)
    }
}

/// Remove every entry below `components` using only handle-relative operations.
/// A link, special object or unexpected shape is refused, never followed.
fn remove_staged_tree(
    revision: &fsops::StagedDirectory,
    components: &mut Vec<String>,
) -> Result<(), ImportError> {
    let relative = components.iter().map(String::as_str).collect::<Vec<_>>();
    let entries = revision
        .list_relative(&relative)
        .map_err(|_| ImportError::StageUnavailable)?;
    for (name, is_file, is_dir) in entries {
        components.push(name);
        if is_dir {
            remove_staged_tree(revision, components)?;
            let relative = components.iter().map(String::as_str).collect::<Vec<_>>();
            match revision.remove_relative_dir(&relative) {
                Ok(true) => {}
                Ok(false) => return Err(ImportError::StageChanged),
                Err(_) => return Err(ImportError::Storage),
            }
        } else if is_file {
            let relative = components.iter().map(String::as_str).collect::<Vec<_>>();
            revision
                .remove_relative_file(&relative)
                .map_err(|_| ImportError::Storage)?;
        } else {
            return Err(ImportError::StageChanged);
        }
        components.pop();
    }
    Ok(())
}

fn copy_archive(
    revision: &fsops::StagedDirectory,
    input: &mut dyn Read,
) -> Result<[u8; 32], ImportError> {
    let mut file = revision
        .create_private_file(&[ARCHIVE_FILE])
        .map_err(|_| ImportError::StageUnavailable)?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| ImportError::Archive(ArchiveError::Io))?;
        if read == 0 {
            break;
        }
        total = total.checked_add(read as u64).ok_or(ImportError::Archive(
            ArchiveError::LimitExceeded {
                kind: LimitKind::ArchiveBytes,
            },
        ))?;
        if total > M1_ZIP_LIMITS.max_archive_bytes {
            return Err(ImportError::Archive(ArchiveError::LimitExceeded {
                kind: LimitKind::ArchiveBytes,
            }));
        }
        hasher.update(&buffer[..read]);
        file.write_all(&buffer[..read])
            .map_err(|_| ImportError::Storage)?;
    }
    file.sync_all().map_err(|_| ImportError::Storage)?;
    Ok(hasher.finalize().into())
}

fn identity_mapping(entries: &[RelativePath]) -> Result<ImportMapping, ImportError> {
    Ok(ImportMapping {
        label: "none".to_owned(),
        targets: entries.to_vec(),
    })
}

fn extract(
    revision: &fsops::StagedDirectory,
    selection: OutputSelection,
    mut map: impl FnMut(&[RelativePath]) -> Result<SelectiveMapping, ImportError>,
) -> Result<(String, Vec<PayloadFile>), ImportError> {
    let mut file = revision
        .open_relative_file(&[ARCHIVE_FILE])
        .map_err(|_| ImportError::StageUnavailable)?;
    let mut admitted =
        admit_archive_file(&mut file, M1_ZIP_LIMITS).map_err(ImportError::Archive)?;

    let sources = admitted
        .entries()
        .iter()
        .map(|entry| entry.path.clone())
        .collect::<Vec<_>>();
    let lengths = admitted
        .entries()
        .iter()
        .map(|entry| entry.uncompressed_len)
        .collect::<Vec<_>>();
    let mapping = map(&sources)?;
    let outputs = match selection {
        OutputSelection::Reviewed => mapping.resolve_outputs(
            &lengths,
            M1_ZIP_LIMITS.max_file_bytes,
            M1_ZIP_LIMITS.max_total_bytes,
        )?,
        // The legacy seam keeps its historical check: one target per admitted
        // entry, and duplicate destinations surface from creation below.
        OutputSelection::Legacy => {
            if mapping.targets_by_entry.len() != sources.len() {
                return Err(ImportError::InvalidPath);
            }
            mapping
                .targets_by_entry
                .iter()
                .enumerate()
                .flat_map(|(source, targets)| {
                    targets.iter().map(move |target| (source, target.clone()))
                })
                .collect()
        }
    };

    // The decoder supplies each admitted entry's bytes once, to its first
    // output. Remaining outputs are copied from that staged file below.
    let mut writers: Vec<Option<HashingFile>> = (0..sources.len()).map(|_| None).collect();
    let mut first_output: Vec<Option<String>> = vec![None; sources.len()];
    for (source, target) in &outputs {
        if writers[*source].is_some() {
            continue;
        }
        let file = revision
            .create_private_file(&payload_components(target.as_str()))
            .map_err(|error| {
                // A duplicate path is a proved shape conflict. A refused or
                // exhausted filesystem leaves the stage unverified, not changed.
                if error.kind() == io::ErrorKind::AlreadyExists {
                    ImportError::StageChanged
                } else {
                    ImportError::StageUnavailable
                }
            })?;
        writers[*source] = Some(HashingFile::new(file));
        first_output[*source] = Some(target.as_str().to_owned());
    }

    let mut buffer = [0u8; 64 * 1024];
    let result = admitted.stream_entries(|index, reader| {
        let Some(writer) = writers.get_mut(index).and_then(Option::as_mut) else {
            // A skipped entry is still drained by the stream wrapper, so its
            // checksum and declared length are checked.
            return Ok(());
        };
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|error| stream_error(selection, error, index))?;
            if read == 0 {
                break;
            }
            writer
                .write_all(&buffer[..read])
                .map_err(|_| ArchiveError::Io)?;
        }
        Ok(())
    });
    result.map_err(ImportError::Archive)?;

    let mut staged: Vec<Option<([u8; 32], u64)>> = vec![None; sources.len()];
    let mut files = Vec::with_capacity(outputs.len());
    for (source, target) in outputs {
        let (sha256, len) = match writers[source].take() {
            Some(writer) => {
                let (sha256, file) = writer.finish();
                file.sync_all().map_err(|_| ImportError::Storage)?;
                let len = file
                    .metadata()
                    .map_err(|_| ImportError::StageUnavailable)?
                    .len();
                staged[source] = Some((sha256, len));
                (sha256, len)
            }
            None => {
                let first = first_output[source]
                    .as_deref()
                    .ok_or(ImportError::StageChanged)?;
                let (sha256, len) = copy_staged_file(revision, first, target.as_str())?;
                if staged[source] != Some((sha256, len)) {
                    return Err(ImportError::StageChanged);
                }
                (sha256, len)
            }
        };
        files.push(PayloadFile {
            target: TargetFile {
                root: RootRole::Data,
                relative: target,
            },
            len,
            sha256,
        });
    }
    Ok((mapping.label, files))
}

/// Classify a failure reported by a member's decoder stream. The reviewed seam
/// uses the same typed corruption the skipped-member drain reports; the legacy
/// seam keeps its historical `Io` and never changes classification.
fn stream_error(selection: OutputSelection, error: io::Error, index: usize) -> ArchiveError {
    match selection {
        OutputSelection::Legacy => ArchiveError::Io,
        OutputSelection::Reviewed => match error.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => {
                ArchiveError::CorruptEntry { index }
            }
            _ => ArchiveError::Io,
        },
    }
}

/// Copy one staged payload file to another revision-relative path through the
/// same checked, handle-relative primitives that created it.
fn copy_staged_file(
    revision: &fsops::StagedDirectory,
    from: &str,
    to: &str,
) -> Result<([u8; 32], u64), ImportError> {
    let mut source = revision
        .open_relative_file(&payload_components(from))
        .map_err(|_| ImportError::StageUnavailable)?;
    let mut destination = revision
        .create_private_file(&payload_components(to))
        .map_err(|error| {
            if error.kind() == io::ErrorKind::AlreadyExists {
                ImportError::StageChanged
            } else {
                ImportError::StageUnavailable
            }
        })?;
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = source
            .read(&mut buffer)
            .map_err(|_| ImportError::StageUnavailable)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(ImportError::StageChanged)?;
        hasher.update(&buffer[..read]);
        destination
            .write_all(&buffer[..read])
            .map_err(|_| ImportError::Storage)?;
    }
    destination.sync_all().map_err(|_| ImportError::Storage)?;
    Ok((hasher.finalize().into(), total))
}

fn flush(revision: &fsops::StagedDirectory, evidence: &StageEvidence) -> Result<(), ImportError> {
    sync_relative_file(revision, &[ARCHIVE_FILE])?;
    let mut directories = BTreeSet::new();
    directories.insert(Vec::<String>::new());
    for file in &evidence.files {
        sync_relative_file(revision, &payload_components(file.target.relative.as_str()))?;
        let mut directory = vec![PAYLOAD_DIR.to_owned()];
        directories.insert(directory.clone());
        let components = file.target.relative.as_str().split('/').collect::<Vec<_>>();
        for component in &components[..components.len().saturating_sub(1)] {
            directory.push((*component).to_owned());
            directories.insert(directory.clone());
        }
    }
    for directory in directories {
        let relative = directory.iter().map(String::as_str).collect::<Vec<_>>();
        revision
            .sync_relative_dir(&relative)
            .map_err(|_| ImportError::Storage)?;
    }
    Ok(())
}

fn sync_relative_file(
    revision: &fsops::StagedDirectory,
    components: &[&str],
) -> Result<(), ImportError> {
    revision
        .open_relative_file(components)
        .and_then(|file| file.sync_all())
        .map_err(|_| ImportError::Storage)
}

/// Only a proved digest, length or shape mismatch is `StageChanged`.
/// Permissions and transient I/O failures leave the stage unverified.
fn verify_tree(
    revision: &fsops::StagedDirectory,
    evidence: &StageEvidence,
) -> Result<(), ImportError> {
    if revision.identity() != &evidence.owner {
        return Err(ImportError::StageChanged);
    }

    let (archive_sha256, _) = hash_regular(revision, &[ARCHIVE_FILE])?;
    if archive_sha256 != evidence.archive_sha256 {
        return Err(ImportError::StageChanged);
    }
    let mut archive_file = revision
        .open_relative_file(&[ARCHIVE_FILE])
        .map_err(|_| ImportError::StageUnavailable)?;
    // A read failure is not an admission shape error: the snapshot stays
    // unverified rather than proved changed.
    admit_archive_file(&mut archive_file, M1_ZIP_LIMITS).map_err(|error| match error {
        ArchiveError::Io => ImportError::StageUnavailable,
        _ => ImportError::StageChanged,
    })?;

    let mut top_level = BTreeSet::new();
    for (name, is_file, is_dir) in revision
        .list_relative(&[])
        .map_err(|_| ImportError::StageUnavailable)?
    {
        match (name.as_str(), is_file, is_dir) {
            (ARCHIVE_FILE, true, false) => {}
            (PAYLOAD_DIR, false, true) => {}
            _ => return Err(ImportError::StageChanged),
        }
        top_level.insert(name);
    }
    if !top_level.contains(ARCHIVE_FILE) {
        return Err(ImportError::StageChanged);
    }

    let mut found = BTreeSet::new();
    if top_level.contains(PAYLOAD_DIR) {
        collect_files(revision, &mut vec![PAYLOAD_DIR.to_owned()], &mut found)?;
    } else if !evidence.files.is_empty() {
        return Err(ImportError::StageChanged);
    }

    let mut expected = BTreeSet::new();
    for file in &evidence.files {
        if !expected.insert(file.target.relative.as_str().to_owned()) {
            return Err(ImportError::StageChanged);
        }
        let (sha256, len) =
            hash_regular(revision, &payload_components(file.target.relative.as_str()))?;
        if sha256 != file.sha256 || len != file.len {
            return Err(ImportError::StageChanged);
        }
    }
    if found != expected {
        return Err(ImportError::StageChanged);
    }

    Ok(())
}

fn collect_files(
    revision: &fsops::StagedDirectory,
    components: &mut Vec<String>,
    found: &mut BTreeSet<String>,
) -> Result<(), ImportError> {
    let relative = components.iter().map(String::as_str).collect::<Vec<_>>();
    for (name, is_file, is_dir) in revision
        .list_relative(&relative)
        .map_err(|_| ImportError::StageUnavailable)?
    {
        components.push(name);
        if is_dir {
            collect_files(revision, components, found)?;
        } else if is_file {
            found.insert(components[1..].join("/"));
        } else {
            return Err(ImportError::StageChanged);
        }
        components.pop();
    }
    Ok(())
}

fn hash_regular(
    revision: &fsops::StagedDirectory,
    components: &[&str],
) -> Result<([u8; 32], u64), ImportError> {
    let mut file = revision
        .open_relative_file(components)
        .map_err(|error| match error.kind() {
            // A missing expected entry is a proved shape change. Permissions,
            // descriptor exhaustion and transient I/O leave the stage unverified.
            io::ErrorKind::NotFound => ImportError::StageChanged,
            _ => ImportError::StageUnavailable,
        })?;
    if !file
        .metadata()
        .map_err(|_| ImportError::StageUnavailable)?
        .is_file()
    {
        return Err(ImportError::StageChanged);
    }
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| ImportError::StageUnavailable)?;
        if read == 0 {
            break;
        }
        total = total
            .checked_add(read as u64)
            .ok_or(ImportError::StageChanged)?;
        hasher.update(&buffer[..read]);
    }
    Ok((hasher.finalize().into(), total))
}

fn prune(revision: &fsops::StagedDirectory, evidence: &StageEvidence) -> Result<(), ImportError> {
    let mut deep = vec![vec![PAYLOAD_DIR.to_owned()]];
    for file in &evidence.files {
        let mut path = vec![PAYLOAD_DIR.to_owned()];
        let components = file.target.relative.as_str().split('/').collect::<Vec<_>>();
        for component in &components[..components.len().saturating_sub(1)] {
            path.push((*component).to_owned());
            deep.push(path.clone());
        }
    }
    // Remove children before their parents so each unlink sees an empty
    // directory; a non-empty directory is a proved shape change.
    deep.sort_by_key(|path| std::cmp::Reverse(path.len()));
    deep.dedup();
    for path in deep {
        let relative = path.iter().map(String::as_str).collect::<Vec<_>>();
        match revision.remove_relative_dir(&relative) {
            Ok(true) => {}
            Ok(false) => return Err(ImportError::StageChanged),
            Err(_) => return Err(ImportError::Storage),
        }
    }
    Ok(())
}

fn payload_components(relative: &str) -> Vec<&str> {
    let mut components = Vec::with_capacity(relative.split('/').count() + 1);
    components.push(PAYLOAD_DIR);
    components.extend(relative.split('/'));
    components
}

struct HashingFile {
    file: File,
    hasher: Sha256,
}

impl HashingFile {
    fn new(file: File) -> Self {
        Self {
            file,
            hasher: Sha256::new(),
        }
    }

    fn finish(self) -> ([u8; 32], File) {
        (self.hasher.finalize().into(), self.file)
    }
}

impl Write for HashingFile {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let written = self.file.write(buffer)?;
        self.hasher.update(&buffer[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

#[cfg(target_os = "linux")]
mod fsops {
    use super::*;

    pub(crate) use crate::linux::{StagedDirectory, StagingTree};

    /// The private staging adapter may run where the record proves the staging
    /// layer; `marduk_core::qualification` decides. The import gate is a higher
    /// rung.
    pub fn qualified(root: &Path) -> bool {
        crate::native::library_volume_qualified(root)
    }

    pub fn bind(root: &Path) -> Result<StagingTree, RootError> {
        StagingTree::open(root)
    }

    /// A redirect or changed bound object is `StageChanged`; an unreachable
    /// tree is `StageUnavailable`.
    pub fn stage_error(error: RootError) -> ImportError {
        match error {
            RootError::TargetUnavailable | RootError::OutsideBoundary => ImportError::StageChanged,
            _ => ImportError::StageUnavailable,
        }
    }
}

#[cfg(windows)]
mod fsops {
    use super::*;

    pub(crate) use crate::windows::{StagedDirectory, StagingTree};

    /// The private staging adapter may run where the record proves the staging
    /// layer (NTFS today); `marduk_core::qualification` decides, not this seam.
    /// The product import gate is a higher rung and stays closed.
    pub fn qualified(root: &Path) -> bool {
        crate::windows::staging_volume_qualified(root)
    }

    pub fn bind(root: &Path) -> Result<StagingTree, RootError> {
        StagingTree::open(root)
    }

    /// A redirect or changed bound object is `StageChanged`; an unreachable
    /// tree is `StageUnavailable`.
    pub fn stage_error(error: RootError) -> ImportError {
        match error {
            RootError::TargetUnavailable | RootError::OutsideBoundary => ImportError::StageChanged,
            _ => ImportError::StageUnavailable,
        }
    }
}
