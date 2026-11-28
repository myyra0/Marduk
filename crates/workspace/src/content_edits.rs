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

use std::fs;

use marduk_core::{
    ids::{MemberId, ModId, ProfileId},
    targets::{RelativePath, RootRole},
};
use marduk_games::openmw::{self, GroundcoverError};
use marduk_games::skyrim_se::bethesda::{FlagEdit, FlagSkip, PluginVariant, edit_flag};
use marduk_storage::operation_journal::{FileEdit, FileEditBinding};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::file_index::{current_scope, stale};
use crate::{
    Code, FileIndexScope, ModFile, WireError, Workspace, decimal, hex, import_error, parse_id,
};

/// The profile-owned groundcover document. Its presence is what makes a
/// selection explicit; an absent document is the inherited state.
const GROUNDCOVER_FILE: &str = "groundcover.txt";

/// One reviewed content-edit batch. Only `WouldEdit` items carry a
/// [`FileEdit`]; a skipped item is reported and never repaired.
pub(crate) struct ContentPlan {
    id: String,
    scope: FileIndexScope,
    edits: Vec<FileEdit>,
    bindings: Vec<FileEditBinding>,
    items: Vec<ContentEditItem>,
}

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
    pub fn content_edit_preview(
        &mut self,
        args: ContentEditPreviewRequest,
    ) -> Result<ContentEditPreview, WireError> {
        let installation = parse_id(&args.scope.installation_id)?;
        let profile = parse_id(&args.scope.profile_id)?;
        if self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?
            != Some(profile)
        {
            return Err(stale());
        }
        let inputs = self.scoped_inputs(installation, profile)?;
        if current_scope(&inputs, installation)? != args.scope {
            return Err(stale());
        }
        let variant = PluginVariant::for_game_key(&self.installation(installation)?.game_key)
            .ok_or_else(|| WireError::new(Code::UnsupportedTarget))?;
        let (_, _, resolved) = self.resolve_profile_files(ProfileId::new(profile))?;
        let mut edits = Vec::new();
        let mut items = Vec::with_capacity(args.edits.len());
        for edit in &args.edits {
            let ContentEdit::SetFlag {
                target,
                flag,
                enabled,
            } = edit;
            let plugin = target.origin.source.clone();
            let disposition =
                self.review_flag_edit(&resolved, variant, target, *flag, *enabled, &mut edits)?;
            items.push(ContentEditItem {
                plugin,
                disposition,
            });
        }
        let bindings = self
            .catalog
            .review_file_edits(profile, &edits)
            .map_err(import_error)?;
        let id = decimal(self.plans.next_id());
        self.content_plan = Some(ContentPlan {
            id: id.clone(),
            scope: args.scope.clone(),
            edits,
            bindings,
            items: items.clone(),
        });
        Ok(ContentEditPreview {
            scope: args.scope,
            plan_id: id,
            items,
        })
    }

    fn review_flag_edit(
        &self,
        resolved: &marduk_core::resolve::ResolvedFiles,
        variant: PluginVariant,
        target: &ContentEditTarget,
        flag: u32,
        enabled: bool,
        edits: &mut Vec<FileEdit>,
    ) -> Result<ContentEditDisposition, WireError> {
        let Some((member, mod_id, source)) = origin_fields(&target.origin) else {
            return Ok(skipped(ContentEditSkip::ContentOwner));
        };
        let owns_path = resolved.entries.iter().any(|entry| {
            entry.target.root == RootRole::Data
                && entry
                    .target
                    .relative
                    .as_str()
                    .eq_ignore_ascii_case(source.as_str())
                && entry.winner().is_some_and(|winner| {
                    winner.member == member
                        && winner.mod_id == mod_id
                        && winner.input.root == RootRole::Data
                        && winner.input.relative == source
                })
        });
        if !owns_path {
            return Ok(skipped(ContentEditSkip::ContentOwner));
        }
        let path = self
            .catalog
            .mod_path_for(mod_id.get())
            .map_err(import_error)?
            .join(source.as_str());
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Err(stale()),
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        if hex(&digest) != target.expected_sha256 {
            return Err(stale());
        }
        Ok(
            match edit_flag(variant, source.as_str(), &bytes, flag, enabled) {
                FlagEdit::Edit { bytes } => {
                    edits.push(FileEdit {
                        mod_id: Some(mod_id.get()),
                        source,
                        original_sha: Some(digest),
                        replacement: bytes,
                    });
                    ContentEditDisposition::WouldEdit
                }
                FlagEdit::Skip(reason) => skipped(map_skip(reason)),
            },
        )
    }

    /// Publish a reviewed flag edit. The reviewed profile must still be the
    /// installation's selected profile; the reviewed header and complete file
    /// digest are rechecked before the journal runs.
    pub fn content_edit_apply(
        &mut self,
        args: ContentEditApplyRequest,
    ) -> Result<ContentEditApplied, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let valid = self.content_plan.as_ref().is_some_and(|plan| {
            plan.id == args.plan_id && plan.scope.installation_id == decimal(installation)
        });
        if !valid {
            return Err(stale());
        }
        let profile = parse_id(
            &self
                .content_plan
                .as_ref()
                .expect("checked above")
                .scope
                .profile_id,
        )?;
        if self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?
            != Some(profile)
        {
            return Err(stale());
        }
        let guard = self.catalog.lock().map_err(import_error)?;
        self.journal
            .recover_file_edits(&mut self.catalog, &guard)
            .map_err(import_error)?;
        let inputs = self.scoped_inputs(installation, profile)?;
        let plan = self.content_plan.as_ref().expect("checked above");
        if current_scope(&inputs, installation)? != plan.scope {
            return Err(stale());
        }
        let plan = self.content_plan.take().expect("checked above");
        self.ensure_sources_idle(&plan.edits)?;
        let result = self.journal.apply_file_edits(
            &mut self.catalog,
            &guard,
            profile,
            &plan.edits,
            &plan.bindings,
            |_, _, _| {},
        );
        if let Err(error) = result {
            self.file_edit_error = self
                .journal
                .recover_file_edits(&mut self.catalog, &guard)
                .err()
                .map(import_error);
            return Err(import_error(error));
        }
        Ok(ContentEditApplied {
            scope: plan.scope,
            items: plan.items,
        })
    }

    /// The profile's current groundcover classification. An inherited state
    /// reports `at: None`; it is distinct from an explicit empty document.
    pub fn groundcover_view(&mut self, profile_id: u64) -> Result<GroundcoverView, WireError> {
        let state = self.groundcover_state(profile_id)?;
        let plugins = match &state {
            Some(bytes) => openmw::parse_selection(bytes).map_err(groundcover_error)?,
            None => Vec::new(),
        };
        Ok(GroundcoverView {
            profile_id: decimal(profile_id),
            at: state.as_deref().map(sha256_hex),
            plugins,
        })
    }

    /// Classify or remove names in one profile selection. This writes the
    /// profile document only: no plugin file, load order or other profile is
    /// changed.
    pub fn groundcover_edit(
        &mut self,
        args: GroundcoverEditRequest,
    ) -> Result<GroundcoverView, WireError> {
        let profile = parse_id(&args.profile_id)?;
        let state = self.groundcover_state(profile)?;
        let current = match &state {
            Some(bytes) => openmw::parse_selection(bytes).map_err(groundcover_error)?,
            None => Vec::new(),
        };
        let plugins =
            openmw::classify(&current, &args.names, args.classified).map_err(groundcover_error)?;
        let expected = state.as_deref().map(sha256_hex);
        if args.at != expected {
            return Err(stale());
        }
        let directory = self
            .catalog
            .profile_path_for(profile)
            .map_err(import_error)?;
        let bytes = openmw::render_selection(&plugins);
        fs::write(directory.join(GROUNDCOVER_FILE), &bytes)
            .map_err(|_| WireError::new(Code::Io))?;
        Ok(GroundcoverView {
            profile_id: args.profile_id,
            at: Some(sha256_hex(&bytes)),
            plugins,
        })
    }

    /// The raw profile groundcover document, or `None` when the profile has no
    /// explicit selection.
    fn groundcover_state(&mut self, profile: u64) -> Result<Option<Vec<u8>>, WireError> {
        let directory = self
            .catalog
            .profile_path_for(profile)
            .map_err(import_error)?;
        match fs::read(directory.join(GROUNDCOVER_FILE)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(WireError::new(Code::Io)),
        }
    }
}

fn origin_fields(origin: &ModFile) -> Option<(MemberId, ModId, RelativePath)> {
    let member = parse_id(&origin.member_id).ok()?;
    let mod_id = parse_id(&origin.mod_id).ok()?;
    if decimal(member) != origin.member_id || decimal(mod_id) != origin.mod_id {
        return None;
    }
    let source = RelativePath::parse(&origin.source).ok()?;
    Some((MemberId::new(member), ModId::new(mod_id), source))
}

fn skipped(reason: ContentEditSkip) -> ContentEditDisposition {
    ContentEditDisposition::Skipped { reason }
}

fn map_skip(reason: FlagSkip) -> ContentEditSkip {
    match reason {
        FlagSkip::UnsupportedFlag => ContentEditSkip::UnsupportedFlag,
        FlagSkip::NotPlugin => ContentEditSkip::NotPlugin,
        FlagSkip::AlreadyLight => ContentEditSkip::AlreadyLight,
        FlagSkip::AlreadyRegular => ContentEditSkip::AlreadyRegular,
        FlagSkip::UnreadableHeader => ContentEditSkip::UnreadableHeader,
    }
}

fn groundcover_error(error: GroundcoverError) -> WireError {
    match error {
        GroundcoverError::IneligibleName => WireError::new(Code::UnsupportedTarget),
        GroundcoverError::InvalidDocument => WireError::new(Code::InvalidProfileFile),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest: [u8; 32] = Sha256::digest(bytes).into();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
