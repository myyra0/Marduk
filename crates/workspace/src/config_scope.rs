//! Desktop-only config scope and picker consumption.
//!
//! The renderer never names a path for a config route. Picks are minted by
//! [`Workspace::remember_selection`] and consumed here; registration uses the
//! shared setup path with the config-scoped purpose, so an ordinary picker
//! handle can never register a config installation and vice versa.

use std::path::{Path, PathBuf};

use marduk_games::DeployCapability;

use crate::selection::Source;
use crate::{Code, Purpose, Selection, SelectionId, WireError, Workspace};

/// Path-free state for the selected config installation. All fields are
/// `None` when the selected installation has no config deploy route.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameConfigScope {
    pub installation_id: Option<u64>,
    pub profile_id: Option<u64>,
    pub config_label: Option<String>,
}

fn empty_scope() -> GameConfigScope {
    GameConfigScope {
        installation_id: None,
        profile_id: None,
        config_label: None,
    }
}

fn config_label(path: &Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
}

impl Workspace {
    /// The selected config installation, its catalog-selected profile (not the
    /// deployed one) and the recorded config association. A label describes
    /// the association; it is not a runtime availability claim.
    pub fn game_config_scope(&mut self) -> Result<GameConfigScope, WireError> {
        let Some(selected) = self
            .journal
            .selected_installation()
            .map_err(crate::deploy_error)?
        else {
            return Ok(empty_scope());
        };
        let has_config = self
            .game(&selected.game_key)
            .is_ok_and(|title| matches!(title.deploy(), DeployCapability::Config(_)));
        if !has_config {
            return Ok(empty_scope());
        }
        let profile = self
            .catalog
            .selected_profile(selected.id)
            .map_err(crate::import_error)?;
        let binding = self
            .journal
            .config_binding(selected.id)
            .map_err(crate::deploy_error)?;
        Ok(GameConfigScope {
            installation_id: Some(selected.id),
            profile_id: profile,
            config_label: binding
                .as_ref()
                .and_then(|binding| config_label(&binding.destination)),
        })
    }

    /// Register the picked config installation through the shared setup path.
    /// Setup re-binds the recorded pair, so a renamed or replaced Data
    /// directory refuses instead of being adopted.
    pub fn register_config_installation(
        &mut self,
        selection: SelectionId,
    ) -> Result<(), WireError> {
        self.setup_as(
            Purpose::ConfigInstallation,
            Selection::Desktop(selection),
            None,
            None,
        )?;
        Ok(())
    }

    /// Consume one config file pick. A wrong-purpose handle is refused and
    /// consumed by the same take.
    pub fn take_game_config(&mut self, selection: SelectionId) -> Result<PathBuf, WireError> {
        self.take_picked_file(selection, Purpose::GameConfig)
    }

    /// Consume one external program pick.
    pub fn take_external_program(&mut self, selection: SelectionId) -> Result<PathBuf, WireError> {
        self.take_picked_file(selection, Purpose::ExternalProgram)
    }

    fn take_picked_file(
        &mut self,
        selection: SelectionId,
        purpose: Purpose,
    ) -> Result<PathBuf, WireError> {
        match self.selections.take(selection, purpose)? {
            Source::PickedFile(path) => Ok(path),
            Source::Installation(_) | Source::Archive(_) | Source::Relocate(_) => {
                Err(WireError::new(Code::InvalidRequest))
            }
        }
    }
}
