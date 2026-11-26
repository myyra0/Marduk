//! Ordered profile groups: pure composition of member profiles.
//!
//! A group is one profile identity ([`GroupSpec::group`]) plus an ordered list
//! of normal member profiles from the same installation. The group owns its
//! writable settings and generated outputs; member rows are read-only inputs.
//!
//! Composition is pure. The caller supplies each member profile's checked rows,
//! file inventory and content token; nothing here reads a document, a folder or
//! a database. This module freezes the composition rules:
//!
//! - Exclusions are applied before any merge.
//! - One shared `ModId` contributes one merged row, placed at the first enabled
//!   occurrence in declared profile/row order, or at the first listed occurrence
//!   when every occurrence is disabled. Further rows for that `ModId` inside the
//!   same profile stay separately identifiable.
//! - Distinct `ModId`s never collapse because their display names match.
//! - A row whose owner folder is unavailable stays visible with
//!   [`GroupEntryStatus::Missing`] instead of disappearing.
//! - Every ordered member must supply a source and a non-zero token, and no
//!   source may be foreign or duplicated.

use std::collections::{BTreeMap, BTreeSet};

use sha2::{Digest, Sha256};

use crate::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use crate::resolve::CanonicalTarget;
use crate::targets::TargetFile;

/// One row's identity across profiles: the profile and the row inside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupMemberKey {
    pub profile: ProfileId,
    pub member: MemberId,
}

/// The frozen group description. Member profiles keep their declared order;
/// exclusions name rows by stable identity, never by display name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSpec {
    /// The group profile's own identity.
    pub group: ProfileId,
    /// Ordered normal profiles of one installation. Unique, never the group.
    pub members: Vec<ProfileId>,
    /// Rows removed before any merge.
    pub exclusions: Vec<GroupMemberKey>,
}

/// One ordered member profile's checked composition input.
#[derive(Clone, Debug)]
pub struct GroupSource {
    pub profile: ProfileId,
    /// The member profile's content token at the reviewed revision.
    pub revision: ProfileRevision,
    /// Rows in that profile's own order.
    pub rows: Vec<GroupRow>,
}

/// One member row plus the inventory its owner folder supplied.
#[derive(Clone, Debug)]
pub struct GroupRow {
    pub member: MemberId,
    pub mod_id: ModId,
    pub name: String,
    pub enabled: bool,
    /// Whether the row's registered mod folder was readable for this review.
    pub available: bool,
    pub files: Vec<TargetFile>,
}

/// The visible state of one composed entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupEntryStatus {
    /// Enabled with an available owner folder.
    Active,
    /// Disabled by every occurrence.
    Disabled,
    /// Enabled but the owner folder is unavailable: a visible blocker.
    Missing,
}

/// One effective row in the merged group order.
#[derive(Clone, Debug)]
pub struct GroupEntry {
    /// The originating profile and row.
    pub owner: GroupMemberKey,
    pub mod_id: ModId,
    pub name: String,
    pub status: GroupEntryStatus,
    pub files: Vec<TargetFile>,
}

/// The entry that wins one canonical target after the merge.
#[derive(Clone, Debug)]
pub struct GroupWinner {
    pub target: TargetFile,
    pub owner: GroupMemberKey,
}

/// A generation digest over the group spec and every member token, so a caller
/// can tell whether the reviewed inputs are still the ones it saw. Opaque;
/// compare it, never derive membership from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupDigest([u8; 32]);

impl GroupDigest {
    pub const ZERO: Self = Self([0u8; 32]);

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Lowercase hex, the only wire spelling.
    pub fn to_hex(self) -> String {
        let mut output = String::with_capacity(64);
        for byte in self.0 {
            use std::fmt::Write as _;
            write!(&mut output, "{byte:02x}").expect("writing to a string cannot fail");
        }
        output
    }
}

/// The composed group: effective rows in merged order, the winning entry for
/// each canonical target, and the reviewed-input digest.
#[derive(Clone, Debug)]
pub struct GroupView {
    pub group: ProfileId,
    pub entries: Vec<GroupEntry>,
    pub winners: Vec<GroupWinner>,
    pub digest: GroupDigest,
}

/// A refused composition. Every variant is decided before any row is merged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupError {
    /// A member profile names the group itself.
    NestedGroup { profile: ProfileId },
    /// The spec lists one member profile more than once.
    DuplicateMember { profile: ProfileId },
    /// An exclusion names a profile that is not an ordered member.
    ForeignExclusion { key: GroupMemberKey },
    /// A supplied source is not one of the spec's ordered members.
    ForeignSource { profile: ProfileId },
    /// Two supplied sources claim the same member profile.
    DuplicateSource { profile: ProfileId },
    /// An ordered member has no supplied source.
    MissingSource { profile: ProfileId },
    /// A supplied source carries no usable content token.
    MissingToken { profile: ProfileId },
    /// One source lists the same row identity twice.
    DuplicateRow { key: GroupMemberKey },
}

/// Compose one group from checked member sources.
///
/// See the module documentation for the merge and ordering rules. Returns a
/// [`GroupError`] before merging when the spec or sources are not one complete,
/// unique, non-nested set of member profiles.
pub fn compose_group(group: &GroupSpec, members: &[GroupSource]) -> Result<GroupView, GroupError> {
    let mut declared = BTreeSet::new();
    for profile in &group.members {
        if *profile == group.group {
            return Err(GroupError::NestedGroup { profile: *profile });
        }
        if !declared.insert(*profile) {
            return Err(GroupError::DuplicateMember { profile: *profile });
        }
    }
    for key in &group.exclusions {
        if !declared.contains(&key.profile) {
            return Err(GroupError::ForeignExclusion { key: *key });
        }
    }

    // Index supplied sources by profile, refusing anything outside the declared
    // members or supplied twice, before any row is looked at.
    let mut by_profile: BTreeMap<ProfileId, usize> = BTreeMap::new();
    for (index, source) in members.iter().enumerate() {
        if !declared.contains(&source.profile) {
            return Err(GroupError::ForeignSource {
                profile: source.profile,
            });
        }
        if by_profile.insert(source.profile, index).is_some() {
            return Err(GroupError::DuplicateSource {
                profile: source.profile,
            });
        }
    }
    let zero = ProfileRevision::from_bytes([0u8; 32]);
    for profile in &group.members {
        let index = by_profile
            .get(profile)
            .ok_or(GroupError::MissingSource { profile: *profile })?;
        if members[*index].revision == zero {
            return Err(GroupError::MissingToken { profile: *profile });
        }
    }

    // Exclusions are removed before merging, then every remaining row is placed
    // in declared profile order and its own document order.
    let excluded: BTreeSet<GroupMemberKey> = group.exclusions.iter().copied().collect();
    let mut placed = Vec::new();
    let mut identities = BTreeSet::new();
    for profile in &group.members {
        let source = &members[by_profile[profile]];
        for row in &source.rows {
            let key = GroupMemberKey {
                profile: *profile,
                member: row.member,
            };
            if excluded.contains(&key) {
                continue;
            }
            if !identities.insert(key) {
                return Err(GroupError::DuplicateRow { key });
            }
            placed.push((key, row));
        }
    }

    // One merged row per ModId. Its owner is the first enabled occurrence in
    // placement order, or the first listed occurrence when all are disabled.
    let mut primary: BTreeMap<ModId, (GroupMemberKey, bool)> = BTreeMap::new();
    for (key, row) in &placed {
        let replace = match primary.get(&row.mod_id) {
            None => true,
            Some((_, enabled)) => !*enabled && row.enabled,
        };
        if replace {
            primary.insert(row.mod_id, (*key, row.enabled));
        }
    }

    let mut entries = Vec::with_capacity(placed.len());
    let mut occurrences: BTreeMap<(ModId, ProfileId), usize> = BTreeMap::new();
    for (key, row) in &placed {
        *occurrences.entry((row.mod_id, key.profile)).or_default() += 1;
    }
    for (key, row) in &placed {
        let (owner, owner_enabled) = primary[&row.mod_id];
        let is_owner = *key == owner;
        // A losing profile folds its single occurrence into the merged row. If
        // it lists the ModId more than once, every row stays addressable rather
        // than hiding one behind the merge.
        let losing_duplicate = !is_owner
            && key.profile != owner.profile
            && occurrences[&(row.mod_id, key.profile)] > 1;
        if !is_owner && key.profile != owner.profile && !losing_duplicate {
            continue;
        }
        let enabled = if is_owner { owner_enabled } else { row.enabled };
        let status = if !enabled {
            GroupEntryStatus::Disabled
        } else if !row.available {
            GroupEntryStatus::Missing
        } else {
            GroupEntryStatus::Active
        };
        entries.push(GroupEntry {
            owner: *key,
            mod_id: row.mod_id,
            name: row.name.clone(),
            status,
            files: row.files.clone(),
        });
    }

    // Only an enabled, present entry can claim a target; the last eligible one
    // in merged order wins, as with ordinary profile order. The canonical key is
    // shared with the file resolver, so case aliases collapse to one winner
    // while the winning spelling is preserved.
    let mut winners: BTreeMap<CanonicalTarget, GroupWinner> = BTreeMap::new();
    for entry in &entries {
        if entry.status != GroupEntryStatus::Active {
            continue;
        }
        for file in &entry.files {
            winners.insert(
                CanonicalTarget::of(file),
                GroupWinner {
                    target: file.clone(),
                    owner: entry.owner,
                },
            );
        }
    }

    Ok(GroupView {
        group: group.group,
        entries,
        winners: winners.into_values().collect(),
        digest: group_digest(group, members),
    })
}

/// A digest over the group spec and every ordered member's content token.
/// Display text, row metadata and inventory never contribute: a rename or a
/// reorder inside one unchanged document keeps the same reviewed generation.
fn group_digest(group: &GroupSpec, members: &[GroupSource]) -> GroupDigest {
    let mut by_profile: BTreeMap<ProfileId, &GroupSource> = BTreeMap::new();
    for source in members {
        by_profile.insert(source.profile, source);
    }
    let mut hasher = Sha256::new();
    hasher.update(b"marduk-profile-group-v1");
    hasher.update([0u8]);
    hasher.update(group.group.get().to_le_bytes());
    hasher.update((group.members.len() as u64).to_le_bytes());
    for profile in &group.members {
        hasher.update(profile.get().to_le_bytes());
        let revision = by_profile
            .get(profile)
            .map(|source| source.revision)
            .unwrap_or(ProfileRevision::from_bytes([0u8; 32]));
        hasher.update(revision.as_bytes());
    }
    let mut exclusions: Vec<GroupMemberKey> = group.exclusions.clone();
    exclusions.sort();
    exclusions.dedup();
    hasher.update((exclusions.len() as u64).to_le_bytes());
    for key in exclusions {
        hasher.update(key.profile.get().to_le_bytes());
        hasher.update(key.member.get().to_le_bytes());
    }
    GroupDigest::from_bytes(hasher.finalize().into())
}
