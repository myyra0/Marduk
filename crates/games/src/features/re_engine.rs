//! Pure RE Engine family policy. The caller owns admission, review and effects.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

use crate::features::layout::{LayoutError, LayoutMapping, MappedLayout};

/// REFramework keeps its persistent settings in a fixed file name, independent
/// of the title.
const FRAMEWORK_CONFIG: &str = "re2_fw_config.txt";

/// The framework directory and the autorun directory below it share one
/// portable spelling for every routed script.
const FRAMEWORK_DIRECTORY: &str = "reframework";
const AUTORUN_DIRECTORY: &str = "autorun";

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

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn ends_with_ascii(name: &str, suffix: &str) -> bool {
    name.len() >= suffix.len() && same_ascii(&name[name.len() - suffix.len()..], suffix)
}

/// The one reviewed destination for a standalone Lua script, preserving its
/// basename spelling. Callers decide which input shape the rule applies to.
fn loose_lua_route(name: &str) -> Option<String> {
    ends_with_ascii(name, ".lua")
        .then(|| format!("{FRAMEWORK_DIRECTORY}/{AUTORUN_DIRECTORY}/{name}"))
}

fn canonical(path: &RelativePath) -> String {
    path.as_str().to_ascii_lowercase()
}

/// Require a reviewed build whose flavour and edition the title policy admits,
/// and independent evidence for any explicitly required DLC.
pub fn gate_variant(
    policy: &TitlePolicy,
    required: VariantRequirement,
    build: Option<Build>,
    reviewed_dlc: &[u32],
) -> Result<(), Refusal> {
    let Some(build) = build else {
        return Err(Refusal::UnreviewedBuild);
    };
    if !policy.editions.contains(&build.edition) || !policy.flavors.contains(&build.flavor) {
        return Err(Refusal::WrongVariant);
    }
    if build.edition != required.edition {
        return Err(Refusal::WrongVariant);
    }
    if required.flavor.is_some_and(|flavor| flavor != build.flavor) {
        return Err(Refusal::WrongVariant);
    }
    if required.dlc.is_some_and(|dlc| !reviewed_dlc.contains(&dlc)) {
        return Err(Refusal::MissingDlc);
    }
    Ok(())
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

/// The member path below the selected package root, preserving its spelling.
fn below_root<'a>(root: &RelativePath, member: &'a str) -> Option<&'a str> {
    let root = root.as_str();
    let rest = member.get(..root.len())?;
    if !same_ascii(rest, root) {
        return None;
    }
    let tail = &member[root.len()..];
    tail.strip_prefix('/').filter(|tail| !tail.is_empty())
}

/// `None` selects the package root. A placement is a relative candidate, not
/// permission to write or a claim about file bytes.
pub fn classify_member(
    policy: &TitlePolicy,
    selected_root: Option<&RelativePath>,
    member: &RelativePath,
) -> Option<Placement> {
    let relative = match selected_root {
        Some(root) => below_root(root, member.as_str())?,
        None => member.as_str(),
    };
    let mut components = relative.split('/');
    let first = components.next()?;
    let rest: Vec<&str> = components.collect();
    let root_level = rest.is_empty();

    let (destination, role) = if same_ascii(first, "natives") {
        (relative.to_owned(), MemberRole::Native)
    } else if same_ascii(first, "reframework") {
        (relative.to_owned(), MemberRole::Framework)
    } else if root_level && same_ascii(first, "dinput8.dll") {
        ("dinput8.dll".to_owned(), MemberRole::Proxy)
    } else if root_level
        && policy.loose_lua
        && let Some(destination) = loose_lua_route(first)
    {
        (destination, MemberRole::Framework)
    } else if root_level && ends_with_ascii(first, ".patch_metadata.json") {
        if policy.pak_mode != PakMode::FrameworkDirectory {
            return None;
        }
        (format!("pak_mods/{first}"), MemberRole::PakMetadata)
    } else if root_level && ends_with_ascii(first, ".json") && policy.loose_quest_json {
        (format!("reframework/quests/{first}"), MemberRole::Framework)
    } else if !root_level && same_ascii(first, "quests") && policy.loose_quest_json {
        (
            format!("reframework/quests/{}", rest.join("/")),
            MemberRole::Framework,
        )
    } else if root_level
        && ends_with_ascii(first, ".pak")
        && policy.pak_mode == PakMode::FrameworkDirectory
    {
        (
            format!("pak_mods/{}", pak_name(first)),
            MemberRole::FrameworkPak,
        )
    } else if root_level && policy.pak_mode == PakMode::NativePatch && is_native_patch_name(first) {
        (first.to_owned(), MemberRole::NativePatchPak)
    } else if !root_level
        && policy.pak_mode == PakMode::FrameworkDirectory
        && same_ascii(first, "pak_mods")
    {
        let name = *rest.last()?;
        if ends_with_ascii(name, ".patch_metadata.json") {
            (relative.to_owned(), MemberRole::PakMetadata)
        } else if ends_with_ascii(name, ".pak") {
            let mut destination = relative.to_owned();
            destination.truncate(destination.len() - name.len());
            destination.push_str(&pak_name(name));
            (destination, MemberRole::FrameworkPak)
        } else {
            return None;
        }
    } else {
        return None;
    };

    Some(Placement {
        source: member.clone(),
        path: RelativePath::parse(&destination).ok()?,
        role,
    })
}

/// Retarget an original archive-root Lua script for a title that opts into the
/// loose Lua policy. A path that only became root-level through generic
/// stripping stays where the generic rules put it.
pub(crate) fn route_loose_lua(
    entries: &[RelativePath],
    mut layout: MappedLayout,
) -> Result<MappedLayout, LayoutError> {
    let mut routed = HashSet::new();
    let mut basenames = HashSet::new();
    for (source, entry) in entries.iter().enumerate() {
        let Some(name) = archive_root_file(entry.as_str()) else {
            continue;
        };
        let Some(destination) = loose_lua_route(name) else {
            continue;
        };
        let target = RelativePath::parse(&destination).map_err(|_| LayoutError::InvalidPath)?;
        let file = layout
            .files
            .get_mut(source)
            .ok_or(LayoutError::InvalidPath)?;
        file.target = target;
        routed.insert(source);
        if !basenames.insert(name.to_ascii_lowercase()) {
            return Err(LayoutError::InvalidPath);
        }
    }
    if routed.is_empty() {
        return Ok(layout);
    }
    validate_routed_claims(&layout, &routed, &basenames)?;
    layout.mapping = LayoutMapping::ReframeworkLua;
    Ok(layout)
}

/// The only component of an archive-root entry, or `None` for a nested path.
fn archive_root_file(entry: &str) -> Option<&str> {
    let mut components = entry.split('/');
    let name = components.next()?;
    components.next().is_none().then_some(name)
}

/// Validate only the claims the route adds. The generic mapper already proved
/// the untouched tree; here the routed directory must keep one portable
/// spelling and a moved basename must not be claimed by another output.
fn validate_routed_claims(
    layout: &MappedLayout,
    routed: &HashSet<usize>,
    basenames: &HashSet<String>,
) -> Result<(), LayoutError> {
    for file in &layout.files {
        if routed.contains(&file.source) {
            continue;
        }
        let mut components = file.target.as_str().split('/');
        let Some(first) = components.next() else {
            return Err(LayoutError::InvalidPath);
        };
        if !first.eq_ignore_ascii_case(FRAMEWORK_DIRECTORY) {
            continue;
        }
        if first != FRAMEWORK_DIRECTORY {
            return Err(LayoutError::InvalidPath);
        }
        let Some(second) = components.next() else {
            // A file occupies the framework directory the route needs.
            return Err(LayoutError::InvalidPath);
        };
        if !second.eq_ignore_ascii_case(AUTORUN_DIRECTORY) {
            continue;
        }
        if second != AUTORUN_DIRECTORY {
            return Err(LayoutError::InvalidPath);
        }
        let Some(name) = components.next() else {
            // A file occupies the autorun directory the route needs.
            return Err(LayoutError::InvalidPath);
        };
        if basenames.contains(&name.to_ascii_lowercase()) {
            return Err(LayoutError::InvalidPath);
        }
    }
    Ok(())
}

/// Keep the stem spelling and give the file the route's portable `.pak` suffix.
fn pak_name(name: &str) -> String {
    match name.rfind('.') {
        Some(index) => format!("{}.pak", &name[..index]),
        None => name.to_owned(),
    }
}

/// Numbered native patch slot names (`re_chunk_000.pak.patch_001.pak`), which
/// are inputs to the native patch route, not a free slot to assign.
fn is_native_patch_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("re_chunk_") else {
        return false;
    };
    let Some((chunk, tail)) = rest.split_once(".pak") else {
        return false;
    };
    if chunk.is_empty() || !chunk.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    let Some(slot) = tail
        .strip_prefix(".patch_")
        .or_else(|| tail.strip_prefix(".sub_"))
    else {
        return false;
    };
    let Some((number, end)) = slot.split_once(".pak") else {
        return false;
    };
    end.is_empty() && !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeAsset {
    pub path: RelativePath,
    pub convert_tex: bool,
}

/// Derive a destination and any required conversion from a reviewed build.
pub fn remap_native(
    policy: &TitlePolicy,
    build: Option<Build>,
    source: &RelativePath,
) -> Result<NativeAsset, Refusal> {
    let Some(build) = build else {
        return Err(Refusal::UnreviewedBuild);
    };
    if !policy.editions.contains(&build.edition) || !policy.flavors.contains(&build.flavor) {
        return Err(Refusal::WrongVariant);
    }

    let mut components: Vec<String> = source.as_str().split('/').map(str::to_owned).collect();
    if !components
        .first()
        .is_some_and(|component| same_ascii(component, "natives"))
    {
        return Err(Refusal::WrongVariant);
    }
    components[0] = "natives".to_owned();

    let remap = policy.rt_remap && build.flavor == BuildFlavor::RayTracing;
    if remap {
        if let Some(second) = components.get_mut(1) {
            if same_ascii(second, "x64") {
                *second = "STM".to_owned();
            }
        }
    }

    let mut convert_tex = false;
    if remap {
        if let Some(last) = components.last_mut() {
            if ends_with_ascii(last, ".tex.10") {
                let stem = &last[..last.len() - ".tex.10".len()];
                *last = format!("{stem}.tex.34");
                convert_tex = true;
            }
        }
    }

    let path = RelativePath::parse(&components.join("/")).map_err(|_| Refusal::WrongVariant)?;
    Ok(NativeAsset { path, convert_tex })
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

fn is_pak_role(role: MemberRole) -> bool {
    matches!(role, MemberRole::FrameworkPak | MemberRole::NativePatchPak)
}

/// Use final destinations, after any build-specific remap. Later file
/// placements win a shared portable destination; ordered PAK inputs stay
/// separate, so a shared PAK destination is ambiguous instead of an override.
pub fn order_inputs(low_to_high: &[&[Placement]]) -> Result<OrderInputs, Refusal> {
    let mut files: Vec<OrderedMember> = Vec::new();
    let mut paks: Vec<OrderedMember> = Vec::new();

    for (package, placements) in low_to_high.iter().enumerate() {
        for placement in placements.iter() {
            let key = canonical(&placement.path);
            if is_pak_role(placement.role) {
                if paks
                    .iter()
                    .any(|member| canonical(&member.placement.path) == key)
                {
                    return Err(Refusal::AmbiguousDestination);
                }
                paks.push(OrderedMember {
                    package,
                    placement: placement.clone(),
                });
                continue;
            }
            if files
                .iter()
                .any(|member| member.package == package && canonical(&member.placement.path) == key)
            {
                return Err(Refusal::AmbiguousDestination);
            }
            match files
                .iter_mut()
                .find(|member| canonical(&member.placement.path) == key)
            {
                Some(existing) => {
                    existing.package = package;
                    existing.placement = placement.clone();
                }
                None => files.push(OrderedMember {
                    package,
                    placement: placement.clone(),
                }),
            }
        }
    }

    files.sort_by_key(|member| member.package);
    Ok(OrderInputs { files, paks })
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

fn inventory_refusal(archives: &[OriginalPak<'_>]) -> Option<Refusal> {
    if archives
        .iter()
        .any(|archive| archive.layout == PakLayout::Unsupported)
    {
        return Some(Refusal::UnsupportedArchive);
    }
    for (index, archive) in archives.iter().enumerate() {
        let key = canonical(&archive.path);
        if archives[..index]
            .iter()
            .any(|earlier| canonical(&earlier.path) == key)
        {
            return Some(Refusal::AmbiguousArchive);
        }
    }
    None
}

fn inventory_order<'a>(archives: &'a [OriginalPak<'a>]) -> Vec<&'a OriginalPak<'a>> {
    let mut ordered: Vec<&OriginalPak<'a>> = archives.iter().collect();
    ordered.sort_by(|left, right| {
        archive_rank(left.kind)
            .cmp(&archive_rank(right.kind))
            .then_with(|| canonical(&left.path).cmp(&canonical(&right.path)))
    });
    ordered
}

/// Patch slots descending, then the base archive, then DLC archives.
fn archive_rank(kind: PakKind) -> (u8, u32) {
    match kind {
        PakKind::Patch(index) => (0, u32::MAX - index),
        PakKind::Base => (1, 0),
        PakKind::Dlc => (2, 0),
    }
}

fn same_inventory(left: &[OriginalPak<'_>], right: &[OriginalPak<'_>]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut left = inventory_order(left);
    let mut right = inventory_order(right);
    left.sort_by_key(|archive| canonical(&archive.path));
    right.sort_by_key(|archive| canonical(&archive.path));

    left.iter().zip(right.iter()).all(|(left, right)| {
        canonical(&left.path) == canonical(&right.path)
            && left.kind == right.kind
            && left.revision == right.revision
            && left.layout == right.layout
            && left.entries.len() == right.entries.len()
            && left
                .entries
                .iter()
                .zip(right.entries.iter())
                .all(|(left_entry, right_entry)| {
                    canonical(&left_entry.asset) == canonical(&right_entry.asset)
                        && left_entry.hash_offset == right_entry.hash_offset
                })
    })
}

/// Describe the archive side of a private loose placement, without reading
/// archives, publishing files or constructing a rollback journal.
pub fn plan_invalidation(
    policy: &TitlePolicy,
    mode: LoadingMode,
    reviewed: InstallEvidence<'_>,
    current: InstallEvidence<'_>,
    placed: &[Placement],
    loader: Option<LoaderEvidence>,
) -> Result<InvalidationPlan, Refusal> {
    if !policy.loose_modes.contains(&mode) {
        return Err(Refusal::UnsupportedMode);
    }

    let natives: Vec<&Placement> = placed
        .iter()
        .filter(|placement| placement.role == MemberRole::Native)
        .collect();
    if natives.is_empty() {
        return Ok(InvalidationPlan {
            private_natives: Vec::new(),
            physical_archives: Vec::new(),
        });
    }

    let private_natives: Vec<RelativePath> = natives
        .iter()
        .map(|placement| placement.path.clone())
        .collect();

    match mode {
        LoadingMode::FrameworkLoose => {
            let Some(loader) = loader else {
                return Err(Refusal::LoaderNotReady);
            };
            if !loader.loose_files_enabled
                || reviewed.build != Some(loader.build)
                || current.build.is_some_and(|build| build != loader.build)
            {
                return Err(Refusal::LoaderNotReady);
            }
            Ok(InvalidationPlan {
                private_natives,
                physical_archives: Vec::new(),
            })
        }
        LoadingMode::Hybrid => {
            let Some(reviewed_build) = reviewed.build else {
                return Err(Refusal::UnreviewedBuild);
            };
            let Some(current_build) = current.build else {
                return Err(Refusal::UnreviewedBuild);
            };
            if !reviewed.complete || !current.complete {
                return Err(Refusal::IncompleteArchives);
            }
            if reviewed.archives.is_empty() {
                return Err(Refusal::IncompleteArchives);
            }
            if reviewed_build != current_build {
                return Err(Refusal::BuildDrift);
            }
            if let Some(refusal) =
                inventory_refusal(reviewed.archives).or_else(|| inventory_refusal(current.archives))
            {
                return Err(refusal);
            }
            if !same_inventory(reviewed.archives, current.archives) {
                return Err(Refusal::ArchiveDrift);
            }

            let mut physical_archives = Vec::new();
            for archive in inventory_order(reviewed.archives) {
                let mut hash_offsets = Vec::new();
                for entry in archive.entries {
                    if natives
                        .iter()
                        .any(|native| same_ascii(entry.asset.as_str(), native.path.as_str()))
                    {
                        hash_offsets.push(entry.hash_offset);
                    }
                }
                if !hash_offsets.is_empty() {
                    physical_archives.push(ArchiveEffect {
                        path: archive.path.clone(),
                        expected_revision: archive.revision,
                        hash_offsets,
                    });
                }
            }

            Ok(InvalidationPlan {
                private_natives,
                physical_archives,
            })
        }
    }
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

/// Only a single account component may be joined below the Microsoft `wgs`
/// directory; anything deeper is not a candidate.
fn single_component(path: &RelativePath) -> Option<&str> {
    let mut components = path.as_str().split('/');
    let only = components.next()?;
    components.next().is_none().then_some(only)
}

/// Candidate locations from explicit caller inputs. No probing, prefix or
/// account guessing, creation, or new save/config authority.
pub fn user_root_candidates(
    policy: &TitlePolicy,
    inputs: UserRootInputs<'_>,
) -> UserRootCandidates {
    let game_config = match (inputs.install, policy.game_config) {
        (Some(install), Some(config)) if install.is_absolute() => Some(install.join(config)),
        _ => None,
    };
    let framework_config = match inputs.framework_persistent {
        Some(directory) if directory.is_absolute() => Some(directory.join(FRAMEWORK_CONFIG)),
        _ => None,
    };

    let saves = match inputs.saves {
        Some(SaveSource::Steam { userdata, account }) if userdata.is_absolute() => {
            let remote = userdata
                .join(account.to_string())
                .join(policy.steam_app.to_string())
                .join("remote");
            match policy.steam_save {
                SteamSave::Remote => Some(SaveCandidate {
                    directory: remote,
                    extension: None,
                }),
                SteamSave::Win64 => Some(SaveCandidate {
                    directory: remote.join("win64_save"),
                    extension: None,
                }),
                SteamSave::Win64Bin => Some(SaveCandidate {
                    directory: remote.join("win64_save"),
                    extension: Some("bin"),
                }),
            }
        }
        Some(SaveSource::Microsoft {
            local_app_data,
            account,
        }) if local_app_data.is_absolute() => policy.microsoft_save.and_then(|microsoft| {
            let root = local_app_data
                .join("Packages")
                .join(microsoft.package)
                .join("SystemAppData")
                .join("wgs");
            if microsoft.account_subdir {
                let account = single_component(account?)?;
                Some(SaveCandidate {
                    directory: root.join(account),
                    extension: None,
                })
            } else {
                Some(SaveCandidate {
                    directory: root,
                    extension: None,
                })
            }
        }),
        _ => None,
    };

    UserRootCandidates {
        game_config,
        framework_config,
        saves,
    }
}
