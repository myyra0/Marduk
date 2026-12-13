//! Profile listing, selection and editable documents.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::profile_groups::{
    GroupError, GroupMemberKey, GroupRow, GroupSource, GroupSpec, compose_group,
};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::operation_journal::SelectedInstallation;
use marduk_storage::profile_groups::{
    GroupMemberKeyRecord, GroupSettingsFiles, GroupSettingsStatus, MoveMethod, PendingTransfer,
    ProfileTransferKind as StorageTransferKind, ProfileTransferPlan, ProfileTransferRequest,
    TransferApply,
};

use super::installations::snapshot_dto;
use super::settings::{
    GroupAdoptionDecision, GroupSettingsChange, GroupSettingsPreview, ReviewedGroupSettings,
};
use super::{
    Code, EditArgs, GroupApplyRequest, GroupChange, GroupCounts, GroupEffectiveRow,
    GroupFileWinner, GroupPreview, GroupPreviewRequest, GroupPublished, GroupRowOwner,
    GroupRowStatus, GroupSpecView, HeaderPatchArgs, OrderArgs, PendingProfileTransfer,
    ProfileHeader, ProfileRow, ProfileRowKind, ProfileTransferApplyAction,
    ProfileTransferApplyRequest, ProfileTransferKind, ProfileTransferOutcome,
    ProfileTransferPreview, ProfileTransferPreviewRequest, ProfileTransferScope, ProfileView,
    RemovedProfile, Role, Snapshot, WireError, Workspace, decimal, deploy_error, edit_error,
    import_error, ini_files, io_error, parse_id, parse_revision, root_error, selected_steam,
};

/// In-memory review plans. A preview writes nothing, so its plan lives exactly
/// as long as this client session; an unknown plan is a stale review.
/// A session nonce keeps an ID from a previous workspace open from ever naming
/// a plan of this session.
pub(crate) struct ProfilePlans {
    nonce: u64,
    next: u64,
    groups: BTreeMap<u64, GroupPlan>,
    group_settings: Option<(u64, GroupSettingsPlan)>,
    transfers: BTreeMap<u64, TransferPlan>,
}

struct GroupPlan {
    installation: u64,
    spec: GroupSpecView,
    revisions: BTreeMap<u64, ProfileRevision>,
    /// Reviewed active row paths, keyed by owning profile and mod identity.
    inventory: BTreeMap<(u64, u64), Vec<String>>,
    /// Mods reviewed as missing; they must not become available before Apply.
    missing: BTreeSet<(u64, u64)>,
    kind: GroupPlanKind,
}

enum GroupPlanKind {
    Create { name: String, members: Vec<u64> },
    Edit { group: u64, expected_at: String },
}

struct GroupSettingsPlan {
    group: u64,
    group_at: String,
    files_at: String,
    members: Vec<(ProfileId, ProfileRevision)>,
    change: ReviewedGroupSettings,
}

#[derive(Clone)]
struct TransferPlan {
    installation: u64,
    scope: ProfileTransferScope,
    plan: ProfileTransferPlan,
}

impl ProfilePlans {
    pub(crate) fn new() -> Self {
        static SESSION: AtomicU64 = AtomicU64::new(0);
        let session = SESSION.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos() as u64)
            .unwrap_or(0);
        let mut nonce = nanos
            ^ (u64::from(std::process::id()) << 32)
            ^ session.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        nonce &= i64::MAX as u64;
        Self {
            nonce: nonce.max(1),
            next: 0,
            groups: BTreeMap::new(),
            group_settings: None,
            transfers: BTreeMap::new(),
        }
    }

    pub(crate) fn next_id(&mut self) -> u64 {
        self.next += 1;
        let id = self.nonce.wrapping_add(self.next) & i64::MAX as u64;
        id.max(1)
    }

    fn insert_group(&mut self, plan: GroupPlan) -> String {
        // One review is current: an older plan can never be applied after a
        // newer review of the same kind.
        self.groups.clear();
        let id = self.next_id();
        self.groups.insert(id, plan);
        decimal(id)
    }

    fn insert_transfer(&mut self, plan: TransferPlan) -> String {
        self.transfers.clear();
        let id = self.next_id();
        self.transfers.insert(id, plan);
        decimal(id)
    }
}

impl Workspace {
    /// The selected profile of the selected installation.
    pub(crate) fn current_profile(&mut self) -> Result<ProfileId, WireError> {
        let selected = self.selected_pair()?;
        let profile = self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        Ok(ProfileId::new(profile))
    }

    pub(crate) fn list_profiles(
        &mut self,
        installation: u64,
    ) -> Result<Vec<ProfileHeader>, WireError> {
        let headers = self
            .catalog
            .profile_headers(installation)
            .map_err(import_error)?;
        let mut profiles: Vec<ProfileHeader> =
            headers.into_iter().map(profile_header_dto).collect();
        for header in &mut profiles {
            self.mark_group(&mut header.kind, &header.id)?;
        }
        Ok(profiles)
    }

    pub(crate) fn profile_result(&mut self, profile: u64) -> Result<ProfileView, WireError> {
        let view = self.catalog.profile_view(profile).map_err(import_error)?;
        let mut view = profile_view_dto(view);
        self.mark_group(&mut view.profile.kind, &view.profile.id)?;
        Ok(view)
    }

    pub(crate) fn select_profile(
        &mut self,
        installation: u64,
        profile: u64,
    ) -> Result<ProfileView, WireError> {
        let previous = self
            .catalog
            .selected_profile(installation)
            .map_err(import_error)?;
        let view = self
            .catalog
            .select_profile(installation, profile)
            .map_err(import_error)?;
        if previous != Some(profile) {
            self.content_plan = None;
        }
        let mut view = profile_view_dto(view);
        self.mark_group(&mut view.profile.kind, &view.profile.id)?;
        Ok(view)
    }

    fn mark_group(
        &mut self,
        kind: &mut Option<super::ProfileKind>,
        profile: &str,
    ) -> Result<(), WireError> {
        let id = parse_id(profile)?;
        if self.is_group(id)? {
            *kind = Some(super::ProfileKind::Group);
        }
        Ok(())
    }

    /// Only `InvalidRequest` (no readable `group.toml`) means "not a group".
    /// A stat failure may read as absent; schema/document failures propagate.
    fn is_group(&mut self, profile: u64) -> Result<bool, WireError> {
        match self.catalog.group_view(profile) {
            Ok(_) => Ok(true),
            Err(marduk_core::import::ImportError::InvalidRequest) => Ok(false),
            Err(error) => Err(import_error(error)),
        }
    }

    /// A group owns no editable rows until its composition is consumed; Deploy
    /// and Play refuse it rather than deploying or launching a member selection.
    pub(crate) fn ensure_selected_profile_not_group(&mut self) -> Result<(), WireError> {
        let selected = self.selected_pair()?;
        if let Some(profile) = self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
        {
            if self.is_group(profile)? {
                return Err(WireError::new(Code::MissingPrerequisite));
            }
        }
        Ok(())
    }

    pub(crate) fn create_profile(
        &mut self,
        installation: u64,
        name: &str,
    ) -> Result<ProfileView, WireError> {
        let selected = self.installation(installation)?;
        let inis = self.profile_seed(&selected)?;
        let view = self
            .catalog
            .create_profile(installation, name, &inis)
            .map_err(import_error)?;
        let mut view = profile_view_dto(view);
        self.mark_group(&mut view.profile.kind, &view.profile.id)?;
        Ok(view)
    }

    pub(crate) fn copy_profile(
        &mut self,
        profile: u64,
        name: &str,
    ) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .copy_profile(profile, name)
            .map_err(import_error)?;
        let mut view = profile_view_dto(view);
        self.mark_group(&mut view.profile.kind, &view.profile.id)?;
        Ok(view)
    }

    pub(crate) fn edit_profile(
        &mut self,
        profile: u64,
        at: &str,
        patch: HeaderPatchArgs,
    ) -> Result<ProfileHeader, WireError> {
        let header = self
            .catalog
            .edit_profile(
                profile,
                at,
                marduk_storage::library::HeaderPatch {
                    name: patch.name,
                    hidden: patch.hidden,
                    locked: patch.locked,
                },
            )
            .map_err(edit_error)?;
        let mut header = profile_header_dto(header);
        self.mark_group(&mut header.kind, &header.id)?;
        Ok(header)
    }

    pub(crate) fn remove_profile(
        &mut self,
        profile: u64,
        at: &str,
    ) -> Result<RemovedProfile, WireError> {
        let (removed, selected) = self
            .catalog
            .remove_profile(profile, at)
            .map_err(edit_error)?;
        Ok(RemovedProfile {
            removed_profile_id: decimal(removed),
            selected_profile_id: decimal(selected),
        })
    }

    pub(crate) fn edit_modlist(
        &mut self,
        profile: u64,
        at: &str,
        edit: EditArgs,
    ) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .edit_modlist(profile, at, edit.into_edit()?)
            .map_err(edit_error)?;
        let mut view = profile_view_dto(view);
        self.mark_group(&mut view.profile.kind, &view.profile.id)?;
        Ok(view)
    }

    pub(crate) fn group_preview(
        &mut self,
        args: GroupPreviewRequest,
    ) -> Result<GroupPreview, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let (group, spec, kind) = match args.change {
            GroupChange::Create { name, members } => {
                let members = parse_ids(&members)?;
                let spec = GroupSpecView {
                    members: members.iter().map(|member| decimal(*member)).collect(),
                    exclusions: Vec::new(),
                };
                (0, spec, GroupPlanKind::Create { name, members })
            }
            GroupChange::Edit { profile_id, spec } => {
                let group = parse_id(&profile_id)?;
                let record = self.catalog.group_view(group).map_err(import_error)?;
                if record.header.installation_id != installation {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let spec = match spec {
                    Some(spec) => spec,
                    None => GroupSpecView {
                        members: record
                            .members
                            .iter()
                            .map(|member| decimal(*member))
                            .collect(),
                        exclusions: record
                            .exclusions
                            .iter()
                            .map(|key| GroupRowOwner {
                                profile_id: decimal(key.profile_id),
                                member_id: decimal(key.member_id),
                            })
                            .collect(),
                    },
                };
                (
                    group,
                    spec,
                    GroupPlanKind::Edit {
                        group,
                        expected_at: record.group_at,
                    },
                )
            }
        };
        let (core_spec, exclusions) = core_group_spec(group, &spec)?;
        if core_spec.members.is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let (sources, names) = self.group_sources(installation, &core_spec.members)?;
        let revisions = sources
            .iter()
            .map(|source| (source.profile.get(), source.revision))
            .collect();
        let view = compose_group(&core_spec, &sources).map_err(group_error)?;
        let mut row_identities = BTreeSet::new();
        for source in &sources {
            for row in &source.rows {
                row_identities.insert((source.profile.get(), row.member.get()));
            }
        }
        let excluded_rows = exclusions
            .iter()
            .filter(|key| row_identities.contains(&(key.profile.get(), key.member.get())))
            .map(|key| (key.profile.get(), key.member.get()))
            .collect::<BTreeSet<_>>()
            .len();
        let rows: Vec<GroupEffectiveRow> = view
            .entries
            .iter()
            .map(|entry| GroupEffectiveRow {
                owner: group_owner(entry.owner),
                owner_name: names
                    .get(&entry.owner.profile.get())
                    .cloned()
                    .unwrap_or_default(),
                mod_id: decimal(entry.mod_id.get()),
                name: entry.name.clone(),
                status: match entry.status {
                    marduk_core::profile_groups::GroupEntryStatus::Active => GroupRowStatus::Active,
                    marduk_core::profile_groups::GroupEntryStatus::Disabled => {
                        GroupRowStatus::Disabled
                    }
                    marduk_core::profile_groups::GroupEntryStatus::Missing => {
                        GroupRowStatus::Missing
                    }
                },
            })
            .collect();
        let missing_owners = rows
            .iter()
            .filter(|row| matches!(row.status, GroupRowStatus::Missing))
            .count();
        let winners = view
            .winners
            .iter()
            .map(|winner| {
                Ok(GroupFileWinner {
                    role: Role::of(winner.target.root)?,
                    path: winner.target.relative.as_str().to_owned(),
                    owner: group_owner(winner.owner),
                })
            })
            .collect::<Result<_, WireError>>()?;
        let mut inventory = BTreeMap::new();
        let mut missing = BTreeSet::new();
        for entry in &view.entries {
            match entry.status {
                marduk_core::profile_groups::GroupEntryStatus::Active => {
                    let mut paths: Vec<String> = entry
                        .files
                        .iter()
                        .map(|file| file.relative.as_str().to_owned())
                        .collect();
                    paths.sort();
                    inventory.insert((entry.owner.profile.get(), entry.mod_id.get()), paths);
                }
                marduk_core::profile_groups::GroupEntryStatus::Missing => {
                    missing.insert((entry.owner.profile.get(), entry.mod_id.get()));
                }
                marduk_core::profile_groups::GroupEntryStatus::Disabled => {}
            }
        }
        let plan_id = self.plans.insert_group(GroupPlan {
            installation,
            spec: spec.clone(),
            revisions,
            inventory,
            missing,
            kind,
        });
        Ok(GroupPreview {
            plan_id,
            spec,
            rows,
            counts: GroupCounts {
                effective_rows: view.entries.len(),
                excluded_rows,
                missing_owners,
            },
            winners,
        })
    }

    pub(crate) fn group_apply(
        &mut self,
        args: GroupApplyRequest,
    ) -> Result<GroupPublished, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let id = parse_id(&args.plan_id)?;
        let plan = self
            .plans
            .groups
            .remove(&id)
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        if plan.installation != installation {
            return Err(WireError::new(Code::StalePlan));
        }
        for (profile, revision) in &plan.revisions {
            let current = self
                .catalog
                .profile_token(ProfileId::new(*profile))
                .map_err(|_| WireError::new(Code::StalePlan))?;
            if current != *revision {
                return Err(WireError::new(Code::StalePlan));
            }
        }
        if !plan.missing.is_empty() {
            return Err(WireError::new(Code::MissingPrerequisite));
        }
        self.revalidate_group_inventory(&plan.inventory)?;
        let record = match plan.kind {
            GroupPlanKind::Create { name, members } => {
                let selected = self.installation(installation)?;
                if matches!(
                    self.game(&selected.game_key)?.plugins(),
                    marduk_games::PluginCapability::PluginsTxt(_)
                ) {
                    let seed = self.group_loadorder_seed(&selected, &members)?;
                    self.catalog
                        .create_group_profile_seeded(installation, &name, &members, &seed)
                        .map_err(import_error)?
                } else {
                    // A content-list title has no text load order to seed.
                    self.catalog
                        .create_group_profile(installation, &name, &members)
                        .map_err(import_error)?
                }
            }
            GroupPlanKind::Edit { group, expected_at } => {
                let current = self
                    .catalog
                    .group_view(group)
                    .map_err(|_| WireError::new(Code::StalePlan))?;
                if current.group_at != expected_at {
                    return Err(WireError::new(Code::StalePlan));
                }
                let exclusions = plan
                    .spec
                    .exclusions
                    .iter()
                    .map(|key| {
                        Ok(GroupMemberKeyRecord {
                            profile_id: parse_id(&key.profile_id)?,
                            member_id: parse_id(&key.member_id)?,
                        })
                    })
                    .collect::<Result<Vec<_>, WireError>>()?;
                let members = parse_ids(&plan.spec.members)?;
                self.catalog
                    .edit_group(group, &expected_at, &members, &exclusions)
                    .map_err(edit_error)?
            }
        };
        let mut profile = profile_header_dto(record.header);
        profile.kind = Some(super::ProfileKind::Group);
        Ok(GroupPublished {
            profile,
            group_at: record.group_at,
            spec: plan.spec,
        })
    }

    /// Review group-owned changes without writing any file.
    pub fn group_settings_preview(
        &mut self,
        group: ProfileId,
        change: GroupSettingsChange,
    ) -> Result<GroupSettingsPreview, WireError> {
        let _guard = self.catalog.lock().map_err(import_error)?;
        let group = group.get();
        let record = self.catalog.group_view(group).map_err(import_error)?;
        if record.header.locked {
            return Err(WireError::new(Code::ProfileLocked));
        }
        self.require_group_settings_idle(group)?;
        let files = self
            .catalog
            .group_settings_files(group)
            .map_err(import_error)?;
        let selected = self.installation(record.header.installation_id)?;
        let game = self.game(&selected.game_key)?;
        let members = record
            .members
            .iter()
            .map(|&member| {
                let member = ProfileId::new(member);
                self.catalog
                    .profile_token(member)
                    .map(|at| (member, at))
                    .map_err(import_error)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let change =
            self.review_group_settings(&record.members, ini_files(game), &files, change)?;
        let proposed = change.proposed();
        let id = self.plans.next_id();
        self.plans.group_settings = Some((
            id,
            GroupSettingsPlan {
                group,
                group_at: record.group_at,
                files_at: files.at,
                members,
                change,
            },
        ));
        Ok(GroupSettingsPreview {
            plan_id: decimal(id),
            proposed,
        })
    }

    /// Apply one checked review. Unchosen adoptions are not applied.
    pub fn group_settings_apply(
        &mut self,
        plan_id: &str,
        decisions: &[GroupAdoptionDecision],
    ) -> Result<GroupSettingsStatus, WireError> {
        let id = parse_id(plan_id)?;
        let stale = || WireError::new(Code::StalePlan);
        if self
            .plans
            .group_settings
            .as_ref()
            .is_none_or(|(reviewed, _)| *reviewed != id)
        {
            return Err(stale());
        }
        let guard = self.catalog.lock().map_err(import_error)?;
        let (_, plan) = self.plans.group_settings.take().ok_or_else(stale)?;
        let group = plan.group;
        let current = self.catalog.group_view(group).map_err(|_| stale())?;
        let files = self
            .catalog
            .group_settings_files(group)
            .map_err(|_| stale())?;
        if current.group_at != plan.group_at || files.at != plan.files_at {
            return Err(stale());
        }
        for (member, reviewed) in plan.members {
            if self.catalog.profile_token(member).map_err(|_| stale())? != reviewed {
                return Err(stale());
            }
        }
        self.require_group_settings_idle(group)?;
        let edits = self.group_settings_edits(plan.change, files, decisions)?;
        let bindings = self
            .catalog
            .review_file_edits(group, &edits)
            .map_err(import_error)?;
        self.journal
            .apply_file_edits(
                &mut self.catalog,
                &guard,
                group,
                &edits,
                &bindings,
                |_, _, _| {},
            )
            .map_err(import_error)?;
        self.read_group_settings_status(group)
    }

    /// Read durable publication status without performing recovery.
    pub fn group_settings_status(
        &mut self,
        group: ProfileId,
    ) -> Result<GroupSettingsStatus, WireError> {
        let _guard = self.catalog.lock().map_err(import_error)?;
        self.catalog.group_view(group.get()).map_err(import_error)?;
        self.read_group_settings_status(group.get())
    }

    /// Reconcile the recorded group publication without applying a new edit.
    pub fn group_settings_recover(
        &mut self,
        group: ProfileId,
    ) -> Result<GroupSettingsStatus, WireError> {
        let guard = self.catalog.lock().map_err(import_error)?;
        self.journal
            .recover_group_file_edits(&mut self.catalog, &guard, group.get())
            .map_err(import_error)?;
        self.read_group_settings_status(group.get())
    }

    fn read_group_settings_status(&mut self, group: u64) -> Result<GroupSettingsStatus, WireError> {
        let GroupSettingsFiles { at, receipts, .. } = self
            .catalog
            .group_settings_files(group)
            .map_err(import_error)?;
        let pending = self
            .journal
            .group_file_edit_pending(group)
            .map_err(import_error)?;
        let receipts = if pending {
            self.journal
                .group_receipts_before_pending(&mut self.catalog, group)
                .map_err(import_error)?
                .unwrap_or(receipts)
        } else {
            receipts
        };
        Ok(GroupSettingsStatus {
            at,
            pending,
            receipts,
        })
    }

    fn require_group_settings_idle(&self, group: u64) -> Result<(), WireError> {
        if self
            .journal
            .group_file_edit_pending(group)
            .map_err(import_error)?
        {
            return Err(WireError::new(Code::RecoveryConflict));
        }
        Ok(())
    }

    pub(crate) fn profile_transfer_preview(
        &mut self,
        args: ProfileTransferPreviewRequest,
    ) -> Result<ProfileTransferPreview, WireError> {
        let installation = parse_id(&args.installation_id)?;
        let request = transfer_request(&args.transfer)?;
        if self
            .catalog
            .profile_installation_id(request.source_profile)
            .map_err(import_error)?
            != installation
            || self
                .catalog
                .profile_installation_id(request.target_profile)
                .map_err(import_error)?
                != installation
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let plan = self
            .catalog
            .review_profile_transfer(&request)
            .map_err(edit_error)?;
        let source = self
            .catalog
            .profile_view(plan.source_profile)
            .map_err(import_error)?;
        let target = self
            .catalog
            .profile_view(plan.target_profile)
            .map_err(import_error)?;
        let before_member_name = plan.before_member.and_then(|before| {
            target
                .rows
                .iter()
                .find(|row| row.member_id == before)
                .map(|row| row.name.clone())
        });
        let source_mod_id = decimal(plan.source_mod);
        let plan_id = self.plans.insert_transfer(TransferPlan {
            installation,
            scope: args.transfer.clone(),
            plan,
        });
        Ok(ProfileTransferPreview {
            plan_id,
            installation_id: decimal(installation),
            transfer: args.transfer,
            source_profile_name: source.header.name,
            target_profile_name: target.header.name,
            source_mod_id,
            before_member_name,
        })
    }

    pub(crate) fn profile_transfer_apply(
        &mut self,
        args: ProfileTransferApplyRequest,
    ) -> Result<ProfileTransferOutcome, WireError> {
        let installation = parse_id(&args.installation_id)?;
        match args.action {
            ProfileTransferApplyAction::Apply { plan_id, transfer } => {
                let id = parse_id(&plan_id)?;
                let reviewed = self
                    .plans
                    .transfers
                    .get(&id)
                    .cloned()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                if reviewed.installation != installation || reviewed.scope != transfer {
                    return Err(WireError::new(Code::StalePlan));
                }
                let applied = self
                    .catalog
                    .apply_profile_transfer(&reviewed.plan)
                    .map_err(transfer_error)?;
                self.plans.transfers.remove(&id);
                let outcome = transfer_outcome(applied)?;
                self.mark_transfer_outcome(outcome)
            }
            ProfileTransferApplyAction::Finish { pending } => {
                let pending = storage_pending(&pending)?;
                let target_installation = self
                    .catalog
                    .profile_installation_id(pending.target_profile)
                    .map_err(|_| WireError::new(Code::StalePlan))?;
                if target_installation != installation {
                    return Err(WireError::new(Code::StalePlan));
                }
                let target = self
                    .catalog
                    .finish_profile_transfer(&pending)
                    .map_err(transfer_error)?;
                self.mark_transfer_outcome(ProfileTransferOutcome::Complete {
                    target: profile_view_dto(target),
                })
            }
        }
    }

    fn mark_transfer_outcome(
        &mut self,
        mut outcome: ProfileTransferOutcome,
    ) -> Result<ProfileTransferOutcome, WireError> {
        if let ProfileTransferOutcome::Complete { target } = &mut outcome {
            self.mark_group(&mut target.profile.kind, &target.profile.id)?;
        }
        Ok(outcome)
    }

    /// Every durable target-committed/source-pending receipt of one installation.
    pub(crate) fn pending_transfers(
        &mut self,
        installation: u64,
    ) -> Result<Vec<PendingProfileTransfer>, WireError> {
        let records = self
            .catalog
            .pending_transfers(installation)
            .map_err(import_error)?;
        Ok(records.iter().map(pending_dto).collect())
    }

    /// Re-read only profiles that contribute a reviewed active row through
    /// storage's live inventory walker. A profile whose reviewed rows are all
    /// missing or excluded has no active inventory to compare.
    fn revalidate_group_inventory(
        &mut self,
        inventory: &BTreeMap<(u64, u64), Vec<String>>,
    ) -> Result<(), WireError> {
        let mut by_profile: BTreeMap<u64, Vec<(u64, &Vec<String>)>> = BTreeMap::new();
        for ((profile, mod_id), expected) in inventory {
            by_profile
                .entry(*profile)
                .or_default()
                .push((*mod_id, expected));
        }
        for (profile, rows) in by_profile {
            let inputs = self
                .catalog
                .deployment_inputs(ProfileId::new(profile))
                .map_err(|_| WireError::new(Code::StalePlan))?;
            for (mod_id, expected) in rows {
                let mut actual: Vec<String> = inputs
                    .manifests
                    .get(&ModId::new(mod_id))
                    .map(|files| {
                        files
                            .iter()
                            .map(|file| file.relative.as_str().to_owned())
                            .collect()
                    })
                    .unwrap_or_default();
                actual.sort();
                if actual != *expected {
                    return Err(WireError::new(Code::StalePlan));
                }
            }
        }
        Ok(())
    }

    /// Read every ordered member profile's checked rows and live folder
    /// inventory. A missing or unreadable folder stays a visible missing row.
    pub(super) fn group_sources(
        &mut self,
        installation: u64,
        members: &[ProfileId],
    ) -> Result<(Vec<GroupSource>, BTreeMap<u64, String>), WireError> {
        let mut sources = Vec::with_capacity(members.len());
        let mut names = BTreeMap::new();
        for member in members {
            if self
                .catalog
                .profile_installation_id(member.get())
                .map_err(import_error)?
                != installation
            {
                return Err(WireError::new(Code::InvalidRequest));
            }
            if self.is_group(member.get())? {
                return Err(WireError::new(Code::InvalidRequest));
            }
            let view = self
                .catalog
                .profile_view(member.get())
                .map_err(import_error)?;
            let revision = self.catalog.profile_token(*member).map_err(import_error)?;
            names.insert(member.get(), view.header.name.clone());
            let mut rows = Vec::new();
            for row in view.rows {
                if row.kind != marduk_storage::library::ProfileRowKind::Mod {
                    continue;
                }
                let Some(mod_id) = row.mod_id else {
                    continue;
                };
                let files = self.mod_files(mod_id);
                rows.push(GroupRow {
                    member: MemberId::new(row.member_id),
                    mod_id: ModId::new(mod_id),
                    name: row.name,
                    enabled: row.enabled,
                    available: files.is_some(),
                    files: files.unwrap_or_default(),
                });
            }
            sources.push(GroupSource {
                profile: *member,
                revision,
                rows,
            });
        }
        Ok((sources, names))
    }

    fn mod_files(&self, mod_id: u64) -> Option<Vec<TargetFile>> {
        let root = self.catalog.mod_path_for(mod_id).ok()?;
        let mut files = Vec::new();
        collect_files(&root, &mut Vec::new(), &mut files).ok()?;
        Some(files)
    }

    /// The INIs a new profile starts from: the installation's staged baseline,
    /// captured once from a verified unowned binding.
    ///
    /// Capture runs under the root then library gate, stages a complete
    /// temporary directory and publishes it no-replace. Every registered
    /// installation that resolves to the same settings directories must be
    /// unowned, not only the one being configured.
    pub(crate) fn profile_seed(
        &mut self,
        selected: &SelectedInstallation,
    ) -> Result<Vec<(String, Vec<u8>)>, WireError> {
        let game = self.game(&selected.game_key)?;
        let inis = ini_files(game);
        // A config-file route publishes through its bound document, not the
        // profile INI seed.
        if inis.is_empty() {
            return Ok(Vec::new());
        }
        let baselines_path = self.app_data.join("profiles/baselines");
        let name = decimal(selected.id);
        let baseline_path = baselines_path.join(&name);
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, inis));
        }
        // An unavailable binding is not permission to capture.
        let binding = match self.reopen(selected) {
            Ok(binding) => binding,
            Err(_) => return Ok(Vec::new()),
        };
        let Some((steamapps, app_id)) = selected_steam(selected) else {
            return Ok(Vec::new());
        };
        let Some(paths) =
            marduk_platform::steam::settings_paths(steamapps, app_id, game.settings_directory())
        else {
            return Ok(Vec::new());
        };

        let _root = self.catalog.root_lock().map_err(import_error)?;
        let _library = self.catalog.lock().map_err(import_error)?;
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, inis));
        }
        let Ok(ini_identity) = marduk_platform::effects::directory_identity(&paths.ini) else {
            return Ok(Vec::new());
        };
        let Ok(plugins_identity) = marduk_platform::effects::directory_identity(&paths.plugins)
        else {
            return Ok(Vec::new());
        };
        if !matches!(
            binding
                .deployment_owner(self.catalog.id())
                .map_err(deploy_error)?,
            marduk_platform::DeploymentOwner::Vacant
        ) || self.baseline_conflict(&ini_identity, &plugins_identity)?
        {
            return Ok(Vec::new());
        }
        let root = marduk_platform::open_private_directory(&self.app_data).map_err(root_error)?;
        let profiles =
            marduk_platform::open_private_child_directory(&root, "profiles").map_err(root_error)?;
        let baselines = marduk_platform::open_private_child_directory(&profiles, "baselines")
            .map_err(root_error)?;

        // Stage one complete directory beside the final name, then publish it
        // without replacing. A partial capture never becomes the baseline.
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let cleanup = |path: &Path| {
            let _ = fs::remove_dir_all(path);
        };
        // Create a fresh staging directory: an old temp is never reopened and
        // published as an empty or stale baseline.
        let mut attempt = 0;
        let (temp_name, temp_path, staged) = loop {
            attempt += 1;
            let candidate = format!(
                ".{name}.tmp-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            );
            let path = baselines_path.join(&candidate);
            match fs::create_dir(&path) {
                Ok(()) => {
                    match marduk_platform::open_private_child_directory_existing(
                        &baselines, &candidate,
                    ) {
                        Ok(directory) => break (candidate, path, directory),
                        Err(error) => {
                            cleanup(&path);
                            // RootError carries no OS detail; the step name is the diagnostic.
                            return Err(WireError::with_message(
                                Code::Io,
                                format!("open the staged baseline directory: {error}"),
                            ));
                        }
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt < 8 => {
                    continue;
                }
                Err(error) => {
                    return Err(io_error("create a staged baseline directory", &error));
                }
            }
        };
        let mut seeded = Vec::new();
        for ini in inis {
            let source = paths.ini.join(ini);
            if let Ok(bytes) = fs::read(&source) {
                if let Err(error) = write_seed(&staged, ini, &bytes) {
                    cleanup(&temp_path);
                    return Err(error);
                }
                seeded.push(((*ini).to_owned(), bytes));
            }
        }
        if let Err(error) = marduk_platform::effects::sync_bound_directory(&staged, &temp_path) {
            cleanup(&temp_path);
            // RootError carries no OS detail; the step name is the diagnostic.
            return Err(WireError::with_message(
                Code::Io,
                format!("flush the staged baseline directory: {error}"),
            ));
        }
        drop(staged);
        if let Err(error) = marduk_platform::effects::move_noreplace_in(
            &baselines,
            &baselines_path,
            &temp_name,
            &name,
        ) {
            cleanup(&temp_path);
            return Err(io_error("publish the baseline directory", &error));
        }
        marduk_platform::effects::sync_bound_directory(&baselines, &baselines_path)
            .map_err(root_error)?;
        Ok(seeded)
    }

    /// Whether another registered installation that resolves to the same
    /// settings directories already carries an owned or foreign marker.
    pub(crate) fn baseline_conflict(
        &mut self,
        target_ini: &marduk_core::root_identity::RootIdentity,
        target_plugins: &marduk_core::root_identity::RootIdentity,
    ) -> Result<bool, WireError> {
        for record in self.journal.installations().map_err(deploy_error)? {
            let Ok(definition) = self.game(&record.game_key) else {
                continue;
            };
            let Some(steamapps) = record.steamapps.as_deref().zip(record.steam_app_id) else {
                continue;
            };
            let Some(paths) = marduk_platform::steam::settings_paths(
                steamapps.0,
                steamapps.1,
                definition.settings_directory(),
            ) else {
                continue;
            };
            let Ok(ini_identity) = marduk_platform::effects::directory_identity(&paths.ini) else {
                continue;
            };
            let Ok(plugins_identity) = marduk_platform::effects::directory_identity(&paths.plugins)
            else {
                continue;
            };
            if ini_identity != *target_ini || plugins_identity != *target_plugins {
                continue;
            }
            let Ok(binding) = marduk_platform::reopen_installation(
                &record.locator,
                definition.layout(),
                &record.installation,
                &record.data,
            ) else {
                continue;
            };
            if !matches!(
                binding
                    .deployment_owner(self.catalog.id())
                    .map_err(deploy_error)?,
                marduk_platform::DeploymentOwner::Vacant
            ) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Create the installation's Default when neither a profile nor a selection
    /// exists yet. A failure leaves the installation registered.
    pub(crate) fn ensure_default_profile(
        &mut self,
        selected: &SelectedInstallation,
    ) -> Result<(), WireError> {
        if self
            .catalog
            .selected_profile(selected.id)
            .map_err(import_error)?
            .is_some()
        {
            return Ok(());
        }
        let inis = self.profile_seed(selected)?;
        self.catalog
            .create_profile(selected.id, "Default", &inis)
            .map_err(import_error)?;
        Ok(())
    }

    pub(crate) fn order(&mut self, args: OrderArgs) -> Result<Snapshot, WireError> {
        let revision = parse_revision(&args.at_revision)?;
        let members = args
            .member_ids
            .iter()
            .map(|value| parse_id(value).map(MemberId::new))
            .collect::<Result<Vec<_>, _>>()?;
        let profile = self.current_profile()?;
        let named = self
            .catalog
            .order(profile, revision, &members)
            .map_err(edit_error)?;
        Ok(snapshot_dto(named))
    }
}

fn parse_ids(values: &[String]) -> Result<Vec<u64>, WireError> {
    values.iter().map(|value| parse_id(value)).collect()
}

pub(super) fn group_error(_error: GroupError) -> WireError {
    WireError::new(Code::InvalidRequest)
}

fn transfer_error(error: marduk_core::import::ProfileEditError) -> WireError {
    match error {
        marduk_core::import::ProfileEditError::UnknownProfile => WireError::new(Code::StalePlan),
        other => edit_error(other),
    }
}

fn core_group_spec(
    group: u64,
    spec: &GroupSpecView,
) -> Result<(GroupSpec, Vec<GroupMemberKey>), WireError> {
    let members = parse_ids(&spec.members)?
        .into_iter()
        .map(ProfileId::new)
        .collect();
    let exclusions = spec
        .exclusions
        .iter()
        .map(|key| {
            Ok(GroupMemberKey {
                profile: ProfileId::new(parse_id(&key.profile_id)?),
                member: MemberId::new(parse_id(&key.member_id)?),
            })
        })
        .collect::<Result<Vec<_>, WireError>>()?;
    Ok((
        GroupSpec {
            group: ProfileId::new(group),
            members,
            exclusions: exclusions.clone(),
        },
        exclusions,
    ))
}

fn group_owner(owner: GroupMemberKey) -> GroupRowOwner {
    GroupRowOwner {
        profile_id: decimal(owner.profile.get()),
        member_id: decimal(owner.member.get()),
    }
}

fn transfer_request(scope: &ProfileTransferScope) -> Result<ProfileTransferRequest, WireError> {
    let kind = match scope.action {
        ProfileTransferKind::Link => StorageTransferKind::Link,
        ProfileTransferKind::Copy => StorageTransferKind::Copy,
        ProfileTransferKind::Move { method } => StorageTransferKind::Move {
            method: match method {
                super::ProfileMoveMethod::Link => MoveMethod::Link,
                super::ProfileMoveMethod::Copy => MoveMethod::Copy,
            },
        },
    };
    Ok(ProfileTransferRequest {
        kind,
        source_profile: parse_id(&scope.source_profile_id)?,
        source_member: parse_id(&scope.source_member_id)?,
        target_profile: parse_id(&scope.target_profile_id)?,
        before_member: scope
            .before_member_id
            .as_deref()
            .map(parse_id)
            .transpose()?,
    })
}

fn storage_pending(pending: &PendingProfileTransfer) -> Result<PendingTransfer, WireError> {
    Ok(PendingTransfer {
        source_profile: parse_id(&pending.source_profile_id)?,
        source_member: parse_id(&pending.source_member_id)?,
        source_revision: ProfileRevision::parse_hex(&pending.source_revision)
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?,
        target_profile: parse_id(&pending.target_profile_id)?,
        target_member: parse_id(&pending.target_member_id)?,
        target_mod: parse_id(&pending.target_mod_id)?,
    })
}

fn pending_dto(pending: &PendingTransfer) -> PendingProfileTransfer {
    PendingProfileTransfer {
        source_profile_id: decimal(pending.source_profile),
        source_member_id: decimal(pending.source_member),
        source_revision: pending.source_revision.to_hex(),
        target_profile_id: decimal(pending.target_profile),
        target_member_id: decimal(pending.target_member),
        target_mod_id: decimal(pending.target_mod),
    }
}

fn transfer_outcome(applied: TransferApply) -> Result<ProfileTransferOutcome, WireError> {
    Ok(match applied {
        TransferApply::Complete(view) => ProfileTransferOutcome::Complete {
            target: profile_view_dto(view),
        },
        TransferApply::TargetCommittedSourcePending(pending) => {
            ProfileTransferOutcome::TargetCommittedSourcePending {
                pending: pending_dto(&pending),
            }
        }
    })
}

/// Collect one registered folder's regular files without following links or
/// admitting special objects. A refused read leaves the row visibly missing.
fn collect_files(
    directory: &Path,
    components: &mut Vec<String>,
    out: &mut Vec<TargetFile>,
) -> Result<(), ()> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .map_err(|_| ())?
        .map(|entry| entry.map_err(|_| ()))
        .collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name().into_string().map_err(|_| ())?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| ())?;
        let file_type = metadata.file_type();
        components.push(name);
        let joined = components.join("/");
        let relative = RelativePath::parse(&joined).map_err(|_| ())?;
        if file_type.is_symlink() {
            return Err(());
        }
        if file_type.is_dir() {
            collect_files(&entry.path(), components, out)?;
        } else if file_type.is_file() {
            out.push(TargetFile {
                root: RootRole::Data,
                relative,
            });
        } else {
            return Err(());
        }
        components.pop();
    }
    Ok(())
}

fn profile_header_dto(header: marduk_storage::library::ProfileHeaderRecord) -> ProfileHeader {
    ProfileHeader {
        id: decimal(header.id),
        installation_id: decimal(header.installation_id),
        name: header.name,
        hidden: header.hidden,
        locked: header.locked,
        is_default: header.is_default,
        at: header.at,
        kind: None,
    }
}

fn profile_view_dto(view: marduk_storage::library::ProfileViewRecord) -> ProfileView {
    ProfileView {
        profile: profile_header_dto(view.header),
        modlist_at: view.modlist_at,
        rows: view
            .rows
            .into_iter()
            .map(|row| match row.kind {
                marduk_storage::library::ProfileRowKind::Mod => ProfileRow {
                    kind: ProfileRowKind::Mod,
                    member_id: decimal(row.member_id),
                    mod_id: row.mod_id.map(decimal),
                    name: row.name,
                    enabled: Some(row.enabled),
                    notes: Some(row.notes),
                    url: Some(row.url),
                    properties: (!row.properties.is_empty()).then_some(row.properties),
                    locked: None,
                },
                marduk_storage::library::ProfileRowKind::Separator => ProfileRow {
                    kind: ProfileRowKind::Separator,
                    member_id: decimal(row.member_id),
                    mod_id: None,
                    name: row.name,
                    enabled: None,
                    notes: None,
                    url: None,
                    properties: None,
                    locked: Some(row.locked),
                },
            })
            .collect(),
    }
}

/// Write one captured baseline file inside the checked baseline directory and
/// flush it before the profile is seeded from it.
fn write_seed(directory: &File, name: &str, bytes: &[u8]) -> Result<(), WireError> {
    use std::io::Write as _;
    let target = marduk_platform::private_child_path(directory, name).map_err(root_error)?;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&target)
        .map_err(|error| io_error("create a captured baseline file", &error))?;
    file.write_all(bytes)
        .map_err(|error| io_error("write a captured baseline file", &error))?;
    file.flush()
        .map_err(|error| io_error("flush a captured baseline file", &error))?;
    file.sync_all()
        .map_err(|error| io_error("sync a captured baseline file", &error))?;
    Ok(())
}

/// Read the staged baseline INIs an existing profile starts from.
fn read_baseline(directory: &Path, inis: &[&str]) -> Vec<(String, Vec<u8>)> {
    let mut seeded = Vec::new();
    for ini in inis {
        if let Ok(bytes) = fs::read(directory.join(ini)) {
            seeded.push(((*ini).to_owned(), bytes));
        }
    }
    seeded
}
