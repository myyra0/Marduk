//! P14 pure policy surface; see `docs/research/game-family-fromsoftware.md`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

use crate::behaviour::{
    BehaviourBlocker, BehaviourDeployPlan, DeployContext, FileWrite, ImportOutcome, LauncherPlan,
    SocketMeta,
};
use crate::features::layout::{LayoutError, LayoutMapping, MappedFile};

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
pub enum SaveRoot {
    Roaming,
    Documents,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveAccountKind {
    None,
    SteamId64Decimal,
    SteamId64Hex,
    BoundDirectory,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavePolicy {
    pub root: SaveRoot,
    pub base: &'static str,
    pub file: &'static str,
    pub account: SaveAccountKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitlePolicy {
    pub app: u32,
    pub me3_game: Option<&'static str>,
    pub routes: &'static [LoadRoute],
    pub merge: bool,
    pub exe: &'static str,
    pub architecture: Architecture,
    pub flat_assets: bool,
    pub merge_versions: &'static [u32],
    pub save: SavePolicy,
}

const ME3: &[LoadRoute] = &[LoadRoute::Me3];
const ME3_ME2: &[LoadRoute] = &[LoadRoute::Me3, LoadRoute::Me2];
const LOOSE: &[LoadRoute] = &[LoadRoute::Loose];
const ER_MERGE_VERSIONS: &[u32] = &[11240023, 11601000];
const NO_MERGE_VERSIONS: &[u32] = &[];

const ER_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "EldenRing",
    file: "ER0000.sl2",
    account: SaveAccountKind::SteamId64Decimal,
};
const NIGHTREIGN_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "Nightreign",
    file: "NR0000.sl2",
    account: SaveAccountKind::SteamId64Decimal,
};
const ARMORED_CORE_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "ArmoredCore6",
    file: "AC60000.sl2",
    account: SaveAccountKind::SteamId64Decimal,
};
const DARK_SOULS_III_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "DarkSoulsIII",
    file: "DS30000.sl2",
    account: SaveAccountKind::SteamId64Hex,
};
const DARK_SOULS_II_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "DarkSoulsII",
    file: "DARKSII0000.sl2",
    account: SaveAccountKind::SteamId64Hex,
};
const DARK_SOULS_II_SCHOLAR_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "DarkSoulsII",
    file: "DS2SOFS0000.sl2",
    account: SaveAccountKind::SteamId64Hex,
};
const SEKIRO_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Roaming,
    base: "Sekiro",
    file: "S0000.sl2",
    account: SaveAccountKind::SteamId64Decimal,
};
const DARK_SOULS_PTDE_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Documents,
    base: "NBGI/DarkSouls",
    file: "DRAKS0005.sl2",
    account: SaveAccountKind::None,
};
const DARK_SOULS_REMASTERED_SAVE: SavePolicy = SavePolicy {
    root: SaveRoot::Documents,
    base: "NBGI/DARK SOULS REMASTERED",
    file: "DRAKS0005.sl2",
    account: SaveAccountKind::BoundDirectory,
};

pub fn title_policy(game: Game) -> TitlePolicy {
    let (me3_game, routes, merge, exe, architecture, flat_assets, merge_versions, save) = match game
    {
        Game::EldenRing => (
            Some("eldenring"),
            ME3_ME2,
            true,
            "Game/eldenring.exe",
            Architecture::X64,
            true,
            ER_MERGE_VERSIONS,
            ER_SAVE,
        ),
        Game::Nightreign => (
            Some("nightreign"),
            ME3,
            false,
            "Game/nightreign.exe",
            Architecture::X64,
            true,
            NO_MERGE_VERSIONS,
            NIGHTREIGN_SAVE,
        ),
        Game::ArmoredCoreVi => (
            Some("armoredcore6"),
            ME3_ME2,
            false,
            "Game/armoredcore6.exe",
            Architecture::X64,
            false,
            NO_MERGE_VERSIONS,
            ARMORED_CORE_SAVE,
        ),
        Game::DarkSoulsIii => (
            Some("darksouls3"),
            ME3_ME2,
            false,
            "Game/DarkSoulsIII.exe",
            Architecture::X64,
            false,
            NO_MERGE_VERSIONS,
            DARK_SOULS_III_SAVE,
        ),
        Game::Sekiro => (
            Some("sekiro"),
            ME3,
            false,
            "sekiro.exe",
            Architecture::X64,
            false,
            NO_MERGE_VERSIONS,
            SEKIRO_SAVE,
        ),
        Game::DarkSoulsIiScholar => (
            None,
            LOOSE,
            false,
            "Game/DarkSoulsII.exe",
            Architecture::X64,
            false,
            NO_MERGE_VERSIONS,
            DARK_SOULS_II_SCHOLAR_SAVE,
        ),
        Game::DarkSoulsIi => (
            None,
            LOOSE,
            false,
            "Game/DarkSoulsII.exe",
            Architecture::X86,
            false,
            NO_MERGE_VERSIONS,
            DARK_SOULS_II_SAVE,
        ),
        Game::DarkSoulsPtde => (
            None,
            LOOSE,
            false,
            "DATA/DARKSOULS.exe",
            Architecture::X86,
            false,
            NO_MERGE_VERSIONS,
            DARK_SOULS_PTDE_SAVE,
        ),
        Game::DarkSoulsRemastered => (
            None,
            LOOSE,
            false,
            "DarkSoulsRemastered.exe",
            Architecture::X64,
            false,
            NO_MERGE_VERSIONS,
            DARK_SOULS_REMASTERED_SAVE,
        ),
    };
    TitlePolicy {
        app: match game {
            Game::EldenRing => 1245620,
            Game::Nightreign => 2622380,
            Game::ArmoredCoreVi => 1888160,
            Game::DarkSoulsIii => 374320,
            Game::Sekiro => 814380,
            Game::DarkSoulsIiScholar => 335300,
            Game::DarkSoulsIi => 236430,
            Game::DarkSoulsPtde => 211420,
            Game::DarkSoulsRemastered => 570940,
        },
        me3_game,
        routes,
        merge,
        exe,
        architecture,
        flat_assets,
        merge_versions,
        save,
    }
}

/// The one family identity a bundled title key names. Unknown keys have no
/// FromSoftware policy; a user socket that borrows this behaviour stays on the
/// generic loose route.
pub fn game_for_id(id: &str) -> Option<Game> {
    Some(match id {
        "elden_ring" => Game::EldenRing,
        "nightreign" => Game::Nightreign,
        "armored_core_6" => Game::ArmoredCoreVi,
        "dark_souls_3" => Game::DarkSoulsIii,
        "sekiro" => Game::Sekiro,
        "darksouls" => Game::DarkSoulsPtde,
        "dark_souls_2" => Game::DarkSoulsIi,
        "dark_souls_2_sotfs" => Game::DarkSoulsIiScholar,
        "dark_souls_remastered" => Game::DarkSoulsRemastered,
        _ => return None,
    })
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

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Top-level DVDBND trees a package may root at, or retain below `mod/`.
const ASSET_DIRS: &[&str] = &[
    "_backup", "_unknown", "action", "asset", "chr", "cutscene", "event", "font", "map",
    "material", "menu", "movie", "msg", "other", "param", "parts", "script", "sd", "sfx", "shader",
    "sound",
];

/// Support libraries and rival loaders that are never a selectable native DLL.
const IGNORED_DLLS: &[&str] = &[
    "modengine2.dll",
    "mod_loader.dll",
    "lua.dll",
    "zlib1.dll",
    "hooklibraryx64.dll",
    "minhook.x64.dll",
    "me3_mod_host.dll",
];

/// DLL names the game's import table loads beside the executable.
const PROXY_LOADER_DLLS: &[&str] = &[
    "dinput8.dll",
    "dxgi.dll",
    "d3d11.dll",
    "winmm.dll",
    "version.dll",
];

/// Loader configuration shipped beside its proxy DLL.
const PROXY_LOADER_SIDECARS: &[&str] = &["mod_loader_config.ini"];

fn is_asset_dir(name: &str) -> bool {
    ASSET_DIRS
        .iter()
        .any(|candidate| same_ascii(name, candidate))
}

fn is_ignored_dll(name: &str) -> bool {
    IGNORED_DLLS
        .iter()
        .any(|candidate| same_ascii(name, candidate))
}

fn is_proxy_loader(name: &str) -> bool {
    PROXY_LOADER_DLLS
        .iter()
        .any(|candidate| same_ascii(name, candidate))
}

fn is_proxy_sidecar(name: &str) -> bool {
    PROXY_LOADER_SIDECARS
        .iter()
        .any(|candidate| same_ascii(name, candidate))
}

/// Bare flat binders whose extension names the tree the engine reads them from.
fn flat_destination(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let tables = [
        (".anibnd.dcx", "chr"),
        (".chrbnd.dcx", "chr"),
        (".partsbnd.dcx", "parts"),
    ];
    tables
        .iter()
        .find(|(suffix, _)| lower.ends_with(suffix))
        .map(|(_, destination)| *destination)
}

fn is_selectable_dll(member: &RelativePath) -> bool {
    let name = file_name(member.as_str());
    name.to_ascii_lowercase().ends_with(".dll") && !is_ignored_dll(name) && !is_proxy_loader(name)
}

/// Companion folder of a DLL mod: `<dir>/<stem>/`.
fn companion_prefix(dll: &str) -> Option<String> {
    let (directory, name) = match dll.rsplit_once('/') {
        Some((directory, name)) => (Some(directory), name),
        None => (None, dll),
    };
    let stem = name.rsplit_once('.').map(|(stem, _)| stem)?;
    if stem.is_empty() {
        return None;
    }
    Some(match directory {
        Some(directory) if !directory.is_empty() => format!("{directory}/{stem}/"),
        _ => format!("{stem}/"),
    })
}

fn is_companion(path: &str, members: &[RelativePath], selected: &[usize]) -> bool {
    let lower = path.to_ascii_lowercase();
    selected.iter().any(|&index| {
        companion_prefix(members[index].as_str())
            .is_some_and(|prefix| lower.starts_with(&prefix.to_ascii_lowercase()))
    })
}

fn classify_tree(policy: &TitlePolicy, path: &str) -> Option<(MemberRole, String)> {
    let mut components = path.split('/');
    let first = components.next()?;
    let rest: Vec<&str> = components.collect();
    if rest.is_empty() {
        if same_ascii(first, "regulation.bin") {
            return Some((MemberRole::Regulation, "regulation.bin".to_owned()));
        }
        if policy.flat_assets {
            return flat_destination(first)
                .map(|destination| (MemberRole::Asset, format!("{destination}/{first}")));
        }
        return None;
    }
    is_asset_dir(first).then(|| (MemberRole::Asset, path.to_owned()))
}

/// Strip only the recognized `mod/` wrapper, then keep an evidenced tree.
fn classify_asset(policy: &TitlePolicy, path: &str) -> Option<(MemberRole, String)> {
    match path.split_once('/') {
        Some((first, remainder)) if same_ascii(first, "mod") && !remainder.is_empty() => {
            classify_tree(policy, remainder)
        }
        _ => classify_tree(policy, path),
    }
}

pub fn classify_members(
    game: Game,
    members: &[RelativePath],
    dlls: Option<DllSelection<'_>>,
) -> Result<Vec<Placement>, Refusal> {
    let mut selected: Vec<usize> = Vec::new();
    if let Some(selection) = dlls {
        for &index in selection.members {
            let Some(member) = members.get(index) else {
                return Err(Refusal::InvalidDllSelection);
            };
            if selected.contains(&index) || !is_selectable_dll(member) {
                return Err(Refusal::InvalidDllSelection);
            }
            selected.push(index);
        }
    }
    let route = dlls.map(|selection| selection.route);
    let policy = title_policy(game);
    let mut placements: Vec<Placement> = Vec::new();

    for (source, member) in members.iter().enumerate() {
        let spelling = member.as_str();
        let name = file_name(spelling);
        let (role, destination) = if selected.contains(&source) {
            let role = match route {
                Some(DllRoute::Proxy) => MemberRole::ProxyDll,
                _ => MemberRole::NativeDll,
            };
            (role, spelling.to_owned())
        } else if is_companion(spelling, members, &selected) {
            if route != Some(DllRoute::Proxy) {
                continue;
            }
            (MemberRole::DllSidecar, spelling.to_owned())
        } else if is_proxy_loader(name) {
            (MemberRole::ProxyCandidate, spelling.to_owned())
        } else if name.to_ascii_lowercase().ends_with(".dll") {
            continue;
        } else if is_proxy_sidecar(name) {
            (MemberRole::ProxySidecar, spelling.to_owned())
        } else {
            let Some(asset) = classify_asset(&policy, spelling) else {
                continue;
            };
            asset
        };

        let path = RelativePath::parse(&destination).map_err(|_| Refusal::Unreviewed)?;
        placements.push(Placement { source, role, path });
    }

    let mut seen: Vec<String> = Vec::new();
    for placement in &placements {
        let key = placement.path.as_str().to_ascii_lowercase();
        if seen.contains(&key) {
            return Err(Refusal::DestinationCollision);
        }
        seen.push(key);
    }

    Ok(placements)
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
    game: Game,
    runtime: Runtime,
    executable: RelativePath,
    architecture: Architecture,
    build: Revision,
    installation: u64,
}

fn is_title_executable(policy: &TitlePolicy, path: &RelativePath) -> bool {
    let spelling = path.as_str();
    if same_ascii(spelling, policy.exe) {
        return true;
    }
    !spelling.contains('/') && same_ascii(spelling, file_name(policy.exe))
}

/// Require reviewed title identity, edition and executable plus an actual
/// observation of the same install; a launcher stub is never identity.
pub fn gate_variant(
    reviewed: &VariantEvidence<'_>,
    current: &VariantEvidence<'_>,
    required_dlc: Option<u32>,
) -> Result<CheckedVariant, Refusal> {
    if reviewed.game != current.game {
        return Err(Refusal::WrongVariant);
    }
    let policy = title_policy(reviewed.game);
    if !is_title_executable(&policy, &reviewed.executable)
        || !is_title_executable(&policy, &current.executable)
    {
        return Err(Refusal::WrongVariant);
    }
    for evidence in [reviewed, current] {
        if evidence.app.is_some_and(|app| app != policy.app) {
            return Err(Refusal::WrongVariant);
        }
        if evidence.architecture != policy.architecture {
            return Err(Refusal::WrongVariant);
        }
    }
    if required_dlc.is_some_and(|dlc| !current.dlc.contains(&dlc)) {
        return Err(Refusal::MissingDlc);
    }
    if reviewed.app != current.app
        || reviewed.runtime != current.runtime
        || reviewed.architecture != current.architecture
        || reviewed.build != current.build
        || reviewed.installation != current.installation
    {
        return Err(Refusal::StaleVariant);
    }
    Ok(CheckedVariant {
        game: current.game,
        runtime: current.runtime,
        executable: current.executable.clone(),
        architecture: current.architecture,
        build: current.build,
        installation: current.installation,
    })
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

fn require_components(
    evidence: &LaunchEvidence<'_>,
    variant: &CheckedVariant,
    required: &[ComponentKind],
) -> Result<(), Refusal> {
    let Some(release) = evidence.release else {
        return Err(Refusal::MissingComponent);
    };
    if required
        .iter()
        .any(|kind| !evidence.components.iter().any(|part| part.kind == *kind))
    {
        return Err(Refusal::MissingComponent);
    }
    for part in evidence
        .components
        .iter()
        .filter(|part| required.contains(&part.kind))
    {
        if part.release != release
            || part.architecture != variant.architecture
            || part.runtime != variant.runtime
        {
            return Err(Refusal::ComponentMismatch);
        }
    }
    Ok(())
}

fn require_profile(
    evidence: &LaunchEvidence<'_>,
    variant: &CheckedVariant,
    scope: ProfileScope,
    route: LoadRoute,
) -> Result<(), Refusal> {
    let Some(profile) = evidence.profile else {
        return Err(Refusal::ProfileMismatch);
    };
    if profile.scope != scope
        || profile.game != variant.game
        || profile.route != route
        || profile.runtime != variant.runtime
    {
        return Err(Refusal::ProfileMismatch);
    }
    Ok(())
}

/// Check a reviewed offline route from a component set, profile binding, host
/// access and any separately reviewed proxy; no tool is run here.
pub fn loader_readiness(
    variant: &CheckedVariant,
    scope: ProfileScope,
    evidence: LaunchEvidence<'_>,
) -> Result<LaunchIntent, Refusal> {
    if evidence.mode != LaunchMode::ReviewedOffline {
        return Err(Refusal::OfflineReviewRequired);
    }
    if scope.installation != variant.installation {
        return Err(Refusal::ProfileMismatch);
    }
    let policy = title_policy(variant.game);
    if !policy.routes.contains(&evidence.route) {
        return Err(Refusal::UnsupportedRoute);
    }

    let mut proxy_revision = None;
    match evidence.route {
        LoadRoute::Me3 => {
            require_components(
                &evidence,
                variant,
                &[
                    ComponentKind::Me3Cli,
                    ComponentKind::Me3Launcher,
                    ComponentKind::Me3Host,
                ],
            )?;
            require_profile(&evidence, variant, scope, LoadRoute::Me3)?;
            if !evidence.host_access {
                return Err(Refusal::HostAccess);
            }
            if let Some(proxy) = evidence.proxy {
                if proxy.scope != scope
                    || proxy.game != variant.game
                    || proxy.runtime != variant.runtime
                    || proxy.reviewed_revision != proxy.current_revision
                {
                    return Err(Refusal::ProxyMismatch);
                }
                proxy_revision = Some(proxy.reviewed_revision);
            }
        }
        LoadRoute::Me2 => {
            require_components(
                &evidence,
                variant,
                &[ComponentKind::Me2Launcher, ComponentKind::Me2Runtime],
            )?;
            require_profile(&evidence, variant, scope, LoadRoute::Me2)?;
        }
        LoadRoute::Loose => {
            if !evidence.active_loose {
                return Err(Refusal::LooseLoadingUnproved);
            }
        }
    }

    Ok(LaunchIntent {
        scope,
        game: variant.game,
        executable: variant.executable.clone(),
        build: variant.build,
        route: evidence.route,
        runtime: variant.runtime,
        proxy_revision,
    })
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

struct WrittenCell<'a> {
    table: &'a str,
    row: i64,
    field: &'a str,
    writer: u64,
}

fn record_field<'a>(
    cells: &mut Vec<WrittenCell<'a>>,
    deletions: &[(&'a str, i64, u64)],
    conflicts: &mut Vec<ParamConflict<'a>>,
    id: u64,
    table: &'a str,
    row: i64,
    field: &'a str,
) {
    let prior = cells
        .iter()
        .find(|cell| cell.table == table && cell.row == row && cell.field == field)
        .map(|cell| cell.writer)
        .or_else(|| {
            deletions
                .iter()
                .find(|(deleted_table, deleted_row, _)| {
                    *deleted_table == table && *deleted_row == row
                })
                .map(|(_, _, writer)| *writer)
        });
    if let Some(prior) = prior
        && prior != id
    {
        conflicts.push(ParamConflict {
            table,
            row,
            field: Some(field),
            prior,
            winner: id,
        });
    }
    match cells
        .iter_mut()
        .find(|cell| cell.table == table && cell.row == row && cell.field == field)
    {
        Some(cell) => cell.writer = id,
        None => cells.push(WrittenCell {
            table,
            row,
            field,
            writer: id,
        }),
    }
}

/// Plan from already decoded PARAM deltas. The caller owns format validation,
/// historical-basis proof and publication; this keeps order and overlaps.
pub fn plan_regulation_merge<'a>(
    reviewed: VanillaBasis,
    current: VanillaBasis,
    historical: &[VanillaBasis],
    low_to_high: &[RegulationSource<'a>],
) -> Result<MergePlan<'a>, Refusal> {
    let policy = title_policy(reviewed.game);
    if !policy.merge {
        return Err(Refusal::UnsupportedMerge);
    }
    if reviewed != current {
        return Err(Refusal::BaselineChanged);
    }
    if !policy.merge_versions.contains(&reviewed.param_version) {
        return Err(Refusal::UnverifiedRegulation);
    }

    let mut contributors: Vec<&RegulationSource<'a>> = Vec::new();
    for source in low_to_high {
        if !source.enabled || source.generated {
            continue;
        }
        if source.basis.game != reviewed.game {
            return Err(Refusal::ForeignRegulation);
        }
        if source.basis != reviewed && !historical.contains(&source.basis) {
            return Err(Refusal::UnverifiedRegulation);
        }
        contributors.push(source);
    }
    if contributors.len() < 2 {
        return Err(Refusal::TooFewContributors);
    }

    let mut edits: Vec<(u64, ParamDelta<'a>)> = Vec::new();
    let mut cells: Vec<WrittenCell<'a>> = Vec::new();
    let mut deletions: Vec<(&'a str, i64, u64)> = Vec::new();
    let mut conflicts: Vec<ParamConflict<'a>> = Vec::new();

    for source in contributors {
        for delta in source.edits {
            edits.push((source.id, *delta));
            match delta.op {
                ParamOp::SetField(field, _) => record_field(
                    &mut cells,
                    &deletions,
                    &mut conflicts,
                    source.id,
                    delta.table,
                    delta.row,
                    field,
                ),
                ParamOp::SetRow(fields) => {
                    for (field, _) in fields {
                        record_field(
                            &mut cells,
                            &deletions,
                            &mut conflicts,
                            source.id,
                            delta.table,
                            delta.row,
                            field,
                        );
                    }
                }
                ParamOp::DeleteRow => {
                    for cell in cells
                        .iter_mut()
                        .filter(|cell| cell.table == delta.table && cell.row == delta.row)
                    {
                        if cell.writer != source.id {
                            conflicts.push(ParamConflict {
                                table: delta.table,
                                row: delta.row,
                                field: Some(cell.field),
                                prior: cell.writer,
                                winner: source.id,
                            });
                        }
                        cell.writer = source.id;
                    }
                    match deletions
                        .iter_mut()
                        .find(|(table, row, _)| *table == delta.table && *row == delta.row)
                    {
                        Some((_, _, writer)) => *writer = source.id,
                        None => deletions.push((delta.table, delta.row, source.id)),
                    }
                }
            }
        }
    }

    Ok(MergePlan {
        basis: reviewed,
        edits,
        conflicts,
    })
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

/// SteamID64 of account 0; a smaller value is a 32-bit account ID, not an
/// individual account spelling.
const STEAM_ID64_BASE: u64 = 76_561_197_960_265_728;

/// One default-save candidate from an explicit called-provided root role. No
/// account scan, sibling fallback, prefix guess or directory creation.
pub fn user_root_candidates(game: Game, roots: UserRoots<'_>) -> Vec<PathBuf> {
    let policy = title_policy(game);
    let app = match roots.runtime {
        SaveRuntime::WindowsSteam { app } | SaveRuntime::SteamProton { app } => app,
    };
    if app != policy.app {
        return Vec::new();
    }
    let root = match policy.save.root {
        SaveRoot::Roaming => roots.roaming,
        SaveRoot::Documents => roots.documents,
    };
    let Some(root) = root else {
        return Vec::new();
    };
    if !root.is_absolute() {
        return Vec::new();
    }

    let mut path = root.join(policy.save.base);
    match (policy.save.account, roots.account) {
        (SaveAccountKind::None, _) => {}
        (SaveAccountKind::SteamId64Decimal, Some(SaveAccount::SteamId64(id)))
        | (SaveAccountKind::SteamId64Hex, Some(SaveAccount::SteamId64(id)))
            if id >= STEAM_ID64_BASE =>
        {
            if policy.save.account == SaveAccountKind::SteamId64Hex {
                path.push(format!("{id:016x}"));
            } else {
                path.push(id.to_string());
            }
        }
        (SaveAccountKind::BoundDirectory, Some(SaveAccount::BoundDirectory(directory))) => {
            if directory.as_str().contains('/') {
                return Vec::new();
            }
            path.push(directory.as_str());
        }
        _ => return Vec::new(),
    }
    path.push(policy.save.file);
    vec![path]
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

/// Additions under a reviewed output root for the same owned run. Existing or
/// missing files are never adopted, and nothing is cleaned up or published.
pub fn plan_runtime_capture(
    scope: RunScope,
    owned_private_view: bool,
    output: &RelativePath,
    before: RunInventory<'_>,
    after: RunInventory<'_>,
) -> Result<Vec<RelativePath>, Refusal> {
    if !owned_private_view || before.scope != scope || after.scope != scope {
        return Err(Refusal::UnownedRun);
    }
    let prefix = format!("{}/", output.as_str().to_ascii_lowercase());
    let mut additions = Vec::new();
    for member in after.members {
        if !member.as_str().to_ascii_lowercase().starts_with(&prefix) {
            continue;
        }
        if before
            .members
            .iter()
            .any(|prior| same_ascii(prior.as_str(), member.as_str()))
        {
            continue;
        }
        additions.push(member.clone());
    }
    Ok(additions)
}

const ME3_PROFILE_FILENAME: &str = "marduk.me3";
const PROXY_MODS_DIR: &str = "mods";
const MAX_PACKAGE_DEPTH: usize = 4;

fn is_documentation(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.starts_with("readme") && lower.ends_with(".txt"))
        || lower.ends_with(".md")
        || lower.ends_with(".url")
        || lower.ends_with(".zip")
        || matches!(
            lower.as_str(),
            "info.xml" | "manifest.json" | "modinfo.ini" | "thumbs.db" | ".ds_store"
        )
}

/// The shallowest directory holding a DVDBND asset tree or a lone
/// `regulation.bin`, searched breadth-first four levels under the archive root.
fn package_root(entries: &[String]) -> Option<String> {
    let mut level = vec![String::new()];
    for _ in 0..MAX_PACKAGE_DEPTH {
        let mut candidates = Vec::new();
        for directory in &level {
            let prefix = if directory.is_empty() {
                String::new()
            } else {
                format!("{directory}/")
            };
            let mut found = false;
            for entry in entries {
                let Some(rest) = entry.strip_prefix(&prefix) else {
                    continue;
                };
                let mut components = rest.split('/');
                let first = components.next().unwrap_or("");
                if components.next().is_some() {
                    if is_asset_dir(first) {
                        found = true;
                        break;
                    }
                } else if same_ascii(first, "regulation.bin") {
                    found = true;
                    break;
                }
            }
            if found {
                candidates.push(directory.clone());
            }
        }
        if !candidates.is_empty() {
            candidates.sort();
            return Some(candidates.remove(0));
        }
        let mut next = Vec::new();
        for directory in &level {
            let prefix = if directory.is_empty() {
                String::new()
            } else {
                format!("{directory}/")
            };
            let mut seen = BTreeSet::new();
            for entry in entries {
                let Some(rest) = entry.strip_prefix(&prefix) else {
                    continue;
                };
                if let Some((child, tail)) = rest.split_once('/')
                    && !tail.is_empty()
                    && seen.insert(child.to_ascii_lowercase())
                {
                    next.push(if directory.is_empty() {
                        child.to_owned()
                    } else {
                        format!("{directory}/{child}")
                    });
                }
            }
        }
        level = next;
        if level.is_empty() {
            break;
        }
    }
    None
}

fn strip_directory(path: &str, directory: &str) -> Option<String> {
    path.strip_prefix(directory)?
        .strip_prefix('/')
        .map(str::to_owned)
}

fn validate_import_targets(targets: &[MappedFile]) -> Result<(), LayoutError> {
    let mut exact = BTreeSet::new();
    let mut folded = BTreeSet::new();
    for file in targets {
        let spelling = file.target.as_str();
        if !exact.insert(spelling.to_owned()) || !folded.insert(spelling.to_ascii_lowercase()) {
            return Err(LayoutError::InvalidPath);
        }
    }
    for file in targets {
        let components: Vec<&str> = file.target.as_str().split('/').collect();
        for end in 1..components.len() {
            if exact.contains(&components[..end].join("/")) {
                return Err(LayoutError::InvalidPath);
            }
        }
    }
    Ok(())
}

pub(crate) fn plan_import_fromsoftware(
    _socket: &SocketMeta<'_>,
    entries: &[RelativePath],
    _data_root_override: Option<&str>,
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|entry| {
        entry
            .as_str()
            .eq_ignore_ascii_case("fomod/ModuleConfig.xml")
    }) {
        return Err(LayoutError::UnsupportedInstaller);
    }
    let spellings: Vec<String> = entries
        .iter()
        .map(|entry| entry.as_str().to_owned())
        .collect();
    let root = package_root(&spellings);
    let mut mapping = LayoutMapping::None;
    let mut files = Vec::new();
    let mut ignored = Vec::new();
    for (source, entry) in spellings.iter().enumerate() {
        let mut path = match root.as_deref() {
            Some(root) if !root.is_empty() => match strip_directory(entry, root) {
                Some(stripped) => {
                    mapping = LayoutMapping::FamilyLayout;
                    stripped
                }
                None => entry.clone(),
            },
            _ => entry.clone(),
        };
        let name = file_name(&path).to_owned();
        if is_documentation(&name) {
            ignored.push(source);
            continue;
        }
        if let Some(destination) = flat_destination(&name) {
            let routed = format!("{destination}/{name}");
            if routed != path {
                mapping = LayoutMapping::FamilyLayout;
            }
            path = routed;
        }
        files.push(MappedFile {
            source,
            target: RelativePath::parse(&path).map_err(|_| LayoutError::InvalidPath)?,
        });
    }
    validate_import_targets(&files)?;
    Ok(ImportOutcome {
        mapping,
        files,
        ignored,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeployMember {
    Asset,
    Native,
    Proxy,
    ProxySidecar,
    Ignored,
}

fn classify_deploy_member(path: &RelativePath) -> DeployMember {
    let name = file_name(path.as_str());
    if is_proxy_loader(name) {
        DeployMember::Proxy
    } else if is_proxy_sidecar(name) {
        DeployMember::ProxySidecar
    } else if name.to_ascii_lowercase().ends_with(".dll") {
        if is_ignored_dll(name) {
            DeployMember::Ignored
        } else {
            DeployMember::Native
        }
    } else if is_documentation(name) {
        DeployMember::Ignored
    } else {
        DeployMember::Asset
    }
}

struct ModFiles<'a> {
    id: u64,
    files: Vec<&'a crate::behaviour::DeployInputFile<'a>>,
}

fn ordered_mods<'a>(ctx: &DeployContext<'a>) -> Vec<ModFiles<'a>> {
    let mut order: Vec<u64> = ctx.mod_order.to_vec();
    for file in ctx.placed_files {
        let id = file.source_package.parse::<u64>().unwrap_or(0);
        if !order.contains(&id) {
            order.push(id);
        }
    }
    order
        .into_iter()
        .filter_map(|id| {
            let files: Vec<_> = ctx
                .placed_files
                .iter()
                .filter(|file| file.source_package.parse::<u64>().ok() == Some(id))
                .collect();
            (!files.is_empty()).then_some(ModFiles { id, files })
        })
        .collect()
}

fn exe_directory(policy: &TitlePolicy) -> PathBuf {
    match Path::new(policy.exe).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::new(),
    }
}

fn game_root_path(directory: &Path, leaf: &str) -> Option<RelativePath> {
    RelativePath::parse(&directory.join(leaf).to_string_lossy().replace('\\', "/")).ok()
}

/// The generated profile lives beside the EML `mods/` directory, i.e. in the
/// directory that holds the title executable.
pub fn me3_profile_path(id: &str) -> Option<RelativePath> {
    let policy = title_policy(game_for_id(id)?);
    game_root_path(&exe_directory(&policy), ME3_PROFILE_FILENAME)
}

pub fn me3_launcher(id: &str, install_root: &Path) -> Option<LauncherPlan> {
    let policy = title_policy(game_for_id(id)?);
    let game = policy.me3_game?;
    let profile = install_root
        .join(exe_directory(&policy))
        .join(ME3_PROFILE_FILENAME);
    Some(LauncherPlan {
        program: "me3",
        args: vec![
            "launch".to_owned(),
            "-g".to_owned(),
            game.to_owned(),
            "-p".to_owned(),
            profile.to_string_lossy().into_owned(),
        ],
        requires: vec![profile],
    })
}

fn toml_string(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn sanitize_package_id(raw: &str, taken: &mut BTreeSet<String>) -> String {
    let mut id: String = raw
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
                character
            } else {
                '_'
            }
        })
        .collect();
    id = id.trim_matches('_').to_owned();
    if id.is_empty() {
        id = "mod".to_owned();
    }
    let base = id.clone();
    let mut suffix = 2;
    while !taken.insert(id.clone()) {
        id = format!("{base}_{suffix}");
        suffix += 1;
    }
    id
}

fn render_me3_profile(game: &str, packages: &[(String, PathBuf)], natives: &[PathBuf]) -> Vec<u8> {
    let mut text =
        String::from("# Generated by Marduk; edits are overwritten on the next deploy.\n");
    text.push_str("profileVersion = \"v1\"\n");
    text.push_str("start_online = false\n");
    text.push_str("disable_arxan = true\n");
    text.push_str("mem_patch = false\n");
    text.push_str("\n[[supports]]\n");
    text.push_str(&format!("game = {}\n", toml_string(game)));

    let mut previous: Option<&str> = None;
    for (id, path) in packages {
        text.push_str("\n[[packages]]\n");
        text.push_str(&format!("id = {}\n", toml_string(id)));
        text.push_str(&format!(
            "path = {}\n",
            toml_string(&path.to_string_lossy())
        ));
        if let Some(previous) = previous {
            text.push_str(&format!(
                "load_after = [{{ id = {}, optional = false }}]\n",
                toml_string(previous)
            ));
        }
        previous = Some(id);
    }
    for native in natives {
        text.push_str("\n[[natives]]\n");
        text.push_str(&format!(
            "path = {}\n",
            toml_string(&native.to_string_lossy())
        ));
    }
    text.into_bytes()
}

fn library_package_path(library: &Path, mod_id: u64, package_root: &str) -> PathBuf {
    let mut path = library.join(mod_id.to_string());
    for component in package_root.split('/').filter(|part| !part.is_empty()) {
        path.push(component);
    }
    path
}

pub(crate) fn plan_deploy_fromsoftware(
    ctx: &DeployContext<'_>,
    me3: bool,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    if !me3 {
        return plan_deploy_loose(ctx, plan);
    }
    let policy = game_for_id(ctx.socket.id)
        .map(title_policy)
        .ok_or_else(|| BehaviourBlocker::UnsupportedVariant("unknown FromSoftware title".into()))?;
    let library = ctx
        .mod_library
        .ok_or_else(|| BehaviourBlocker::MissingTool("the mod library is unavailable".into()))?;
    let mods = ordered_mods(ctx);

    let package_roots: Vec<Option<String>> = mods
        .iter()
        .map(|module| {
            let paths: Vec<String> = module
                .files
                .iter()
                .map(|file| file.target_path.as_str().to_owned())
                .collect();
            package_root(&paths)
        })
        .collect();
    // EML is a pair: its proxy DLL plus the loader config. A lone proxy
    // (ReShade's `dxgi.dll`, for example) is not EML and must not redirect
    // other DLL mods into `Game/mods`.
    let loader = mods
        .iter()
        .enumerate()
        .find(|(index, module)| {
            if package_roots[*index].is_some() {
                return false;
            }
            let members: Vec<DeployMember> = module
                .files
                .iter()
                .map(|file| classify_deploy_member(&file.target_path))
                .collect();
            members.contains(&DeployMember::Proxy)
                && members.contains(&DeployMember::ProxySidecar)
                && module.files.iter().any(|file| {
                    classify_deploy_member(&file.target_path) == DeployMember::Proxy
                        && file_name(file.target_path.as_str()).eq_ignore_ascii_case("dinput8.dll")
                })
        })
        .map(|(index, _)| index);

    let mut routed: BTreeSet<String> = BTreeSet::new();
    let mut packages: Vec<(String, PathBuf)> = Vec::new();
    let mut natives: Vec<PathBuf> = Vec::new();
    let mut taken = BTreeSet::new();
    let directory = exe_directory(&policy);

    for (index, module) in mods.iter().enumerate() {
        let members: Vec<DeployMember> = module
            .files
            .iter()
            .map(|file| classify_deploy_member(&file.target_path))
            .collect();
        let package = package_roots[index].as_deref();

        if Some(index) == loader {
            for file in &module.files {
                let member = classify_deploy_member(&file.target_path);
                if !matches!(member, DeployMember::Proxy | DeployMember::ProxySidecar) {
                    continue;
                }
                let leaf = file_name(file.target_path.as_str());
                if let Some(target) = game_root_path(&directory, leaf) {
                    routed.insert(file.target_path.as_str().to_owned());
                    plan.route_overrides.push((
                        file.target_path.clone(),
                        marduk_core::targets::RootRole::GameRoot,
                        target,
                    ));
                }
            }
            continue;
        }

        if package.is_none() {
            let dll_only = members.contains(&DeployMember::Native);
            if loader.is_some() && dll_only {
                for file in &module.files {
                    let member = classify_deploy_member(&file.target_path);
                    if !matches!(member, DeployMember::Native | DeployMember::Asset) {
                        continue;
                    }
                    let relative = file.target_path.as_str();
                    let relative = relative
                        .strip_prefix(&format!("{PROXY_MODS_DIR}/"))
                        .unwrap_or(relative);
                    if let Some(target) = game_root_path(&directory.join(PROXY_MODS_DIR), relative)
                    {
                        routed.insert(file.target_path.as_str().to_owned());
                        plan.route_overrides.push((
                            file.target_path.clone(),
                            marduk_core::targets::RootRole::GameRoot,
                            target,
                        ));
                    }
                }
            } else if loader.is_none() && dll_only {
                // me3 loads these itself. The library path is absolute, so no
                // copy is staged and Restore never touches the library.
                for (file, member) in module.files.iter().zip(&members) {
                    if *member != DeployMember::Native {
                        continue;
                    }
                    natives.push(
                        library
                            .join(module.id.to_string())
                            .join(file.target_path.as_str().split('/').collect::<PathBuf>()),
                    );
                }
            }
            continue;
        }

        let root = package.unwrap_or_default();
        let id = sanitize_package_id(module.files[0].source_package, &mut taken);
        packages.push((id, library_package_path(library, module.id, root)));

        if loader.is_none() {
            for (file, member) in module.files.iter().zip(&members) {
                if *member != DeployMember::Native {
                    continue;
                }
                natives.push(
                    library
                        .join(module.id.to_string())
                        .join(file.target_path.as_str().split('/').collect::<PathBuf>()),
                );
            }
        }
    }

    let game = policy
        .me3_game
        .ok_or_else(|| BehaviourBlocker::UnsupportedVariant("title has no me3 id".into()))?;
    if let Some(path) = me3_profile_path(ctx.socket.id) {
        plan.file_writes.push(FileWrite {
            root: marduk_core::targets::RootRole::GameRoot,
            path,
            bytes: render_me3_profile(game, &packages, &natives),
        });
    }

    for file in ctx.placed_files {
        if !routed.contains(file.target_path.as_str()) {
            plan.skipped_targets.push(file.target_path.clone());
        }
    }
    Ok(plan)
}

fn plan_deploy_loose(
    ctx: &DeployContext<'_>,
    mut plan: BehaviourDeployPlan,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    for file in ctx.placed_files {
        if matches!(
            classify_deploy_member(&file.target_path),
            DeployMember::Ignored
        ) {
            plan.skipped_targets.push(file.target_path.clone());
        }
    }
    Ok(plan)
}
