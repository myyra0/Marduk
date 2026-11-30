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
        (".behbnd.dcx", "chr"),
        (".partsbnd.dcx", "parts"),
        (".ffxbnd.dcx", "sfx"),
        (".matbinbnd.dcx", "material"),
        (".emevd.dcx", "event"),
        (".luabnd.dcx", "script"),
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
        } else if is_ignored_dll(name) || name.to_ascii_lowercase().ends_with(".dll") {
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
