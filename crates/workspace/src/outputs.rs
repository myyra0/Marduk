//! Captured local output review and promotion.
//!
//! Capture owns the bytes a managed launch wrote into the launching profile's
//! output role; promotion copies one recorded data file into a named mod or a
//! new mod. Promotion is a separate reviewed operation: it never runs capture
//! or view teardown, and it never removes the captured source.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the wire behavior, capture
//! identity and ownership rules.

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::root_identity::NativeIdentity;
use marduk_core::targets::RelativePath;
use marduk_storage::library::{ModlistEdit, ProfileRowKind};
use marduk_storage::private_views::{CaptureOutput, PrivateViewRecord};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    decimal, edit_error, hex, import_error, join_relative, parse_id, parse_revision, Code, Role,
    WireError, Workspace,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputListArgs {
    pub launch_id: String,
}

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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct OutputPromoteApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

/// One recorded captured file with the identity and digest capture observed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OutputEntry {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub launch_id: String,
    /// The launching profile that owns the output root.
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    pub role: Role,
    /// Role-relative path of the captured file.
    pub path: String,
    /// Opaque native identity token recorded at capture.
    pub identity: String,
    /// Lowercase SHA-256 of the recorded bytes.
    #[schemars(extend("x-marduk-parser" = "parseSha256"))]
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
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

/// The resolved destination, revalidated by Apply rather than trusted from the
/// client.
enum OutputDestination {
    Existing { member_id: u64, mod_id: u64 },
    New { name: String },
}

/// One in-memory review. A preview writes nothing; the plan names the exact
/// capture, destination revision, destination and conflict choice Apply
/// revalidates.
pub(crate) struct OutputPlan {
    id: u64,
    installation_id: u64,
    launch_id: u64,
    profile_id: u64,
    at: ProfileRevision,
    capture: CaptureOutput,
    destination: OutputDestination,
    conflict: OutputConflictChoice,
}

impl Workspace {
    pub(crate) fn output_list(&mut self, args: OutputListArgs) -> Result<OutputView, WireError> {
        let launch_id = parse_id(&args.launch_id)?;
        let record = self.output_record(launch_id)?;
        let files = self
            .views
            .captures(launch_id)
            .map_err(super::deploy_error)?
            .into_iter()
            .map(|capture| entry(&record, capture))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(OutputView {
            installation_id: decimal(record.installation_id),
            launch_id: decimal(record.id),
            files,
        })
    }

    pub(crate) fn output_promote_preview(
        &mut self,
        args: OutputPromotePreviewArgs,
    ) -> Result<OutputPromotionPreview, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let launch_id = parse_id(&args.launch_id)?;
        let profile = parse_id(&args.profile_id)?;
        let at = parse_revision(&args.at)?;
        let record = self.output_record(launch_id)?;
        // Ownership is the recorded launch: a later selection change must not
        // re-home already captured bytes, even with an otherwise valid token.
        if record.installation_id != installation || record.profile_id != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        let selected = self
            .journal
            .selected_installation()
            .map_err(super::deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if selected.id != installation {
            return Err(WireError::new(Code::StalePlan));
        }
        if self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?
            != Some(profile)
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if self
            .catalog
            .profile_token(ProfileId::new(profile))
            .map_err(import_error)?
            != at
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let role = capture_role(args.role)?;
        let capture = self.recorded_capture(launch_id, role, &args.path)?;
        let view = self.catalog.profile_view(profile).map_err(import_error)?;
        if view.header.locked {
            return Err(WireError::new(Code::ProfileLocked));
        }
        let relative =
            RelativePath::parse(&capture.path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let destination = match args.target {
            OutputPromoteTarget::Existing { member_id } => {
                let member = parse_id(&member_id)?;
                let row = view
                    .rows
                    .iter()
                    .find(|row| row.member_id == member)
                    .ok_or_else(|| WireError::new(Code::MemberNotFound))?;
                let mod_id = row
                    .mod_id
                    .filter(|_| row.kind == ProfileRowKind::Mod)
                    .ok_or_else(|| WireError::new(Code::MemberNotFound))?;
                let mod_path = self.catalog.mod_path_for(mod_id).map_err(import_error)?;
                refuse_conflict(&mod_path, relative.as_str(), args.conflict)?;
                OutputDestination::Existing {
                    member_id: member,
                    mod_id,
                }
            }
            OutputPromoteTarget::New { name } => {
                let name = approved_name(&name)?;
                OutputDestination::New { name }
            }
        };
        let source = source_path(&record, &capture)?;
        let live = observe(&source)?;
        if live.identity != capture.identity
            || live.sha256 != capture.sha256
            || live.len != capture.len
        {
            return Err(WireError::new(Code::StalePlan));
        }

        let plan = OutputPlan {
            id: self.plans.next_id(),
            installation_id: installation,
            launch_id,
            profile_id: profile,
            at,
            capture,
            destination,
            conflict: args.conflict,
        };
        let files = vec![promotion_file(&plan.capture)?];
        let target = match &plan.destination {
            OutputDestination::Existing { member_id, .. } => OutputPromoteTarget::Existing {
                member_id: decimal(*member_id),
            },
            OutputDestination::New { name } => OutputPromoteTarget::New { name: name.clone() },
        };
        let preview = OutputPromotionPreview {
            plan_id: decimal(plan.id),
            launch_id: decimal(launch_id),
            profile_id: decimal(profile),
            at: at.to_hex(),
            target,
            conflict: args.conflict,
            files,
        };
        self.output_plan = Some(plan);
        Ok(preview)
    }

    pub(crate) fn output_promote_apply(
        &mut self,
        args: OutputPromoteApplyArgs,
    ) -> Result<OutputPromoted, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let plan_id = parse_id(&args.plan_id)?;
        let plan = match self.output_plan.take() {
            Some(plan) if plan.id == plan_id => plan,
            _ => return Err(WireError::new(Code::StalePlan)),
        };
        if plan.installation_id != installation {
            return Err(WireError::new(Code::StalePlan));
        }
        if plan.capture.role != "data" {
            return Err(WireError::new(Code::UnsupportedTarget));
        }
        let selected = self
            .journal
            .selected_installation()
            .map_err(super::deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if selected.id != plan.installation_id {
            return Err(WireError::new(Code::StalePlan));
        }
        if self
            .catalog
            .selected_profile(plan.installation_id)
            .map_err(import_error)?
            != Some(plan.profile_id)
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let profile = ProfileId::new(plan.profile_id);
        if self.catalog.profile_token(profile).map_err(import_error)? != plan.at {
            return Err(WireError::new(Code::StalePlan));
        }

        let record = self.output_record(plan.launch_id)?;
        if record.installation_id != plan.installation_id
            || record.profile_id != plan.profile_id
            || !record.captured
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let current = self
            .views
            .captures(plan.launch_id)
            .map_err(super::deploy_error)?
            .into_iter()
            .find(|capture| capture.role == plan.capture.role && capture.path == plan.capture.path)
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if current != plan.capture {
            return Err(WireError::new(Code::StalePlan));
        }
        let source = source_path(&record, &plan.capture)?;
        let live = observe(&source)?;
        if live.identity != plan.capture.identity
            || live.sha256 != plan.capture.sha256
            || live.len != plan.capture.len
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let view = self
            .catalog
            .profile_view(plan.profile_id)
            .map_err(import_error)?;
        if view.header.locked {
            return Err(WireError::new(Code::ProfileLocked));
        }
        let (target, mod_id, member_id) = match &plan.destination {
            OutputDestination::Existing { member_id, mod_id } => {
                let row = view
                    .rows
                    .iter()
                    .find(|row| row.member_id == *member_id)
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                if row.kind != ProfileRowKind::Mod || row.mod_id != Some(*mod_id) {
                    return Err(WireError::new(Code::StalePlan));
                }
                let directory = self.catalog.mod_path_for(*mod_id).map_err(import_error)?;
                publish_checked(
                    &source,
                    &directory,
                    &plan.capture.path,
                    plan.capture.len,
                    &plan.capture.sha256,
                    plan.conflict,
                )?;
                (
                    OutputPromoteTarget::Existing {
                        member_id: decimal(*member_id),
                    },
                    *mod_id,
                    *member_id,
                )
            }
            OutputDestination::New { name } => {
                let before: Vec<u64> = view.rows.iter().map(|row| row.member_id).collect();
                let updated = self
                    .catalog
                    .edit_modlist(
                        plan.profile_id,
                        &view.modlist_at,
                        ModlistEdit::CreateEmpty { name: name.clone() },
                    )
                    .map_err(edit_error)?;
                let row = updated
                    .rows
                    .iter()
                    .find(|row| row.kind == ProfileRowKind::Mod && !before.contains(&row.member_id))
                    .ok_or_else(|| WireError::new(Code::Storage))?;
                let mod_id = row.mod_id.ok_or_else(|| WireError::new(Code::Storage))?;
                let member_id = row.member_id;
                let directory = self.catalog.mod_path_for(mod_id).map_err(import_error)?;
                if let Err(error) = publish_checked(
                    &source,
                    &directory,
                    &plan.capture.path,
                    plan.capture.len,
                    &plan.capture.sha256,
                    OutputConflictChoice::Refuse,
                ) {
                    return Err(error);
                }
                (
                    OutputPromoteTarget::New { name: name.clone() },
                    mod_id,
                    member_id,
                )
            }
        };
        let revision = self
            .catalog
            .profile_token(profile)
            .map_err(import_error)?
            .to_hex();
        Ok(OutputPromoted {
            plan_id: decimal(plan.id),
            launch_id: decimal(plan.launch_id),
            profile_id: decimal(plan.profile_id),
            target,
            mod_id: decimal(mod_id),
            member_id: decimal(member_id),
            revision,
            files: vec![promotion_file(&plan.capture)?],
            source_kept: true,
        })
    }

    fn output_record(&mut self, launch_id: u64) -> Result<PrivateViewRecord, WireError> {
        let record = self
            .views
            .get(launch_id)
            .map_err(super::deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if record.mode != super::launch::MODE {
            return Err(super::unsupported_effect());
        }
        Ok(record)
    }

    fn recorded_capture(
        &mut self,
        launch_id: u64,
        role: &'static str,
        path: &str,
    ) -> Result<CaptureOutput, WireError> {
        self.views
            .captures(launch_id)
            .map_err(super::deploy_error)?
            .into_iter()
            .find(|capture| capture.role == role && capture.path == path)
            .ok_or_else(|| WireError::new(Code::StalePlan))
    }
}

/// Stable wire role token for a recorded capture role.
/// Promotion is data-only. Settings roles are listed receipts, never mod
/// payload, so both preview and apply refuse them.
fn capture_role(role: Role) -> Result<&'static str, WireError> {
    match role {
        Role::Data => Ok("data"),
        Role::PluginSettings | Role::GameIni | Role::GameRoot | Role::UserData => {
            Err(WireError::new(Code::UnsupportedTarget))
        }
    }
}

fn entry(record: &PrivateViewRecord, capture: CaptureOutput) -> Result<OutputEntry, WireError> {
    Ok(OutputEntry {
        launch_id: decimal(record.id),
        profile_id: decimal(record.profile_id),
        role: wire_role(&capture.role)?,
        path: capture.path,
        identity: identity_token(&capture.identity),
        sha256: hex(&capture.sha256),
        len: capture.len,
    })
}

fn wire_role(role: &str) -> Result<Role, WireError> {
    match role {
        "data" => Ok(Role::Data),
        "plugin_settings" => Ok(Role::PluginSettings),
        "game_ini" => Ok(Role::GameIni),
        "user_data" => Ok(Role::UserData),
        other => Err(WireError::with_message(
            Code::Storage,
            format!("unknown captured output role: {other}"),
        )),
    }
}

fn promotion_file(capture: &CaptureOutput) -> Result<OutputPromotionFile, WireError> {
    Ok(OutputPromotionFile {
        role: wire_role(&capture.role)?,
        source: capture.path.clone(),
        target: capture.path.clone(),
        identity: identity_token(&capture.identity),
        sha256: hex(&capture.sha256),
        len: capture.len,
    })
}

/// The output file on disk for one recorded capture. The role directory is the
/// same one capture wrote to; the relative path is the recorded path.
fn source_path(record: &PrivateViewRecord, capture: &CaptureOutput) -> Result<PathBuf, WireError> {
    if capture.role != "data" {
        return Err(WireError::new(Code::UnsupportedTarget));
    }
    let directory = crate::launch::view_data_name(record)?;
    join_relative(&record.output_directory.join(directory), &capture.path)
}

/// The live fingerprint of the recorded output. App-owned output uses the
/// ordinary path observation; a missing or unreadable file is a stale review.
fn observe(path: &Path) -> Result<marduk_core::root_identity::Fingerprint, WireError> {
    marduk_platform::effects::fingerprint_path(path).map_err(|_| WireError::new(Code::StalePlan))
}

pub(crate) fn approved_name(name: &str) -> Result<String, WireError> {
    marduk_storage::validate_name(name).map_err(|_| WireError::new(Code::InvalidName))?;
    Ok(name.trim().to_owned())
}

/// Refuse an existing destination before a plan exists when the reviewed
/// conflict choice does not allow replacing it.
pub(crate) fn refuse_conflict(
    directory: &Path,
    relative: &str,
    conflict: OutputConflictChoice,
) -> Result<(), WireError> {
    let destination = join_relative(directory, relative)?;
    match fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.file_type().is_file() => match conflict {
            OutputConflictChoice::Refuse => Err(WireError::new(Code::TargetCollision)),
            OutputConflictChoice::Replace => Ok(()),
        },
        Ok(_) => Err(WireError::new(Code::TargetCollision)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(WireError::new(Code::Io)),
    }
}

/// Verified publication of one reviewed file into a destination directory.
///
/// The caller names the exact reviewed length and digest. The source is copied
/// to a temporary name in the destination directory and checked against those
/// values before any name changes. A refusal or failed pre-publication check
/// removes only that temporary; the target name and the source are untouched.
/// Replace uses the document exchange so the displaced bytes stay retained
/// until the published name is reread. An uncertain exchange keeps both the
/// staging and retained names because either may hold the pre-image.
pub(crate) fn publish_checked(
    source: &Path,
    directory: &Path,
    relative: &str,
    len: u64,
    sha256: &[u8; 32],
    conflict: OutputConflictChoice,
) -> Result<(), WireError> {
    publish_checked_recorded(
        source,
        directory,
        relative,
        len,
        sha256,
        conflict,
        &mut || Ok(()),
    )
}

/// [`publish_checked`] with a create recorder.
///
/// `record_created` runs immediately after an absent target's rename and before
/// the directory sync and destination reread. The caller records the effect
/// there, so either later check can fail and still have the created name in its
/// rollback journal. An error from the recorder aborts the publication after
/// the rename; the recorded effect is then the caller's to undo.
pub(crate) fn publish_checked_recorded(
    source: &Path,
    directory: &Path,
    relative: &str,
    len: u64,
    sha256: &[u8; 32],
    conflict: OutputConflictChoice,
    record_created: &mut dyn FnMut() -> Result<(), WireError>,
) -> Result<(), WireError> {
    let destination = join_relative(directory, relative)?;
    let parent = destination
        .parent()
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    ensure_parent(directory, parent)?;
    let exists = match fs::symlink_metadata(&destination) {
        Ok(metadata) if metadata.file_type().is_file() => true,
        Ok(_) => return Err(WireError::new(Code::TargetCollision)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => return Err(WireError::new(Code::Io)),
    };
    if exists && conflict == OutputConflictChoice::Refuse {
        return Err(WireError::new(Code::TargetCollision));
    }

    let (temporary, retain) = staging_names();
    let temporary_path = parent.join(&temporary);
    let (copied_len, copied_sha256) =
        marduk_platform::effects::copy_file(source, &temporary_path).map_err(copy_error)?;
    if copied_len != len || copied_sha256 != *sha256 {
        let _ = fs::remove_file(&temporary_path);
        return Err(WireError::new(Code::StalePlan));
    }

    let directory_handle = marduk_platform::effects::open_directory(parent).map_err(|_| {
        let _ = fs::remove_file(&temporary_path);
        WireError::new(Code::Io)
    })?;
    if exists {
        let (outcome, kept) = match marduk_platform::effects::publish_document(
            &directory_handle,
            parent,
            &leaf(&destination)?,
            &temporary,
            &retain,
        ) {
            Ok(result) => result,
            Err(_) => {
                let _ = fs::remove_file(&temporary_path);
                return Err(WireError::new(Code::Io));
            }
        };
        match outcome {
            marduk_platform::effects::DocumentPublish::Published => {
                if !matches_destination(&destination, len, sha256) {
                    // The new name is complete, but it is not the reviewed
                    // bytes; keep the retained pre-image and report the
                    // uncertainty instead of deleting either.
                    return Err(WireError::new(Code::Io));
                }
                marduk_platform::effects::discard_document_retain(&directory_handle, parent, kept)
                    .map_err(|_| WireError::new(Code::Io))?;
            }
            marduk_platform::effects::DocumentPublish::Uncertain => {
                // The destination may or may not hold the reviewed bytes, and
                // on Linux the exchange may have put the pre-image at the
                // staging name. Keep both names until a later review decides;
                // removing either could destroy the only copy of the old file.
                return Err(WireError::new(Code::Io));
            }
        }
        return Ok(());
    }

    if marduk_platform::effects::publish(
        &directory_handle,
        &temporary,
        &directory_handle,
        &leaf(&destination)?,
        &temporary_path,
        &destination,
    )
    .is_err()
    {
        let _ = fs::remove_file(&temporary_path);
        // Publication may have taken effect before reporting failure, for
        // example when a post-move step failed. The destination decides: the
        // reviewed bytes are success, a different existing file is a
        // collision, and anything unreadable or absent is an I/O failure.
        return match marduk_platform::effects::fingerprint_path(&destination) {
            Ok(live) if live.len == len && live.sha256 == *sha256 => {
                // The name exists with the reviewed bytes, so record the create
                // before the remaining checks can fail.
                record_created()?;
                marduk_platform::effects::sync_directory(parent)
                    .map_err(|_| WireError::new(Code::Io))?;
                Ok(())
            }
            Ok(_) => Err(WireError::new(Code::TargetCollision)),
            Err(_) => Err(WireError::new(Code::Io)),
        };
    }
    // The rename succeeded. Record the created target now, before the sync and
    // the destination reread, so a failure in either still undoes it.
    record_created()?;
    marduk_platform::effects::sync_directory(parent).map_err(|_| WireError::new(Code::Io))?;
    if !matches_destination(&destination, len, sha256) {
        return Err(WireError::new(Code::Io));
    }
    Ok(())
}

/// Why an app-owned stage copy failed.
pub(crate) enum StageCopyError {
    /// The reviewed source could not be opened.
    Source,
    /// The source, the app-owned copy or its flush failed.
    Io,
    /// The copied bytes are not the reviewed length and digest.
    Mismatch,
}

/// Copy one reviewed source into a new app-owned file with mode 0600 and verify
/// the copy against the reviewed length and digest. A failed copy or mismatch
/// removes the partial file; the source is never removed.
pub(crate) fn stage_copy(
    source: &Path,
    staged: &Path,
    len: u64,
    sha256: &[u8; 32],
) -> Result<(), StageCopyError> {
    let mut input = fs::File::open(source).map_err(|_| StageCopyError::Source)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut output = options.open(staged).map_err(|_| StageCopyError::Io)?;
    let mut hasher = Sha256::new();
    let mut copied = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    let result = (|| {
        loop {
            let read = input.read(&mut buffer).map_err(|_| StageCopyError::Io)?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|_| StageCopyError::Io)?;
            hasher.update(&buffer[..read]);
            copied += read as u64;
        }
        output.flush().map_err(|_| StageCopyError::Io)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(staged);
        return Err(error);
    }
    let copied_sha256: [u8; 32] = hasher.finalize().into();
    if copied != len || copied_sha256 != *sha256 {
        let _ = fs::remove_file(staged);
        return Err(StageCopyError::Mismatch);
    }
    Ok(())
}

/// Remove one app-owned run stage, then its now-empty parent. A no-op keeps no
/// stage, so callers report the stage as removed when nothing was created.
pub(crate) fn remove_stage(root: &Path) -> bool {
    let removed = fs::remove_dir_all(root).is_ok();
    if let Some(parent) = root.parent() {
        // Best effort: a concurrent run leaves the parent populated.
        let _ = fs::remove_dir(parent);
    }
    removed
}

/// Create each missing destination parent one component at a time, refusing a
/// non-directory or linked component rather than following it.
pub(crate) fn ensure_parent(base: &Path, parent: &Path) -> Result<(), WireError> {
    let relative = parent
        .strip_prefix(base)
        .map_err(|_| WireError::new(Code::InvalidPath))?;
    let mut current = base.to_path_buf();
    for component in relative.components() {
        let name = component
            .as_os_str()
            .to_str()
            .ok_or_else(|| WireError::new(Code::InvalidPath))?;
        current.push(name);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => return Err(WireError::new(Code::InvalidPath)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|_| WireError::new(Code::Io))?;
                let created_in = current.parent().unwrap_or(base);
                marduk_platform::effects::sync_directory(created_in)
                    .map_err(|_| WireError::new(Code::Io))?;
            }
            Err(_) => return Err(WireError::new(Code::Io)),
        }
    }
    Ok(())
}

fn matches_destination(destination: &Path, len: u64, sha256: &[u8; 32]) -> bool {
    match marduk_platform::effects::fingerprint_path(destination) {
        Ok(live) => live.len == len && live.sha256 == *sha256,
        Err(_) => false,
    }
}

fn staging_names() -> (String, String) {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let prefix = format!(".marduk-promote-{}-{nonce}", std::process::id());
    (format!("{prefix}.tmp"), format!("{prefix}.retain"))
}

fn leaf(path: &Path) -> Result<String, WireError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| WireError::new(Code::InvalidPath))
}

fn copy_error(error: marduk_platform::effects::CopyError) -> WireError {
    use marduk_platform::effects::CopyError;
    match error {
        // The staging name is uniquely ours; a collision is an I/O refusal,
        // never a claim that the destination already exists.
        CopyError::DestinationExists => WireError::new(Code::Io),
        CopyError::TargetUnavailable => WireError::new(Code::StalePlan),
        CopyError::Sharing | CopyError::Unsupported(_) | CopyError::Io => WireError::new(Code::Io),
    }
}

pub(crate) fn identity_token(identity: &NativeIdentity) -> String {
    match identity {
        NativeIdentity::Linux {
            fs_magic,
            fs_id,
            tree_id,
            ino,
            birth,
        } => format!(
            "linux:{fs_magic}:{}:{}:{ino}:{}:{}",
            hex(fs_id),
            tree_id.map(|value| value.to_string()).unwrap_or_default(),
            birth.0,
            birth.1
        ),
        NativeIdentity::Windows {
            volume_serial,
            file_id,
            creation_100ns,
        } => format!("windows:{volume_serial}:{}:{creation_100ns}", hex(file_id)),
    }
}
