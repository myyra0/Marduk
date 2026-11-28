//! Reviewed local tool runs and generated-output promotion.
//!
//! `tool_preview` records one exact reviewed invocation: an absolute local
//! executable, its argument vector, working directory and complete environment,
//! the reviewed Data input, and the generated-output destination. It writes
//! nothing. `tool_apply` rechecks every recorded identity and path, gives the
//! tool an app-owned staging Data view, runs it once, and promotes only the
//! named artifact through the checked effect helpers. A nonzero exit, a missing
//! artifact, a stale plan, an occupied destination or a process group that is
//! still alive after the direct child exits is a typed refusal; none of them
//! publishes bytes.
//!
//! `docs/contracts/m3-local-tools.md` owns the wire behavior and the
//! argument/output rules. The tool family's pure command line lives in
//! `marduk_games::tools::xedit`.

use serde::{Deserialize, Serialize};

use super::{WireError, Workspace, outputs::OutputConflictChoice};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)] // Decoded by the frozen oracle; the Y03 handler reads them.
pub(crate) struct ToolPreviewArgs {
    pub installation_id: String,
    pub at_revision: String,
    /// Absolute path to one explicitly picked local executable.
    pub executable: String,
    /// `interactive` or `quickautoclean_all`.
    pub mode: String,
    /// Data-relative reviewed input marker the tool reads.
    pub marker: String,
    /// Approved generated-output name; the destination is app-owned.
    pub destination: String,
    pub conflict: OutputConflictChoice,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[allow(dead_code)] // Decoded by the frozen oracle; the Y03 handler reads them.
pub(crate) struct ToolApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolEnvironment {
    pub name: String,
    pub value: String,
}

/// Whether the reviewed artifact is already at the generated destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolCollision {
    Clear,
    Replace,
}

/// The reviewed effect plan. Nothing was created, run or written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolPlan {
    pub plan_id: String,
    pub mode: String,
    pub executable: String,
    /// Lowercase SHA-256 of the reviewed executable bytes.
    pub executable_sha256: String,
    /// `argv[0]` is the executable; no element is re-parsed by a shell.
    pub argv: Vec<String>,
    pub working_directory: String,
    pub environment: Vec<ToolEnvironment>,
    /// The reviewed installation Data root. The tool never receives it.
    pub data_root: String,
    pub marker: String,
    /// The app-owned Data view the tool receives through `-d:`.
    pub staging_data: String,
    pub output_root: String,
    pub artifact: String,
    pub collision: ToolCollision,
    pub profile_id: String,
    pub at: String,
}

/// What Apply published after the reviewed run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolApplied {
    pub plan_id: String,
    pub mode: String,
    pub executable: String,
    pub executable_sha256: String,
    pub argv: Vec<String>,
    pub working_directory: String,
    pub environment: Vec<ToolEnvironment>,
    pub data_root: String,
    pub marker: String,
    pub output_root: String,
    pub artifact: String,
    /// Lowercase SHA-256 of the promoted bytes.
    pub sha256: String,
    pub len: u64,
    /// False only when the app-owned staging directory could not be removed
    /// after a verified publication; the promoted output is still complete.
    pub staging_removed: bool,
}

impl Workspace {
    pub(crate) fn tool_preview(&mut self, _args: ToolPreviewArgs) -> Result<ToolPlan, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn tool_apply(&mut self, _args: ToolApplyArgs) -> Result<ToolApplied, WireError> {
        Err(super::unsupported_effect())
    }
}
