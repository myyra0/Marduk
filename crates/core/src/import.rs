//! Shared import and archive vocabulary. Storage adds the import protocol.

use std::collections::BTreeMap;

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
    Append {
        display_name: String,
    },
    InsertBefore {
        display_name: String,
        anchor: MemberId,
    },
    Replace {
        member: MemberId,
    },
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

/// Which mapping contract a stage is running.
///
/// The two seams differ only where the reviewed contract is stricter: the legacy
/// one-target-per-entry mapping keeps its historical outcomes (creation is the
/// duplicate check, and a member stream failure is `Io`), while a reviewed
/// selective mapping is preflighted and classifies stream corruption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputSelection {
    Legacy,
    Reviewed,
}

impl SelectiveMapping {
    /// Resolve a reviewed mapping against the admitted entry lengths and the
    /// output extent caps. The mapping must carry exactly one target list per
    /// admitted source, must select at least one output, and its outputs must
    /// not repeat a canonical (case-folded) destination, reuse a file path as
    /// another output's parent, or spell one parent component two ways. Those
    /// refusals are `InvalidPath`; an output over the per-file cap or a total
    /// over the total cap is `LimitExceeded`.
    ///
    /// Claims live in a trie so a deep target stores each component once
    /// instead of cloning every prefix, and one canonical spelling per
    /// component decides duplicates, case conflicts and file/directory shape.
    pub fn resolve_outputs(
        &self,
        entry_lengths: &[u64],
        max_file_bytes: u64,
        max_total_bytes: u64,
    ) -> Result<Vec<(usize, RelativePath)>, ImportError> {
        struct Node {
            children: BTreeMap<Box<[u8]>, usize>,
            spelling: String,
            is_dir: bool,
        }

        /// Claim one folded component below `parent`. `Ok((node, false))` means
        /// an identical claim already existed; the leaf caller treats that as a
        /// duplicate destination. Any different spelling or object kind is a
        /// canonical conflict.
        fn claim(
            nodes: &mut Vec<Node>,
            parent: usize,
            component: &str,
            folded: &mut Vec<u8>,
            is_dir: bool,
        ) -> Result<(usize, bool), ImportError> {
            folded.clear();
            folded.extend(component.bytes().map(|byte| byte.to_ascii_lowercase()));
            if let Some(&child) = nodes[parent].children.get(folded.as_slice()) {
                let existing = &nodes[child];
                if existing.is_dir != is_dir || existing.spelling != component {
                    return Err(ImportError::InvalidPath);
                }
                return Ok((child, false));
            }
            let child = nodes.len();
            nodes.push(Node {
                children: BTreeMap::new(),
                spelling: component.to_owned(),
                is_dir,
            });
            nodes[parent]
                .children
                .insert(folded.as_slice().into(), child);
            Ok((child, true))
        }

        if self.targets_by_entry.len() != entry_lengths.len() {
            return Err(ImportError::InvalidPath);
        }

        let mut nodes = vec![Node {
            children: BTreeMap::new(),
            spelling: String::new(),
            is_dir: true,
        }];
        let mut folded = Vec::new();
        let mut outputs = Vec::new();
        let mut total = 0u64;

        for (source, (targets, &length)) in
            self.targets_by_entry.iter().zip(entry_lengths).enumerate()
        {
            for target in targets {
                let mut parent = 0;
                let mut components = target.as_str().split('/').peekable();
                while let Some(component) = components.next() {
                    let is_dir = components.peek().is_some();
                    let (child, created) =
                        claim(&mut nodes, parent, component, &mut folded, is_dir)?;
                    if is_dir {
                        parent = child;
                    } else if !created {
                        // The same canonical leaf was already selected.
                        return Err(ImportError::InvalidPath);
                    }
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

        if outputs.is_empty() {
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
