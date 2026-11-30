//! Pure Larian package and mod-list policy. No installer or publication I/O.

use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Steam,
    Gog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Windows,
    Proton,
    DeckNative,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patch {
    Six,
    Seven,
    Eight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant<'a> {
    pub store: Store,
    pub runtime: Runtime,
    pub patch: Patch,
    pub build: &'a str,
    pub executable: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitlePolicy {
    pub variants: &'static [Variant<'static>],
    pub user_dir: &'static str,
    pub mods_dir: &'static str,
    pub data_dir: &'static str,
    pub profile_dir: &'static str,
    pub save_dir: &'static str,
    pub loose_dirs: &'static [&'static str],
    pub pak_versions: &'static [u32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserAnchor<'a> {
    WindowsLocalAppData(&'a Path),
    SteamProtonPrefix(&'a Path),
    DeckData(&'a Path),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRoots {
    pub root: PathBuf,
    pub mods: PathBuf,
    pub profile: PathBuf,
    pub modsettings: PathBuf,
    pub saves: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Pak,
    LooseData,
    ModSettings,
    ExtenderBootstrap,
    ExtenderConfig,
    Documentation,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub uuid: String,
    pub folder: String,
    pub name: String,
    pub md5: String,
    pub version64: i64,
    pub publish_handle: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakModule {
    pub description: Module,
    pub dependencies: Vec<String>,
    pub adventure: bool,
    pub extender_minimum: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PakContent {
    Module(PakModule),
    Override,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PakEvidence {
    Lspk { version: u32, content: PakContent },
    NotLspk,
    Unreadable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub path: RelativePath,
    pub pak: Option<PakEvidence>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRoot {
    GameInstall,
    UserData,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallRole {
    ListedPak,
    OverridePak,
    LooseData,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedFile {
    pub source: RelativePath,
    pub root: PlanRoot,
    pub destination: RelativePath,
    pub role: InstallRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallPlan {
    pub files: Vec<PlannedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileScope<'a> {
    pub variant: Variant<'a>,
    pub game_root: PathBuf,
    pub user_root: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderBaseline<'a> {
    pub scope: ProfileScope<'a>,
    pub version: [u32; 4],
    pub campaign: Module,
    pub builtins: Vec<String>,
    pub external_order: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PakOrigin {
    Managed,
    External,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedPak {
    /// Path relative to the reviewed user-data root, including its Mods prefix.
    pub path: RelativePath,
    pub evidence: PakEvidence,
    pub origin: PakOrigin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UuidType {
    FixedString,
    Guid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModSettings {
    pub target: PathBuf,
    pub version: [u32; 4],
    pub uuid_type: UuidType,
    pub mod_order: Option<Vec<String>>,
    pub modules: Vec<Module>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtenderLoader {
    Bg3se {
        bootstrap: RelativePath,
        effective_dwrite_override: bool,
    },
    Bg3le {
        library: PathBuf,
        effective_wrapper: Option<PathBuf>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtenderEvidence<'a> {
    /// Exact game variant for which the runtime evidence was obtained.
    pub variant: Variant<'a>,
    pub api: u32,
    pub loader: ExtenderLoader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unimplemented,
    UnsupportedVariant,
    VariantMismatch,
    WrongUserAnchor,
    OutsideSelection,
    UnsupportedLayout,
    UnverifiedPak,
    UnsupportedPakVersion,
    AmbiguousDestination,
    SharedModSettings,
    LoaderBoundary,
    MixedRoots,
    StaleScope,
    InvalidUuid,
    DuplicateUuid,
    MissingDependency,
    DependencyCycle,
    MissingExternalPak,
    InvalidCuratedOrder,
    MultipleAdventures,
    ExtenderNotReady,
}

pub fn gate_variant(
    _policy: &TitlePolicy,
    _reviewed: &Variant<'_>,
    _observed: Option<&Variant<'_>>,
) -> Result<(), Refusal> {
    Err(Refusal::Unimplemented)
}

pub fn resolve_user_roots(
    _policy: &TitlePolicy,
    _variant: &Variant<'_>,
    _anchor: UserAnchor<'_>,
) -> Result<UserRoots, Refusal> {
    Err(Refusal::Unimplemented)
}

pub fn classify_member(
    _policy: &TitlePolicy,
    _selection: Option<&RelativePath>,
    _path: &RelativePath,
) -> Result<MemberRole, Refusal> {
    Err(Refusal::Unimplemented)
}

pub fn plan_install(
    _policy: &TitlePolicy,
    _variant: &Variant<'_>,
    _selection: Option<&RelativePath>,
    _members: &[Member],
) -> Result<InstallPlan, Refusal> {
    Err(Refusal::Unimplemented)
}

/// Plan the selected profile's LSX from observed PAK winners and its reviewed baseline.
/// Managed inputs are low-to-high priority; a curated order can specify individual PAKs.
pub fn plan_modsettings(
    _policy: &TitlePolicy,
    _scope: &ProfileScope<'_>,
    _baseline: &OrderBaseline<'_>,
    _active_paks: &[PlacedPak],
    _curated_order: Option<&[RelativePath]>,
    _extender: Option<&ExtenderEvidence<'_>>,
) -> Result<ModSettings, Refusal> {
    Err(Refusal::Unimplemented)
}

pub fn check_extender(
    _variant: &Variant<'_>,
    _minimum_api: u32,
    _evidence: Option<&ExtenderEvidence<'_>>,
) -> Result<(), Refusal> {
    Err(Refusal::Unimplemented)
}
