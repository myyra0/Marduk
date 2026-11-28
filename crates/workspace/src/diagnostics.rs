//! Local support diagnostics: one immutable, reviewed snapshot.
//!
//! `support_snapshot` renders bounded redacted UTF-8 text from allowlisted
//! system facts, workspace counts and the tail of the active session log. A
//! later append, rotation or view filter never changes a snapshot that was
//! already returned: local export and native clipboard Copy use the stored
//! bytes. `support_export_preview` binds one snapshot id and a normalized
//! destination; `support_export_apply` publishes exactly the reviewed bytes and
//! refuses a destination whose identity changed after review. `support_clear`
//! removes only inactive manager-owned session logs, never the active writer,
//! the recovery journal or a lookalike user file.
//!
//! Contract: `docs/contracts/support-diagnostics.md` (M3-A03 frozen local
//! slice). This skeleton freezes the wire vocabulary and limits; the handlers
//! are implemented by the task that follows the frozen oracle in
//! `tests/support_diagnostics.rs`.

use crate::{
    Code, SupportClearResult, SupportExportApplyRequest, SupportExportPreview,
    SupportExportPreviewRequest, SupportExported, SupportSnapshot, WireError, Workspace,
};

/// Largest session-log tail a snapshot includes, in bytes.
pub const SUPPORT_LOG_TAIL_BYTES: usize = 64 * 1024;
/// Largest final snapshot payload, in bytes. The truncation notice is counted
/// inside this cap, as it is inside the log-tail budget.
pub const SUPPORT_SNAPSHOT_BYTES: usize = 128 * 1024;
/// How many reviewed snapshots stay addressable for export. A refresh always
/// creates a new id; the oldest evicted id is a stale plan.
pub const SUPPORT_SNAPSHOTS_KEPT: usize = 8;

impl Workspace {
    /// Render and store one immutable snapshot.
    pub(crate) fn support_snapshot(&mut self) -> Result<SupportSnapshot, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// Bind one stored snapshot to a normalized export destination.
    pub(crate) fn support_export_preview(
        &mut self,
        _args: SupportExportPreviewRequest,
    ) -> Result<SupportExportPreview, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// Publish the exact reviewed bytes to the reviewed destination.
    pub(crate) fn support_export_apply(
        &mut self,
        _args: SupportExportApplyRequest,
    ) -> Result<SupportExported, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// Remove inactive manager-owned session logs; never the active writer.
    pub(crate) fn support_clear(&mut self) -> Result<SupportClearResult, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }
}
