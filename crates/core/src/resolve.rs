//! Pure priority resolution over synthetic manifests. No filesystem, archive or
//! network access: inputs are normalized logical targets, output is a plan.

use std::collections::{BTreeMap, BTreeSet};

use crate::ids::{MemberId, ModId, ProfileRevision};
use crate::profiles::ProfileSnapshot;
use crate::root_identity::RootIdentity;
use crate::targets::{RelativePath, TargetFile};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteReason {
    ModFile,
    ProfileSettings,
    ReviewedGameRootFile,
}

/// An exact permission supplied by the trusted route reviewer, not by a client.
#[derive(Clone, Debug)]
pub struct ReviewedRoute {
    pub target: TargetFile,
    pub reason: RouteReason,
}

/// Read-only native comparison evidence, starting at the deepest existing
/// directory. The adapter supplies the remaining component comparison keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeTarget {
    pub directory: RootIdentity,
    pub comparison_tail: RelativePath,
}

#[derive(Clone, Debug)]
pub struct RootIntent {
    pub target: TargetFile,
    pub reason: RouteReason,
    pub native: NativeTarget,
}

impl PartialEq for RootIntent {
    fn eq(&self, other: &Self) -> bool {
        self.target.root == other.target.root
            && self.target.relative == other.target.relative
            && self.reason == other.reason
            && self.native == other.native
    }
}

impl Eq for RootIntent {}

#[derive(Clone, Debug)]
pub struct ResolvedInputs {
    /// One manifest per registered mod folder, keyed by the shared mod identity.
    pub manifests: BTreeMap<ModId, Vec<TargetFile>>,
    /// Deterministic seal over every reviewed mod ID and relative path spelling.
    ///
    /// The live folder reader supplies it; a synthetic port that has no live
    /// inventory leaves it `None`. A plan records the seal it reviewed and
    /// refuses an Apply whose inventory no longer produces it.
    pub inventory: Option<[u8; 32]>,
}

#[derive(Debug)]
pub struct ResolvedFiles {
    pub revision: ProfileRevision,
    pub entries: Vec<ResolvedEntry>,
}

impl ResolvedFiles {
    /// Merge entries that share a canonical `(root, lowercase_relative)` after
    /// behaviour route overrides, resolving winners by profile member priority.
    ///
    /// Within the same member, an un-overridden entry wins over an overridden
    /// one so dual-branch mods keep their native target. Single entries keep
    /// their existing `FileOverride` winner untouched.
    pub fn merge_retargeted(
        &mut self,
        profile: &ProfileSnapshot,
        was_overridden: &[bool],
    ) -> Result<(), ResolveError> {
        let priority: BTreeMap<MemberId, usize> = profile
            .members
            .iter()
            .enumerate()
            .map(|(index, member)| (member.id, index))
            .collect();

        let mut buckets: BTreeMap<CanonicalTarget, Vec<(ResolvedEntry, bool)>> = BTreeMap::new();
        for (index, entry) in self.entries.drain(..).enumerate() {
            let overridden = was_overridden.get(index).copied().unwrap_or(false);
            buckets
                .entry(CanonicalTarget::of(&entry.target))
                .or_default()
                .push((entry, overridden));
        }

        let mut merged_groups: BTreeMap<CanonicalTarget, ResolvedEntry> = BTreeMap::new();
        for (key, mut bucket) in buckets {
            if bucket.len() == 1 {
                merged_groups.insert(key, bucket.pop().unwrap().0);
                continue;
            }
            let mut ranked: Vec<((usize, bool), TargetFile, FileCandidate)> = Vec::new();
            for (entry, overridden) in bucket {
                let target = entry.target;
                for candidate in entry.candidates {
                    let member_rank = priority.get(&candidate.member).copied().unwrap_or(0);
                    ranked.push(((member_rank, !overridden), target.clone(), candidate));
                }
            }
            ranked.sort_by(|left, right| left.0.cmp(&right.0));

            let mut deduped: Vec<(TargetFile, FileCandidate)> = Vec::with_capacity(ranked.len());
            for (_, target, candidate) in ranked {
                if deduped
                    .last()
                    .is_some_and(|(_, prev)| prev.member == candidate.member)
                {
                    deduped.pop();
                }
                deduped.push((target, candidate));
            }

            let winning_target = deduped
                .last()
                .expect("merged bucket is non-empty")
                .0
                .clone();
            let candidates: Vec<FileCandidate> = deduped
                .into_iter()
                .map(|(_, candidate)| candidate)
                .collect();
            let winner = candidates.len() - 1;
            merged_groups.insert(
                key,
                ResolvedEntry {
                    target: winning_target,
                    candidates,
                    winner,
                },
            );
        }

        for (key, group) in &merged_groups {
            for depth in 0..key.components.len() {
                if let Some(ancestor) = merged_groups.get(&key.ancestor(depth)) {
                    return Err(ResolveError::ConflictingTargetShape {
                        first: ancestor.target.clone(),
                        second: group.target.clone(),
                    });
                }
            }
        }

        self.entries = merged_groups.into_values().collect();
        Ok(())
    }
}

#[derive(Debug)]
pub struct ResolvedEntry {
    pub target: TargetFile,
    pub candidates: Vec<FileCandidate>,
    winner: usize,
}

impl ResolvedEntry {
    pub fn winner(&self) -> Option<&FileCandidate> {
        self.candidates.get(self.winner)
    }

    pub fn winner_mut(&mut self) -> Option<&mut FileCandidate> {
        self.candidates.get_mut(self.winner)
    }
}

#[derive(Debug)]
pub struct FileCandidate {
    pub member: MemberId,
    pub mod_id: ModId,
    pub input: TargetFile,
}

#[derive(Debug)]
pub enum ResolveError {
    DuplicateMember(MemberId),
    MissingManifest(ModId),
    AliasedEntries {
        mod_id: ModId,
        first: TargetFile,
        second: TargetFile,
    },
    ConflictingTargetShape {
        first: TargetFile,
        second: TargetFile,
    },
}

#[derive(Clone, Debug)]
pub struct FileOverride {
    /// Logical destination; the exact source spelling below identifies the candidate.
    pub target: TargetFile,
    pub member: MemberId,
    pub mod_id: ModId,
    pub source: RelativePath,
}

#[derive(Debug)]
pub enum FileResolutionError {
    Resolve(ResolveError),
    IneligibleOverride { index: usize },
}

/// One enabled member's exact loose contribution to omit.
pub type FileExclusion = (MemberId, ModId, TargetFile);

pub fn resolve_files_with_overrides(
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    overrides: &[FileOverride],
) -> Result<ResolvedFiles, FileResolutionError> {
    resolve_files_with_rules(profile, inputs, overrides, &[], |_| false)
}

pub fn resolve_files_with_rules(
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    overrides: &[FileOverride],
    exclusions: &[FileExclusion],
    blocked: impl Fn(&TargetFile) -> bool,
) -> Result<ResolvedFiles, FileResolutionError> {
    let mut resolved = resolve_eligible(profile, inputs, |member, mod_id, target| {
        !blocked(target)
            && !exclusions.iter().any(|(owner, installed, file)| {
                (*owner, *installed) == (member, mod_id)
                    && file.root == target.root
                    && file.relative == target.relative
            })
    })
    .map_err(FileResolutionError::Resolve)?;
    resolved.apply_overrides(overrides)?;
    Ok(resolved)
}

impl ResolvedFiles {
    pub fn apply_overrides(
        &mut self,
        overrides: &[FileOverride],
    ) -> Result<(), FileResolutionError> {
        let mut seen = BTreeSet::new();
        for (index, choice) in overrides.iter().enumerate() {
            let refused = FileResolutionError::IneligibleOverride { index };
            let key = CanonicalTarget::of(&choice.target);
            let entry_index = self
                .entries
                .binary_search_by(|entry| CanonicalTarget::of(&entry.target).cmp(&key))
                .map_err(|_| FileResolutionError::IneligibleOverride { index })?;
            if !seen.insert(entry_index) {
                return Err(refused);
            }
            let entry = &mut self.entries[entry_index];
            let winner = entry
                .candidates
                .iter()
                .position(|candidate| {
                    candidate.member == choice.member
                        && candidate.mod_id == choice.mod_id
                        && candidate.input.relative == choice.source
                })
                .ok_or(refused)?;
            entry.winner = winner;
            let source = &entry.candidates[winner].input;
            if CanonicalTarget::of(source) == key {
                entry.target = source.clone();
            }
        }
        Ok(())
    }
}

/// Canonical comparison identity: root role plus ASCII-lowercased components.
/// It is not a native filesystem identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CanonicalTarget {
    root: u8,
    components: Vec<String>,
}

impl CanonicalTarget {
    pub(crate) fn of(target: &TargetFile) -> Self {
        Self {
            root: target.root.canonical_key(),
            components: target
                .relative
                .as_str()
                .split('/')
                .map(str::to_ascii_lowercase)
                .collect(),
        }
    }

    fn ancestor(&self, depth: usize) -> Self {
        Self {
            root: self.root,
            components: self.components[..depth].to_vec(),
        }
    }
}

struct Group {
    target: TargetFile,
    candidates: Vec<FileCandidate>,
}

pub fn resolve_files(
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
) -> Result<ResolvedFiles, ResolveError> {
    resolve_eligible(profile, inputs, |_, _, _| true)
}

fn resolve_eligible(
    profile: &ProfileSnapshot,
    inputs: &ResolvedInputs,
    eligible: impl Fn(MemberId, ModId, &TargetFile) -> bool,
) -> Result<ResolvedFiles, ResolveError> {
    let mut seen = BTreeSet::new();
    for member in &profile.members {
        if !seen.insert(member.id) {
            return Err(ResolveError::DuplicateMember(member.id));
        }
    }

    // Manifest presence is membership validation: check every enabled member in
    // profile order before any per-manifest file-entry validation.
    let mut manifests = Vec::new();
    for member in profile.members.iter().filter(|member| member.enabled) {
        let manifest = inputs
            .manifests
            .get(&member.mod_id)
            .ok_or(ResolveError::MissingManifest(member.mod_id))?;
        manifests.push((member, manifest));
    }

    let mut aliases_checked = BTreeSet::new();
    for (member, manifest) in &manifests {
        if !aliases_checked.insert(member.mod_id) {
            continue;
        }
        let mut firsts: BTreeMap<CanonicalTarget, TargetFile> = BTreeMap::new();
        for target in *manifest {
            let key = CanonicalTarget::of(target);
            if let Some(first) = firsts.get(&key) {
                return Err(ResolveError::AliasedEntries {
                    mod_id: member.mod_id,
                    first: first.clone(),
                    second: target.clone(),
                });
            }
            firsts.insert(key, target.clone());
        }
    }

    let mut groups: BTreeMap<CanonicalTarget, Group> = BTreeMap::new();
    for (member, manifest) in &manifests {
        for target in *manifest {
            if !eligible(member.id, member.mod_id, target) {
                continue;
            }
            let key = CanonicalTarget::of(target);
            let group = groups.entry(key).or_insert_with(|| Group {
                target: target.clone(),
                candidates: Vec::new(),
            });
            group.target = target.clone();
            group.candidates.push(FileCandidate {
                member: member.id,
                mod_id: member.mod_id,
                input: target.clone(),
            });
        }
    }

    for (key, group) in &groups {
        for depth in 0..key.components.len() {
            if let Some(ancestor) = groups.get(&key.ancestor(depth)) {
                return Err(ResolveError::ConflictingTargetShape {
                    first: ancestor.target.clone(),
                    second: group.target.clone(),
                });
            }
        }
    }

    Ok(ResolvedFiles {
        revision: profile.revision,
        entries: groups
            .into_iter()
            .map(|(_, group)| ResolvedEntry {
                target: group.target,
                winner: group.candidates.len() - 1,
                candidates: group.candidates,
            })
            .collect(),
    })
}
