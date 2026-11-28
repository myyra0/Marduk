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

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::root_identity::{Fingerprint, GameLayout, NativeIdentity, RootIdentity};
use marduk_core::targets::RelativePath;
use marduk_games::tools::xedit;
use marduk_platform::process::{ToolRun, ToolRunError, run_tool};
use marduk_storage::operation_journal::SelectedInstallation;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{
    Code, WireError, Workspace, decimal, game, hex, import_error, join_relative, parse_id,
    parse_revision,
};

/// The complete reviewed environment. Nothing is inherited and no client value
/// is added.
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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
    pub conflict: super::outputs::OutputConflictChoice,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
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

/// One in-memory review. A preview writes nothing; Apply consumes it.
pub(crate) struct ToolRunPlan {
    installation: u64,
    profile: u64,
    at: ProfileRevision,
    data_identity: RootIdentity,
    executable_identity: NativeIdentity,
    executable_len: u64,
    executable_sha256: [u8; 32],
    marker_len: u64,
    marker_sha256: [u8; 32],
    output_root: PathBuf,
    staging_root: PathBuf,
    staging_data: PathBuf,
    pub plan: ToolPlan,
}

impl Workspace {
    pub(crate) fn tool_preview(&mut self, args: ToolPreviewArgs) -> Result<ToolPlan, WireError> {
        // A platform without a qualified tool-run route refuses before any
        // identity, directory or process work.
        if !cfg!(target_os = "linux") {
            return Err(super::unsupported_effect());
        }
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

        let mode =
            xedit::Mode::parse(&args.mode).map_err(|_| WireError::new(Code::InvalidRequest))?;
        let executable = Path::new(&args.executable);
        if !executable.is_absolute() {
            return Err(WireError::new(Code::InvalidPath));
        }
        let executable_live = executable_fingerprint(executable)
            .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;

        let layout = game(&selected.game_key)?.layout;
        let data_root = bound_data_root(&selected, &layout)
            .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;
        let marker =
            RelativePath::parse(&args.marker).map_err(|_| WireError::new(Code::InvalidPath))?;
        if marker.as_str().eq_ignore_ascii_case(xedit::ARTIFACT) {
            // The tool may not publish the staged input as its own generated
            // output: the artifact name is reserved for the tool's result.
            return Err(WireError::new(Code::InvalidName));
        }
        let marker_path = join_relative(&data_root, marker.as_str())?;
        let marker_live = marker_fingerprint(&marker_path)
            .map_err(|_| WireError::new(Code::MissingPrerequisite))?;

        let destination = approved_component(&args.destination)?;
        let output_root = self.app_data.join("generated").join(&destination);
        super::outputs::refuse_conflict(&output_root, xedit::ARTIFACT, args.conflict)?;
        let collision = match fs::symlink_metadata(output_root.join(xedit::ARTIFACT)) {
            Ok(metadata) if metadata.file_type().is_file() => ToolCollision::Replace,
            _ => ToolCollision::Clear,
        };

        let id = self.plans.next_id();
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let staging_root = self
            .app_data
            .join("tools")
            .join(format!("run-{id}-{nonce}"));
        let data_name = data_root
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;
        let staging_data = staging_root.join(data_name);
        let effect = xedit::plan(&xedit::Invocation {
            executable,
            data: &staging_data,
            mode,
        })
        .map_err(|error| match error {
            xedit::Error::Mode => WireError::new(Code::InvalidRequest),
            xedit::Error::RelativePath | xedit::Error::NotUtf8 => WireError::new(Code::InvalidPath),
        })?;

        let plan = ToolPlan {
            plan_id: decimal(id),
            mode: mode.as_str().to_owned(),
            executable: text(&effect.executable)?,
            executable_sha256: hex(&executable_live.sha256),
            argv: effect.argv,
            working_directory: text(&effect.working_directory)?,
            environment: vec![ToolEnvironment {
                name: "PATH".to_owned(),
                value: PATH.to_owned(),
            }],
            data_root: text(&data_root)?,
            marker: marker.as_str().to_owned(),
            staging_data: text(&staging_data)?,
            output_root: text(&output_root)?,
            artifact: xedit::ARTIFACT.to_owned(),
            collision,
            profile_id: decimal(profile),
            at: at.to_hex(),
        };
        self.tool_plans.insert(
            id,
            ToolRunPlan {
                installation,
                profile,
                at,
                data_identity: selected.data.clone(),
                executable_identity: executable_live.identity,
                executable_len: executable_live.len,
                executable_sha256: executable_live.sha256,
                marker_len: marker_live.len,
                marker_sha256: marker_live.sha256,
                output_root,
                staging_root,
                staging_data,
                plan: plan.clone(),
            },
        );
        Ok(plan)
    }

    pub(crate) fn tool_apply(&mut self, args: ToolApplyArgs) -> Result<ToolApplied, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let plan_id = parse_id(&args.plan_id)?;
        let stored = match self.tool_plans.remove(&plan_id) {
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
        let layout = game(&selected.game_key)?.layout;
        if selected.data != stored.data_identity {
            return Err(WireError::new(Code::StalePlan));
        }
        // Re-prove the recorded installation/data pair through live handles.
        // A replaced, redirected or ambiguous Data root is a stale review.
        let data_root =
            bound_data_root(&selected, &layout).ok_or_else(|| WireError::new(Code::StalePlan))?;
        if Path::new(&stored.plan.data_root) != data_root {
            return Err(WireError::new(Code::StalePlan));
        }

        let executable = PathBuf::from(&stored.plan.executable);
        let executable_live =
            executable_fingerprint(&executable).ok_or_else(|| WireError::new(Code::StalePlan))?;
        if executable_live.identity != stored.executable_identity
            || executable_live.len != stored.executable_len
            || executable_live.sha256 != stored.executable_sha256
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let marker_path = join_relative(&data_root, &stored.plan.marker)?;
        let marker_live =
            marker_fingerprint(&marker_path).map_err(|_| WireError::new(Code::StalePlan))?;
        if marker_live.len != stored.marker_len || marker_live.sha256 != stored.marker_sha256 {
            return Err(WireError::new(Code::StalePlan));
        }

        // The app-owned Data view. It is created fresh for this run and exposed
        // to the tool only through `-d:`; the installation Data root is never
        // handed over.
        marduk_platform::open_private_directory(&stored.staging_data)
            .map_err(|_| WireError::new(Code::Io))?;
        if let Err(error) = stage_marker(&stored, &marker_path) {
            let _ = fs::remove_dir_all(&stored.staging_root);
            return Err(error);
        }

        let argv = stored.plan.argv.clone();
        let environment = stored.plan.environment.clone();
        let environment_pairs: Vec<(String, String)> = environment
            .iter()
            .map(|entry| (entry.name.clone(), entry.value.clone()))
            .collect();
        let run = ToolRun {
            program: &executable,
            args: &argv[1..],
            current_dir: Path::new(&stored.plan.working_directory),
            environment: &environment_pairs,
        };
        let outcome = run_tool(&run);
        let exit = match outcome {
            Ok(exit) => exit,
            Err(error) => {
                // Only a refusal that produced no child may remove the view.
                // A failed observation leaves a live tree it cannot account
                // for, so the staging directory stays.
                if matches!(
                    error,
                    ToolRunError::ProgramNotAbsolute
                        | ToolRunError::ProgramMissing
                        | ToolRunError::Spawn
                ) {
                    remove_staging(&stored.staging_root);
                }
                return Err(tool_run_error(error));
            }
        };
        if !exit.quiescent {
            // Leave the private view in place: removing it would pull the
            // directory out from under a tree the tool started. This holds
            // whether or not the direct child exited zero.
            return Err(WireError::new(Code::ToolFailed));
        }
        if exit.code != Some(0) {
            remove_staging(&stored.staging_root);
            return Err(WireError::new(Code::ToolFailed));
        }

        let artifact_path = stored.staging_data.join(xedit::ARTIFACT);
        let artifact_live = match fs::symlink_metadata(&artifact_path) {
            Ok(metadata) if metadata.file_type().is_file() => {
                marduk_platform::effects::fingerprint_path(&artifact_path)
                    .map_err(|_| WireError::new(Code::ToolFailed))
            }
            _ => Err(WireError::new(Code::ToolFailed)),
        };
        let artifact_live = match artifact_live {
            Ok(live) => live,
            Err(error) => {
                remove_staging(&stored.staging_root);
                return Err(error);
            }
        };

        // Only the named artifact, and only its reviewed generated bytes, are
        // published. Every other write stays in the discarded staging view.
        if let Err(error) = marduk_platform::open_private_directory(&stored.output_root)
            .map_err(|_| WireError::new(Code::Io))
            .and_then(|_| {
                super::outputs::publish_checked(
                    &artifact_path,
                    &stored.output_root,
                    xedit::ARTIFACT,
                    artifact_live.len,
                    &artifact_live.sha256,
                    // A fresh destination was reviewed as clear; the publish
                    // helper rechecks the live name either way.
                    if stored.plan.collision == ToolCollision::Replace {
                        super::outputs::OutputConflictChoice::Replace
                    } else {
                        super::outputs::OutputConflictChoice::Refuse
                    },
                )
            })
        {
            remove_staging(&stored.staging_root);
            return Err(error);
        }
        let staging_removed = remove_staging(&stored.staging_root);

        Ok(ToolApplied {
            plan_id: stored.plan.plan_id,
            mode: stored.plan.mode,
            executable: stored.plan.executable,
            executable_sha256: stored.plan.executable_sha256,
            argv: stored.plan.argv,
            working_directory: stored.plan.working_directory,
            environment: stored.plan.environment,
            data_root: stored.plan.data_root,
            marker: stored.plan.marker,
            output_root: stored.plan.output_root,
            artifact: stored.plan.artifact,
            sha256: hex(&artifact_live.sha256),
            len: artifact_live.len,
            staging_removed,
        })
    }
}

/// Copy the reviewed marker into the private Data view, matching the reviewed
/// length and digest. Nothing else from the installation Data root is exposed.
///
/// The staged file is a new app-owned object with mode 0600. Source ownership,
/// mode and extended metadata are deliberately not reproduced: the tool needs
/// the bytes only, and a root-owned marker would otherwise require an `fchown`
/// the app must not attempt.
fn stage_marker(stored: &ToolRunPlan, marker_path: &Path) -> Result<(), WireError> {
    let staged = join_relative(&stored.staging_data, &stored.plan.marker)?;
    let parent = staged
        .parent()
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    if parent != stored.staging_data {
        super::outputs::ensure_parent(&stored.staging_data, parent)?;
    }
    let (len, sha256) = match copy_marker(marker_path, &staged) {
        Ok(copied) => copied,
        Err(error) => {
            let _ = fs::remove_file(&staged);
            return Err(error);
        }
    };
    if len != stored.marker_len || sha256 != stored.marker_sha256 {
        let _ = fs::remove_file(&staged);
        return Err(WireError::new(Code::StalePlan));
    }
    Ok(())
}

fn copy_marker(source: &Path, destination: &Path) -> Result<(u64, [u8; 32]), WireError> {
    let mut input = fs::File::open(source).map_err(|_| WireError::new(Code::StalePlan))?;
    let mut output = create_staging_file(destination).map_err(|_| WireError::new(Code::Io))?;
    let mut hasher = Sha256::new();
    let mut len = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|_| WireError::new(Code::Io))?;
        if read == 0 {
            break;
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| WireError::new(Code::Io))?;
        hasher.update(&buffer[..read]);
        len += read as u64;
    }
    output.flush().map_err(|_| WireError::new(Code::Io))?;
    Ok((len, hasher.finalize().into()))
}

fn create_staging_file(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn remove_staging(root: &Path) -> bool {
    fs::remove_dir_all(root).is_ok()
}

fn tool_run_error(error: ToolRunError) -> WireError {
    match error {
        ToolRunError::ProgramNotAbsolute => WireError::new(Code::InvalidPath),
        ToolRunError::ProgramMissing => WireError::new(Code::MissingPrerequisite),
        ToolRunError::Spawn | ToolRunError::Observe => WireError::new(Code::ToolFailed),
        ToolRunError::Unsupported => super::unsupported_effect(),
    }
}

/// The live observation of a reviewed executable. A relative spelling, a
/// redirected leaf, a non-regular object or a non-executable file is nothing.
fn executable_fingerprint(path: &Path) -> Option<Fingerprint> {
    if !path.is_absolute() {
        return None;
    }
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.file_type().is_file() || !is_executable(&metadata) {
        return None;
    }
    marduk_platform::effects::observe_external_file(path).ok()
}

fn marker_fingerprint(path: &Path) -> Result<Fingerprint, WireError> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| WireError::new(Code::MissingPrerequisite))?;
    if !metadata.file_type().is_file() {
        return Err(WireError::new(Code::MissingPrerequisite));
    }
    marduk_platform::effects::observe_external_file(path)
        .map_err(|_| WireError::new(Code::MissingPrerequisite))
}

/// Reopen the recorded installation/data pair and resolve the Data spelling
/// through that binding. A platform that refuses the pair (a missing, moved or
/// substituted root, or ambiguous case-insensitive cognates) yields nothing, so
/// Preview reports a prerequisite and Apply reports a stale plan.
pub(crate) fn bound_data_root(
    selected: &SelectedInstallation,
    layout: &GameLayout,
) -> Option<PathBuf> {
    marduk_platform::reopen_installation(
        &selected.locator,
        layout,
        &selected.installation,
        &selected.data,
    )
    .ok()?;
    data_root_spelling(&selected.locator, layout.data, &selected.data)
}

/// The on-disk spelling of the bound Data directory. The layout name is only a
/// case-insensitive hint: the entry must also carry the verified data identity,
/// and exactly one such entry may exist. A platform that lists both `Data` and
/// `data` as different directories is not the reviewed root.
fn data_root_spelling(locator: &Path, data: &str, identity: &RootIdentity) -> Option<PathBuf> {
    let mut matched = None;
    for entry in fs::read_dir(locator).ok()?.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.eq_ignore_ascii_case(data) {
            continue;
        }
        let path = entry.path();
        if marduk_platform::effects::directory_identity(&path)
            .ok()
            .as_ref()
            != Some(identity)
        {
            continue;
        }
        if matched.is_some() {
            return None;
        }
        matched = Some(path);
    }
    matched
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &fs::Metadata) -> bool {
    true
}

/// One generated-output directory name: a single reviewed component under the
/// app-owned generated root.
fn approved_component(raw: &str) -> Result<String, WireError> {
    let name = super::outputs::approved_name(raw)?;
    let relative = RelativePath::parse(&name).map_err(|_| WireError::new(Code::InvalidName))?;
    if relative.as_str().contains('/') {
        return Err(WireError::new(Code::InvalidName));
    }
    Ok(name)
}

fn text(path: &Path) -> Result<String, WireError> {
    path.to_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| WireError::new(Code::InvalidPath))
}
