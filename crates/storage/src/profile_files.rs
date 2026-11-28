//! Editable profile documents.
//!
//! `profile.toml` and `modlist.toml` are the authority for a profile's header
//! and ordered rows. This module parses, validates and writes one complete
//! document at a time through a checked sibling replacement; it never patches a
//! document in place and never deletes the previous one before the new one is
//! visible. See `docs/adr/0011-m2-file-backed-resolution.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use marduk_core::root_identity::RootError;
use marduk_platform::effects;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub(crate) const PROFILE_FILE: &str = "profile.toml";
pub(crate) const MODLIST_FILE: &str = "modlist.toml";
pub(crate) const LOADORDER_FILE: &str = "loadorder.txt";
pub(crate) const PROFILES_DIR: &str = "profiles";

/// One typed failure of a profile document operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProfileFileError {
    /// The document is missing, malformed, carries an unknown field, or the
    /// registered directory no longer matches its recorded identity. The path
    /// is the exact document the client must look at.
    InvalidProfileFile { path: PathBuf },
    /// The caller's content token is not the document's current token.
    Stale,
    /// The new document was published but could not be confirmed by a reread.
    /// The previous bytes are retained at `retained_output`; the caller reports
    /// the uncertainty and rereads instead of rolling back.
    Uncertain {
        path: PathBuf,
        retained_output: PathBuf,
    },
    /// A checked native operation failed.
    Io,
}

/// One profile header as the documents spell it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ProfileDocument {
    pub name: String,
    pub hidden: bool,
    pub locked: bool,
}

impl Default for ProfileDocument {
    fn default() -> Self {
        Self {
            name: "Default".to_owned(),
            hidden: false,
            locked: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Mod {
        member_id: u64,
        mod_id: u64,
        name: String,
        enabled: bool,
        notes: String,
        url: String,
        properties: BTreeMap<String, String>,
    },
    Separator {
        member_id: u64,
        name: String,
        locked: bool,
    },
}

impl Row {
    pub(crate) fn member_id(&self) -> u64 {
        match self {
            Self::Mod { member_id, .. } | Self::Separator { member_id, .. } => *member_id,
        }
    }

    pub(crate) fn is_separator(&self) -> bool {
        matches!(self, Self::Separator { .. })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ModlistDocument {
    pub rows: Vec<Row>,
}

/// A document read: the parsed value plus the raw SHA-256 of its exact bytes.
#[derive(Clone, Debug)]
pub(crate) struct Document<T> {
    pub value: T,
    pub at: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileToml {
    name: String,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    locked: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ModlistToml {
    #[serde(default)]
    rows: Vec<RowToml>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RowToml {
    kind: String,
    member_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mod_id: Option<u64>,
    name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    notes: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    properties: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    locked: Option<bool>,
}

fn invalid(path: &Path) -> ProfileFileError {
    ProfileFileError::InvalidProfileFile {
        path: path.to_path_buf(),
    }
}

fn parse_profile(bytes: &[u8], path: &Path) -> Result<ProfileDocument, ProfileFileError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid(path))?;
    let doc: ProfileToml = toml::from_str(text).map_err(|_| invalid(path))?;
    validate_name(&doc.name).map_err(|_| invalid(path))?;
    Ok(ProfileDocument {
        name: doc.name,
        hidden: doc.hidden,
        locked: doc.locked,
    })
}

pub(crate) fn render_profile(document: &ProfileDocument) -> Vec<u8> {
    let doc = ProfileToml {
        name: document.name.clone(),
        hidden: document.hidden,
        locked: document.locked,
    };
    toml::to_string(&doc)
        .expect("a profile header is representable in TOML")
        .into_bytes()
}

fn parse_modlist(bytes: &[u8], path: &Path) -> Result<ModlistDocument, ProfileFileError> {
    let text = std::str::from_utf8(bytes).map_err(|_| invalid(path))?;
    let doc: ModlistToml = toml::from_str(text).map_err(|_| invalid(path))?;
    let mut members = BTreeSet::new();
    let mut rows = Vec::with_capacity(doc.rows.len());
    for row in doc.rows {
        if row.member_id == 0 || row.member_id > i64::MAX as u64 {
            return Err(invalid(path));
        }
        if !members.insert(row.member_id) {
            return Err(invalid(path));
        }
        validate_name(&row.name).map_err(|_| invalid(path))?;
        match row.kind.as_str() {
            "mod" => {
                let mod_id = row.mod_id.ok_or_else(|| invalid(path))?;
                if mod_id == 0 || mod_id > i64::MAX as u64 || row.locked.is_some() {
                    return Err(invalid(path));
                }
                rows.push(Row::Mod {
                    member_id: row.member_id,
                    mod_id,
                    name: row.name,
                    enabled: row.enabled.unwrap_or(true),
                    notes: row.notes.unwrap_or_default(),
                    url: row.url.unwrap_or_default(),
                    properties: row.properties.unwrap_or_default(),
                });
            }
            "separator" => {
                if row.mod_id.is_some()
                    || row.enabled.is_some()
                    || row.notes.is_some()
                    || row.url.is_some()
                    || row.properties.is_some()
                {
                    return Err(invalid(path));
                }
                rows.push(Row::Separator {
                    member_id: row.member_id,
                    name: row.name,
                    locked: row.locked.unwrap_or(false),
                });
            }
            _ => return Err(invalid(path)),
        }
    }
    Ok(ModlistDocument { rows })
}

pub(crate) fn render_modlist(document: &ModlistDocument) -> Vec<u8> {
    let mut output = String::new();
    for row in &document.rows {
        output.push_str("[[rows]]\n");
        match row {
            Row::Mod {
                member_id,
                mod_id,
                name,
                enabled,
                notes,
                url,
                properties,
            } => {
                output.push_str("kind = \"mod\"\n");
                output.push_str(&format!("member_id = {member_id}\n"));
                output.push_str(&format!("mod_id = {mod_id}\n"));
                output.push_str(&format!("name = {}\n", toml_string(name)));
                output.push_str(&format!("enabled = {enabled}\n"));
                output.push_str(&format!("notes = {}\n", toml_string(notes)));
                output.push_str(&format!("url = {}\n", toml_string(url)));
                if !properties.is_empty() {
                    // One inline table per row: a nested table would attach to
                    // the wrong element across repeated `[[rows]]`.
                    let entries: Vec<String> = properties
                        .iter()
                        .map(|(key, value)| {
                            format!("{} = {}", toml_string(key), toml_string(value))
                        })
                        .collect();
                    output.push_str(&format!("properties = {{ {} }}\n", entries.join(", ")));
                }
            }
            Row::Separator {
                member_id,
                name,
                locked,
            } => {
                output.push_str("kind = \"separator\"\n");
                output.push_str(&format!("member_id = {member_id}\n"));
                output.push_str(&format!("name = {}\n", toml_string(name)));
                output.push_str(&format!("locked = {locked}\n"));
            }
        }
        output.push('\n');
    }
    output.into_bytes()
}

/// A quoted TOML basic string with only the escapes the format requires.
fn toml_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '\\' => output.push_str("\\\\"),
            '"' => output.push_str("\\\""),
            '\u{08}' => output.push_str("\\b"),
            '\t' => output.push_str("\\t"),
            '\n' => output.push_str("\\n"),
            '\u{0c}' => output.push_str("\\f"),
            '\r' => output.push_str("\\r"),
            character if (character as u32) < 0x20 || character == '\u{7f}' => {
                output.push_str(&format!("\\u{:04X}", character as u32));
            }
            character => output.push(character),
        }
    }
    output.push('"');
    output
}

/// Shared display-name rule for profiles and profile members. The name is
/// never used to derive a path, so separators are ordinary characters.
pub fn validate_name(raw: &str) -> Result<(), ()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 120 || trimmed.chars().any(char::is_control) {
        return Err(());
    }
    Ok(())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let mut output = String::with_capacity(64);
    for byte in hasher.finalize() {
        write!(&mut output, "{byte:02x}").expect("writing to a string cannot fail");
    }
    output
}

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

/// The profile-scoped deployment/import/order token.
pub(crate) fn revision_token(profile_id: u64, modlist_sha256: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"marduk-profile-revision-v1");
    hasher.update([0u8]);
    hasher.update(profile_id.to_le_bytes());
    hasher.update(modlist_sha256);
    hasher.finalize().into()
}

pub(crate) fn profile_path(root: &Path, profile_id: u64) -> PathBuf {
    root.join(PROFILES_DIR).join(profile_id.to_string())
}

/// Read one document through the pinned profile directory.
pub(crate) fn read_document<T>(
    directory: &Path,
    name: &str,
    parse: impl Fn(&[u8], &Path) -> Result<T, ProfileFileError>,
) -> Result<Document<T>, ProfileFileError> {
    let path = directory.join(name);
    let bytes = read_checked(&path)?;
    let value = parse(&bytes, &path)?;
    Ok(Document {
        value,
        at: sha256_hex(&bytes),
    })
}

pub(crate) fn read_checked(path: &Path) -> Result<Vec<u8>, ProfileFileError> {
    let mut file = marduk_platform::open_private_file(path).map_err(|error| match error {
        RootError::TargetUnavailable | RootError::MissingParent | RootError::Io => {
            ProfileFileError::InvalidProfileFile {
                path: path.to_path_buf(),
            }
        }
        _ => ProfileFileError::InvalidProfileFile {
            path: path.to_path_buf(),
        },
    })?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|_| ProfileFileError::Io)?;
    Ok(bytes)
}

pub(crate) fn read_profile(
    directory: &Path,
) -> Result<Document<ProfileDocument>, ProfileFileError> {
    read_document(directory, PROFILE_FILE, parse_profile)
}

pub(crate) fn read_modlist(
    directory: &Path,
) -> Result<Document<ModlistDocument>, ProfileFileError> {
    read_document(directory, MODLIST_FILE, parse_modlist)
}

/// Read the profile's deployment inputs: the parsed rows plus the token.
pub(crate) fn read_members(
    directory: &Path,
) -> Result<(ProfileDocument, ModlistDocument, String, [u8; 32]), ProfileFileError> {
    let profile = read_profile(directory)?;
    let modlist = read_modlist(directory)?;
    let raw = read_checked(&directory.join(MODLIST_FILE))?;
    Ok((profile.value, modlist.value, modlist.at, sha256(&raw)))
}

/// Write `profile.toml`, preserving the previous document on any
/// pre-publication failure.
pub(crate) fn write_profile(
    directory: &Path,
    expected_at: &str,
    document: &ProfileDocument,
) -> Result<String, ProfileFileError> {
    write_document(
        directory,
        PROFILE_FILE,
        expected_at,
        &render_profile(document),
    )
}

/// Write `loadorder.txt` as one complete document through the checked sibling
/// replacement, retaining the previous bytes until the reread confirms.
pub(crate) fn write_loadorder(
    directory: &Path,
    expected_at: &str,
    bytes: &[u8],
) -> Result<String, ProfileFileError> {
    write_document(directory, LOADORDER_FILE, expected_at, bytes)
}

/// Write `modlist.toml` as one complete document.
pub(crate) fn write_modlist(
    directory: &Path,
    expected_at: &str,
    document: &ModlistDocument,
) -> Result<String, ProfileFileError> {
    write_document(
        directory,
        MODLIST_FILE,
        expected_at,
        &render_modlist(document),
    )
}

/// The additive group document. Its presence makes a registered profile a
/// group; a normal profile has none.
pub(crate) const GROUP_FILE: &str = "group.toml";

/// The durable target-committed/source-pending Move records of one target
/// profile directory.
pub(crate) const PENDING_TRANSFER_FILE: &str = "pending-transfer.toml";

pub(crate) fn read_group(
    directory: &Path,
) -> Result<Option<Document<crate::profile_groups::GroupDocument>>, ProfileFileError> {
    if fs::symlink_metadata(directory.join(GROUP_FILE)).is_err() {
        return Ok(None);
    }
    read_document(directory, GROUP_FILE, crate::profile_groups::parse_group).map(Some)
}

pub(crate) fn write_group(
    directory: &Path,
    expected_at: &str,
    document: &crate::profile_groups::GroupDocument,
) -> Result<String, ProfileFileError> {
    write_document(
        directory,
        GROUP_FILE,
        expected_at,
        &crate::profile_groups::render_group(document),
    )
}

pub(crate) fn read_pending(
    directory: &Path,
) -> Result<Option<Document<Vec<crate::profile_groups::PendingTransfer>>>, ProfileFileError> {
    if fs::symlink_metadata(directory.join(PENDING_TRANSFER_FILE)).is_err() {
        return Ok(None);
    }
    read_document(
        directory,
        PENDING_TRANSFER_FILE,
        crate::profile_groups::parse_pending,
    )
    .map(Some)
}

/// Write the pending records. `expected_at` and `during_create` keep the
/// meanings [`write_optional_document`] gives them.
pub(crate) fn write_pending(
    directory: &Path,
    expected_at: Option<&str>,
    records: &[crate::profile_groups::PendingTransfer],
    during_create: Option<&mut dyn FnMut() -> Result<(), ProfileFileError>>,
) -> Result<String, ProfileFileError> {
    let bytes = crate::profile_groups::render_pending(records);
    write_optional_document(
        directory,
        PENDING_TRANSFER_FILE,
        expected_at,
        &bytes,
        during_create,
    )
}

/// Write a document that may be absent. `Some(at)` replaces the exact document
/// holding that token; `None` creates the document only while the name is still
/// absent. Either way a refusal leaves the prior bytes at their name.
pub(crate) fn write_optional_document(
    directory: &Path,
    name: &str,
    expected_at: Option<&str>,
    bytes: &[u8],
    during_create: Option<&mut dyn FnMut() -> Result<(), ProfileFileError>>,
) -> Result<String, ProfileFileError> {
    match expected_at {
        Some(at) => write_document(directory, name, at, bytes),
        None => {
            if fs::symlink_metadata(directory.join(name)).is_ok() {
                return Err(ProfileFileError::Stale);
            }
            let directory_handle = marduk_platform::open_private_directory(directory)
                .map_err(|_| ProfileFileError::Io)?;
            let temp = format!(".{name}.{}.tmp", nonce());
            let temp_path = directory.join(&temp);
            write_checked_sibling_with_cut(&temp_path, bytes, during_create)?;
            if let Err(error) =
                effects::move_noreplace_in(&directory_handle, directory, &temp, name)
            {
                let _ = fs::remove_file(&temp_path);
                return Err(if error.kind() == std::io::ErrorKind::AlreadyExists {
                    ProfileFileError::Stale
                } else {
                    ProfileFileError::Io
                });
            }
            effects::sync_bound_directory(&directory_handle, directory)
                .map_err(|_| ProfileFileError::Io)?;
            Ok(sha256_hex(bytes))
        }
    }
}

/// Test-only switch that forces the post-publication reread to disagree, so the
/// uncertain branch is exercised without mocking the replacement syscall.
#[cfg(test)]
pub(crate) static FORCE_UNCERTAIN_READBACK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

fn write_document(
    directory: &Path,
    name: &str,
    expected_at: &str,
    bytes: &[u8],
) -> Result<String, ProfileFileError> {
    let path = directory.join(name);
    let directory_handle =
        marduk_platform::open_private_directory(directory).map_err(|_| ProfileFileError::Io)?;
    // The token is checked against the document that is about to be displaced,
    // under the caller's library gate.
    let current = read_checked(&path)?;
    if sha256_hex(&current) != expected_at {
        return Err(ProfileFileError::Stale);
    }

    let nonce = nonce();
    let temp = format!(".{name}.{nonce}.tmp");
    let retain = format!(".{name}.{nonce}.old");
    let temp_path = directory.join(&temp);
    write_checked_sibling(&temp_path, bytes)?;

    let published =
        match effects::publish_document(&directory_handle, directory, name, &temp, &retain) {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = fs::remove_file(&temp_path);
                // The exchange/replace refused before publishing: the old document
                // is still at its name.
                return Err(ProfileFileError::Io);
            }
        };
    let (published, retained) = published;
    let retained_path = directory.join(retained);

    // Reread the published name. A failure here keeps the previous bytes at the
    // retained spelling and reports uncertainty; nothing is rolled back.
    let confirmed = read_checked(&path)
        .map(|published_bytes| published_bytes == bytes)
        .unwrap_or(false);
    #[cfg(test)]
    let confirmed =
        confirmed && !FORCE_UNCERTAIN_READBACK.load(std::sync::atomic::Ordering::SeqCst);

    if published == effects::DocumentPublish::Uncertain || !confirmed {
        return Err(ProfileFileError::Uncertain {
            path: path.clone(),
            retained_output: retained_path,
        });
    }
    // This write discards only its own retained pre-image. An earlier uncertain
    // write's pre-image stays until manual removal (ADR 0011).
    effects::discard_document_retain(&directory_handle, directory, retained)
        .map_err(|_| ProfileFileError::Io)?;
    Ok(sha256_hex(bytes))
}

pub(crate) fn write_checked_sibling(path: &Path, bytes: &[u8]) -> Result<(), ProfileFileError> {
    write_checked_sibling_with_cut(path, bytes, None)
}

fn write_checked_sibling_with_cut(
    path: &Path,
    mut bytes: &[u8],
    during_write: Option<&mut dyn FnMut() -> Result<(), ProfileFileError>>,
) -> Result<(), ProfileFileError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|_| ProfileFileError::Io)?;
    if let Some(cut) = during_write {
        let (prefix, rest) = bytes.split_at(1);
        file.write_all(prefix).map_err(|_| ProfileFileError::Io)?;
        // An injected interruption leaves the partial file where it was opened.
        cut()?;
        bytes = rest;
    }
    if file.write_all(bytes).is_err() {
        let _ = fs::remove_file(path);
        return Err(ProfileFileError::Io);
    }
    if file.flush().is_err() || file.sync_all().is_err() {
        let _ = fs::remove_file(path);
        return Err(ProfileFileError::Io);
    }
    Ok(())
}

/// One complete profile directory staged beside its final name, then published
/// without replacing an existing directory.
pub(crate) struct StagedProfileDir {
    profiles: File,
    root: PathBuf,
    pub(crate) name: String,
    pub(crate) path: PathBuf,
}

impl StagedProfileDir {
    /// Stage a directory for `profile_id` under `profiles/`.
    pub(crate) fn new(
        root: &Path,
        root_handle: &File,
        profile_id: u64,
    ) -> Result<Self, ProfileFileError> {
        let profiles = marduk_platform::open_private_child_directory(root_handle, PROFILES_DIR)
            .map_err(|_| ProfileFileError::Io)?;
        let name = profile_id.to_string();
        let final_path = profile_path(root, profile_id);
        if fs::symlink_metadata(&final_path).is_ok() {
            // An occupied name is refused rather than adopted.
            return Err(ProfileFileError::Io);
        }
        let staging = format!(".{name}.{}", nonce());
        let staging_path = root.join(PROFILES_DIR).join(&staging);
        fs::create_dir(&staging_path).map_err(|_| ProfileFileError::Io)?;
        Ok(Self {
            profiles,
            root: root.to_path_buf(),
            name: staging,
            path: staging_path,
        })
    }

    /// Write one complete file inside the staging directory.
    pub(crate) fn write(&self, name: &str, bytes: &[u8]) -> Result<(), ProfileFileError> {
        write_checked_sibling(&self.path.join(name), bytes)
    }

    /// Copy an opaque file, preserving its exact bytes.
    pub(crate) fn copy(&self, name: &str, source: &Path) -> Result<(), ProfileFileError> {
        let bytes = fs::read(source).map_err(|_| ProfileFileError::Io)?;
        self.write(name, &bytes)
    }

    /// Publish the staged directory under its final numeric name.
    pub(crate) fn publish(self, profile_id: u64) -> Result<PathBuf, ProfileFileError> {
        let final_path = profile_path(&self.root, profile_id);
        let profiles_path = self.root.join(PROFILES_DIR);
        effects::move_directory_noreplace(
            &self.profiles,
            &self.name,
            &self.profiles,
            &profile_id.to_string(),
            &self.path,
            &final_path,
        )
        .map_err(|_| ProfileFileError::Io)?;
        effects::sync_bound_directory(&self.profiles, &profiles_path)
            .map_err(|_| ProfileFileError::Io)?;
        Ok(final_path)
    }
}

impl Drop for StagedProfileDir {
    fn drop(&mut self) {
        if self.path.exists() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

/// The native identity of a directory that was just published.
pub(crate) fn directory_identity(path: &Path) -> Result<Vec<u8>, ProfileFileError> {
    let identity = effects::directory_identity(path).map_err(|_| ProfileFileError::Io)?;
    Ok(crate::operation_journal::encode_root(&identity))
}

pub(crate) fn nonce() -> u64 {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("the operating system supplies randomness");
    u64::from_le_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The forced-uncertainty switch is process-wide, so document writers in
    /// this module take this lock.
    static DOCUMENT_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn temporary_root() -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        temp
    }

    fn seed(directory: &Path) {
        fs::create_dir_all(directory).unwrap();
        write_checked_sibling(
            &directory.join(PROFILE_FILE),
            &render_profile(&ProfileDocument::default()),
        )
        .unwrap();
        write_checked_sibling(
            &directory.join(MODLIST_FILE),
            &render_modlist(&ModlistDocument::default()),
        )
        .unwrap();
    }

    #[test]
    fn two_rows_keep_distinct_inline_properties() {
        let document = ModlistDocument {
            rows: vec![
                Row::Mod {
                    member_id: 1,
                    mod_id: 10,
                    name: "First".to_owned(),
                    enabled: true,
                    notes: "a\nnote".to_owned(),
                    url: String::new(),
                    properties: BTreeMap::from([
                        ("alpha".to_owned(), "one".to_owned()),
                        ("quoted key".to_owned(), "two\"three".to_owned()),
                    ]),
                },
                Row::Mod {
                    member_id: 2,
                    mod_id: 11,
                    name: "Second".to_owned(),
                    enabled: false,
                    notes: String::new(),
                    url: "https://example.invalid/x".to_owned(),
                    properties: BTreeMap::from([("beta".to_owned(), "four".to_owned())]),
                },
            ],
        };
        let rendered = render_modlist(&document);
        let text = String::from_utf8(rendered.clone()).unwrap();
        assert!(
            text.contains(
                "properties = { \"alpha\" = \"one\", \"quoted key\" = \"two\\\"three\" }"
            ),
            "{text}"
        );
        assert_eq!(text.matches("properties =").count(), 2, "{text}");
        let parsed = parse_modlist(&rendered, Path::new(MODLIST_FILE)).unwrap();
        assert_eq!(parsed, document);
    }

    #[test]
    fn documents_round_trip_and_reject_unknown_fields() {
        let _serial = DOCUMENT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let temp = temporary_root();
        let directory = temp.path().join("7");
        seed(&directory);
        let profile = read_profile(&directory).unwrap();
        assert_eq!(profile.value.name, "Default");

        let at = profile.at;
        let next = ProfileDocument {
            name: "Hand".to_owned(),
            hidden: true,
            locked: false,
        };
        let written = write_profile(&directory, &at, &next).unwrap();
        assert_eq!(written, sha256_hex(&render_profile(&next)));
        assert_eq!(read_profile(&directory).unwrap().value, next);
        assert_eq!(
            write_profile(&directory, &at, &ProfileDocument::default()),
            Err(ProfileFileError::Stale)
        );

        fs::write(directory.join(PROFILE_FILE), b"name = \"A\"\nmystery = 1\n").unwrap();
        assert_eq!(
            read_profile(&directory).unwrap_err(),
            ProfileFileError::InvalidProfileFile {
                path: directory.join(PROFILE_FILE)
            }
        );

        fs::write(directory.join(MODLIST_FILE), b"rows = [\n").unwrap();
        assert_eq!(
            read_modlist(&directory).unwrap_err(),
            ProfileFileError::InvalidProfileFile {
                path: directory.join(MODLIST_FILE)
            }
        );
    }

    #[test]
    fn a_hand_written_modlist_is_the_documented_shape() {
        let temp = temporary_root();
        let directory = temp.path().join("3");
        seed(&directory);
        let hand = "[[rows]]\nkind = \"mod\"\nmember_id = 12\nmod_id = 3\n\
                    name = \"Textures\"\nenabled = true\nnotes = \"\"\nurl = \"\"\n";
        fs::write(directory.join(MODLIST_FILE), hand).unwrap();
        let document = read_modlist(&directory).unwrap().value;
        assert_eq!(document.rows.len(), 1);
        assert!(matches!(
            &document.rows[0],
            Row::Mod {
                member_id: 12,
                mod_id: 3,
                enabled: true,
                ..
            }
        ));
    }

    /// The frozen witness: a refused or unconfirmed replacement never destroys
    /// the document that was published before the write.
    #[test]
    fn failed_replacement_preserves_profile_document() {
        let _serial = DOCUMENT_TEST_LOCK
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let temp = temporary_root();
        let directory = temp.path().join("5");
        seed(&directory);
        let before = read_checked(&directory.join(PROFILE_FILE)).unwrap();
        let at = sha256_hex(&before);
        let next = ProfileDocument {
            name: "Next".to_owned(),
            hidden: false,
            locked: false,
        };

        // Pre-publication refusal: the directory denies the temporary sibling a
        // name, so the checked write fails before anything is exchanged.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o500)).unwrap();
            let profile_refusal = write_profile(&directory, &at, &next);
            let modlist_at = sha256_hex(&read_checked(&directory.join(MODLIST_FILE)).unwrap());
            let modlist_refusal =
                write_modlist(&directory, &modlist_at, &ModlistDocument::default());
            fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
            assert!(profile_refusal.is_err(), "a denied parent must refuse");
            assert!(modlist_refusal.is_err(), "a denied parent must refuse");
            assert_eq!(read_checked(&directory.join(PROFILE_FILE)).unwrap(), before);
            assert_eq!(
                read_checked(&directory.join(MODLIST_FILE)).unwrap(),
                render_modlist(&ModlistDocument::default())
            );
        }

        // A successful write leaves no temporary sibling behind.
        let leftovers: Vec<String> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp") || name.ends_with(".old"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary siblings remain: {leftovers:?}"
        );

        // Post-publication uncertainty: the bytes are published, the reread is
        // forced to disagree, and the previous document is reported at the
        // retained spelling.
        FORCE_UNCERTAIN_READBACK.store(true, std::sync::atomic::Ordering::SeqCst);
        let error = write_profile(&directory, &at, &next).unwrap_err();
        FORCE_UNCERTAIN_READBACK.store(false, std::sync::atomic::Ordering::SeqCst);
        let ProfileFileError::Uncertain {
            path,
            retained_output,
        } = error
        else {
            panic!("the uncertain outcome must name the retained document");
        };
        assert_eq!(path, directory.join(PROFILE_FILE));
        assert_eq!(
            read_checked(&directory.join(PROFILE_FILE)).unwrap(),
            render_profile(&next)
        );
        assert_eq!(read_checked(&retained_output).unwrap(), before);

        // A later write still works, so a retained pre-image does not wedge the
        // document. The earlier uncertain pre-image deliberately remains.
        let current = sha256_hex(&read_checked(&directory.join(PROFILE_FILE)).unwrap());
        write_profile(&directory, &current, &ProfileDocument::default()).unwrap();
    }
}
