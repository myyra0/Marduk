//! Reviewed Bethesda content-flag edits and OpenMW groundcover classification.
//!
//! A content flag edit changes one exact reviewed plugin: the plugin is the
//! resolved Data winner in the reviewed profile, the caller names its exact
//! reviewed bytes, and the replacement differs from them only in the TES4 flag
//! word. Preview is read-only and reports `would-edit` or a typed `skipped`
//! reason per batch entry; Apply republishes through the checked file-edit
//! journal, so an interrupted batch restores the original bytes.
//!
//! Groundcover is a separate profile classification. It writes a profile
//! selection only: the plugin bytes, the load order and every other profile are
//! untouched, and an explicit empty selection is not the inherited state.
//! Emitting `groundcover=` and ordinary `content=` is the pure
//! [`marduk_games::openmw::generate_config`] rule; writing a native
//! `openmw.cfg` route remains a later game-config concern.

use serde::{Deserialize, Serialize};

use crate::{Code, FileIndexScope, ModFile, WireError, Workspace};

/// One reviewed candidate. `origin` is the exact winning entry a
/// [`crate::FileIndexView`] reported; `expected_sha256` is the SHA-256 of the
/// complete reviewed plugin bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentEditTarget {
    pub origin: ModFile,
    pub expected_sha256: String,
}

/// One requested content change. Only [`marduk_games::bethesda::ESL_FLAG`] is
/// an editable content flag; another bit is reported as skipped, never applied
/// as a side effect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ContentEdit {
    SetFlag {
        target: ContentEditTarget,
        flag: u32,
        enabled: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentEditPreviewRequest {
    pub scope: FileIndexScope,
    pub edits: Vec<ContentEdit>,
}

/// Why one batch entry would not change a file. A skip is reported as-is; the
/// review never repairs an ineligible candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentEditSkip {
    /// The requested bit is not the supported ESL/light flag.
    UnsupportedFlag,
    /// The reviewed origin is not the exact winning loose plugin of an enabled
    /// mod, or a same-name sibling owns the Data path.
    ContentOwner,
    /// The name is not a `.esp` or `.esm` plugin.
    NotPlugin,
    /// The plugin is light already (`.esl` or `0x200` set).
    AlreadyLight,
    /// The plugin is regular already and no light bit would be cleared.
    AlreadyRegular,
    /// The bytes are not one readable TES4 record.
    UnreadableHeader,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ContentEditDisposition {
    WouldEdit,
    Skipped { reason: ContentEditSkip },
}

/// One reviewed batch entry in request order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentEditItem {
    /// The reviewed plugin name the entry names.
    pub plugin: String,
    pub disposition: ContentEditDisposition,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentEditPreview {
    pub scope: FileIndexScope,
    pub plan_id: String,
    pub items: Vec<ContentEditItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentEditApplyRequest {
    pub installation_id: String,
    pub plan_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentEditApplied {
    pub scope: FileIndexScope,
    /// The reviewed dispositions. Only `WouldEdit` entries were published.
    pub items: Vec<ContentEditItem>,
}

/// One profile's groundcover classification.
///
/// `at` is the token of the profile's groundcover document. `None` means no
/// document exists: the selection is inherited from the OpenMW config and is
/// not an explicit empty selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroundcoverView {
    pub profile_id: String,
    pub at: Option<String>,
    pub plugins: Vec<String>,
}

/// Classify or remove eligible names in one profile. `at` is the token the
/// caller last read; a changed token (including a first write over an existing
/// document) refuses without touching either selection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GroundcoverEditRequest {
    pub profile_id: String,
    pub at: Option<String>,
    pub names: Vec<String>,
    pub classified: bool,
}

impl Workspace {
    /// Review flag edits without writing. Every request entry yields exactly
    /// one item; an ineligible candidate is skipped with its reason.
    ///
    /// Y05 freeze only: the body is not implemented; this signature and
    /// `tests/m3_content_edits.rs` are the contract the implementation fills.
    pub fn content_edit_preview(
        &mut self,
        args: ContentEditPreviewRequest,
    ) -> Result<ContentEditPreview, WireError> {
        let _ = args;
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// Publish a reviewed flag edit. The reviewed profile must still be the
    /// installation's selected profile; the reviewed header and complete file
    /// digest are rechecked before the journal runs.
    ///
    /// Y05 freeze only: the body is not implemented; this signature and
    /// `tests/m3_content_edits.rs` are the contract the implementation fills.
    pub fn content_edit_apply(
        &mut self,
        args: ContentEditApplyRequest,
    ) -> Result<ContentEditApplied, WireError> {
        let _ = args;
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// The profile's current groundcover classification. An inherited state
    /// reports `at: None`; it is distinct from an explicit empty document.
    ///
    /// Y05 freeze only: the body is not implemented; this signature and
    /// `tests/m3_content_edits.rs` are the contract the implementation fills.
    pub fn groundcover_view(&mut self, profile_id: u64) -> Result<GroundcoverView, WireError> {
        let _ = profile_id;
        Err(WireError::new(Code::UnsupportedTarget))
    }

    /// Classify or remove names in one profile selection. This writes the
    /// profile document only: no plugin file, load order or other profile is
    /// changed.
    ///
    /// Y05 freeze only: the body is not implemented; this signature and
    /// `tests/m3_content_edits.rs` are the contract the implementation fills.
    pub fn groundcover_edit(
        &mut self,
        args: GroundcoverEditRequest,
    ) -> Result<GroundcoverView, WireError> {
        let _ = args;
        Err(WireError::new(Code::UnsupportedTarget))
    }
}
