//! Captured local output review and promotion.
//!
//! Capture owns the bytes a managed launch wrote into the launching profile's
//! output role; promotion copies one recorded file into a named mod or a new
//! mod. Promotion is a separate reviewed operation: it never runs capture or
//! view teardown, and it never removes the captured source.
//!
//! Output identity is `(launchId, owner profile, role, relative path, native
//! identity, digest)`. Ownership comes from the recorded launch and its
//! reviewed output root, never from comparing files under another profile.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the wire behavior.

use serde::{Deserialize, Serialize};

use super::{Code, Detail, ReasonDto, Role, WireError, Workspace};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputListArgs {
    pub launch_id: String,
}

// The published argument shapes are decoded here; their fields are read by the
// reviewed promotion path this module still refuses.
#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputPromotePreviewArgs {
    pub installation_id: String,
    pub launch_id: String,
    pub profile_id: String,
    pub at: String,
    pub role: Role,
    pub path: String,
    pub target: OutputPromoteTarget,
    pub conflict: OutputConflictChoice,
}

#[allow(dead_code)]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputPromoteApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

/// One recorded captured file with the identity and digest capture observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputEntry {
    pub launch_id: String,
    /// The launching profile that owns the output root.
    pub profile_id: String,
    pub role: Role,
    /// Role-relative path of the captured file.
    pub path: String,
    /// Opaque native identity token recorded at capture.
    pub identity: String,
    /// Lowercase SHA-256 of the recorded bytes.
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputView {
    pub installation_id: String,
    pub launch_id: String,
    pub files: Vec<OutputEntry>,
}

/// The explicit promotion destination. There is no default and no overwrite
/// flag; a conflict is a separate reviewed choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OutputPromoteTarget {
    /// Add the file to an existing named mod.
    Existing { member_id: String },
    /// Create one new mod with the approved name.
    New { name: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputConflictChoice {
    /// Refuse when the destination already holds a different file.
    Refuse,
    /// Publish the reviewed file over the destination's recorded file.
    Replace,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPromotionFile {
    pub role: Role,
    /// The recorded captured path this review bound.
    pub source: String,
    /// The destination path inside the target mod.
    pub target: String,
    pub identity: String,
    pub sha256: String,
    pub len: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPromotionPreview {
    pub plan_id: String,
    pub launch_id: String,
    pub profile_id: String,
    /// The destination profile revision Apply revalidates; it never accepts
    /// another.
    pub at: String,
    pub target: OutputPromoteTarget,
    pub conflict: OutputConflictChoice,
    pub files: Vec<OutputPromotionFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputPromoted {
    pub plan_id: String,
    pub launch_id: String,
    pub profile_id: String,
    pub target: OutputPromoteTarget,
    pub mod_id: String,
    pub member_id: String,
    /// The destination profile revision after publication.
    pub revision: String,
    pub files: Vec<OutputPromotionFile>,
    /// Publication never removes the captured source; removal is a separate
    /// reviewed action after a known target commit.
    pub source_kept: bool,
}

impl Workspace {
    pub(crate) fn output_list(&mut self, args: OutputListArgs) -> Result<OutputView, WireError> {
        super::parse_id(&args.launch_id)?;
        Err(captured_output_unavailable())
    }

    pub(crate) fn output_promote_preview(
        &mut self,
        args: OutputPromotePreviewArgs,
    ) -> Result<OutputPromotionPreview, WireError> {
        super::parse_id(&args.installation_id)?;
        super::parse_id(&args.launch_id)?;
        super::parse_id(&args.profile_id)?;
        super::parse_revision(&args.at)?;
        Err(captured_output_unavailable())
    }

    pub(crate) fn output_promote_apply(
        &mut self,
        args: OutputPromoteApplyArgs,
    ) -> Result<OutputPromoted, WireError> {
        super::parse_id(&args.installation_id)?;
        Err(captured_output_unavailable())
    }
}

/// The frozen refusal for a build without the reviewed capture/promote path.
/// It is a typed absence, never a simulated success.
fn captured_output_unavailable() -> WireError {
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some("captured output review and promotion are not implemented".to_owned()),
    }
}
