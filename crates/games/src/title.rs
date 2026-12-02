//! Declared capabilities of a title. Runtime availability is separate.

use marduk_core::root_identity::GameLayout;
use marduk_core::targets::RelativePath;
use serde::{Deserialize, Serialize};

use crate::behaviour::{GameBehaviour, SocketMeta};
use crate::features::bethesda::{OrderSource, PluginText};
use crate::features::layout::{LayoutError, MappedLayout};
use crate::saves::SaveRoot;

/// How an installation's in-root program runs; not how an external engine runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameTarget {
    Native,
    Windows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreSpec {
    Steam(u32),
    Manual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeployCapability {
    Files,
    Config(ConfigSpec),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigSpec {
    pub(crate) file: ConfigFileSpec,
    pub(crate) format: ConfigFormat,
}

impl ConfigSpec {
    pub const fn file(self) -> ConfigFileSpec {
        self.file
    }

    pub const fn format(self) -> ConfigFormat {
        self.format
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigFormat {
    OpenMw,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchCapability {
    InRoot(&'static str),
    ExternalProgram(ExternalProgramSpec),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExternalProgramSpec {
    pub(crate) config_arguments: &'static [&'static str],
}

impl ExternalProgramSpec {
    /// Arguments placed between the picked native program and the bound config directory.
    pub const fn config_arguments(self) -> &'static [&'static str] {
        self.config_arguments
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginCapability {
    /// The title's own game-facing Bethesda plugin text and order source. A
    /// title with no list, or a profile-only format, names no lane here.
    PluginsTxt(BethesdaPlugin),
    ContentList(ContentListSpec),
    None,
}

/// One Bethesda text lane: the on-disk activation spelling and where the
/// engine takes order from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BethesdaPlugin {
    pub(crate) text: PluginText,
    pub(crate) order: OrderSource,
}

impl BethesdaPlugin {
    pub const fn new(text: PluginText, order: OrderSource) -> Self {
        Self { text, order }
    }

    pub const fn text(self) -> PluginText {
        self.text
    }

    pub const fn order(self) -> OrderSource {
        self.order
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContentListSpec {
    pub(crate) content_key: &'static str,
    pub(crate) groundcover_key: &'static str,
}

impl ContentListSpec {
    pub const fn content_key(self) -> &'static str {
        self.content_key
    }

    pub const fn groundcover_key(self) -> &'static str {
        self.groundcover_key
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCapability {
    /// Files under `Documents/My Games/<settings_directory>`.
    Ini(&'static [&'static str]),
    /// Files relative to the installation root; classic Morrowind keeps its INI
    /// next to the executable.
    InRoot(&'static [&'static str]),
    ConfigFile(ConfigFileSpec),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigFileSpec {
    pub(crate) filename: &'static str,
}

impl ConfigFileSpec {
    pub const fn filename(self) -> &'static str {
        self.filename
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveCapability {
    Documents(&'static [SaveRoot]),
    GameRelative(&'static [SaveRoot]),
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveCapability {
    Bsa,
    BsaBa2,
    /// BA2 containers only; the reader must not admit a BSA for this title.
    Ba2Only,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Skse64,
    XEdit,
    RePakRestore,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerKind {
    Fomod,
    Bain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TitleSource {
    Builtin,
    User,
}

#[derive(Clone, Copy)]
pub struct Title {
    pub(crate) key: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) source: TitleSource,
    pub(crate) folder: Option<&'static str>,
    pub(crate) exe: Option<&'static str>,
    pub(crate) steam_identity: Option<u32>,
    pub(crate) stores: &'static [StoreSpec],
    pub(crate) layout: GameLayout,
    pub(crate) installation_target: GameTarget,
    pub(crate) deploy: DeployCapability,
    pub(crate) launch: LaunchCapability,
    pub(crate) plugins: PluginCapability,
    pub(crate) settings: SettingsCapability,
    pub(crate) settings_directory: &'static str,
    pub(crate) saves: SaveCapability,
    pub(crate) archives: ArchiveCapability,
    pub(crate) tools: &'static [ToolKind],
    pub(crate) installers: &'static [InstallerKind],
    pub(crate) behaviour: &'static dyn GameBehaviour,
}

impl std::fmt::Debug for Title {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Title")
            .field("key", &self.key)
            .field("display_name", &self.display_name)
            .field("source", &self.source)
            .field("folder", &self.folder)
            .field("exe", &self.exe)
            .field("steam_identity", &self.steam_identity)
            .field("stores", &self.stores)
            .field("layout", &self.layout)
            .field("installation_target", &self.installation_target)
            .field("deploy", &self.deploy)
            .field("launch", &self.launch)
            .field("plugins", &self.plugins)
            .field("settings", &self.settings)
            .field("settings_directory", &self.settings_directory)
            .field("saves", &self.saves)
            .field("archives", &self.archives)
            .field("tools", &self.tools)
            .field("installers", &self.installers)
            .field("behaviour", &self.behaviour.tag())
            .finish()
    }
}

impl Title {
    pub const fn key(&self) -> &'static str {
        self.key
    }

    pub const fn display_name(&self) -> &'static str {
        self.display_name
    }

    pub const fn source(&self) -> TitleSource {
        self.source
    }

    pub const fn folder(&self) -> Option<&'static str> {
        self.folder
    }

    /// The declared Steam identity, including identities not admitted for discovery.
    pub const fn steam_identity(&self) -> Option<u32> {
        self.steam_identity
    }

    pub const fn stores(&self) -> &'static [StoreSpec] {
        self.stores
    }

    /// Whether a picked path may register this title without store evidence.
    /// A Steam-only title registers from a matching discovered installation.
    pub fn admits_manual_selection(&self) -> bool {
        self.stores.contains(&StoreSpec::Manual)
    }

    pub fn steam_app_id(&self) -> Option<u32> {
        self.steam_app_ids().next()
    }

    pub fn steam_app_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.stores().iter().filter_map(|store| match store {
            StoreSpec::Steam(id) => Some(*id),
            StoreSpec::Manual => None,
        })
    }

    pub const fn layout(&self) -> &GameLayout {
        &self.layout
    }

    pub fn socket_meta(&self) -> SocketMeta<'_> {
        SocketMeta {
            id: self.key,
            name: self.display_name,
            folder: self.folder.unwrap_or(self.key),
            exe: self.exe,
            data: self.layout.data.child_name(),
            steam: self.steam_identity,
        }
    }

    /// Map one admitted archive for this title via its registered behaviour plug.
    pub fn map_import_layout(
        &self,
        entries: &[RelativePath],
        definition_data_root: Option<&str>,
    ) -> Result<MappedLayout, LayoutError> {
        let outcome =
            self.behaviour
                .plan_import(&self.socket_meta(), entries, definition_data_root)?;
        Ok(MappedLayout {
            mapping: outcome.mapping,
            files: outcome.files,
        })
    }

    pub const fn installation_target(&self) -> GameTarget {
        self.installation_target
    }

    pub const fn deploy(&self) -> DeployCapability {
        self.deploy
    }

    pub const fn launch(&self) -> LaunchCapability {
        self.launch
    }

    pub const fn plugins(&self) -> PluginCapability {
        self.plugins
    }

    pub const fn settings(&self) -> SettingsCapability {
        self.settings
    }

    pub const fn settings_directory(&self) -> &'static str {
        self.settings_directory
    }

    pub const fn saves(&self) -> SaveCapability {
        self.saves
    }

    pub const fn archives(&self) -> ArchiveCapability {
        self.archives
    }

    pub const fn tools(&self) -> &'static [ToolKind] {
        self.tools
    }

    pub const fn installers(&self) -> &'static [InstallerKind] {
        self.installers
    }

    pub fn behaviour(&self) -> &'static dyn GameBehaviour {
        self.behaviour
    }
}

#[cfg(test)]
mod tests {
    use super::{StoreSpec, Title};

    #[test]
    fn a_title_can_admit_manual_selection_and_multiple_steam_app_ids() {
        let title = Title {
            stores: &[
                StoreSpec::Steam(91),
                StoreSpec::Manual,
                StoreSpec::Steam(92),
            ],
            ..*crate::titles::title(crate::DEFAULT_GAME_KEY).unwrap()
        };

        assert_eq!(title.steam_app_ids().collect::<Vec<_>>(), [91, 92]);
        assert!(title.stores().contains(&StoreSpec::Manual));
    }
}
