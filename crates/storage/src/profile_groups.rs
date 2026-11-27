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

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::targets::RelativePath;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::library::{ProfileHeaderRecord, ProfileViewRecord};
use crate::profile_files::ProfileFileError;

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

/// A member-owned input, relative to the registered source profile directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupAdoptionSource {
    pub profile: ProfileId,
    pub path: RelativePath,
}

/// A reviewed candidate or durable receipt. The target is relative to the
/// group profile directory, not the installation or any live settings root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupAdoption {
    pub source: GroupAdoptionSource,
    pub target: RelativePath,
}

/// The checked group settings state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupSettingsStatus {
    /// Opaque seal of the group-owned settings state.
    pub at: String,
    /// A publication still needs reconciliation.
    pub pending: bool,
    /// Committed adoptions, including targets later deleted by the user.
    pub receipts: Vec<GroupAdoption>,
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
    /// Opaque digest of every reviewed field above, so a plan whose scope or
    /// row metadata changed after review is refused rather than applied.
    pub(crate) scope: PlanScope,
}

/// The reviewed plan's own fingerprint. Opaque; compare it, never derive scope
/// from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanScope([u8; 32]);

impl PlanScope {
    pub(crate) const ZERO: Self = Self([0u8; 32]);
}

/// Recompute the fingerprint of a plan's reviewed fields (everything except the
/// stored fingerprint itself).
pub(crate) fn reviewed_scope(plan: &ProfileTransferPlan) -> PlanScope {
    let mut hasher = Sha256::new();
    hasher.update(b"marduk-profile-transfer-plan-v1");
    hasher.update([match plan.kind {
        ProfileTransferKind::Link => 0,
        ProfileTransferKind::Copy => 1,
        ProfileTransferKind::Move {
            method: MoveMethod::Link,
        } => 2,
        ProfileTransferKind::Move {
            method: MoveMethod::Copy,
        } => 3,
    }]);
    hasher.update(plan.source_profile.to_le_bytes());
    hasher.update(plan.source_member.to_le_bytes());
    hasher.update(plan.source_revision.as_bytes());
    hasher.update(plan.source_mod.to_le_bytes());
    hasher.update(plan.target_profile.to_le_bytes());
    hash_text(&mut hasher, &plan.target_at);
    match plan.before_member {
        None => hasher.update([0u8]),
        Some(member) => {
            hasher.update([1u8]);
            hasher.update(member.to_le_bytes());
        }
    }
    hash_text(&mut hasher, &plan.name);
    hasher.update([u8::from(plan.enabled)]);
    hash_text(&mut hasher, &plan.notes);
    hash_text(&mut hasher, &plan.url);
    hasher.update((plan.properties.len() as u64).to_le_bytes());
    for (key, value) in &plan.properties {
        hash_text(&mut hasher, key);
        hash_text(&mut hasher, value);
    }
    PlanScope(hasher.finalize().into())
}

fn hash_text(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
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

/// Fault injection points for the transfer publication oracle.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferBoundary {
    CopyFileWritten,
    /// After the first byte of a new receipt, before the rest is written.
    FirstReceiptWriteStarted,
    /// Immediately after writing target membership, before any post-write receipt update.
    TargetPublished,
    BeforeSourceRemoval,
    /// Immediately after writing source membership, before receipt cleanup.
    SourceRemoved,
}

/// The parsed `group.toml`: ordered members plus excluded row identities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct GroupDocument {
    pub members: Vec<u64>,
    pub exclusions: Vec<GroupMemberKeyRecord>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GroupToml {
    #[serde(default)]
    members: Vec<MemberToml>,
    #[serde(default)]
    exclusions: Vec<ExclusionToml>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemberToml {
    profile_id: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExclusionToml {
    profile_id: u64,
    member_id: u64,
}

fn invalid_document(path: &Path) -> ProfileFileError {
    ProfileFileError::InvalidProfileFile {
        path: path.to_path_buf(),
    }
}

pub(crate) fn render_group(document: &GroupDocument) -> Vec<u8> {
    let doc = GroupToml {
        members: document
            .members
            .iter()
            .map(|profile_id| MemberToml {
                profile_id: *profile_id,
            })
            .collect(),
        exclusions: document
            .exclusions
            .iter()
            .map(|key| ExclusionToml {
                profile_id: key.profile_id,
                member_id: key.member_id,
            })
            .collect(),
    };
    toml::to_string(&doc)
        .expect("a group document is representable in TOML")
        .into_bytes()
}

pub(crate) fn parse_group(bytes: &[u8], path: &Path) -> Result<GroupDocument, ProfileFileError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid_document(path))?;
    let doc: GroupToml = toml::from_str(text).map_err(|_| invalid_document(path))?;
    let mut seen = BTreeSet::new();
    let mut members = Vec::with_capacity(doc.members.len());
    for member in doc.members {
        if member.profile_id == 0 || !seen.insert(member.profile_id) {
            return Err(invalid_document(path));
        }
        members.push(member.profile_id);
    }
    let mut exclusions = Vec::with_capacity(doc.exclusions.len());
    for exclusion in doc.exclusions {
        if exclusion.profile_id == 0 || exclusion.member_id == 0 {
            return Err(invalid_document(path));
        }
        exclusions.push(GroupMemberKeyRecord {
            profile_id: exclusion.profile_id,
            member_id: exclusion.member_id,
        });
    }
    Ok(GroupDocument {
        members,
        exclusions,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingToml {
    #[serde(default)]
    pending: Vec<PendingTomlEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PendingTomlEntry {
    source_profile: u64,
    source_member: u64,
    source_revision: String,
    target_profile: u64,
    target_member: u64,
    target_mod: u64,
}

/// One record per target directory, in creation order.
pub(crate) fn render_pending(records: &[PendingTransfer]) -> Vec<u8> {
    let doc = PendingToml {
        pending: records
            .iter()
            .map(|record| PendingTomlEntry {
                source_profile: record.source_profile,
                source_member: record.source_member,
                source_revision: record.source_revision.to_hex(),
                target_profile: record.target_profile,
                target_member: record.target_member,
                target_mod: record.target_mod,
            })
            .collect(),
    };
    toml::to_string(&doc)
        .expect("a pending transfer document is representable in TOML")
        .into_bytes()
}

pub(crate) fn parse_pending(
    bytes: &[u8],
    path: &Path,
) -> Result<Vec<PendingTransfer>, ProfileFileError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid_document(path))?;
    let doc: PendingToml = toml::from_str(text).map_err(|_| invalid_document(path))?;
    let mut records = Vec::with_capacity(doc.pending.len());
    for entry in doc.pending {
        if entry.source_profile == 0
            || entry.source_member == 0
            || entry.target_profile == 0
            || entry.target_member == 0
            || entry.target_mod == 0
        {
            return Err(invalid_document(path));
        }
        let source_revision = ProfileRevision::parse_hex(&entry.source_revision)
            .ok_or_else(|| invalid_document(path))?;
        records.push(PendingTransfer {
            source_profile: entry.source_profile,
            source_member: entry.source_member,
            source_revision,
            target_profile: entry.target_profile,
            target_member: entry.target_member,
            target_mod: entry.target_mod,
        });
    }
    Ok(records)
}
