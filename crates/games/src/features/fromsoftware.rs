//! P14 pure policy surface; see `docs/research/game-family-fromsoftware.md`.

use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

pub type Revision = [u8; 32];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    DarkSoulsPtde,
    DarkSoulsRemastered,
    DarkSoulsIi,
    DarkSoulsIiScholar,
    DarkSoulsIii,
    Sekiro,
    EldenRing,
    ArmoredCoreVi,
    Nightreign,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadRoute {
    Me3,
    Me2,
    Loose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitlePolicy {
    pub app: u32,
    pub me3_game: Option<&'static str>,
    pub routes: &'static [LoadRoute],
    pub merge: bool,
}

pub fn title_policy(_game: Game) -> TitlePolicy {
    TitlePolicy {
        app: 0,
        me3_game: None,
        routes: &[],
        merge: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Unreviewed,
    DestinationCollision,
    InvalidDllSelection,
    WrongVariant,
    StaleVariant,
    MissingDlc,
    UnsupportedRoute,
    OfflineReviewRequired,
    MissingComponent,
    ComponentMismatch,
    ProfileMismatch,
    ProxyMismatch,
    HostAccess,
    LooseLoadingUnproved,
    UnsupportedMerge,
    BaselineChanged,
    ForeignRegulation,
    UnverifiedRegulation,
    TooFewContributors,
    UnownedRun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Asset,
    Regulation,
    NativeDll,
    ProxyDll,
    DllSidecar,
    ProxyCandidate,
    ProxySidecar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DllRoute {
    Native,
    Proxy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DllSelection<'a> {
    pub members: &'a [usize],
    pub route: DllRoute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub source: usize,
    pub role: MemberRole,
    pub path: RelativePath,
}

pub fn classify_members(
    _game: Game,
    _members: &[RelativePath],
    _dlls: Option<DllSelection<'_>>,
) -> Result<Vec<Placement>, Refusal> {
    Err(Refusal::Unreviewed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Architecture {
    X86,
    X64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    NativeWindows,
    SteamProton,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantEvidence<'a> {
    pub game: Game,
    pub app: Option<u32>,
    pub runtime: Runtime,
    pub executable: RelativePath,
    pub architecture: Architecture,
    pub build: Revision,
    pub dlc: &'a [u32],
    pub installation: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub struct CheckedVariant {
    _private: (),
}

pub fn gate_variant(
    _reviewed: &VariantEvidence<'_>,
    _current: &VariantEvidence<'_>,
    _required_dlc: Option<u32>,
) -> Result<CheckedVariant, Refusal> {
    Err(Refusal::Unreviewed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileScope {
    pub installation: u64,
    pub profile: u64,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileBinding {
    pub scope: ProfileScope,
    pub game: Game,
    pub route: LoadRoute,
    pub runtime: Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProxyBinding {
    pub scope: ProfileScope,
    pub game: Game,
    pub runtime: Runtime,
    pub reviewed_revision: Revision,
    pub current_revision: Revision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchMode {
    ReviewedOffline,
    Online,
    Protected,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentKind {
    Me3Cli,
    Me3Launcher,
    Me3Host,
    Me2Launcher,
    Me2Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Component<'a> {
    pub kind: ComponentKind,
    pub release: &'a str,
    pub architecture: Architecture,
    pub runtime: Runtime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaunchEvidence<'a> {
    pub route: LoadRoute,
    pub mode: LaunchMode,
    pub release: Option<&'a str>,
    pub components: &'a [Component<'a>],
    pub profile: Option<ProfileBinding>,
    pub proxy: Option<ProxyBinding>,
    pub host_access: bool,
    pub active_loose: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchIntent {
    pub scope: ProfileScope,
    pub game: Game,
    pub executable: RelativePath,
    pub build: Revision,
    pub route: LoadRoute,
    pub runtime: Runtime,
    pub proxy_revision: Option<Revision>,
}

pub fn loader_readiness(
    _variant: &CheckedVariant,
    _scope: ProfileScope,
    _evidence: LaunchEvidence<'_>,
) -> Result<LaunchIntent, Refusal> {
    Err(Refusal::Unreviewed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VanillaBasis {
    pub game: Game,
    pub param_version: u32,
    pub schema: Revision,
    pub revision: Revision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamOp<'a> {
    SetField(&'a str, &'a str),
    SetRow(&'a [(&'a str, &'a str)]),
    DeleteRow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamDelta<'a> {
    pub table: &'a str,
    pub row: i64,
    pub op: ParamOp<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegulationSource<'a> {
    pub id: u64,
    pub enabled: bool,
    pub generated: bool,
    pub basis: VanillaBasis,
    pub edits: &'a [ParamDelta<'a>],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamConflict<'a> {
    pub table: &'a str,
    pub row: i64,
    pub field: Option<&'a str>,
    pub prior: u64,
    pub winner: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergePlan<'a> {
    pub basis: VanillaBasis,
    pub edits: Vec<(u64, ParamDelta<'a>)>,
    pub conflicts: Vec<ParamConflict<'a>>,
}

pub fn plan_regulation_merge<'a>(
    _reviewed: VanillaBasis,
    _current: VanillaBasis,
    _historical: &[VanillaBasis],
    _low_to_high: &[RegulationSource<'a>],
) -> Result<MergePlan<'a>, Refusal> {
    Err(Refusal::Unreviewed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRuntime {
    WindowsSteam { app: u32 },
    SteamProton { app: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAccount<'a> {
    SteamId64(u64),
    BoundDirectory(&'a RelativePath),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UserRoots<'a> {
    pub runtime: SaveRuntime,
    pub roaming: Option<&'a Path>,
    pub documents: Option<&'a Path>,
    pub account: Option<SaveAccount<'a>>,
}

pub fn user_root_candidates(_game: Game, _roots: UserRoots<'_>) -> Vec<PathBuf> {
    Vec::new()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunScope {
    pub profile: ProfileScope,
    pub run: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunInventory<'a> {
    pub scope: RunScope,
    pub members: &'a [RelativePath],
}

pub fn plan_runtime_capture(
    _scope: RunScope,
    _owned_private_view: bool,
    _output: &RelativePath,
    _before: RunInventory<'_>,
    _after: RunInventory<'_>,
) -> Result<Vec<RelativePath>, Refusal> {
    Err(Refusal::Unreviewed)
}
