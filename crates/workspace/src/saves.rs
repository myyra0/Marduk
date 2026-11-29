//! Local save inventory and checked Copy/Move/Remove.
//!
//! Inventory is read-only: a missing root is reported, never created. A change
//! is reviewed against exact location and entry evidence and applied only after
//! the source and destination still match that review. Copy and Move publish a
//! verified target before any source cleanup; source removal is separate durable
//! journal state, so a crash between the two keeps the complete target and a
//! recoverable cleanup. Remove moves the entry to journal-owned staging before
//! deleting it, so a failure before the staged rename leaves the source intact.
//!
//! Discovery lives in [`marduk_games::saves`]; this module binds it to one
//! installation and profile and owns the effect plan.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use marduk_games::StoreKind;
use marduk_games::saves as inventory;
use marduk_games::saves::{
    SaveEntry, SaveEntryError, SaveLocation, SaveLocationAvailability, SaveLocationKind,
    SaveLocationRequest, SaveProfileRef,
};
use marduk_platform::effects;
use marduk_storage::operation_journal::{
    SaveChangeKind as JournalChangeKind, SaveError, SaveOutcome, SaveOutcomeReason,
    SaveOutcomeStatus, SavePlanStep, validate_save_plan,
};

use super::{
    Code, SaveAvailabilityDto, SaveChange, SaveChangeApplied, SaveChangeApplyRequest,
    SaveChangeKind, SaveChangeOutcome, SaveChangePreview, SaveChangePreviewRequest,
    SaveCleanupReason, SaveCleanupStatus, SaveEntriesRequest, SaveEntriesView, SaveLocationDto,
    SaveLocationKindDto, SaveLocationsView, SaveScope, SaveStore, WireError, Workspace, game, hex,
    import_error, parse_id, selected_steam,
};

/// In-memory review. A preview writes no journal row; an unknown plan is stale.
pub(crate) struct SavePlan {
    id: u64,
    installation: u64,
    profile: u64,
    changes: Vec<SaveChange>,
    steps: Vec<SavePlanStep>,
    batch: Option<i64>,
}

struct ScopeState {
    installation: u64,
    profile: u64,
    locations: Vec<SaveLocation>,
}

impl Workspace {
    /// Discover the reviewed save roots visible to this installation/profile.
    pub(crate) fn save_locations(
        &mut self,
        scope: SaveScope,
    ) -> Result<SaveLocationsView, WireError> {
        self.ensure_save_recovery()?;
        let state = self.resolve_save_scope(&scope)?;
        let locations = state
            .locations
            .into_iter()
            .map(location_dto)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SaveLocationsView { locations })
    }

    /// List the bounded save entries under one reviewed location.
    pub(crate) fn save_entries(
        &mut self,
        args: SaveEntriesRequest,
    ) -> Result<SaveEntriesView, WireError> {
        self.ensure_save_recovery()?;
        let state = self.resolve_save_scope(&args.scope)?;
        let location = state
            .locations
            .into_iter()
            .find(|location| location.id.as_str() == args.location)
            .ok_or_else(|| WireError::new(Code::InvalidPath))?;
        let entries = inventory::save_entries(&location).map_err(entry_error)?;
        Ok(SaveEntriesView {
            location: args.location,
            availability: availability_dto(location.availability),
            entries: entries
                .iter()
                .map(|entry| super::SaveEntryDto {
                    relative: entry.relative.clone(),
                    revision: revision_token(entry),
                })
                .collect(),
        })
    }

    /// Review local Copy/Move/Remove against exact source and destination
    /// evidence. A preview writes nothing.
    pub(crate) fn save_change_preview(
        &mut self,
        args: SaveChangePreviewRequest,
    ) -> Result<SaveChangePreview, WireError> {
        self.ensure_save_recovery()?;
        if args.changes.is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let state = self.resolve_save_scope(&args.scope)?;
        let mut steps = Vec::with_capacity(args.changes.len());
        for change in &args.changes {
            steps.push(self.review_save_change(&state, change)?);
        }
        let id = self.plans.next_id();
        let profile_id = state.profile;
        self.save_plan = Some(SavePlan {
            id,
            installation: state.installation,
            profile: profile_id,
            changes: args.changes,
            steps,
            batch: None,
        });
        Ok(SaveChangePreview {
            installation_id: state.installation.to_string(),
            profile_id: profile_id.to_string(),
            plan_id: id.to_string(),
            changes: self
                .save_plan
                .as_ref()
                .expect("the review was just stored")
                .changes
                .clone(),
        })
    }

    /// Apply one reviewed save change. Only entries in that review are touched.
    pub(crate) fn save_change_apply(
        &mut self,
        args: SaveChangeApplyRequest,
    ) -> Result<SaveChangeApplied, WireError> {
        self.ensure_save_recovery()?;
        let installation = parse_id(&args.installation_id)?;
        let plan_id = parse_id(&args.plan_id)?;
        let Some(mut plan) = self.save_plan.take() else {
            return Err(WireError::new(Code::StalePlan));
        };
        if plan.id != plan_id || plan.installation != installation {
            self.save_plan = Some(plan);
            return Err(WireError::new(Code::StalePlan));
        }
        if plan.batch.is_none() {
            validate_save_plan(&plan.steps).map_err(save_error)?;
            match self
                .journal
                .create_save_batch(plan.installation, plan.profile, &plan.steps)
            {
                Ok(batch) => plan.batch = Some(batch),
                Err(error) => {
                    self.save_plan = Some(plan);
                    return Err(save_error(error));
                }
            }
        }
        let batch = plan.batch.expect("a reviewed plan now owns a batch");
        let fail = self.proof.save_source_removal_failure.take();
        let result = self
            .journal
            .apply_save_batch(batch, &plan.steps, fail)
            .map_err(save_error);
        let (outcomes, complete) = match result {
            Ok(value) => value,
            Err(error) => {
                self.save_plan = Some(plan);
                return Err(error);
            }
        };
        let entries = plan
            .changes
            .iter()
            .zip(outcomes)
            .map(|(change, outcome)| outcome_dto(change, outcome))
            .collect();
        let applied = SaveChangeApplied {
            installation_id: args.installation_id,
            profile_id: plan.profile.to_string(),
            entries,
        };
        if !complete {
            self.save_plan = Some(plan);
        }
        Ok(applied)
    }

    fn ensure_save_recovery(&self) -> Result<(), WireError> {
        match &self.save_recovery_error {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    fn resolve_save_scope(&mut self, scope: &SaveScope) -> Result<ScopeState, WireError> {
        let installation = parse_id(&scope.installation_id)?;
        let profile = parse_id(&scope.profile_id)?;
        let owner = self
            .catalog
            .profile_installation_id(profile)
            .map_err(import_error)?;
        if owner != installation {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let selected = self.installation(installation)?;
        let definition = game(&selected.game_key)?;
        crate::optional_actions::saves(definition.saves())?;
        let profile_root = self
            .catalog
            .profile_path_for(profile)
            .map_err(import_error)?;
        let mut native = scope.native_documents.as_deref().map(PathBuf::from);
        let mut prefix = scope.prefix_documents.as_deref().map(PathBuf::from);
        if native.is_none() || prefix.is_none() {
            let (derived_native, derived_prefix) =
                match self.proof.save_document_roots.get(&installation) {
                    Some((native, prefix)) => (native.clone(), prefix.clone()),
                    None => {
                        let steam = selected_steam(&selected);
                        marduk_platform::steam::save_document_roots(
                            steam.map(|(steamapps, _)| steamapps),
                            steam.map_or(0, |(_, app_id)| app_id),
                            definition.installation_target() == marduk_games::GameTarget::Windows,
                        )
                    }
                };
            native = native.or(derived_native);
            prefix = prefix.or(derived_prefix);
        }
        let manual = scope.manual.as_deref().map(PathBuf::from);
        let profile_ref = SaveProfileRef {
            id: &scope.profile_id,
            root: &profile_root,
        };
        let locations = inventory::save_locations(&SaveLocationRequest {
            game_key: &selected.game_key,
            store: store_kind(scope.store),
            native_documents: native.as_deref(),
            prefix_documents: prefix.as_deref(),
            profile: Some(profile_ref),
            manual: manual.as_deref(),
        });
        Ok(ScopeState {
            installation,
            profile,
            locations,
        })
    }

    fn review_save_change(
        &mut self,
        state: &ScopeState,
        change: &SaveChange,
    ) -> Result<SavePlanStep, WireError> {
        let source = state
            .locations
            .iter()
            .find(|location| location.id.as_str() == change.source.location)
            .ok_or_else(|| WireError::new(Code::InvalidPath))?;
        if source.availability != SaveLocationAvailability::Available {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let entries = inventory::save_entries(source).map_err(entry_error)?;
        let entry = entries
            .iter()
            .find(|entry| entry.relative == change.source.relative)
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if revision_token(entry) != change.source.revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let source_path = source.path.join(&entry.relative);
        let source_fingerprint =
            effects::fingerprint_path(&source_path).map_err(|_| WireError::new(Code::StalePlan))?;
        let source_parent_identity = effects::directory_identity(&source.path)
            .map_err(|_| WireError::new(Code::TargetUnavailable))?;

        let kind = match change.kind {
            SaveChangeKind::Copy => JournalChangeKind::Copy,
            SaveChangeKind::Move => JournalChangeKind::Move,
            SaveChangeKind::Remove => JournalChangeKind::Remove,
        };

        let (destination_directory, destination_parent_identity, destination_leaf) =
            match change.kind {
                SaveChangeKind::Remove => {
                    if change.destination.is_some() {
                        return Err(WireError::new(Code::InvalidRequest));
                    }
                    (None, None, None)
                }
                SaveChangeKind::Copy | SaveChangeKind::Move => {
                    let destination_id = change
                        .destination
                        .as_deref()
                        .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                    let destination = state
                        .locations
                        .iter()
                        .find(|location| location.id.as_str() == destination_id)
                        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
                    if destination.availability != SaveLocationAvailability::Available {
                        return Err(WireError::new(Code::TargetUnavailable));
                    }
                    self.require_distinct_destination(state, source, destination)?;
                    let target = destination.path.join(&entry.relative);
                    match fs::symlink_metadata(&target) {
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(_) => return Err(WireError::new(Code::Io)),
                        Ok(_) => return Err(WireError::new(Code::TargetCollision)),
                    }
                    let identity = effects::directory_identity(&destination.path)
                        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
                    (
                        Some(destination.path.clone()),
                        Some(identity),
                        Some(entry.relative.clone()),
                    )
                }
            };

        Ok(SavePlanStep {
            kind,
            source_directory: source.path.clone(),
            source_parent_identity,
            source_leaf: entry.relative.clone(),
            source_identity: marduk_core::root_identity::RootIdentity::from_adapter_evidence(
                source_fingerprint.identity,
            ),
            source_sha256: source_fingerprint.sha256,
            destination_directory,
            destination_parent_identity,
            destination_leaf,
        })
    }

    /// A destination that is the source folder, or another profile's state, is
    /// an alias rather than an independent save location.
    fn require_distinct_destination(
        &mut self,
        state: &ScopeState,
        source: &SaveLocation,
        destination: &SaveLocation,
    ) -> Result<(), WireError> {
        let source_real =
            fs::canonicalize(&source.path).map_err(|_| WireError::new(Code::TargetUnavailable))?;
        let destination_real = fs::canonicalize(&destination.path)
            .map_err(|_| WireError::new(Code::TargetUnavailable))?;
        if source_real == destination_real {
            return Err(WireError::new(Code::InvalidPath));
        }
        let headers = self
            .catalog
            .profile_headers(state.installation)
            .map_err(import_error)?;
        for header in headers {
            if header.id == state.profile {
                continue;
            }
            let root = self
                .catalog
                .profile_path_for(header.id)
                .map_err(import_error)?;
            let Ok(root) = fs::canonicalize(root) else {
                continue;
            };
            if destination_real == root || destination_real.starts_with(&root) {
                return Err(WireError::new(Code::InvalidPath));
            }
        }
        Ok(())
    }
}

fn location_dto(location: SaveLocation) -> Result<SaveLocationDto, WireError> {
    let revision = effects::directory_identity(&location.path)
        .map(|identity| hex(&marduk_storage::operation_journal::encode_root(&identity)))
        .unwrap_or_default();
    Ok(SaveLocationDto {
        id: location.id.as_str().to_owned(),
        kind: match location.kind {
            SaveLocationKind::Native => SaveLocationKindDto::Native,
            SaveLocationKind::Prefix => SaveLocationKindDto::Prefix,
            SaveLocationKind::Manual => SaveLocationKindDto::Manual,
            SaveLocationKind::Profile => SaveLocationKindDto::Profile,
        },
        path: path_text(&location.path)?,
        availability: availability_dto(location.availability),
        revision,
    })
}

fn path_text(path: &Path) -> Result<String, WireError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| WireError::new(Code::InvalidPath))
}

fn availability_dto(availability: SaveLocationAvailability) -> SaveAvailabilityDto {
    match availability {
        SaveLocationAvailability::Available => SaveAvailabilityDto::Available,
        SaveLocationAvailability::Missing => SaveAvailabilityDto::Missing,
        SaveLocationAvailability::Unavailable => SaveAvailabilityDto::Unavailable,
    }
}

fn store_kind(store: SaveStore) -> StoreKind {
    match store {
        SaveStore::Steam => StoreKind::Steam,
        SaveStore::Gog => StoreKind::Gog,
        SaveStore::Epic => StoreKind::Epic,
        SaveStore::Xbox => StoreKind::Xbox,
        SaveStore::Manual => StoreKind::Manual,
    }
}

fn revision_token(entry: &SaveEntry) -> String {
    let modified = entry
        .revision
        .modified
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}:{}:{modified}", entry.relative, entry.revision.bytes)
}

fn entry_error(error: SaveEntryError) -> WireError {
    match error {
        SaveEntryError::Unavailable => WireError::new(Code::TargetUnavailable),
        SaveEntryError::Bounded => WireError::new(Code::LimitExceeded),
        SaveEntryError::Io => WireError::new(Code::Io),
    }
}

pub(crate) fn save_error(error: SaveError) -> WireError {
    let code = match error {
        SaveError::TargetCollision => Code::TargetCollision,
        SaveError::InvalidPath => Code::InvalidPath,
        SaveError::StalePlan => Code::StalePlan,
        SaveError::Io => Code::Io,
        SaveError::Storage => Code::Storage,
    };
    WireError::new(code)
}

fn outcome_dto(change: &SaveChange, outcome: SaveOutcome) -> SaveChangeOutcome {
    let (status, reason) = match outcome.status {
        SaveOutcomeStatus::Applied => (SaveCleanupStatus::Applied, None),
        SaveOutcomeStatus::CleanupPending => (
            SaveCleanupStatus::CleanupPending,
            Some(match outcome.reason {
                Some(SaveOutcomeReason::SourceChanged) => SaveCleanupReason::SourceChanged,
                Some(SaveOutcomeReason::CleanupFailed) => SaveCleanupReason::CleanupFailed,
                Some(SaveOutcomeReason::TargetUnavailable) => SaveCleanupReason::TargetUnavailable,
                None => SaveCleanupReason::CleanupFailed,
            }),
        ),
    };
    SaveChangeOutcome {
        kind: change.kind,
        source: change.source.clone(),
        destination: change.destination.clone(),
        status,
        reason,
    }
}
