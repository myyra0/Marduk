//! Catalogue socket documents are validated before their descriptors are interned.

use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{self, Read},
    num::NonZeroU32,
    path::Path,
    sync::{Mutex, OnceLock},
};

use marduk_core::{
    root_identity::{DataRoot, GameLayout, MarkerGroup, MarkerRoot},
    targets::RelativePath,
};
use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use crate::{
    behaviour::{SocketMeta, lookup_behaviour},
    saves::{BUNDLED_SAVE_PATH_DATA, SaveRoot, valid_extension},
    title::{SaveCapability, StoreSpec, Title, TitleSource},
};

// Enough for a title while bounding reads of user files.
const MAX_DOCUMENT_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SocketDocument {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) behaviour: String,
    pub(crate) folder: String,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) exe: Option<String>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) alt_exes: Option<Vec<String>>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) markers: Option<Vec<Marker>>,
    #[serde(default, deserialize_with = "steam_id")]
    pub(crate) steam: Option<u32>,
    #[serde(default, deserialize_with = "steam_id_list")]
    pub(crate) alt_steam_ids: Option<Vec<u32>>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) stores: Option<Vec<SocketStoreKind>>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) data: Option<String>,
    #[serde(default, deserialize_with = "non_null")]
    pub(crate) saves: Option<Saves>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SocketStoreKind {
    Steam,
    Gog,
    Epic,
    Xbox,
    Manual,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) struct Marker {
    pub(crate) root: Root,
    pub(crate) any_of: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Root {
    Install,
    Data,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Saves {
    Documents { roots: Vec<SaveDocument> },
    GameRelative { roots: Vec<SaveDocument> },
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SaveDocument {
    pub(crate) relative: String,
    pub(crate) extensions: Vec<String>,
}

fn non_null<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn steam_id<'de, D: Deserializer<'de>>(input: D) -> Result<Option<u32>, D::Error> {
    NonZeroU32::deserialize(input)
        .map(|id| Some(id.get()))
        .map_err(|error| serde::de::Error::custom(format!("steam: {error}")))
}

fn steam_id_list<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Vec<u32>>, D::Error> {
    Vec::<NonZeroU32>::deserialize(input)
        .map(|ids| Some(ids.into_iter().map(NonZeroU32::get).collect()))
        .map_err(|error| serde::de::Error::custom(format!("alt_steam_ids: {error}")))
}

pub(super) fn load_catalogue(sources: &[(&str, &str)]) -> Result<Box<[Title]>, String> {
    let mut interner = Interner::default();
    let mut seen = HashSet::new();
    sources
        .iter()
        .map(|(filename, json)| {
            let document = parse_socket_document(Some(filename), json, TitleSource::Builtin)
                .map_err(|error| format!("{filename}: {error}"))?;
            if !seen.insert(document.id.to_ascii_lowercase()) {
                return Err(format!("{filename}: duplicate id `{}`", document.id));
            }
            Ok(expand_socket_document(
                &document,
                TitleSource::Builtin,
                &mut interner,
            ))
        })
        .collect()
}

#[derive(Default)]
pub struct UserCatalogue {
    titles: Vec<&'static Title>,
    issues: Vec<String>,
}

impl UserCatalogue {
    pub fn titles(&self) -> &[&'static Title] {
        &self.titles
    }

    pub fn issues(&self) -> &[String] {
        &self.issues
    }
}

/// Read `<app-data>/games` without creating it. Individual refusals are reported
/// without dropping other files. The resulting descriptors bind user socket titles.
pub fn load_user_catalogue(app_data: &Path) -> UserCatalogue {
    let mut result = UserCatalogue::default();
    let entries = match fs::read_dir(app_data.join("games")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return result,
        Err(error) => {
            result.issues.push(format!("games: {error}"));
            return result;
        }
    };
    let mut files = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry)
                if Path::new(&entry.file_name())
                    .extension()
                    .is_some_and(|ext| ext == "json") =>
            {
                files.push(entry);
            }
            Ok(_) => {}
            Err(error) => result.issues.push(format!("games: {error}")),
        }
    }
    files.sort_by_key(fs::DirEntry::file_name);
    let bundled: HashSet<_> = super::registered_titles()
        .iter()
        .map(|title| title.key().to_ascii_lowercase())
        .collect();
    let mut seen = HashSet::new();
    for file in files {
        match read_user(&file, &bundled, &mut seen) {
            Ok(title) => result.titles.push(title),
            Err(error) => result.issues.push(error),
        }
    }
    result
}

fn read_user(
    file: &fs::DirEntry,
    bundled: &HashSet<String>,
    seen: &mut HashSet<String>,
) -> Result<&'static Title, String> {
    let name = file.file_name();
    let filename = name
        .to_str()
        .ok_or_else(|| format!("{name:?}: invalid filename"))?;
    let error = |error: io::Error| format!("{filename}: {error}");
    if !file.file_type().map_err(error)?.is_file() {
        return Err(format!("{filename}: expected a regular file"));
    }
    let mut json = String::new();
    File::open(file.path())
        .map_err(error)?
        .take((MAX_DOCUMENT_BYTES + 1) as u64)
        .read_to_string(&mut json)
        .map_err(error)?;
    let document = parse_socket_document(Some(filename), &json, TitleSource::User)
        .map_err(|error| format!("{filename}: {error}"))?;
    let id = document.id.to_ascii_lowercase();
    if bundled.contains(&id) {
        return Err(format!("{filename}: id shadows a bundled title"));
    }
    if !seen.insert(id) {
        return Err(format!("{filename}: duplicate id `{}`", document.id));
    }
    let cache = USERS.get_or_init(|| Mutex::new(UserCache::default()));
    let mut cache = cache.lock().expect("catalogue interner poisoned");
    let digest = Sha256::digest(json.as_bytes()).into();
    let UserCache { titles, interner } = &mut *cache;
    Ok(*titles.entry(digest).or_insert_with(|| {
        Box::leak(Box::new(expand_socket_document(
            &document,
            TitleSource::User,
            interner,
        )))
    }))
}

static USERS: OnceLock<Mutex<UserCache>> = OnceLock::new();

#[derive(Default)]
struct UserCache {
    titles: HashMap<[u8; 32], &'static Title>,
    interner: Interner,
}

pub(crate) fn parse_socket_document(
    filename: Option<&str>,
    json: &str,
    source: TitleSource,
) -> Result<SocketDocument, String> {
    if json.len() > MAX_DOCUMENT_BYTES {
        return Err(format!("document exceeds {MAX_DOCUMENT_BYTES} bytes"));
    }
    if !json.trim_start().starts_with('{') {
        return Err("expected a JSON object".into());
    }
    let document: SocketDocument = serde_json::from_str(json).map_err(|error| error.to_string())?;
    document.validate(filename, source)?;
    Ok(document)
}

pub(crate) fn expand_socket_document(
    document: &SocketDocument,
    source: TitleSource,
    interner: &mut Interner,
) -> Title {
    document.expand(source, interner)
}

pub(crate) fn title_from_socket(document: &SocketDocument, source: TitleSource) -> Title {
    let mut interner = Interner::default();
    document.expand(source, &mut interner)
}

impl SocketDocument {
    fn validate(&self, filename: Option<&str>, source: TitleSource) -> Result<(), String> {
        if !self
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || !is_name(&self.id)
        {
            return Err("id: expected a portable title id".into());
        }
        if let Some(filename) = filename
            && filename.strip_suffix(".json") != Some(self.id.as_str())
        {
            return Err(format!("filename must be `{}.json`", self.id));
        }
        if self.name.trim().is_empty() {
            return Err("name: must not be blank".into());
        }
        if lookup_behaviour(&self.behaviour).is_none() {
            return Err(format!("behaviour: unknown behaviour `{}`", self.behaviour));
        }
        if !is_name(&self.folder) {
            return Err("folder: expected a relative install folder name".into());
        }
        if self.data.as_deref().is_some_and(|path| !is_path(path)) {
            return Err("data: expected `install` or a relative folder".into());
        }
        if self.exe.as_deref().is_some_and(|path| !is_path(path)) {
            return Err("exe: expected a relative executable path".into());
        }
        if let Some(alt_exes) = &self.alt_exes
            && (alt_exes.is_empty() || alt_exes.iter().any(|path| !is_path(path)))
        {
            return Err("alt_exes: expected nonempty list of relative paths".into());
        }
        match &self.markers {
            None if self.exe.is_none() => return Err("markers: required when exe is absent".into()),
            Some(groups)
                if groups.is_empty()
                    || groups.iter().any(|group| {
                        group.any_of.is_empty() || group.any_of.iter().any(|path| !is_path(path))
                    }) =>
            {
                return Err("markers: expected nonempty groups of relative paths".into());
            }
            _ => {}
        }
        if let Some(alt_ids) = &self.alt_steam_ids {
            if self.steam.is_none() {
                return Err("alt_steam_ids: requires a `steam` id".into());
            }
            if alt_ids.is_empty() {
                return Err("alt_steam_ids: must not be empty".into());
            }
            let mut seen = HashSet::with_capacity(alt_ids.len());
            for &id in alt_ids {
                if self.steam == Some(id) || !seen.insert(id) {
                    return Err("alt_steam_ids: duplicate steam id".into());
                }
            }
        }
        if let Some(stores) = &self.stores {
            if stores.is_empty() {
                return Err("stores: must not be empty".into());
            }
            let mut seen = HashSet::with_capacity(stores.len());
            for &store in stores {
                if !seen.insert(store) {
                    return Err("stores: duplicate store entry".into());
                }
            }
            if stores.contains(&SocketStoreKind::Steam) && self.steam.is_none() {
                return Err("stores: `steam` store requires a `steam` id".into());
            }
        }
        self.validate_saves(source)
    }

    fn validate_saves(&self, source: TitleSource) -> Result<(), String> {
        let (documents, roots) = match &self.saves {
            Some(Saves::Documents { roots }) => (true, roots.as_slice()),
            Some(Saves::GameRelative { roots }) => (false, roots.as_slice()),
            None => (false, &[][..]),
        };
        if self.saves.is_some()
            && (roots.is_empty()
                || roots.iter().any(|root| {
                    !is_path(&root.relative)
                        || root.extensions.is_empty()
                        || root.extensions.iter().any(|ext| !valid_extension(ext))
                }))
        {
            return Err("saves: invalid save roots or extensions".into());
        }
        if source == TitleSource::Builtin {
            let reviewed: Vec<_> = BUNDLED_SAVE_PATH_DATA
                .iter()
                .filter(|record| record.game_key == self.id)
                .map(|record| record.root)
                .collect();
            let matches_review = if documents {
                reviewed.len() == roots.len()
                    && reviewed.iter().zip(roots).all(|(known, declared)| {
                        known.relative == declared.relative
                            && known
                                .extensions
                                .iter()
                                .copied()
                                .eq(declared.extensions.iter().map(String::as_str))
                    })
            } else {
                reviewed.is_empty()
            };
            if !matches_review {
                return Err("saves: Documents roots must match the reviewed save rows".into());
            }
        }
        Ok(())
    }

    fn expand(&self, source: TitleSource, interner: &mut Interner) -> Title {
        let behaviour = lookup_behaviour(&self.behaviour).expect("validated behaviour");
        let socket_meta = SocketMeta {
            id: &self.id,
            name: &self.name,
            folder: &self.folder,
            exe: self.exe.as_deref(),
            data: self.data.as_deref(),
            steam: self.steam,
        };
        let caps = behaviour.capabilities(&socket_meta, &mut |s| interner.intern(s));
        let exe = self.exe.as_deref().map(|exe| interner.intern(exe));
        let data = match self.data.as_deref().unwrap_or(caps.default_data_root) {
            "install" => DataRoot::Install,
            name => DataRoot::Child(interner.intern(name)),
        };
        let markers = match &self.markers {
            Some(groups) => leak(
                groups
                    .iter()
                    .map(|group| MarkerGroup {
                        root: match group.root {
                            Root::Install => MarkerRoot::Install,
                            Root::Data => MarkerRoot::Data,
                        },
                        any_of: interner.intern_slice(&group.any_of),
                    })
                    .collect(),
            ),
            None => {
                let mut candidates = vec![exe.expect("validated marker")];
                if let Some(alt_exes) = &self.alt_exes {
                    for alt in alt_exes {
                        candidates.push(interner.intern(alt));
                    }
                }
                leak(vec![MarkerGroup::install(leak(candidates))])
            }
        };
        let stores = self.stores(source, behaviour.tag());
        Title {
            key: interner.intern(&self.id),
            display_name: interner.intern(&self.name),
            source,
            folder: Some(interner.intern(&self.folder)),
            exe,
            steam_identity: self.steam,
            stores: leak(stores),
            layout: GameLayout { data, markers },
            installation_target: caps.target,
            deploy: caps.deploy,
            launch: caps.launch,
            plugins: caps.plugins,
            settings: caps.settings,
            settings_directory: caps.settings_directory,
            saves: match &self.saves {
                Some(Saves::Documents { roots }) => {
                    SaveCapability::Documents(interner.intern_saves(roots))
                }
                Some(Saves::GameRelative { roots }) => {
                    SaveCapability::GameRelative(interner.intern_saves(roots))
                }
                None => SaveCapability::None,
            },
            archives: caps.archives,
            tools: caps.tools,
            installers: caps.installers,
            behaviour,
        }
    }

    fn stores(&self, source: TitleSource, behaviour_tag: &str) -> Vec<StoreSpec> {
        if let Some(explicit) = &self.stores {
            let mut specs = Vec::new();
            for &store in explicit {
                match store {
                    SocketStoreKind::Steam => {
                        if let Some(id) = self.steam {
                            specs.push(StoreSpec::Steam(id));
                        }
                        if let Some(alt_ids) = &self.alt_steam_ids {
                            for &id in alt_ids {
                                specs.push(StoreSpec::Steam(id));
                            }
                        }
                    }
                    SocketStoreKind::Manual => specs.push(StoreSpec::Manual),
                    SocketStoreKind::Gog | SocketStoreKind::Epic | SocketStoreKind::Xbox => {}
                }
            }
            return specs;
        }

        match self.steam {
            None => vec![StoreSpec::Manual],
            Some(id) => {
                let mut specs = vec![StoreSpec::Steam(id)];
                if let Some(alt_ids) = &self.alt_steam_ids {
                    for &alt in alt_ids {
                        specs.push(StoreSpec::Steam(alt));
                    }
                }
                if source == TitleSource::User
                    || matches!(
                        behaviour_tag,
                        "bethesda_classic" | "bethesda_modern" | "openmw"
                    )
                {
                    specs.push(StoreSpec::Manual);
                }
                specs
            }
        }
    }
}

fn is_name(value: &str) -> bool {
    !value.contains('/') && is_path(value)
}

fn is_path(value: &str) -> bool {
    RelativePath::parse(value).is_ok()
}

fn leak<T>(values: Vec<T>) -> &'static [T] {
    Box::leak(values.into_boxed_slice())
}

#[derive(Default)]
pub(crate) struct Interner {
    strings: HashSet<&'static str>,
}

impl Interner {
    pub(crate) fn intern(&mut self, value: &str) -> &'static str {
        if let Some(&existing) = self.strings.get(value) {
            return existing;
        }
        let value: &'static str = Box::leak(value.to_owned().into_boxed_str());
        self.strings.insert(value);
        value
    }

    fn intern_slice(&mut self, values: &[String]) -> &'static [&'static str] {
        leak(values.iter().map(|value| self.intern(value)).collect())
    }

    fn intern_saves(&mut self, roots: &[SaveDocument]) -> &'static [SaveRoot] {
        leak(
            roots
                .iter()
                .map(|root| SaveRoot {
                    relative: self.intern(&root.relative),
                    extensions: self.intern_slice(&root.extensions),
                })
                .collect(),
        )
    }
}
