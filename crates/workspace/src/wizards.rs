//! Reviewed local wizard installation from a previously supplied artifact.
//!
//! Preview binds one exact declared release, the absolute supplied artifact
//! directory, every regular file's size and digest, and the reviewed
//! input-to-output map. Apply revalidates all of it, stages verified app-owned
//! copies, publishes only the mapped targets through checked effects, rolls
//! back the effects it already published when one fails, and leaves an exactly
//! installed version untouched.
//!
//! This module owns no download, shell or process route. `docs/contracts/
//! m3-local-wizards.md` owns the wire behavior; the release table lives in
//! `marduk_games::tools::skse64`. The oracle for the packet is
//! `crates/workspace/tests/m3_local_wizard.rs`; the executor is implemented by
//! the owning execution task.

use serde::{Deserialize, Serialize};

use marduk_games::tools::skse64;

use super::{Code, Role, WireError, Workspace};

// The fields are decoded and frozen by the oracle; the executor reads them.
#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalWizardPreviewArgs {
    pub installation_id: String,
    pub at_revision: String,
    /// The exact wizard token, such as `skse64`.
    pub wizard: String,
    /// Absolute directory of previously supplied artifact files.
    pub artifact: String,
    /// Declared release version.
    pub version: String,
    /// Declared release distribution, such as `steam` or `gog`.
    pub distribution: String,
}

// The fields are decoded and frozen by the oracle; the executor reads them.
#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LocalWizardApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

/// One supplied regular file as it was observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWizardArtifactEntry {
    /// Artifact-root-relative spelling.
    pub path: String,
    pub len: u64,
    /// Lowercase SHA-256 of the supplied bytes.
    pub sha256: String,
}

/// One reviewed input-to-output effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWizardFile {
    pub role: Role,
    /// Artifact-root-relative source spelling.
    pub source: String,
    /// Role-relative destination spelling.
    pub target: String,
    pub len: u64,
    pub sha256: String,
}

/// What the reviewed destinations held when Preview observed them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalWizardState {
    /// No destination file exists.
    Absent,
    /// Some destinations hold the reviewed bytes and some are absent.
    Partial,
    /// Every destination already holds exactly the reviewed bytes.
    Complete,
}

/// The reviewed effect plan. Nothing was created or written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWizardPlan {
    pub plan_id: String,
    pub wizard: String,
    pub version: String,
    pub distribution: String,
    /// The game build the declared release is pinned to.
    pub runtime: String,
    /// The detected title of the bound installation.
    pub game_key: String,
    /// Absolute supplied artifact directory.
    pub artifact: String,
    /// Every declared supplied file in release order.
    pub artifact_entries: Vec<LocalWizardArtifactEntry>,
    /// The reviewed map in release order.
    pub files: Vec<LocalWizardFile>,
    pub state: LocalWizardState,
    pub profile_id: String,
    /// The profile revision Apply revalidates.
    pub at: String,
}

/// What Apply published. A no-op publishes nothing and keeps the artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalWizardApplied {
    pub plan_id: String,
    pub wizard: String,
    pub version: String,
    pub distribution: String,
    pub game_key: String,
    /// True when every destination already held the reviewed bytes.
    pub no_op: bool,
    /// The effects this Apply published; empty for a no-op.
    pub files: Vec<LocalWizardFile>,
    /// Publication never removes the supplied artifact.
    pub artifact_kept: bool,
    /// False only when an app-owned stage could not be removed after the
    /// publication was verified or rolled back.
    pub stage_removed: bool,
}

impl Workspace {
    pub(crate) fn local_wizard_preview(
        &mut self,
        args: LocalWizardPreviewArgs,
    ) -> Result<LocalWizardPlan, WireError> {
        // The wizard token is checked before anything else so an unknown name
        // can never be treated as another release.
        if args.wizard != skse64::WIZARD {
            return Err(WireError::new(Code::InvalidRequest));
        }
        Err(super::unsupported_effect())
    }

    pub(crate) fn local_wizard_apply(
        &mut self,
        _args: LocalWizardApplyArgs,
    ) -> Result<LocalWizardApplied, WireError> {
        Err(super::unsupported_effect())
    }
}
