//! Pure Larian package and mod-list policy. No installer or publication I/O.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

use crate::behaviour::ImportOutcome;
use crate::features::layout::{LayoutMapping, MappedFile};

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

/// Package split for Baldur's Gate 3. Variant gating stays with the caller:
/// the catalogue does not pin a store, runtime, patch or build on its own.
pub const BALDURS_GATE_3: TitlePolicy = TitlePolicy {
    variants: &[],
    user_dir: "Larian Studios/Baldur's Gate 3",
    mods_dir: "Mods",
    data_dir: "Data",
    profile_dir: "PlayerProfiles/Public",
    save_dir: "Savegames/Story",
    loose_dirs: &["Generated", "Public", "Video", "Mods", "Cursors"],
    pak_versions: &[15, 16, 18],
};

const BUILTIN_MODULES: &[(&str, &str)] = &[
    ("Gustav", "991c9c7a-fb80-40cb-8f0d-b92d4e80e9b1"),
    ("GustavDev", "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8"),
    ("GustavX", "cb555efe-2d9e-131f-8195-a89329d218ea"),
    ("Shared", "ed539163-bb70-431b-96a7-f5b2eda5376b"),
    ("SharedDev", "3d0c5ff8-c95d-c907-ff3e-34b204f1c630"),
    ("Engine", "9dff4c3b-fda7-43de-a763-ce1383039999"),
    ("Honour", "b77b6210-ac50-4cb1-a3d5-5702fb9c744c"),
    ("HonourX", "767d0062-d82c-279c-e16b-dfee7fe94cdd"),
    ("DiceSet_01", "e842840a-2449-588c-b0c4-22122cfce31b"),
    ("DiceSet_02", "b176a0ac-d79f-ed9d-5a87-5c2c80874e10"),
    ("DiceSet_03", "e0a4d990-7b9b-8fa9-d7c6-04017c6cf5b1"),
    ("DiceSet_04", "77a2155f-4b35-4f0c-e7ff-4338f91426a4"),
    ("DiceSet_05", "6efc8f44-cc2a-0273-d4b1-681d3faa411b"),
    ("DiceSet_06", "ee4989eb-aab8-968f-8674-812ea2f4bfd7"),
    ("DiceSet_07", "bf19bab4-4908-ef39-9065-ced469c0f877"),
    ("MainUI", "630daa32-70f8-3da5-41b9-154fe8410236"),
    ("ModBrowser", "ee5a55ff-eb38-0b27-c5b0-f358dc306d34"),
    ("PhotoMode", "55ef175c-59e3-b44b-3fb2-8f86acc5d550"),
    ("CrossplayUI", "e1ce736b-52e6-e713-e9e7-e6abbb15a198"),
];

/// Folders whose module metadata belongs to the game itself.
pub fn builtin_folders() -> Vec<&'static str> {
    BUILTIN_MODULES.iter().map(|(folder, _)| *folder).collect()
}

pub fn builtin_ids(campaign: &Module) -> Vec<String> {
    BUILTIN_MODULES
        .iter()
        .map(|(_, uuid)| *uuid)
        .filter(|uuid| !uuid.eq_ignore_ascii_case(&campaign.uuid))
        .map(str::to_owned)
        .collect()
}

pub fn is_campaign(module: &Module) -> bool {
    BUILTIN_MODULES[..3].iter().any(|(folder, uuid)| {
        folder.eq_ignore_ascii_case(&module.folder) && uuid.eq_ignore_ascii_case(&module.uuid)
    })
}

/// A meta file is not sufficient if all of a package's module assets replace
/// built-in content. GUI assets used by independent UI mods are not overrides.
pub fn is_override(folder: &str, entries: &[String]) -> bool {
    let builtin = |name: &str| {
        name.eq_ignore_ascii_case("Game")
            || BUILTIN_MODULES
                .iter()
                .any(|(folder, _)| folder.eq_ignore_ascii_case(name))
    };
    if builtin(folder) {
        return true;
    }
    let mut replaces = false;
    let mut own = false;
    for entry in entries {
        let mut parts = entry.splitn(3, '/');
        let (Some(root), Some(module), Some(relative)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if !(root.eq_ignore_ascii_case("Mods") || root.eq_ignore_ascii_case("Public"))
            || relative.eq_ignore_ascii_case("meta.lsx")
        {
            continue;
        }
        if builtin(module) {
            replaces |= !(module.eq_ignore_ascii_case("game")
                && relative.to_ascii_lowercase().starts_with("gui/assets/"));
        } else {
            own = true;
        }
    }
    replaces && !own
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
    /// Reviewed built-in module IDs. Must exclude the campaign UUID: the
    /// campaign row is supplied separately and a duplicate refuses as `DuplicateUuid`.
    pub builtins: Vec<String>,
    /// Observed active external module IDs in priority order. Must exclude UUIDs
    /// supplied as `PakOrigin::Managed`: those entries are ordered by their managed
    /// placement, and a duplicate refuses as `DuplicateUuid`.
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

fn same_ascii(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

fn same_variant(left: &Variant<'_>, right: &Variant<'_>) -> bool {
    left.store == right.store
        && left.runtime == right.runtime
        && left.patch == right.patch
        && left.build == right.build
        && left.executable == right.executable
}

fn basename(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

fn extension(name: &str) -> Option<&str> {
    name.rsplit_once('.').map(|(_, extension)| extension)
}

fn starts_with_path(path: &str, prefix: &str) -> bool {
    let mut components = path.split('/');
    prefix.split('/').all(|expected| {
        components
            .next()
            .is_some_and(|next| same_ascii(next, expected))
    })
}

fn path_remainder<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    if !starts_with_path(path, prefix) {
        return None;
    }
    let components = prefix.split('/').count();
    path.splitn(components + 1, '/').nth(components)
}

fn has_component(path: &str, expected: &str) -> bool {
    path.split('/')
        .any(|component| same_ascii(component, expected))
}

/// Selected-root-relative spelling of a member. Components, not string
/// prefixes, decide whether the member is inside the selected archive root.
fn routed<'a>(
    selection: Option<&RelativePath>,
    path: &'a RelativePath,
) -> Result<&'a str, Refusal> {
    match selection {
        Some(root) => path_remainder(path.as_str(), root.as_str()).ok_or(Refusal::OutsideSelection),
        None => Ok(path.as_str()),
    }
}

/// Route without an optional leading `Data` component when it starts with a
/// declared loose subtree.
fn loose_route<'a>(policy: &TitlePolicy, route: &'a str) -> Option<&'a str> {
    let stripped = path_remainder(route, policy.data_dir).unwrap_or(route);
    let first = stripped.split('/').next()?;
    policy
        .loose_dirs
        .iter()
        .any(|directory| same_ascii(directory, first))
        .then_some(stripped)
}

fn canonical_uuid(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    for (index, byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if *byte != b'-' {
                    return None;
                }
            }
            _ if !byte.is_ascii_hexdigit() => return None,
            _ => {}
        }
    }
    Some(value.to_ascii_lowercase())
}

fn claim_destination(
    files: &mut Vec<PlannedFile>,
    claims: &mut HashSet<String>,
    file: PlannedFile,
) -> Result<(), Refusal> {
    if !claims.insert(file.destination.as_str().to_ascii_lowercase()) {
        return Err(Refusal::AmbiguousDestination);
    }
    files.push(file);
    Ok(())
}

pub fn gate_variant(
    policy: &TitlePolicy,
    reviewed: &Variant<'_>,
    observed: Option<&Variant<'_>>,
) -> Result<(), Refusal> {
    if !policy
        .variants
        .iter()
        .any(|variant| same_variant(variant, reviewed))
    {
        return Err(Refusal::UnsupportedVariant);
    }
    match observed {
        Some(observed) if same_variant(observed, reviewed) => Ok(()),
        _ => Err(Refusal::VariantMismatch),
    }
}

pub fn resolve_user_roots(
    policy: &TitlePolicy,
    variant: &Variant<'_>,
    anchor: UserAnchor<'_>,
) -> Result<UserRoots, Refusal> {
    let base = match (variant.runtime, anchor) {
        (Runtime::Windows, UserAnchor::WindowsLocalAppData(path)) => path.to_path_buf(),
        (Runtime::Proton, UserAnchor::SteamProtonPrefix(prefix))
            if variant.store == Store::Steam =>
        {
            prefix.join("drive_c/users/steamuser/AppData/Local")
        }
        (Runtime::DeckNative, UserAnchor::DeckData(path)) => path.to_path_buf(),
        _ => return Err(Refusal::WrongUserAnchor),
    };
    if !base.is_absolute() {
        return Err(Refusal::WrongUserAnchor);
    }

    let root = base.join(policy.user_dir);
    let mods = root.join(policy.mods_dir);
    let profile = root.join(policy.profile_dir);
    let modsettings = profile.join("modsettings.lsx");
    let saves = profile.join(policy.save_dir);
    Ok(UserRoots {
        root,
        mods,
        profile,
        modsettings,
        saves,
    })
}

pub fn classify_member(
    policy: &TitlePolicy,
    selection: Option<&RelativePath>,
    path: &RelativePath,
) -> Result<MemberRole, Refusal> {
    let route = routed(selection, path)?;
    if route.is_empty() {
        return Ok(MemberRole::Unsupported);
    }
    let name = basename(route);

    if same_ascii(name, "modsettings.lsx") {
        return Ok(MemberRole::ModSettings);
    }
    if same_ascii(name, "ScriptExtenderSettings.json") {
        return Ok(MemberRole::ExtenderConfig);
    }
    if same_ascii(name, "DWrite.dll") || same_ascii(name, "libbg3le.so") {
        return Ok(MemberRole::ExtenderBootstrap);
    }
    if same_ascii(name, "meta.lsx") || has_component(route, "NativeMods") {
        return Ok(MemberRole::Unsupported);
    }
    if extension(name).is_some_and(|extension| same_ascii(extension, "exe")) {
        return Ok(MemberRole::Unsupported);
    }
    if extension(name).is_some_and(|extension| {
        [
            "txt", "md", "pdf", "png", "jpg", "jpeg", "gif", "webp", "html",
        ]
        .iter()
        .any(|known| same_ascii(extension, known))
    }) {
        return Ok(MemberRole::Documentation);
    }
    if extension(name).is_some_and(|extension| same_ascii(extension, "pak")) {
        return Ok(MemberRole::Pak);
    }
    if loose_route(policy, route).is_some() {
        return Ok(MemberRole::LooseData);
    }
    Ok(MemberRole::Unsupported)
}

fn import_root(policy: &TitlePolicy, component: &str) -> bool {
    same_ascii(component, policy.mods_dir)
        || same_ascii(component, policy.data_dir)
        || ["bin", "NativeMods", "PlayerProfiles"]
            .iter()
            .chain(policy.loose_dirs)
            .any(|root| same_ascii(component, root))
}

/// Strip a single-column wrapper until a recognized BG3 root is exposed.
fn strip_import_wrapper(policy: &TitlePolicy, entries: &[RelativePath]) -> Vec<String> {
    let mut current: Vec<String> = entries
        .iter()
        .map(|entry| entry.as_str().to_owned())
        .collect();
    loop {
        let Some(first) = current
            .first()
            .and_then(|entry| entry.split('/').next())
            .filter(|component| !component.is_empty())
        else {
            break;
        };
        if import_root(policy, first)
            || !current
                .iter()
                .all(|entry| entry.split('/').next() == Some(first))
        {
            break;
        }
        let mut stripped = Vec::with_capacity(current.len());
        for entry in &current {
            let Some((_, remainder)) = entry.split_once('/') else {
                return current;
            };
            if remainder.is_empty() {
                return current;
            }
            stripped.push(remainder.to_owned());
        }
        current = stripped;
    }
    current
}

/// Route an admitted package's members across the user `Mods` root and the
/// game `Data` subtree. This is an import destination map only: `plan_install`
/// still refuses a package whose combined effects span both roots.
pub fn plan_import_larian(
    policy: &TitlePolicy,
    entries: &[RelativePath],
) -> Result<ImportOutcome, Refusal> {
    if entries.iter().any(|entry| {
        entry
            .as_str()
            .eq_ignore_ascii_case("fomod/ModuleConfig.xml")
    }) {
        return Err(Refusal::UnsupportedLayout);
    }
    let spellings = strip_import_wrapper(policy, entries);
    let mut files = Vec::new();
    let mut claims: HashSet<String> = HashSet::new();
    let mut ignored = Vec::new();
    for (source, spelling) in spellings.iter().enumerate() {
        let path = RelativePath::parse(spelling).map_err(|_| Refusal::UnsupportedLayout)?;
        let role = classify_member(policy, None, &path)?;
        let destination = match role {
            MemberRole::Documentation => {
                ignored.push(source);
                continue;
            }
            MemberRole::Pak => {
                let route = path.as_str();
                if starts_with_path(route, policy.data_dir) {
                    return Err(Refusal::UnsupportedLayout);
                }
                format!("{}/{}", policy.mods_dir, basename(route))
            }
            MemberRole::LooseData => {
                let route = path.as_str();
                if starts_with_path(route, policy.data_dir) {
                    route.to_owned()
                } else {
                    format!("{}/{}", policy.data_dir, route)
                }
            }
            MemberRole::ModSettings => return Err(Refusal::SharedModSettings),
            MemberRole::ExtenderBootstrap | MemberRole::ExtenderConfig => {
                return Err(Refusal::LoaderBoundary);
            }
            MemberRole::Unsupported
                if starts_with_path(path.as_str(), "bin")
                    && path.as_str().contains('/')
                    && !has_component(path.as_str(), "NativeMods")
                    && !basename(path.as_str()).eq_ignore_ascii_case("meta.lsx")
                    && !extension(basename(path.as_str()))
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe")) =>
            {
                format!(
                    "bin/{}",
                    path.as_str().split_once('/').expect("bin child").1
                )
            }
            MemberRole::Unsupported => return Err(Refusal::UnsupportedLayout),
        };
        let destination =
            RelativePath::parse(&destination).map_err(|_| Refusal::UnsupportedLayout)?;
        if !claims.insert(destination.as_str().to_ascii_lowercase()) {
            return Err(Refusal::AmbiguousDestination);
        }
        files.push(MappedFile {
            source,
            target: destination,
        });
    }
    Ok(ImportOutcome {
        mapping: if files.is_empty() {
            LayoutMapping::None
        } else {
            LayoutMapping::FamilyLayout
        },
        files,
        ignored,
    })
}

pub fn plan_install(
    policy: &TitlePolicy,
    _variant: &Variant<'_>,
    selection: Option<&RelativePath>,
    members: &[Member],
) -> Result<InstallPlan, Refusal> {
    // Package routing does not depend on the variant; `gate_variant` binds the
    // reviewed variant before a plan is applied.
    let mut files = Vec::new();
    let mut claims: HashSet<String> = HashSet::new();
    let mut module_ids: HashSet<String> = HashSet::new();
    let mut user_data = false;
    let mut game_install = false;

    for member in members {
        match classify_member(policy, selection, &member.path)? {
            MemberRole::Documentation => continue,
            MemberRole::Unsupported => return Err(Refusal::UnsupportedLayout),
            MemberRole::ModSettings => return Err(Refusal::SharedModSettings),
            MemberRole::ExtenderBootstrap | MemberRole::ExtenderConfig => {
                return Err(Refusal::LoaderBoundary);
            }
            MemberRole::Pak => {
                let evidence = member.pak.as_ref().ok_or(Refusal::UnverifiedPak)?;
                let PakEvidence::Lspk { version, content } = evidence else {
                    return Err(Refusal::UnverifiedPak);
                };
                if !policy.pak_versions.contains(version) {
                    return Err(Refusal::UnsupportedPakVersion);
                }
                let route = routed(selection, &member.path)?;
                if starts_with_path(route, policy.data_dir) {
                    // Replacing a stock Data PAK is not an ordinary user package.
                    return Err(Refusal::UnsupportedLayout);
                }
                let role = match content {
                    PakContent::Module(module) => {
                        let key =
                            canonical_uuid(&module.description.uuid).ok_or(Refusal::InvalidUuid)?;
                        if !module_ids.insert(key) {
                            return Err(Refusal::DuplicateUuid);
                        }
                        InstallRole::ListedPak
                    }
                    PakContent::Override => InstallRole::OverridePak,
                };
                let destination = format!("{}/{}", policy.mods_dir, basename(route));
                let destination =
                    RelativePath::parse(&destination).map_err(|_| Refusal::UnsupportedLayout)?;
                claim_destination(
                    &mut files,
                    &mut claims,
                    PlannedFile {
                        source: member.path.clone(),
                        root: PlanRoot::UserData,
                        destination,
                        role,
                    },
                )?;
                user_data = true;
            }
            MemberRole::LooseData => {
                let route = routed(selection, &member.path)?;
                let destination = if starts_with_path(route, policy.data_dir) {
                    route.to_owned()
                } else {
                    if loose_route(policy, route).is_none() {
                        return Err(Refusal::UnsupportedLayout);
                    }
                    format!("{}/{}", policy.data_dir, route)
                };
                let destination =
                    RelativePath::parse(&destination).map_err(|_| Refusal::UnsupportedLayout)?;
                claim_destination(
                    &mut files,
                    &mut claims,
                    PlannedFile {
                        source: member.path.clone(),
                        root: PlanRoot::GameInstall,
                        destination,
                        role: InstallRole::LooseData,
                    },
                )?;
                game_install = true;
            }
        }
    }

    if user_data && game_install {
        return Err(Refusal::MixedRoots);
    }
    Ok(InstallPlan { files })
}

struct ListedModule {
    key: String,
    module: Module,
    dependencies: Vec<String>,
    adventure: bool,
    extender_minimum: Option<u32>,
    origin: PakOrigin,
    path: String,
}

fn visit_module(
    key: &str,
    listed: &[ListedModule],
    root_key: &str,
    included: &HashSet<String>,
    builtins: &HashSet<String>,
    states: &mut HashMap<String, u8>,
    output: &mut Vec<String>,
) -> Result<(), Refusal> {
    match states.get(key).copied() {
        Some(2) => return Ok(()),
        Some(1) => return Err(Refusal::DependencyCycle),
        _ => {}
    }
    states.insert(key.to_owned(), 1);

    let entry = listed.iter().find(|module| module.key == key);
    if entry.is_none() && key != root_key {
        return Err(Refusal::MissingDependency);
    }
    let dependencies: &[String] = entry.map_or(&[], |module| module.dependencies.as_slice());

    for dependency in dependencies {
        if dependency == key {
            return Err(Refusal::DependencyCycle);
        }
        if dependency == root_key || included.contains(dependency) {
            visit_module(
                dependency, listed, root_key, included, builtins, states, output,
            )?;
        } else if !builtins.contains(dependency) {
            return Err(Refusal::MissingDependency);
        }
    }

    states.insert(key.to_owned(), 2);
    output.push(key.to_owned());
    Ok(())
}

fn resolve_order(
    desired: &[String],
    listed: &[ListedModule],
    root_key: &str,
    included: &HashSet<String>,
    builtins: &HashSet<String>,
) -> Result<Vec<String>, Refusal> {
    let mut states: HashMap<String, u8> = HashMap::new();
    let mut output = Vec::new();
    for key in desired {
        visit_module(
            key,
            listed,
            root_key,
            included,
            builtins,
            &mut states,
            &mut output,
        )?;
    }
    Ok(output)
}

/// Plan the selected profile's LSX from observed PAK winners and its reviewed baseline.
/// Managed inputs are low-to-high priority; a curated order can specify individual PAKs.
pub fn plan_modsettings(
    policy: &TitlePolicy,
    scope: &ProfileScope<'_>,
    baseline: &OrderBaseline<'_>,
    active_paks: &[PlacedPak],
    curated_order: Option<&[RelativePath]>,
    extender: Option<&ExtenderEvidence<'_>>,
) -> Result<ModSettings, Refusal> {
    if scope != &baseline.scope {
        return Err(Refusal::StaleScope);
    }

    let campaign_key = canonical_uuid(&baseline.campaign.uuid).ok_or(Refusal::InvalidUuid)?;
    let mut known_ids: HashSet<String> = HashSet::new();
    known_ids.insert(campaign_key.clone());

    let mut builtins: HashSet<String> = HashSet::new();
    for builtin in &baseline.builtins {
        let key = canonical_uuid(builtin).ok_or(Refusal::InvalidUuid)?;
        if !known_ids.insert(key.clone()) {
            return Err(Refusal::DuplicateUuid);
        }
        builtins.insert(key);
    }

    let mut external_keys: Vec<String> = Vec::new();
    let mut external_seen: HashSet<String> = HashSet::new();
    for id in &baseline.external_order {
        let key = canonical_uuid(id).ok_or(Refusal::InvalidUuid)?;
        if !external_seen.insert(key.clone()) {
            return Err(Refusal::DuplicateUuid);
        }
        external_keys.push(key);
    }

    let mut paths: HashSet<String> = HashSet::new();
    let mut listed: Vec<ListedModule> = Vec::new();
    for pak in active_paks {
        let text = pak.path.as_str();
        let Some((directory, name)) = text.rsplit_once('/') else {
            return Err(Refusal::UnsupportedLayout);
        };
        if !same_ascii(directory, policy.mods_dir) || name.is_empty() {
            return Err(Refusal::UnsupportedLayout);
        }
        if !paths.insert(text.to_ascii_lowercase()) {
            return Err(Refusal::AmbiguousDestination);
        }

        let (version, content) = match &pak.evidence {
            PakEvidence::Lspk { version, content } => (*version, content),
            PakEvidence::NotLspk | PakEvidence::Unreadable => {
                return Err(Refusal::UnverifiedPak);
            }
        };
        if !policy.pak_versions.contains(&version) {
            return Err(Refusal::UnsupportedPakVersion);
        }
        let PakContent::Module(module) = content else {
            continue;
        };

        let key = canonical_uuid(&module.description.uuid).ok_or(Refusal::InvalidUuid)?;
        if !known_ids.insert(key.clone()) {
            return Err(Refusal::DuplicateUuid);
        }
        let mut dependencies = Vec::with_capacity(module.dependencies.len());
        for dependency in &module.dependencies {
            dependencies.push(canonical_uuid(dependency).ok_or(Refusal::InvalidUuid)?);
        }
        listed.push(ListedModule {
            key,
            module: module.description.clone(),
            dependencies,
            adventure: module.adventure,
            extender_minimum: module.extender_minimum,
            origin: pak.origin,
            path: text.to_owned(),
        });
    }

    let included: HashSet<String> = listed
        .iter()
        .filter(|module| module.origin == PakOrigin::Managed || external_keys.contains(&module.key))
        .map(|module| module.key.clone())
        .collect();

    // A retained external PAK that is not in the observed active order cannot
    // take part, so it must not replace the campaign or count as a second Adventure.
    let adventures: Vec<String> = listed
        .iter()
        .filter(|module| module.adventure && included.contains(&module.key))
        .map(|module| module.key.clone())
        .collect();
    if adventures.len() > 1 {
        return Err(Refusal::MultipleAdventures);
    }
    let adventure_key = adventures.into_iter().next();
    let root_key = adventure_key
        .clone()
        .unwrap_or_else(|| campaign_key.clone());
    if let Some(minimum) = listed
        .iter()
        .filter(|module| included.contains(&module.key))
        .filter_map(|module| module.extender_minimum)
        .max()
    {
        check_extender(&scope.variant, minimum, extender)?;
    }

    let mut external_sequence = Vec::new();
    for key in &external_keys {
        if !listed
            .iter()
            .any(|module| module.origin == PakOrigin::External && &module.key == key)
        {
            return Err(Refusal::MissingExternalPak);
        }
        if Some(key) != adventure_key.as_ref() {
            external_sequence.push(key.clone());
        }
    }

    let mut managed_sequence: Vec<String> = listed
        .iter()
        .filter(|module| module.origin == PakOrigin::Managed && !module.adventure)
        .map(|module| module.key.clone())
        .collect();
    if let Some(curated) = curated_order {
        let mut ordered = Vec::with_capacity(managed_sequence.len());
        for path in curated {
            let module = listed
                .iter()
                .find(|module| {
                    module.origin == PakOrigin::Managed
                        && !module.adventure
                        && same_ascii(&module.path, path.as_str())
                })
                .ok_or(Refusal::InvalidCuratedOrder)?;
            if ordered.contains(&module.key) {
                return Err(Refusal::InvalidCuratedOrder);
            }
            ordered.push(module.key.clone());
        }
        for key in managed_sequence {
            if !ordered.contains(&key) {
                ordered.push(key);
            }
        }
        managed_sequence = ordered;
    }

    let mut desired = Vec::new();
    desired.push(root_key.clone());
    desired.extend(external_sequence);
    desired.extend(managed_sequence);

    let order = resolve_order(&desired, &listed, &root_key, &included, &builtins)?;

    let mut modules = Vec::with_capacity(order.len());
    for key in order {
        let mut module =
            if key == campaign_key && !listed.iter().any(|module| module.key == campaign_key) {
                baseline.campaign.clone()
            } else {
                listed
                    .iter()
                    .find(|module| module.key == key)
                    .map(|module| module.module.clone())
                    .ok_or(Refusal::MissingDependency)?
            };
        if scope.variant.patch == Patch::Six {
            module.publish_handle = None;
        }
        modules.push(module);
    }

    let (uuid_type, mod_order) = match scope.variant.patch {
        Patch::Six => (
            UuidType::FixedString,
            Some(modules.iter().map(|module| module.uuid.clone()).collect()),
        ),
        Patch::Seven | Patch::Eight => (UuidType::Guid, None),
    };

    Ok(ModSettings {
        target: scope
            .user_root
            .join(policy.profile_dir)
            .join("modsettings.lsx"),
        version: baseline.version,
        uuid_type,
        mod_order,
        modules,
    })
}

pub fn check_extender(
    variant: &Variant<'_>,
    minimum_api: u32,
    evidence: Option<&ExtenderEvidence<'_>>,
) -> Result<(), Refusal> {
    let evidence = evidence.ok_or(Refusal::ExtenderNotReady)?;
    if !same_variant(&evidence.variant, variant) || evidence.api < minimum_api {
        return Err(Refusal::ExtenderNotReady);
    }

    match (variant.runtime, &evidence.loader) {
        (
            Runtime::Windows,
            ExtenderLoader::Bg3se {
                bootstrap,
                effective_dwrite_override,
            },
        ) => {
            if !same_ascii(bootstrap.as_str(), "bin/DWrite.dll") || *effective_dwrite_override {
                return Err(Refusal::ExtenderNotReady);
            }
        }
        (
            Runtime::Proton,
            ExtenderLoader::Bg3se {
                bootstrap,
                effective_dwrite_override,
            },
        ) => {
            if !same_ascii(bootstrap.as_str(), "bin/DWrite.dll") || !*effective_dwrite_override {
                return Err(Refusal::ExtenderNotReady);
            }
        }
        (
            Runtime::DeckNative,
            ExtenderLoader::Bg3le {
                library,
                effective_wrapper,
            },
        ) => {
            let wrapper = effective_wrapper
                .as_ref()
                .ok_or(Refusal::ExtenderNotReady)?;
            let library_name = library
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| same_ascii(name, "libbg3le.so"));
            if !library.is_absolute() || !library_name || !wrapper.is_absolute() {
                return Err(Refusal::ExtenderNotReady);
            }
            let library_root = library.parent().and_then(Path::parent);
            let wrapper_root = wrapper.parent().and_then(Path::parent);
            if library_root.is_none() || library_root != wrapper_root {
                return Err(Refusal::ExtenderNotReady);
            }
        }
        _ => return Err(Refusal::ExtenderNotReady),
    }
    Ok(())
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn write_entry(out: &mut String, module: &Module, patch_six: bool) {
    out.push_str("            <node id=\"ModuleShortDesc\">\n");
    if patch_six {
        out.push_str(&format!(
            "              <attribute id=\"Folder\" value=\"{}\" type=\"LSString\"/>\n",
            xml_escape(&module.folder)
        ));
        out.push_str(&format!(
            "              <attribute id=\"MD5\" value=\"{}\" type=\"LSString\"/>\n",
            xml_escape(&module.md5)
        ));
        out.push_str(&format!(
            "              <attribute id=\"Name\" value=\"{}\" type=\"LSString\"/>\n",
            xml_escape(&module.name)
        ));
        out.push_str(&format!(
            "              <attribute id=\"UUID\" value=\"{}\" type=\"FixedString\"/>\n",
            xml_escape(&module.uuid)
        ));
        out.push_str(&format!(
            "              <attribute id=\"Version64\" value=\"{}\" type=\"int64\"/>\n",
            module.version64
        ));
    } else {
        out.push_str(&format!(
            "              <attribute id=\"Folder\" type=\"LSString\" value=\"{}\"/>\n",
            xml_escape(&module.folder)
        ));
        out.push_str(&format!(
            "              <attribute id=\"MD5\" type=\"LSString\" value=\"{}\"/>\n",
            xml_escape(&module.md5)
        ));
        out.push_str(&format!(
            "              <attribute id=\"Name\" type=\"LSString\" value=\"{}\"/>\n",
            xml_escape(&module.name)
        ));
        out.push_str(&format!(
            "              <attribute id=\"PublishHandle\" type=\"uint64\" value=\"{}\"/>\n",
            module.publish_handle.unwrap_or(0)
        ));
        out.push_str(&format!(
            "              <attribute id=\"UUID\" type=\"guid\" value=\"{}\"/>\n",
            xml_escape(&module.uuid)
        ));
        out.push_str(&format!(
            "              <attribute id=\"Version64\" type=\"int64\" value=\"{}\"/>\n",
            module.version64
        ));
    }
    out.push_str("            </node>\n");
}

/// Serialize the profile LSX exactly as the selected patch expects: Patch 6
/// carries a parallel `ModOrder` and omits `PublishHandle`; 7 and 8 emit only
/// the ordered `Mods` rows.
pub fn serialize_modsettings(settings: &ModSettings) -> String {
    let patch_six = settings.uuid_type == UuidType::FixedString;
    let [major, minor, revision, build] = settings.version;
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<save>\n");
    out.push_str(&format!(
        "  <version major=\"{major}\" minor=\"{minor}\" revision=\"{revision}\" build=\"{build}\"/>\n"
    ));
    out.push_str("  <region id=\"ModuleSettings\">\n    <node id=\"root\">\n      <children>\n");
    if patch_six {
        out.push_str("        <node id=\"ModOrder\">\n          <children>\n");
        for uuid in settings.mod_order.as_deref().unwrap_or_default() {
            out.push_str("            <node id=\"Module\">\n");
            out.push_str(&format!(
                "              <attribute id=\"UUID\" value=\"{}\" type=\"FixedString\"/>\n",
                xml_escape(uuid)
            ));
            out.push_str("            </node>\n");
        }
        out.push_str("          </children>\n        </node>\n");
    }
    out.push_str("        <node id=\"Mods\">\n          <children>\n");
    for module in &settings.modules {
        write_entry(&mut out, module, patch_six);
    }
    out.push_str("          </children>\n        </node>\n      </children>\n    </node>\n  </region>\n</save>\n");
    out
}
