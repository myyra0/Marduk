//! Pure P15 policy interface. The frozen oracle is `tests/unity_bepinex_family.rs`.
//! Catalogue decisions are recorded in `docs/research/game-family-unity-bepinex.md`.

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, RootRole, portable_name_conflict};

use crate::behaviour::{
    BehaviourBlocker, BehaviourDeployPlan, DeployContext, ImportOutcome, SocketMeta,
};
use crate::features::layout::{LayoutError, LayoutMapping, MappedFile};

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

const VALHEIM_WRAPPERS: &[&str] = &["start_game_bepinex.sh", "run_bepinex.sh"];
const NO_WRAPPERS: &[&str] = &[];

const VALHEIM: TitlePolicy = TitlePolicy {
    app: 892970,
    windows_player: "valheim.exe",
    linux_player: Some("valheim.x86_64"),
    extra_wrapper: Some("BepInExPack_Valheim"),
    native_wrappers: VALHEIM_WRAPPERS,
    backend: UnityBackend::Mono,
};
const INSCRYPTION: TitlePolicy = TitlePolicy {
    app: 1092790,
    windows_player: "Inscryption.exe",
    linux_player: Some("Inscryption.x86_64"),
    extra_wrapper: Some("BepInExPack_Inscryption"),
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};
const RISK_OF_RAIN_2: TitlePolicy = TitlePolicy {
    app: 632360,
    windows_player: "Risk of Rain 2.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};
const LETHAL_COMPANY: TitlePolicy = TitlePolicy {
    app: 1966720,
    windows_player: "Lethal Company.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};
const NIVALIS_NIGHTS: TitlePolicy = TitlePolicy {
    app: 1488490,
    windows_player: "Nivalis Nights.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Il2Cpp,
};
const GRAVEYARD_KEEPER_2: TitlePolicy = TitlePolicy {
    app: 4358690,
    windows_player: "GraveyardKeeper2.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};
const SUBNAUTICA: TitlePolicy = TitlePolicy {
    app: 264710,
    windows_player: "Subnautica.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};
const SUBNAUTICA_BELOW_ZERO: TitlePolicy = TitlePolicy {
    app: 848450,
    windows_player: "SubnauticaZero.exe",
    linux_player: None,
    extra_wrapper: None,
    native_wrappers: NO_WRAPPERS,
    backend: UnityBackend::Mono,
};

pub fn title_policy(game: Game) -> Option<TitlePolicy> {
    match game {
        Game::Valheim => Some(VALHEIM),
        Game::RiskOfRain2 => Some(RISK_OF_RAIN_2),
        Game::LethalCompany => Some(LETHAL_COMPANY),
        Game::Inscryption => Some(INSCRYPTION),
        Game::NivalisNights => Some(NIVALIS_NIGHTS),
        Game::GraveyardKeeper2 => Some(GRAVEYARD_KEEPER_2),
        Game::Subnautica => Some(SUBNAUTICA),
        Game::SubnauticaBelowZero => Some(SUBNAUTICA_BELOW_ZERO),
    }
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

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn expected_player(policy: &TitlePolicy, runtime: Runtime) -> Option<&'static str> {
    match runtime {
        Runtime::NativeLinux => policy.linux_player,
        Runtime::NativeWindows | Runtime::SteamProton => Some(policy.windows_player),
    }
}

fn variant_matches_policy(variant: &Variant, policy: &TitlePolicy) -> bool {
    if variant.app != Some(policy.app) || variant.backend != policy.backend {
        return false;
    }
    let player = variant.player.as_str();
    if player.contains('/') {
        return false;
    }
    expected_player(policy, variant.runtime).is_some_and(|name| same_ascii(name, player))
}

pub fn gate_variant(variant: VariantReview<'_>) -> Result<(), Refusal> {
    let policy = title_policy(variant.reviewed.game).ok_or(Refusal::WrongVariant)?;
    if !variant_matches_policy(variant.reviewed, &policy) {
        return Err(Refusal::WrongVariant);
    }

    let reviewed = variant.reviewed;
    let current = variant.current;
    if reviewed.game != current.game
        || reviewed.app != current.app
        || !same_ascii(reviewed.player.as_str(), current.player.as_str())
        || reviewed.backend != current.backend
        || reviewed.architecture != current.architecture
        || reviewed.runtime != current.runtime
        || reviewed.build != current.build
        || reviewed.installation != current.installation
    {
        return Err(Refusal::StaleVariant);
    }
    Ok(())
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

fn is_title_wrapper(name: &str, policy: Option<&TitlePolicy>) -> bool {
    if same_ascii(name, "BepInExPack") {
        return true;
    }
    policy
        .and_then(|policy| policy.extra_wrapper)
        .is_some_and(|wrapper| same_ascii(name, wrapper))
}

fn is_metadata(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "manifest.json"
            | "icon.png"
            | "icon.jpg"
            | "icon.jpeg"
            | "icon.svg"
            | "readme.md"
            | "changelog.md"
            | "license"
            | "license.md"
    )
}

/// Canonical spelling of a BepInEx lane directory.
fn lane(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "plugins" => Some("plugins"),
        "patchers" => Some("patchers"),
        "config" => Some("config"),
        "core" => Some("core"),
        "monomod" => Some("monomod"),
        _ => None,
    }
}

fn lane_role(lane: &str) -> MemberRole {
    match lane {
        "patchers" => MemberRole::Patcher,
        "config" => MemberRole::Config,
        "core" => MemberRole::Core,
        "monomod" => MemberRole::MonoMod,
        _ => MemberRole::Plugin,
    }
}

fn is_bootstrap_file(policy: Option<&TitlePolicy>, name: &str) -> bool {
    if same_ascii(name, "winhttp.dll")
        || same_ascii(name, "doorstop_config.ini")
        || same_ascii(name, ".doorstop_version")
    {
        return true;
    }
    policy.is_some_and(|policy| {
        policy
            .native_wrappers
            .iter()
            .any(|wrapper| same_ascii(wrapper, name))
    })
}

fn classified(member: usize, role: MemberRole, destination: Option<String>) -> ClassifiedMember {
    ClassifiedMember {
        member,
        role,
        destination: destination.and_then(|path| RelativePath::parse(&path).ok()),
    }
}

fn classify_one(policy: Option<&TitlePolicy>, spelling: &str, member: usize) -> ClassifiedMember {
    let rest = match spelling.split_once('/') {
        Some((first, remainder)) if is_title_wrapper(first, policy) => remainder,
        _ => spelling,
    };

    if !rest.contains('/') && is_metadata(rest) {
        return classified(member, MemberRole::Metadata, None);
    }

    let components: Vec<&str> = rest.split('/').collect();
    let first = components[0];
    let tail = &components[1..];

    if same_ascii(first, "BepInEx") {
        if let Some(second) = tail.first() {
            if let Some(lane) = lane(second) {
                let remainder = tail[1..].join("/");
                if !remainder.is_empty() {
                    return classified(
                        member,
                        lane_role(lane),
                        Some(format!("BepInEx/{lane}/{remainder}")),
                    );
                }
            }
        }
        return classified(member, MemberRole::Unrouted, None);
    }

    if let Some(lane) = lane(first) {
        let remainder = tail.join("/");
        if !remainder.is_empty() {
            return classified(
                member,
                lane_role(lane),
                Some(format!("BepInEx/{lane}/{remainder}")),
            );
        }
        return classified(member, MemberRole::Unrouted, None);
    }

    if tail.is_empty() {
        let name = first;
        if is_bootstrap_file(policy, name) {
            return classified(member, MemberRole::Bootstrap, Some(name.to_owned()));
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".mm.dll") {
            return classified(
                member,
                MemberRole::MonoMod,
                Some(format!("BepInEx/monomod/{name}")),
            );
        }
        if lower.ends_with(".dll") {
            return classified(
                member,
                MemberRole::Plugin,
                Some(format!("BepInEx/plugins/{name}")),
            );
        }
        return classified(member, MemberRole::Unrouted, None);
    }

    if same_ascii(first, "doorstop_libs") {
        return classified(member, MemberRole::Bootstrap, Some(rest.to_owned()));
    }
    if same_ascii(first, "dotnet") {
        return classified(member, MemberRole::BackendSupport, Some(rest.to_owned()));
    }

    classified(member, MemberRole::Unrouted, None)
}

/// Input members are regular files relative to the selected package root.
pub fn classify_members(game: Game, members: &[RelativePath]) -> Vec<ClassifiedMember> {
    let policy = title_policy(game);
    members
        .iter()
        .enumerate()
        .map(|(member, path)| classify_one(policy.as_ref(), path.as_str(), member))
        .collect()
}

const MAX_WRAPPER_STRIP_DEPTH: usize = 20;

fn is_fomod_marker(path: &str) -> bool {
    path.eq_ignore_ascii_case("fomod/ModuleConfig.xml")
}

fn is_ignored_bepinex(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".md")
        || lower == "icon.png"
        || lower == "manifest.json"
        || lower == "localizationexample.zip"
        || lower == "steam_appid.txt"
        || lower == "license"
        || lower.strip_suffix(".txt").is_some_and(|stem| {
            stem.contains("read") || stem.starts_with("changelog") || stem.starts_with("license")
        })
}

fn extra_pack_prefixes(socket_id: &str) -> &'static [&'static str] {
    match socket_id {
        "Valheim" => &["BepInExPack_Valheim"],
        "inscryption" => &["BepInExPack_Inscryption"],
        "v_rising" => &["BepInExPack_V_Rising"],
        "peak" => &["BepInExPack_Peak"],
        _ => &[],
    }
}

fn strip_pack_wrappers(path: &str, extra_prefixes: &[&str]) -> (String, bool) {
    let mut current = path;
    let mut stripped = false;
    while let Some((first, rest)) = current.split_once('/') {
        let is_pack = same_ascii(first, "BepInExPack")
            || extra_prefixes
                .iter()
                .any(|prefix| same_ascii(first, prefix));
        if is_pack && !rest.is_empty() {
            current = rest;
            stripped = true;
        } else {
            break;
        }
    }
    (current.to_owned(), stripped)
}

fn auto_strip_until_bepinex(entries: &[(usize, String)]) -> (Vec<(usize, String)>, bool) {
    let already_top = entries.iter().any(|(_, path)| {
        let mut parts = path.split('/');
        let Some(first) = parts.next() else {
            return false;
        };
        parts.next().is_some() && same_ascii(first, "BepInEx")
    });
    if already_top {
        return (entries.to_vec(), false);
    }

    for depth in 1..=MAX_WRAPPER_STRIP_DEPTH {
        let mut candidate = Vec::with_capacity(entries.len());
        let mut matched = false;
        for (idx, path) in entries {
            let parts: Vec<&str> = path.split('/').collect();
            if parts.len() <= depth {
                candidate.push((*idx, (*parts.last().unwrap_or(&path.as_str())).to_owned()));
                continue;
            }
            if parts.len() > depth + 1 && same_ascii(parts[depth], "BepInEx") {
                matched = true;
            }
            candidate.push((*idx, parts[depth..].join("/")));
        }
        if matched && !candidate.is_empty() {
            return (candidate, true);
        }
    }

    (entries.to_vec(), false)
}

fn finalize_bepinex_import(
    mapping: LayoutMapping,
    routed: Vec<(usize, String)>,
    ignored: Vec<usize>,
) -> Result<ImportOutcome, LayoutError> {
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

pub(crate) fn plan_import_bepinex(
    socket: &SocketMeta<'_>,
    entries: &[RelativePath],
    _data_root_override: Option<&str>,
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|e| is_fomod_marker(e.as_str())) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let mut kept = Vec::with_capacity(entries.len());
    let mut ignored = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let path = entry.as_str();
        let filename = path.rsplit('/').next().unwrap_or(path);
        if is_ignored_bepinex(filename) {
            ignored.push(index);
        } else {
            kept.push((index, path));
        }
    }

    let extra_prefixes = extra_pack_prefixes(socket.id);
    let mut did_pack_strip = false;
    let mut after_pack = Vec::with_capacity(kept.len());
    for (index, path) in kept {
        let (stripped, changed) = strip_pack_wrappers(path, extra_prefixes);
        did_pack_strip |= changed;
        after_pack.push((index, stripped));
    }

    let (after_auto, did_auto_strip) = auto_strip_until_bepinex(&after_pack);

    let mut retargeted_plugins = false;
    let mut routed = Vec::with_capacity(after_auto.len());
    for (index, path) in after_auto {
        if let Some((first, rest)) = path.split_once('/')
            && same_ascii(first, "plugins")
            && !rest.is_empty()
        {
            retargeted_plugins = true;
            routed.push((index, format!("BepInEx/plugins/{rest}")));
        } else {
            routed.push((index, path));
        }
    }

    let mapping = if retargeted_plugins {
        LayoutMapping::FamilyLayout
    } else if did_pack_strip || did_auto_strip {
        LayoutMapping::Wrapper
    } else {
        LayoutMapping::None
    };

    finalize_bepinex_import(mapping, routed, ignored)
}

fn is_root_loader_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "winhttp.dll"
            | "version.dll"
            | "run_bepinex.sh"
            | "libdoorstop.so"
            | "libdoorstop.dylib"
            | "doorstop_config.ini"
            | "qmodmanager-config.json"
            | "start_game_bepinex.sh"
            | "start_server_bepinex.sh"
    ) || lower.ends_with(".doorstop_version")
        || lower
            .strip_suffix(".txt")
            .is_some_and(|stem| stem.starts_with("qmodmanager_log"))
}

fn root_loader_folder(name: &str) -> Option<&'static str> {
    if same_ascii(name, "qmods") {
        Some("qmods")
    } else if same_ascii(name, "doorstop_libs") {
        Some("doorstop_libs")
    } else if same_ascii(name, "dotnet") {
        Some("dotnet")
    } else {
        None
    }
}

fn sanitize_package_id<'a>(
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

fn apply_plugin_namespace(relative: &str, package_id: Option<&str>) -> String {
    match package_id {
        Some(id) => {
            let first_seg = relative.split('/').next().unwrap_or(relative);
            if same_ascii(first_seg, id) {
                format!("BepInEx/plugins/{relative}")
            } else {
                format!("BepInEx/plugins/{id}/{relative}")
            }
        }
        None => format!("BepInEx/plugins/{relative}"),
    }
}

fn route_plugin_tail<'a>(
    tail: &str,
    first_after_plugins: &str,
    file: &crate::behaviour::DeployInputFile<'a>,
    warned: &mut HashSet<(&'a str, &'a str)>,
    warnings: &mut Vec<String>,
) -> String {
    if same_ascii(first_after_plugins, "Tobey") {
        match tail.split_once('/') {
            Some((_, rest)) => format!("BepInEx/plugins/Tobey/{rest}"),
            None => "BepInEx/plugins/Tobey".to_owned(),
        }
    } else {
        let pkg = sanitize_package_id(file.package_id, file.source_package, warned, warnings);
        apply_plugin_namespace(tail, pkg)
    }
}

pub(crate) fn plan_deploy_bepinex(
    ctx: &DeployContext<'_>,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    let mut warned: HashSet<(&str, &str)> = HashSet::new();

    for file in ctx.placed_files {
        let orig = file.target_path.as_str();
        let parts: Vec<&str> = orig.split('/').collect();
        let first = parts[0];
        let filename = *parts.last().unwrap_or(&orig);

        let (dest_root, dest_path) = if parts.len() == 1 && is_root_loader_filename(filename) {
            (RootRole::GameRoot, orig.to_owned())
        } else if parts.len() > 1
            && let Some(canon) = root_loader_folder(first)
        {
            (
                RootRole::GameRoot,
                format!("{canon}/{}", parts[1..].join("/")),
            )
        } else if parts.len() >= 3 && same_ascii(first, "BepInEx") {
            let tail = parts[2..].join("/");
            if lane(parts[1]) == Some("plugins") {
                (
                    RootRole::Data,
                    route_plugin_tail(&tail, parts[2], file, &mut warned, &mut plan.warnings),
                )
            } else if let Some(lane_name) = lane(parts[1]) {
                (RootRole::Data, format!("BepInEx/{lane_name}/{tail}"))
            } else {
                (RootRole::Data, format!("BepInEx/{}", parts[1..].join("/")))
            }
        } else if parts.len() >= 2
            && let Some(lane_name) = lane(first)
        {
            let tail = parts[1..].join("/");
            if lane_name == "plugins" {
                (
                    RootRole::Data,
                    route_plugin_tail(&tail, parts[1], file, &mut warned, &mut plan.warnings),
                )
            } else {
                (RootRole::Data, format!("BepInEx/{lane_name}/{tail}"))
            }
        } else if parts.len() == 1 && filename.to_ascii_lowercase().ends_with(".mm.dll") {
            (RootRole::Data, format!("BepInEx/monomod/{filename}"))
        } else if parts.len() >= 2 && same_ascii(first, "Tobey") {
            (
                RootRole::Data,
                format!("BepInEx/plugins/Tobey/{}", parts[1..].join("/")),
            )
        } else {
            let pkg = sanitize_package_id(
                file.package_id,
                file.source_package,
                &mut warned,
                &mut plan.warnings,
            );
            (RootRole::Data, apply_plugin_namespace(orig, pkg))
        };

        if dest_root != RootRole::Data || dest_path != orig {
            let parsed = RelativePath::parse(&dest_path).map_err(|_| {
                BehaviourBlocker::UnsupportedVariant(format!("invalid routed path: {dest_path}"))
            })?;
            plan.route_overrides
                .push((file.target_path.clone(), dest_root, parsed));
        }
    }

    Ok(plan)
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

fn same_member_set(left: &[RelativePath], right: &[RelativePath]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut left = left
        .iter()
        .map(|path| path.as_str().to_ascii_lowercase())
        .collect::<Vec<_>>();
    let mut right = right
        .iter()
        .map(|path| path.as_str().to_ascii_lowercase())
        .collect::<Vec<_>>();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}

fn members_contain(members: &[RelativePath], path: &RelativePath) -> bool {
    members
        .iter()
        .any(|member| same_ascii(member.as_str(), path.as_str()))
}

fn release_matches_variant(release: &LoaderRelease<'_>, variant: &Variant) -> bool {
    let distribution = match variant.runtime {
        Runtime::NativeLinux => Distribution::Linux,
        Runtime::NativeWindows | Runtime::SteamProton => Distribution::Windows,
    };
    let bootstrap_matches_distribution = matches!(
        (release.distribution, release.bootstrap),
        (Distribution::Linux, Bootstrap::NativeWrapper { .. })
            | (Distribution::Windows, Bootstrap::WindowsProxy { .. })
    );
    let coreclr_matches_backend = match variant.backend {
        UnityBackend::Il2Cpp => release.coreclr.is_some(),
        UnityBackend::Mono => release.coreclr.is_none(),
    };

    release.game == variant.game
        && release.build == variant.build
        && release.backend == variant.backend
        && release.architecture == variant.architecture
        && release.distribution == distribution
        && bootstrap_matches_distribution
        && coreclr_matches_backend
}

fn release_components_present(release: &LoaderRelease<'_>) -> bool {
    let entrypoint = members_contain(release.members, release.entrypoint);
    let bootstrap = match release.bootstrap {
        Bootstrap::NativeWrapper { wrapper, library } => {
            members_contain(release.members, wrapper) && members_contain(release.members, library)
        }
        Bootstrap::WindowsProxy { proxy, config } => {
            members_contain(release.members, proxy) && members_contain(release.members, config)
        }
    };
    let coreclr = release
        .coreclr
        .is_none_or(|coreclr| members_contain(release.members, coreclr));
    entrypoint && bootstrap && coreclr
}

fn optional_path_equals(left: Option<&RelativePath>, right: &RelativePath) -> bool {
    left.is_some_and(|path| same_ascii(path.as_str(), right.as_str()))
}

pub fn loader_readiness(
    variant: VariantReview<'_>,
    scope: ProfileScope,
    loader: LoaderRequest<'_>,
) -> Result<LoaderIntent, Refusal> {
    gate_variant(variant)?;

    if loader.observed.scope != scope || scope.installation != variant.reviewed.installation {
        return Err(Refusal::WrongScope);
    }

    let approved = loader.approved;
    let observed = &loader.observed;

    if observed.release != approved.name {
        return Err(Refusal::LoaderMismatch);
    }
    if observed.artifact != approved.artifact {
        return Err(Refusal::ArtifactChanged);
    }
    if !release_matches_variant(&approved, variant.reviewed) {
        return Err(Refusal::LoaderMismatch);
    }
    if !same_member_set(observed.members, approved.members)
        || !release_components_present(&approved)
    {
        return Err(Refusal::LoaderIncomplete);
    }
    if !observed.enabled {
        return Err(Refusal::BootstrapNotReady);
    }
    if !optional_path_equals(observed.effective_target, approved.entrypoint) {
        return Err(Refusal::BootstrapNotReady);
    }
    match approved.coreclr {
        Some(coreclr) => {
            if !optional_path_equals(observed.effective_coreclr, coreclr) {
                return Err(Refusal::BootstrapNotReady);
            }
        }
        None => {
            if observed.effective_coreclr.is_some() {
                return Err(Refusal::BootstrapNotReady);
            }
        }
    }
    if variant.reviewed.runtime == Runtime::SteamProton {
        let Bootstrap::WindowsProxy { proxy, .. } = approved.bootstrap else {
            return Err(Refusal::BootstrapNotReady);
        };
        if !observed
            .proton_proxy
            .as_ref()
            .is_some_and(|candidate| same_ascii(candidate.as_str(), proxy.as_str()))
        {
            return Err(Refusal::BootstrapNotReady);
        }
    }

    Ok(LoaderIntent {
        scope,
        player: variant.reviewed.player.clone(),
        bootstrap: approved.bootstrap.clone(),
        entrypoint: approved.entrypoint.clone(),
    })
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

fn valid_package_component(component: &str) -> bool {
    !component.is_empty()
        && component
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn valid_package_id(id: &PackageId<'_>) -> bool {
    valid_package_component(id.namespace) && valid_package_component(id.name)
}

fn plugin_remainder(destination: &str) -> Option<&str> {
    destination.strip_prefix("BepInEx/plugins/")
}

fn destinations_collide(left: &str, right: &str) -> bool {
    let left = left.to_ascii_lowercase();
    let right = right.to_ascii_lowercase();
    if left == right {
        return true;
    }
    let left_prefix = format!("{left}/");
    let right_prefix = format!("{right}/");
    left.starts_with(&right_prefix) || right.starts_with(&left_prefix)
}

fn plan_has_collision(files: &[Placement]) -> bool {
    files.iter().enumerate().any(|(index, placement)| {
        files[index + 1..].iter().any(|other| {
            destinations_collide(placement.destination.as_str(), other.destination.as_str())
        })
    })
}

fn push_placement(
    files: &mut Vec<Placement>,
    member: usize,
    target: PlacementTarget,
    destination: &str,
) -> Result<(), Refusal> {
    let destination = RelativePath::parse(destination).map_err(|_| Refusal::UnroutedMember)?;
    files.push(Placement {
        member,
        target,
        destination,
    });
    Ok(())
}

fn plan_ordinary(
    scope: ProfileScope,
    package: Option<PackageId<'_>>,
    members: &[ClassifiedMember],
) -> Result<InstallPlan, Refusal> {
    let mut files = Vec::new();
    for member in members {
        match member.role {
            MemberRole::Metadata => continue,
            MemberRole::Unrouted => return Err(Refusal::UnroutedMember),
            MemberRole::Core | MemberRole::Bootstrap | MemberRole::BackendSupport => {
                return Err(Refusal::ProtectedMember);
            }
            MemberRole::Patcher | MemberRole::MonoMod => {
                let destination = member.destination.as_ref().ok_or(Refusal::UnroutedMember)?;
                push_placement(
                    &mut files,
                    member.member,
                    PlacementTarget::ProfileView,
                    destination.as_str(),
                )?;
            }
            MemberRole::Config => {
                let destination = member.destination.as_ref().ok_or(Refusal::UnroutedMember)?;
                push_placement(
                    &mut files,
                    member.member,
                    PlacementTarget::PrivateConfigSeed,
                    destination.as_str(),
                )?;
            }
            MemberRole::Plugin => {
                let destination = member.destination.as_ref().ok_or(Refusal::UnroutedMember)?;
                let relative =
                    plugin_remainder(destination.as_str()).ok_or(Refusal::UnroutedMember)?;
                let namespaced = match package {
                    Some(id) => format!("BepInEx/plugins/{}-{}/{relative}", id.namespace, id.name),
                    None => destination.as_str().to_owned(),
                };
                push_placement(
                    &mut files,
                    member.member,
                    PlacementTarget::ProfileView,
                    &namespaced,
                )?;
            }
        }
    }
    if plan_has_collision(&files) {
        return Err(Refusal::PathCollision);
    }
    Ok(InstallPlan { scope, files })
}

fn plan_loader(
    scope: ProfileScope,
    variant: &Variant,
    release: &LoaderRelease<'_>,
    artifact: Revision,
    members: &[ClassifiedMember],
) -> Result<InstallPlan, Refusal> {
    if artifact != release.artifact {
        return Err(Refusal::ArtifactChanged);
    }
    if !release_matches_variant(release, variant) {
        return Err(Refusal::LoaderMismatch);
    }

    let mut files = Vec::new();
    for member in members {
        match member.role {
            MemberRole::Metadata => continue,
            MemberRole::Unrouted => return Err(Refusal::ProtectedMember),
            _ => {
                let destination = member
                    .destination
                    .as_ref()
                    .ok_or(Refusal::ProtectedMember)?;
                if !members_contain(release.members, destination) {
                    return Err(Refusal::ProtectedMember);
                }
                push_placement(
                    &mut files,
                    member.member,
                    PlacementTarget::ProfileView,
                    destination.as_str(),
                )?;
            }
        }
    }

    let complete = release
        .members
        .iter()
        .all(|approved| members_contain_from(files.as_slice(), approved));
    if !complete {
        return Err(Refusal::LoaderIncomplete);
    }
    if plan_has_collision(&files) {
        return Err(Refusal::PathCollision);
    }
    Ok(InstallPlan { scope, files })
}

fn members_contain_from(files: &[Placement], path: &RelativePath) -> bool {
    files
        .iter()
        .any(|placement| same_ascii(placement.destination.as_str(), path.as_str()))
}

pub fn plan_install(
    variant: VariantReview<'_>,
    reviewed: ProfileScope,
    current: ProfileScope,
    kind: PackageKind<'_>,
    members: &[RelativePath],
) -> Result<InstallPlan, Refusal> {
    gate_variant(variant)?;
    if current != reviewed || reviewed.installation != variant.reviewed.installation {
        return Err(Refusal::WrongScope);
    }

    let classified = classify_members(variant.reviewed.game, members);
    match kind {
        PackageKind::LocalMod => plan_ordinary(reviewed, None, &classified),
        PackageKind::Thunderstore(id) => {
            if !valid_package_id(&id) {
                return Err(Refusal::InvalidPackageId);
            }
            plan_ordinary(reviewed, Some(id), &classified)
        }
        PackageKind::Loader { approved, artifact } => {
            plan_loader(reviewed, variant.reviewed, &approved, artifact, &classified)
        }
    }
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
    expected: ProfileScope,
    selection: ProfileScope,
    required: &[PackagePin<'a>],
    selected: &[SelectedPackage<'a>],
) -> Result<Vec<DependencyIssue<'a>>, Refusal> {
    if expected != selection {
        return Err(Refusal::WrongScope);
    }

    let mut issues = Vec::new();
    let mut handled: Vec<PackageId<'a>> = Vec::new();

    for pin in required {
        if handled.contains(&pin.id) {
            continue;
        }
        handled.push(pin.id);

        let required_versions: Vec<&str> = required
            .iter()
            .filter(|candidate| candidate.id == pin.id)
            .map(|candidate| candidate.version)
            .collect();
        if required_versions
            .iter()
            .any(|version| !same_ascii(version, required_versions[0]))
        {
            issues.push(DependencyIssue::Conflict(pin.id));
            continue;
        }

        let enabled: Vec<&PackagePin<'a>> = selected
            .iter()
            .filter(|candidate| candidate.enabled && candidate.package.id == pin.id)
            .map(|candidate| &candidate.package)
            .collect();
        if enabled
            .iter()
            .any(|candidate| !same_ascii(candidate.version, enabled[0].version))
        {
            issues.push(DependencyIssue::Conflict(pin.id));
            continue;
        }

        match enabled.first() {
            None => issues.push(DependencyIssue::Missing(*pin)),
            Some(candidate) if !same_ascii(candidate.version, pin.version) => {
                issues.push(DependencyIssue::VersionMismatch {
                    required: *pin,
                    selected: candidate.version,
                });
            }
            Some(_) => {}
        }
    }

    Ok(issues)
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

fn user_root(anchor: UserAnchor, relative: &str) -> Option<UserRootCandidate> {
    RelativePath::parse(relative)
        .ok()
        .map(|relative| UserRootCandidate { anchor, relative })
}

fn ancestors(values: &[Option<UserRootCandidate>]) -> Vec<UserRootCandidate> {
    values.iter().flatten().cloned().collect()
}

pub fn user_root_candidates(
    context: UserRootContext<'_>,
) -> Result<Vec<UserRootCandidate>, Refusal> {
    match context {
        UserRootContext::DaggerfallUnity { runtime, portable } => {
            let candidate = if portable {
                user_root(UserAnchor::Install, "PortableAppdata/Saves")
            } else {
                match runtime {
                    Runtime::NativeLinux => user_root(
                        UserAnchor::NativeXdgConfig,
                        "unity3d/Daggerfall Workshop/Daggerfall Unity/Saves",
                    ),
                    Runtime::NativeWindows => user_root(
                        UserAnchor::WindowsLocalLow,
                        "Daggerfall Workshop/Daggerfall Unity/Saves",
                    ),
                    Runtime::SteamProton => None,
                }
            };
            Ok(ancestors(&[candidate]))
        }
        UserRootContext::BepInEx(review) => {
            let variant = review.reviewed;
            let Some(app) = variant.app else {
                return Ok(Vec::new());
            };
            let policy = title_policy(variant.game).ok_or(Refusal::WrongVariant)?;
            if app != policy.app {
                return Err(Refusal::WrongVariant);
            }

            let candidates = match variant.game {
                Game::Valheim => match variant.runtime {
                    Runtime::NativeLinux => vec![
                        user_root(UserAnchor::NativeXdgConfig, "unity3d/IronGate/Valheim"),
                        user_root(UserAnchor::SteamAccount, "892970"),
                    ],
                    Runtime::SteamProton => vec![
                        user_root(UserAnchor::ProtonLocalLow(app), "IronGate/Valheim"),
                        user_root(UserAnchor::SteamAccount, "892970"),
                    ],
                    Runtime::NativeWindows => vec![
                        user_root(UserAnchor::WindowsLocalLow, "IronGate/Valheim"),
                        user_root(UserAnchor::SteamAccount, "892970"),
                    ],
                },
                Game::RiskOfRain2 => vec![user_root(
                    UserAnchor::SteamAccount,
                    "632360/remote/UserProfiles",
                )],
                Game::LethalCompany => match variant.runtime {
                    Runtime::NativeLinux => vec![user_root(
                        UserAnchor::NativeXdgConfig,
                        "unity3d/ZeekerssRBLX/Lethal Company",
                    )],
                    Runtime::SteamProton => vec![user_root(
                        UserAnchor::ProtonLocalLow(app),
                        "ZeekerssRBLX/Lethal Company",
                    )],
                    Runtime::NativeWindows => vec![user_root(
                        UserAnchor::WindowsLocalLow,
                        "ZeekerssRBLX/Lethal Company",
                    )],
                },
                Game::Subnautica | Game::SubnauticaBelowZero => {
                    vec![user_root(UserAnchor::Install, "SNAppData/SavedGames")]
                }
                Game::NivalisNights => match variant.runtime {
                    Runtime::NativeLinux => vec![user_root(
                        UserAnchor::NativeXdgConfig,
                        "unity3d/ION LANDS/Nivalis Nights",
                    )],
                    Runtime::SteamProton => vec![user_root(
                        UserAnchor::ProtonLocalLow(app),
                        "ION LANDS/Nivalis Nights",
                    )],
                    Runtime::NativeWindows => vec![user_root(
                        UserAnchor::WindowsLocalLow,
                        "ION LANDS/Nivalis Nights",
                    )],
                },
                Game::GraveyardKeeper2 => match variant.runtime {
                    Runtime::NativeLinux => vec![user_root(
                        UserAnchor::NativeXdgConfig,
                        "unity3d/Lazy Bear Games/Graveyard Keeper 2",
                    )],
                    Runtime::SteamProton => vec![user_root(
                        UserAnchor::ProtonLocalLow(app),
                        "Lazy Bear Games/Graveyard Keeper 2",
                    )],
                    Runtime::NativeWindows => vec![user_root(
                        UserAnchor::WindowsLocalLow,
                        "Lazy Bear Games/Graveyard Keeper 2",
                    )],
                },
                Game::Inscryption => Vec::new(),
            };
            Ok(ancestors(&candidates))
        }
    }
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

fn config_relative(path: &str) -> Option<&str> {
    let prefix = "BepInEx/config/";
    if path.len() >= prefix.len() && same_ascii(&path[..prefix.len()], prefix) {
        Some(&path[prefix.len()..])
    } else {
        None
    }
}

pub fn plan_config_capture(
    run: RunScope,
    before: RunInventory<'_>,
    after: RunInventory<'_>,
) -> Result<Vec<RelativePath>, Refusal> {
    if before.run != run || after.run != run {
        return Err(Refusal::WrongScope);
    }
    if !before.owned || !after.owned {
        return Err(Refusal::UnownedOutput);
    }

    let mut additions = Vec::new();
    for member in after.members {
        let Some(relative) = config_relative(member.as_str()) else {
            continue;
        };
        if relative.is_empty() {
            continue;
        }
        let existed = before.members.iter().any(|previous| {
            config_relative(previous.as_str())
                .is_some_and(|previous| same_ascii(previous, relative))
        });
        if existed {
            continue;
        }
        let duplicate = additions.iter().any(|existing: &RelativePath| {
            config_relative(existing.as_str())
                .is_some_and(|existing| same_ascii(existing, relative))
        });
        if !duplicate {
            additions.push(member.clone());
        }
    }
    Ok(additions)
}
