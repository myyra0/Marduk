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
//! `crates/workspace/tests/m3_local_wizard.rs`.

use std::ffi::OsStr;
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::root_identity::RootIdentity;
use marduk_core::targets::RootRole;
use marduk_platform::DeploymentOwner;
use serde::{Deserialize, Serialize};

use marduk_games::tools::skse64;
use sha2::{Digest, Sha256};

use super::installations::{active_deployment_refusal, recovery_refusal};
use super::{
    Code, Role, WireError, Workspace, decimal, deploy_error, game, hex, import_error,
    join_relative, parse_id, parse_revision, text,
};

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

/// One supplied entry as Preview observed it, in release order.
#[derive(Clone, Copy)]
struct ArtifactDigest {
    len: u64,
    sha256: [u8; 32],
}

/// One in-memory review. A preview writes nothing; Apply consumes it.
pub(crate) struct LocalWizardRunPlan {
    installation: u64,
    profile: u64,
    at: ProfileRevision,
    /// The reviewed installation/data identities and the recorded binding
    /// revision. A relocated, rebound or otherwise changed pair is stale.
    installation_identity: RootIdentity,
    data_identity: RootIdentity,
    installation_revision: [u8; 32],
    release: &'static skse64::Release,
    entries: Vec<ArtifactDigest>,
    /// Each target's presence as Preview observed it, in release order.
    presence: Vec<Destination>,
    pub plan: LocalWizardPlan,
}

/// Why a supplied artifact directory was not admitted.
enum ArtifactRefusal {
    /// The directory or a declared entry is absent or unreadable.
    Missing,
    /// An unreviewed regular file, a non-regular declared entry, or a supplied
    /// file that could not be observed as a stable external regular file.
    Invalid,
}

/// The result of writing the durable record. `Held` models a cut before the
/// rename made the record visible.
enum RecordWrite {
    Published(PathBuf),
    Held,
}

/// One effect this Apply published, recorded in publication order for undo.
#[derive(Clone)]
struct PublishedEffect {
    root: PathBuf,
    target: String,
    len: u64,
    sha256: [u8; 32],
}

/// The record file name prefix a non-no-op apply owns. Recovery reads only
/// these app-owned files; an unrelated file below the directory is left alone.
const WIZARD_RECORD_PREFIX: &str = "wizard-record-";
const WIZARD_RECORD_SUFFIX: &str = ".json";
const WIZARD_RECORD_TEMP_SUFFIX: &str = ".json.tmp";

/// Records store identifiers and digests for the reviewed effect count, never
/// artifact bytes or document content. The read cap refuses an oversized file
/// before decoding, so recovery cannot grow with what a record names.
const MAX_WIZARD_RECORD_BYTES: u64 = 64 * 1024;
const MAX_WIZARD_EFFECTS: usize = 64;

/// One durable in-flight publication. It is written before the first effect is
/// published and removed only once every named effect is resolved. The stage
/// identity is the record file name, so the record cannot name another
/// directory.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WizardRecoveryRecord {
    version: u32,
    plan_id: String,
    /// The nonce half of the record file name. It binds the record to the stage
    /// `run-<planId>-<nonce>` without storing a path.
    nonce: String,
    roots: Vec<WizardRecoveryRoot>,
    effects: Vec<WizardRecoveryEffect>,
}

/// One participating role root and the directory identity observed when the
/// record was written.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WizardRecoveryRoot {
    path: String,
    identity: String,
}

/// One pending effect: root, role-relative target and the exact published
/// length and digest.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WizardRecoveryEffect {
    root: String,
    target: String,
    len: u64,
    sha256: String,
}

impl WizardRecoveryRecord {
    fn effect_count_bounded(&self) -> bool {
        !self.roots.is_empty()
            && !self.effects.is_empty()
            && self.effects.len() <= MAX_WIZARD_EFFECTS
    }
}

/// The `<planId>-<nonce>` identity encoded in one owned file name.
fn record_identity<'a>(name: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
    let stem = name
        .strip_prefix(WIZARD_RECORD_PREFIX)?
        .strip_suffix(suffix)?;
    let (plan_id, nonce) = stem.split_once('-')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    (digits(plan_id) && digits(nonce)).then_some((plan_id, nonce))
}

/// The stage directory derived exactly from the record's own file name.
fn record_stage<'a>(directory: &Path, name: &'a str) -> Option<(&'a str, &'a str, PathBuf)> {
    let (plan_id, nonce) = record_identity(name, WIZARD_RECORD_SUFFIX)?;
    Some((
        plan_id,
        nonce,
        directory.join(format!("run-{plan_id}-{nonce}")),
    ))
}

impl Workspace {
    /// Undo a publication that failed in this process. An unresolved undo arms
    /// the same write gate a restart recovery would, so this session cannot
    /// publish beside the retained record.
    fn rollback_local_wizard(
        &mut self,
        staging_root: &Path,
        record_path: &Path,
        published: &[PublishedEffect],
        original: WireError,
    ) -> WireError {
        let error = rollback(staging_root, record_path, published, original);
        if error.code == Code::RecoveryConflict {
            self.wizard_recovery_error = Some(error.clone());
        }
        error
    }

    /// A cleanup that could not remove the stage leaves its record pending.
    /// Arm the same gate a restart recovery would, so this session cannot
    /// publish beside it.
    fn arm_wizard_recovery(&mut self) -> WireError {
        let error = recovery_conflict();
        self.wizard_recovery_error = Some(error.clone());
        error
    }

    pub(crate) fn recover_local_wizards(&self) -> Result<(), WireError> {
        let directory = self.app_data.join("wizards");
        let entries = match fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(recovery_conflict()),
        };
        let mut conflict = false;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    conflict = true;
                    continue;
                }
            };
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(_) => {
                    conflict = true;
                    continue;
                }
            };
            if !file_type.is_file() {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            // A record temporary is never read: a death during its write left
            // no visible record and nothing published. Only an owned name is
            // removed; an unrelated file is left alone.
            if record_identity(&name, WIZARD_RECORD_TEMP_SUFFIX).is_some() {
                if fs::remove_file(entry.path()).is_err() {
                    conflict = true;
                }
                continue;
            }
            if !name.starts_with(WIZARD_RECORD_PREFIX) || !name.ends_with(WIZARD_RECORD_SUFFIX) {
                continue;
            }
            match resolve_wizard_record(&directory, &name) {
                Ok(true) => {}
                Ok(false) | Err(_) => conflict = true,
            }
        }
        if conflict {
            Err(recovery_conflict())
        } else {
            Ok(())
        }
    }

    /// Write the one durable record that makes an interrupted publication
    /// recoverable. The bytes are written and flushed to an app-owned temporary
    /// name, then renamed into place, so a cut during the write leaves no
    /// visible record. The containing directory is synced before the caller
    /// creates a stage or publishes anything.
    fn write_wizard_record(
        &self,
        record: &WizardRecoveryRecord,
        name: &str,
        crash_before_rename: bool,
    ) -> Result<RecordWrite, WireError> {
        let bytes = serde_json::to_vec(record).map_err(|_| WireError::new(Code::Io))?;
        if bytes.len() as u64 > MAX_WIZARD_RECORD_BYTES {
            return Err(WireError::new(Code::Io));
        }
        let directory = self.app_data.join("wizards");
        let handle = marduk_platform::open_private_directory(&directory)
            .map_err(|_| WireError::new(Code::Io))?;
        let temporary_name = format!("{name}.tmp");
        let temporary = marduk_platform::private_child_path(&handle, &temporary_name)
            .map_err(|_| WireError::new(Code::Io))?;
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&temporary)
            .map_err(|_| WireError::new(Code::Io))?;
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        if written.is_err() {
            let _ = fs::remove_file(&temporary);
            return Err(WireError::new(Code::Io));
        }
        if crash_before_rename {
            // The cut happens after the bytes are durable and before the name
            // is visible. Only the owned temporary may remain.
            return Ok(RecordWrite::Held);
        }
        if marduk_platform::effects::move_noreplace_in(&handle, &directory, &temporary_name, name)
            .is_err()
        {
            let _ = fs::remove_file(&temporary);
            return Err(WireError::new(Code::Io));
        }
        #[cfg(any(target_os = "linux", windows))]
        if marduk_platform::effects::sync_bound_directory(&handle, &directory).is_err() {
            // The rename may be durable even though its sync failed. A record
            // that cannot be unlinked is still pending, so the caller gates
            // this session rather than reporting a plain write failure.
            return Err(if remove_wizard_record(&directory.join(name)) {
                WireError::new(Code::Io)
            } else {
                recovery_conflict()
            });
        }
        Ok(RecordWrite::Published(directory.join(name)))
    }

    pub(crate) fn local_wizard_preview(
        &mut self,
        args: LocalWizardPreviewArgs,
    ) -> Result<LocalWizardPlan, WireError> {
        // No qualified physical game-root effect exists off the pinned Linux
        // witness, so no plan can be bound and nothing is written.
        if !cfg!(target_os = "linux") {
            return Err(super::unsupported_effect());
        }
        // The wizard token is checked before anything else so an unknown name
        // can never be treated as another release.
        if args.wizard != skse64::WIZARD {
            return Err(WireError::new(Code::InvalidRequest));
        }
        // A version or distribution outside the reviewed table is refused, not
        // inferred from the supplied file names.
        let release = skse64::release(&args.version, &args.distribution)
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;

        let installation = parse_id(&args.installation_id)?;
        let at = parse_revision(&args.at_revision)?;
        let selected = self.selected_pair()?;
        if selected.id != installation {
            return Err(WireError::new(Code::StalePlan));
        }
        let profile = self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if self
            .catalog
            .profile_token(ProfileId::new(profile))
            .map_err(import_error)?
            != at
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if selected.game_key != skse64::GAME {
            return Err(WireError::with_message(
                Code::InvalidRequest,
                "this wizard is not reviewed for the detected title",
            ));
        }
        let installation_revision = self
            .journal
            .installation_revision(installation)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        let title = game(&selected.game_key)?;
        super::optional_actions::tool(title.tools(), marduk_games::ToolKind::Skse64)?;
        let layout = *title.layout();
        let data_root = super::tools::bound_data_root(&selected, &layout)
            .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;

        let artifact = Path::new(&args.artifact);
        if !artifact.is_absolute() {
            return Err(WireError::new(Code::InvalidPath));
        }
        let entries = observe_artifact(artifact, release).map_err(|reason| match reason {
            ArtifactRefusal::Missing => WireError::new(Code::MissingPrerequisite),
            ArtifactRefusal::Invalid => WireError::new(Code::InvalidRequest),
        })?;

        let mut present = 0usize;
        let mut absent = 0usize;
        let mut presence = Vec::with_capacity(entries.len());
        for (entry, supplied) in release.entries.iter().zip(&entries) {
            let path = role_target(&selected.locator, &data_root, entry.role, entry.target)?;
            match observe_destination(&path, supplied.len, &supplied.sha256) {
                Ok(Destination::Same) => {
                    present += 1;
                    presence.push(Destination::Same);
                }
                Ok(Destination::Absent) => {
                    absent += 1;
                    presence.push(Destination::Absent);
                }
                Ok(Destination::Different) => return Err(WireError::new(Code::TargetCollision)),
                Err(error) => return Err(error),
            }
        }
        let state = if present == release.entries.len() {
            LocalWizardState::Complete
        } else if absent == release.entries.len() {
            LocalWizardState::Absent
        } else {
            LocalWizardState::Partial
        };

        let mut artifact_entries = Vec::with_capacity(entries.len());
        let mut files = Vec::with_capacity(entries.len());
        for (entry, supplied) in release.entries.iter().zip(&entries) {
            artifact_entries.push(LocalWizardArtifactEntry {
                path: entry.source.to_owned(),
                len: supplied.len,
                sha256: hex(&supplied.sha256),
            });
            files.push(LocalWizardFile {
                role: Role::of(entry.role)?,
                source: entry.source.to_owned(),
                target: entry.target.to_owned(),
                len: supplied.len,
                sha256: hex(&supplied.sha256),
            });
        }

        let id = self.plans.next_id();
        let plan = LocalWizardPlan {
            plan_id: decimal(id),
            wizard: skse64::WIZARD.to_owned(),
            version: release.version.to_owned(),
            distribution: release.distribution.to_owned(),
            runtime: release.runtime.to_owned(),
            game_key: selected.game_key.clone(),
            artifact: text(artifact)?,
            artifact_entries,
            files,
            state,
            profile_id: decimal(profile),
            at: at.to_hex(),
        };
        self.wizard_plans.insert(
            id,
            LocalWizardRunPlan {
                installation,
                profile,
                at,
                installation_identity: selected.installation,
                data_identity: selected.data,
                installation_revision,
                release,
                entries,
                presence,
                plan: plan.clone(),
            },
        );
        Ok(plan)
    }

    pub(crate) fn local_wizard_apply(
        &mut self,
        args: LocalWizardApplyArgs,
    ) -> Result<LocalWizardApplied, WireError> {
        // An unresolved restart recovery owns the game root. Nothing may be
        // staged or published until the record is resolved.
        if let Some(error) = &self.wizard_recovery_error {
            return Err(error.clone());
        }
        let installation = parse_id(&args.installation_id)?;
        let plan_id = parse_id(&args.plan_id)?;
        let stored = match self.wizard_plans.remove(&plan_id) {
            Some(plan) => plan,
            None => return Err(WireError::new(Code::StalePlan)),
        };
        if stored.installation != installation {
            return Err(WireError::new(Code::StalePlan));
        }
        let selected = self.selected_pair()?;
        if selected.id != stored.installation {
            return Err(WireError::new(Code::StalePlan));
        }
        if self
            .catalog
            .selected_profile(stored.installation)
            .map_err(import_error)?
            != Some(stored.profile)
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if self
            .catalog
            .profile_token(ProfileId::new(stored.profile))
            .map_err(import_error)?
            != stored.at
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if selected.game_key != stored.plan.game_key {
            return Err(WireError::new(Code::StalePlan));
        }
        let installation_revision = self
            .journal
            .installation_revision(stored.installation)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if installation_revision != stored.installation_revision
            || selected.installation != stored.installation_identity
            || selected.data != stored.data_identity
        {
            return Err(WireError::new(Code::StalePlan));
        }
        // A deployment owns the live game root. Its targets are not wizard
        // installs, so an active, pending or marked binding refuses before the
        // no-op decision or any stage.
        if selected.active_generation.is_some() {
            return Err(active_deployment_refusal());
        }
        if selected.pending.is_some() {
            return Err(recovery_refusal());
        }
        let binding = self
            .reopen(&selected)
            .map_err(|_| WireError::new(Code::StalePlan))?;
        if matches!(self.marker_owner(&binding)?, DeploymentOwner::Owned(_)) {
            return Err(active_deployment_refusal());
        }
        let layout = *game(&selected.game_key)?.layout();
        // Both the game root and the Data root are re-proved through the
        // recorded installation identity and bound pair.
        let data_root = super::tools::bound_data_root(&selected, &layout)
            .ok_or_else(|| WireError::new(Code::StalePlan))?;

        let artifact = PathBuf::from(&stored.plan.artifact);
        let entries = match observe_artifact(&artifact, stored.release) {
            Ok(entries)
                if entries.iter().zip(&stored.entries).all(|(live, reviewed)| {
                    live.len == reviewed.len && live.sha256 == reviewed.sha256
                }) =>
            {
                entries
            }
            _ => return Err(WireError::new(Code::StalePlan)),
        };

        // Observe every destination before any write and compare it with the
        // presence the plan reviewed. A removed identical target, a newly
        // present one or any other change is stale; only reviewed-absent
        // targets are creates.
        let mut pending = Vec::new();
        for (index, (entry, supplied)) in stored.release.entries.iter().zip(&entries).enumerate() {
            let root = role_root(&selected.locator, &data_root, entry.role)?;
            let path = join_relative(&root, entry.target)?;
            let live = match observe_destination(&path, supplied.len, &supplied.sha256) {
                Ok(live) => live,
                Err(error) => return Err(error),
            };
            if live != stored.presence[index] {
                return Err(WireError::new(Code::StalePlan));
            }
            match live {
                Destination::Absent => pending.push((index, *supplied, root)),
                Destination::Same => {}
                Destination::Different => return Err(WireError::new(Code::StalePlan)),
            }
        }

        if pending.is_empty() {
            // An exactly installed release is a no-op: no stage, no write and
            // no replaced name.
            return Ok(LocalWizardApplied {
                plan_id: stored.plan.plan_id,
                wizard: stored.plan.wizard,
                version: stored.plan.version,
                distribution: stored.plan.distribution,
                game_key: stored.plan.game_key,
                no_op: true,
                files: Vec::new(),
                artifact_kept: true,
                stage_removed: true,
            });
        }

        // Every participating role root and the identity observed now, plus
        // each pending effect's exact length and digest. No artifact bytes and
        // no user content are recorded.
        let mut roots: Vec<WizardRecoveryRoot> = Vec::new();
        let mut root_text = Vec::with_capacity(pending.len());
        for (_, _, root) in &pending {
            let path = text(root).map_err(|_| WireError::new(Code::Io))?;
            if !roots.iter().any(|entry| entry.path == path) {
                let identity = marduk_platform::effects::directory_identity(root)
                    .map_err(|_| WireError::new(Code::Io))?;
                roots.push(WizardRecoveryRoot {
                    identity: super::outputs::identity_token(identity.evidence()),
                    path: path.clone(),
                });
            }
            root_text.push(path);
        }
        let effects: Vec<WizardRecoveryEffect> = pending
            .iter()
            .zip(&root_text)
            .map(|((index, reviewed, _), root)| WizardRecoveryEffect {
                root: root.clone(),
                target: stored.release.entries[*index].target.to_owned(),
                len: reviewed.len,
                sha256: hex(&reviewed.sha256),
            })
            .collect();
        if effects.len() > MAX_WIZARD_EFFECTS {
            return Err(WireError::new(Code::Io));
        }

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let staging_root = self
            .app_data
            .join("wizards")
            .join(format!("run-{plan_id}-{nonce}"));

        // One durable record before the first publication. Its name is the
        // stage identity, and it is only visible after the synced rename.
        let record = WizardRecoveryRecord {
            version: 1,
            plan_id: stored.plan.plan_id.clone(),
            nonce: nonce.to_string(),
            roots,
            effects,
        };
        let record_name = format!(
            "{WIZARD_RECORD_PREFIX}{}-{nonce}{WIZARD_RECORD_SUFFIX}",
            stored.plan.plan_id
        );
        let crash_before_record = self.proof.wizard_crash_before_record;
        self.proof.wizard_crash_before_record = false;
        let record_path = match self.write_wizard_record(&record, &record_name, crash_before_record)
        {
            Ok(RecordWrite::Published(path)) => path,
            Ok(RecordWrite::Held) => return Err(WireError::new(Code::Io)),
            // A record the writer could not remove stays pending: gate this
            // session exactly as a restart recovery would.
            Err(error) if error.code == Code::RecoveryConflict => {
                return Err(self.arm_wizard_recovery());
            }
            Err(error) => return Err(error),
        };

        // The record is visible before the stage exists, so a crash can never
        // leave a stage without the record that derives its identity.
        if marduk_platform::open_private_directory(&staging_root).is_err() {
            return Err(if discard_run(&staging_root, &record_path) {
                WireError::new(Code::Io)
            } else {
                self.arm_wizard_recovery()
            });
        }

        // Stage every pending file as a new app-owned 0600 copy, verified
        // against the reviewed length and digest before any publication.
        for (index, reviewed, _) in &pending {
            let entry = &stored.release.entries[*index];
            let source = artifact.join(entry.source);
            let staged = match join_relative(&staging_root, entry.target) {
                Ok(staged) => staged,
                Err(error) => {
                    return Err(if discard_run(&staging_root, &record_path) {
                        error
                    } else {
                        self.arm_wizard_recovery()
                    });
                }
            };
            if let Some(parent) = staged.parent() {
                if parent != staging_root {
                    if let Err(error) = super::outputs::ensure_parent(&staging_root, parent) {
                        return Err(if discard_run(&staging_root, &record_path) {
                            error
                        } else {
                            self.arm_wizard_recovery()
                        });
                    }
                }
            }
            if let Err(error) =
                super::outputs::stage_copy(&source, &staged, reviewed.len, &reviewed.sha256)
            {
                let error = match error {
                    super::outputs::StageCopyError::Source | super::outputs::StageCopyError::Io => {
                        WireError::new(Code::Io)
                    }
                    super::outputs::StageCopyError::Mismatch => WireError::new(Code::StalePlan),
                };
                return Err(if discard_run(&staging_root, &record_path) {
                    error
                } else {
                    self.arm_wizard_recovery()
                });
            }
        }

        let mut published: Vec<PublishedEffect> = Vec::new();
        let mut files = Vec::with_capacity(pending.len());
        for (ordinal, (index, reviewed, root)) in pending.iter().enumerate() {
            let ordinal = ordinal as u32 + 1;
            let entry = &stored.release.entries[*index];
            if self.proof.wizard_effect_failure == Some(ordinal) {
                // The witness forces this publication to fail before it writes.
                self.proof.wizard_effect_failure = None;
                let error = self.rollback_local_wizard(
                    &staging_root,
                    &record_path,
                    &published,
                    WireError::new(Code::Io),
                );
                return Err(error);
            }
            let staged = match join_relative(&staging_root, entry.target) {
                Ok(staged) => staged,
                Err(error) => {
                    let error =
                        self.rollback_local_wizard(&staging_root, &record_path, &published, error);
                    return Err(error);
                }
            };
            let effect = PublishedEffect {
                root: root.clone(),
                target: entry.target.to_owned(),
                len: reviewed.len,
                sha256: reviewed.sha256,
            };
            let post_publish_failure = self.proof.wizard_post_publish_failure == Some(ordinal);
            if post_publish_failure {
                self.proof.wizard_post_publish_failure = None;
            }
            let crash_before_link = self.proof.wizard_crash_before_link == Some(ordinal);
            if crash_before_link {
                self.proof.wizard_crash_before_link = None;
            }
            let result = {
                let journal = &mut published;
                publish_wizard_target(
                    &staged,
                    root,
                    entry.target,
                    reviewed.len,
                    &reviewed.sha256,
                    crash_before_link,
                    &mut || {
                        // Runs immediately after the link, before the
                        // directory sync and destination reread. A failure from
                        // here models either later check and still leaves the
                        // create recorded.
                        journal.push(effect.clone());
                        if post_publish_failure {
                            return Err(WireError::new(Code::Io));
                        }
                        Ok(())
                    },
                )
            };
            match result {
                Ok(WizardPublishOutcome::Published) => {}
                Ok(WizardPublishOutcome::Cut) => {
                    // A process cut before the link: the record and stage stay,
                    // the destination has no entry, and no undo runs.
                    return Err(WireError::new(Code::Io));
                }
                Err(error) => {
                    let error =
                        self.rollback_local_wizard(&staging_root, &record_path, &published, error);
                    return Err(error);
                }
            }
            if self.proof.wizard_crash_after == Some(ordinal) {
                // A process cut: the record and the stage stay exactly as the
                // interrupted publication left them, and no undo runs.
                self.proof.wizard_crash_after = None;
                return Err(WireError::new(Code::Io));
            }
            files.push(stored.plan.files[*index].clone());
        }

        let stage_removed = if self.proof.wizard_stage_removal_failure {
            self.proof.wizard_stage_removal_failure = false;
            false
        } else {
            super::outputs::remove_stage(&staging_root)
        };
        if !stage_removed {
            // The record stays because the stage is still present. Gate this
            // session until a restart resolves the same record.
            return Err(self.arm_wizard_recovery());
        }
        // The stage is gone, so the record may now be unlinked. A record that
        // cannot be removed is still pending and gates later writes.
        if !remove_wizard_record(&record_path) {
            return Err(self.arm_wizard_recovery());
        }
        Ok(LocalWizardApplied {
            plan_id: stored.plan.plan_id,
            wizard: stored.plan.wizard,
            version: stored.plan.version,
            distribution: stored.plan.distribution,
            game_key: stored.plan.game_key,
            no_op: false,
            files,
            artifact_kept: true,
            stage_removed,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Destination {
    Absent,
    Same,
    Different,
}

/// Observe one destination leaf without following it. The reviewed bytes are
/// the only present state Apply may skip; anything else is a difference the
/// caller refuses.
fn observe_destination(path: &Path, len: u64, sha256: &[u8; 32]) -> Result<Destination, WireError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(
            match marduk_platform::effects::observe_external_file(path) {
                Ok(live) if live.len == len && live.sha256 == *sha256 => Destination::Same,
                Ok(_) => Destination::Different,
                Err(_) => Destination::Different,
            },
        ),
        Ok(_) => Ok(Destination::Different),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Destination::Absent),
        Err(_) => Err(WireError::new(Code::Io)),
    }
}

/// The role-relative destination below the verified root for one declared role.
fn role_root(game_root: &Path, data_root: &Path, role: RootRole) -> Result<PathBuf, WireError> {
    match role {
        RootRole::GameRoot => Ok(game_root.to_path_buf()),
        RootRole::Data => Ok(data_root.to_path_buf()),
        RootRole::PluginSettings | RootRole::GameIni => Err(super::unsupported_effect()),
    }
}

fn role_target(
    game_root: &Path,
    data_root: &Path,
    role: RootRole,
    target: &str,
) -> Result<PathBuf, WireError> {
    join_relative(&role_root(game_root, data_root, role)?, target)
}

/// One wizard publication. `Cut` models a process death after the anonymous
/// destination copy was verified and before the link made it visible.
enum WizardPublishOutcome {
    Published,
    Cut,
}

/// Publish one staged file through an anonymous file in the destination
/// directory. The bytes are copied, flushed and verified before the link, so a
/// cut before the link leaves no destination entry and no named temporary.
#[cfg(target_os = "linux")]
fn publish_wizard_target(
    staged: &Path,
    root: &Path,
    target: &str,
    len: u64,
    sha256: &[u8; 32],
    cut_before_link: bool,
    record_created: &mut dyn FnMut() -> Result<(), WireError>,
) -> Result<WizardPublishOutcome, WireError> {
    let destination = join_relative(root, target)?;
    let parent = destination
        .parent()
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    super::outputs::ensure_parent(root, parent)?;
    let directory =
        marduk_platform::effects::open_directory(parent).map_err(|_| WireError::new(Code::Io))?;
    let mut anonymous = marduk_platform::effects::anonymous_private_file(&directory).map_err(
        |error| match error {
            marduk_core::root_identity::RootError::UnsupportedTarget(_) => {
                super::unsupported_effect()
            }
            _ => WireError::new(Code::Io),
        },
    )?;

    let mut input = fs::File::open(staged).map_err(|_| WireError::new(Code::Io))?;
    let mut hasher = Sha256::new();
    let mut copied = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| WireError::new(Code::Io))?;
        if read == 0 {
            break;
        }
        anonymous
            .write_all(&buffer[..read])
            .map_err(|_| WireError::new(Code::Io))?;
        hasher.update(&buffer[..read]);
        copied += read as u64;
    }
    anonymous
        .flush()
        .and_then(|()| anonymous.sync_all())
        .map_err(|_| WireError::new(Code::Io))?;
    let copied_sha256: [u8; 32] = hasher.finalize().into();
    if copied != len || copied_sha256 != *sha256 {
        return Err(WireError::new(Code::StalePlan));
    }
    if cut_before_link {
        return Ok(WizardPublishOutcome::Cut);
    }

    let leaf = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    marduk_platform::effects::link_anonymous_into(&anonymous, &directory, leaf).map_err(
        |error| match error {
            marduk_core::root_identity::RootError::TargetUnavailable => {
                WireError::new(Code::StalePlan)
            }
            marduk_core::root_identity::RootError::OutsideBoundary
            | marduk_core::root_identity::RootError::UnsupportedTarget(_) => {
                super::unsupported_effect()
            }
            _ => WireError::new(Code::Io),
        },
    )?;
    record_created()?;
    marduk_platform::effects::sync_directory(parent).map_err(|_| WireError::new(Code::Io))?;
    match marduk_platform::effects::fingerprint_path(&destination) {
        Ok(live) if live.len == len && live.sha256 == *sha256 => {
            Ok(WizardPublishOutcome::Published)
        }
        _ => Err(WireError::new(Code::Io)),
    }
}

#[cfg(not(target_os = "linux"))]
fn publish_wizard_target(
    _staged: &Path,
    _root: &Path,
    _target: &str,
    _len: u64,
    _sha256: &[u8; 32],
    _cut_before_link: bool,
    _record_created: &mut dyn FnMut() -> Result<(), WireError>,
) -> Result<WizardPublishOutcome, WireError> {
    Err(super::unsupported_effect())
}

/// The exact declared regular files of one supplied artifact directory, in
/// release order. Extra regular files and non-regular declared entries are
/// refused; a missing directory or declared entry is a prerequisite.
fn observe_artifact(
    artifact: &Path,
    release: &skse64::Release,
) -> Result<Vec<ArtifactDigest>, ArtifactRefusal> {
    let metadata = fs::symlink_metadata(artifact).map_err(|_| ArtifactRefusal::Missing)?;
    if !metadata.file_type().is_dir() {
        return Err(ArtifactRefusal::Missing);
    }

    let mut observed = Vec::with_capacity(release.entries.len());
    let mut declared: Vec<&OsStr> = release
        .entries
        .iter()
        .map(|entry| OsStr::new(entry.source))
        .collect();
    declared.sort_unstable();
    for entry in fs::read_dir(artifact).map_err(|_| ArtifactRefusal::Missing)? {
        let entry = entry.map_err(|_| ArtifactRefusal::Missing)?;
        // Names are compared as OS strings, so an unmatched non-UTF-8 entry is
        // classified by its file type instead of being refused for its spelling.
        if declared
            .binary_search(&entry.file_name().as_os_str())
            .is_ok()
        {
            continue;
        }
        // Only unreviewed regular files (or links that could stand in for one)
        // are refused; a stray directory is not this operation's payload.
        let metadata = entry.metadata().map_err(|_| ArtifactRefusal::Missing)?;
        if metadata.file_type().is_file() || metadata.file_type().is_symlink() {
            return Err(ArtifactRefusal::Invalid);
        }
    }

    for entry in release.entries {
        let path = artifact.join(entry.source);
        let metadata = fs::symlink_metadata(&path).map_err(|_| ArtifactRefusal::Missing)?;
        if !metadata.file_type().is_file() {
            return Err(ArtifactRefusal::Invalid);
        }
        let live =
            marduk_platform::effects::observe_external_file(&path).map_err(
                |error| match error {
                    marduk_core::root_identity::RootError::UnsupportedTarget(_) => {
                        ArtifactRefusal::Invalid
                    }
                    _ => ArtifactRefusal::Missing,
                },
            )?;
        observed.push(ArtifactDigest {
            len: live.len,
            sha256: live.sha256,
        });
    }
    Ok(observed)
}

/// Undo every published effect in reverse order, then remove the stage and its
/// record. A target is removed only while it still holds exactly the recorded
/// bytes; any undo that cannot prove them leaves that target alone, keeps the
/// verified stage and record, and reports a recovery conflict instead of the
/// original failure.
fn rollback(
    staging_root: &Path,
    record_path: &Path,
    published: &[PublishedEffect],
    original: WireError,
) -> WireError {
    let mut conflict = false;
    for effect in published.iter().rev() {
        let path = match join_relative(&effect.root, &effect.target) {
            Ok(path) => path,
            Err(_) => {
                conflict = true;
                continue;
            }
        };
        let proven = match marduk_platform::effects::fingerprint_path(&path) {
            Ok(live) => live.len == effect.len && live.sha256 == effect.sha256,
            Err(_) => false,
        };
        if !proven || fs::remove_file(&path).is_err() {
            conflict = true;
        }
    }
    if conflict {
        return WireError::new(Code::RecoveryConflict);
    }
    if !discard_run(staging_root, record_path) {
        return WireError::new(Code::RecoveryConflict);
    }
    original
}

/// Drop an unpublished run stage and then its record. Nothing was published,
/// so removing both cannot lose a target's bytes. The record is unlinked only
/// after the stage is gone; a failed stage removal keeps it pending.
fn discard_run(staging_root: &Path, record_path: &Path) -> bool {
    if !remove_wizard_stage(staging_root) {
        return false;
    }
    remove_wizard_record(record_path)
}

/// Remove one wizard run stage, treating a stage that was never created as
/// already removed. Stage creation can fail before the directory exists, and
/// nothing was published from a stage that is absent.
fn remove_wizard_stage(staging_root: &Path) -> bool {
    super::outputs::remove_stage(staging_root)
        || fs::symlink_metadata(staging_root)
            .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

fn remove_wizard_record(path: &Path) -> bool {
    let removed = match fs::remove_file(path) {
        Ok(()) => true,
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    };
    if removed {
        // The directory exists only for run stages and records; drop it once
        // the last one is gone. A concurrent run leaves it populated.
        if let Some(parent) = path.parent() {
            let _ = fs::remove_dir(parent);
        }
    }
    removed
}

fn recovery_conflict() -> WireError {
    WireError::new(Code::RecoveryConflict)
}

/// Resolve one recorded run: re-prove every stored root identity, then remove
/// only the targets whose live length and digest are exactly the recorded ones.
/// An absent target is already resolved; a mismatch leaves the target alone.
/// The stage and record are removed only when every effect resolved.
fn resolve_wizard_record(directory: &Path, name: &str) -> Result<bool, WireError> {
    let path = directory.join(name);
    let Some((plan_id, nonce, stage)) = record_stage(directory, name) else {
        return Ok(false);
    };
    let record = read_wizard_record(&path)?;
    // The file name is the record's identity; a record whose plan or nonce
    // does not match its name is not allowed to name or remove any directory.
    if record.plan_id != plan_id || record.nonce != nonce {
        return Ok(false);
    }

    // A moved, replaced or redirected root leaves every one of its targets
    // untouched and keeps the run conflicted.
    for root in &record.roots {
        let identity = marduk_platform::effects::directory_identity(Path::new(&root.path))
            .map_err(|_| recovery_conflict())?;
        if super::outputs::identity_token(identity.evidence()) != root.identity {
            return Ok(false);
        }
    }

    let mut conflict = false;
    for effect in &record.effects {
        let Some(root) = record.roots.iter().find(|root| root.path == effect.root) else {
            conflict = true;
            continue;
        };
        let target = match join_relative(Path::new(&root.path), &effect.target) {
            Ok(target) => target,
            Err(_) => {
                conflict = true;
                continue;
            }
        };
        match fs::symlink_metadata(&target) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(metadata) if metadata.file_type().is_file() => {
                let proven = marduk_platform::effects::fingerprint_path(&target)
                    .is_ok_and(|live| live.len == effect.len && hex(&live.sha256) == effect.sha256);
                if !proven {
                    conflict = true;
                    continue;
                }
                if fs::remove_file(&target).is_err() {
                    conflict = true;
                }
            }
            _ => conflict = true,
        }
    }
    if conflict {
        return Ok(false);
    }

    match fs::symlink_metadata(&stage) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Ok(metadata) if metadata.file_type().is_dir() => {
            if fs::remove_dir_all(&stage).is_err() {
                return Ok(false);
            }
        }
        _ => return Ok(false),
    }
    match fs::remove_file(&path) {
        Ok(()) => {
            let _ = fs::remove_dir(directory);
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(_) => Ok(false),
    }
}

/// Read one bounded record. A malformed, oversized or substituted file is a
/// recovery conflict rather than an empty record.
fn read_wizard_record(path: &Path) -> Result<WizardRecoveryRecord, WireError> {
    let file = marduk_platform::open_private_file(path).map_err(|_| recovery_conflict())?;
    let mut bytes = Vec::new();
    file.take(MAX_WIZARD_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| recovery_conflict())?;
    if bytes.len() as u64 > MAX_WIZARD_RECORD_BYTES {
        return Err(recovery_conflict());
    }
    let record: WizardRecoveryRecord =
        serde_json::from_slice(&bytes).map_err(|_| recovery_conflict())?;
    if record.version != 1 || !record.effect_count_bounded() {
        return Err(recovery_conflict());
    }
    Ok(record)
}
