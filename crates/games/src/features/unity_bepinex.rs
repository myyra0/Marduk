//! Pure P15 policy interface. The frozen oracle is `tests/unity_bepinex_family.rs`.

use marduk_core::targets::RelativePath;

pub type Revision = [u8; 32];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Game {
    Valheim,
    RiskOfRain2,
    LethalCompany,
    Inscryption,
    NivalisNights,
    GraveyardKeeper2,
    Subnautica,
    SubnauticaBelowZero,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Runtime {
    NativeWindows,
    NativeLinux,
    SteamProton,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Architecture {
    X86,
    X64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UnityBackend {
    Mono,
    Il2Cpp,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TitlePolicy {
    pub app: u32,
    pub windows_player: &'static str,
    pub linux_player: Option<&'static str>,
    pub extra_wrapper: Option<&'static str>,
    pub native_wrappers: &'static [&'static str],
    pub backend: UnityBackend,
}

pub fn title_policy(_game: Game) -> Option<TitlePolicy> {
    None
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Variant {
    pub game: Game,
    pub app: Option<u32>,
    pub player: RelativePath,
    pub backend: UnityBackend,
    pub architecture: Architecture,
    pub runtime: Runtime,
    pub build: Revision,
    pub installation: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct VariantReview<'a> {
    pub reviewed: &'a Variant,
    pub current: &'a Variant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    WrongVariant,
    StaleVariant,
    WrongScope,
    LoaderMismatch,
    LoaderIncomplete,
    ArtifactChanged,
    BootstrapNotReady,
    ProtectedMember,
    UnroutedMember,
    PathCollision,
    InvalidPackageId,
    UnownedOutput,
    Unimplemented,
}

pub fn gate_variant(_variant: VariantReview<'_>) -> Result<(), Refusal> {
    Err(Refusal::Unimplemented)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemberRole {
    Plugin,
    Patcher,
    Config,
    Core,
    MonoMod,
    Bootstrap,
    BackendSupport,
    Metadata,
    Unrouted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClassifiedMember {
    pub member: usize,
    pub role: MemberRole,
    pub destination: Option<RelativePath>,
}

/// Input members are regular files relative to the selected package root.
pub fn classify_members(_game: Game, _members: &[RelativePath]) -> Vec<ClassifiedMember> {
    Vec::new()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProfileScope {
    pub installation: u64,
    pub profile: u64,
    pub revision: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Distribution {
    Windows,
    Linux,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Bootstrap {
    NativeWrapper {
        wrapper: RelativePath,
        library: RelativePath,
    },
    WindowsProxy {
        proxy: RelativePath,
        config: RelativePath,
    },
}

/// Reviewed local payload and compatibility record, not repository metadata.
#[derive(Clone, Copy, Debug)]
pub struct LoaderRelease<'a> {
    pub name: &'a str,
    pub artifact: Revision,
    pub game: Game,
    pub build: Revision,
    pub backend: UnityBackend,
    pub architecture: Architecture,
    pub distribution: Distribution,
    pub bootstrap: &'a Bootstrap,
    pub entrypoint: &'a RelativePath,
    pub coreclr: Option<&'a RelativePath>,
    pub members: &'a [RelativePath],
}

/// Paths describe the effective, checked configuration inside this profile's view.
#[derive(Clone, Debug)]
pub struct LoaderObservation<'a> {
    pub scope: ProfileScope,
    pub release: &'a str,
    pub artifact: Revision,
    pub members: &'a [RelativePath],
    pub enabled: bool,
    pub effective_target: Option<&'a RelativePath>,
    pub effective_coreclr: Option<&'a RelativePath>,
    pub proton_proxy: Option<RelativePath>,
}

#[derive(Clone, Debug)]
pub struct LoaderRequest<'a> {
    pub approved: LoaderRelease<'a>,
    pub observed: LoaderObservation<'a>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoaderIntent {
    pub scope: ProfileScope,
    pub player: RelativePath,
    pub bootstrap: Bootstrap,
    pub entrypoint: RelativePath,
}

pub fn loader_readiness(
    _variant: VariantReview<'_>,
    _scope: ProfileScope,
    _loader: LoaderRequest<'_>,
) -> Result<LoaderIntent, Refusal> {
    Err(Refusal::Unimplemented)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageId<'a> {
    pub namespace: &'a str,
    pub name: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub enum PackageKind<'a> {
    LocalMod,
    Thunderstore(PackageId<'a>),
    Loader {
        approved: LoaderRelease<'a>,
        artifact: Revision,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlacementTarget {
    ProfileView,
    PrivateConfigSeed,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Placement {
    pub member: usize,
    pub target: PlacementTarget,
    pub destination: RelativePath,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InstallPlan {
    pub scope: ProfileScope,
    pub files: Vec<Placement>,
}

pub fn plan_install(
    _variant: VariantReview<'_>,
    _reviewed: ProfileScope,
    _current: ProfileScope,
    _kind: PackageKind<'_>,
    _members: &[RelativePath],
) -> Result<InstallPlan, Refusal> {
    Err(Refusal::Unimplemented)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackagePin<'a> {
    pub id: PackageId<'a>,
    pub version: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct SelectedPackage<'a> {
    pub package: PackagePin<'a>,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DependencyIssue<'a> {
    Missing(PackagePin<'a>),
    VersionMismatch {
        required: PackagePin<'a>,
        selected: &'a str,
    },
    Conflict(PackageId<'a>),
}

pub fn check_local_dependencies<'a>(
    _expected: ProfileScope,
    _selection: ProfileScope,
    _required: &[PackagePin<'a>],
    _selected: &[SelectedPackage<'a>],
) -> Result<Vec<DependencyIssue<'a>>, Refusal> {
    Err(Refusal::Unimplemented)
}

#[derive(Clone, Copy, Debug)]
pub enum UserRootContext<'a> {
    BepInEx(VariantReview<'a>),
    DaggerfallUnity { runtime: Runtime, portable: bool },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UserAnchor {
    Install,
    NativeXdgConfig,
    WindowsLocalLow,
    ProtonLocalLow(u32),
    SteamAccount,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserRootCandidate {
    pub anchor: UserAnchor,
    pub relative: RelativePath,
}

pub fn user_root_candidates(
    _context: UserRootContext<'_>,
) -> Result<Vec<UserRootCandidate>, Refusal> {
    Err(Refusal::Unimplemented)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunScope {
    pub profile: ProfileScope,
    pub run: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct RunInventory<'a> {
    pub run: RunScope,
    pub owned: bool,
    pub members: &'a [RelativePath],
}

pub fn plan_config_capture(
    _run: RunScope,
    _before: RunInventory<'_>,
    _after: RunInventory<'_>,
) -> Result<Vec<RelativePath>, Refusal> {
    Err(Refusal::Unimplemented)
}
