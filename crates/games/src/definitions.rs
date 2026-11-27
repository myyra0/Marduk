//! Versioned, data-only game definitions.
//!
//! A definition is data: relative executable and data roots, typed target and
//! role bindings, store identities and routing or blacklist patterns. It cannot
//! carry commands, scripts, dynamic libraries, remote transports or another
//! definition to inherit. A definition revision is separate from the identity
//! of an installation, so a revision change never rewrites which install was
//! discovered.

use marduk_core::targets::RootRole;
use serde::Deserialize;

use crate::{GameDefinition, GameTarget};

/// The document revision this build understands. A future or unknown revision
/// is refused rather than interpreted with today's field meanings.
pub const CURRENT_DEFINITION_REVISION: u32 = 1;

/// Where an active definition came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
        Vec::new()
    }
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
        _source: DefinitionSource,
        bytes: &[u8],
    ) -> Result<&LoadedDefinition, DefinitionError> {
        let parsed = serde_json::from_slice::<GameDefinitionDocument>(bytes)
            .map_err(|_| DefinitionError::InvalidDocument)?;
        let _ = parsed;
        Err(DefinitionError::InvalidDocument)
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
    /// Two registered documents declare the same stable key.
    DuplicateKey,
    /// A declared root or executable is absolute.
    AbsolutePath,
    /// A declared path contains a parent component.
    ParentTraversal,
    /// The executable names a command interpreter, script or dynamic library.
    EmbeddedCommand,
    /// A store identity or transport reaches outside the local filesystem.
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
}

/// Ordered built-in registration table. The skeleton deliberately leaves it
/// empty so the frozen table assertions fail until the writer registers the
/// existing Skyrim SE definition first.
const BUILT_IN_DEFINITIONS: &[GameDefinition] = &[];

pub fn registered_definitions() -> &'static [GameDefinition] {
    BUILT_IN_DEFINITIONS
}
