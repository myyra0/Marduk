//! Deployment preview, apply, restore and recovery handlers.

use std::path::Path;
use std::sync::Arc;
#[cfg(target_os = "linux")]
use std::{collections::BTreeSet, path::PathBuf, sync::Mutex};

use marduk_core::deployment::{
    DeployError, DeploymentMode, DeploymentSettings, IntentPayload, OperationId, OperationKind,
    OperationStatus, Phase, PlanId, PreState, StepEvent,
};
use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::recovery::{CopyEffects, Journal};
use marduk_core::resolve::{ResolvedFiles, ReviewedRoute, RouteReason};
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_core::targets::{RootRole, TargetFile};
#[cfg(target_os = "linux")]
use marduk_core::{deployment::DeploymentPlan, targets::RelativePath};
use marduk_games::{GameDefinition, GameTarget};
use marduk_platform::{DeploymentOwner, InstallationBinding};
use marduk_storage::native_effects::{NativeEffects, inspect_installation_target};
use marduk_storage::operation_journal::SelectedInstallation;

use super::installations::{active_deployment_refusal, operation, retained_receipts, snapshot_dto};
use super::settings::full_settings_unsupported;
use super::{
    Availability, AvailabilitySet, CaptureView, Code, DeploymentInfo, Installation, ModeMatrix,
    Operation, Preview, PreviewFile, PreviewSetting, Progress, ProgressFeed, RestoreResult, Role,
    Target, UnresolvedLaunch, WireError, Workspace, WorkspaceStatus, decimal, deploy_error, game,
    hex, host_modes, host_platform, import_error, label, physical_unsupported, root_error,
    unsupported_effect,
};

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
                RootRole::Data => RouteReason::ModFile,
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

#[cfg(target_os = "linux")]
struct PreviewParents {
    app: PathBuf,
    plan: PlanId,
    data: RootIdentity,
    referenced: BTreeSet<String>,
    created: Vec<(RelativePath, RootIdentity)>,
}

// Once a live reference is lost, later previews cannot make cleanup safe again.
#[cfg(target_os = "linux")]
static PREVIEW_PARENTS: Mutex<Option<Vec<PreviewParents>>> = Mutex::new(Some(Vec::new()));

#[cfg(target_os = "linux")]
fn remember_preview_parents(
    registry: &mut Option<Vec<PreviewParents>>,
    app: &Path,
    plan: &DeploymentPlan,
    created: Option<Vec<(RelativePath, RootIdentity)>>,
) {
    const MAX_PREVIEWS: usize = 32;
    const MAX_PARENTS: usize = 4096;
    const MAX_PATH_BYTES: usize = 1024 * 1024;

    let Some(records) = registry.as_mut() else {
        return;
    };
    let Some(created) = created else {
        *registry = None;
        return;
    };
    let bytes = created
        .iter()
        .map(|(path, _)| path.as_str().len())
        .fold(0, usize::saturating_add);
    let Some(mut budget) = MAX_PATH_BYTES
        .checked_sub(bytes)
        .filter(|_| created.len() <= MAX_PARENTS)
    else {
        *registry = None;
        return;
    };
    let mut referenced = BTreeSet::new();
    for intent in &plan.intents {
        if intent.target.target.root != RootRole::Data {
            continue;
        }
        let mut path = intent.target.target.relative.as_str();
        while let Some((parent, _)) = path.rsplit_once('/') {
            if !referenced.insert(parent.to_ascii_lowercase()) {
                break;
            }
            if referenced.len() > MAX_PARENTS || parent.len() > budget {
                *registry = None;
                return;
            }
            budget -= parent.len();
            path = parent;
        }
    }
    if referenced.is_empty() {
        return;
    }
    if records.len() == MAX_PREVIEWS {
        *registry = None;
        return;
    }
    records.push(PreviewParents {
        app: app.to_path_buf(),
        plan: plan.id,
        data: plan.data.clone(),
        referenced,
        created,
    });
}

#[cfg(target_os = "linux")]
fn forget_preview_parents(app: &Path, plan: PlanId) {
    if let Ok(mut registry) = PREVIEW_PARENTS.lock()
        && let Some(records) = registry.as_mut()
    {
        records.retain(|entry| !(entry.app == app && entry.plan == plan));
    }
}

#[cfg(target_os = "linux")]
fn cleanup_preview_parents(app: &Path, plan: PlanId, binding: &InstallationBinding) {
    let Ok(mut registry) = PREVIEW_PARENTS.lock() else {
        return;
    };
    let Some(paths) = registry.as_mut() else {
        return;
    };
    let data = binding.identities().1;
    let Some(index) = paths
        .iter()
        .position(|entry| entry.app == app && entry.plan == plan && &entry.data == data)
    else {
        return;
    };
    let mut created = paths.swap_remove(index).created;
    created.sort_by_key(|(path, _)| {
        std::cmp::Reverse(path.as_str().bytes().filter(|b| *b == b'/').count())
    });
    for (directory, identity) in created {
        let key = directory.as_str().to_ascii_lowercase();
        if !paths
            .iter()
            .any(|entry| &entry.data == data && entry.referenced.contains(&key))
        {
            let _ = binding.remove_preview_parent(&directory, &identity);
        }
    }
}

impl Workspace {
    #[cfg(target_os = "linux")]
    fn cleanup_restored_preview_parents(
        &mut self,
        _deploy: OperationId,
        _binding: &InstallationBinding,
    ) {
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
        // Client deploy/restore is available only where the recorded pair still
        // reopens, both roots sit on a volume the record proves, and the app and
        // game roots share a rename domain. The locator's volume class alone is
        // not evidence. No bound installation has no proven pair.
        let mut effects = Availability {
            available: false,
            blocker: Some(unsupported_effect()),
        };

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
                restore: effects,
            },
            modes: host_modes(),
            pending,
            active_generation_id,
            unresolved_launches,
            deployment,
            reconciliation: self.reconciliation.clone(),
        })
    }

    pub(crate) fn deploy_preview(
        &mut self,
        revision: ProfileRevision,
        mode: DeploymentMode,
        settings: &'static str,
    ) -> Result<Preview, WireError> {
        let selected = self.selected_pair()?;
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
        let game = game(&selected.game_key)?;
        let settings_paths = if requested == DeploymentSettings::Full {
            Some(self.selected_settings_paths(&selected, game)?)
        } else {
            None
        };
        let mut port = self.native_effects(&selected, None, mode, settings_paths)?;
        let profile = self.current_profile()?;
        let (named, inputs, resolved) = self.resolve_profile_files(profile)?;
        if named.snapshot.revision != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let (targets, routes) = library_routes(&resolved);
        marduk_core::deployment::deploy_preview(&targets, &routes, |target| {
            inspect_installation_target(binding, target)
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
        // Keep cleanup from running between native resolution and registration.
        #[cfg(target_os = "linux")]
        let mut tracking = PREVIEW_PARENTS.lock().ok();
        #[cfg(target_os = "linux")]
        if tracking.as_deref().is_some_and(Option::is_some) {
            port.record_preview_parents();
        }
        let plan = marduk_core::deployment::preview_deployment_with_resolution(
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
        )
        .map_err(deploy_error)?;
        #[cfg(target_os = "linux")]
        if let Some(ref mut registry) = tracking {
            remember_preview_parents(registry, &self.app_data, &plan, port.take_preview_parents());
        }
        #[cfg(target_os = "linux")]
        drop(tracking);
        let files = plan
            .intents
            .iter()
            .filter(|intent| !intent.target.target.root.is_settings())
            .map(|intent| {
                let source = intent
                    .source()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let entry = resolved
                    .entries
                    .iter()
                    .find(|entry| {
                        entry.target.root == intent.target.target.root
                            && entry.target.relative == intent.target.target.relative
                    })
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
        for intent in &plan.intents {
            let role = Role::of(intent.target.target.root)?;
            let IntentPayload::Settings(payload) = &intent.payload else {
                continue;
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
            plugins,
            ini,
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
            #[cfg(target_os = "linux")]
            forget_preview_parents(&self.app_data, plan);
            if let Some(event) = StepEvent::terminal(&status) {
                feed.emit(event);
            }
            return self.recorded_operation(status);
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
            cleanup_preview_parents(&self.app_data, plan, &binding);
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
        let game = game(&selected.game_key)?;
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
            Some(paths)
        } else {
            None
        };
        let mut port = self.native_effects(selected, None, stored.mode, settings_paths)?;
        // Validate the reviewed revision, inventory, targets and sources before
        // publishing an owned marker: a refused plan must not leave one behind.
        marduk_core::deployment::preflight_deployment(&mut self.journal, &mut port, plan)
            .map_err(deploy_error)?;
        if let DeploymentOwner::Foreign(owner) = binding
            .claim_deployment(self.catalog.id(), &self.app_data)
            .map_err(deploy_error)?
        {
            return Err(foreign_deployment(&owner));
        }
        let committed = marduk_core::deployment::commit_deployment_with_progress(
            &mut self.journal,
            &mut port,
            plan,
            || false,
            |event| feed.emit(event),
        );
        self.clear_marker_if_idle(binding, selected)?;
        let status = committed.map_err(deploy_error)?;
        #[cfg(target_os = "linux")]
        forget_preview_parents(&self.app_data, plan);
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
        let binding = self.reopen(&selected);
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
        let mut port =
            self.native_effects(&selected, Some(&binding), record.mode, settings_paths)?;
        match marduk_core::deployment::restore_with_progress(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
            |event| {
                if event.phase != Phase::Completed {
                    feed.emit(event);
                }
            },
        ) {
            Ok(status) => {
                if status.phase == Phase::Completed {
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
                let blocker = if ModeMatrix::for_platform(host_platform()).physical.is_none() {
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
        let game = game(&selected.game_key)?;
        marduk_platform::reopen_installation(
            &selected.locator,
            &game.layout,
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
    ) -> Result<NativeEffects, WireError> {
        let game = game(&selected.game_key)?;
        let mut port = match binding {
            Some(binding) => NativeEffects::from_binding(
                &self.app_data,
                &selected.locator,
                game.layout,
                Arc::clone(binding),
                mode,
                settings,
            ),
            None => NativeEffects::open_with_mode_and_settings(
                &self.app_data,
                &selected.locator,
                game.layout,
                mode,
                settings,
            ),
        }
        .map_err(deploy_error)?;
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
            None => self.recorded_settings_paths(selected, game(&selected.game_key)?),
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
        let binding = self.reopen(&selected)?;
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
        let mut port = self.native_effects(&selected, Some(&binding), mode, settings_paths)?;
        let recovered = marduk_core::recovery::recover_pending(
            &mut self.journal,
            &mut port,
            &selected.installation,
            &selected.data,
        );
        match recovered {
            Ok(status) => {
                // Completed recovery may have rolled the deployment back, so an
                // idle journal now means nothing is deployed and the marker is
                // this catalog's leftover.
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

    /// The launch target for this definition, including the proof override.
    pub(crate) fn launch_target(&self, definition: &GameDefinition) -> GameTarget {
        self.proof.game_target.unwrap_or(definition.target)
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

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use marduk_core::deployment::{BoundTarget, FileIntent, SettingsPayload};
    use marduk_core::root_identity::NativeIdentity;
    use marduk_core::targets::{RelativePath, TargetFile};

    fn root(id: u8) -> RootIdentity {
        RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
            fs_magic: 0,
            fs_id: [id; 16],
            tree_id: None,
            ino: u64::from(id),
            birth: (0, 0),
        })
    }

    fn intent(path: &str) -> FileIntent {
        FileIntent {
            target: BoundTarget {
                target: TargetFile {
                    root: RootRole::Data,
                    relative: RelativePath::parse(path).unwrap(),
                },
                parent: root(3),
                leaf: "leaf".to_owned(),
            },
            payload: IntentPayload::Settings(SettingsPayload {
                bytes: Vec::new(),
                sha256: [0; 32],
                len: 0,
            }),
            original: PreState::Absent,
        }
    }

    fn plan(id: u64, intents: Vec<FileIntent>) -> DeploymentPlan {
        DeploymentPlan {
            id: PlanId::try_from_u64(id).unwrap(),
            profile: ProfileId::new(1),
            revision: ProfileRevision::from_u64(7),
            inventory: None,
            installation: root(1),
            data: root(2),
            mode: DeploymentMode::Copy,
            settings: DeploymentSettings::AssetsOnly,
            settings_roots: None,
            settings_seal: None,
            intents,
        }
    }

    fn remember(registry: &mut Option<Vec<PreviewParents>>, plan: &DeploymentPlan) -> bool {
        remember_preview_parents(registry, Path::new("/app"), plan, Some(Vec::new()));
        registry.is_some()
    }

    /// Every cleanup budget is all-or-nothing: once a preview cannot be
    /// remembered safely, the whole registry is dropped and no later preview
    /// re-admits cleanup for an already-lost reference.
    #[test]
    fn exceeded_cleanup_budgets_drop_eligibility_permanently() {
        let small = plan(1, vec![intent("textures/a.dds")]);

        // Preview count: 32 fit, the 33rd drops every record.
        let mut registry = Some(Vec::new());
        for id in 1..=32 {
            assert!(remember(
                &mut registry,
                &plan(id, vec![intent("textures/a.dds")])
            ));
        }
        assert_eq!(registry.as_ref().unwrap().len(), 32);
        assert!(!remember(
            &mut registry,
            &plan(33, vec![intent("textures/a.dds")])
        ));
        assert!(!remember(&mut registry, &small));

        // Parent count: one more than the budget drops it.
        let mut registry = Some(Vec::new());
        let many = (0..=4096)
            .map(|index| intent(&format!("p{index}/f.dds")))
            .collect();
        assert!(!remember(&mut registry, &plan(1, many)));
        assert!(!remember(&mut registry, &small));

        // Created path bytes beyond the budget drop it.
        let mut registry = Some(Vec::new());
        let huge = RelativePath::parse(&"a".repeat(1024 * 1024 + 1)).unwrap();
        remember_preview_parents(
            &mut registry,
            Path::new("/app"),
            &plan(1, vec![intent("textures/a.dds")]),
            Some(vec![(huge, root(4))]),
        );
        assert!(registry.is_none());
        assert!(!remember(&mut registry, &small));

        // Referenced parent bytes: exhausting the budget on one parent leaves no
        // room for the next distinct parent.
        let mut registry = Some(Vec::new());
        let long = "a".repeat(1024 * 1024);
        let intents = vec![intent(&format!("{long}/f.dds")), intent("b/g.dds")];
        assert!(!remember(&mut registry, &plan(1, intents)));
        assert!(!remember(&mut registry, &small));
    }
}
