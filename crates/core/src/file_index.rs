//! Conflict and local requirement views over one input generation.

use crate::{
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::ProfileSnapshot,
    resolve::ResolvedFiles,
    targets::{RelativePath, RootRole, TargetFile},
};

/// One admitted game archive's entries. The game adapter supplies the archive
/// slice in packed precedence order, lowest first.
#[derive(Debug)]
pub struct ArchiveInventory {
    pub archive: TargetFile,
    pub member: MemberId,
    pub mod_id: ModId,
    pub entries: Vec<TargetFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOrigin {
    Mod {
        member: MemberId,
        mod_id: ModId,
        source: RelativePath,
    },
    Archive {
        member: MemberId,
        mod_id: ModId,
        archive_root: RootRole,
        archive: RelativePath,
        entry: RelativePath,
    },
    CapturedOutput {
        profile: ProfileId,
        source: RelativePath,
    },
}

#[derive(Debug)]
pub struct ConflictRow {
    pub target: TargetFile,
    pub candidates: Vec<FileOrigin>,
    pub winner: FileOrigin,
}

#[derive(Debug)]
pub struct ConflictIndex {
    pub revision: ProfileRevision,
    pub loose: Vec<ConflictRow>,
    pub packed: Vec<ConflictRow>,
}

pub fn conflict_index(resolved: &ResolvedFiles, _archives: &[ArchiveInventory]) -> ConflictIndex {
    ConflictIndex {
        revision: resolved.revision,
        loose: Vec::new(),
        packed: Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalRequirement {
    pub owner: ModId,
    pub required: ModId,
}

#[derive(Debug)]
pub struct LocalRequirementStatus {
    pub requirement: LocalRequirement,
    pub satisfied: bool,
    pub warning: bool,
}

pub fn requirement_status(
    _profile: &ProfileSnapshot,
    _requirements: &[LocalRequirement],
    _suppressed: &[LocalRequirement],
) -> Vec<LocalRequirementStatus> {
    Vec::new()
}
