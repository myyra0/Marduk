//! Versioned, data-only game definitions backed by the unified socket schema.
//!
//! A definition is a validated [`SocketDocument`] paired with its source and
//! SHA-256 digest pin. It carries no commands, scripts, dynamic libraries, or
//! inheritance, and cannot shadow a built-in title.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::title::{Title, TitleSource};
use crate::titles::catalogue::{SocketDocument, parse_socket_document, title_from_socket};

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

/// The store that supplied an installation or save location.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreKind {
    Steam,
    Gog,
    Epic,
    Xbox,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedDefinition {
    pub(crate) document: SocketDocument,
    pub source: DefinitionSource,
    pub sha256: [u8; 32],
}

impl LoadedDefinition {
    pub fn key(&self) -> &str {
        &self.document.id
    }

    pub fn display_name(&self) -> &str {
        &self.document.name
    }

    pub fn behaviour(&self) -> &str {
        &self.document.behaviour
    }

    pub fn sha256(&self) -> [u8; 32] {
        self.sha256
    }
}

fn title_source(source: DefinitionSource) -> TitleSource {
    match source {
        DefinitionSource::BuiltIn => TitleSource::Builtin,
        DefinitionSource::UserLocal | DefinitionSource::VerifiedCache => TitleSource::User,
    }
}

fn classify_socket_error(error: String) -> DefinitionError {
    if error.starts_with("id: ") {
        DefinitionError::InvalidKey
    } else if error.starts_with("folder: ")
        || error.starts_with("data: ")
        || error.starts_with("exe: ")
        || error.starts_with("alt_exes: ")
        || error.starts_with("markers: ")
    {
        DefinitionError::InvalidPath
    } else {
        DefinitionError::InvalidDocument
    }
}

/// Parse and validate one socket document without registering it.
pub fn load_definition(
    source: DefinitionSource,
    bytes: &[u8],
) -> Result<LoadedDefinition, DefinitionError> {
    let json = std::str::from_utf8(bytes).map_err(|_| DefinitionError::InvalidDocument)?;
    let document =
        parse_socket_document(None, json, title_source(source)).map_err(classify_socket_error)?;
    let sha256 = Sha256::digest(bytes).into();
    Ok(LoadedDefinition {
        document,
        source,
        sha256,
    })
}

/// One admitted descriptor per source, key and digest for the process lifetime.
///
/// Reopening a catalog or reviewing a candidate reuses the same `'static`
/// title instead of leaking another copy. The cache is bounded by unique
/// admitted definitions; it never evicts during the process.
type TitleCache = HashMap<(DefinitionSource, String, [u8; 32]), &'static Title>;

pub fn cached_title_from_document(definition: &LoadedDefinition) -> &'static Title {
    static CACHE: OnceLock<Mutex<TitleCache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let cache_key = (
        definition.source,
        definition.document.id.clone(),
        definition.sha256,
    );
    if let Some(title) = cache.get(&cache_key) {
        return *title;
    }
    let title: &'static Title = Box::leak(Box::new(title_from_socket(
        &definition.document,
        title_source(definition.source),
    )));
    cache.insert(cache_key, title);
    title
}

/// Active user-local and verified-cached definitions. Built-ins stay in the
/// static table and are looked up by [`crate::titles::title`].
#[derive(Default)]
pub struct DefinitionRegistry {
    definitions: Vec<LoadedDefinition>,
}

impl DefinitionRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Admit one document. A refused document leaves every active definition unchanged.
    pub fn register(
        &mut self,
        source: DefinitionSource,
        bytes: &[u8],
    ) -> Result<&LoadedDefinition, DefinitionError> {
        let definition = load_definition(source, bytes)?;
        let shadows_builtin = crate::titles::registered_titles()
            .iter()
            .any(|title| title.key().eq_ignore_ascii_case(definition.key()));
        if shadows_builtin
            || self
                .definitions
                .iter()
                .any(|active| active.key().eq_ignore_ascii_case(definition.key()))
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
    /// The document is not a valid UTF-8 socket JSON object or violates a schema rule.
    InvalidDocument,
    /// Two registered documents declare the same stable key, or a local
    /// document reuses a built-in key.
    DuplicateKey,
    /// The stable id is empty or not portable.
    InvalidKey,
    /// A declared folder, data, exe, or marker path is empty or malformed.
    InvalidPath,
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCUMENT: &[u8] = br#"{
        "id": "cache_witness",
        "name": "Cache witness",
        "behaviour": "plain_files",
        "folder": "CacheWitness",
        "exe": "bin/MyGame.exe",
        "data": "Assets"
    }"#;

    #[test]
    fn admitted_titles_are_reused_for_one_source_key_and_digest() {
        let loaded = load_definition(DefinitionSource::UserLocal, DOCUMENT).unwrap();
        let first = cached_title_from_document(&loaded);
        let second = cached_title_from_document(&loaded);
        assert!(std::ptr::eq(first, second));
        assert_eq!(first.key(), "cache_witness");
        assert_eq!(first.behaviour().tag(), "plain_files");
    }

    #[test]
    fn legacy_definition_shape_is_refused() {
        let legacy = br#"{
            "schema": 1,
            "key": "legacy_game",
            "display_name": "Legacy",
            "executable": "bin/Game.exe",
            "data_root": "Data",
            "target": "windows",
            "stores": [{"kind": "manual", "id": "local"}],
            "roles": [{"role": "data", "path": "Data"}]
        }"#;
        assert_eq!(
            load_definition(DefinitionSource::UserLocal, legacy),
            Err(DefinitionError::InvalidDocument)
        );
    }
}
