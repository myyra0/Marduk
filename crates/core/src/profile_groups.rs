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

use crate::ids::{MemberId, ModId, ProfileId, ProfileRevision};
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
    let _ = (group, members);
    unimplemented!("profile group composition is frozen but not implemented")
}
