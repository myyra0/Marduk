//! Deployment preview, apply, restore and recovery handlers.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use marduk_core::deployment::{
    DeployError, DeploymentMode, DeploymentSettings, DeploymentWrites, IntentPayload, OperationId,
    OperationKind, OperationStatus, Phase, PlanId, PreState, SettingsPayload, StepEvent,
};
use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::recovery::{CopyEffects, Journal};
use marduk_core::resolve::{ResolvedFiles, ReviewedRoute, RouteReason};
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_core::targets::{RootRole, TargetFile};
use marduk_games::{DeployCapability, GameTarget, Title, ToolKind};
use marduk_platform::{DeploymentOwner, InstallationBinding};
use marduk_storage::native_effects::NativeEffects;
use marduk_storage::operation_journal::{BinaryPatchScope, SelectedInstallation};
use sha2::{Digest, Sha256};

use super::installations::{active_deployment_refusal, operation, retained_receipts, snapshot_dto};
use super::settings::full_settings_unsupported;
use super::{
    Availability, AvailabilitySet, CaptureView, Code, DeploymentInfo, Installation, ModeMatrix,
    Operation, Preview, PreviewFile, PreviewSetting, Progress, ProgressFeed, RestoreResult, Role,
    Target, UnresolvedLaunch, WireError, Workspace, WorkspaceStatus, decimal, deploy_error,
    engine_modes, hex, host_modes, host_platform, import_error, label, phase_hook_error,
    physical_unsupported, root_error, unsupported_effect,
};

fn reopen_deployment(
    selected: &SelectedInstallation,
) -> Result<Arc<InstallationBinding>, WireError> {
    marduk_platform::reopen_recorded_installation(
        &selected.locator,
        selected.data_directory.as_deref(),
        &selected.installation,
        &selected.data,
    )
    .map(Arc::new)
    .map_err(root_error)
}

pub(crate) fn library_routes(resolved: &ResolvedFiles) -> (Vec<TargetFile>, Vec<ReviewedRoute>) {
    let targets: Vec<_> = resolved
        .entries
        .iter()
        .map(|entry| entry.target.clone())
        .collect();
    let routes = targets
        .iter()
        .filter_map(|target| {
            let reason = match target.root {
                RootRole::Data | RootRole::UserData => RouteReason::ModFile,
                RootRole::GameRoot => RouteReason::ReviewedGameRootFile,
                RootRole::PluginSettings | RootRole::GameIni => return None,
            };
            Some(ReviewedRoute {
                target: target.clone(),
                reason,
            })
        })
        .collect();
    (targets, routes)
}

fn generated_writes(
    writes: Vec<marduk_games::behaviour::FileWrite>,
    user_data: Option<(marduk_core::targets::RelativePath, SettingsPayload)>,
) -> Vec<(TargetFile, SettingsPayload)> {
    writes
        .into_iter()
        .map(|write| {
            let payload = SettingsPayload {
                sha256: Sha256::digest(&write.bytes).into(),
                len: write.bytes.len() as u64,
                bytes: write.bytes,
            };
            (
                TargetFile {
                    root: write.root,
                    relative: write.path,
                },
                payload,
            )
        })
        .chain(user_data.map(|(relative, payload)| {
            (
                TargetFile {
                    root: RootRole::UserData,
                    relative,
                },
                payload,
            )
        }))
        .collect()
}

/// A config-only route is projected through its own document; it has no game
/// root a deployment may write into.
impl Workspace {
    fn require_deployable_game(&self, selected: &SelectedInstallation) -> Result<(), WireError> {
        if matches!(
            self.game(&selected.game_key)?.deploy(),
            DeployCapability::Files
        ) {
            Ok(())
        } else {
            Err(unsupported_effect())
        }
    }

    /// Whether the selected title declares file deployment, independent of its
    /// launch lane.
    fn deploys_files(&self, selected: &SelectedInstallation) -> bool {
        self.game(&selected.game_key)
            .is_ok_and(|title| matches!(title.deploy(), DeployCapability::Files))
    }

    /// The modes the selected title offers on this platform, derived from its
    /// independent capabilities. A title with neither file deployment nor an
    /// in-root executable advertises neither entry, and that absence is a title
    /// capability rather than an installation fault.
    fn game_modes(&self, selected: Option<&SelectedInstallation>) -> ModeMatrix {
        match selected.and_then(|selected| self.game(&selected.game_key).ok()) {
            Some(title) => engine_modes(title.deploy(), title.launch(), host_platform()).matrix(),
            None => host_modes(),
        }
    }
}

#[cfg(target_os = "linux")]
fn referenced_parent(intents: &[String], directory: &str) -> bool {
    let directory = directory.to_ascii_lowercase();
    intents.iter().any(|intent| {
        intent.len() > directory.len()
            && intent.starts_with(&directory)
            && intent.as_bytes()[directory.len()] == b'/'
    })
}

#[cfg(target_os = "linux")]
fn sort_parents_deepest_first<T>(mut parents: Vec<T>, path_of: impl Fn(&T) -> &str) -> Vec<T> {
    parents.sort_by_key(|parent| {
        std::cmp::Reverse(path_of(parent).bytes().filter(|byte| *byte == b'/').count())
    });
    parents
}

impl Workspace {
    /// A refused stale Apply discards its own creation records, then reclaims
    /// only the directories no other unclaimed plan on the same root references.
    /// A plan that recorded no parents has no receipts to lose, so it stays
    /// replayable instead of being discarded with nothing to reclaim.
    #[cfg(target_os = "linux")]
    fn cleanup_refused_preview_parents(&mut self, plan: PlanId, binding: &InstallationBinding) {
        let data_parents = self.journal.preview_parents(plan).unwrap_or_default();
        let game_parents = self.journal.game_preview_parents(plan).unwrap_or_default();
        if data_parents.is_empty() && game_parents.is_empty() {
            return;
        }
        if self.journal.discard_preview_parents(plan).is_err() {
            return;
        }
        let (installation, data) = binding.identities();
        if !data_parents.is_empty()
            && let Ok(intents) = self.journal.live_preview_intents(data, plan, true)
        {
            for parent in sort_parents_deepest_first(data_parents, |p| p.path.as_str()) {
                if !referenced_parent(&intents, parent.path.as_str()) {
                    let _ = binding.remove_preview_parent(&parent.path, &parent.identity);
                }
            }
        }
        if !game_parents.is_empty()
            && let Ok(intents) =
                self.journal
                    .live_preview_intents_for(RootRole::GameRoot, installation, plan, true)
        {
            for (path, identity) in sort_parents_deepest_first(game_parents, |(p, _)| p.as_str()) {
                if !referenced_parent(&intents, path.as_str()) {
                    let _ = binding.remove_game_preview_parent(&path, &identity);
                }
            }
        }
    }

    /// After the restored files are durable, reclaim this plan's recorded
    /// parents deepest-first. A missing, changed or non-empty directory is
    /// left in place and does not fail Restore.
    #[cfg(target_os = "linux")]
    fn cleanup_restored_preview_parents(
        &mut self,
        deploy: OperationId,
        binding: &InstallationBinding,
    ) {
        let Ok(Some(plan)) = self.journal.preview_parent_plan(deploy) else {
            return;
        };
        let (installation, data) = binding.identities();
        if let Ok(parents) = self.journal.preview_parents(plan)
            && !parents.is_empty()
            && let Ok(intents) = self.journal.live_preview_intents(data, plan, true)
        {
            for parent in sort_parents_deepest_first(parents, |p| p.path.as_str()) {
                // Another preview that can still be applied binds this directory
                // even while it is empty. Keep the receipt so its own Restore can
                // reclaim it later.
                if referenced_parent(&intents, parent.path.as_str()) {
                    continue;
                }
                if binding
                    .remove_preview_parent(&parent.path, &parent.identity)
                    .is_ok()
                {
                    let _ = self.journal.remove_preview_parent(plan, &parent);
                }
            }
        }
        if let Ok(game_parents) = self.journal.game_preview_parents(plan)
            && !game_parents.is_empty()
            && let Ok(intents) =
                self.journal
                    .live_preview_intents_for(RootRole::GameRoot, installation, plan, true)
        {
            for (path, identity) in sort_parents_deepest_first(game_parents, |(p, _)| p.as_str()) {
                if referenced_parent(&intents, path.as_str()) {
                    continue;
                }
                if binding.remove_game_preview_parent(&path, &identity).is_ok() {
                    let _ = self.journal.remove_game_preview_parent(plan, &path);
                }
            }
        }
    }

    pub(crate) fn status(&mut self) -> Result<WorkspaceStatus, WireError> {
        let selected = self.journal.selected_installation().map_err(deploy_error)?;
        self.status_from(selected)
    }

    pub(crate) fn status_from(
        &mut self,
        selected: Option<SelectedInstallation>,
    ) -> Result<WorkspaceStatus, WireError> {
        // The selected profile is a projection over editable documents. A bad
        // document never blocks status, Restore, Recover or operation reads.
        let mut profile = None;
        let mut profile_error = None;
        let mut active_profile_id = None;

        let mut installation = None;
        let mut target = Availability {
            available: false,
            blocker: Some(WireError::new(Code::TargetUnavailable)),
        };
        let mut pending = None;
        let mut active_generation_id = None;
        let mut unresolved_launches = Vec::new();
        let mut deployment = None;
        let mut pending_transfers = Vec::new();
        // The selected game's own modes come before the platform matrix.
        let modes = self.game_modes(selected.as_ref());
        // Client deploy/restore is available only where the recorded pair still
        // reopens, both roots sit on a volume the record proves, and the app and
        // game roots share a rename domain. The locator's volume class alone is
        // not evidence. No bound installation has no proven pair.
        let mut effects = Availability {
            available: false,
            blocker: Some(unsupported_effect()),
        };
        let mut restore = None;

        if let Some(selected) = selected {
            match self.reopen(&selected) {
                Ok(binding) => {
                    target = Availability {
                        available: true,
                        blocker: None,
                    };
                    (effects, deployment) = self.deployment_state(&selected, &binding);
                }
                Err(error) => {
                    target.blocker = Some(error.clone());
                    effects.blocker = Some(error);
                    if selected.active_generation.is_some()
                        && let Ok(binding) = reopen_deployment(&selected)
                    {
                        let (availability, info) = self.deployment_state(&selected, &binding);
                        restore = Some(availability);
                        deployment = info;
                    }
                }
            }
            let SelectedInstallation {
                id,
                locator,
                pending: pending_status,
                active_generation,
                ..
            } = selected;

            installation = Some(Installation {
                id: decimal(id),
                label: label(&locator),
            });
            active_generation_id = active_generation.map(decimal);
            pending = pending_status.map(operation);
            unresolved_launches = self
                .views
                .unresolved_launches(id)
                .map_err(deploy_error)?
                .into_iter()
                .map(unresolved_launch)
                .collect();
            active_profile_id = self
                .journal
                .active_profile(&selected.data)
                .map_err(deploy_error)?
                .map(|profile| decimal(profile.get()));
            // A receipt read can fail when the catalog root moved or its volume
            // is unqualified. Status still reports that through availability, so
            // it degrades to no outstanding receipts instead of failing.
            pending_transfers = self.pending_transfers(id).unwrap_or_default();
            match self.catalog.selected_profile(id).map_err(import_error)? {
                Some(selected_profile) => {
                    match self.catalog.named_profile(ProfileId::new(selected_profile)) {
                        Ok(named) => profile = Some(snapshot_dto(named)),
                        Err(error) => {
                            let mut error = import_error(error);
                            if error.code == Code::InvalidProfileFile {
                                // Name the profile's header document so a client
                                // can offer "open profile document" even when the
                                // failing sibling is the modlist.
                                let header = self
                                    .app_data
                                    .join("profiles")
                                    .join(decimal(selected_profile))
                                    .join("profile.toml");
                                let detail = error.message.take().unwrap_or_default();
                                error.message = Some(format!(
                                    "{}: the profile is unreadable ({detail})",
                                    header.display()
                                ));
                            }
                            profile_error = Some(error);
                        }
                    }
                }
                None => {}
            }
        }

        let import = if self.catalog.stage_available() {
            Availability {
                available: true,
                blocker: None,
            }
        } else {
            Availability {
                available: false,
                blocker: Some(WireError::new(Code::StageUnavailable)),
            }
        };

        Ok(WorkspaceStatus {
            installation,
            profile,
            profile_error,
            active_profile_id,
            availability: AvailabilitySet {
                target,
                import,
                deploy: effects.clone(),
                restore: restore.unwrap_or(effects),
            },
            modes,
            pending,
            active_generation_id,
            unresolved_launches,
            deployment,
            reconciliation: self.reconciliation.clone(),
            catalogue_issues: self.catalogue_issues.clone(),
            pending_transfers,
        })
    }

    pub(crate) fn deploy_preview(
        &mut self,
        revision: ProfileRevision,
        mode: DeploymentMode,
        settings: &'static str,
    ) -> Result<Preview, WireError> {
        let selected = self.selected_pair()?;
        self.require_definition_current(&selected)?;
        self.require_deployable_game(&selected)?;
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        // The client surface accepts only the one physical mode this platform
        // offers. A refused mode names the route; nothing is written and no
        // Copy publication is substituted.
        if mode != DeploymentMode::LinuxHardlink || !cfg!(target_os = "linux") {
            return Err(physical_unsupported());
        }
        self.preview_plan(selected, &binding, revision, mode, settings)
    }

    pub(crate) fn preview_plan(
        &mut self,
        selected: SelectedInstallation,
        binding: &Arc<InstallationBinding>,
        revision: ProfileRevision,
        mode: DeploymentMode,
        settings: &'static str,
    ) -> Result<Preview, WireError> {
        // An unresolved wizard recovery owns the game root. Refuse before
        // native resolution can create missing Data parents.
        if let Some(error) = &self.wizard_recovery_error {
            return Err(error.clone());
        }
        self.require_native_effects(&selected, binding)?;
        self.ensure_selected_profile_not_group()?;
        let requested =
            DeploymentSettings::parse(settings).ok_or_else(full_settings_unsupported)?;
        let game = self.game(&selected.game_key)?;
        let profile = self.current_profile()?;
        let (named, mut inputs, mut resolved) =
            self.resolve_routed_profile_files(profile, &selected, game)?;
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
        #[cfg(any(target_os = "linux", windows))]
        let generated = if game.behaviour().tag() == "larian_bg3" {
            let user = self.bind_larian_user_data(&selected)?;
            if !same_rename_domain(binding.identities().0, user.identities().0) {
                return Err(WireError::with_message(
                    Code::UnsupportedTarget,
                    "BG3 user data and the game installation do not share a physical deployment domain",
                ));
            }
            let (runtime, _, _) = self
                .journal
                .user_data(&selected)
                .map_err(deploy_error)?
                .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
            crate::larian_deploy::route_and_generate(
                &self.app_data,
                &selected,
                &user,
                &runtime,
                &mut resolved,
                &mod_order,
            )?
        } else {
            None
        };
        #[cfg(not(any(target_os = "linux", windows)))]
        let generated = None;
        let behaviour_plan = crate::re_engine::plan_behaviour_for_resolved(
            &self.app_data,
            &selected,
            game,
            &resolved,
            loadorder.as_deref(),
            &mod_order,
        )?;
        let _ = &behaviour_plan.warnings;
        crate::re_engine::apply_behaviour_routes(&named.snapshot, &mut resolved, &behaviour_plan)?;
        crate::re_engine::remove_generated_collisions(&mut resolved, &behaviour_plan.file_writes);
        let overwrite = self.current_overwrite(selected.id, profile.get(), game)?;
        crate::overwrite::apply_priority(&overwrite, &mut resolved, &behaviour_plan.file_writes)?;
        let transformed = crate::re_engine::transformed_sources(
            &self.app_data,
            profile,
            &resolved,
            &behaviour_plan,
            true,
        )?;
        if self
            .journal
            .root_state(&selected.data)
            .is_ok_and(|s| s.pending.is_none() && s.active.is_none())
            && self
                .views
                .unresolved_launches(selected.id)
                .is_ok_and(|u| u.is_empty())
        {
            crate::re_engine::prune_stale_transforms(&self.app_data, profile, &transformed);
        }
        let had_transforms = !transformed.is_empty();
        let settings_paths = if requested == DeploymentSettings::Full {
            Some(self.selected_settings_paths(&selected, game)?)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, None, mode, settings_paths, Some(profile))?;
        port.set_transformed_sources(transformed);
        inputs.inventory = port
            .seal_transform_inputs(inputs.inventory)
            .map_err(deploy_error)?;
        let timestamps = self.reviewed_plugin_timestamps(
            &selected,
            game,
            &named.snapshot,
            &inputs,
            &resolved,
            binding,
        )?;
        let mut captured = crate::overwrite::deployment_writes(&overwrite)?;
        captured.extend(generated_writes(behaviour_plan.file_writes, generated));
        let generated = captured;
        let (mut targets, mut routes) = library_routes(&resolved);
        for (target, _) in &generated {
            let reason = match target.root {
                RootRole::Data | RootRole::UserData => RouteReason::ModFile,
                RootRole::GameRoot => RouteReason::ReviewedGameRootFile,
                RootRole::PluginSettings | RootRole::GameIni => {
                    return Err(WireError::new(Code::UnsupportedTarget));
                }
            };
            targets.push(target.clone());
            routes.push(ReviewedRoute {
                target: target.clone(),
                reason,
            });
        }
        marduk_core::deployment::deploy_preview(&targets, &routes, |target| {
            port.inspect_target(target)
        })
        .map_err(deploy_error)?;
        let (settings_inputs, ignored_live_entries) = if requested == DeploymentSettings::Full {
            let (reviewed, ignored) = self.reviewed_settings(
                &selected,
                game,
                profile,
                &named.snapshot,
                &inputs,
                &resolved,
            )?;
            (Some(reviewed), ignored)
        } else {
            (None, Vec::new())
        };
        #[cfg(target_os = "linux")]
        port.record_preview_parents();
        // The native intent points at the publishable artifact; its original
        // source remains bound by the inventory seal above.
        for entry in &mut resolved.entries {
            let target = entry.target.relative.clone();
            if let Some(winner) = entry.winner_mut()
                && port.has_transformed_source(winner.mod_id, &target)
            {
                winner.input.relative = target;
            }
        }
        let plan = match marduk_core::deployment::preview_deployment_with_generated(
            &mut self.journal,
            &mut port,
            &named.snapshot,
            inputs.inventory,
            &selected.installation,
            &selected.data,
            mode,
            requested,
            settings_inputs,
            &resolved,
            DeploymentWrites {
                generated,
                lock_plugins: marduk_games::features::bethesda::title_policy(game)
                    .is_some_and(|policy| policy.lock_plugins_txt),
                timestamps,
            },
        ) {
            Ok(plan) => plan,
            Err(error) => {
                if had_transforms
                    && self
                        .journal
                        .root_state(&selected.data)
                        .is_ok_and(|s| s.pending.is_none() && s.active.is_none())
                {
                    crate::re_engine::cleanup_profile_transforms(&self.app_data, profile);
                }
                return Err(deploy_error(error));
            }
        };
        #[cfg(target_os = "linux")]
        {
            let game_parents = port.take_game_preview_parents();
            if !game_parents.is_empty() {
                self.journal
                    .record_game_preview_parents(plan.id, &game_parents)
                    .map_err(deploy_error)?;
            }
        }
        if let Some(seal) = crate::re_engine::archive_seal(&behaviour_plan.binary_patches)? {
            self.journal
                .record_archive_review(plan.id, seal)
                .map_err(deploy_error)?;
        }
        let by_target: BTreeMap<_, _> = resolved
            .entries
            .iter()
            .map(|entry| {
                (
                    (entry.target.root.as_str(), entry.target.relative.as_str()),
                    entry,
                )
            })
            .collect();
        let files = plan
            .intents
            .iter()
            .filter(|intent| !intent.target.target.root.is_settings() && intent.source().is_some())
            .map(|intent| {
                let source = intent
                    .source()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let target = &intent.target.target;
                let entry = by_target
                    .get(&(target.root.as_str(), target.relative.as_str()))
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let winner = entry
                    .winner()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                if winner.mod_id != source.mod_id {
                    return Err(WireError::new(Code::StalePlan));
                }
                Ok(PreviewFile {
                    target: Target {
                        role: Role::of(intent.target.target.root)?,
                        path: intent.target.target.relative.as_str().to_owned(),
                    },
                    winner: decimal(winner.member.get()),
                    candidates: entry
                        .candidates
                        .iter()
                        .map(|candidate| decimal(candidate.member.get()))
                        .collect(),
                    needs_backup: matches!(intent.original, PreState::Regular(_)),
                })
            })
            .collect::<Result<Vec<_>, WireError>>()?;
        let mut plugins = None;
        let mut ini = Vec::new();
        let mut user_data = Vec::new();
        for intent in &plan.intents {
            let role = Role::of(intent.target.target.root)?;
            let payload = match &intent.payload {
                IntentPayload::Settings(payload) | IntentPayload::LockedSettings(payload) => {
                    payload
                }
                _ => continue,
            };
            let setting = PreviewSetting {
                role,
                path: intent.target.target.relative.as_str().to_owned(),
                sha256: hex(&payload.sha256),
                len: payload.len,
            };
            match role {
                Role::PluginSettings => plugins = Some(setting),
                Role::GameIni => ini.push(setting),
                Role::UserData => user_data.push(setting),
                Role::Data | Role::GameRoot => {}
            }
        }
        Ok(Preview {
            id: Some(decimal(plan.id.get())),
            profile_id: decimal(plan.profile.get()),
            revision: plan.revision.to_hex(),
            installation_id: decimal(selected.id),
            label: label(&selected.locator),
            mode: plan.mode.as_str().to_owned(),
            settings: plan.settings.as_str().to_owned(),
            files,
            overwrite_files: overwrite.into_iter().map(|file| file.entry).collect(),
            plugins,
            ini,
            user_data,
            ignored_live_entries,
            blockers: Vec::new(),
        })
    }

    pub(crate) fn deploy_apply(&mut self, plan: PlanId) -> Result<Operation, WireError> {
        self.deploy_apply_with_progress(plan, |_| {})
    }

    pub(crate) fn deploy_apply_with_progress(
        &mut self,
        plan: PlanId,
        progress: impl FnMut(Progress),
    ) -> Result<Operation, WireError> {
        let mut feed = ProgressFeed::new(progress);
        // A recorded claim is a durable answer, independent of the live root.
        if let Some(status) = self.journal.claimed(plan).map_err(deploy_error)? {
            if let Some(event) = StepEvent::terminal(&status) {
                feed.emit(event);
            }
            return self.recorded_operation(status);
        }
        // A discarded plan already lost its creation receipts. Replaying it
        // would write files whose parents can no longer be reclaimed.
        if self
            .journal
            .preview_parents_discarded(plan)
            .map_err(deploy_error)?
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if let Some(error) = &self.file_edit_error {
            return Err(error.clone());
        }
        // An unresolved wizard recovery owns the game root. A deployment write
        // must not run beside it.
        if let Some(error) = &self.wizard_recovery_error {
            return Err(error.clone());
        }
        let selected = self.selected_pair()?;
        self.require_definition_current(&selected)?;
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        self.require_native_effects(&selected, &binding)?;
        let result = self.apply_reviewed_deploy(plan, &selected, &binding, &mut feed);
        #[cfg(target_os = "linux")]
        if matches!(&result, Err(error) if error.code == Code::StalePlan)
            && matches!(self.journal.claimed(plan), Ok(None))
            && self
                .journal
                .root_state(binding.identities().1)
                .is_ok_and(|state| state.pending.is_none() && state.active.is_none())
        {
            self.cleanup_refused_preview_parents(plan, &binding);
        }
        result
    }

    fn apply_reviewed_deploy(
        &mut self,
        plan: PlanId,
        selected: &SelectedInstallation,
        binding: &Arc<InstallationBinding>,
        feed: &mut ProgressFeed<impl FnMut(Progress)>,
    ) -> Result<Operation, WireError> {
        // The recorded mode decides the effect method; the live request never
        // substitutes one publication for another.
        let stored = self
            .journal
            .plan(plan)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if stored.installation != selected.installation || stored.data != selected.data {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        // The plan belongs to the profile selected at Preview. A selection
        // change is stale even when the replacement profile is byte-identical.
        let current = self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if current != stored.profile.get() {
            return Err(WireError::new(Code::StalePlan));
        }
        let game = self.game(&selected.game_key)?;
        let settings_paths = if stored.settings == DeploymentSettings::Full {
            let paths = self.recorded_settings_paths(selected, game)?;
            if let Some(label) = self.settings_shared_label(selected, &paths)? {
                return Err(Self::settings_refusal(label));
            }
            let seal =
                self.settings_current_seal(selected, game, stored.profile, stored.inventory)?;
            if stored.settings_roots.is_none() || stored.settings_seal != Some(seal) {
                return Err(WireError::new(Code::StalePlan));
            }
            if marduk_games::features::bethesda::title_policy(game)
                .is_some_and(|policy| policy.lock_plugins_txt)
                && !stored
                    .intents
                    .iter()
                    .any(|intent| matches!(intent.payload, IntentPayload::LockedSettings(_)))
            {
                return Err(WireError::new(Code::StalePlan));
            }
            Some(paths)
        } else {
            None
        };
        let mut port = self.native_effects(
            selected,
            None,
            stored.mode,
            settings_paths,
            Some(stored.profile),
        )?;
        let loadorder = self.catalog.read_loadorder(stored.profile.get()).ok();
        let (named, inputs, mut resolved) =
            self.resolve_routed_profile_files(stored.profile, selected, game)?;
        let mod_order: Vec<u64> = named
            .snapshot
            .members
            .iter()
            .map(|member| member.mod_id.get())
            .collect();
        // Recompute the behaviour plan from the reviewed profile's live
        // resolution so generated files (a `.me3` profile, a dummy BSA) are
        // regenerated even though the plan records no placement for inputs the
        // behaviour itself suppresses.
        #[cfg(any(target_os = "linux", windows))]
        let user_generated = if game.behaviour().tag() == "larian_bg3" {
            let (runtime, user) = self.recorded_larian_user_data(selected)?;
            crate::larian_deploy::route_and_generate(
                &self.app_data,
                selected,
                &user,
                &runtime,
                &mut resolved,
                &mod_order,
            )?
        } else {
            None
        };
        #[cfg(not(any(target_os = "linux", windows)))]
        let user_generated = None;
        let behaviour_plan = crate::re_engine::plan_behaviour_for_resolved(
            &self.app_data,
            selected,
            game,
            &resolved,
            loadorder.as_deref(),
            &mod_order,
        )?;
        crate::re_engine::apply_behaviour_routes(&named.snapshot, &mut resolved, &behaviour_plan)?;
        crate::re_engine::remove_generated_collisions(&mut resolved, &behaviour_plan.file_writes);
        let overwrite = self.current_overwrite(selected.id, stored.profile.get(), game)?;
        crate::overwrite::apply_priority(&overwrite, &mut resolved, &behaviour_plan.file_writes)?;
        port.set_transformed_sources(crate::re_engine::transformed_sources(
            &self.app_data,
            stored.profile,
            &resolved,
            &behaviour_plan,
            false,
        )?);
        // A stale transform must be refused before publishing an owned marker.
        marduk_core::deployment::preflight_deployment(&mut self.journal, &mut port, plan)
            .map_err(deploy_error)?;
        let mut reviewed_timestamps: Vec<_> = stored
            .intents
            .iter()
            .filter_map(|intent| match intent.payload {
                IntentPayload::Timestamped { unix_seconds, .. } => {
                    Some((&intent.target.target.relative, unix_seconds))
                }
                _ => None,
            })
            .collect();
        reviewed_timestamps.sort_unstable_by_key(|(_, seconds)| *seconds);
        let timestamps = self.reviewed_plugin_timestamps(
            selected,
            game,
            &named.snapshot,
            &inputs,
            &resolved,
            binding,
        )?;
        if !reviewed_timestamps
            .into_iter()
            .map(|(path, _)| path)
            .eq(timestamps.iter().map(|(path, _)| path))
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let mut generated = crate::overwrite::deployment_writes(&overwrite)?;
        generated.extend(generated_writes(behaviour_plan.file_writes, user_generated));
        let reviewed = stored
            .intents
            .iter()
            .filter_map(|intent| match &intent.payload {
                IntentPayload::Settings(payload) if !intent.target.target.root.is_settings() => {
                    let target = &intent.target.target;
                    Some((target.root, target.relative.as_str(), payload))
                }
                _ => None,
            });
        if !reviewed.eq(generated
            .iter()
            .map(|(target, payload)| (target.root, target.relative.as_str(), payload)))
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let reviewed_seal = crate::re_engine::archive_seal(&behaviour_plan.binary_patches)?;
        let recorded_seal = self.journal.archive_review(plan).map_err(deploy_error)?;
        match (reviewed_seal, recorded_seal) {
            (None, None) => {}
            (Some(current), Some(recorded)) if current == recorded => {}
            _ => return Err(WireError::new(Code::StalePlan)),
        }
        crate::re_engine::verify_binary_patches_ready(&binding, &behaviour_plan.binary_patches)?;
        if self
            .journal
            .outstanding_archive_scope(selected.id)
            .map_err(deploy_error)?
        {
            return Err(WireError::new(Code::Busy));
        }
        let re_pak = game.tools().contains(&ToolKind::RePakRestore);
        let archive_patches = &behaviour_plan.binary_patches;
        if let DeploymentOwner::Foreign(owner) = binding
            .claim_deployment(self.catalog.id(), &self.app_data)
            .map_err(deploy_error)?
        {
            return Err(foreign_deployment(&owner));
        }
        let committed = marduk_core::deployment::commit_deployment_with_progress_and_archive(
            &mut self.journal,
            &mut port,
            plan,
            || false,
            |event| feed.emit(event),
            |journal, op| {
                crate::re_engine::apply_binary_patches(
                    journal,
                    binding.as_ref(),
                    BinaryPatchScope::Deploy,
                    op.get(),
                    archive_patches,
                    re_pak,
                )
                .map_err(phase_hook_error)
            },
        );
        self.clear_marker_if_idle(binding, selected)?;
        let status = committed.map_err(deploy_error)?;
        if status.phase == Phase::Completed {
            if stored.settings == DeploymentSettings::Full
                && let Some(policy) = marduk_games::features::bethesda::title_policy(game)
            {
                if let Some(ext) = policy.archive_sync_extension() {
                    let (named, inputs, resolved) = self.resolve_profile_files(stored.profile)?;
                    let archives = crate::settings::deployed_mod_archives(
                        &named.snapshot,
                        &inputs,
                        &resolved,
                        ext,
                    );
                    let profile_dir = self
                        .catalog
                        .profile_path_for(stored.profile.get())
                        .map_err(import_error)?;
                    crate::settings::write_managed_archives(&profile_dir, &archives)?;
                }
            }
        } else if status.phase == Phase::RolledBack {
            crate::re_engine::cleanup_profile_transforms(&self.app_data, stored.profile);
        }
        self.operation_with_reports(status, &mut port)
    }

    pub(crate) fn restore_generation(&mut self) -> Result<RestoreResult, WireError> {
        let selected = self.selected_pair()?;
        self.restore_with_progress(selected.id, |_| {})
    }

    /// Restore the recorded generation of the requested installation.
    ///
    /// The route reopens that installation's own recorded locator and root
    /// identities; the current UI selection is not consulted and cannot
    /// redirect the restore.
    pub(crate) fn restore_with_progress(
        &mut self,
        installation_id: u64,
        progress: impl FnMut(Progress),
    ) -> Result<RestoreResult, WireError> {
        let mut feed = ProgressFeed::new(progress);
        let selected = self.installation(installation_id)?;
        let binding = reopen_deployment(&selected);
        let owner = binding
            .as_ref()
            .ok()
            .map(|binding| self.marker_owner(binding))
            .transpose()?;
        // Answer the no-work and pending cases from the journal before the
        // effects gate. A clean root is `NoActiveDeployment`, not an unavailable
        // volume, and a pending Restore reports its tracked status.
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if let Some(op) = state.pending {
            self.journal
                .verify_pending_pair(op, &selected.installation, &selected.data)
                .map_err(deploy_error)?;
            let status = self
                .journal
                .status(op)
                .map_err(deploy_error)?
                .ok_or_else(|| deploy_error(DeployError::UnknownOperation))?;
            if status.kind == OperationKind::Restore {
                if let Some(event) = StepEvent::terminal(&status) {
                    feed.emit(event);
                }
                return Ok(RestoreResult::Operation {
                    operation: operation(status),
                });
            }
            return Err(deploy_error(DeployError::Busy));
        }
        if state.active.is_none() {
            if let Ok(binding) = &binding
                && matches!(owner, Some(DeploymentOwner::Owned(_)))
            {
                self.clear_marker(binding)?;
            }
            return Ok(RestoreResult::NoActiveDeployment {
                code: Code::NoActiveDeployment,
            });
        }
        let binding = binding?;
        self.require_native_effects(&selected, &binding)?;
        let generation = state.active.expect("an active generation was checked");
        let record = self.journal.generation(generation).map_err(deploy_error)?;
        let settings_paths = if record.settings.is_some() {
            Some(self.restore_settings_paths(record.deploy, &selected)?)
        } else {
            None
        };
        let deploy_profile = self
            .journal
            .operation_profile(record.deploy)
            .map_err(deploy_error)?;
        let deploy_op = record.deploy;
        let re_pak = self
            .game(&selected.game_key)?
            .tools()
            .contains(&ToolKind::RePakRestore);
        let mut port = self.native_effects(
            &selected,
            Some(&binding),
            record.mode,
            settings_paths,
            deploy_profile,
        )?;
        match marduk_core::deployment::restore_with_progress_and_archive(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
            |event| {
                if event.phase != Phase::Completed {
                    feed.emit(event);
                }
            },
            |journal, _op| {
                crate::re_engine::restore_archive_scope(
                    journal,
                    &binding,
                    BinaryPatchScope::Deploy,
                    deploy_op.get(),
                    re_pak,
                )
                .map(|_| ())
                .map_err(phase_hook_error)
            },
        ) {
            Ok(status) => {
                if status.phase == Phase::Completed {
                    if let Some(profile) = deploy_profile {
                        crate::re_engine::cleanup_profile_transforms(&self.app_data, profile);
                        if let Ok(dir) = self.catalog.profile_path_for(profile.get()) {
                            crate::settings::clear_managed_archives(&dir);
                        }
                    }
                    #[cfg(target_os = "linux")]
                    self.cleanup_restored_preview_parents(record.deploy, &binding);
                    self.clear_marker(&binding)?;
                    feed.emit(StepEvent::terminal(&status).expect("completed restore"));
                }
                Ok(RestoreResult::Operation {
                    operation: self.operation_with_reports(status, &mut port)?,
                })
            }
            Err(DeployError::NoActiveDeployment) => Ok(RestoreResult::NoActiveDeployment {
                code: Code::NoActiveDeployment,
            }),
            Err(error) => Err(deploy_error(error)),
        }
    }

    pub(crate) fn selected_pair(&mut self) -> Result<SelectedInstallation, WireError> {
        self.journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The requested installation's recorded locator and roots.
    pub(crate) fn installation(&mut self, id: u64) -> Result<SelectedInstallation, WireError> {
        self.journal
            .installation(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The effects availability and the marker owner for one installation.
    ///
    /// A marker owned by another catalog is the dominant fact: this client may
    /// neither deploy nor restore, and the blocker names the owner.
    fn deployment_state(
        &self,
        selected: &SelectedInstallation,
        binding: &InstallationBinding,
    ) -> (Availability, Option<DeploymentInfo>) {
        match binding
            .deployment_owner(self.catalog.id())
            .map_err(deploy_error)
        {
            Ok(DeploymentOwner::Foreign(owner)) => (
                Availability {
                    available: false,
                    blocker: Some(foreign_deployment(&owner)),
                },
                Some(deployment_info(&owner)),
            ),
            Ok(owner) => {
                let blocker = if !self.deploys_files(selected) {
                    // The title capability is decided before the platform
                    // fallback: no physical mode exists for this route, and
                    // naming a platform limitation would be the wrong fact.
                    Some(unsupported_effect())
                } else if ModeMatrix::for_platform(host_platform()).physical.is_none() {
                    Some(physical_unsupported())
                } else {
                    self.require_native_effects(selected, binding).err()
                };
                (
                    Availability {
                        available: blocker.is_none(),
                        blocker,
                    },
                    marker_owner(owner),
                )
            }
            Err(error) => (
                Availability {
                    available: false,
                    blocker: Some(error),
                },
                None,
            ),
        }
    }

    pub(crate) fn marker_owner(
        &self,
        binding: &InstallationBinding,
    ) -> Result<DeploymentOwner, WireError> {
        match binding
            .deployment_owner(self.catalog.id())
            .map_err(deploy_error)?
        {
            DeploymentOwner::Foreign(owner) => Err(foreign_deployment(&owner)),
            owner => Ok(owner),
        }
    }

    /// A replacement destination must be vacant. Either this catalog's marker
    /// (an active target of its own deployment) or another catalog's marker
    /// blocks the binding change until Restore clears it.
    pub(crate) fn require_vacant_destination(
        &self,
        binding: &InstallationBinding,
    ) -> Result<(), WireError> {
        match binding
            .deployment_owner(self.catalog.id())
            .map_err(deploy_error)?
        {
            DeploymentOwner::Vacant => Ok(()),
            DeploymentOwner::Owned(_) | DeploymentOwner::Foreign(_) => {
                Err(active_deployment_refusal())
            }
        }
    }

    fn clear_marker(&self, binding: &InstallationBinding) -> Result<(), WireError> {
        binding
            .clear_deployment(self.catalog.id())
            .map_err(|error| {
                WireError::with_message(
                    deploy_error(error).code,
                    "could not clear the deployment marker; retry recovery",
                )
            })
    }

    fn clear_marker_if_idle(
        &mut self,
        binding: &InstallationBinding,
        selected: &SelectedInstallation,
    ) -> Result<(), WireError> {
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_none() && state.active.is_none() {
            self.clear_marker(binding)?;
        }
        Ok(())
    }

    /// One decision point for a new client-visible deploy or restore. A
    /// locator's volume class alone is not evidence: the recorded pair must
    /// reopen with its supported layout, both roots must sit on a proven
    /// volume, and the app and game roots must share a rename domain or the
    /// staged object cannot be renamed onto the target.
    fn require_native_effects(
        &self,
        selected: &SelectedInstallation,
        binding: &InstallationBinding,
    ) -> Result<(), WireError> {
        self.require_deployable_game(selected)?;
        if !marduk_platform::deploy_volume_qualified(&self.app_data)
            || !marduk_platform::deploy_volume_qualified(&selected.locator)
        {
            return Err(unsupported_effect());
        }
        let app =
            marduk_platform::effects::directory_identity(&self.app_data).map_err(root_error)?;
        if !same_rename_domain(&app, binding.identities().0) {
            return Err(unsupported_effect());
        }
        Ok(())
    }

    pub(crate) fn reopen(
        &self,
        selected: &SelectedInstallation,
    ) -> Result<Arc<InstallationBinding>, WireError> {
        let game = self.game(&selected.game_key)?;
        marduk_platform::reopen_installation(
            &selected.locator,
            game.layout(),
            &selected.installation,
            &selected.data,
        )
        .map(Arc::new)
        .map_err(root_error)
    }

    /// Open the effects port for a deployment.
    ///
    /// `Some` is the pair a Restore or recovery already recorded. A new
    /// Preview or an unclaimed Apply passes `None` so the port freshly
    /// discovers the installation and requires the layout marker; a recorded
    /// pair alone is not admission for new work.
    fn native_effects(
        &self,
        selected: &SelectedInstallation,
        binding: Option<&Arc<InstallationBinding>>,
        mode: DeploymentMode,
        settings: Option<marduk_platform::steam::SettingsPaths>,
        transforms_profile: Option<ProfileId>,
    ) -> Result<NativeEffects, WireError> {
        let game = self.game(&selected.game_key)?;
        let mut port = match binding {
            Some(binding) => NativeEffects::from_binding(
                &self.app_data,
                &selected.locator,
                Arc::clone(binding),
                mode,
                settings,
            ),
            None => NativeEffects::open_with_mode_and_settings(
                &self.app_data,
                &selected.locator,
                *game.layout(),
                mode,
                settings,
            ),
        }
        .map_err(deploy_error)?;
        #[cfg(any(target_os = "linux", windows))]
        if game.behaviour().tag() == "larian_bg3"
            && let Some((_, path, identity)) =
                self.journal.user_data(selected).map_err(deploy_error)?
        {
            port.set_user_data(
                marduk_platform::reopen_user_data(&path, &identity).map_err(root_error)?,
            );
        }
        if let Some(profile) = transforms_profile {
            port.set_transforms_dir(crate::re_engine::profile_transforms_dir(
                &self.app_data,
                profile,
            ));
        }
        if self
            .proof
            .capture_failure
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            port.proof().fail_next_capture();
        }
        if let Some(hook) = self.proof.before_effect {
            port.proof().before_effect(hook);
        }
        Ok(port)
    }

    fn restore_settings_paths(
        &self,
        op: OperationId,
        selected: &SelectedInstallation,
    ) -> Result<marduk_platform::steam::SettingsPaths, WireError> {
        match self
            .journal
            .operation_settings_paths(op)
            .map_err(deploy_error)?
        {
            Some(paths) => Ok(paths),
            // Older operations only stored identities. The native port checks
            // both before accepting the live route as a locator.
            None => self.recorded_settings_paths(selected, self.game(&selected.game_key)?),
        }
    }

    /// Restart reconciliation behind the [`Op::Recover`] wire route.
    ///
    /// `Recover` settles an already-recorded pending operation and creates no
    /// work; the availability rule is owned by `docs/contracts/m1-clients.md`.
    pub(crate) fn recover_pending(
        &mut self,
        installation_id: u64,
    ) -> Result<Option<Operation>, WireError> {
        let selected = self.installation(installation_id)?;
        let binding = reopen_deployment(&selected)?;
        let owner = self.marker_owner(&binding)?;
        let state = self
            .journal
            .root_state(&selected.data)
            .map_err(deploy_error)?;
        if state.pending.is_none() {
            if state.active.is_none() && matches!(owner, DeploymentOwner::Owned(_)) {
                self.clear_marker(&binding)?;
            }
            return Ok(None);
        }
        self.require_native_effects(&selected, &binding)?;
        let pending = state.pending.expect("a pending operation was checked");
        let mode = self.journal.operation_mode(pending).map_err(deploy_error)?;
        let settings_paths = if self
            .journal
            .operation_settings(pending)
            .map_err(deploy_error)?
            .is_some()
        {
            Some(self.restore_settings_paths(pending, &selected)?)
        } else {
            None
        };
        let profile = self
            .journal
            .operation_profile(pending)
            .map_err(deploy_error)?;
        let re_pak = self
            .game(&selected.game_key)?
            .tools()
            .contains(&ToolKind::RePakRestore);
        let mut port =
            self.native_effects(&selected, Some(&binding), mode, settings_paths, profile)?;
        let recovered = marduk_core::recovery::recover_pending_with_archive(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
            |journal, op| {
                let deploy = journal
                    .operation_deploy_op(op)?
                    .ok_or(DeployError::UnknownOperation)?;
                crate::re_engine::restore_archive_scope(
                    journal,
                    &binding,
                    BinaryPatchScope::Deploy,
                    deploy.get(),
                    re_pak,
                )
                .map(|_| ())
                .map_err(phase_hook_error)
            },
        );
        match recovered {
            Ok(status) => {
                // Completed recovery may have rolled the deployment back, so an
                // idle journal now means nothing is deployed and the marker is
                // this catalog's leftover.
                let post_state = self
                    .journal
                    .root_state(&selected.data)
                    .map_err(deploy_error)?;
                if post_state.pending.is_none() && post_state.active.is_none() {
                    if let Some(profile) = profile {
                        crate::re_engine::cleanup_profile_transforms(&self.app_data, profile);
                        if let Ok(dir) = self.catalog.profile_path_for(profile.get()) {
                            crate::settings::clear_managed_archives(&dir);
                        }
                    }
                }
                if matches!(owner, DeploymentOwner::Owned(_)) {
                    self.clear_marker_if_idle(&binding, &selected)?;
                }
                status
                    .map(|status| self.operation_with_reports(status, &mut port))
                    .transpose()
            }
            Err(error) => Err(deploy_error(error)),
        }
    }

    /// The launch target for this title, including the proof override.
    pub(crate) fn launch_target(&self, title: &Title, root: &Path) -> GameTarget {
        if let Some(target) = self.proof.game_target {
            return target;
        }
        #[cfg(target_os = "linux")]
        if title.behaviour().tag() == "larian_bg3" && crate::larian_deploy::native_build(root) {
            return GameTarget::Native;
        }
        let _ = root;
        title.installation_target()
    }

    /// Build the client operation DTO plus the operation-owned locations of
    /// retained settings bytes and recorded save-back attempts.
    fn operation_with_reports(
        &mut self,
        status: OperationStatus,
        port: &mut NativeEffects,
    ) -> Result<Operation, WireError> {
        let id = status.id;
        let mut dto = operation(status.clone());
        let Ok(steps) = self.journal.steps(id) else {
            return Ok(dto);
        };
        dto.retained_files = retained_receipts(&status.retained, &steps, |step, at| {
            let path = port.retained_location(step, at)?;
            Some((Role::of(step.spec.target.target.root).ok()?, path))
        });
        dto.captures = self.capture_views(id)?;
        Ok(dto)
    }

    pub(crate) fn capture_views(&mut self, id: OperationId) -> Result<Vec<CaptureView>, WireError> {
        self.journal
            .captures(id)
            .unwrap_or_default()
            .into_iter()
            .map(|capture| {
                Ok(CaptureView {
                    role: Role::of(capture.role)?,
                    path: capture.leaf,
                    phase: capture.phase.as_str().to_owned(),
                    retained: capture.retained,
                })
            })
            .collect()
    }
}

/// Project one stored launch row onto the client wire shape. The tokens are
/// shown but never parsed by a client.
pub(crate) fn unresolved_launch(
    launch: marduk_storage::private_views::UnresolvedLaunch,
) -> UnresolvedLaunch {
    UnresolvedLaunch {
        launch_id: decimal(launch.id),
        launch: launch.launch,
        cleanup: launch.cleanup,
    }
}

/// The same rename-domain comparison the effect adapter applies to its stage
/// and target parents: matching filesystem magic and id, plus the Btrfs tree
/// when present. Windows compares the volume serial. The mount view is a
/// session property and is not part of the comparison.
fn same_rename_domain(app: &RootIdentity, installation: &RootIdentity) -> bool {
    match (app.evidence(), installation.evidence()) {
        (
            NativeIdentity::Linux {
                fs_magic: app_magic,
                fs_id: app_id,
                tree_id: app_tree,
                ..
            },
            NativeIdentity::Linux {
                fs_magic: installation_magic,
                fs_id: installation_id,
                tree_id: installation_tree,
                ..
            },
        ) => {
            app_magic == installation_magic
                && app_id == installation_id
                && app_tree == installation_tree
        }
        (
            NativeIdentity::Windows {
                volume_serial: app_volume,
                ..
            },
            NativeIdentity::Windows {
                volume_serial: installation_volume,
                ..
            },
        ) => app_volume == installation_volume,
        _ => false,
    }
}

/// The typed refusal for a marker owned by another catalog root. The message
/// names the owner so a client can say "deployed by another configuration"
/// instead of showing a bare Busy.
fn foreign_deployment(owner: &Path) -> WireError {
    WireError::with_message(
        Code::ActiveDeployment,
        format!(
            "this installation is deployed by another configuration: {}",
            owner.display()
        ),
    )
}

fn deployment_info(owner: &Path) -> DeploymentInfo {
    DeploymentInfo {
        owner: owner.display().to_string(),
    }
}

fn marker_owner(owner: DeploymentOwner) -> Option<DeploymentInfo> {
    match owner {
        DeploymentOwner::Vacant => None,
        DeploymentOwner::Owned(owner) | DeploymentOwner::Foreign(owner) => {
            Some(deployment_info(&owner))
        }
    }
}
