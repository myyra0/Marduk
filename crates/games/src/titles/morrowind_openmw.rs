use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

use crate::features::openmw;
use crate::title::{
    ArchiveCapability, ConfigFileSpec, ConfigFormat, ConfigSpec, ContentListSpec, DeployCapability,
    ExternalProgramSpec, GameTarget, InstallerKind, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title,
};

const CONFIG: ConfigFileSpec = ConfigFileSpec {
    filename: openmw::CONFIG_FILE,
};

pub const LAYOUT: GameLayout = GameLayout::nested(
    "Data Files",
    &[MarkerGroup {
        root: MarkerRoot::Install,
        any_of: &["Morrowind.exe"],
    }],
);

pub(super) const TITLE: Title = Title {
    key: "morrowind_openmw",
    display_name: "Morrowind (OpenMW)",
    stores: &[StoreSpec::Steam(22320), StoreSpec::Manual],
    layout: LAYOUT,
    installation_target: GameTarget::Windows,
    deploy: DeployCapability::Config(ConfigSpec {
        file: CONFIG,
        format: ConfigFormat::OpenMw,
    }),
    launch: LaunchCapability::ExternalProgram(ExternalProgramSpec {
        config_arguments: openmw::CONFIG_DIRECTORY_ARGS,
    }),
    plugins: PluginCapability::ContentList(ContentListSpec {
        content_key: openmw::CONTENT_KEY,
        groundcover_key: openmw::GROUNDCOVER_KEY,
    }),
    settings: SettingsCapability::ConfigFile(CONFIG),
    settings_directory: "OpenMW",
    saves: SaveCapability::None,
    archives: ArchiveCapability::Bsa,
    tools: &[],
    installers: &[InstallerKind::Fomod, InstallerKind::Bain],
};
