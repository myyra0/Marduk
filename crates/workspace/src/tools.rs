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
use std::path::{Path, PathBuf};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::recovery::Journal;
use marduk_core::root_identity::{Fingerprint, GameLayout, NativeIdentity, RootIdentity};
use marduk_core::targets::RelativePath;
use marduk_games::tools::xedit;
use marduk_platform::process::{ToolRun, ToolRunError, run_tool};
use marduk_storage::operation_journal::{BinaryPatchScope, SelectedInstallation};
use marduk_storage::private_views::{CleanupState, LaunchState, SpawnState};
use serde::{Deserialize, Serialize};

use super::{
    Code, WireError, Workspace, decimal, deploy_error, hex, import_error, join_relative, parse_id,
    parse_revision, text,
};

/// The complete reviewed environment. Nothing is inherited and no client value
/// is added.
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";

const BUNDLED: &[(&str, &str)] = &[
    ("SKSE", "skse64_loader.exe"),
    ("SFSE", "sfse_loader.exe"),
    ("OBSE64", "obse64_loader.exe"),
    ("BepInEx", "run_bepinex.sh"),
];

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LaunchTool {
    pub id: String,
    pub name: String,
    pub executable: String,
    pub bundled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddLaunchTool {
    pub installation_id: String,
    pub name: String,
    pub executable: String,
}

impl Workspace {
    pub fn launch_tools(&mut self, installation_id: u64) -> Result<Vec<LaunchTool>, WireError> {
        let selected = self.installation(installation_id)?;
        self.reopen(&selected)?;
        let mut tools = Vec::new();
        for (i, (name, leaf)) in BUNDLED.iter().enumerate() {
            let Ok(path) =
                marduk_platform::effects::resolve_existing_spelling(&selected.locator, leaf)
            else {
                continue;
            };
            if launch_tool_fingerprint(&path).is_ok() {
                tools.push(tool_entry(i as u64 + 1, name.to_string(), &path, true)?);
            }
        }
        for (id, name, path) in self
            .journal
            .installation_tools(installation_id)
            .map_err(deploy_error)?
        {
            tools.push(tool_entry(id + BUNDLED.len() as u64, name, &path, false)?);
        }
        Ok(tools)
    }

    pub fn add_launch_tool(&mut self, args: AddLaunchTool) -> Result<LaunchTool, WireError> {
        let id = parse_id(&args.installation_id)?;
        let selected = self.installation(id)?;
        self.reopen(&selected)?;
        let name = checked_tool_name(&args.name)?;
        let executable = Path::new(&args.executable);
        launch_tool_fingerprint(executable)?;
        let id = self
            .journal
            .add_installation_tool(id, name, executable)
            .map_err(deploy_error)?;
        tool_entry(
            id + BUNDLED.len() as u64,
            name.to_owned(),
            executable,
            false,
        )
    }

    /// Persist one tool from a native picker handle. The renderer never names
    /// the executable path; the handle is consumed by the same call.
    pub fn add_launch_tool_from_selection(
        &mut self,
        installation_id: u64,
        name: String,
        selection: crate::SelectionId,
    ) -> Result<LaunchTool, WireError> {
        let executable = self.take_external_program(selection)?;
        let selected = self.installation(installation_id)?;
        self.reopen(&selected)?;
        let name = checked_tool_name(&name)?;
        launch_tool_fingerprint(&executable)?;
        let id = self
            .journal
            .add_installation_tool(installation_id, name, &executable)
            .map_err(deploy_error)?;
        tool_entry(
            id + BUNDLED.len() as u64,
            name.to_owned(),
            &executable,
            false,
        )
    }

    /// Tool actions the selected title declares and the UI may offer. Tool
    /// discovery is separate: this list carries capabilities, not executables.
    pub fn tool_actions(&mut self, installation_id: u64) -> Result<Vec<String>, WireError> {
        let selected = self.installation(installation_id)?;
        let title = self.game(&selected.game_key)?;
        Ok(title
            .tools()
            .iter()
            .filter_map(|kind| {
                matches!(kind, marduk_games::ToolKind::RePakRestore)
                    .then(|| "re_pak_restore".to_owned())
            })
            .collect())
    }
}

fn checked_tool_name(name: &str) -> Result<&str, WireError> {
    let name = name.trim();
    if name.is_empty()
        || name.len() > 120
        || name
            .chars()
            .any(|ch| matches!(ch, '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}'))
    {
        return Err(WireError::new(Code::InvalidRequest));
    }
    Ok(name)
}

fn tool_entry(
    id: u64,
    name: String,
    executable: &Path,
    bundled: bool,
) -> Result<LaunchTool, WireError> {
    Ok(LaunchTool {
        id: decimal(id),
        name,
        executable: text(executable)?,
        bundled,
    })
}

pub(crate) fn windows_tool(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

pub(crate) fn launch_tool_fingerprint(path: &Path) -> Result<Fingerprint, WireError> {
    if !path.is_absolute() {
        return Err(WireError::new(Code::InvalidPath));
    }
    let metadata =
        fs::symlink_metadata(path).map_err(|_| WireError::new(Code::TargetUnavailable))?;
    if !metadata.file_type().is_file()
        || (!windows_tool(path) && (cfg!(windows) || !is_executable(&metadata)))
    {
        return Err(WireError::new(Code::TargetUnavailable));
    }
    marduk_platform::effects::observe_external_file(path).map_err(super::root_error)
}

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

        let title = self.game(&selected.game_key)?;
        super::optional_actions::tool(title.tools(), marduk_games::ToolKind::XEdit)?;
        let mode =
            xedit::Mode::parse(&args.mode).map_err(|_| WireError::new(Code::InvalidRequest))?;
        let executable = Path::new(&args.executable);
        if !executable.is_absolute() {
            return Err(WireError::new(Code::InvalidPath));
        }
        let executable_live = executable_fingerprint(executable)
            .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;

        let layout = *title.layout();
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
        let layout = *self.game(&selected.game_key)?.layout();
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
            let _ = super::outputs::remove_stage(&stored.staging_root);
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
                    super::outputs::remove_stage(&stored.staging_root);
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
            super::outputs::remove_stage(&stored.staging_root);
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
                super::outputs::remove_stage(&stored.staging_root);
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
            super::outputs::remove_stage(&stored.staging_root);
            return Err(error);
        }
        let staging_removed = super::outputs::remove_stage(&stored.staging_root);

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

    /// Restore stranded RE Engine PAK hash patches for the selected installation.
    ///
    /// Reads journaled `BinaryPatchRecord`s first (active/pending deploy and
    /// unresolved launches) and falls back to `<game_root>/.mm_pak_restore.json`.
    pub fn re_pak_restore(&mut self) -> Result<usize, WireError> {
        let selected = self.selected_pair()?;
        self.re_pak_restore_for(selected.id)
    }

    /// Restore stranded RE Engine PAK hash patches for a specific installation.
    pub fn re_pak_restore_for(&mut self, installation_id: u64) -> Result<usize, WireError> {
        let selected = self.installation(installation_id)?;
        let title = self.game(&selected.game_key)?;
        super::optional_actions::tool(title.tools(), marduk_games::ToolKind::RePakRestore)?;
        let binding = self.reopen(&selected)?;

        // A live, unconfirmed or blocked launch owns its archive bytes. Refuse
        // the whole manual batch before restoring anything instead of reporting
        // a partial repair as done.
        for launch in self
            .views
            .unresolved_launches(selected.id)
            .map_err(deploy_error)?
        {
            let Some(view) = self.views.get(launch.id).map_err(deploy_error)? else {
                continue;
            };
            let blocked = view.spawn_state == SpawnState::Spawning
                || (view.spawn_state == SpawnState::Spawned
                    && view.launch_state != LaunchState::Exited)
                || view.cleanup_state == CleanupState::Blocked;
            if blocked {
                return Err(WireError::new(Code::Busy));
            }
        }

        let mut restored = 0usize;
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if let Some(pending) = state.pending
            && let Some(deploy_op) = self
                .journal
                .operation_deploy_op(pending)
                .map_err(deploy_error)?
        {
            restored += crate::re_engine::restore_archive_scope(
                &mut self.journal,
                &binding,
                selected.id,
                BinaryPatchScope::Deploy,
                deploy_op.get(),
                true,
            )?;
        }
        if let Some(active) = state.active {
            let record = self.journal.generation(active).map_err(deploy_error)?;
            restored += crate::re_engine::restore_archive_scope(
                &mut self.journal,
                &binding,
                selected.id,
                BinaryPatchScope::Deploy,
                record.deploy.get(),
                true,
            )?;
        }

        let unresolved = self
            .views
            .unresolved_launches(selected.id)
            .map_err(deploy_error)?;
        for launch in unresolved {
            restored += crate::re_engine::restore_archive_scope(
                &mut self.journal,
                &binding,
                selected.id,
                BinaryPatchScope::Launch,
                launch.id,
                true,
            )?;
        }

        restored += crate::re_engine::restore_from_pak_manifest(&binding)?;
        Ok(restored)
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
    super::outputs::stage_copy(
        marker_path,
        &staged,
        stored.marker_len,
        &stored.marker_sha256,
    )
    .map_err(|error| match error {
        super::outputs::StageCopyError::Source | super::outputs::StageCopyError::Mismatch => {
            WireError::new(Code::StalePlan)
        }
        super::outputs::StageCopyError::Io => WireError::new(Code::Io),
    })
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
    let binding = marduk_platform::reopen_installation(
        &selected.locator,
        layout,
        &selected.installation,
        &selected.data,
    )
    .ok()?;
    if selected.data == selected.installation {
        Some(selected.locator.clone())
    } else {
        Some(selected.locator.join(binding.data_path().file_name()?))
    }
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
