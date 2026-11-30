use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

use crate::saves::{SKYRIM_SE_GOG_ROOT, SKYRIM_SE_STEAM_ROOT};
use crate::title::{
    ArchiveCapability, BethesdaPlugin, DeployCapability, GameTarget, InstallerKind,
    LaunchCapability, PluginCapability, SaveCapability, SettingsCapability, StoreSpec, Title,
    ToolKind,
};

const EXECUTABLE: &str = "SkyrimSE.exe";

pub const LAYOUT: GameLayout = GameLayout::nested(
    "Data",
    &[MarkerGroup {
        root: MarkerRoot::Install,
        any_of: &["SkyrimSELauncher.exe", EXECUTABLE],
    }],
);

pub(super) const TITLE: Title = Title {
    key: "skyrim_se",
    display_name: "Skyrim Special Edition",
    stores: &[StoreSpec::Steam(489830), StoreSpec::Manual],
    layout: LAYOUT,
    installation_target: GameTarget::Windows,
    deploy: DeployCapability::Files,
    launch: LaunchCapability::InRoot(EXECUTABLE),
    plugins: PluginCapability::PluginsTxt(BethesdaPlugin::new(
        crate::features::bethesda::PluginText::Starred,
        crate::features::bethesda::OrderSource::Text,
    )),
    settings: SettingsCapability::Ini(&["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"]),
    settings_directory: "Skyrim Special Edition",
    saves: SaveCapability::Documents(&[SKYRIM_SE_STEAM_ROOT, SKYRIM_SE_GOG_ROOT]),
    archives: ArchiveCapability::BsaBa2,
    tools: &[ToolKind::Skse64, ToolKind::XEdit],
    installers: &[InstallerKind::Fomod, InstallerKind::Bain],
};
