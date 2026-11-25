//! Ordered profile membership snapshot. The vector is low to high priority.

use crate::ids::{MemberId, ModId, ProfileId, ProfileRevision};

#[derive(Clone, Debug)]
pub struct ProfileSnapshot {
    pub id: ProfileId,
    pub revision: ProfileRevision,
    pub members: Vec<ProfileMember>,
}

#[derive(Clone, Debug)]
pub struct ProfileMember {
    pub id: MemberId,
    /// The shared editable folder this row deploys from.
    pub mod_id: ModId,
    pub enabled: bool,
}
