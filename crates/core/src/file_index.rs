//! Conflict and local requirement views over one input generation.

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::ProfileSnapshot,
    resolve::{CanonicalTarget, FileCandidate, ResolvedFiles},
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

impl From<&FileCandidate> for FileOrigin {
    fn from(candidate: &FileCandidate) -> Self {
        Self::Mod {
            member: candidate.member,
            mod_id: candidate.mod_id,
            source: candidate.input.relative.clone(),
        }
    }
}

pub fn conflict_index(resolved: &ResolvedFiles, archives: &[ArchiveInventory]) -> ConflictIndex {
    let loose = resolved
        .entries
        .iter()
        .filter_map(|entry| {
            Some(ConflictRow {
                target: entry.target.clone(),
                candidates: entry.candidates.iter().map(FileOrigin::from).collect(),
                winner: FileOrigin::from(entry.winner()?),
            })
        })
        .collect();
    let mut packed = BTreeMap::<_, ConflictRow>::new();
    for archive in archives {
        for target in &archive.entries {
            let origin = FileOrigin::Archive {
                member: archive.member,
                mod_id: archive.mod_id,
                archive_root: archive.archive.root,
                archive: archive.archive.relative.clone(),
                entry: target.relative.clone(),
            };
            let row = packed
                .entry(CanonicalTarget::of(target))
                .or_insert_with(|| ConflictRow {
                    target: target.clone(),
                    candidates: Vec::new(),
                    winner: origin.clone(),
                });
            row.target = target.clone();
            row.winner = origin.clone();
            row.candidates.push(origin);
        }
    }
    ConflictIndex {
        revision: resolved.revision,
        loose,
        packed: packed.into_values().collect(),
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
    profile: &ProfileSnapshot,
    requirements: &[LocalRequirement],
    suppressed: &[LocalRequirement],
) -> Vec<LocalRequirementStatus> {
    let enabled: BTreeSet<_> = profile
        .members
        .iter()
        .filter(|member| member.enabled)
        .map(|member| member.mod_id)
        .collect();
    requirements
        .iter()
        .map(|&requirement| {
            let satisfied = enabled.contains(&requirement.required);
            LocalRequirementStatus {
                requirement,
                satisfied,
                warning: enabled.contains(&requirement.owner)
                    && !satisfied
                    && !suppressed.contains(&requirement),
            }
        })
        .collect()
}
