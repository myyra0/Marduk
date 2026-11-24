//! Game handlers.

pub mod skyrim_se;

use marduk_core::root_identity::GameLayout;

/// One statically registered game.
#[derive(Clone, Copy, Debug)]
pub struct GameDefinition {
    pub key: &'static str,
    pub display_name: &'static str,
    pub layout: GameLayout,
    pub steam_app_id: u32,
    /// The reviewed game executable, relative to the installation root.
    pub executable: &'static str,
    /// Directory name under the platform settings roots.
    pub settings_directory: &'static str,
    pub plugin_file: &'static str,
    pub ini_files: &'static [&'static str],
}

const SKYRIM_SE: GameDefinition = GameDefinition {
    key: "skyrim_se",
    display_name: "Skyrim Special Edition",
    layout: skyrim_se::LAYOUT,
    steam_app_id: 489830,
    executable: "SkyrimSE.exe",
    settings_directory: "Skyrim Special Edition",
    plugin_file: "plugins.txt",
    ini_files: &["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"],
};

/// The game a path-based setup binds until a client can choose one.
pub const DEFAULT_GAME_KEY: &str = SKYRIM_SE.key;

/// Look up a statically registered game. Unknown keys are not substituted.
pub fn definition(key: &str) -> Option<&'static GameDefinition> {
    match key {
        "skyrim_se" => Some(&SKYRIM_SE),
        _ => None,
    }
}
