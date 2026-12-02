//! Game behaviour plugs and socket capability metadata.
//!
//! Each plug is a stateless `'static` implementation of [`GameBehaviour`]
//! registered in [`BEHAVIOURS`]. Plugs translate socket metadata and archive
//! entries into capabilities, import plans, and deploy plans without touching
//! the filesystem or spawning OS processes.

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, RootRole, portable_name_conflict};

use crate::features::{
    bethesda::{OrderSource, PluginText},
    layout::{self, LayoutError, LayoutMapping, MappedFile},
    openmw, re_engine, unity_bepinex,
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
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BehaviourDeployPlan {
    pub transforms: Vec<TransformedPayload>,
    pub file_writes: Vec<FileWrite>,
    pub binary_patches: Vec<BinaryPatch>,
    pub route_overrides: Vec<(RelativePath, RootRole, RelativePath)>,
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
    pub placed_files: &'a [DeployInputFile<'a>],
    pub pak_archives: &'a [PakHeaderInput<'a>],
}

impl<'a> DeployContext<'a> {
    pub fn new(socket: SocketMeta<'a>) -> Self {
        Self {
            socket,
            appmanifest_acf: None,
            placed_files: &[],
            pak_archives: &[],
        }
    }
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

    fn plan_bundle_import(
        &self,
        _socket: &SocketMeta<'_>,
        _entries: &[RelativePath],
        _modinfos: &[(&str, &[u8])],
        _data_root_override: Option<&str>,
    ) -> Option<Result<ImportOutcome, LayoutError>> {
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

fn apply_retarget(
    entries: &[RelativePath],
    mut outcome: ImportOutcome,
    label: LayoutMapping,
    retarget: fn(&[RelativePath]) -> Result<Vec<(usize, RelativePath)>, LayoutError>,
) -> Result<ImportOutcome, LayoutError> {
    if outcome.mapping != LayoutMapping::None {
        return Ok(outcome);
    }
    let updates = retarget(entries)?;
    let mut changed = false;
    let mut seen = HashSet::with_capacity(updates.len());
    for (source, target) in updates {
        if !seen.insert(source) {
            return Err(LayoutError::InvalidPath);
        }
        let file = outcome
            .files
            .iter_mut()
            .find(|file| file.source == source)
            .ok_or(LayoutError::InvalidPath)?;
        if file.target != target {
            file.target = target;
            changed = true;
        }
    }
    if !changed {
        return Ok(outcome);
    }
    let mut exact = HashSet::with_capacity(outcome.files.len());
    if outcome
        .files
        .iter()
        .any(|file| !exact.insert(file.target.as_str()))
    {
        return Err(LayoutError::InvalidPath);
    }
    portable_name_conflict(
        outcome
            .files
            .iter()
            .map(|file| (file.source, file.target.as_str(), false)),
    )
    .map_err(|_| LayoutError::InvalidPath)?;
    outcome.mapping = label;
    Ok(outcome)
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
    }
}

const PLAIN_FILES_NO_LAUNCH: &[&str] = &[
    "Bloons_TD6",
    "Green_Hell",
    "Infection_Free_Zone",
    "Monster_Hunter_World",
    "NieR__Automata",
    "Schedule_1",
    "Tainted_Grail_The_Fall_of_Avalon",
    "The_Witcher",
    "Ultrakill",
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

const STARFIELD_INIS: &[&str] = &["StarfieldPrefs.ini", "StarfieldCustom.ini"];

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
        let mut caps = BehaviourCapabilities {
            deploy: DeployCapability::None,
            launch: LaunchCapability::None,
            ..base_capabilities(socket, "install", interner)
        };
        if socket.id == "starfield" {
            caps.plugins = PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::Starred,
                OrderSource::Text,
            ));
            caps.settings = SettingsCapability::Ini(STARFIELD_INIS);
            caps.settings_directory = "Starfield";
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

const FO_INIS: &[&str] = &["Fallout.ini", "FalloutPrefs.ini", "FalloutCustom.ini"];
const FO4_INIS: &[&str] = &["Fallout4.ini", "Fallout4Prefs.ini", "Fallout4Custom.ini"];
const SKYRIM_LE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini"];
const SKYRIM_SE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"];
const SKYRIM_VR_INIS: &[&str] = &["SkyrimVR.ini", "SkyrimPrefs.ini"];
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
            "morrowind" => PluginCapability::None,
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
            "skyrim_se" => (
                SettingsCapability::Ini(SKYRIM_SE_INIS),
                "Skyrim Special Edition",
            ),
            "skyrimvr" => (SettingsCapability::Ini(SKYRIM_VR_INIS), "Skyrim VR"),
            "fallout3" | "fallout3goty" => (SettingsCapability::Ini(FO_INIS), "Fallout3"),
            "falloutnv" => (SettingsCapability::Ini(FO_INIS), "FalloutNV"),
            "fallout4" => (SettingsCapability::Ini(FO4_INIS), "Fallout4"),
            "fallout4vr" => (SettingsCapability::Ini(FO4_INIS), "Fallout4VR"),
            _ => (SettingsCapability::None, ""),
        };
        caps.archives = match socket.id {
            "morrowind" | "oblivion" | "nehrim" => ArchiveCapability::None,
            "fallout4" | "fallout4vr" => ArchiveCapability::Ba2Only,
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
        import_via_layout(entries, socket, data_root_override, "Data")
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
        caps
    }

    fn plan_import(
        &self,
        socket: &SocketMeta<'_>,
        entries: &[RelativePath],
        data_root_override: Option<&str>,
    ) -> Result<ImportOutcome, LayoutError> {
        let outcome = import_via_layout(entries, socket, data_root_override, "install")?;
        if matches!(socket.id, "riskofrain2" | "Lethal_Company") {
            apply_retarget(
                entries,
                outcome,
                LayoutMapping::FamilyLayout,
                unity_bepinex::route_explicit_plugins,
            )
        } else {
            Ok(outcome)
        }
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
        import_via_layout(entries, socket, data_root_override, "install")
    }
}

struct FamilyAdapterBehaviour {
    tag: &'static str,
    default_data_root: &'static str,
    in_root_launch: bool,
}

impl GameBehaviour for FamilyAdapterBehaviour {
    fn tag(&self) -> &'static str {
        self.tag
    }

    fn capabilities(
        &self,
        socket: &SocketMeta<'_>,
        interner: &mut dyn FnMut(&str) -> &'static str,
    ) -> BehaviourCapabilities {
        let mut caps = base_capabilities(socket, self.default_data_root, interner);
        if !self.in_root_launch {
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
        import_via_layout(entries, socket, data_root_override, self.default_data_root)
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
static FROMSOFTWARE_ME3: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "fromsoftware_me3",
    default_data_root: "install",
    in_root_launch: false,
};
static FROMSOFTWARE_LOOSE: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "fromsoftware_loose",
    default_data_root: "install",
    in_root_launch: true,
};
static LARIAN_BG3: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "larian_bg3",
    default_data_root: "install",
    in_root_launch: true,
};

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
