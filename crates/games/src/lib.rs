//! Game handlers.

pub mod definitions;
pub mod openmw;
pub mod saves;
pub mod skyrim_se;
pub mod tools;

pub use definitions::{
    CURRENT_DEFINITION_REVISION, DefinitionCandidate, DefinitionError, DefinitionRegistry,
    DefinitionRevision, DefinitionRole, DefinitionSource, GameDefinitionDocument, GameKey,
    InstallationIdentity, LoadedDefinition, StoreId, StoreKind, TargetRoute,
    registered_definitions,
};

use marduk_core::root_identity::GameLayout;

use crate::saves::SaveRoot;

/// How the reviewed game executable runs.
///
/// The route is chosen from this value, never guessed from the executable name:
/// a Windows target needs an explicitly resolved Steam/Proton route, and a
/// missing prerequisite is a typed refusal rather than a native launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameTarget {
    /// The executable runs on this operating system directly.
    Native,
    /// A Windows executable that Steam Play runs through a compatibility tool.
    Windows,
}

/// One statically registered game.
#[derive(Clone, Copy, Debug)]
pub struct GameDefinition {
    pub key: &'static str,
    pub display_name: &'static str,
    pub layout: GameLayout,
    pub steam_app_id: u32,
    /// How the reviewed executable runs.
    pub target: GameTarget,
    /// The reviewed game executable, relative to the installation root.
    pub executable: &'static str,
    /// Directory name under the platform settings roots.
    pub settings_directory: &'static str,
    pub plugin_file: &'static str,
    pub ini_files: &'static [&'static str],
    /// Reviewed, game-relative save roots. These are data only: a declaration
    /// locates candidates and never authorizes a write.
    pub save_roots: &'static [&'static SaveRoot],
}

pub(crate) const SKYRIM_SE: GameDefinition = GameDefinition {
    key: "skyrim_se",
    display_name: "Skyrim Special Edition",
    layout: skyrim_se::LAYOUT,
    steam_app_id: 489830,
    target: GameTarget::Windows,
    executable: "SkyrimSE.exe",
    settings_directory: "Skyrim Special Edition",
    plugin_file: "plugins.txt",
    ini_files: &["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"],
    save_roots: &[&saves::SKYRIM_SE_STEAM_ROOT, &saves::SKYRIM_SE_GOG_ROOT],
};

/// The game a path-based setup binds until a client can choose one.
pub const DEFAULT_GAME_KEY: &str = SKYRIM_SE.key;

/// Look up a statically registered game. Unknown keys are not substituted.
pub fn definition(key: &str) -> Option<&'static GameDefinition> {
    registered_definitions()
        .iter()
        .find(|definition| definition.key == key)
}
