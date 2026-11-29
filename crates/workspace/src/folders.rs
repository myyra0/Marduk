//! Registered-folder resolution and opener dispatch.
//!
//! No request carries a path: every arm starts from the catalog root or a
//! registered installation/profile/mod identity and re-verifies it first.

use std::path::PathBuf;

use marduk_core::ids::ProfileId;
use marduk_storage::operation_journal::SelectedInstallation;

use super::settings::full_settings_unsupported;
use super::{
    Code, OpenFolderArgs, OpenFolderKind, Opened, WireError, Workspace, deploy_error, game,
    import_error, parse_id, root_error, selected_steam,
};

impl Workspace {
    /// Resolve one registered folder and hand it to the platform opener.
    ///
    /// No request carries a path: every arm starts from the catalog root or a
    /// registered installation/profile/mod identity, re-verifies it, and
    /// refuses before the opener is called.
    pub(crate) fn open_folder(&mut self, args: OpenFolderArgs) -> Result<Opened, WireError> {
        let OpenFolderArgs {
            kind,
            installation_id,
            profile_id,
            mod_id,
        } = args;
        let path = match kind {
            OpenFolderKind::Library => {
                if installation_id.is_some() || profile_id.is_some() || mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                openable_directory(self.catalog.root().join("mods"))?
            }
            OpenFolderKind::Game => {
                if profile_id.is_some() || mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let selected = self.folder_installation(installation_id.as_deref())?;
                // A moved or replaced locator must not hand the new directory at
                // the recorded path to the opener; re-prove the recorded pair
                // first, as deploy does.
                self.reopen(&selected)?;
                openable_directory(selected.locator)?
            }
            OpenFolderKind::Profile => {
                if mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let profile_id = profile_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let selected = self.folder_installation(installation_id.as_deref())?;
                let profile = parse_id(&profile_id)?;
                self.require_profile_owner(&selected, profile)?;
                let path = self
                    .catalog
                    .profile_path_for(profile)
                    .map_err(import_error)?;
                openable_directory(path)?
            }
            OpenFolderKind::Mod => {
                if installation_id.is_some() || profile_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let mod_id = mod_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let path = self
                    .catalog
                    .mod_path_for(parse_id(&mod_id)?)
                    .map_err(import_error)?;
                openable_directory(path)?
            }
            OpenFolderKind::Settings => {
                if mod_id.is_some() {
                    return Err(WireError::new(Code::InvalidRequest));
                }
                let installation_id =
                    installation_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let profile_id = profile_id.ok_or_else(|| WireError::new(Code::InvalidRequest))?;
                let selected = self.folder_installation(Some(&installation_id))?;
                let profile = parse_id(&profile_id)?;
                self.require_profile_owner(&selected, profile)?;
                let active = self
                    .journal
                    .active_profile(&selected.data)
                    .map_err(deploy_error)?;
                if selected.active_generation.is_some() && active == Some(ProfileId::new(profile)) {
                    let game = game(&selected.game_key)?;
                    let directory = self
                        .settings_plugin_dir_for(selected.id, selected_steam(&selected), game)
                        .ok_or_else(full_settings_unsupported)?;
                    openable_directory(directory)?
                } else {
                    let path = self
                        .catalog
                        .profile_path_for(profile)
                        .map_err(import_error)?;
                    openable_directory(path)?
                }
            }
        };
        if let Some(opens) = self.proof.folder_opens.as_mut() {
            opens.push(path);
        } else {
            marduk_platform::open_folder(&path).map_err(root_error)?;
        }
        Ok(Opened { opened: true })
    }

    fn folder_installation(
        &mut self,
        installation_id: Option<&str>,
    ) -> Result<SelectedInstallation, WireError> {
        let selected = self
            .journal
            .selected_installation()
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if let Some(raw) = installation_id {
            if parse_id(raw)? != selected.id {
                return Err(WireError::new(Code::InvalidRequest));
            }
        }
        Ok(selected)
    }

    fn require_profile_owner(
        &self,
        selected: &SelectedInstallation,
        profile: u64,
    ) -> Result<(), WireError> {
        if self
            .catalog
            .profile_installation_id(profile)
            .map_err(import_error)?
            != selected.id
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        Ok(())
    }
}

/// A registered folder is an existing ordinary directory. The platform's
/// no-follow identity proves every component and rejects a symlink, Windows
/// junction or non-directory, so the opener cannot be redirected outside the
/// registered tree. There is no fallback path.
fn openable_directory(path: PathBuf) -> Result<PathBuf, WireError> {
    marduk_platform::effects::directory_identity(&path)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    Ok(path)
}
