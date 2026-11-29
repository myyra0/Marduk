//! Game handlers.

pub mod definitions;
pub mod morrowind_openmw;
pub mod openmw;
pub mod saves;
pub mod skyrim_se;
pub mod title;
pub mod titles;
pub mod tools;

pub use definitions::{
    CURRENT_DEFINITION_REVISION, DefinitionCandidate, DefinitionError, DefinitionRegistry,
    DefinitionRevision, DefinitionRole, DefinitionSource, GameDefinitionDocument, GameKey,
    InstallationIdentity, LoadedDefinition, StoreId, StoreKind, TargetRoute,
    registered_definitions,
};
pub use title::GameTarget;

use marduk_core::root_identity::GameLayout;

use crate::saves::SaveRoot;
use crate::title::{
    DeployCapability, LaunchCapability, PluginCapability, SaveCapability, SettingsCapability, Title,
};

/// Compatibility view for callers that have not migrated to [`Title`].
#[derive(Clone, Copy, Debug)]
pub struct GameDefinition {
    pub key: &'static str,
    pub display_name: &'static str,
    pub layout: GameLayout,
    pub steam_app_id: u32,
    /// How the reviewed executable runs.
    pub target: GameTarget,
    /// The reviewed game executable, relative to the installation root. A route
    /// with no in-root executable has no launch target.
    pub executable: Option<&'static str>,
    /// Whether the route deploys files into the installation at all. A config-only
    /// route is projected through its own document instead.
    pub config_only: bool,
    /// Directory name under the platform settings roots.
    pub settings_directory: &'static str,
    pub plugin_file: &'static str,
    pub ini_files: &'static [&'static str],
    pub save_roots: &'static [SaveRoot],
}

impl GameDefinition {
    fn from_title(title: &Title) -> Self {
        Self {
            key: title.key(),
            display_name: title.display_name(),
            layout: *title.layout(),
            steam_app_id: title
                .steam_app_id()
                .expect("the compatibility table requires a Steam ID"),
            target: title.installation_target(),
            executable: match title.launch() {
                LaunchCapability::InRoot(executable) => Some(executable),
                LaunchCapability::ExternalProgram(_) | LaunchCapability::None => None,
            },
            config_only: !matches!(title.deploy(), DeployCapability::Files),
            settings_directory: title.settings_directory(),
            plugin_file: match title.plugins() {
                PluginCapability::PluginsTxt => "plugins.txt",
                PluginCapability::ContentList(_) | PluginCapability::None => "",
            },
            ini_files: match title.settings() {
                SettingsCapability::Ini(files) => files,
                SettingsCapability::ConfigFile(_) | SettingsCapability::None => &[],
            },
            save_roots: match title.saves() {
                SaveCapability::Documents(roots) | SaveCapability::GameRelative(roots) => roots,
                SaveCapability::None => &[],
            },
        }
    }
}

/// The game a path-based setup binds until a client can choose one.
pub const DEFAULT_GAME_KEY: &str = titles::DEFAULT_GAME_KEY;

/// Look up a statically registered game. Unknown keys are not substituted.
pub fn definition(key: &str) -> Option<&'static GameDefinition> {
    registered_definitions()
        .iter()
        .find(|definition| definition.key == key)
}
