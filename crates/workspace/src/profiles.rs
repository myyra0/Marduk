//! Profile listing, selection and editable documents.

use std::fs;
use std::fs::File;
use std::path::Path;

use marduk_core::ids::{MemberId, ProfileId};
use marduk_storage::operation_journal::SelectedInstallation;

use super::installations::snapshot_dto;
use super::{
    Code, EditArgs, GroupApplyRequest, GroupPreview, GroupPreviewRequest, GroupPublished,
    HeaderPatchArgs, OrderArgs, ProfileHeader, ProfileRow, ProfileRowKind,
    ProfileTransferApplyRequest, ProfileTransferOutcome, ProfileTransferPreview,
    ProfileTransferPreviewRequest, ProfileView, RemovedProfile, Snapshot, WireError, Workspace,
    decimal, deploy_error, edit_error, game, import_error, io_error, parse_id, parse_revision,
    root_error,
};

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
        Ok(headers.into_iter().map(profile_header_dto).collect())
    }

    pub(crate) fn profile_result(&mut self, profile: u64) -> Result<ProfileView, WireError> {
        let view = self.catalog.profile_view(profile).map_err(import_error)?;
        Ok(profile_view_dto(view))
    }

    pub(crate) fn select_profile(
        &mut self,
        installation: u64,
        profile: u64,
    ) -> Result<ProfileView, WireError> {
        let view = self
            .catalog
            .select_profile(installation, profile)
            .map_err(import_error)?;
        Ok(profile_view_dto(view))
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
        Ok(profile_view_dto(view))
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
        Ok(profile_view_dto(view))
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
        Ok(profile_header_dto(header))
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
        Ok(profile_view_dto(view))
    }

    pub(crate) fn group_preview(
        &mut self,
        _args: GroupPreviewRequest,
    ) -> Result<GroupPreview, WireError> {
        Err(WireError::new(Code::MissingPrerequisite))
    }

    pub(crate) fn group_apply(
        &mut self,
        _args: GroupApplyRequest,
    ) -> Result<GroupPublished, WireError> {
        Err(WireError::new(Code::MissingPrerequisite))
    }

    pub(crate) fn profile_transfer_preview(
        &mut self,
        _args: ProfileTransferPreviewRequest,
    ) -> Result<ProfileTransferPreview, WireError> {
        Err(WireError::new(Code::MissingPrerequisite))
    }

    pub(crate) fn profile_transfer_apply(
        &mut self,
        _args: ProfileTransferApplyRequest,
    ) -> Result<ProfileTransferOutcome, WireError> {
        Err(WireError::new(Code::MissingPrerequisite))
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
        let game = game(&selected.game_key)?;
        let baselines_path = self.app_data.join("profiles/baselines");
        let name = decimal(selected.id);
        let baseline_path = baselines_path.join(&name);
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, game.ini_files));
        }
        // An unavailable binding is not permission to capture.
        let binding = match self.reopen(selected) {
            Ok(binding) => binding,
            Err(_) => return Ok(Vec::new()),
        };
        let Some(steamapps) = selected.steamapps.as_deref() else {
            return Ok(Vec::new());
        };
        let Some(paths) = marduk_platform::steam::settings_paths(
            steamapps,
            game.steam_app_id,
            game.settings_directory,
        ) else {
            return Ok(Vec::new());
        };

        let _root = self.catalog.root_lock().map_err(import_error)?;
        let _library = self.catalog.lock().map_err(import_error)?;
        if baseline_path.is_dir() {
            return Ok(read_baseline(&baseline_path, game.ini_files));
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
        for ini in game.ini_files {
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
            let Ok(definition) = game(&record.game_key) else {
                continue;
            };
            let Some(steamapps) = record.steamapps.as_deref() else {
                continue;
            };
            let Some(paths) = marduk_platform::steam::settings_paths(
                steamapps,
                definition.steam_app_id,
                definition.settings_directory,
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
                &definition.layout,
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

fn profile_header_dto(header: marduk_storage::library::ProfileHeaderRecord) -> ProfileHeader {
    ProfileHeader {
        id: decimal(header.id),
        installation_id: decimal(header.installation_id),
        name: header.name,
        hidden: header.hidden,
        locked: header.locked,
        is_default: header.is_default,
        at: header.at,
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
