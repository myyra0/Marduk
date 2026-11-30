//! Local save locations and bounded save-entry inventory.
//!
//! Discovery is read-only. A location is a typed row that may be unavailable;
//! absence is reported, never repaired. Bundled path data is versioned with
//! provenance, and a host-supplied Documents root can only locate an entry, not
//! authorize a write.

use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::definitions::StoreKind;

/// Revision of the bundled save-path vocabulary understood by this build.
pub const SAVE_PATH_DATA_SCHEMA: u32 = 1;

/// Maximum regular files returned from one location. A larger directory is a
/// typed refusal rather than an unbounded inventory.
pub const SAVE_ENTRY_LIMIT: usize = 4096;

/// SHA-256 of [`canonical_save_path_data`], frozen with [`SAVE_PATH_DATA_SCHEMA`].
pub const SAVE_PATH_DATA_SHA256: &str =
    "7dd328c62d36bd1a05be64cd3ae2829c2b7a74eb3d5ea2379c13c82b00a572d8";

/// Where a location row came from. A bundled row points at reviewed, versioned
/// data; a manual row is the user's explicit folder; a profile row is derived
/// from the selected profile root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveLocationSource {
    Bundled(&'static SavePathRecord),
    Manual,
    Profile,
}

/// Which host root resolved a bundled token path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveLocationKind {
    /// The current user's own Documents folder.
    Native,
    /// The Documents folder inside a selected Wine/Proton prefix.
    Prefix,
    /// An explicitly configured manual save folder.
    Manual,
    /// A profile-local save folder.
    Profile,
}

/// Availability is observed now. `Missing` means the path is absent and was
/// not created; `Unavailable` means the path exists but is not an ordinary
/// directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveLocationAvailability {
    Available,
    Missing,
    Unavailable,
}

/// Stable location identity. It is derived from the location kind and its
/// relative root, never from a display name or a definition schema revision.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SaveLocationId(String);

impl SaveLocationId {
    fn new(value: String) -> Self {
        Self(value)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One discovered location. `path` is the live spelling; `availability` says
/// whether it is an ordinary directory at read time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveLocation {
    pub id: SaveLocationId,
    pub kind: SaveLocationKind,
    pub source: SaveLocationSource,
    pub path: PathBuf,
    pub availability: SaveLocationAvailability,
    /// Case-insensitive save extensions claimed by this location.
    pub extensions: &'static [&'static str],
}

/// The profile whose local save folder should be included.
#[derive(Clone, Copy, Debug)]
pub struct SaveProfileRef<'a> {
    pub id: &'a str,
    /// The profile directory that contains the game's save folder.
    pub root: &'a Path,
}

/// One read-only discovery request. Root paths are supplied by the caller from
/// verified platform discovery; they are never inferred from a game title.
#[derive(Clone, Copy, Debug)]
pub struct SaveLocationRequest<'a> {
    pub game_key: &'a str,
    pub store: StoreKind,
    pub native_documents: Option<&'a Path>,
    pub prefix_documents: Option<&'a Path>,
    pub profile: Option<SaveProfileRef<'a>>,
    pub manual: Option<&'a Path>,
}

/// One exact regular-file entry beneath a save location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveEntry {
    /// Exact file name relative to the location. No separator is synthesized.
    pub relative: String,
    /// Observed identity for stale-plan checks.
    pub revision: SaveRevision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveRevision {
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveEntryError {
    /// The location is absent or is not an ordinary directory.
    Unavailable,
    /// The directory contains more matching regular files than [`SAVE_ENTRY_LIMIT`].
    Bounded,
    /// A native read failed.
    Io,
}

/// A reviewed, game-relative save root. The spelling is relative to a host
/// Documents root and is validated before it can be declared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveRoot {
    pub relative: &'static str,
    pub extensions: &'static [&'static str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveRootError {
    Empty,
    Absolute,
    ParentTraversal,
    RemoteTransport,
    InvalidPath,
}

impl SaveRoot {
    /// Build one data-only save root. Invalid spellings are refused at compile
    /// time for bundled declarations and at run time for tested values.
    pub const fn new(
        relative: &'static str,
        extensions: &'static [&'static str],
    ) -> Result<Self, SaveRootError> {
        match validate_relative(relative) {
            Ok(()) => {}
            Err(error) => return Err(error),
        }
        if extensions.is_empty() {
            return Err(SaveRootError::InvalidPath);
        }
        let mut index = 0;
        while index < extensions.len() {
            if !valid_extension(extensions[index]) {
                return Err(SaveRootError::InvalidPath);
            }
            index += 1;
        }
        Ok(Self {
            relative,
            extensions,
        })
    }

    pub fn validate(&self) -> Result<(), SaveRootError> {
        Self::new(self.relative, self.extensions).map(|_| ())
    }

    /// Location identity excludes definition revisions and display names.
    pub fn location_identity(&self, kind: SaveLocationKind) -> SaveLocationId {
        SaveLocationId::new(format!("{}:{}", kind_token(kind), self.relative))
    }
}

/// Reviewed provenance for the bundled save-path records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavePathProvenance {
    pub source: &'static str,
    pub reviewed: &'static str,
    pub redistribution: &'static str,
}

/// One bundled, game-relative save path. Lookup uses the stable game key and
/// store only; there is deliberately no display-name field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavePathRecord {
    pub game_key: &'static str,
    pub store: StoreKind,
    pub root: &'static SaveRoot,
    pub provenance: &'static SavePathProvenance,
}

pub static SAVE_PATH_PROVENANCE: SavePathProvenance = SavePathProvenance {
    source: "project-authored from reviewed local save-path observations",
    reviewed: "2026-11-30",
    redistribution: "project-owned",
};

pub static SKYRIM_SE_STEAM_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Skyrim Special Edition/Saves", &["ess", "skse"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Skyrim SE Steam save root is not portable"),
    };

pub static SKYRIM_SE_GOG_ROOT: SaveRoot = match SaveRoot::new(
    "My Games/Skyrim Special Edition GOG/Saves",
    &["ess", "skse"],
) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Skyrim SE GOG save root is not portable"),
};

pub static SKYRIM_VR_ROOT: SaveRoot = match SaveRoot::new("My Games/Skyrim VR/Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Skyrim VR save root is not portable"),
};

pub static OBLIVION_ROOT: SaveRoot = match SaveRoot::new("My Games/Oblivion/Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Oblivion save root is not portable"),
};

pub static OBLIVION_GOG_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Oblivion GOG/Saves", &["ess"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Oblivion GOG save root is not portable"),
    };

pub static NEHRIM_ROOT: SaveRoot = match SaveRoot::new("My Games/Nehrim/Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Nehrim save root is not portable"),
};

pub static SKYRIM_LE_ROOT: SaveRoot = match SaveRoot::new("My Games/Skyrim/Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Skyrim save root is not portable"),
};

pub static SKYRIM_LE_GOG_ROOT: SaveRoot = match SaveRoot::new("My Games/Skyrim GOG/Saves", &["ess"])
{
    Ok(root) => root,
    Err(_) => panic!("the bundled Skyrim GOG save root is not portable"),
};

pub static ENDERAL_ROOT: SaveRoot = match SaveRoot::new("My Games/Enderal/Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Enderal save root is not portable"),
};

pub static ENDERAL_GOG_ROOT: SaveRoot = match SaveRoot::new("My Games/Enderal GOG/Saves", &["ess"])
{
    Ok(root) => root,
    Err(_) => panic!("the bundled Enderal GOG save root is not portable"),
};

pub static ENDERAL_SE_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Enderal Special Edition/Saves", &["ess"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Enderal SE save root is not portable"),
    };

pub static ENDERAL_SE_GOG_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Enderal Special Edition GOG/Saves", &["ess"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Enderal SE GOG save root is not portable"),
    };

pub static FALLOUT3_ROOT: SaveRoot = match SaveRoot::new("My Games/Fallout3/Saves", &["fos"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Fallout 3 save root is not portable"),
};

pub static FALLOUT3_GOG_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Fallout3 GOG/Saves", &["fos"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Fallout 3 GOG save root is not portable"),
    };

pub static FALLOUT_NV_ROOT: SaveRoot = match SaveRoot::new("My Games/FalloutNV/Saves", &["fos"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Fallout NV save root is not portable"),
};

pub static FALLOUT_NV_GOG_ROOT: SaveRoot =
    match SaveRoot::new("My Games/FalloutNV GOG/Saves", &["fos"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Fallout NV GOG save root is not portable"),
    };

pub static FALLOUT4_ROOT: SaveRoot = match SaveRoot::new("My Games/Fallout4/Saves", &["fos"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Fallout 4 save root is not portable"),
};

pub static FALLOUT4_GOG_ROOT: SaveRoot =
    match SaveRoot::new("My Games/Fallout4 GOG/Saves", &["fos"]) {
        Ok(root) => root,
        Err(_) => panic!("the bundled Fallout 4 GOG save root is not portable"),
    };

pub static FALLOUT4_VR_ROOT: SaveRoot = match SaveRoot::new("My Games/Fallout4VR/Saves", &["fos"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Fallout 4 VR save root is not portable"),
};

pub static STARFIELD_ROOT: SaveRoot = match SaveRoot::new("My Games/Starfield/Saves", &["sfs"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Starfield save root is not portable"),
};

pub static MORROWIND_ROOT: SaveRoot = match SaveRoot::new("Saves", &["ess"]) {
    Ok(root) => root,
    Err(_) => panic!("the bundled Morrowind save root is not portable"),
};

const fn steam(game_key: &'static str, root: &'static SaveRoot) -> SavePathRecord {
    SavePathRecord {
        game_key,
        store: StoreKind::Steam,
        root,
        provenance: &SAVE_PATH_PROVENANCE,
    }
}

const fn gog(game_key: &'static str, root: &'static SaveRoot) -> SavePathRecord {
    SavePathRecord {
        game_key,
        store: StoreKind::Gog,
        root,
        provenance: &SAVE_PATH_PROVENANCE,
    }
}

const fn manual(game_key: &'static str, root: &'static SaveRoot) -> SavePathRecord {
    SavePathRecord {
        game_key,
        store: StoreKind::Manual,
        root,
        provenance: &SAVE_PATH_PROVENANCE,
    }
}

pub static BUNDLED_SAVE_PATH_DATA: &[SavePathRecord] = &[
    steam("skyrim_se", &SKYRIM_SE_STEAM_ROOT),
    gog("skyrim_se", &SKYRIM_SE_GOG_ROOT),
    steam("skyrimvr", &SKYRIM_VR_ROOT),
    steam("morrowind", &MORROWIND_ROOT),
    steam("oblivion", &OBLIVION_ROOT),
    gog("oblivion", &OBLIVION_GOG_ROOT),
    manual("nehrim", &NEHRIM_ROOT),
    steam("skyrim", &SKYRIM_LE_ROOT),
    gog("skyrim", &SKYRIM_LE_GOG_ROOT),
    steam("enderal", &ENDERAL_ROOT),
    gog("enderal", &ENDERAL_GOG_ROOT),
    steam("enderalse", &ENDERAL_SE_ROOT),
    gog("enderalse", &ENDERAL_SE_GOG_ROOT),
    steam("fallout3", &FALLOUT3_ROOT),
    gog("fallout3", &FALLOUT3_GOG_ROOT),
    steam("fallout3goty", &FALLOUT3_ROOT),
    gog("fallout3goty", &FALLOUT3_GOG_ROOT),
    steam("falloutnv", &FALLOUT_NV_ROOT),
    gog("falloutnv", &FALLOUT_NV_GOG_ROOT),
    steam("falloutnc", &FALLOUT_NV_ROOT),
    gog("falloutnc", &FALLOUT_NV_GOG_ROOT),
    steam("ttw", &FALLOUT_NV_ROOT),
    gog("ttw", &FALLOUT_NV_GOG_ROOT),
    steam("fallout4", &FALLOUT4_ROOT),
    gog("fallout4", &FALLOUT4_GOG_ROOT),
    steam("fallout4vr", &FALLOUT4_VR_ROOT),
    steam("starfield", &STARFIELD_ROOT),
];

/// Bundled records for one stable identity. A missing store is not substituted
/// with another store's row.
pub fn save_path_records(
    game_key: &str,
    store: StoreKind,
) -> impl Iterator<Item = &'static SavePathRecord> + '_ {
    BUNDLED_SAVE_PATH_DATA
        .iter()
        .filter(move |record| record.game_key == game_key && record.store == store)
}

/// Resolve the typed location rows for one request. Nothing is created, and a
/// missing root is returned as an unavailable row rather than dropped.
pub fn save_locations(request: &SaveLocationRequest<'_>) -> Vec<SaveLocation> {
    let records: Vec<&'static SavePathRecord> =
        save_path_records(request.game_key, request.store).collect();
    // The reviewed extensions of the store's own record also describe a manual
    // or profile folder: those rows carry saves of the same game.
    let extensions = records
        .first()
        .map(|record| record.root.extensions)
        .unwrap_or(&[]);

    let mut locations = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();

    // The user's explicit folder leads, then the selected profile's own folder,
    // then the store roots expanded under each supplied Documents root.
    if let Some(manual) = request.manual {
        push_location(
            &mut locations,
            &mut seen,
            SaveLocation {
                id: SaveLocationId::new(format!("manual:{}", manual.display())),
                kind: SaveLocationKind::Manual,
                source: SaveLocationSource::Manual,
                path: manual.to_path_buf(),
                availability: availability(manual),
                extensions,
            },
        );
    }

    if let Some(profile) = request.profile {
        let path = profile.root.join("Saves");
        push_location(
            &mut locations,
            &mut seen,
            SaveLocation {
                id: SaveLocationId::new(format!("profile:{}", profile.id)),
                kind: SaveLocationKind::Profile,
                source: SaveLocationSource::Profile,
                path: path.clone(),
                availability: availability(&path),
                extensions,
            },
        );
    }

    for (documents, kind) in [
        (request.prefix_documents, SaveLocationKind::Prefix),
        (request.native_documents, SaveLocationKind::Native),
    ] {
        let Some(documents) = documents else {
            continue;
        };
        for record in &records {
            let path = documents.join(record.root.relative);
            push_location(
                &mut locations,
                &mut seen,
                SaveLocation {
                    id: record.root.location_identity(kind),
                    kind,
                    source: SaveLocationSource::Bundled(record),
                    path: path.clone(),
                    availability: availability(&path),
                    extensions: record.root.extensions,
                },
            );
        }
    }

    locations
}

/// Keep one row per real path. The first row keeps its live spelling; later
/// aliases of the same folder are dropped rather than listed twice.
fn push_location(
    locations: &mut Vec<SaveLocation>,
    seen: &mut Vec<PathBuf>,
    location: SaveLocation,
) {
    let key = real_key(&location.path);
    if seen.contains(&key) {
        return;
    }
    seen.push(key);
    locations.push(location);
}

/// Resolve a path to its physical spelling when it exists, and otherwise fold
/// `.`/`..` without touching the filesystem.
fn real_key(path: &Path) -> PathBuf {
    if let Ok(resolved) = fs::canonicalize(path) {
        return resolved;
    }
    let mut folded = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                folded.pop();
            }
            other => folded.push(other.as_os_str()),
        }
    }
    if folded.as_os_str().is_empty() {
        path.to_path_buf()
    } else {
        folded
    }
}

/// List bounded regular-file save entries under one location. Subdirectories,
/// unrelated extensions and symlinks are ignored. Absence is an error, not an
/// empty directory to create.
pub fn save_entries(location: &SaveLocation) -> Result<Vec<SaveEntry>, SaveEntryError> {
    // Read availability live: a row may have been built before the folder was
    // removed, and listing must never create it.
    if availability(&location.path) != SaveLocationAvailability::Available {
        return Err(SaveEntryError::Unavailable);
    }

    let reader = fs::read_dir(&location.path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => SaveEntryError::Unavailable,
        _ => SaveEntryError::Io,
    })?;

    let mut entries = Vec::new();
    for item in reader {
        let item = item.map_err(|_| SaveEntryError::Io)?;
        // `file_type` does not follow a link, so links, directories and special
        // files are dropped here.
        let file_type = item.file_type().map_err(|_| SaveEntryError::Io)?;
        if !file_type.is_file() {
            continue;
        }
        let Some(name) = item.file_name().to_str().map(str::to_owned) else {
            // A non-UTF-8 name has no exact `relative` spelling; skip it.
            continue;
        };
        let extension = Path::new(&name)
            .extension()
            .and_then(OsStr::to_str)
            .unwrap_or_default();
        if !location
            .extensions
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(extension))
        {
            continue;
        }
        if entries.len() == SAVE_ENTRY_LIMIT {
            return Err(SaveEntryError::Bounded);
        }
        let metadata = item.metadata().map_err(|_| SaveEntryError::Io)?;
        entries.push(SaveEntry {
            relative: name,
            revision: SaveRevision {
                bytes: metadata.len(),
                modified: metadata.modified().ok(),
            },
        });
    }
    entries.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(entries)
}

/// Canonical bytes covered by [`SAVE_PATH_DATA_SHA256`].
fn canonical_save_path_data() -> String {
    let mut text = format!("schema={}\n", SAVE_PATH_DATA_SCHEMA);
    for record in BUNDLED_SAVE_PATH_DATA {
        text.push_str(&format!(
            "game={}\nstore={}\nroot={}\nextensions={}\nsource={}\nreviewed={}\nredistribution={}\n",
            record.game_key,
            store_token(record.store),
            record.root.relative,
            record.root.extensions.join(","),
            record.provenance.source,
            record.provenance.reviewed,
            record.provenance.redistribution,
        ));
    }
    text
}

/// Digest of the bundled save-path data.
pub fn save_path_data_digest() -> String {
    let digest = Sha256::digest(canonical_save_path_data().as_bytes());
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn availability(path: &Path) -> SaveLocationAvailability {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => SaveLocationAvailability::Available,
        Ok(_) => SaveLocationAvailability::Unavailable,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            SaveLocationAvailability::Missing
        }
        Err(_) => SaveLocationAvailability::Unavailable,
    }
}

fn kind_token(kind: SaveLocationKind) -> &'static str {
    match kind {
        SaveLocationKind::Native => "native",
        SaveLocationKind::Prefix => "prefix",
        SaveLocationKind::Manual => "manual",
        SaveLocationKind::Profile => "profile",
    }
}

fn store_token(store: StoreKind) -> &'static str {
    match store {
        StoreKind::Steam => "steam",
        StoreKind::Gog => "gog",
        StoreKind::Epic => "epic",
        StoreKind::Xbox => "xbox",
        StoreKind::Manual => "manual",
    }
}

const fn is_alpha(byte: u8) -> bool {
    (byte >= b'a' && byte <= b'z') || (byte >= b'A' && byte <= b'Z')
}

const fn validate_relative(value: &str) -> Result<(), SaveRootError> {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return Err(SaveRootError::Empty);
    }
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return Err(SaveRootError::Absolute);
    }
    if bytes.len() >= 2 && is_alpha(bytes[0]) && bytes[1] == b':' {
        return Err(SaveRootError::Absolute);
    }
    if contains_remote(bytes) {
        return Err(SaveRootError::RemoteTransport);
    }
    if contains_parent(bytes) || contains_empty_component(bytes) {
        return Err(SaveRootError::ParentTraversal);
    }
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] < 0x20 {
            return Err(SaveRootError::InvalidPath);
        }
        index += 1;
    }
    Ok(())
}

const fn contains_remote(bytes: &[u8]) -> bool {
    let mut index = 0;
    while index + 2 < bytes.len() {
        if bytes[index] == b':' && bytes[index + 1] == b'/' && bytes[index + 2] == b'/' {
            return true;
        }
        index += 1;
    }
    false
}

const fn contains_parent(bytes: &[u8]) -> bool {
    let mut start = 0;
    let mut index = 0;
    while index <= bytes.len() {
        let at_end = index == bytes.len();
        if at_end || bytes[index] == b'/' || bytes[index] == b'\\' {
            if index - start == 2 && bytes[start] == b'.' && bytes[start + 1] == b'.' {
                return true;
            }
            start = index + 1;
        }
        index += 1;
    }
    false
}

const fn contains_empty_component(bytes: &[u8]) -> bool {
    let mut index = 1;
    while index < bytes.len() {
        let previous = bytes[index - 1];
        if bytes[index] == b'/' || bytes[index] == b'\\' {
            if previous == b'/' || previous == b'\\' {
                return true;
            }
        }
        index += 1;
    }
    false
}

const fn valid_extension(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if !(byte >= b'a' && byte <= b'z')
            && !(byte >= b'A' && byte <= b'Z')
            && !(byte >= b'0' && byte <= b'9')
        {
            return false;
        }
        index += 1;
    }
    true
}
