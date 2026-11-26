//! Shared import and archive vocabulary. Storage adds the import protocol.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{InstalledRevisionId, MemberId, ProfileId, ProfileRevision};
use crate::profiles::ProfileSnapshot;
use crate::root_identity::RootIdentity;
use crate::targets::{RelativePath, TargetFile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitKind {
    ArchiveBytes,
    DirectoryBytes,
    Entries,
    FileBytes,
    TotalBytes,
    DecoderMemory,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    InvalidContainer,
    UnsupportedContainer,
    DuplicateRawName,
    UnsupportedEntry { index: usize },
    UnsafeName { index: usize },
    ConflictingNames { first: usize, second: usize },
    LimitExceeded { kind: LimitKind },
    CorruptEntry { index: usize },
    MissingEntry { index: usize },
    Io,
}

/// Opaque catalog allocation. The value must round-trip through SQLite as a
/// positive signed 64-bit integer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ImportId(u64);

impl ImportId {
    pub fn try_from_u64(value: u64) -> Result<Self, ImportError> {
        if value == 0 || value > i64::MAX as u64 {
            return Err(ImportError::Storage);
        }
        Ok(Self(value))
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct BeginImport {
    pub profile: ProfileId,
    pub expected_revision: ProfileRevision,
    pub target: ImportTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportTarget {
    Append { display_name: String },
    Replace { member: MemberId },
}

#[derive(Clone, Debug)]
pub struct PreparedImport {
    pub id: ImportId,
    pub profile: ProfileId,
    pub expected_revision: ProfileRevision,
    pub archive_sha256: [u8; 32],
    pub files: Vec<TargetFile>,
    /// Adapter-neutral mapping label selected for this archive.
    pub mapping: String,
}

/// One selected archive mapping: a stable label plus the Data-relative target
/// for each admitted source index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportMapping {
    pub label: String,
    pub targets: Vec<RelativePath>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectiveMapping {
    pub label: String,
    /// Exactly one vector per admitted source index, in `AdmittedArchive::entries()` order.
    pub targets_by_entry: Vec<Vec<RelativePath>>,
}

impl SelectiveMapping {
    /// Resolve this mapping against the admitted entry lengths and the output
    /// extent caps. The mapping must carry exactly one target list per admitted
    /// source; the flattened outputs must not repeat a canonical (case-folded)
    /// destination, must not use a file path as another output's parent, and
    /// must not spell one parent directory two ways. Those refusals are
    /// `InvalidPath`; an output over the per-file cap or a total over the total
    /// cap is `LimitExceeded`.
    ///
    /// `require_output` refuses an empty result. A reviewed mapping selects the
    /// files the user approved, so it must select at least one. The legacy
    /// one-target-per-entry seam allows an archive with no admitted members,
    /// which stages no payload exactly as before.
    pub fn resolve_outputs(
        &self,
        entry_lengths: &[u64],
        require_output: bool,
        max_file_bytes: u64,
        max_total_bytes: u64,
    ) -> Result<Vec<(usize, RelativePath)>, ImportError> {
        if self.targets_by_entry.len() != entry_lengths.len() {
            return Err(ImportError::InvalidPath);
        }

        let mut files = BTreeSet::new();
        let mut directories = BTreeMap::new();
        let mut outputs = Vec::new();
        let mut total = 0u64;

        for (source, (targets, &length)) in
            self.targets_by_entry.iter().zip(entry_lengths).enumerate()
        {
            for target in targets {
                let components = target.as_str().split('/').collect::<Vec<_>>();
                let canonical = target.as_str().to_ascii_lowercase();
                // A file and a directory cannot share one canonical path in
                // either direction.
                if directories.contains_key(&canonical) {
                    return Err(ImportError::InvalidPath);
                }

                let mut prefix = String::new();
                for component in &components[..components.len() - 1] {
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    prefix.push_str(component);
                    let directory = prefix.to_ascii_lowercase();
                    if files.contains(&directory) {
                        return Err(ImportError::InvalidPath);
                    }
                    match directories.get(&directory) {
                        Some(existing) if existing != &prefix => {
                            return Err(ImportError::InvalidPath);
                        }
                        Some(_) => {}
                        None => {
                            directories.insert(directory, prefix.clone());
                        }
                    }
                }

                if !files.insert(canonical) {
                    return Err(ImportError::InvalidPath);
                }
                if length > max_file_bytes {
                    return Err(ImportError::Archive(ArchiveError::LimitExceeded {
                        kind: LimitKind::FileBytes,
                    }));
                }
                total = total.checked_add(length).ok_or(ImportError::Archive(
                    ArchiveError::LimitExceeded {
                        kind: LimitKind::TotalBytes,
                    },
                ))?;
                if total > max_total_bytes {
                    return Err(ImportError::Archive(ArchiveError::LimitExceeded {
                        kind: LimitKind::TotalBytes,
                    }));
                }
                outputs.push((source, target.clone()));
            }
        }

        if require_output && outputs.is_empty() {
            return Err(ImportError::InvalidPath);
        }
        Ok(outputs)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportError {
    InvalidName,
    StalePlan,
    MemberNotFound,
    Busy,
    UnknownImport,
    ImportNotPrepared,
    StageChanged,
    StageUnavailable,
    /// The bound profile's app lock refuses an edit or publication.
    ProfileLocked,
    /// A recorded operation, active generation or unresolved private launch
    /// still names the profile.
    ProfileInUse,
    /// A registered profile document is missing, malformed or carries an
    /// unknown field. The display path names the document to look at.
    InvalidProfileFile {
        path: String,
    },
    /// The new document was published but could not be confirmed by a reread.
    /// The previous bytes are retained at `retained_output`.
    ProfileUncertain {
        path: String,
        retained_output: String,
    },
    /// The requested mutation has no current implementation.
    UnsupportedTarget,
    /// The request names an unknown or out-of-scope resource.
    InvalidRequest,
    /// The requested profile ID is not registered or has been removed.
    UnknownProfile,
    /// A bound root, registered folder or private view is unavailable or no
    /// longer matches its recorded identity.
    TargetUnavailable,
    /// A reviewed path cannot be represented as a portable target path.
    InvalidPath,
    /// The archive is a supported container but installs through an
    /// unsupported installer layout.
    UnsupportedInstaller,
    /// A checked native operation failed.
    Io,
    Archive(ArchiveError),
    Storage,
    /// The catalog was written by a layout this build does not own; its bytes
    /// are unchanged.
    UnsupportedCatalog,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileEditError {
    StalePlan,
    InvalidOrder,
    InvalidRequest,
    ProfileLocked,
    ProfileInUse,
    Busy,
    /// The requested profile ID is not registered or has been removed.
    UnknownProfile,
    /// A registered profile document is missing or malformed. The display path
    /// names the document to look at.
    InvalidProfileFile {
        path: String,
    },
    /// The new document was published but could not be confirmed by a reread.
    /// The previous bytes are retained at `retained_output`.
    Uncertain {
        path: String,
        retained_output: String,
    },
    Storage,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportAllocation {
    pub id: ImportId,
    pub revision: InstalledRevisionId,
}

#[derive(Clone, Debug)]
pub struct PayloadFile {
    pub target: TargetFile,
    pub len: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct StageEvidence {
    pub allocation: ImportAllocation,
    pub archive_sha256: [u8; 32],
    pub files: Vec<PayloadFile>,
    pub owner: RootIdentity,
}

/// Profile snapshot joined with display names from the same read transaction.
#[derive(Clone, Debug)]
pub struct NamedProfile {
    pub snapshot: ProfileSnapshot,
    pub names: BTreeMap<MemberId, String>,
}
