//! Local save inventory and checked Copy/Move/Remove.
//!
//! Inventory is read-only: a missing root is reported, never created. A change
//! is reviewed against exact location and entry evidence and applied only after
//! the source and destination still match that review. Copy and Move publish a
//! verified target before any source cleanup; source removal is separate durable
//! journal state, so a crash between the two keeps the complete target and a
//! recoverable cleanup. Remove moves the entry to journal-owned staging before
//! deleting it, so a failure before the staged rename leaves the source intact.
//!
//! Discovery lives in [`marduk_games::saves`]; this module binds it to one
//! installation and profile and owns the effect plan.

use crate::{
    Code, SaveChangeApplied, SaveChangeApplyRequest, SaveChangePreview, SaveChangePreviewRequest,
    SaveEntriesRequest, SaveEntriesView, SaveLocationsView, SaveScope, WireError, Workspace,
};

impl Workspace {
    /// Discover the reviewed save roots visible to this installation/profile.
    pub(crate) fn save_locations(
        &mut self,
        scope: SaveScope,
    ) -> Result<SaveLocationsView, WireError> {
        // D01.2 skeleton: the frozen `isolated_saves` cases are the oracle for
        // this body.
        let _ = scope;
        Ok(SaveLocationsView {
            locations: Vec::new(),
        })
    }

    /// List the bounded save entries under one reviewed location.
    pub(crate) fn save_entries(
        &mut self,
        args: SaveEntriesRequest,
    ) -> Result<SaveEntriesView, WireError> {
        // D01.2 skeleton: the frozen `isolated_saves` cases are the oracle for
        // this body.
        let _ = args;
        Err(WireError::new(Code::TargetUnavailable))
    }

    /// Review local Copy/Move/Remove against exact source and destination
    /// evidence. A preview writes nothing.
    pub(crate) fn save_change_preview(
        &mut self,
        args: SaveChangePreviewRequest,
    ) -> Result<SaveChangePreview, WireError> {
        // D01.2 skeleton: the frozen `isolated_saves` cases are the oracle for
        // this body.
        let _ = args;
        Err(WireError::new(Code::TargetUnavailable))
    }

    /// Apply one reviewed save change. Only entries in that review are touched.
    pub(crate) fn save_change_apply(
        &mut self,
        args: SaveChangeApplyRequest,
    ) -> Result<SaveChangeApplied, WireError> {
        // D01.2 skeleton: the frozen `isolated_saves` cases are the oracle for
        // this body.
        let _ = args;
        Err(WireError::new(Code::TargetUnavailable))
    }
}
