//! Pure RE Engine family policy. The caller owns admission, review and effects.

use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Retail,
    Demo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildFlavor {
    Standard,
    RayTracing,
    NonRayTracing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Build {
    pub flavor: BuildFlavor,
    pub edition: Edition,
    pub fingerprint: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantRequirement {
    pub edition: Edition,
    pub flavor: Option<BuildFlavor>,
    /// A reviewed content/entitlement ID, not part of install identity.
    pub dlc: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadingMode {
    Hybrid,
    FrameworkLoose,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PakMode {
    Unsupported,
    NativePatch,
    FrameworkDirectory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteamSave {
    Remote,
    Win64,
    Win64Bin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MicrosoftSave {
    pub package: &'static str,
    pub account_subdir: bool,
}

pub struct TitlePolicy {
    pub editions: &'static [Edition],
    pub flavors: &'static [BuildFlavor],
    pub rt_remap: bool,
    pub loose_modes: &'static [LoadingMode],
    pub pak_mode: PakMode,
    pub loose_lua: bool,
    pub loose_quest_json: bool,
    pub steam_app: u32,
    pub steam_save: SteamSave,
    pub microsoft_save: Option<MicrosoftSave>,
    pub game_config: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    UnreviewedBuild,
    WrongVariant,
    MissingDlc,
    AmbiguousDestination,
    UnsupportedMode,
    BuildDrift,
    ArchiveDrift,
    IncompleteArchives,
    UnsupportedArchive,
    AmbiguousArchive,
    LoaderNotReady,
}

pub fn gate_variant(
    _policy: &TitlePolicy,
    _required: VariantRequirement,
    _build: Option<Build>,
    _reviewed_dlc: &[u32],
) -> Result<(), Refusal> {
    Err(Refusal::UnreviewedBuild)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberRole {
    Native,
    Framework,
    Proxy,
    NativePatchPak,
    FrameworkPak,
    PakMetadata,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub source: RelativePath,
    pub path: RelativePath,
    pub role: MemberRole,
}

/// `None` selects the package root. A placement is a relative candidate, not
/// permission to write or a claim about file bytes.
pub fn classify_member(
    _policy: &TitlePolicy,
    _selected_root: Option<&RelativePath>,
    _member: &RelativePath,
) -> Option<Placement> {
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAsset {
    pub path: RelativePath,
    pub convert_tex: bool,
}

/// Derive a destination and any required conversion from a reviewed build.
pub fn remap_native(
    _policy: &TitlePolicy,
    _build: Option<Build>,
    _source: &RelativePath,
) -> Result<NativeAsset, Refusal> {
    Err(Refusal::UnreviewedBuild)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderedMember {
    /// Index into the supplied low-to-high package list.
    pub package: usize,
    pub placement: Placement,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrderInputs {
    pub files: Vec<OrderedMember>,
    pub paks: Vec<OrderedMember>,
}

/// Use final destinations, after any build-specific remap.
pub fn order_inputs(_low_to_high: &[&[Placement]]) -> Result<OrderInputs, Refusal> {
    Err(Refusal::AmbiguousDestination)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PakKind {
    Base,
    Patch(u32),
    Dlc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PakLayout {
    V2,
    V4,
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakEntry {
    pub asset: RelativePath,
    pub hash_offset: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OriginalPak<'a> {
    pub path: RelativePath,
    pub kind: PakKind,
    pub revision: [u8; 32],
    pub layout: PakLayout,
    /// Entries resolved by scoped archive review, not paths asserted by a mod.
    pub entries: &'a [PakEntry],
}

#[derive(Clone, Copy, Debug)]
pub struct InstallEvidence<'a> {
    pub build: Option<Build>,
    pub complete: bool,
    pub archives: &'a [OriginalPak<'a>],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoaderEvidence {
    pub build: Build,
    pub loose_files_enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArchiveEffect {
    pub path: RelativePath,
    pub expected_revision: [u8; 32],
    pub hash_offsets: Vec<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidationPlan {
    pub private_natives: Vec<RelativePath>,
    pub physical_archives: Vec<ArchiveEffect>,
}

/// Describe the archive side of a private loose placement, without reading
/// archives, publishing files or constructing a rollback journal.
pub fn plan_invalidation(
    _policy: &TitlePolicy,
    _mode: LoadingMode,
    _reviewed: InstallEvidence<'_>,
    _current: InstallEvidence<'_>,
    _placed: &[Placement],
    _loader: Option<LoaderEvidence>,
) -> Result<InvalidationPlan, Refusal> {
    Err(Refusal::UnreviewedBuild)
}

#[derive(Clone, Copy, Debug)]
pub enum SaveSource<'a> {
    Steam {
        userdata: &'a Path,
        account: u32,
    },
    Microsoft {
        local_app_data: &'a Path,
        account: Option<&'a RelativePath>,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct UserRootInputs<'a> {
    pub install: Option<&'a Path>,
    pub framework_persistent: Option<&'a Path>,
    pub saves: Option<SaveSource<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveCandidate {
    pub directory: PathBuf,
    pub extension: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRootCandidates {
    pub game_config: Option<PathBuf>,
    pub framework_config: Option<PathBuf>,
    pub saves: Option<SaveCandidate>,
}

pub fn user_root_candidates(
    _policy: &TitlePolicy,
    _inputs: UserRootInputs<'_>,
) -> UserRootCandidates {
    UserRootCandidates {
        game_config: None,
        framework_config: None,
        saves: None,
    }
}
