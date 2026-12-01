//! Versioned, data-only game definitions.
//!
//! A definition is data: relative executable and data roots, typed target and
//! role bindings, store identities and routing or blacklist patterns. It cannot
//! carry commands, scripts, dynamic libraries, remote transports or another
//! definition to inherit. A definition revision is separate from the identity
//! of an installation, so a revision change never rewrites which install was
//! discovered.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use marduk_core::root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot};
use marduk_core::targets::{RelativePath, RootRole};
use serde::Deserialize;

use crate::title::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, Title,
};

/// The document revision this build understands. A future or unknown revision
/// is refused rather than interpreted with today's field meanings.
pub const CURRENT_DEFINITION_REVISION: u32 = 1;

/// Where an active definition came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DefinitionSource {
    /// Compiled into the static registration table.
    BuiltIn,
    /// A document supplied by the user.
    UserLocal,
    /// A document admitted from a verified local cache.
    VerifiedCache,
}

/// The schema revision declared by a definition document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DefinitionRevision(u32);

impl DefinitionRevision {
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable, filesystem-safe game key. It is independent of a display name and of
/// a concrete installation path.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameKey(String);

impl GameKey {
    pub fn parse(value: &str) -> Result<Self, DefinitionError> {
        let valid = !value.is_empty()
            && value.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
            });
        if valid {
            Ok(Self(value.to_owned()))
        } else {
            Err(DefinitionError::InvalidKey)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The store that supplied an installation. Two stores for one game key are
/// distinct installation identities, never name or key aliases.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct StoreId {
    pub kind: StoreKind,
    pub id: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreKind {
    Steam,
    Gog,
    Epic,
    Xbox,
    Manual,
}

/// How the reviewed executable runs. This is the existing launch decision as
/// declared data; it is never inferred from an executable name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetRoute {
    Native,
    Windows,
}

impl From<TargetRoute> for GameTarget {
    fn from(route: TargetRoute) -> Self {
        match route {
            TargetRoute::Native => Self::Native,
            TargetRoute::Windows => Self::Windows,
        }
    }
}

/// A reviewed root this definition may write through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefinitionRole {
    Data,
    GameRoot,
    PluginSettings,
    GameIni,
}

impl From<DefinitionRole> for RootRole {
    fn from(role: DefinitionRole) -> Self {
        match role {
            DefinitionRole::Data => Self::Data,
            DefinitionRole::GameRoot => Self::GameRoot,
            DefinitionRole::PluginSettings => Self::PluginSettings,
            DefinitionRole::GameIni => Self::GameIni,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RoleBinding {
    pub role: DefinitionRole,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct RoutingRule {
    pub role: DefinitionRole,
    pub destination: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct BlacklistRule {
    pub role: DefinitionRole,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub filenames: Vec<String>,
    #[serde(default)]
    pub folders: Vec<String>,
}

/// One strict, versioned definition document. Unknown fields are refused by
/// the deserialiser; semantic checks run before the document becomes active.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "snake_case")]
pub struct GameDefinitionDocument {
    pub schema: u32,
    pub key: String,
    pub display_name: String,
    pub executable: String,
    pub data_root: String,
    pub target: TargetRoute,
    pub stores: Vec<StoreId>,
    pub roles: Vec<RoleBinding>,
    #[serde(default)]
    pub routing: Vec<RoutingRule>,
    #[serde(default)]
    pub blacklist: Vec<BlacklistRule>,
}

/// Stable identity of one installation. It deliberately carries no path and no
/// definition revision: rediscovery at another path or a document update keeps
/// the same identity.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InstallationIdentity {
    pub game_key: GameKey,
    pub store_id: StoreId,
}

/// A discovered store variant of an active definition.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DefinitionCandidate {
    pub installation: InstallationIdentity,
    pub revision: DefinitionRevision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedDefinition {
    pub document: GameDefinitionDocument,
    pub source: DefinitionSource,
    pub revision: DefinitionRevision,
}

impl LoadedDefinition {
    pub fn key(&self) -> &str {
        &self.document.key
    }

    pub fn display_name(&self) -> &str {
        &self.document.display_name
    }

    /// Every declared store is its own candidate. Store variants of one game
    /// key must not collapse by name or key.
    pub fn candidates(&self) -> Vec<DefinitionCandidate> {
        // Registration validates the key; a document mutated after admission
        // cannot mint a candidate because `GameKey` refuses it again here.
        let Ok(game_key) = GameKey::parse(&self.document.key) else {
            return Vec::new();
        };
        self.document
            .stores
            .iter()
            .map(|store| DefinitionCandidate {
                installation: InstallationIdentity {
                    game_key: game_key.clone(),
                    store_id: store.clone(),
                },
                revision: self.revision,
            })
            .collect()
    }
}

/// Parse and validate one document without registering it. The registry uses
/// this for admission; reopening a persisted definition uses it to rebuild the
/// admitted view without consulting the source again.
pub fn load_definition(
    source: DefinitionSource,
    bytes: &[u8],
) -> Result<LoadedDefinition, DefinitionError> {
    let document = parse_document(bytes)?;
    validate_document(&document)?;
    let revision = DefinitionRevision::new(document.schema);
    Ok(LoadedDefinition {
        document,
        source,
        revision,
    })
}

/// The data-only title a validated document declares.
///
/// A definition supplies file deployment on its one declared data role and
/// nothing else: launch, settings, plugins, saves and archives stay absent even
/// when a built-in title with a similar key declares them. Routing and
/// blacklist rules are refused because this lane has no effect that honors
/// them; dropping them silently would change what the document declares.
pub fn title_from_document(document: &GameDefinitionDocument) -> Result<Title, DefinitionError> {
    if !document.routing.is_empty() || !document.blacklist.is_empty() {
        return Err(DefinitionError::UnsupportedRule);
    }
    let data = document
        .roles
        .iter()
        .find(|binding| binding.role == DefinitionRole::Data)
        .ok_or(DefinitionError::InvalidPath)?;
    if portable(&data.path) != portable(&document.data_root) {
        return Err(DefinitionError::InvalidPath);
    }
    let key: &'static str = Box::leak(document.key.clone().into_boxed_str());
    let display_name: &'static str = Box::leak(document.display_name.clone().into_boxed_str());
    let data_root: &'static str = Box::leak(portable(&document.data_root).into_boxed_str());
    let executable: &'static str = Box::leak(portable(&document.executable).into_boxed_str());
    let any_of: &'static [&'static str] = Box::leak(vec![executable].into_boxed_slice());
    let markers: &'static [MarkerGroup] = Box::leak(
        vec![MarkerGroup {
            root: MarkerRoot::Install,
            any_of,
        }]
        .into_boxed_slice(),
    );
    Ok(Title {
        key,
        display_name,
        source: crate::title::TitleSource::User,
        folder: None,
        exe: Some(executable),
        steam_identity: None,
        stores: &[],
        layout: GameLayout {
            data: DataRoot::Child(data_root),
            markers,
        },
        installation_target: document.target.into(),
        deploy: DeployCapability::Files,
        launch: LaunchCapability::None,
        plugins: PluginCapability::None,
        settings: SettingsCapability::None,
        settings_directory: "",
        saves: SaveCapability::None,
        archives: ArchiveCapability::None,
        tools: &[],
        installers: &[],
        behaviour: crate::behaviour::lookup_behaviour("plain_files")
            .expect("plain_files behaviour"),
    })
}

fn portable(path: &str) -> String {
    path.replace('\\', "/")
}

/// One admitted descriptor per source, key and digest for the process lifetime.
///
/// Reopening a catalog or reviewing a candidate reuses the same `'static`
/// title instead of leaking another copy. The cache is bounded by unique
/// admitted definitions; it never evicts during the process.
type TitleCache = HashMap<(DefinitionSource, String, [u8; 32]), &'static Title>;

pub fn cached_title_from_document(
    source: DefinitionSource,
    key: &str,
    sha256: [u8; 32],
    document: &GameDefinitionDocument,
) -> Result<&'static Title, DefinitionError> {
    static CACHE: OnceLock<Mutex<TitleCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache_key = (source, key.to_owned(), sha256);
    if let Some(title) = cache.get(&cache_key) {
        return Ok(*title);
    }
    let title: &'static Title = Box::leak(Box::new(title_from_document(document)?));
    cache.insert(cache_key, title);
    Ok(title)
}

/// Active user-local and verified-cached definitions. Built-ins stay in the
/// static table and are looked up by [`crate::definition`].
#[derive(Default)]
pub struct DefinitionRegistry {
    definitions: Vec<LoadedDefinition>,
}

impl DefinitionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Admit one document. A refused document, including an unknown revision,
    /// leaves every active definition unchanged.
    pub fn register(
        &mut self,
        source: DefinitionSource,
        bytes: &[u8],
    ) -> Result<&LoadedDefinition, DefinitionError> {
        let definition = load_definition(source, bytes)?;
        if crate::titles::title(&definition.document.key).is_ok()
            || self
                .definitions
                .iter()
                .any(|active| active.key() == definition.key())
        {
            return Err(DefinitionError::DuplicateKey);
        }
        let index = self.definitions.len();
        self.definitions.push(definition);
        Ok(&self.definitions[index])
    }

    pub fn local(&self, key: &str) -> Option<&LoadedDefinition> {
        self.definitions
            .iter()
            .find(|definition| definition.key() == key)
    }

    pub fn definitions(&self) -> &[LoadedDefinition] {
        &self.definitions
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefinitionError {
    /// The document is not a JSON object with the declared shape.
    InvalidDocument,
    /// A field outside the frozen schema, including command or script keys.
    UnknownField,
    /// A revision this build does not understand.
    UnknownRevision,
    /// Two registered documents declare the same stable key, or a local
    /// document reuses a built-in key.
    DuplicateKey,
    /// A declared root or executable is absolute.
    AbsolutePath,
    /// A declared path contains a parent component.
    ParentTraversal,
    /// The executable names a command interpreter, script or dynamic library,
    /// or, on the Windows route, does not name a `.exe`.
    EmbeddedCommand,
    /// A store identity is empty, over-long, malformed, or reaches outside the
    /// local filesystem.
    RemoteTransport,
    /// The document tries to inherit fields or identity from another one.
    InheritedDefinition,
    /// The stable key is empty or not portable.
    InvalidKey,
    /// One definition declares a store identity more than once.
    DuplicateStore,
    /// One definition declares a root role more than once.
    DuplicateRole,
    /// A declared path is empty or malformed.
    InvalidPath,
    /// The document declares routing or blacklist rules this lane cannot honor.
    UnsupportedRule,
}

/// Fields that would make one document derive its shape or identity from
/// another. They are unknown to the schema like any other extra key, but are
/// reported as an attempted inheritance rather than a plain typo.
const INHERITANCE_FIELDS: &[&str] = &[
    "inherits",
    "inherit",
    "inheritance",
    "extends",
    "extendskey",
    "parent",
    "parentkey",
    "parentdefinition",
    "base",
    "basedefinition",
    "template",
];

/// Script, batch and dynamic-library payloads are never a reviewed game
/// executable, even under a name that looks like one.
const REFUSED_EXECUTABLE_EXTENSIONS: &[&str] = &[
    "sh", "bash", "zsh", "fish", "bat", "cmd", "ps1", "psm1", "py", "pyc", "pyo", "js", "mjs",
    "cjs", "vbs", "vbe", "wsf", "wsh", "pl", "rb", "php", "dll", "so", "dylib", "a", "lib", "o",
    "obj", "jar", "class", "scr", "com",
];

/// Interpreters are refused by name as well, so a `.exe` suffix cannot smuggle
/// one past the extension check.
const REFUSED_EXECUTABLE_NAMES: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
    "bash.exe",
    "sh.exe",
    "python.exe",
    "python3.exe",
    "node.exe",
    "java.exe",
    "rundll32.exe",
    "regsvr32.exe",
    "wsl.exe",
];

fn parse_document(bytes: &[u8]) -> Result<GameDefinitionDocument, DefinitionError> {
    // Field-name classification relies on this exact text, hence the pinned serde_json = 1.0.154 in Cargo.toml.
    let document: GameDefinitionDocument = serde_json::from_slice(bytes).map_err(|error| {
        let message = error.to_string();
        let Some(rest) = message.strip_prefix("unknown field `") else {
            return DefinitionError::InvalidDocument;
        };
        let field: String = rest
            .split('`')
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .map(|character| character.to_ascii_lowercase())
            .collect();
        if INHERITANCE_FIELDS.contains(&field.as_str()) {
            DefinitionError::InheritedDefinition
        } else {
            DefinitionError::UnknownField
        }
    })?;
    require_object_records(bytes)?;
    Ok(document)
}

/// Serde's derived struct visitor also accepts a positional sequence, so a
/// fully populated JSON array can imitate a record. The document is only valid
/// as a named-field object at the root and for every nested record.
fn require_object_records(bytes: &[u8]) -> Result<(), DefinitionError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| DefinitionError::InvalidDocument)?;
    let root = value.as_object().ok_or(DefinitionError::InvalidDocument)?;
    for field in ["stores", "roles", "routing", "blacklist"] {
        let Some(records) = root.get(field) else {
            continue;
        };
        let records = records.as_array().ok_or(DefinitionError::InvalidDocument)?;
        if records.iter().any(|record| !record.is_object()) {
            return Err(DefinitionError::InvalidDocument);
        }
    }
    Ok(())
}

fn is_absolute_path(value: &str) -> bool {
    let bytes = value.as_bytes();
    value.starts_with('/')
        || value.starts_with('\\')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
}

fn has_parent_component(value: &str) -> bool {
    value.split(['/', '\\']).any(|component| component == "..")
}

fn validate_relative_path(value: &str, empty_allowed: bool) -> Result<(), DefinitionError> {
    if value.is_empty() {
        return if empty_allowed {
            Ok(())
        } else {
            Err(DefinitionError::InvalidPath)
        };
    }
    let portable = value.replace('\\', "/");
    if is_absolute_path(&portable) {
        return Err(DefinitionError::AbsolutePath);
    }
    if has_parent_component(&portable) {
        return Err(DefinitionError::ParentTraversal);
    }
    RelativePath::parse(&portable)
        .map(|_| ())
        .map_err(|_| DefinitionError::InvalidPath)
}

/// A path component reduced to the name Windows would actually execute: the
/// final segment, lowercased, with trailing dots and spaces removed.
fn executable_component(value: &str) -> String {
    value
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .trim_end_matches(['.', ' '])
        .to_owned()
}

fn validate_executable(value: &str, target: TargetRoute) -> Result<(), DefinitionError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(DefinitionError::InvalidPath);
    }
    // Name policy runs first so an absolute interpreter, such as
    // `C:\Windows\cmd.exe`, reports `EmbeddedCommand` rather than
    // `AbsolutePath`.
    let name = executable_component(value);
    if name.is_empty() {
        return Err(DefinitionError::InvalidPath);
    }
    let refused = name.contains(':')
        || REFUSED_EXECUTABLE_NAMES.contains(&name.as_str())
        || name
            .rsplit_once('.')
            .is_some_and(|(_, extension)| REFUSED_EXECUTABLE_EXTENSIONS.contains(&extension))
        || (target == TargetRoute::Windows && !name.ends_with(".exe"));
    if refused {
        return Err(DefinitionError::EmbeddedCommand);
    }

    let portable = value.replace('\\', "/");
    if is_absolute_path(&portable) {
        return Err(DefinitionError::AbsolutePath);
    }
    if has_parent_component(&portable) {
        return Err(DefinitionError::ParentTraversal);
    }
    Ok(())
}

/// One identity token: an opaque, bounded label, never a path or a transport.
fn validate_store(store: &StoreId) -> Result<(), DefinitionError> {
    let id = store.id.as_bytes();
    let valid = (1..=64).contains(&id.len())
        && id
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        && store.id != "."
        && store.id != "..";
    if valid {
        Ok(())
    } else {
        Err(DefinitionError::RemoteTransport)
    }
}

fn validate_document(document: &GameDefinitionDocument) -> Result<(), DefinitionError> {
    if document.schema != CURRENT_DEFINITION_REVISION {
        return Err(DefinitionError::UnknownRevision);
    }
    GameKey::parse(&document.key)?;

    validate_executable(&document.executable, document.target)?;
    validate_relative_path(&document.data_root, false)?;

    let mut stores: Vec<&StoreId> = Vec::with_capacity(document.stores.len());
    for store in &document.stores {
        validate_store(store)?;
        if stores.contains(&store) {
            return Err(DefinitionError::DuplicateStore);
        }
        stores.push(store);
    }

    let mut roles: Vec<DefinitionRole> = Vec::with_capacity(document.roles.len());
    for binding in &document.roles {
        validate_relative_path(&binding.path, false)?;
        if roles.contains(&binding.role) {
            return Err(DefinitionError::DuplicateRole);
        }
        roles.push(binding.role);
    }

    for rule in &document.routing {
        // An empty destination means the role root itself, as the frozen local
        // document uses for a game-root rule.
        validate_relative_path(&rule.destination, true)?;
        for folder in &rule.folders {
            validate_relative_path(folder, false)?;
        }
    }
    for rule in &document.blacklist {
        for folder in &rule.folders {
            validate_relative_path(folder, false)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: &[u8] = br#"{
        "schema": 1,
        "key": "cache_witness",
        "display_name": "Cache witness",
        "executable": "bin/MyGame.exe",
        "data_root": "Assets",
        "target": "native",
        "stores": [{"kind": "manual", "id": "cache"}],
        "roles": [{"role": "data", "path": "Assets"}]
    }"#;

    #[test]
    fn admitted_titles_are_reused_for_one_source_key_and_digest() {
        let loaded = load_definition(DefinitionSource::UserLocal, DOCUMENT).unwrap();
        let first = cached_title_from_document(
            DefinitionSource::UserLocal,
            "cache_witness",
            [7; 32],
            &loaded.document,
        )
        .unwrap();
        let second = cached_title_from_document(
            DefinitionSource::UserLocal,
            "cache_witness",
            [7; 32],
            &loaded.document,
        )
        .unwrap();
        assert!(std::ptr::eq(first, second));
    }

    #[test]
    fn title_materialization_refuses_rules_the_lane_cannot_honor() {
        let mut document: GameDefinitionDocument = serde_json::from_slice(DOCUMENT).unwrap();
        document.routing.push(RoutingRule {
            role: DefinitionRole::GameRoot,
            destination: String::new(),
            extensions: vec![".dll".to_owned()],
            filenames: Vec::new(),
            folders: Vec::new(),
        });
        assert_eq!(
            title_from_document(&document).unwrap_err(),
            DefinitionError::UnsupportedRule
        );
    }
}
