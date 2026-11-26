//! Ordered profile groups and linked/copied/moved rows: the frozen storage
//! surface.
//!
//! A group is a normal profile registration plus an additive
//! `profiles/<groupId>/group.toml` document. Presence of that document is what
//! makes a registered profile a group; the `profiles` table gains no column and
//! no schema version. The document is the authority for the ordered member
//! profiles and the row exclusions:
//!
//! ```toml
//! [[members]]
//! profile_id = 7
//!
//! [[exclusions]]
//! profile_id = 7
//! member_id = 42
//! ```
//!
//! `group.toml` is written through the same checked sibling replacement as the
//! other profile documents, so a refused or uncertain edit keeps the previous
//! bytes. A group owns its writable settings and generated outputs; it never
//! owns member rows.
//!
//! A Move that commits its target row and cannot yet remove the source row
//! leaves one record at `profiles/<targetProfileId>/pending-transfer.toml`:
//! source profile/row, the reviewed source revision, and the committed target
//! row and mod identity. The record is written before source removal, so a cut
//! between the two steps is recoverable from exact registered membership. It is
//! never a second copy instruction: if the recorded target row is absent, the
//! record is reconciled away and the caller re-reviews.

use std::collections::BTreeMap;

use marduk_core::ids::ProfileRevision;

use crate::library::{ProfileHeaderRecord, ProfileViewRecord};

/// One excluded row, by stable identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupMemberKeyRecord {
    pub profile_id: u64,
    pub member_id: u64,
}

/// A group profile's registration and its `group.toml` content.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupRecord {
    pub header: ProfileHeaderRecord,
    /// SHA-256 of the exact `group.toml` bytes, an opaque caller token.
    pub group_at: String,
    /// Ordered normal member profiles of this installation.
    pub members: Vec<u64>,
    pub exclusions: Vec<GroupMemberKeyRecord>,
}

/// How a Move carries the shared payload into the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveMethod {
    /// Add a row sharing the exact `ModId`.
    Link,
    /// Allocate a fresh `ModId` and a checked copied folder first.
    Copy,
}

/// The reviewed row operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileTransferKind {
    /// A new row sharing the exact source `ModId`; no bytes are copied.
    Link,
    /// A new `ModId` whose checked copy is published before the row.
    Copy,
    Move {
        method: MoveMethod,
    },
}

/// The caller's transfer request, before any read is trusted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileTransferRequest {
    pub kind: ProfileTransferKind,
    pub source_profile: u64,
    pub source_member: u64,
    pub target_profile: u64,
    /// Reviewed placement: insert before this target member, or append.
    pub before_member: Option<u64>,
}

/// One reviewed transfer. Apply refuses the plan when either profile no longer
/// matches the reviewed tokens, so it never acts on a changed row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileTransferPlan {
    pub kind: ProfileTransferKind,
    pub source_profile: u64,
    pub source_member: u64,
    /// The source `modlist.toml` token at review.
    pub source_revision: ProfileRevision,
    pub source_mod: u64,
    pub target_profile: u64,
    /// The target `modlist.toml` token at review.
    pub target_at: String,
    pub before_member: Option<u64>,
    /// Reviewed row metadata, copied once at review.
    pub name: String,
    pub enabled: bool,
    pub notes: String,
    pub url: String,
    pub properties: BTreeMap<String, String>,
}

/// A target row that is committed while its Move source row is still present.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTransfer {
    pub source_profile: u64,
    pub source_member: u64,
    /// The exact source token the removal was reviewed against.
    pub source_revision: ProfileRevision,
    pub target_profile: u64,
    pub target_member: u64,
    pub target_mod: u64,
}

/// The result of applying one reviewed transfer.
#[derive(Clone, Debug)]
pub enum TransferApply {
    /// Every part of the requested operation completed.
    Complete(ProfileViewRecord),
    /// The target row is published; the source row is still present and the
    /// durable [`PendingTransfer`] names it. `finish_profile_transfer` removes
    /// the source row, or refuses with `StalePlan` when its token changed.
    TargetCommittedSourcePending(PendingTransfer),
}
