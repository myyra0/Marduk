//! Read-only Steam library and manifest observation.
//!
//! Discovery reports what Steam's own metadata names. It never writes, never
//! launches a game, and never guesses a directory: the workspace binds each
//! reported root before it can become a registered installation.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The largest VDF or ACF document accepted from disk.
const MAX_INPUT: u64 = 1024 * 1024;
/// Maximum object nesting accepted from disk.
const MAX_DEPTH: usize = 8;

/// One reported installation candidate. The root is the game directory;
/// `steamapps` is the library that owns its manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamInstall {
    pub root: PathBuf,
    pub steamapps: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SteamIssueKind {
    /// The named file exists but could not be read.
    Unreadable,
    /// The file was read but is not valid metadata for the requested app.
    InvalidMetadata,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamIssue {
    pub path: PathBuf,
    pub kind: SteamIssueKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamScan {
    pub installs: Vec<SteamInstall>,
    pub issues: Vec<SteamIssue>,
}

/// Verified settings directories for one Proton prefix or Windows profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsPaths {
    pub plugins: PathBuf,
    pub ini: PathBuf,
}

/// Observe the current user's Steam client roots. Nothing is created.
#[cfg(target_os = "linux")]
pub fn client_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        let data_home = PathBuf::from(data_home);
        if data_home.is_absolute() {
            roots.push(data_home.join("Steam"));
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && home.is_absolute()
    {
        for relative in [
            ".local/share/Steam",
            ".steam/steam",
            ".steam/root",
            ".steam/debian-installation",
        ] {
            roots.push(home.join(relative));
        }
        for relative in [
            ".var/app/com.valvesoftware.Steam/.local/share/Steam",
            ".var/app/com.valvesoftware.Steam/data/Steam",
        ] {
            let path = home.join(relative);
            if fs::metadata(&path).is_ok() {
                roots.push(path);
            }
        }
    }
    deduplicate(roots)
}

/// Observe the current user's Steam client root from the registry.
#[cfg(windows)]
pub fn client_roots() -> Vec<PathBuf> {
    registry_steam_path().into_iter().collect()
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn client_roots() -> Vec<PathBuf> {
    Vec::new()
}

/// Scan explicit Steam client roots. Synthetic callers use this directly.
pub fn scan_libraries(client_roots: &[PathBuf], app_id: u32) -> SteamScan {
    let mut scan = SteamScan::default();
    let mut seen = Vec::new();
    let mut clients = Vec::new();

    // Every client root is visited before any manifest library, in root order.
    // An identical `steamapps` path is visited once; distinct spellings of one
    // directory are not collapsed here.
    for client_root in client_roots {
        push_unique(
            &mut clients,
            &mut seen,
            absolute(client_root).join("steamapps"),
        );
    }
    let mut libraries = clients.clone();

    for steamapps in clients {
        let vdf = steamapps.join("libraryfolders.vdf");
        match file_state(&vdf) {
            FileState::Absent => {}
            FileState::Unreadable => scan.issues.push(SteamIssue {
                path: vdf,
                kind: SteamIssueKind::Unreadable,
            }),
            FileState::Present => match read_vdf(&vdf) {
                Ok(document) => {
                    for library in library_paths(&document) {
                        if !library.is_absolute() {
                            scan.issues.push(SteamIssue {
                                path: vdf.clone(),
                                kind: SteamIssueKind::InvalidMetadata,
                            });
                            continue;
                        }
                        push_unique(&mut libraries, &mut seen, library.join("steamapps"));
                    }
                }
                Err(kind) => scan.issues.push(SteamIssue { path: vdf, kind }),
            },
        }
    }

    for steamapps in libraries {
        let manifest = steamapps.join(format!("appmanifest_{app_id}.acf"));
        match file_state(&manifest) {
            FileState::Absent => continue,
            FileState::Unreadable => {
                scan.issues.push(SteamIssue {
                    path: manifest,
                    kind: SteamIssueKind::Unreadable,
                });
                continue;
            }
            FileState::Present => {}
        }
        match read_manifest(&manifest, app_id) {
            Ok(installdir) => scan.installs.push(SteamInstall {
                root: steamapps.join("common").join(installdir),
                steamapps,
            }),
            Err(kind) => scan.issues.push(SteamIssue {
                path: manifest,
                kind,
            }),
        }
    }

    scan
}

/// Resolve the two settings directories for a matching Steam registration.
///
/// Both directories must reopen as real directories. Nothing is created and a
/// missing directory is reported as unavailable, never substituted.
pub fn settings_paths(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
) -> Option<SettingsPaths> {
    if !ordinary_component(settings_directory) {
        return None;
    }
    let (plugins, ini) = platform_settings(steamapps, app_id, settings_directory)?;
    if crate::effects::directory_identity(&plugins).is_ok()
        && crate::effects::directory_identity(&ini).is_ok()
    {
        Some(SettingsPaths { plugins, ini })
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn platform_settings(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
) -> Option<(PathBuf, PathBuf)> {
    let user = steamapps
        .join("compatdata")
        .join(app_id.to_string())
        .join("pfx/drive_c/users/steamuser");
    let plugins = user.join("AppData/Local").join(settings_directory);
    let ini = user.join("Documents/My Games").join(settings_directory);
    Some((plugins, ini))
}

#[cfg(windows)]
fn platform_settings(
    _steamapps: &Path,
    _app_id: u32,
    settings_directory: &str,
) -> Option<(PathBuf, PathBuf)> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_LocalAppData};

    let local = known_folder(&FOLDERID_LocalAppData)?;
    let documents = known_folder(&FOLDERID_Documents)?;
    Some((
        local.join(settings_directory),
        documents.join("My Games").join(settings_directory),
    ))
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform_settings(
    _steamapps: &Path,
    _app_id: u32,
    _settings_directory: &str,
) -> Option<(PathBuf, PathBuf)> {
    None
}

#[cfg(windows)]
fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    let mut raw = std::ptr::null_mut();
    let result =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut raw) };
    if result < 0 || raw.is_null() {
        return None;
    }
    let mut len = 0usize;
    while unsafe { *raw.add(len) } != 0 {
        len += 1;
    }
    let path = String::from_utf16(unsafe { std::slice::from_raw_parts(raw, len) })
        .ok()
        .map(PathBuf::from);
    unsafe { CoTaskMemFree(raw.cast()) };
    path
}

#[cfg(windows)]
fn registry_steam_path() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

    let subkey: Vec<u16> = "Software\\Valve\\Steam".encode_utf16().chain([0]).collect();
    let value: Vec<u16> = "SteamPath".encode_utf16().chain([0]).collect();
    let mut size = 0u32;
    let probe = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut size,
        )
    };
    if probe != 0 || size == 0 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize + 1) / 2 + 1];
    let mut bytes = (buffer.len() * 2) as u32;
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if read != 0 {
        return None;
    }
    let len = buffer.iter().position(|unit| *unit == 0)?;
    String::from_utf16(&buffer[..len]).ok().map(PathBuf::from)
}

fn read_manifest(path: &Path, app_id: u32) -> Result<String, SteamIssueKind> {
    let document = read_vdf(path)?;
    let Some(section) = object_field(&document, "AppState") else {
        return Err(SteamIssueKind::InvalidMetadata);
    };
    let Some(appid) = string_field(section, "appid") else {
        return Err(SteamIssueKind::InvalidMetadata);
    };
    if appid != app_id.to_string() {
        return Err(SteamIssueKind::InvalidMetadata);
    }
    let Some(installdir) = string_field(section, "installdir") else {
        return Err(SteamIssueKind::InvalidMetadata);
    };
    if !ordinary_component(installdir) {
        return Err(SteamIssueKind::InvalidMetadata);
    }
    Ok(installdir.to_owned())
}

fn library_paths(document: &VdfValue) -> Vec<PathBuf> {
    let Some(entries) = object_field(document, "libraryfolders") else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|(key, _)| !key.is_empty() && key.bytes().all(|byte| byte.is_ascii_digit()))
        .filter_map(|(_, value)| match value {
            VdfValue::String(path) => Some(PathBuf::from(path)),
            VdfValue::Object(fields) => {
                fields
                    .iter()
                    .find(|(key, _)| key == "path")
                    .and_then(|(_, value)| match value {
                        VdfValue::String(path) => Some(PathBuf::from(path)),
                        VdfValue::Object(_) => None,
                    })
            }
        })
        .collect()
}

fn object_field<'a>(value: &'a VdfValue, name: &str) -> Option<&'a Vec<(String, VdfValue)>> {
    match value {
        VdfValue::Object(fields) => fields.iter().find_map(|(key, value)| {
            if key == name {
                match value {
                    VdfValue::Object(fields) => Some(fields),
                    VdfValue::String(_) => None,
                }
            } else {
                None
            }
        }),
        VdfValue::String(_) => None,
    }
}

fn string_field<'a>(fields: &'a [(String, VdfValue)], name: &str) -> Option<&'a str> {
    fields.iter().find_map(|(key, value)| {
        if key == name {
            match value {
                VdfValue::String(text) => Some(text.as_str()),
                VdfValue::Object(_) => None,
            }
        } else {
            None
        }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum VdfValue {
    String(String),
    Object(Vec<(String, VdfValue)>),
}

enum FileState {
    Absent,
    Unreadable,
    Present,
}

fn file_state(path: &Path) -> FileState {
    match fs::symlink_metadata(path) {
        Ok(_) => FileState::Present,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => FileState::Absent,
        Err(_) => FileState::Unreadable,
    }
}

fn read_vdf(path: &Path) -> Result<VdfValue, SteamIssueKind> {
    let file = fs::File::open(path).map_err(|_| SteamIssueKind::Unreadable)?;
    let mut bytes = Vec::new();
    file.take(MAX_INPUT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SteamIssueKind::Unreadable)?;
    if bytes.len() as u64 > MAX_INPUT {
        return Err(SteamIssueKind::InvalidMetadata);
    }
    let text = String::from_utf8(bytes).map_err(|_| SteamIssueKind::InvalidMetadata)?;
    parse(&text).map_err(|_| SteamIssueKind::InvalidMetadata)
}

fn parse(text: &str) -> Result<VdfValue, ()> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        position: 0,
    };
    let value = parser.document()?;
    parser.skip();
    if parser.position != parser.chars.len() {
        return Err(());
    }
    Ok(value)
}

struct Parser {
    chars: Vec<char>,
    position: usize,
}

impl Parser {
    /// A Valve document is one or more top-level key/value pairs, not a braced
    /// object itself.
    fn document(&mut self) -> Result<VdfValue, ()> {
        let mut fields = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                None => return Ok(VdfValue::Object(fields)),
                Some('"') => {
                    let key = self.string()?;
                    let value = self.value(0)?;
                    fields.push((key, value));
                }
                _ => return Err(()),
            }
        }
    }
    fn skip(&mut self) {
        loop {
            while self.peek().is_some_and(char::is_whitespace) {
                self.position += 1;
            }
            if self.peek() == Some('/') && self.peek_at(1) == Some('/') {
                while self.peek().is_some_and(|unit| unit != '\n') {
                    self.position += 1;
                }
            } else {
                return;
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.peek_at(0)
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.position + offset).copied()
    }

    fn value(&mut self, depth: usize) -> Result<VdfValue, ()> {
        self.skip();
        match self.peek() {
            Some('{') => self.object(depth),
            Some('"') => self.string().map(VdfValue::String),
            _ => Err(()),
        }
    }

    fn object(&mut self, depth: usize) -> Result<VdfValue, ()> {
        if depth >= MAX_DEPTH || self.peek() != Some('{') {
            return Err(());
        }
        self.position += 1;
        let mut fields = Vec::new();
        loop {
            self.skip();
            match self.peek() {
                Some('}') => {
                    self.position += 1;
                    return Ok(VdfValue::Object(fields));
                }
                Some('"') => {
                    let key = self.string()?;
                    let value = self.value(depth + 1)?;
                    fields.push((key, value));
                }
                _ => return Err(()),
            }
        }
    }

    fn string(&mut self) -> Result<String, ()> {
        if self.peek() != Some('"') {
            return Err(());
        }
        self.position += 1;
        let mut text = String::new();
        loop {
            match self.peek() {
                Some('"') => {
                    self.position += 1;
                    return Ok(text);
                }
                Some('\\') => {
                    self.position += 1;
                    let escaped = self.peek().ok_or(())?;
                    self.position += 1;
                    text.push(match escaped {
                        '\\' => '\\',
                        '"' => '"',
                        other => other,
                    });
                }
                Some(unit) => {
                    self.position += 1;
                    text.push(unit);
                }
                None => return Err(()),
            }
        }
    }
}

fn ordinary_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && !name.contains(':')
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn push_unique(paths: &mut Vec<PathBuf>, seen: &mut Vec<PathBuf>, path: PathBuf) {
    if !seen.iter().any(|entry| entry == &path) {
        seen.push(path.clone());
        paths.push(path);
    }
}

#[cfg(target_os = "linux")]
fn deduplicate(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut output = Vec::new();
    let mut seen = Vec::new();
    for path in paths {
        push_unique(&mut output, &mut seen, path);
    }
    output
}
