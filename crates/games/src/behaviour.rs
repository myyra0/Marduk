//! Game behaviour plugs and socket capability metadata.
//!
//! Each plug is a stateless `'static` implementation of [`GameBehaviour`]
//! registered in [`BEHAVIOURS`]. Plugs translate socket metadata and archive
//! entries into capabilities, import plans, and deploy plans without touching
//! the filesystem or spawning OS processes.

use marduk_core::targets::{RelativePath, RootRole};

use crate::features::{
    bethesda::{OrderSource, PluginText},
    layout::{self, LayoutError, LayoutMapping, MappedFile},
    openmw,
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
        _socket: &SocketMeta<'_>,
    ) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
        Ok(BehaviourDeployPlan::default())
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
    let data_root = data_root_override.or(socket.data).unwrap_or(fallback_root);
    let mapped = layout::map_layout_named(entries, data_root)?;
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
    }
}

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
        base_capabilities(socket, "install", interner)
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
        let plugins = if self.modern {
            PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::Starred,
                OrderSource::Text,
            ))
        } else {
            PluginCapability::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Timestamps,
            ))
        };
        BehaviourCapabilities {
            plugins,
            archives: ArchiveCapability::Bsa,
            ..base_capabilities(socket, "Data", interner)
        }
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

struct FamilyAdapterBehaviour {
    tag: &'static str,
    default_data_root: &'static str,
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
        base_capabilities(socket, self.default_data_root, interner)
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
static RE_ENGINE_INVALIDATION: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "re_engine_invalidation",
    default_data_root: "install",
};
static RE_ENGINE_LOOSE: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "re_engine_loose",
    default_data_root: "install",
};
static BEPINEX: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "bepinex",
    default_data_root: "install",
};
static UE5: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "ue5",
    default_data_root: "install",
};
static FROMSOFTWARE_ME3: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "fromsoftware_me3",
    default_data_root: "install",
};
static LARIAN_BG3: FamilyAdapterBehaviour = FamilyAdapterBehaviour {
    tag: "larian_bg3",
    default_data_root: "install",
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
    "larian_bg3",
];

pub fn lookup_behaviour(tag: &str) -> Option<&'static dyn GameBehaviour> {
    BEHAVIOURS.iter().copied().find(|plug| plug.tag() == tag)
}

pub fn registered_behaviour_tags() -> &'static [&'static str] {
    BEHAVIOUR_TAGS
}
