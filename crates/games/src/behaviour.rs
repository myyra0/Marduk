//! Game behaviour plugs and socket capability metadata.
//!
//! Each plug is a stateless `'static` implementation of [`GameBehaviour`]
//! registered in [`BEHAVIOURS`]. Plugs translate socket metadata and archive
//! entries into capabilities, import plans, and deploy plans without touching
//! the filesystem or spawning OS processes.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use marduk_core::targets::{RelativePath, RootRole};

use crate::features::{
    bethesda::{self, OrderSource, PluginText},
    fromsoftware, larian,
    layout::{self, LayoutError, LayoutMapping, MappedFile},
    openmw, re_engine, unity_bepinex, unreal,
};
use crate::title::{
    ArchiveCapability, BethesdaPlugin, ConfigFileSpec, ConfigFormat, ConfigSpec, ContentListSpec,
    DeployCapability, ExternalProgramSpec, GameTarget, InstallerKind, LaunchCapability,
    PluginCapability, SettingsCapability, ToolKind,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketMeta<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub folder: &'a str,
    pub exe: Option<&'a str>,
    pub data: Option<&'a str>,
    pub steam: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BehaviourCapabilities {
    pub target: GameTarget,
    pub deploy: DeployCapability,
    pub launch: LaunchCapability,
    pub plugins: PluginCapability,
    pub settings: SettingsCapability,
    pub settings_directory: &'static str,
    pub archives: ArchiveCapability,
    pub tools: &'static [ToolKind],
    pub installers: &'static [InstallerKind],
    pub default_data_root: &'static str,
    pub wine_dll_overrides: &'static [(&'static str, &'static str)],
    pub native_launch_wrappers: &'static [&'static str],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportOutcome {
    pub mapping: LayoutMapping,
    pub files: Vec<MappedFile>,
    pub ignored: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BinaryPatch {
    pub path: RelativePath,
    pub expected_sha256: [u8; 32],
    /// Length of the reviewed prefix that `expected_sha256` covers.
    pub reviewed_len: usize,
    pub offset: u64,
    pub original: Vec<u8>,
    pub replacement: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileWrite {
    pub root: RootRole,
    pub path: RelativePath,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransformedPayload {
    pub target_root: RootRole,
    pub target_path: RelativePath,
    pub source_package: String,
    pub source_relative: RelativePath,
    pub source_sha256: [u8; 32],
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BehaviourDeployPlan {
    pub transforms: Vec<TransformedPayload>,
    pub file_writes: Vec<FileWrite>,
    pub binary_patches: Vec<BinaryPatch>,
    pub route_overrides: Vec<(RelativePath, RootRole, RelativePath)>,
    pub skipped_targets: Vec<RelativePath>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BehaviourBlocker {
    MissingTool(String),
    UnsupportedVariant(String),
    IncompleteCompanion(String),
    UnrecoverableDrift(String),
}

#[derive(Clone, Copy, Debug)]
pub struct DeployInputFile<'a> {
    pub source_package: &'a str,
    pub source_relative: &'a RelativePath,
    pub target_path: &'a RelativePath,
    pub bytes: Option<&'a [u8]>,
    pub package_id: Option<&'a str>,
}

impl<'a> DeployInputFile<'a> {
    pub const fn new(
        source_package: &'a str,
        source_relative: &'a RelativePath,
        target_path: &'a RelativePath,
        bytes: Option<&'a [u8]>,
    ) -> Self {
        Self {
            source_package,
            source_relative,
            target_path,
            bytes,
            package_id: None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct PakHeaderInput<'a> {
    pub path: &'a RelativePath,
    pub sha256: [u8; 32],
    pub header_and_table: &'a [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct DeployContext<'a> {
    pub socket: SocketMeta<'a>,
    pub appmanifest_acf: Option<&'a [u8]>,
    pub loadorder_txt: Option<&'a [u8]>,
    pub placed_files: &'a [DeployInputFile<'a>],
    pub pak_archives: &'a [PakHeaderInput<'a>],
    pub target_is_linux: bool,
    /// The immutable mod library root (`<app-data>/mods`); a behaviour that
    /// references stable library paths instead of copying files needs it.
    pub mod_library: Option<&'a Path>,
    /// Enabled mod ids in profile order, lowest priority first.
    pub mod_order: &'a [u64],
}

impl<'a> DeployContext<'a> {
    pub fn new(socket: SocketMeta<'a>) -> Self {
        Self {
            socket,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &[],
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        }
    }
}

/// A program the title needs instead of a plain in-root executable. The
/// workspace resolves the program and spawns it with these arguments; the
/// behaviour never starts a process.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherPlan {
    pub program: &'static str,
    pub args: Vec<String>,
    /// Files that must already exist before the launch is offered.
    pub requires: Vec<PathBuf>,
}

pub trait GameBehaviour: Sync {
    fn tag(&self) -> &'static str;

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities;

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError>;

    fn plan_deploy(
        &self,
        _ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        Ok(BehaviourDeployPlan::default())
    }

    fn supports_bundles(&self) -> bool {
        false
    }

    fn needs_pak_headers(&self) -> bool {
        false
    }

    fn plan_bundle_import(
        &self,
        _socket: &SocketMeta<'_>,
        _entries: &[RelativePath],
        _modinfos: &[(&str, &[u8])],
        _data_root_override: Option<&str>,
    ) -> Option<Result<ImportOutcome, LayoutError>> {
        None
    }

    fn launch_args(&self, _socket: &SocketMeta<'_>, _game_root: &str) -> Vec<String> {
        Vec::new()
    }

    /// A required loader program instead of a plain vanilla executable. `None`
    /// keeps the ordinary in-root launch or a title with no launch lane.
    fn launcher(&self, _socket: &SocketMeta<'_>, _install_root: &Path) -> Option<LauncherPlan> {
        None
    }
}

pub(crate) fn sanitize_package_id<'a>(
    raw: Option<&'a str>,
    source_package: &'a str,
    warned: &mut HashSet<(&'a str, &'a str)>,
    warnings: &mut Vec<String>,
) -> Option<&'a str> {
    let raw = raw?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let is_safe = trimmed != "."
        && trimmed != ".."
        && !trimmed.contains('/')
        && !trimmed.contains('\\')
        && !trimmed.contains('\0')
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
        && RelativePath::parse(trimmed).is_ok();
    if is_safe {
        Some(trimmed)
    } else {
        if warned.insert((source_package, raw)) {
            warnings.push(format!(
                "ignoring unsafe Thunderstore package ID {raw:?} for {source_package:?}"
            ));
        }
        None
    }
}

fn target_from_exe(exe: Option<&str>) -> GameTarget {
    match exe {
        Some(program)
            if program
                .rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("exe")) =>
        {
            GameTarget::Windows
        }
        Some(_) => GameTarget::Native,
        None => GameTarget::Windows,
    }
}

fn in_root_launch(
    socket: &SocketMeta<'_>,
    interner: &mut dyn FnMut(&str) -> &'static str,
) -> LaunchCapability {
    socket.exe.map_or(LaunchCapability::None, |exe| {
        LaunchCapability::InRoot(interner(exe))
    })
}

fn resolve_data_root(
    socket: &SocketMeta<'_>,
    fallback: &'static str,
    interner: &mut dyn FnMut(&str) -> &'static str,
) -> &'static str {
    socket.data.map_or(fallback, interner)
}

fn import_via_layout(
    entries: &[RelativePath],
    socket: &SocketMeta<'_>,
    data_root_override: Option<&str>,
    fallback_root: &'static str,
) -> Result<ImportOutcome, LayoutError> {
    let effective = data_root_override.or(socket.data);
    let mapped = match effective {
        Some("install") | None if fallback_root == "install" => layout::map_layout(entries)?,
        Some("install") | None => layout::map_layout_named(entries, fallback_root)?,
        Some(root) => layout::map_layout_named(entries, root)?,
    };
    Ok(ImportOutcome {
        mapping: mapped.mapping,
        files: mapped.files,
        ignored: Vec::new(),
    })
}

fn base_capabilities(
    socket: &SocketMeta<'_>,
    default_data_root: &'static str,
    interner: &mut dyn FnMut(&str) -> &'static str,
) -> BehaviourCapabilities {
    BehaviourCapabilities {
        target: target_from_exe(socket.exe),
        deploy: DeployCapability::Files,
        launch: in_root_launch(socket, interner),
        plugins: PluginCapability::None,
        settings: SettingsCapability::None,
        settings_directory: "",
        archives: ArchiveCapability::None,
        tools: &[],
        installers: &[],
        default_data_root: resolve_data_root(socket, default_data_root, interner),
        wine_dll_overrides: &[],
        native_launch_wrappers: &[],
    }
}

const PLAIN_FILES_NO_LAUNCH: &[&str] = &[
    "Bloons_TD6",
    "Monster_Hunter_World",
    "NieR__Automata",
    "Schedule_1",
    "The_Witcher",
    "ac",
    "darkestdungeon",
    "darkmessiahofmightandmagic",
    "metalgearsolid2mc",
    "metalgearsolid3mc",
    "mirrorsedge",
    "railworks",
    "starwarsempireatwar_base",
    "starwarsempireatwar_foc",
    "tmuf",
    "vc1",
    "witcher2",
];

pub struct PlainFilesBehaviour;

impl GameBehaviour for PlainFilesBehaviour {
    fn tag(&self) -> &'static str {
        "plain_files"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, "install", interner);
        if PLAIN_FILES_NO_LAUNCH.contains(&socket.id) {
            caps.launch = LaunchCapability::None;
        }
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        import_via_layout(entries, socket, data_root_override, "install")
    }
}

pub struct DataOnlyBehaviour;

impl GameBehaviour for DataOnlyBehaviour {
    fn tag(&self) -> &'static str {
        "data_only"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            deploy: DeployCapability::None,
            launch: LaunchCapability::None,
            ..base_capabilities(socket, "install", interner)
        }
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        import_via_layout(entries, socket, data_root_override, "install")
    }
}

const FO_INIS: &[&str] = &["Fallout.ini", "FalloutPrefs.ini", "FalloutCustom.ini"];
const FO4_INIS: &[&str] = &["Fallout4.ini", "Fallout4Prefs.ini", "Fallout4Custom.ini"];
const FO76_INIS: &[&str] = &["Fallout76.ini", "Fallout76Prefs.ini", "Fallout76Custom.ini"];
const STARFIELD_INIS: &[&str] = &["Starfield.ini", "StarfieldPrefs.ini", "StarfieldCustom.ini"];
const SKYRIM_LE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini"];
const SKYRIM_SE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"];
const SKYRIM_VR_INIS: &[&str] = &["SkyrimVR.ini", "SkyrimPrefs.ini"];
const ENDERAL_INIS: &[&str] = &["Enderal.ini", "EnderalPrefs.ini"];
const ENDERAL_SE_INIS: &[&str] = &[
    "Enderal.ini",
    "EnderalCustom.ini",
    "Skyrim.ini",
    "SkyrimCustom.ini",
];
const OBLIVION_INIS: &[&str] = &["Oblivion.ini", "OblivionPrefs.ini"];
const MORROWIND_INIS: &[&str] = &["Morrowind.ini"];

const SKYRIM_SE_TOOLS: &[ToolKind] = &[ToolKind::Skse64, ToolKind::XEdit];
const BETHESDA_INSTALLERS: &[InstallerKind] = &[InstallerKind::Fomod, InstallerKind::Bain];

pub struct BethesdaBehaviour {
    modern: bool,
}

impl GameBehaviour for BethesdaBehaviour {
    fn tag(&self) -> &'static str {
        if self.modern {
            "bethesda_modern"
        } else {
            "bethesda_classic"
        }
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, "Data", interner);
        caps.plugins = match socket.id {
            "morrowind" | "fallout76" => PluginCapability::None,
            "skyrim" | "enderal" => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Text,
            )),
            "fallout4" | "fallout4vr" => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::Starred,
                OrderSource::TextUnlessTestFiles,
            )),
            _ if self.modern => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::Starred,
                OrderSource::Text,
            )),
            _ => PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Timestamps,
            )),
        };
        (caps.settings, caps.settings_directory) = match socket.id {
            "morrowind" => (SettingsCapability::InRoot(MORROWIND_INIS), ""),
            "oblivion" => (SettingsCapability::Ini(OBLIVION_INIS), "Oblivion"),
            "nehrim" => (SettingsCapability::Ini(OBLIVION_INIS), "Nehrim"),
            "skyrim" => (SettingsCapability::Ini(SKYRIM_LE_INIS), "Skyrim"),
            "enderal" => (SettingsCapability::Ini(ENDERAL_INIS), "Enderal"),
            "enderalse" => (
                SettingsCapability::Ini(ENDERAL_SE_INIS),
                "Enderal Special Edition",
            ),
            "skyrim_se" => (
                SettingsCapability::Ini(SKYRIM_SE_INIS),
                "Skyrim Special Edition",
            ),
            "skyrimvr" => (SettingsCapability::Ini(SKYRIM_VR_INIS), "Skyrim VR"),
            "fallout3" | "fallout3goty" => (SettingsCapability::Ini(FO_INIS), "Fallout3"),
            "falloutnv" => (SettingsCapability::Ini(FO_INIS), "FalloutNV"),
            "fallout4" => (SettingsCapability::Ini(FO4_INIS), "Fallout4"),
            "fallout4vr" => (SettingsCapability::Ini(FO4_INIS), "Fallout4VR"),
            "fallout76" => (SettingsCapability::Ini(FO76_INIS), "Fallout 76"),
            "starfield" => (SettingsCapability::Ini(STARFIELD_INIS), "Starfield"),
            _ => (SettingsCapability::None, ""),
        };
        caps.archives = match socket.id {
            "morrowind" | "oblivion" | "nehrim" => ArchiveCapability::None,
            "fallout4" | "fallout4vr" | "fallout76" | "starfield" => ArchiveCapability::Ba2Only,
            _ => ArchiveCapability::Bsa,
        };
        if matches!(socket.id, "morrowind" | "nehrim" | "falloutnc" | "ttw") {
            caps.launch = LaunchCapability::None;
        }
        if socket.id == "skyrim_se" {
            caps.tools = SKYRIM_SE_TOOLS;
            caps.installers = BETHESDA_INSTALLERS;
        }
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        bethesda::plan_import_bethesda(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        bethesda::plan_deploy_bethesda(ctx)
    }
}

const OPENMW_CONFIG: ConfigFileSpec = ConfigFileSpec {
    filename: "openmw.cfg",
};
const OPENMW_CONTENT: ContentListSpec = ContentListSpec {
    content_key: "content",
    groundcover_key: "groundcover",
};

pub struct OpenMwBehaviour;

impl GameBehaviour for OpenMwBehaviour {
    fn tag(&self) -> &'static str {
        "openmw"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            deploy: DeployCapability::Config(ConfigSpec {
                file: OPENMW_CONFIG,
                format: ConfigFormat::OpenMw,
            }),
            launch: LaunchCapability::ExternalProgram(ExternalProgramSpec {
                config_arguments: openmw::CONFIG_DIRECTORY_ARGS,
            }),
            plugins: PluginCapability::ContentList(OPENMW_CONTENT),
            settings: SettingsCapability::ConfigFile(OPENMW_CONFIG),
            settings_directory: "OpenMW",
            archives: ArchiveCapability::Bsa,
            installers: BETHESDA_INSTALLERS,
            ..base_capabilities(socket, "Data Files", interner)
        }
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        import_via_layout(entries, socket, data_root_override, "Data Files")
    }
}

const RE_ENGINE_DLL_OVERRIDES: &[(&str, &str)] = &[("dinput8", "native,builtin")];
const RE_ENGINE_INVALIDATION_TOOLS: &[ToolKind] = &[ToolKind::RePakRestore];

struct ReEngineBehaviour {
    tag: &'static str,
    invalidation: bool,
}

impl GameBehaviour for ReEngineBehaviour {
    fn tag(&self) -> &'static str {
        self.tag
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, "install", interner);
        caps.wine_dll_overrides = RE_ENGINE_DLL_OVERRIDES;
        if self.invalidation {
            caps.tools = RE_ENGINE_INVALIDATION_TOOLS;
        }
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        _data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        if self.invalidation {
            re_engine::plan_import_invalidation(entries)
        } else {
            re_engine::plan_import_loose(socket, entries)
        }
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        if self.invalidation {
            re_engine::plan_deploy_invalidation(ctx)
        } else {
            re_engine::plan_deploy_loose(ctx)
        }
    }

    fn supports_bundles(&self) -> bool {
        true
    }

    fn needs_pak_headers(&self) -> bool {
        self.invalidation
    }

    fn plan_bundle_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        modinfos: &[(&str, &[u8])],
        _data_root_override: Option<&str>,
    ) -> Option<Result<ImportOutcome, LayoutError>> {
        if self.invalidation {
            re_engine::plan_bundle_import_invalidation(entries, modinfos)
        } else {
            re_engine::plan_bundle_import_loose(socket, entries, modinfos)
        }
    }
}

const BEPINEX_NO_LAUNCH: &[&str] = &["Subnautica", "Subnautica_Below_Zero", "Valheim"];
const BEPINEX_DLL_OVERRIDES: &[(&str, &str)] =
    &[("winhttp", "native,builtin"), ("version", "native,builtin")];
const BEPINEX_NATIVE_WRAPPERS_DEFAULT: &[&str] = &["run_bepinex.sh", "start_game_bepinex.sh"];
const BEPINEX_NATIVE_WRAPPERS_VALHEIM: &[&str] = &["start_game_bepinex.sh", "run_bepinex.sh"];

struct BepInExBehaviour;

impl GameBehaviour for BepInExBehaviour {
    fn tag(&self) -> &'static str {
        "bepinex"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, "install", interner);
        if BEPINEX_NO_LAUNCH.contains(&socket.id) {
            caps.launch = LaunchCapability::None;
        }
        caps.wine_dll_overrides = BEPINEX_DLL_OVERRIDES;
        caps.native_launch_wrappers = if socket.id == "Valheim" {
            BEPINEX_NATIVE_WRAPPERS_VALHEIM
        } else {
            BEPINEX_NATIVE_WRAPPERS_DEFAULT
        };
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        unity_bepinex::plan_import_bepinex(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        unity_bepinex::plan_deploy_bepinex(ctx)
    }
}

const UE5_NO_LAUNCH: &[&str] = &[
    "Abiotic_Factor",
    "Clair_Obscur__Expedition_33",
    "DragonSword__Awakening",
    "Dynasty_Warriors_3__Complete_Edition_Remastered",
    "Final_Fantasy_VII_Rebirth",
    "Final_Fantasy_VII_Remake_Intergrade",
    "Final_Fantasy__Resonance",
    "Gothic_1_Remake",
    "Grounded",
    "Grounded_2",
    "Hogwarts_Legacy",
    "ICARUS",
    "Pacific_Drive",
    "Palworld",
    "Pseudoregalia",
    "RuneScape__Dragonwilds",
    "SW__Jedi_Fallen_Order",
    "Spyro_Reignited_Trilogy",
    "Stalker_2",
    "StarRupture",
    "Star_Wars__Zero_Company",
    "Stellar_Blade",
    "Subnautica_2",
    "The_First_Berserker_Khazan",
    "The_Last_Caretaker",
    "Windrose",
];

struct Ue5Behaviour;

impl GameBehaviour for Ue5Behaviour {
    fn tag(&self) -> &'static str {
        "ue5"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, "install", interner);
        if UE5_NO_LAUNCH.contains(&socket.id) {
            caps.launch = LaunchCapability::None;
        }
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        unreal::plan_import_ue5(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        unreal::plan_deploy_ue5(ctx)
    }
}

const OBLIVION_REMASTERED_DLL_OVERRIDES: &[(&str, &str)] =
    &[("dwmapi", "native,builtin"), ("winmm", "native,builtin")];
const MARVEL_RIVALS_DLL_OVERRIDES: &[(&str, &str)] = &[("dsound", "native,builtin")];
const VOTV_DLL_OVERRIDES: &[(&str, &str)] = &[("dwmapi", "native,builtin")];

struct OblivionRemasteredBehaviour;

impl GameBehaviour for OblivionRemasteredBehaviour {
    fn tag(&self) -> &'static str {
        "oblivion_remastered"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            plugins: PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Text,
            )),
            installers: BETHESDA_INSTALLERS,
            wine_dll_overrides: OBLIVION_REMASTERED_DLL_OVERRIDES,
            ..base_capabilities(socket, "OblivionRemastered", interner)
        }
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        unreal::plan_import_oblivion_remastered(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        unreal::plan_deploy_oblivion_remastered(ctx)
    }
}

struct MarvelRivalsBehaviour;

impl GameBehaviour for MarvelRivalsBehaviour {
    fn tag(&self) -> &'static str {
        "marvel_rivals"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            wine_dll_overrides: MARVEL_RIVALS_DLL_OVERRIDES,
            ..base_capabilities(socket, "MarvelGame/Marvel", interner)
        }
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        unreal::plan_import_marvel_rivals(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        unreal::plan_deploy_marvel_rivals(ctx)
    }
}

struct VoicesOfTheVoidBehaviour;

impl GameBehaviour for VoicesOfTheVoidBehaviour {
    fn tag(&self) -> &'static str {
        "voices_of_the_void"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            wine_dll_overrides: VOTV_DLL_OVERRIDES,
            ..base_capabilities(socket, "WindowsNoEditor/VotV", interner)
        }
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        unreal::plan_import_voices_of_the_void(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        unreal::plan_deploy_voices_of_the_void(ctx)
    }

    fn launch_args(&self, socket: &SocketMeta<'_>, game_root: &str) -> Vec<String> {
        unreal::launch_args_voices_of_the_void(socket, game_root)
    }
}

struct FromSoftwareBehaviour {
    me3: bool,
}

impl GameBehaviour for FromSoftwareBehaviour {
    fn tag(&self) -> &'static str {
        if self.me3 {
            "fromsoftware_me3"
        } else {
            "fromsoftware_loose"
        }
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        base_capabilities(socket, "install", interner)
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        fromsoftware::plan_import_fromsoftware(socket, entries, data_root_override)
    }

    fn plan_deploy(
        &self,
        ctx: &DeployContext<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        fromsoftware::plan_deploy_fromsoftware(ctx, self.me3)
    }

    fn launcher(&self, socket: &SocketMeta<'_>, install_root: &Path) -> Option<LauncherPlan> {
        self.me3
            .then(|| fromsoftware::me3_launcher(socket.id, install_root))
            .flatten()
    }
}

const LARIAN_DLL_OVERRIDES: &[(&str, &str)] = &[("DWrite", "native,builtin")];

struct LarianBehaviour;

impl GameBehaviour for LarianBehaviour {
    fn tag(&self) -> &'static str {
        "larian_bg3"
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        BehaviourCapabilities {
            wine_dll_overrides: LARIAN_DLL_OVERRIDES,
            ..base_capabilities(socket, "install", interner)
        }
    }

    fn plan_import(
        &self,
        _socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        _data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        larian::plan_import_larian(&larian::BALDURS_GATE_3, entries)
            .map_err(|_| LayoutError::InvalidPath)
    }
}

static PLAIN_FILES: PlainFilesBehaviour = PlainFilesBehaviour;
static DATA_ONLY: DataOnlyBehaviour = DataOnlyBehaviour;
static BETHESDA_CLASSIC: BethesdaBehaviour = BethesdaBehaviour { modern: false };
static BETHESDA_MODERN: BethesdaBehaviour = BethesdaBehaviour { modern: true };
static OPENMW: OpenMwBehaviour = OpenMwBehaviour;
static RE_ENGINE_INVALIDATION: ReEngineBehaviour = ReEngineBehaviour {
    tag: "re_engine_invalidation",
    invalidation: true,
};
static RE_ENGINE_LOOSE: ReEngineBehaviour = ReEngineBehaviour {
    tag: "re_engine_loose",
    invalidation: false,
};
static BEPINEX: BepInExBehaviour = BepInExBehaviour;
static UE5: Ue5Behaviour = Ue5Behaviour;
static OBLIVION_REMASTERED: OblivionRemasteredBehaviour = OblivionRemasteredBehaviour;
static MARVEL_RIVALS: MarvelRivalsBehaviour = MarvelRivalsBehaviour;
static VOICES_OF_THE_VOID: VoicesOfTheVoidBehaviour = VoicesOfTheVoidBehaviour;
static FROMSOFTWARE_ME3: FromSoftwareBehaviour = FromSoftwareBehaviour { me3: true };
static FROMSOFTWARE_LOOSE: FromSoftwareBehaviour = FromSoftwareBehaviour { me3: false };
static LARIAN_BG3: LarianBehaviour = LarianBehaviour;

static BEHAVIOURS: &[&'static dyn GameBehaviour] = &[
    &PLAIN_FILES,
    &DATA_ONLY,
    &BETHESDA_CLASSIC,
    &BETHESDA_MODERN,
    &OPENMW,
    &RE_ENGINE_INVALIDATION,
    &RE_ENGINE_LOOSE,
    &BEPINEX,
    &UE5,
    &OBLIVION_REMASTERED,
    &MARVEL_RIVALS,
    &VOICES_OF_THE_VOID,
    &FROMSOFTWARE_ME3,
    &FROMSOFTWARE_LOOSE,
    &LARIAN_BG3,
];

static BEHAVIOUR_TAGS: &[&str] = &[
    "plain_files",
    "data_only",
    "bethesda_classic",
    "bethesda_modern",
    "openmw",
    "re_engine_invalidation",
    "re_engine_loose",
    "bepinex",
    "ue5",
    "oblivion_remastered",
    "marvel_rivals",
    "voices_of_the_void",
    "fromsoftware_me3",
    "fromsoftware_loose",
    "larian_bg3",
];

pub fn lookup_behaviour(tag: &str) -> Option<&'static dyn GameBehaviour> {
    BEHAVIOURS.iter().copied().find(|plug| plug.tag() == tag)
}

pub fn registered_behaviour_tags() -> &'static [&'static str] {
    BEHAVIOUR_TAGS
}
