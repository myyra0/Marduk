//! Unreal Engine family catalogue policy.
//!
//! Models package classification, loader readiness, variant gates, ordered
//! install intent and user roots for a reviewed title policy. It neither
//! inspects archives nor touches a game installation. See
//! `docs/research/game-family-unreal.md` for the evidence and residuals.

use std::path::PathBuf;

use marduk_core::targets::RelativePath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flavor {
    Ue4,
    Ue5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Steam,
    Epic,
    Microsoft,
    Standalone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Pak,
    IoStoreIndex,
    IoStorePayload,
    PakSignature,
    LogicPak,
    BlueprintAsset,
    Ue4ssScript,
    Ue4ssDll,
    LoaderProxy,
    LoaderRuntime,
    LoaderSettings,
    ControlList,
    EnabledMarker,
    ConfigIni,
    KeyMaterial,
    Movie,
    PluginDescriptor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassifiedMember {
    pub source: RelativePath,
    pub role: MemberRole,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageUnit {
    pub directory: Option<RelativePath>,
    pub stem: String,
    pub files: Vec<ClassifiedMember>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageIntent {
    Pak,
    Blueprint,
    Ue4ss,
    Loader,
    Config,
    Key,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassifiedPackage {
    pub intent: PackageIntent,
    pub members: Vec<ClassifiedMember>,
    pub units: Vec<PackageUnit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderRelease {
    V2,
    V3,
    V4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyLayout {
    None,
    Flat,
    Nested,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoaderIntent {
    Bootstrap,
    Script,
    Native,
    Blueprint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoaderPolicy {
    pub release: LoaderRelease,
    pub proxy: ProxyLayout,
    pub settings: bool,
    pub mod_root: &'static str,
    pub controls: bool,
    pub blueprint_subdirs: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlueprintEvidence {
    pub enabled: bool,
    pub actor_matches: bool,
    pub nested: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoaderEvidence {
    pub release: LoaderRelease,
    pub binary_revision: [u8; 32],
    pub proxy: Option<RelativePath>,
    pub runtime: Option<RelativePath>,
    pub settings: Option<RelativePath>,
    pub mod_root: Option<RelativePath>,
    pub controls: Option<RelativePath>,
    pub script: Option<RelativePath>,
    pub native: Option<RelativePath>,
    pub blueprint: Option<BlueprintEvidence>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoaderReadiness {
    pub proxy: Option<RelativePath>,
    pub runtime: RelativePath,
    pub settings: Option<RelativePath>,
    pub mod_root: RelativePath,
    pub controls: Option<RelativePath>,
    pub blueprint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantPolicy {
    pub shipping: &'static str,
    pub flavor: Flavor,
    pub store: Store,
    pub revision: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShippingBinary {
    pub relative_exe: RelativePath,
    pub flavor: Flavor,
    pub store: Store,
    pub revision: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveDepot {
    Documents(&'static str),
    Local(&'static str),
    SavedGames(&'static str),
    MicrosoftWgs(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserRootPolicy {
    pub project_config: Option<&'static str>,
    pub documents_config: Option<&'static str>,
    pub local_config: Option<&'static str>,
    pub saves: Option<SaveDepot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRootCandidates {
    pub project_config: Option<PathBuf>,
    pub documents_config: Option<PathBuf>,
    pub local_config: Option<PathBuf>,
    pub saves: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallRoots {
    pub install: PathBuf,
    pub project: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub local_app_data: Option<PathBuf>,
    pub saved_games: Option<PathBuf>,
    pub account: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanRoot {
    Project,
    Outer,
    Documents,
    LocalAppData,
    SavedGames,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedFile {
    pub package: usize,
    pub root: PlanRoot,
    pub destination: PathBuf,
    pub source: RelativePath,
    pub role: MemberRole,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallPlan {
    pub files: Vec<PlannedFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoPackageUnit,
    AmbiguousUnit,
    MixedUnit,
    IncompleteUnit,
    KeyPackage,
    InvalidMember,
    NoShippingBinary,
    WrongShipping,
    WrongFlavor,
    WrongStore,
    WrongRevision,
    MissingProxy,
    MissingRuntime,
    MissingSettings,
    MissingModRoot,
    MissingControls,
    MissingScript,
    MissingNative,
    MissingBlueprint,
    BlueprintNotEnabled,
    BlueprintMismatch,
    UnsupportedBlueprintLayout,
    UnsupportedProxy,
    UnknownRelease,
    MissingProject,
    NoPakRoot,
    NoBlueprintRoot,
    NoModsRoot,
    MissingDocuments,
    MissingLocalAppData,
    MissingSavedGames,
    MissingAccount,
    UnexpectedConfig,
    KeyDestination,
    LoaderMarkerInPlan,
    AmbiguousDestination,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitlePolicy {
    pub project: &'static str,
    pub variant: VariantPolicy,
    pub pak_root: Option<&'static str>,
    pub blueprint_root: Option<&'static str>,
    pub mods_root: Option<&'static str>,
    pub config_files: &'static [&'static str],
    pub user_roots: UserRootPolicy,
    pub loader: LoaderPolicy,
    pub loader_marker: &'static str,
    pub ordinal_paks: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallPolicy {
    pub pak_root: Option<&'static str>,
    pub blueprint_root: Option<&'static str>,
    pub mods_root: Option<&'static str>,
    pub config_files: &'static [&'static str],
    pub user_roots: UserRootPolicy,
    pub ordinal_paks: bool,
    pub loader_marker: &'static str,
}

pub fn classify_member(
    policy: &TitlePolicy,
    prefix: Option<&RelativePath>,
    source: &RelativePath,
) -> Option<ClassifiedMember> {
    let _ = (policy, prefix, source);
    None
}

pub fn classify_package(
    policy: &TitlePolicy,
    prefix: Option<&RelativePath>,
    entries: &[RelativePath],
) -> Result<ClassifiedPackage, Refusal> {
    let _ = (policy, prefix, entries);
    Err(Refusal::NoPackageUnit)
}

pub fn gate_variant(
    policy: &TitlePolicy,
    selected: Option<&ShippingBinary>,
) -> Result<(), Refusal> {
    let _ = (policy, selected);
    Err(Refusal::NoShippingBinary)
}

pub fn gate_loader(
    policy: &TitlePolicy,
    intent: LoaderIntent,
    evidence: Option<&LoaderEvidence>,
) -> Result<LoaderReadiness, Refusal> {
    let _ = (policy, intent, evidence);
    Err(Refusal::MissingRuntime)
}

pub fn user_root_candidates(
    policy: &UserRootPolicy,
    roots: &InstallRoots,
) -> Result<UserRootCandidates, Refusal> {
    let _ = (policy, roots);
    Ok(UserRootCandidates {
        project_config: None,
        documents_config: None,
        local_config: None,
        saves: None,
    })
}

pub fn plan_install(
    policy: &InstallPolicy,
    roots: &InstallRoots,
    packages: &[ClassifiedPackage],
) -> Result<InstallPlan, Refusal> {
    let _ = (policy, roots, packages);
    Ok(InstallPlan::default())
}
