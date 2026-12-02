//! Unreal Engine family catalogue policy.
//!
//! Models package classification, loader readiness, variant gates, ordered
//! install intent and user roots for a reviewed title policy. It neither
//! inspects archives nor touches a game installation. See
//! `docs/research/game-family-unreal.md` for the evidence and residuals.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use marduk_core::targets::{RelativePath, RootRole, portable_name_conflict};

use crate::behaviour::{
    BehaviourBlocker, BehaviourDeployPlan, DeployContext, ImportOutcome, SocketMeta,
};
use crate::features::layout::{LayoutError, LayoutMapping, MappedFile};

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
    /// Archive directory selected as the package root. Classification and
    /// destinations are relative to it; `members` keep the full source path.
    pub root: Option<RelativePath>,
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
    MixedLanes,
    SharedControl,
    InvalidAccount,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lane {
    Pak,
    Logic,
    Loader,
    Script,
    Config,
    Unrouted,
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

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn basename(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, extension)| extension)
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

fn has_component(path: &str, expected: &str) -> bool {
    path.split('/')
        .any(|component| same_ascii(component, expected))
}

fn starts_with_path(path: &str, prefix: &str) -> bool {
    let mut path = path.split('/');
    prefix
        .split('/')
        .all(|component| path.next().is_some_and(|next| same_ascii(next, component)))
}

/// Remainder of `path` after `prefix` components, preserving the original
/// spelling. The caller must have checked that `path` starts with `prefix`.
fn path_remainder<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    if !starts_with_path(path, prefix) {
        return None;
    }
    let components = prefix.split('/').count();
    path.splitn(components + 1, '/').nth(components)
}

/// Selected-root-relative spelling of a source path.
fn route_after<'a>(path: &'a str, root: Option<&RelativePath>) -> &'a str {
    match root {
        Some(root) => path_remainder(path, root.as_str()).unwrap_or(""),
        None => path,
    }
}

/// `path` has exactly `directory` as its parent component.
fn parent_is(path: &str, directory: &str) -> bool {
    path.split('/')
        .rev()
        .nth(1)
        .is_some_and(|parent| same_ascii(parent, directory))
}

fn lane_for_member(role: MemberRole, loader_present: bool) -> Option<Lane> {
    match role {
        MemberRole::LoaderProxy | MemberRole::LoaderRuntime | MemberRole::LoaderSettings => {
            Some(Lane::Loader)
        }
        MemberRole::ControlList => Some(if loader_present {
            Lane::Loader
        } else {
            Lane::Script
        }),
        MemberRole::BlueprintAsset => Some(Lane::Logic),
        MemberRole::Ue4ssScript | MemberRole::Ue4ssDll | MemberRole::EnabledMarker => {
            Some(Lane::Script)
        }
        MemberRole::ConfigIni => Some(Lane::Config),
        MemberRole::Movie | MemberRole::PluginDescriptor => Some(Lane::Unrouted),
        _ => None,
    }
}

fn push_lane(lanes: &mut Vec<Lane>, lane: Lane) {
    if !lanes.contains(&lane) {
        lanes.push(lane);
    }
}

const PROXY_LIBRARIES: &[&str] = &[
    "dwmapi.dll",
    "dxgi.dll",
    "dinput8.dll",
    "dsound.dll",
    "version.dll",
    "winhttp.dll",
    "wininet.dll",
    "winmm.dll",
    "xinput1_3.dll",
];

fn is_binary_directory(path: &str) -> bool {
    path.split('/').rev().nth(1).is_some_and(|directory| {
        ["win32", "win64", "wingdk"]
            .iter()
            .any(|candidate| same_ascii(directory, candidate))
    })
}

fn shipping_directory(shipping: &str) -> &str {
    shipping
        .rsplit_once('/')
        .map_or("", |(directory, _)| directory)
}

fn join_path(base: &str, tail: &str) -> String {
    if base.is_empty() {
        tail.to_owned()
    } else {
        format!("{base}/{tail}")
    }
}

/// Loader mod root as expressed by the policy is project-relative
/// (`Binaries/<platform>/...`); readiness wants the part beside the shipping
/// binary.
fn mod_root_tail(mod_root: &str) -> &str {
    let mut parts = mod_root.splitn(3, '/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(binaries), Some(platform), Some(rest))
            if same_ascii(binaries, "Binaries")
                && ["Win64", "Win32", "WinGDK"]
                    .iter()
                    .any(|candidate| same_ascii(platform, candidate)) =>
        {
            rest
        }
        _ => mod_root,
    }
}

pub fn classify_member(
    policy: &TitlePolicy,
    prefix: Option<&RelativePath>,
    source: &RelativePath,
) -> Option<ClassifiedMember> {
    let text = source.as_str();
    if prefix.is_some_and(|prefix| !starts_with_path(text, prefix.as_str())) {
        return None;
    }
    // Classification sees the selected-root-relative layout; `source` keeps
    // the archive path for lookup.
    let routed = route_after(text, prefix);

    let name = basename(routed);
    let lower = name.to_ascii_lowercase();

    let role = if same_ascii(name, "Crypto.json") || lower.ends_with(".key") {
        MemberRole::KeyMaterial
    } else if same_ascii(name, "UE4SS-settings.ini") {
        MemberRole::LoaderSettings
    } else if same_ascii(name, "UE4SS.dll") {
        MemberRole::LoaderRuntime
    } else if same_ascii(name, "mods.txt") {
        MemberRole::ControlList
    } else if same_ascii(name, "enabled.txt") {
        MemberRole::EnabledMarker
    } else if policy
        .config_files
        .iter()
        .any(|config| same_ascii(config, name))
    {
        MemberRole::ConfigIni
    } else if is_binary_directory(routed)
        && PROXY_LIBRARIES.iter().any(|proxy| same_ascii(proxy, name))
    {
        MemberRole::LoaderProxy
    } else {
        match extension(name).map(str::to_ascii_lowercase).as_deref() {
            Some("emov") => MemberRole::Movie,
            Some("uplugin") => MemberRole::PluginDescriptor,
            Some("umap" | "uasset") => MemberRole::BlueprintAsset,
            Some("pak") if has_component(routed, "LogicMods") => MemberRole::LogicPak,
            Some("pak") => MemberRole::Pak,
            Some("sig") => MemberRole::PakSignature,
            Some("utoc") => MemberRole::IoStoreIndex,
            Some("ucas") => MemberRole::IoStorePayload,
            Some("lua") if parent_is(routed, "Scripts") => MemberRole::Ue4ssScript,
            Some("dll") if parent_is(routed, "dlls") => MemberRole::Ue4ssDll,
            _ => return None,
        }
    };

    Some(ClassifiedMember {
        source: source.clone(),
        role,
    })
}

fn unit_key(source: &str) -> String {
    let (directory, name) = source
        .rsplit_once('/')
        .map_or(("", source), |(directory, name)| (directory, name));
    format!(
        "{}\u{1f}{}",
        directory.to_ascii_lowercase(),
        stem(name).to_ascii_lowercase()
    )
}

fn is_unit_role(role: MemberRole) -> bool {
    matches!(
        role,
        MemberRole::Pak
            | MemberRole::LogicPak
            | MemberRole::PakSignature
            | MemberRole::IoStoreIndex
            | MemberRole::IoStorePayload
    )
}

fn build_units(
    members: &[ClassifiedMember],
    root: Option<&RelativePath>,
) -> Result<Vec<PackageUnit>, Refusal> {
    let mut keys: Vec<String> = Vec::new();
    let mut groups: Vec<(Option<RelativePath>, String, Vec<ClassifiedMember>)> = Vec::new();

    for member in members {
        if !is_unit_role(member.role) {
            continue;
        }
        let routed = route_after(member.source.as_str(), root);
        let key = unit_key(routed);
        let index = match keys.iter().position(|known| known == &key) {
            Some(index) => index,
            None => {
                keys.push(key);
                let (directory, name) = routed
                    .rsplit_once('/')
                    .map_or((None, routed), |(directory, name)| {
                        (RelativePath::parse(directory).ok(), name)
                    });
                groups.push((directory, stem(name).to_owned(), Vec::new()));
                groups.len() - 1
            }
        };
        groups[index].2.push(member.clone());
    }

    let mut units = Vec::with_capacity(groups.len());
    for (directory, unit_stem, files) in groups {
        let count = |role: MemberRole| files.iter().filter(|file| file.role == role).count();
        let pak = count(MemberRole::Pak) + count(MemberRole::LogicPak);
        let signature = count(MemberRole::PakSignature);
        let index = count(MemberRole::IoStoreIndex);
        let payload = count(MemberRole::IoStorePayload);

        if pak > 1 || signature > 1 || index > 1 || payload > 1 {
            return Err(Refusal::AmbiguousUnit);
        }
        if pak == 1 {
            // A Pak may travel with its signature and, when IoStore is
            // packaged for the same stem, both companions as one complete set.
            if (index == 0) != (payload == 0) {
                return Err(Refusal::MixedUnit);
            }
            if index == 1 && payload == 1 {
                // complete same-stem Pak + IoStore set
            }
        } else if index == 1 && payload == 1 {
            if signature > 0 {
                return Err(Refusal::MixedUnit);
            }
        } else {
            return Err(Refusal::IncompleteUnit);
        }

        units.push(PackageUnit {
            directory,
            stem: unit_stem,
            files,
        });
    }

    Ok(units)
}

pub fn classify_package(
    policy: &TitlePolicy,
    prefix: Option<&RelativePath>,
    entries: &[RelativePath],
) -> Result<ClassifiedPackage, Refusal> {
    let members: Vec<ClassifiedMember> = entries
        .iter()
        .filter_map(|entry| classify_member(policy, prefix, entry))
        .collect();
    if members.is_empty() {
        return Err(Refusal::NoPackageUnit);
    }

    let keys = members
        .iter()
        .filter(|member| member.role == MemberRole::KeyMaterial)
        .count();
    if keys > 0 {
        let crypto = keys == 1
            && members.len() == 1
            && same_ascii(basename(members[0].source.as_str()), "Crypto.json");
        if !crypto {
            return Err(Refusal::KeyPackage);
        }
        return Ok(ClassifiedPackage {
            intent: PackageIntent::Key,
            members,
            units: Vec::new(),
            root: prefix.cloned(),
        });
    }

    let units = build_units(&members, prefix)?;
    let loader_present = members.iter().any(|member| {
        matches!(
            member.role,
            MemberRole::LoaderProxy | MemberRole::LoaderRuntime | MemberRole::LoaderSettings
        )
    });

    let mut lanes: Vec<Lane> = Vec::new();
    for unit in &units {
        let lane = if unit
            .files
            .iter()
            .any(|file| file.role == MemberRole::LogicPak)
        {
            Lane::Logic
        } else {
            Lane::Pak
        };
        push_lane(&mut lanes, lane);
    }
    for member in members.iter().filter(|member| !is_unit_role(member.role)) {
        if let Some(lane) = lane_for_member(member.role, loader_present) {
            push_lane(&mut lanes, lane);
        }
    }

    let intent = match lanes.as_slice() {
        [] => return Err(Refusal::NoPackageUnit),
        [lane] => match lane {
            Lane::Pak => PackageIntent::Pak,
            Lane::Logic => PackageIntent::Blueprint,
            Lane::Loader => PackageIntent::Loader,
            Lane::Script => PackageIntent::Ue4ss,
            Lane::Config => PackageIntent::Config,
            Lane::Unrouted => return Err(Refusal::NoPackageUnit),
        },
        // A package that mixes payout lanes cannot be installed as one unit.
        _ => return Err(Refusal::MixedLanes),
    };

    Ok(ClassifiedPackage {
        intent,
        members,
        units,
        root: prefix.cloned(),
    })
}

pub fn gate_variant(
    policy: &TitlePolicy,
    selected: Option<&ShippingBinary>,
) -> Result<(), Refusal> {
    let selected = selected.ok_or(Refusal::NoShippingBinary)?;
    if selected.relative_exe.as_str() != policy.variant.shipping {
        return Err(Refusal::WrongShipping);
    }
    if selected.flavor != policy.variant.flavor {
        return Err(Refusal::WrongFlavor);
    }
    if selected.store != policy.variant.store {
        return Err(Refusal::WrongStore);
    }
    if selected.revision != policy.variant.revision {
        return Err(Refusal::WrongRevision);
    }
    Ok(())
}

pub fn gate_loader(
    policy: &TitlePolicy,
    intent: LoaderIntent,
    evidence: Option<&LoaderEvidence>,
) -> Result<LoaderReadiness, Refusal> {
    let evidence = evidence.ok_or(Refusal::MissingRuntime)?;

    if evidence.release != policy.loader.release {
        return Err(Refusal::UnknownRelease);
    }
    if evidence.binary_revision != policy.variant.revision {
        return Err(Refusal::WrongRevision);
    }

    let binary = shipping_directory(policy.variant.shipping);
    let expected_runtime = join_path(binary, "ue4ss/UE4SS.dll");
    let expected_settings = join_path(binary, "ue4ss/UE4SS-settings.ini");
    let expected_mod_root = join_path(binary, mod_root_tail(policy.loader.mod_root));
    let expected_controls = join_path(&expected_mod_root, "mods.txt");

    match policy.loader.proxy {
        ProxyLayout::None => {
            if evidence.proxy.is_some() {
                return Err(Refusal::UnsupportedProxy);
            }
        }
        ProxyLayout::Flat | ProxyLayout::Nested => {
            let proxy = evidence.proxy.as_ref().ok_or(Refusal::MissingProxy)?;
            let name = basename(proxy.as_str());
            let beside_binary = same_ascii(shipping_directory(proxy.as_str()), binary);
            if !beside_binary || !PROXY_LIBRARIES.iter().any(|known| same_ascii(known, name)) {
                return Err(Refusal::MissingProxy);
            }
        }
    }

    let runtime = evidence.runtime.clone().ok_or(Refusal::MissingRuntime)?;
    if !same_ascii(runtime.as_str(), &expected_runtime) {
        return Err(Refusal::MissingRuntime);
    }
    if policy.loader.settings
        && !evidence
            .settings
            .as_ref()
            .is_some_and(|path| same_ascii(path.as_str(), &expected_settings))
    {
        return Err(Refusal::MissingSettings);
    }

    let mod_root = evidence
        .mod_root
        .as_ref()
        .filter(|path| same_ascii(path.as_str(), &expected_mod_root))
        .cloned()
        .ok_or(Refusal::MissingModRoot)?;

    if policy.loader.controls
        && !evidence
            .controls
            .as_ref()
            .is_some_and(|path| same_ascii(path.as_str(), &expected_controls))
    {
        return Err(Refusal::MissingControls);
    }

    let mut blueprint = false;
    match intent {
        LoaderIntent::Bootstrap => {}
        LoaderIntent::Script => {
            let script = evidence.script.as_ref().ok_or(Refusal::MissingScript)?;
            let under_root = path_remainder(script.as_str(), &expected_mod_root);
            if !under_root.is_some_and(|rest| parent_is(rest, "Scripts")) {
                return Err(Refusal::MissingScript);
            }
        }
        LoaderIntent::Native => {
            let native = evidence.native.as_ref().ok_or(Refusal::MissingNative)?;
            let under_root = path_remainder(native.as_str(), &expected_mod_root);
            if !under_root.is_some_and(|rest| parent_is(rest, "dlls")) {
                return Err(Refusal::MissingNative);
            }
        }
        LoaderIntent::Blueprint => {
            let blueprint_evidence = evidence
                .blueprint
                .as_ref()
                .ok_or(Refusal::MissingBlueprint)?;
            if !blueprint_evidence.enabled {
                return Err(Refusal::BlueprintNotEnabled);
            }
            if !blueprint_evidence.actor_matches {
                return Err(Refusal::BlueprintMismatch);
            }
            if blueprint_evidence.nested && !policy.loader.blueprint_subdirs {
                return Err(Refusal::UnsupportedBlueprintLayout);
            }
            blueprint = true;
        }
    }

    Ok(LoaderReadiness {
        proxy: evidence.proxy.clone(),
        runtime,
        settings: if policy.loader.settings {
            evidence.settings.clone()
        } else {
            None
        },
        mod_root,
        controls: if policy.loader.controls {
            evidence.controls.clone()
        } else {
            None
        },
        blueprint,
    })
}

fn anchor(value: Option<&PathBuf>, missing: Refusal) -> Result<&PathBuf, Refusal> {
    value.ok_or(missing)
}

fn account_component(roots: &InstallRoots) -> Result<&str, Refusal> {
    let account = roots.account.as_deref().ok_or(Refusal::MissingAccount)?;
    match RelativePath::parse(account) {
        Ok(path) if !path.as_str().contains('/') => Ok(account),
        _ => Err(Refusal::InvalidAccount),
    }
}

fn without_account(relative: &str, roots: &InstallRoots) -> Result<String, Refusal> {
    if relative.contains("<account>") {
        Ok(relative.replace("<account>", account_component(roots)?))
    } else {
        Ok(relative.to_owned())
    }
}

pub fn user_root_candidates(
    policy: &UserRootPolicy,
    roots: &InstallRoots,
) -> Result<UserRootCandidates, Refusal> {
    let project_config = match policy.project_config {
        Some(relative) => {
            let relative = without_account(relative, roots)?;
            Some(anchor(roots.project.as_ref(), Refusal::MissingProject)?.join(relative))
        }
        None => None,
    };
    let documents_config = match policy.documents_config {
        Some(relative) => {
            let relative = without_account(relative, roots)?;
            Some(anchor(roots.documents.as_ref(), Refusal::MissingDocuments)?.join(relative))
        }
        None => None,
    };
    let local_config = match policy.local_config {
        Some(relative) => {
            let relative = without_account(relative, roots)?;
            Some(
                anchor(roots.local_app_data.as_ref(), Refusal::MissingLocalAppData)?.join(relative),
            )
        }
        None => None,
    };
    let saves = match policy.saves {
        Some(SaveDepot::Documents(relative)) => {
            let relative = without_account(relative, roots)?;
            Some(anchor(roots.documents.as_ref(), Refusal::MissingDocuments)?.join(relative))
        }
        Some(SaveDepot::Local(relative)) => {
            let relative = without_account(relative, roots)?;
            Some(
                anchor(roots.local_app_data.as_ref(), Refusal::MissingLocalAppData)?.join(relative),
            )
        }
        Some(SaveDepot::SavedGames(relative)) => {
            let relative = without_account(relative, roots)?;
            Some(anchor(roots.saved_games.as_ref(), Refusal::MissingSavedGames)?.join(relative))
        }
        Some(SaveDepot::MicrosoftWgs(package)) => {
            let account = account_component(roots)?;
            let local = anchor(roots.local_app_data.as_ref(), Refusal::MissingLocalAppData)?;
            Some(local.join(format!("Packages/{package}/SystemAppData/wgs/{account}")))
        }
        None => None,
    };

    Ok(UserRootCandidates {
        project_config,
        documents_config,
        local_config,
        saves,
    })
}

fn config_destination(
    policy: &TitlePolicy,
    roots: &InstallRoots,
    relative: &str,
) -> Result<(PlanRoot, PathBuf), Refusal> {
    if let Some(root) = policy.user_roots.project_config {
        let base = anchor(roots.project.as_ref(), Refusal::MissingProject)?;
        return Ok((PlanRoot::Project, base.join(root).join(relative)));
    }
    if let Some(root) = policy.user_roots.documents_config {
        let base = anchor(roots.documents.as_ref(), Refusal::MissingDocuments)?;
        return Ok((PlanRoot::Documents, base.join(root).join(relative)));
    }
    if let Some(root) = policy.user_roots.local_config {
        let base = anchor(roots.local_app_data.as_ref(), Refusal::MissingLocalAppData)?;
        return Ok((PlanRoot::LocalAppData, base.join(root).join(relative)));
    }
    Err(Refusal::UnexpectedConfig)
}

fn is_unit_claim(role: MemberRole) -> bool {
    matches!(
        role,
        MemberRole::Pak
            | MemberRole::LogicPak
            | MemberRole::PakSignature
            | MemberRole::IoStoreIndex
            | MemberRole::IoStorePayload
    )
}

/// The loader marker is declared relative to the outer install while planner
/// destinations are project-rooted; compare the tails.
fn marker_tail(policy: &TitlePolicy) -> &str {
    let components = policy.project.split('/').count();
    policy
        .loader_marker
        .splitn(components + 1, '/')
        .nth(components)
        .unwrap_or("")
}

fn relative_matches(relative: &Path, tail: &str) -> bool {
    let mut components = relative.components();
    let matches = tail.split('/').all(|expected| {
        components
            .next()
            .and_then(|component| component.as_os_str().to_str())
            .is_some_and(|component| same_ascii(component, expected))
    });
    matches && components.next().is_none()
}

fn is_marker_destination(policy: &TitlePolicy, project: &Path, destination: &Path) -> bool {
    let tail = marker_tail(policy);
    if tail.is_empty() {
        return false;
    }
    destination
        .strip_prefix(project)
        .ok()
        .is_some_and(|relative| relative_matches(relative, tail))
}

fn claim_destination(
    files: &mut Vec<PlannedFile>,
    claims: &mut HashMap<String, usize>,
    file: PlannedFile,
) -> Result<(), Refusal> {
    let key = file.destination.to_string_lossy().to_ascii_lowercase();
    if let Some(&existing) = claims.get(&key) {
        if files[existing].package == file.package
            || (is_unit_claim(files[existing].role) && is_unit_claim(file.role))
        {
            return Err(Refusal::AmbiguousDestination);
        }
        // Later loose claims win; Pak units never silently overwrite each other.
        files[existing] = file;
        return Ok(());
    }
    claims.insert(key, files.len());
    files.push(file);
    Ok(())
}

pub fn plan_install(
    policy: &TitlePolicy,
    roots: &InstallRoots,
    packages: &[ClassifiedPackage],
    loader: Option<&LoaderEvidence>,
) -> Result<InstallPlan, Refusal> {
    let project = anchor(roots.project.as_ref(), Refusal::MissingProject)?.clone();
    let mut files: Vec<PlannedFile> = Vec::new();
    let mut claims: HashMap<String, usize> = HashMap::new();
    let mut pak_ordinal = 0usize;

    for (index, package) in packages.iter().enumerate() {
        if package.members.iter().any(|member| {
            matches!(
                member.role,
                MemberRole::LoaderProxy | MemberRole::LoaderRuntime | MemberRole::LoaderSettings
            )
        }) {
            return Err(Refusal::LoaderMarkerInPlan);
        }

        match package.intent {
            PackageIntent::Loader => return Err(Refusal::LoaderMarkerInPlan),
            PackageIntent::Key => return Err(Refusal::KeyDestination),
            PackageIntent::Pak => {
                let pak_root = policy.pak_root.ok_or(Refusal::NoPakRoot)?;
                let mut destination_root = project.join(pak_root);
                if policy.ordinal_paks {
                    destination_root = destination_root.join(format!("{pak_ordinal:03}"));
                }
                pak_ordinal += 1;
                for unit in &package.units {
                    for file in &unit.files {
                        let routed = route_after(file.source.as_str(), package.root.as_ref());
                        let planned = PlannedFile {
                            package: index,
                            root: PlanRoot::Project,
                            destination: destination_root.join(basename(routed)),
                            source: file.source.clone(),
                            role: file.role,
                        };
                        if is_marker_destination(policy, &project, &planned.destination) {
                            return Err(Refusal::LoaderMarkerInPlan);
                        }
                        claim_destination(&mut files, &mut claims, planned)?;
                    }
                }
            }
            PackageIntent::Blueprint => {
                let blueprint_root = policy.blueprint_root.ok_or(Refusal::NoBlueprintRoot)?;
                let evidence = loader.ok_or(Refusal::MissingBlueprint)?;
                gate_loader(policy, LoaderIntent::Blueprint, Some(evidence))?;
                require_matching_actor(package)?;
                for member in &package.members {
                    if !matches!(
                        member.role,
                        MemberRole::LogicPak
                            | MemberRole::BlueprintAsset
                            | MemberRole::PakSignature
                            | MemberRole::IoStoreIndex
                            | MemberRole::IoStorePayload
                    ) {
                        continue;
                    }
                    let routed = route_after(member.source.as_str(), package.root.as_ref());
                    let destination = if starts_with_path(routed, blueprint_root) {
                        project.join(routed)
                    } else {
                        project.join(blueprint_root).join(routed)
                    };
                    let planned = PlannedFile {
                        package: index,
                        root: PlanRoot::Project,
                        destination,
                        source: member.source.clone(),
                        role: member.role,
                    };
                    if is_marker_destination(policy, &project, &planned.destination) {
                        return Err(Refusal::LoaderMarkerInPlan);
                    }
                    claim_destination(&mut files, &mut claims, planned)?;
                }
            }
            PackageIntent::Ue4ss => {
                let mods_root = policy.mods_root.ok_or(Refusal::NoModsRoot)?;
                let destination_root = project.join(mods_root);
                for member in &package.members {
                    if member.role == MemberRole::ControlList {
                        return Err(Refusal::SharedControl);
                    }
                    if !matches!(
                        member.role,
                        MemberRole::Ue4ssScript | MemberRole::Ue4ssDll | MemberRole::EnabledMarker
                    ) {
                        continue;
                    }
                    let routed = route_after(member.source.as_str(), package.root.as_ref());
                    let planned = PlannedFile {
                        package: index,
                        root: PlanRoot::Project,
                        destination: destination_root.join(routed),
                        source: member.source.clone(),
                        role: member.role,
                    };
                    if is_marker_destination(policy, &project, &planned.destination) {
                        return Err(Refusal::LoaderMarkerInPlan);
                    }
                    claim_destination(&mut files, &mut claims, planned)?;
                }
            }
            PackageIntent::Config => {
                for member in &package.members {
                    if member.role != MemberRole::ConfigIni {
                        continue;
                    }
                    let routed = route_after(member.source.as_str(), package.root.as_ref());
                    let (root, destination) = config_destination(policy, roots, routed)?;
                    let planned = PlannedFile {
                        package: index,
                        root,
                        destination,
                        source: member.source.clone(),
                        role: member.role,
                    };
                    if is_marker_destination(policy, &project, &planned.destination) {
                        return Err(Refusal::LoaderMarkerInPlan);
                    }
                    claim_destination(&mut files, &mut claims, planned)?;
                }
            }
        }
    }

    Ok(InstallPlan { files })
}

/// Blueprint destinations require actor evidence in the same package: an
/// authored actor asset beside each LogicPak, with the same stem.
fn require_matching_actor(package: &ClassifiedPackage) -> Result<(), Refusal> {
    let actors: Vec<&str> = package
        .members
        .iter()
        .filter(|member| member.role == MemberRole::BlueprintAsset)
        .map(|member| {
            stem(basename(route_after(
                member.source.as_str(),
                package.root.as_ref(),
            )))
        })
        .collect();
    let logic: Vec<&str> = package
        .members
        .iter()
        .filter(|member| member.role == MemberRole::LogicPak)
        .map(|member| {
            stem(basename(route_after(
                member.source.as_str(),
                package.root.as_ref(),
            )))
        })
        .collect();
    if logic.is_empty() {
        return Err(Refusal::MissingBlueprint);
    }
    if logic
        .iter()
        .any(|pak| !actors.iter().any(|actor| same_ascii(actor, pak)))
    {
        return Err(Refusal::BlueprintMismatch);
    }
    Ok(())
}

const MAX_WRAPPER_STRIP_DEPTH: usize = 20;
const UE5_ANCHOR_DIRS: &[&str] = &["Content", "Binaries", "LogicMods", "ue4ss", "Paks"];
const DIRECT_PAK_SUFFIX: &str = "Content/Paks/~mods";
const DIRECT_PAK_SLASH_SUFFIX: &str = "/Content/Paks/~mods";

fn is_fomod_marker(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    (parts.len() == 2 || parts.len() == 3)
        && same_ascii(parts[parts.len() - 2], "fomod")
        && same_ascii(parts[parts.len() - 1], "ModuleConfig.xml")
}

fn direct_pak_project_dir(data_root: Option<&str>) -> Option<&str> {
    let data = data_root?.trim_end_matches('/');
    if same_ascii(data, DIRECT_PAK_SUFFIX) {
        return Some("");
    }
    let suffix_start = data.len().checked_sub(DIRECT_PAK_SLASH_SUFFIX.len())?;
    data.get(suffix_start..)
        .filter(|tail| same_ascii(tail, DIRECT_PAK_SLASH_SUFFIX))
        .map(|_| &data[..suffix_start])
}

fn is_ignored_ue5(path: &str) -> bool {
    if path.split('/').any(|seg| same_ascii(seg, "__MACOSX")) {
        return true;
    }
    let lower = basename(path).to_ascii_lowercase();
    lower.ends_with(".md")
        || lower == "license"
        || lower == "meta.ini"
        || lower == ".ds_store"
        || lower.starts_with("._")
        || lower.strip_suffix(".txt").is_some_and(|stem| {
            stem.contains("read") || stem.starts_with("changelog") || stem.starts_with("license")
        })
}

fn common_wrapper_prefix<'a>(kept: &[(usize, &'a str)], depth: usize) -> Option<Vec<&'a str>> {
    let mut expected: Option<Vec<&'a str>> = None;
    for &(_, path) in kept {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() <= depth {
            continue;
        }
        match &expected {
            None => expected = Some(parts[..depth].to_vec()),
            Some(prefix) => {
                if !prefix
                    .iter()
                    .zip(&parts[..depth])
                    .all(|(a, b)| same_ascii(a, b))
                {
                    return None;
                }
            }
        }
    }
    expected
}

fn strip_project_and_wrapper(
    kept: &[(usize, &str)],
    project_prefix: Option<&str>,
) -> (Vec<(usize, String)>, LayoutMapping) {
    if kept.is_empty() {
        return (Vec::new(), LayoutMapping::None);
    }

    if let Some(proj) = project_prefix {
        let proj_parts: Vec<&str> = proj.split('/').filter(|s| !s.is_empty()).collect();
        if !proj_parts.is_empty() {
            let all_match_project = kept.iter().all(|(_, path)| {
                let parts: Vec<&str> = path.split('/').collect();
                parts.len() > proj_parts.len()
                    && proj_parts.iter().zip(&parts).all(|(a, b)| same_ascii(a, b))
            });
            if all_match_project {
                let stripped = kept
                    .iter()
                    .map(|&(idx, path)| {
                        let tail = path
                            .split('/')
                            .skip(proj_parts.len())
                            .collect::<Vec<_>>()
                            .join("/");
                        (idx, tail)
                    })
                    .collect();
                return (stripped, LayoutMapping::Data);
            }

            for depth in 1..=MAX_WRAPPER_STRIP_DEPTH {
                if common_wrapper_prefix(kept, depth).is_none() {
                    continue;
                }
                let mut matched = false;
                let mut all_valid = true;
                for &(_, path) in kept {
                    let parts: Vec<&str> = path.split('/').collect();
                    if parts.len() <= depth {
                        continue;
                    }
                    if parts.len() > depth + proj_parts.len()
                        && proj_parts
                            .iter()
                            .zip(&parts[depth..])
                            .all(|(a, b)| same_ascii(a, b))
                    {
                        matched = true;
                    } else {
                        all_valid = false;
                        break;
                    }
                }
                if matched && all_valid {
                    let stripped = kept
                        .iter()
                        .map(|&(idx, path)| {
                            let parts: Vec<&str> = path.split('/').collect();
                            if parts.len() <= depth {
                                (idx, (*parts.last().unwrap_or(&path)).to_owned())
                            } else {
                                (idx, parts[depth + proj_parts.len()..].join("/"))
                            }
                        })
                        .collect();
                    return (stripped, LayoutMapping::WrapperData);
                }
            }
        }
    }

    let already_has_anchor = kept.iter().any(|(_, path)| {
        let mut parts = path.split('/');
        let Some(first) = parts.next() else {
            return false;
        };
        parts.next().is_some()
            && UE5_ANCHOR_DIRS
                .iter()
                .any(|anchor| same_ascii(first, anchor))
    });
    if already_has_anchor {
        return (
            kept.iter().map(|&(idx, p)| (idx, p.to_owned())).collect(),
            LayoutMapping::None,
        );
    }

    for depth in 1..=MAX_WRAPPER_STRIP_DEPTH {
        if common_wrapper_prefix(kept, depth).is_none() {
            continue;
        }
        let mut matched_anchor = false;
        let mut candidate = Vec::with_capacity(kept.len());
        for &(idx, path) in kept {
            let parts: Vec<&str> = path.split('/').collect();
            if parts.len() <= depth {
                candidate.push((idx, (*parts.last().unwrap_or(&path)).to_owned()));
                continue;
            }
            if parts.len() > depth + 1
                && UE5_ANCHOR_DIRS
                    .iter()
                    .any(|anchor| same_ascii(parts[depth], anchor))
            {
                matched_anchor = true;
            }
            candidate.push((idx, parts[depth..].join("/")));
        }
        if matched_anchor {
            return (candidate, LayoutMapping::Wrapper);
        }
    }

    (
        kept.iter().map(|&(idx, p)| (idx, p.to_owned())).collect(),
        LayoutMapping::None,
    )
}

pub(crate) fn plan_import_ue5(
    socket: &SocketMeta<'_>,
    entries: &[RelativePath],
    data_root_override: Option<&str>,
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|e| is_fomod_marker(e.as_str())) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let mut kept = Vec::with_capacity(entries.len());
    let mut ignored = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let path = entry.as_str();
        if is_ignored_ue5(path) {
            ignored.push(index);
        } else {
            kept.push((index, path));
        }
    }

    let effective_data = data_root_override.or(socket.data);
    let project_prefix = if let Some(proj) = direct_pak_project_dir(effective_data) {
        (!proj.is_empty()).then_some(proj)
    } else if effective_data == Some("install") {
        None
    } else {
        effective_data
    };

    let (routed, mapping) = strip_project_and_wrapper(&kept, project_prefix);

    if routed.iter().any(|(_, path)| is_fomod_marker(path)) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let mut files = Vec::with_capacity(routed.len());
    let mut exact = HashSet::with_capacity(routed.len());
    for (source, spelling) in routed {
        let target = RelativePath::parse(&spelling).map_err(|_| LayoutError::InvalidPath)?;
        if !exact.insert(target.as_str().to_owned()) {
            return Err(LayoutError::InvalidPath);
        }
        files.push(MappedFile { source, target });
    }

    portable_name_conflict(
        files
            .iter()
            .map(|file| (file.source, file.target.as_str(), false)),
    )
    .map_err(|_| LayoutError::InvalidPath)?;

    Ok(ImportOutcome {
        mapping,
        files,
        ignored,
    })
}

fn has_extension_ci(name: &str, ext: &str) -> bool {
    name.len() > ext.len()
        && name
            .get(name.len() - ext.len()..)
            .is_some_and(|tail| same_ascii(tail, ext))
}

fn is_pak_or_companion(name: &str) -> bool {
    has_extension_ci(name, ".pak")
        || has_extension_ci(name, ".utoc")
        || has_extension_ci(name, ".ucas")
        || has_extension_ci(name, ".sig")
}

fn route_ue5_project_relative(orig: &str) -> Option<String> {
    let parts: Vec<&str> = orig.split('/').collect();
    let name = *parts.last().unwrap_or(&orig);

    if starts_with_path(orig, "Content/Paks/LogicMods") && parts.len() > 3 {
        Some(format!("Content/Paks/LogicMods/{}", parts[3..].join("/")))
    } else if starts_with_path(orig, "Paks/LogicMods") && parts.len() > 2 {
        Some(format!("Content/Paks/LogicMods/{}", parts[2..].join("/")))
    } else if parts.len() > 1 && same_ascii(parts[0], "LogicMods") {
        Some(format!("Content/Paks/LogicMods/{}", parts[1..].join("/")))
    } else if is_pak_or_companion(name) {
        Some(format!("Content/Paks/~mods/{name}"))
    } else if starts_with_path(orig, "Content/Paks/~mods") && parts.len() > 3 {
        Some(format!("Content/Paks/~mods/{}", parts[3..].join("/")))
    } else if starts_with_path(orig, "Binaries/Win64/ue4ss") && parts.len() > 3 {
        Some(format!("Binaries/Win64/ue4ss/{}", parts[3..].join("/")))
    } else if parts.len() > 1 && same_ascii(parts[0], "ue4ss") {
        Some(format!("Binaries/Win64/ue4ss/{}", parts[1..].join("/")))
    } else if parts.len() > 1 && same_ascii(parts[0], "Binaries") {
        Some(format!("Binaries/{}", parts[1..].join("/")))
    } else if parts.len() > 1 && same_ascii(parts[0], "Content") {
        Some(format!("Content/{}", parts[1..].join("/")))
    } else {
        None
    }
}

pub(crate) fn plan_deploy_ue5(
    ctx: &DeployContext<'_>,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    let direct_pak_dir = direct_pak_project_dir(ctx.socket.data);

    let mut iostore_groups: BTreeMap<(u8, String, String), (Option<String>, Option<String>)> =
        BTreeMap::new();

    for file in ctx.placed_files {
        let orig = file.target_path.as_str();
        let project_rel = route_ue5_project_relative(orig);

        let (dest_root, dest_path) = if let Some(project_dir) = direct_pak_dir {
            match project_rel {
                Some(rel) if starts_with_path(&rel, DIRECT_PAK_SUFFIX) => {
                    let tail = rel
                        .get(DIRECT_PAK_SUFFIX.len() + 1..)
                        .unwrap_or(basename(&rel));
                    (RootRole::Data, tail.to_owned())
                }
                Some(rel) => {
                    let full = if project_dir.is_empty() {
                        rel
                    } else {
                        format!("{project_dir}/{rel}")
                    };
                    (RootRole::GameRoot, full)
                }
                None => (RootRole::Data, orig.to_owned()),
            }
        } else {
            match project_rel {
                Some(rel) => (RootRole::Data, rel),
                None => (RootRole::Data, orig.to_owned()),
            }
        };

        let is_utoc = has_extension_ci(&dest_path, ".utoc");
        let is_ucas = has_extension_ci(&dest_path, ".ucas");
        if is_utoc || is_ucas {
            let (parent, name) = dest_path
                .rsplit_once('/')
                .map_or(("", dest_path.as_str()), |(p, n)| (p, n));
            let file_stem = &name[..name.len() - 5];
            let root_tag = match dest_root {
                RootRole::Data => 0,
                RootRole::GameRoot => 1,
                _ => 2,
            };
            let entry = iostore_groups
                .entry((
                    root_tag,
                    parent.to_ascii_lowercase(),
                    file_stem.to_ascii_lowercase(),
                ))
                .or_default();
            if is_utoc && entry.0.is_none() {
                entry.0 = Some(dest_path.clone());
            } else if is_ucas && entry.1.is_none() {
                entry.1 = Some(dest_path.clone());
            }
        }

        if dest_root != RootRole::Data || dest_path != orig {
            let parsed = RelativePath::parse(&dest_path).map_err(|_| {
                BehaviourBlocker::UnsupportedVariant(format!("invalid routed path: {dest_path}"))
            })?;
            plan.route_overrides
                .push((file.target_path.clone(), dest_root, parsed));
        }
    }

    for (utoc, ucas) in iostore_groups.into_values() {
        match (utoc, ucas) {
            (Some(path), None) => plan.warnings.push(format!(
                "IoStore archive '{path}' is missing its '.ucas' companion file"
            )),
            (None, Some(path)) => plan.warnings.push(format!(
                "IoStore container '{path}' is missing its '.utoc' companion file"
            )),
            _ => {}
        }
    }

    Ok(plan)
}
