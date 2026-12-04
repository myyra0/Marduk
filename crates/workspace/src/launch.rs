//! Bound-route private launch composition.
//!
//! `launch_preview` records one reviewed intent; `launch_apply` prepares the
//! view, writes the durable reservation and spawns; `launch_status` and
//! `launch_cleanup` reconcile the recorded child and capture once after an
//! observed exit. The launching profile/installation/revision is recorded at
//! preview and never re-read from the live selection.
//!
//! One route is compiled per platform: the Linux bind wrapper or the pinned
//! Windows USVFS runtime. Both routes expose the same view-plan, manifest and
//! capture shapes, so the five operations below are written once.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the wire behavior.

#[cfg(any(target_os = "linux", windows))]
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use marduk_games::{LaunchCapability, Title, ToolKind};

use super::{Code, WireError, Workspace};

#[cfg(target_os = "linux")]
use marduk_platform::linux_view as view;
#[cfg(target_os = "linux")]
use marduk_platform::steam::{self, ProtonRoute, SteamInstall, SteamProbe};
#[cfg(windows)]
use marduk_platform::windows_usvfs as view;

#[cfg(any(target_os = "linux", windows))]
use {
    crate::deploy::library_routes,
    marduk_core::deployment::GenerationId,
    marduk_core::ids::ProfileId,
    marduk_core::ids::ProfileRevision,
    marduk_core::recovery::Journal,
    marduk_core::resolve::{ReviewedRoute, RouteReason},
    marduk_core::root_identity::DataRoot,
    marduk_core::targets::{RootRole, TargetFile},
    marduk_games::behaviour::BinaryPatch,
    marduk_platform::InstallationBinding,
    marduk_storage::native_effects::inspect_installation_target,
    marduk_storage::operation_journal::{BinaryPatchScope, OperationJournal, SelectedInstallation},
    marduk_storage::private_views::{
        CaptureOutput, CleanupState, LaunchBinding, LaunchState, NewPrivateView, PrivateViewRecord,
        SpawnState, StoredOverlayRoot,
    },
};

#[cfg(any(target_os = "linux", windows))]
use super::{
    Detail, PrimaryLaunch, ReasonDto, UnresolvedLaunch, decimal, deploy, deploy_error,
    engine_modes, host_platform, import_error, parse_id, parse_revision, root_error,
    selected_steam,
};

/// The explicit launch route for one reviewed intent. A refusal never falls
/// through to the other variant.
#[cfg(any(target_os = "linux", windows))]
enum LaunchRoute {
    Native,
    #[cfg(target_os = "linux")]
    Proton(ProtonRoute),
}

#[cfg(any(target_os = "linux", windows))]
pub const MODE: &str = view::MODE;

/// Undo one private launch's journaled archive edits through the checked seam.
#[cfg(any(target_os = "linux", windows))]
fn restore_launch_archive(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    installation_id: u64,
    re_pak: bool,
    id: u64,
) -> Result<usize, WireError> {
    crate::re_engine::restore_archive_scope(
        journal,
        binding,
        installation_id,
        BinaryPatchScope::Launch,
        id,
        re_pak,
    )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchPreviewArgs {
    pub installation_id: String,
    pub at_revision: String,
    pub executable: LaunchExecutableArg,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchExecutableArg {
    pub kind: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub arguments: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchIdArgs {
    pub launch_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct LaunchListArgs {
    pub installation_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "executable"))]
pub struct LaunchExecutable {
    #[schemars(extend("enum" = ["game", "tool"]))]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub id: Option<String>,
    pub path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arguments: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct ToolReview {
    identity: Vec<u8>,
    sha256: [u8; 32],
    len: u64,
    prefix: Option<Vec<u8>>,
    needs_z_drive: bool,
    arguments: Vec<String>,
}

#[cfg(any(target_os = "linux", windows))]
#[derive(Serialize, Deserialize, PartialEq, Eq)]
struct FileReview {
    identity: Vec<u8>,
    sha256: [u8; 32],
    len: u64,
}

#[cfg(any(target_os = "linux", windows))]
impl From<&marduk_core::root_identity::Fingerprint> for FileReview {
    fn from(file: &marduk_core::root_identity::Fingerprint) -> Self {
        Self {
            identity: tool_identity(file),
            sha256: file.sha256,
            len: file.len,
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
#[derive(Serialize, Deserialize)]
struct Me3Review {
    generation: u64,
    program: PathBuf,
    program_file: FileReview,
    profile: PathBuf,
    profile_file: FileReview,
    arguments: Vec<String>,
}

#[cfg(any(target_os = "linux", windows))]
impl Me3Review {
    fn verify_files(&self) -> Result<(), WireError> {
        let program = crate::external_launch::executable_fingerprint(&self.program)
            .map_err(WireError::new)?;
        let profile = observe_me3_profile(&self.profile)?;
        if self.program_file != FileReview::from(&program)
            || self.profile_file != FileReview::from(&profile)
        {
            return Err(WireError::new(Code::StalePlan));
        }
        Ok(())
    }
}

#[cfg(any(target_os = "linux", windows))]
fn tool_identity(file: &marduk_core::root_identity::Fingerprint) -> Vec<u8> {
    marduk_storage::operation_journal::encode_root(
        &marduk_core::root_identity::RootIdentity::from_adapter_evidence(file.identity),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSetting {
    pub role: String,
    pub source: String,
    pub view: String,
}

/// The reviewed intent. No view exists and no process was started.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "launch"))]
pub struct LaunchIntent {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub launch_id: String,
    #[schemars(extend("x-marduk-parser" = "oneOf:MANAGED_MODES"))]
    pub mode: String,
    pub executable: LaunchExecutable,
    pub working_directory: String,
    pub game_root: String,
    pub data_root: String,
    pub settings: Vec<LaunchSetting>,
    pub output_directory: String,
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub profile_id: String,
    #[schemars(extend("x-marduk-parser" = "parseRevision"))]
    pub revision: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProcess {
    #[schemars(extend("x-marduk-parser" = "oneOf:LAUNCH_STATES"))]
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LaunchCleanup {
    #[schemars(extend("x-marduk-parser" = "oneOf:CLEANUP_STATES"))]
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "launch"))]
pub struct LaunchRecord {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub launch_id: String,
    pub launch: LaunchProcess,
    pub cleanup: LaunchCleanup,
    pub output_directory: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(extend("x-marduk-field" = "discard"))]
pub struct LaunchDiscard {
    #[schemars(extend("x-marduk-parser" = "parseId"))]
    pub launch_id: String,
    pub discarded: bool,
}

#[cfg(any(target_os = "linux", windows))]
impl Workspace {
    pub fn launch_preview(&mut self, args: LaunchPreviewArgs) -> Result<LaunchIntent, WireError> {
        self.ensure_selected_profile_not_group()?;
        let installation_id = parse_id(&args.installation_id)?;
        let revision = parse_revision(&args.at_revision)?;
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if selected.id != installation_id {
            return Err(WireError::new(Code::StalePlan));
        }
        let definition = self.game(&selected.game_key)?;
        let is_tool = args.executable.kind == "tool";
        // An external program or no launch lane has no in-root executable;
        // refuse before any view is prepared instead of resolving a missing
        // target.
        let modes = engine_modes(definition.deploy(), definition.launch(), host_platform());
        if !is_tool && modes.primary_launch != Some(PrimaryLaunch::Managed) {
            return Err(WireError::new(Code::MissingPrerequisite));
        }
        // Re-prove the selected pair and refuse while a physical generation owns
        // the root or another catalog's marker claims it. A private route does
        // not auto-Restore. A required loader consumes the deployed profile and
        // proxies, so its own physical generation is the expected state.
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        let launcher = (!is_tool)
            .then(|| {
                definition
                    .behaviour()
                    .launcher(&definition.socket_meta(), &selected.locator)
            })
            .flatten();
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_some() || (state.active.is_some() && launcher.is_none()) {
            return Err(WireError::new(Code::Busy));
        }
        let profile = self.current_profile()?;
        // A required loader is not a fallback: without its generated profile
        // and the loader itself, Play stays refused and the vanilla executable
        // is never started in its place.
        let me3_review = launcher
            .as_ref()
            .map(|launcher| {
                let generation = state
                    .active
                    .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;
                let profile_path = me3_profile(launcher)?;
                let profile_file = self.deployed_me3_profile(
                    generation,
                    profile,
                    revision,
                    profile_path,
                    &binding,
                )?;
                let (program, program_file) =
                    crate::external_launch::review_me3_program(self.proof.me3_program.as_deref())
                        .ok_or_else(|| WireError::new(Code::MissingPrerequisite))?;
                Ok::<_, WireError>(Me3Review {
                    generation: generation.get(),
                    program,
                    program_file: FileReview::from(&program_file),
                    profile: profile_path.to_path_buf(),
                    profile_file,
                    arguments: launcher.args.clone(),
                })
            })
            .transpose()?;
        // Bind every winner's live library bytes now, so an approved in-game
        // edit is reviewed as it is and a later change is a stale plan.
        let larian = if definition.behaviour().tag() == "larian_bg3" {
            self.bind_larian_user_data(&selected)?;
            Some(self.recorded_larian_user_data(&selected)?)
        } else {
            None
        };
        let (_, binding, archive_patches) = self.launch_overlay(
            profile,
            revision,
            &binding,
            &selected,
            definition,
            larian.as_ref(),
        )?;
        let archive_seal = crate::re_engine::archive_seal(&archive_patches)?;
        let game_target = self.launch_target(definition, &selected.locator);
        let (executable, target) = if is_tool {
            let raw_id = args
                .executable
                .id
                .as_deref()
                .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
            parse_id(raw_id)?;
            let tool = self
                .launch_tools(selected.id)?
                .into_iter()
                .find(|tool| tool.id == raw_id)
                .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
            let executable = PathBuf::from(tool.executable);
            let target = if crate::tools::windows_tool(&executable) {
                if cfg!(target_os = "linux") && game_target != marduk_games::GameTarget::Windows {
                    return Err(unqualified_route(
                        "the selected game does not use a Proton prefix",
                    ));
                }
                marduk_games::GameTarget::Windows
            } else {
                marduk_games::GameTarget::Native
            };
            (executable, target)
        } else {
            if !args.executable.arguments.is_empty() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let (_, executable) =
                resolve_executable(&selected.locator, definition, &args.executable, game_target)?;
            (executable, game_target)
        };
        let (runtime, runtime_hash, route) =
            match preview_route(self, &selected, definition, target) {
                Ok(route) => route,
                Err(_) if launcher.is_some() => {
                    return Err(WireError::new(Code::MissingPrerequisite));
                }
                Err(error) => return Err(error),
            };
        let steam_route = match &route {
            #[cfg(target_os = "linux")]
            LaunchRoute::Proton(route) => Some(route.clone()),
            LaunchRoute::Native => None,
        };
        let mut settings = self.launch_settings(&selected, definition)?;
        if let Some((_, user)) = &larian {
            settings.push(("UserData".to_owned(), user.data_path()));
        }
        let tool_review = if is_tool {
            Some(review_tool(
                &executable,
                &args.executable.arguments,
                &route,
            )?)
        } else {
            None
        };
        let serialized_review = match &me3_review {
            Some(me3) => Some(serde_json::to_vec(me3)),
            None => tool_review.as_ref().map(serde_json::to_vec),
        }
        .transpose()
        .map_err(|_| WireError::new(Code::InvalidPath))?;

        let output_directory = self
            .app_data
            .join("profiles")
            .join(decimal(profile.get()))
            .join("output");
        let data_root = match definition.layout().data {
            DataRoot::Install => selected.locator.clone(),
            DataRoot::Child(name) => selected.locator.join(name),
            DataRoot::Alternatives(_) => return Err(WireError::new(Code::UnsupportedTarget)),
        };
        let record = NewPrivateView {
            installation_id: selected.id,
            locator: selected.locator.clone(),
            installation: selected.installation.clone(),
            data: selected.data.clone(),
            game_key: selected.game_key.clone(),
            profile_id: profile.get(),
            revision: *revision.as_bytes(),
            mode: MODE.to_owned(),
            executable_kind: args.executable.kind.clone(),
            executable: executable.clone(),
            working_directory: selected.locator.clone(),
            game_root: selected.locator.clone(),
            data_root,
            output_directory: output_directory.clone(),
            runtime,
            runtime_hash,
            steam_route,
            binding,
            archive_seal,
        };
        let (launch_id, _view_root, mappings) = self
            .views
            .create_with_executable_review(&record, &settings, serialized_review.as_deref())
            .map_err(deploy_error)?;

        Ok(LaunchIntent {
            launch_id: launch_id.to_string(),
            mode: MODE.to_owned(),
            executable: LaunchExecutable {
                kind: args.executable.kind,
                id: args.executable.id,
                path: display(
                    me3_review
                        .as_ref()
                        .map_or(executable.as_path(), |review| &review.program),
                ),
                arguments: me3_review
                    .map(|review| review.arguments)
                    .or_else(|| tool_review.map(|review| review.arguments))
                    .unwrap_or_default(),
            },
            working_directory: display(&selected.locator),
            game_root: display(&selected.locator),
            data_root: display(&record.data_root),
            settings: mappings
                .iter()
                .map(|mapping| LaunchSetting {
                    role: mapping.role.clone(),
                    source: display(&mapping.source),
                    view: display(&mapping.view),
                })
                .collect(),
            output_directory: display(&output_directory),
            profile_id: decimal(profile.get()),
            revision: revision.to_hex(),
        })
    }

    pub fn launch_apply(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        match record.spawn_state {
            SpawnState::Spawned => return Ok(record_dto(&record)),
            SpawnState::Spawning => {
                self.reconcile(&record)?;
                return Err(launch_failed(
                    "a previous spawn is unconfirmed and is not replayed",
                ));
            }
            SpawnState::Failed => {
                return Err(launch_failed("the recorded spawn is not replayable"));
            }
            SpawnState::Previewed => {}
        }

        // A reviewed intent belongs to the installation selected at Preview. A
        // selection change before prepare is a stale plan, never a launch of
        // the installation this client no longer has selected.
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if selected.id != record.installation_id {
            return Err(WireError::new(Code::StalePlan));
        }
        // The reviewed profile is the one selected at Preview. A byte-identical
        // copy is still a different profile, so a selection change is stale.
        let current = self
            .catalog
            .selected_profile(record.installation_id)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if current != record.profile_id {
            return Err(WireError::new(Code::StalePlan));
        }

        let definition = self.game(&record.game_key)?;
        let installation_binding = marduk_platform::reopen_installation(
            &record.locator,
            definition.layout(),
            &record.installation,
            &record.data,
        )
        .map_err(root_error)?;
        // A foreign marker may have appeared since the review. Refuse before
        // preparing a view or spawning; nothing was attempted, so the record
        // stays retryable and discardable.
        self.marker_owner(&installation_binding)?;
        let launcher = record_launcher(self, &record);
        let state = self
            .journal
            .root_state(&record.data)
            .map_err(deploy_error)?;
        if state.pending.is_some() || (state.active.is_some() && launcher.is_none()) {
            return Err(WireError::new(Code::Busy));
        }
        let re_pak = definition.tools().contains(&ToolKind::RePakRestore);
        // A cut after the archive edit but before the reservation leaves the
        // record `previewed` with its journal rows. Undo those bytes before any
        // re-Apply or Discard can reuse the launch.
        if !self
            .journal
            .binary_patches_for(BinaryPatchScope::Launch, id)
            .map_err(deploy_error)?
            .is_empty()
        {
            restore_launch_archive(
                &mut self.journal,
                &installation_binding,
                record.installation_id,
                re_pak,
                id,
            )?;
        }
        if self
            .journal
            .outstanding_archive_scope(selected.id)
            .map_err(deploy_error)?
            .is_some()
        {
            return Err(WireError::new(Code::Busy));
        }
        let me3_review = launcher
            .as_ref()
            .map(|launcher| {
                let stale = || WireError::new(Code::StalePlan);
                let review: Me3Review = record
                    .executable_review
                    .as_deref()
                    .and_then(|bytes| serde_json::from_slice(bytes).ok())
                    .ok_or_else(stale)?;
                let generation = state.active.ok_or_else(stale)?;
                if generation.get() != review.generation
                    || me3_profile(launcher)? != review.profile
                    || launcher.args != review.arguments
                    || self.deployed_me3_profile(
                        generation,
                        ProfileId::new(record.profile_id),
                        ProfileRevision::from_bytes(record.revision),
                        &review.profile,
                        &installation_binding,
                    )? != review.profile_file
                {
                    return Err(stale());
                }
                review.verify_files()?;
                Ok::<_, WireError>(review)
            })
            .transpose()?;
        // Re-verify the recorded route, not the current Steam mapping. A moved
        // tool or runtime is a typed refusal before any view is prepared.
        let route = apply_route(self, &record, definition)?;
        if record.executable_kind == "tool" {
            verify_tool_review(&record, &route)?;
        }
        let named = self
            .catalog
            .named_profile(ProfileId::new(record.profile_id))
            .map_err(import_error)?;
        if named.snapshot.id.get() != record.profile_id
            || *named.snapshot.revision.as_bytes() != record.revision
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let larian =
            if definition.behaviour().tag() == "larian_bg3" {
                let bound = self.recorded_larian_user_data(&selected)?;
                if !record.settings.iter().any(|setting| {
                    setting.role == "UserData" && setting.source == bound.1.data_path()
                }) {
                    return Err(WireError::new(Code::StalePlan));
                }
                Some(bound)
            } else {
                None
            };
        let (overlay, binding, binary_patches) = self.launch_overlay(
            ProfileId::new(record.profile_id),
            ProfileRevision::from_bytes(record.revision),
            &installation_binding,
            &selected,
            definition,
            larian.as_ref(),
        )?;
        if binding != record.binding {
            return Err(WireError::new(Code::StalePlan));
        }
        let reviewed_seal = crate::re_engine::archive_seal(&binary_patches)?;
        match (reviewed_seal, record.archive_seal) {
            (None, None) => {}
            (Some(current), Some(recorded)) if current == recorded => {}
            _ => return Err(WireError::new(Code::StalePlan)),
        }
        let plan = self.view_plan(&record, overlay)?;
        if record.executable_kind == "tool" && tool_overlay_collision(&plan) {
            return Err(WireError::new(Code::TargetCollision));
        }

        let manifest = match view::prepare_with_executable(&plan, record.executable_kind == "tool")
        {
            Ok(manifest) => manifest,
            Err(error) => {
                // No spawn was attempted; the launch is retryable and the
                // partial view can be discarded.
                self.views.mark_failed(id).map_err(deploy_error)?;
                return Err(view_error(error));
            }
        };
        if let Err(error) = if re_pak {
            crate::re_engine::apply_re_pak_patches(
                &mut self.journal,
                &installation_binding,
                BinaryPatchScope::Launch,
                id,
                &binary_patches,
            )
        } else {
            crate::re_engine::apply_binary_patches(
                &mut self.journal,
                &installation_binding,
                BinaryPatchScope::Launch,
                id,
                &binary_patches,
            )
        } {
            let _ = view::remove_view(&plan.view_root);
            self.views.mark_failed(id).map_err(deploy_error)?;
            return Err(error);
        }
        let mut stored: Vec<marduk_storage::private_views::ManifestEntry> =
            manifest.iter().map(stored_manifest_entry).collect();
        if let Err(error) = crate::re_engine::apply_binary_patches_to_view(
            &plan.view_root.join("root"),
            &binary_patches,
            &mut stored,
        ) {
            let _ = restore_launch_archive(
                &mut self.journal,
                &installation_binding,
                record.installation_id,
                re_pak,
                id,
            );
            let _ = view::remove_view(&plan.view_root);
            self.views.mark_failed(id).map_err(deploy_error)?;
            return Err(error);
        }
        self.views
            .mark_prepared(id, &stored)
            .map_err(deploy_error)?;
        // The reservation is durable before the spawn can occur.
        self.views.mark_spawning(id).map_err(deploy_error)?;
        match spawn_route(self, &route, &record, &plan, me3_review.as_ref()) {
            Ok((pid, pgid)) => {
                self.views
                    .mark_spawned(id, pid, pgid, &started_at())
                    .map_err(deploy_error)?;
            }
            Err(error) => {
                // The route refused before the child existed: the record is
                // terminal and is never replayed as a plain launch.
                let _ = restore_launch_archive(
                    &mut self.journal,
                    &installation_binding,
                    record.installation_id,
                    re_pak,
                    id,
                );
                self.views.mark_spawn_refused(id).map_err(deploy_error)?;
                return Err(error);
            }
        }
        Ok(record_dto(&self.record(id)?))
    }

    fn deployed_me3_profile(
        &mut self,
        generation: GenerationId,
        profile: ProfileId,
        revision: ProfileRevision,
        path: &Path,
        binding: &InstallationBinding,
    ) -> Result<FileReview, WireError> {
        let stale = || WireError::new(Code::StalePlan);
        let record = self.journal.generation(generation).map_err(deploy_error)?;
        if record.profile != profile
            || self
                .journal
                .deploy_revision(record.deploy)
                .map_err(deploy_error)?
                != *revision.as_bytes()
        {
            return Err(stale());
        }
        let (target, expected) = record
            .steps
            .iter()
            .find_map(|row| {
                let step = &row.prepared;
                let target = &step.spec.target;
                if target.target.root != RootRole::GameRoot
                    || !matches!(
                        step.spec.output,
                        marduk_core::recovery::StepOutput::Settings(_)
                    )
                {
                    return None;
                }
                let resolved =
                    marduk_platform::resolve_game_parent(binding, &target.target.relative).ok()?;
                if resolved.public_path() != path
                    || resolved.parent_identity() != &target.parent
                    || resolved.leaf() != target.leaf
                {
                    return None;
                }
                Some((resolved, &step.staged.as_ref()?.1))
            })
            .ok_or_else(stale)?;
        let observation = marduk_platform::observe_target(&target).map_err(root_error)?;
        let marduk_core::root_identity::TargetObservation::Regular { fingerprint } = observation
        else {
            return Err(stale());
        };
        let live = FileReview::from(&fingerprint);
        if live != FileReview::from(expected) {
            return Err(stale());
        }
        Ok(live)
    }

    pub(crate) fn launch_status(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        Ok(record_dto(&self.reconcile(&record)?))
    }

    /// The unresolved launches recorded for one installation, independent of
    /// which installation the client currently has selected.
    pub(crate) fn launch_list(
        &mut self,
        args: LaunchListArgs,
    ) -> Result<Vec<UnresolvedLaunch>, WireError> {
        let id = parse_id(&args.installation_id)?;
        self.installation(id)?;
        Ok(self
            .views
            .unresolved_launches(id)
            .map_err(deploy_error)?
            .into_iter()
            .map(deploy::unresolved_launch)
            .collect())
    }

    pub(crate) fn launch_cleanup(&mut self, args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        let re_pak = self
            .game(&record.game_key)?
            .tools()
            .contains(&ToolKind::RePakRestore);
        if record.cleanup_state == CleanupState::Complete {
            return Ok(record_dto(&record));
        }
        let record = self.reconcile(&record)?;
        if record.cleanup_state == CleanupState::Complete {
            return Ok(record_dto(&record));
        }
        if record.cleanup_state == CleanupState::Blocked {
            return Ok(record_dto(&record));
        }
        let view_root = record
            .view_root
            .clone()
            .ok_or_else(|| WireError::new(Code::Io))?;
        match record.spawn_state {
            // A refused spawn left no participating child. A previewed launch
            // never spawned.
            SpawnState::Failed | SpawnState::Previewed => {
                let installation_binding = self.recorded_installation_binding(&record)?;
                restore_launch_archive(
                    &mut self.journal,
                    &installation_binding,
                    record.installation_id,
                    re_pak,
                    id,
                )?;
                if let Err(error) = view::remove_view(&view_root) {
                    self.views
                        .mark_blocked(id, cleanup_reason(error))
                        .map_err(deploy_error)?;
                    return Ok(record_dto(&self.record(id)?));
                }
                self.views.mark_complete(id).map_err(deploy_error)?;
                self.cleanup_launch_transforms(record.installation_id, record.profile_id);
            }
            SpawnState::Spawning => {
                // `reconcile` preserves uncertainty as blocked; never delete it.
                return Ok(record_dto(&record));
            }
            SpawnState::Spawned => {
                if record.launch_state != LaunchState::Exited {
                    return Ok(record_dto(&record));
                }
                // A missing child is not exit evidence. Deletion needs the
                // recorded exit and the empty-participant proof that `reconcile`
                // just obtained; a record without the exit stays blocked.
                if !record.exit_observed {
                    self.views
                        .mark_blocked(id, "exit_unobserved")
                        .map_err(deploy_error)?;
                    return Ok(record_dto(&self.record(id)?));
                }
                if !record.captured {
                    // Capture reads only the recorded view, manifest and output
                    // role. It must not consult the live library or selection:
                    // the reviewed overlay is already materialised in the view.
                    let plan = self.view_plan(&record, Vec::new())?;
                    let manifest: Vec<view::ManifestEntry> = record
                        .manifest
                        .iter()
                        .map(platform_manifest_entry)
                        .collect();
                    let captured = match view::capture(&plan, &manifest) {
                        Ok(keys) => recorded_captures(&plan, keys),
                        Err(_) => None,
                    };
                    match captured {
                        Some(captures) => self
                            .views
                            .mark_captured(id, &captures)
                            .map_err(deploy_error)?,
                        None => {
                            self.views.mark_capture_failed(id).map_err(deploy_error)?;
                            return Ok(record_dto(&self.record(id)?));
                        }
                    }
                }
                let installation_binding = self.recorded_installation_binding(&record)?;
                restore_launch_archive(
                    &mut self.journal,
                    &installation_binding,
                    record.installation_id,
                    re_pak,
                    id,
                )?;
                if let Err(error) = view::remove_view(&view_root) {
                    self.views
                        .mark_blocked(id, cleanup_reason(error))
                        .map_err(deploy_error)?;
                    return Ok(record_dto(&self.record(id)?));
                }
                self.views.mark_complete(id).map_err(deploy_error)?;
                self.cleanup_launch_transforms(record.installation_id, record.profile_id);
            }
        }
        Ok(record_dto(&self.record(id)?))
    }

    pub(crate) fn launch_discard(
        &mut self,
        args: LaunchIdArgs,
    ) -> Result<LaunchDiscard, WireError> {
        let id = parse_id(&args.launch_id)?;
        let record = self.record(id)?;
        if record.spawn_state != SpawnState::Previewed || record.pid.is_some() {
            return Err(launch_failed(
                "a spawn may have occurred; the view is preserved",
            ));
        }
        if !self
            .journal
            .binary_patches_for(BinaryPatchScope::Launch, id)
            .map_err(deploy_error)?
            .is_empty()
        {
            let binding = self.recorded_installation_binding(&record)?;
            let re_pak = self
                .game(&record.game_key)?
                .tools()
                .contains(&ToolKind::RePakRestore);
            // A failed undo leaves the view and the journal rows in place for a
            // retry; it never reports the discard as done.
            restore_launch_archive(
                &mut self.journal,
                &binding,
                record.installation_id,
                re_pak,
                id,
            )?;
        }
        if let Some(view_root) = &record.view_root {
            view::remove_view(view_root).map_err(view_error)?;
        }
        self.views.mark_failed(id).map_err(deploy_error)?;
        self.views.mark_complete(id).map_err(deploy_error)?;
        self.cleanup_launch_transforms(record.installation_id, record.profile_id);
        Ok(LaunchDiscard {
            launch_id: record.id.to_string(),
            discarded: true,
        })
    }

    /// Re-prove the recorded installation pair for a private-launch repair.
    /// A moved or replaced root is a typed refusal; archive records stay put.
    fn recorded_installation_binding(
        &self,
        record: &PrivateViewRecord,
    ) -> Result<InstallationBinding, WireError> {
        let definition = self.game(&record.game_key)?;
        marduk_platform::reopen_installation(
            &record.locator,
            definition.layout(),
            &record.installation,
            &record.data,
        )
        .map_err(root_error)
    }

    fn record(&mut self, id: u64) -> Result<PrivateViewRecord, WireError> {
        let record = self
            .views
            .get(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        // A record written under another platform's route cannot be replayed
        // here: the two routes have different preparation and cleanup.
        if record.mode != MODE {
            return Err(super::unsupported_effect());
        }
        Ok(record)
    }

    /// Reconcile the recorded child and its participants without spawning.
    ///
    /// Cleanup becomes `pending` only when this pass has both recorded exit
    /// evidence and a successful empty-participant proof. A gone pid, an
    /// unreadable process list or a surviving participant is `blocked`.
    fn reconcile(&mut self, record: &PrivateViewRecord) -> Result<PrivateViewRecord, WireError> {
        let re_pak = self
            .game(&record.game_key)?
            .tools()
            .contains(&ToolKind::RePakRestore);
        if record.cleanup_state == CleanupState::Complete
            || record.spawn_state != SpawnState::Spawned
        {
            if record.spawn_state == SpawnState::Spawning {
                // An unconfirmed spawn owns the archive bytes and both
                // receipts. Cleanup stays blocked; nothing is undone here.
                self.views.mark_uncertain(record.id).map_err(deploy_error)?;
                return self.record(record.id);
            }
            if record.spawn_state == SpawnState::Failed
                && record.cleanup_state != CleanupState::Blocked
            {
                if let Ok(binding) = self.recorded_installation_binding(record) {
                    let _ = restore_launch_archive(
                        &mut self.journal,
                        &binding,
                        record.installation_id,
                        re_pak,
                        record.id,
                    );
                }
            }
            return Ok(record.clone());
        }
        let (exit, participants) = observe_route(self, record)?;
        if exit == view::ExitObservation::Running {
            // A child that still runs has not exited, whatever the list says.
            let (cleanup, reason) = match participants {
                Participants::Live => (CleanupState::Blocked, Some("live_child")),
                _ => (CleanupState::Pending, None),
            };
            if record.launch_state == LaunchState::Running
                && record.cleanup_state == cleanup
                && record.cleanup_reason.as_deref() == reason
            {
                return Ok(record.clone());
            }
            self.views
                .record_reconcile(
                    record.id,
                    LaunchState::Running,
                    record.exit_observed,
                    cleanup,
                    reason,
                )
                .map_err(deploy_error)?;
            return self.record(record.id);
        }
        let observed = record.exit_observed || exit == view::ExitObservation::Exited;
        let (cleanup, reason) = match participants {
            Participants::Live => (CleanupState::Blocked, Some("live_child")),
            Participants::Unproven => (CleanupState::Blocked, Some("participants_unproven")),
            Participants::Empty if !observed => (CleanupState::Blocked, Some("exit_unobserved")),
            Participants::Empty => (CleanupState::Pending, None),
        };
        self.views
            .record_reconcile(record.id, LaunchState::Exited, observed, cleanup, reason)
            .map_err(deploy_error)?;
        if participants == Participants::Empty {
            if let Ok(binding) = self.recorded_installation_binding(record) {
                let _ = restore_launch_archive(
                    &mut self.journal,
                    &binding,
                    record.installation_id,
                    re_pak,
                    record.id,
                );
            }
        }
        self.record(record.id)
    }

    fn cleanup_launch_transforms(&mut self, installation_id: u64, profile_id: u64) {
        let unresolved = self
            .views
            .unresolved_launches(installation_id)
            .unwrap_or_default();
        if unresolved.is_empty() {
            let profile = ProfileId::new(profile_id);
            crate::re_engine::cleanup_profile_transforms(&self.app_data, profile);
            crate::re_engine::cleanup_profile_generated(&self.app_data, profile);
        }
    }

    fn view_plan(
        &self,
        record: &PrivateViewRecord,
        overlay: Vec<view::OverlayFile>,
    ) -> Result<view::ViewPlan, WireError> {
        let title = self.game(&record.game_key)?;
        let game_root_str = record.game_root.to_string_lossy();
        let launch_args = if record.executable_kind == "tool" {
            decode_tool_review(record)?.arguments
        } else {
            title
                .behaviour()
                .launch_args(&title.socket_meta(), &game_root_str)
        };
        #[cfg(target_os = "linux")]
        let (wine_dll_overrides, native_launch_wrappers) = {
            let caps = title
                .behaviour()
                .capabilities(&title.socket_meta(), &mut |_| "");
            let overrides = caps
                .wine_dll_overrides
                .iter()
                .map(|&(dll, mode)| (dll.to_owned(), mode.to_owned()))
                .collect();
            let wrappers = if record.executable_kind == "tool" {
                Vec::new()
            } else {
                caps.native_launch_wrappers
                    .iter()
                    .map(|&wrapper| wrapper.to_owned())
                    .collect()
            };
            (overrides, wrappers)
        };
        Ok(view::ViewPlan {
            game_root: record.game_root.clone(),
            data_name: view_data_name(record)?.to_owned(),
            working_directory: record.working_directory.clone(),
            executable: record.executable.clone(),
            #[cfg(target_os = "linux")]
            executable_is_native: record.steam_route.is_none(),
            view_root: record
                .view_root
                .clone()
                .ok_or_else(|| WireError::new(Code::Io))?,
            output_directory: record.output_directory.clone(),
            settings: record
                .settings
                .iter()
                .map(|setting| view::SettingsBinding {
                    role: setting.role.clone(),
                    source: setting.source.clone(),
                    view: setting.view.clone(),
                })
                .collect(),
            overlay,
            #[cfg(target_os = "linux")]
            wine_dll_overrides,
            #[cfg(target_os = "linux")]
            native_launch_wrappers,
            launch_args,
        })
    }

    /// Resolve the exact winners for one revision and bind the live library
    /// bytes the overlay will expose.
    ///
    /// A library file may have changed in place since import, which ADR 0008
    /// makes an expected mod edit. The binding records what the library holds
    /// now (identity, length and digest), so the review and the prepared view
    /// name the same object rather than the import-time digest.
    fn launch_overlay(
        &mut self,
        profile: ProfileId,
        revision: ProfileRevision,
        installation: &InstallationBinding,
        selected: &SelectedInstallation,
        title: &Title,
        larian: Option<&(String, InstallationBinding)>,
    ) -> Result<(Vec<view::OverlayFile>, Vec<LaunchBinding>, Vec<BinaryPatch>), WireError> {
        let (named, _, mut resolved) = self.resolve_profile_files(profile)?;
        if named.snapshot.revision != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let loadorder = self.catalog.read_loadorder(profile.get()).ok();
        let mod_order: Vec<u64> = named
            .snapshot
            .members
            .iter()
            .map(|member| member.mod_id.get())
            .collect();
        let mut behaviour_plan = crate::re_engine::plan_behaviour_for_resolved(
            &self.app_data,
            selected,
            title,
            &resolved,
            loadorder.as_deref(),
            &mod_order,
            true,
        )?;
        if let Some((runtime, user)) = larian
            && let Some((path, payload)) = crate::larian_deploy::route_and_generate(
                &self.app_data,
                selected,
                user,
                runtime,
                &mut resolved,
                &mod_order,
            )?
        {
            behaviour_plan
                .file_writes
                .push(marduk_games::behaviour::FileWrite {
                    root: RootRole::UserData,
                    path,
                    bytes: payload.bytes,
                });
        }
        let transformed = crate::re_engine::apply_overrides_and_stage_transforms(
            &self.app_data,
            &named.snapshot,
            &mut resolved,
            &behaviour_plan,
        )?;
        crate::re_engine::remove_generated_collisions(&mut resolved, &behaviour_plan.file_writes);
        let staged_writes = crate::re_engine::stage_file_writes(
            &self.app_data,
            profile,
            &behaviour_plan.file_writes,
        )?;
        if self
            .views
            .unresolved_launches(selected.id)
            .is_ok_and(|u| u.is_empty())
            && self
                .journal
                .root_state(&selected.data)
                .is_ok_and(|s| s.pending.is_none() && s.active.is_none())
        {
            crate::re_engine::prune_stale_transforms(&self.app_data, profile, &transformed);
            let keep_generated: Vec<PathBuf> =
                staged_writes.iter().map(|(_, _, p)| p.clone()).collect();
            crate::re_engine::prune_stale_generated(&self.app_data, profile, &keep_generated);
        }
        let (mut targets, mut routes) = library_routes(&resolved);
        for (root, path, _) in &staged_writes {
            let reason = match root {
                RootRole::Data | RootRole::UserData => RouteReason::ModFile,
                RootRole::GameRoot => RouteReason::ReviewedGameRootFile,
                RootRole::PluginSettings | RootRole::GameIni => {
                    return Err(WireError::new(Code::UnsupportedTarget));
                }
            };
            let target = TargetFile {
                root: *root,
                relative: path.clone(),
            };
            targets.push(target.clone());
            routes.push(ReviewedRoute { target, reason });
        }
        marduk_core::deployment::launch_preview(&targets, &routes, |target| {
            if let (RootRole::UserData, Some((_, user))) = (target.root, larian) {
                return inspect_installation_target(
                    user,
                    &TargetFile {
                        root: RootRole::Data,
                        relative: target.relative.clone(),
                    },
                );
            }
            inspect_installation_target(installation, target)
        })
        .map_err(deploy_error)?;
        let mut overlay = Vec::new();
        let mut binding = Vec::new();
        for entry in resolved.entries {
            let (overlay_root, stored_root) = match entry.target.root {
                marduk_core::targets::RootRole::Data => {
                    (view::OverlayRoot::Data, StoredOverlayRoot::Data)
                }
                marduk_core::targets::RootRole::GameRoot => {
                    (view::OverlayRoot::GameRoot, StoredOverlayRoot::GameRoot)
                }
                marduk_core::targets::RootRole::PluginSettings
                | marduk_core::targets::RootRole::GameIni => {
                    return Err(WireError::new(Code::UnsupportedTarget));
                }
                RootRole::UserData => (view::OverlayRoot::UserData, StoredOverlayRoot::UserData),
            };
            let winner = entry
                .winner()
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            let relative = entry.target.relative.as_str().to_owned();
            let source = match transformed.get(&(winner.mod_id, relative.to_ascii_lowercase())) {
                Some(staged) => staged.clone(),
                None => payload_path(&self.app_data, winner.mod_id.get(), &winner.input.relative),
            };
            let live = live_library_fingerprint(&source)?;
            overlay.push(view::OverlayFile {
                root: overlay_root,
                source,
                relative: relative.clone(),
                len: live.len,
                sha256: live.sha256,
            });
            binding.push(LaunchBinding {
                root: stored_root,
                relative,
                identity: live.identity,
                len: live.len,
                sha256: live.sha256,
            });
        }
        for (root, path, source) in staged_writes {
            let (overlay_root, stored_root) = match root {
                RootRole::Data => (view::OverlayRoot::Data, StoredOverlayRoot::Data),
                RootRole::GameRoot => (view::OverlayRoot::GameRoot, StoredOverlayRoot::GameRoot),
                RootRole::UserData => (view::OverlayRoot::UserData, StoredOverlayRoot::UserData),
                RootRole::PluginSettings | RootRole::GameIni => {
                    return Err(WireError::new(Code::UnsupportedTarget));
                }
            };
            let relative = path.as_str().to_owned();
            let live = live_library_fingerprint(&source)?;
            overlay.push(view::OverlayFile {
                root: overlay_root,
                source,
                relative: relative.clone(),
                len: live.len,
                sha256: live.sha256,
            });
            binding.push(LaunchBinding {
                root: stored_root,
                relative,
                identity: live.identity,
                len: live.len,
                sha256: live.sha256,
            });
        }
        Ok((overlay, binding, behaviour_plan.binary_patches))
    }

    /// The verified settings roles for a synthetic or registered installation.
    /// The proof lane may supply them directly; a real client always resolves
    /// them from the registration.
    fn launch_settings(
        &self,
        selected: &SelectedInstallation,
        title: &Title,
    ) -> Result<Vec<(String, PathBuf)>, WireError> {
        if let Some(roles) = &self.proof.settings_roles {
            return Ok(roles.clone());
        }
        if (title.plugins() == marduk_games::PluginCapability::None
            && title.settings() == marduk_games::SettingsCapability::None)
            || (title.settings() == marduk_games::SettingsCapability::None
                && title.settings_directory().is_empty())
        {
            return Ok(Vec::new());
        }
        let Some((steamapps, app_id)) = selected_steam(selected) else {
            return Err(settings_unavailable());
        };
        if let Some(paths) =
            marduk_platform::steam::settings_paths(steamapps, app_id, title.settings_directory())
        {
            return Ok(vec![
                ("PluginSettings".to_owned(), paths.plugins),
                ("GameIni".to_owned(), paths.ini),
            ]);
        }
        if title.plugins() == marduk_games::PluginCapability::None {
            let Some(ini) = marduk_platform::steam::ini_settings_path(
                steamapps,
                app_id,
                title.settings_directory(),
            ) else {
                return Err(settings_unavailable());
            };
            return Ok(vec![("GameIni".to_owned(), ini)]);
        }
        Err(settings_unavailable())
    }
}

pub(crate) fn view_data_name(
    record: &marduk_storage::private_views::PrivateViewRecord,
) -> Result<&str, WireError> {
    record
        .data_root
        .strip_prefix(&record.game_root)
        .ok()
        .and_then(|relative| relative.to_str())
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))
}

#[cfg(not(any(target_os = "linux", windows)))]
impl Workspace {
    pub fn launch_preview(&mut self, _args: LaunchPreviewArgs) -> Result<LaunchIntent, WireError> {
        Err(super::unsupported_effect())
    }

    pub fn launch_apply(&mut self, _args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_status(&mut self, _args: LaunchIdArgs) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_list(
        &mut self,
        _args: LaunchListArgs,
    ) -> Result<Vec<super::UnresolvedLaunch>, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_cleanup(
        &mut self,
        _args: LaunchIdArgs,
    ) -> Result<LaunchRecord, WireError> {
        Err(super::unsupported_effect())
    }

    pub(crate) fn launch_discard(
        &mut self,
        _args: LaunchIdArgs,
    ) -> Result<LaunchDiscard, WireError> {
        Err(super::unsupported_effect())
    }
}

/// Resolve the explicit preview route and the runtime artifact it records.
#[cfg(target_os = "linux")]
fn preview_route(
    workspace: &Workspace,
    selected: &SelectedInstallation,
    _definition: &Title,
    target: marduk_games::GameTarget,
) -> Result<(Option<PathBuf>, Option<String>, LaunchRoute), WireError> {
    match target {
        marduk_games::GameTarget::Native => {
            view::probe(&workspace.view_wrapper).map_err(view_error)?;
            Ok((None, None, LaunchRoute::Native))
        }
        marduk_games::GameTarget::Windows => {
            let route = discover_proton(workspace, selected)?;
            Ok((None, None, LaunchRoute::Proton(route)))
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn discover_proton(
    workspace: &Workspace,
    selected: &SelectedInstallation,
) -> Result<steam::ProtonRoute, WireError> {
    let (steamapps, app_id) = selected_steam(selected)
        .ok_or_else(|| unqualified_route("the installation has no verified Steam library"))?;
    let clients = workspace
        .proof
        .steam_clients
        .clone()
        .unwrap_or_else(steam::client_roots);
    let probe = workspace
        .proof
        .steam_probe
        .clone()
        .or_else(SteamProbe::current)
        .ok_or_else(|| unqualified_route("the current user's Steam evidence is unavailable"))?;
    let install = SteamInstall {
        root: selected.locator.clone(),
        steamapps: steamapps.to_path_buf(),
        app_id,
    };
    steam::discover_proton_route(&clients, &install, app_id, &probe).map_err(proton_error)
}

#[cfg(windows)]
fn preview_route(
    workspace: &Workspace,
    _selected: &SelectedInstallation,
    _definition: &Title,
    _target: marduk_games::GameTarget,
) -> Result<(Option<PathBuf>, Option<String>, LaunchRoute), WireError> {
    let directory = workspace.usvfs_artifacts.clone().ok_or_else(|| {
        unqualified_route("the bundled USVFS runtime directory is not configured")
    })?;
    let proof = view::probe(&directory).map_err(view_error)?;
    let hash = proof.hash();
    Ok((Some(proof.directory), Some(hash), LaunchRoute::Native))
}

/// Re-verify the recorded route for this launch.
#[cfg(target_os = "linux")]
fn apply_route(
    workspace: &Workspace,
    record: &PrivateViewRecord,
    definition: &Title,
) -> Result<LaunchRoute, WireError> {
    if let Some(route) = &record.steam_route {
        let probe = workspace
            .proof
            .steam_probe
            .clone()
            .or_else(SteamProbe::current)
            .ok_or_else(|| unqualified_route("the current user's Steam evidence is unavailable"))?;
        steam::verify_proton_route(route, &probe).map_err(proton_error)?;
        return Ok(LaunchRoute::Proton(route.clone()));
    }
    if record.executable_kind == "tool" && !crate::tools::windows_tool(&record.executable) {
        view::probe(&workspace.view_wrapper).map_err(view_error)?;
        return Ok(LaunchRoute::Native);
    }
    match workspace.launch_target(definition, &record.game_root) {
        marduk_games::GameTarget::Native => Ok(LaunchRoute::Native),
        marduk_games::GameTarget::Windows => Err(unqualified_route(
            "the recorded launch has no Steam/Proton route",
        )),
    }
}

#[cfg(windows)]
fn apply_route(
    _workspace: &Workspace,
    _record: &PrivateViewRecord,
    _definition: &Title,
) -> Result<LaunchRoute, WireError> {
    Ok(LaunchRoute::Native)
}

/// Map the prepared view and start the reviewed child. No route falls back to a
/// plain launch.
#[cfg(target_os = "linux")]
fn spawn_route(
    workspace: &Workspace,
    route: &LaunchRoute,
    record: &PrivateViewRecord,
    plan: &view::ViewPlan,
    me3: Option<&Me3Review>,
) -> Result<(u32, u32), WireError> {
    if let Some(me3) = me3 {
        me3.verify_files()?;
        let command = crate::external_launch::me3_launch_command(
            &me3.program,
            &me3.arguments,
            record.steam_route.as_ref(),
        );
        return view::spawn(command).map_err(view_error);
    }
    let command = match route {
        LaunchRoute::Native => view::command(&workspace.view_wrapper, plan),
        LaunchRoute::Proton(route) => view::proton_command(plan, route),
    };
    view::spawn(command).map_err(view_error)
}

#[cfg(any(target_os = "linux", windows))]
fn record_launcher(
    workspace: &Workspace,
    record: &PrivateViewRecord,
) -> Option<marduk_games::behaviour::LauncherPlan> {
    if record.executable_kind == "tool" {
        return None;
    }
    let title = workspace.game(&record.game_key).ok()?;
    title
        .behaviour()
        .launcher(&title.socket_meta(), &record.game_root)
}

#[cfg(any(target_os = "linux", windows))]
fn me3_profile(launcher: &marduk_games::behaviour::LauncherPlan) -> Result<&Path, WireError> {
    match launcher.requires.as_slice() {
        [profile]
            if launcher.program == "me3" && profile.is_absolute() && profile.to_str().is_some() =>
        {
            Ok(profile)
        }
        _ => Err(WireError::new(Code::MissingPrerequisite)),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn observe_me3_profile(path: &Path) -> Result<marduk_core::root_identity::Fingerprint, WireError> {
    marduk_platform::effects::observe_external_file(path)
        .map_err(|_| WireError::new(Code::StalePlan))
}

#[cfg(windows)]
fn spawn_route(
    workspace: &Workspace,
    _route: &LaunchRoute,
    record: &PrivateViewRecord,
    plan: &view::ViewPlan,
    me3: Option<&Me3Review>,
) -> Result<(u32, u32), WireError> {
    if let Some(me3) = me3 {
        me3.verify_files()?;
        let mut command =
            crate::external_launch::me3_launch_command(&me3.program, &me3.arguments, None);
        let child = command.spawn().map_err(|_| WireError::new(Code::Io))?;
        let pid = child.id();
        return Ok((pid, pid));
    }
    let directory = record
        .runtime
        .clone()
        .ok_or_else(super::unsupported_effect)?;
    let expected = record
        .runtime_hash
        .as_deref()
        .and_then(parse_sha256)
        .ok_or_else(super::unsupported_effect)?;
    let _ = workspace;
    let runtime = view::Runtime::open(&directory, Some(&expected)).map_err(view_error)?;
    let mut session = runtime
        .create(&instance_name(record.id))
        .map_err(view_error)?;
    // The vanilla copy supplies every non-winner file; `CREATETARGET` on the
    // recursive mapping is the writable role that capture turns into the
    // launching profile's output.
    session
        .map_directory(&view::mapped_root(plan), &plan.game_root)
        .map_err(view_error)?;
    for setting in &plan.settings {
        session
            .map_directory(&setting.view, &setting.source)
            .map_err(view_error)?;
    }
    // Each winner is exposed directly from the library. A write to one changes
    // that mod file in place; nothing copies it into the view.
    for overlay in &plan.overlay {
        let target = view::overlay_target(plan, overlay).map_err(view_error)?;
        session
            .map_file(&overlay.source, &target)
            .map_err(view_error)?;
    }
    let pid = session.spawn(plan).map_err(view_error)?;
    // The child keeps the shared mapping tree; this drops the controller's
    // connection without clearing it.
    drop(session);
    Ok((pid, pid))
}

/// What the route could prove about a launch's participants.
///
/// `Unproven` is not `Empty`: a runtime or process-group failure is uncertainty,
/// never permission to delete a view that may still be in use.
#[cfg(any(target_os = "linux", windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Participants {
    Live,
    Empty,
    Unproven,
}

/// Observe the recorded child and whether any hooked participant remains.
#[cfg(target_os = "linux")]
fn observe_route(
    _workspace: &Workspace,
    record: &PrivateViewRecord,
) -> Result<(view::ExitObservation, Participants), WireError> {
    let pid = record.pid.ok_or_else(|| WireError::new(Code::Io))?;
    let pgid = record.pgid.ok_or_else(|| WireError::new(Code::Io))?;
    let exit = view::observe_exit(pid).map_err(view_error)?;
    let participants = match view::group_alive(pgid) {
        Ok(true) => Participants::Live,
        Ok(false) => Participants::Empty,
        Err(_) => Participants::Unproven,
    };
    Ok((exit, participants))
}

#[cfg(windows)]
fn observe_route(
    _workspace: &Workspace,
    record: &PrivateViewRecord,
) -> Result<(view::ExitObservation, Participants), WireError> {
    let pid = record.pid.ok_or_else(|| WireError::new(Code::Io))?;
    let directory = record
        .runtime
        .clone()
        .ok_or_else(super::unsupported_effect)?;
    let observation = view::observe(&directory, &instance_name(record.id), pid);
    let participants = match observation.participants {
        Some(list) if list.is_empty() => Participants::Empty,
        Some(_) => Participants::Live,
        None => Participants::Unproven,
    };
    Ok((observation.exit, participants))
}

#[cfg(windows)]
fn instance_name(id: u64) -> String {
    format!("marduk-view-{id}")
}

#[cfg(windows)]
fn parse_sha256(value: &str) -> Option<[u8; 32]> {
    if value.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (index, chunk) in value.as_bytes().chunks(2).enumerate() {
        let text = std::str::from_utf8(chunk).ok()?;
        out[index] = u8::from_str_radix(text, 16).ok()?;
    }
    Some(out)
}

/// The reviewed in-root executable for the managed route, if the title has one.
fn in_root_executable(title: &Title) -> Option<&'static str> {
    match title.launch() {
        LaunchCapability::InRoot(executable) => Some(executable),
        LaunchCapability::ExternalProgram(_) | LaunchCapability::None => None,
    }
}

#[cfg(target_os = "linux")]
fn resolve_executable(
    locator: &Path,
    definition: &Title,
    executable: &LaunchExecutableArg,
    target: marduk_games::GameTarget,
) -> Result<(String, PathBuf), WireError> {
    use std::os::unix::fs::PermissionsExt;

    match executable.kind.as_str() {
        "game" => {
            if executable.id.is_some() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let Some(executable) = in_root_executable(definition) else {
                return Err(WireError::new(Code::MissingPrerequisite));
            };
            // Steam admission matches the marker case-insensitively, so the
            // declared spelling may not be the name on disk. Resolve the one
            // verified spelling and refuse missing or ambiguous names.
            let resolved = if definition.behaviour().tag() == "larian_bg3"
                && target == marduk_games::GameTarget::Native
            {
                marduk_platform::effects::resolve_existing_spelling(
                    locator,
                    crate::larian_deploy::NATIVE_EXE,
                )
            } else {
                marduk_platform::effects::resolve_existing_spelling(locator, executable).or_else(
                    |error| {
                        if definition.behaviour().tag() == "larian_bg3"
                            && error == marduk_core::root_identity::RootError::MissingParent
                        {
                            marduk_platform::effects::resolve_existing_spelling(
                                locator,
                                crate::larian_deploy::DX11_EXE,
                            )
                        } else {
                            Err(error)
                        }
                    },
                )
            };
            let path = resolved.map_err(|_| WireError::new(Code::TargetUnavailable))?;
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|_| WireError::new(Code::TargetUnavailable))?;
            let executable_bit = target == marduk_games::GameTarget::Native;
            if !metadata.file_type().is_file()
                || (executable_bit && metadata.permissions().mode() & 0o111 == 0)
            {
                return Err(WireError::new(Code::TargetUnavailable));
            }
            Ok(("game".to_owned(), path))
        }
        _ => Err(WireError::new(Code::InvalidRequest)),
    }
}

#[cfg(windows)]
fn resolve_executable(
    locator: &Path,
    definition: &Title,
    executable: &LaunchExecutableArg,
    _target: marduk_games::GameTarget,
) -> Result<(String, PathBuf), WireError> {
    match executable.kind.as_str() {
        "game" => {
            if executable.id.is_some() {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let Some(executable) = in_root_executable(definition) else {
                return Err(WireError::new(Code::MissingPrerequisite));
            };
            let path = marduk_platform::effects::resolve_existing_spelling(locator, executable)
                .or_else(|error| {
                    if definition.behaviour().tag() == "larian_bg3"
                        && error == marduk_core::root_identity::RootError::MissingParent
                    {
                        marduk_platform::effects::resolve_existing_spelling(
                            locator,
                            crate::larian_deploy::DX11_EXE,
                        )
                    } else {
                        Err(error)
                    }
                })
                .map_err(|_| WireError::new(Code::TargetUnavailable))?;
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|_| WireError::new(Code::TargetUnavailable))?;
            if !metadata.file_type().is_file() {
                return Err(WireError::new(Code::TargetUnavailable));
            }
            Ok(("game".to_owned(), path))
        }
        _ => Err(WireError::new(Code::InvalidRequest)),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn review_tool(
    executable: &Path,
    args: &[String],
    route: &LaunchRoute,
) -> Result<ToolReview, WireError> {
    let file = crate::tools::launch_tool_fingerprint(executable)?;
    if args.len() > 128
        || args
            .iter()
            .any(|arg| arg.len() > 4096 || arg.contains('\0'))
    {
        return Err(WireError::new(Code::InvalidRequest));
    }
    let (prefix, needs_z_drive, arguments) = match route {
        LaunchRoute::Native => (None, false, args.to_vec()),
        #[cfg(target_os = "linux")]
        LaunchRoute::Proton(route) => {
            if !executable.starts_with(&route.game_root)
                && executable.parent().is_none_or(|parent| {
                    parent == Path::new("/") || parent.to_string_lossy().contains(':')
                })
            {
                return Err(WireError::new(Code::InvalidPath));
            }
            let convert = args.iter().any(|arg| arg.starts_with('/'));
            let converted = args
                .iter()
                .map(|arg| {
                    if arg.starts_with('/') {
                        steam::wine_path(arg).ok_or_else(|| WireError::new(Code::InvalidPath))
                    } else {
                        Ok(arg.clone())
                    }
                })
                .collect::<Result<Vec<_>, _>>()?;
            (Some(tool_prefix(route, convert)?), convert, converted)
        }
    };
    Ok(ToolReview {
        identity: tool_identity(&file),
        sha256: file.sha256,
        len: file.len,
        prefix,
        needs_z_drive,
        arguments,
    })
}

#[cfg(target_os = "linux")]
fn tool_prefix(route: &steam::ProtonRoute, needs_z_drive: bool) -> Result<Vec<u8>, WireError> {
    let path = route.compatdata.join("pfx");
    let prefix = marduk_platform::open_user_data(&path)
        .map_err(|_| unqualified_route("the game's Proton prefix identity is unavailable"))?;
    if needs_z_drive
        && std::fs::canonicalize(path.join("dosdevices/z:"))
            .ok()
            .as_deref()
            != Some(Path::new("/"))
    {
        return Err(unqualified_route(
            "the game's Proton prefix does not map Wine Z: to /",
        ));
    }
    Ok(marduk_storage::operation_journal::encode_root(
        prefix.identities().0,
    ))
}

#[cfg(any(target_os = "linux", windows))]
fn decode_tool_review(record: &PrivateViewRecord) -> Result<ToolReview, WireError> {
    record
        .executable_review
        .as_deref()
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .ok_or_else(|| WireError::new(Code::StalePlan))
}

#[cfg(any(target_os = "linux", windows))]
fn verify_tool_review(record: &PrivateViewRecord, route: &LaunchRoute) -> Result<(), WireError> {
    let stale = || WireError::new(Code::StalePlan);
    let review = decode_tool_review(record)?;
    let file = crate::tools::launch_tool_fingerprint(&record.executable).map_err(|_| stale())?;
    if tool_identity(&file) != review.identity
        || file.sha256 != review.sha256
        || file.len != review.len
    {
        return Err(stale());
    }
    let prefix = match route {
        LaunchRoute::Native => None,
        #[cfg(target_os = "linux")]
        LaunchRoute::Proton(route) => Some(tool_prefix(route, review.needs_z_drive)?),
    };
    if prefix != review.prefix {
        return Err(stale());
    }
    Ok(())
}

#[cfg(any(target_os = "linux", windows))]
fn tool_overlay_collision(plan: &view::ViewPlan) -> bool {
    plan.overlay.iter().any(|file| {
        view::overlay_target(plan, file).is_ok_and(|target| {
            target
                .to_string_lossy()
                .eq_ignore_ascii_case(&plan.executable.to_string_lossy())
        })
    })
}

/// Every missing Steam/Proton prerequisite is the same typed refusal. The route
/// never chooses another tool and never starts the game without the container.
#[cfg(target_os = "linux")]
fn proton_error(error: steam::ProtonError) -> WireError {
    unqualified_route(&format!("Proton: {}", error.reason()))
}

/// A typed route refusal that names the mode and the unmet requirement. A
/// client shows this instead of starting a plain game or switching modes.
fn unqualified_route(requirement: &str) -> WireError {
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(format!("{MODE}: {requirement}")),
    }
}

pub(crate) fn payload_path(
    app_data: &Path,
    mod_id: u64,
    relative: &marduk_core::targets::RelativePath,
) -> PathBuf {
    let mut path = app_data.join("mods").join(mod_id.to_string());
    for component in relative.as_str().split('/') {
        path.push(component);
    }
    path
}

fn settings_unavailable() -> WireError {
    unqualified_route(
        "verified settings roles are unavailable for this registration; a full private launch is unsupported",
    )
}

/// The live fingerprint of one approved library file.
///
/// A deployed hardlink raises the library's link count, so the Linux route uses
/// the link-aware observation; the Windows library import has no link route in
/// this slice. A missing or unreadable file is a stale plan, not a new binding.
#[cfg(target_os = "linux")]
fn live_library_fingerprint(
    path: &Path,
) -> Result<marduk_core::root_identity::Fingerprint, WireError> {
    marduk_platform::effects::fingerprint_linked_path(path)
        .map_err(|_| WireError::new(Code::StalePlan))
}

#[cfg(windows)]
fn live_library_fingerprint(
    path: &Path,
) -> Result<marduk_core::root_identity::Fingerprint, WireError> {
    marduk_platform::effects::fingerprint_path(path).map_err(|_| WireError::new(Code::StalePlan))
}

#[cfg(target_os = "linux")]
fn view_error(error: view::ViewError) -> WireError {
    use marduk_platform::linux_view::ViewError;
    match error {
        ViewError::MissingExecutable => WireError::new(Code::TargetUnavailable),
        ViewError::SourceChanged => WireError::new(Code::StalePlan),
        ViewError::InvalidPath => WireError::new(Code::InvalidPath),
        ViewError::Io => WireError::new(Code::Io),
        other => unqualified_route(other.reason()),
    }
}

#[cfg(windows)]
fn view_error(error: view::ViewError) -> WireError {
    use marduk_platform::windows_usvfs::ViewError;
    match error {
        ViewError::MissingExecutable => WireError::new(Code::TargetUnavailable),
        ViewError::SourceChanged => WireError::new(Code::StalePlan),
        ViewError::InvalidPath => WireError::new(Code::InvalidPath),
        ViewError::MappingRefused | ViewError::SpawnRefused => {
            WireError::with_message(Code::LaunchFailed, error.reason())
        }
        ViewError::Io => WireError::new(Code::Io),
        other => unqualified_route(other.reason()),
    }
}

fn cleanup_reason(error: view::ViewError) -> &'static str {
    match error {
        view::ViewError::Io => "cleanup_failed",
        _ => "cleanup_refused",
    }
}

fn launch_failed(message: &str) -> WireError {
    WireError::with_message(Code::LaunchFailed, message)
}

fn started_at() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_owned())
}

fn display(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn stored_manifest_entry(
    entry: &view::ManifestEntry,
) -> marduk_storage::private_views::ManifestEntry {
    marduk_storage::private_views::ManifestEntry {
        path: entry.path.clone(),
        len: entry.len,
        mtime: entry.mtime,
        mtime_nsec: entry.mtime_nsec,
        dev: entry.dev,
        ino: entry.ino,
    }
}

fn platform_manifest_entry(
    entry: &marduk_storage::private_views::ManifestEntry,
) -> view::ManifestEntry {
    view::ManifestEntry {
        path: entry.path.clone(),
        len: entry.len,
        mtime: entry.mtime,
        mtime_nsec: entry.mtime_nsec,
        dev: entry.dev,
        ino: entry.ino,
    }
}

/// Record the identity, digest and length of every file capture just wrote.
///
/// Capture reports the view keys it copied. The destination is the reviewed
/// output role path under the launching profile's output root, so the record
/// names exactly the bytes this launch produced. A key this build cannot map to
/// a role, an unrepresentable path or an unreadable destination is a capture
/// failure: the view stays and cleanup reports `blocked` rather than listing
/// bytes without a durable identity.
#[cfg(any(target_os = "linux", windows))]
fn recorded_captures(plan: &view::ViewPlan, keys: Vec<Vec<u8>>) -> Option<Vec<CaptureOutput>> {
    let mut captures = Vec::with_capacity(keys.len());
    for key in keys {
        let (role, directory, relative) = capture_key(plan, &key)?;
        let path = std::str::from_utf8(relative).ok()?.to_owned();
        let destination = capture_destination(&plan.output_directory, &directory, &path)?;
        let fingerprint = marduk_platform::effects::fingerprint_path(&destination).ok()?;
        captures.push(CaptureOutput {
            role: role.to_owned(),
            path,
            identity: fingerprint.identity,
            sha256: fingerprint.sha256,
            len: fingerprint.len,
        });
    }
    Some(captures)
}

/// Split one capture key into its stable wire role, output directory name and
/// role-relative path.
#[cfg(any(target_os = "linux", windows))]
fn capture_key<'a>(
    plan: &view::ViewPlan,
    key: &'a [u8],
) -> Option<(&'static str, String, &'a [u8])> {
    let data = marduk_platform::private_view_data_prefix(&plan.data_name);
    if let Some(relative) = key.strip_prefix(data.as_bytes()) {
        return Some(("data", plan.data_name.clone(), relative));
    }
    for setting in &plan.settings {
        let prefix = format!("settings/{}/", setting.role);
        if let Some(relative) = key.strip_prefix(prefix.as_bytes()) {
            let role = match setting.role.as_str() {
                "PluginSettings" => "plugin_settings",
                "GameIni" => "game_ini",
                "UserData" => "user_data",
                _ => return None,
            };
            return Some((role, setting.role.clone(), relative));
        }
    }
    None
}

#[cfg(any(target_os = "linux", windows))]
fn capture_destination(output: &Path, directory: &str, relative: &str) -> Option<PathBuf> {
    let mut path = output.join(directory);
    for component in relative.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return None;
        }
        path.push(component);
    }
    (path != output.join(directory)).then_some(path)
}

fn record_dto(record: &PrivateViewRecord) -> LaunchRecord {
    LaunchRecord {
        launch_id: record.id.to_string(),
        launch: LaunchProcess {
            state: record.launch_state.as_str().to_owned(),
            pid: record.pid,
            started_at: record.started_at.clone(),
        },
        cleanup: LaunchCleanup {
            state: record.cleanup_state.as_str().to_owned(),
            reason: record.cleanup_reason.clone(),
        },
        output_directory: display(&record.output_directory),
    }
}
