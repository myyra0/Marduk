//! Read-only Steam library and manifest observation.
//!
//! Discovery reports what Steam's own metadata names. It never writes, never
//! launches a game, and never guesses a directory: the workspace binds each
//! reported root before it can become a registered installation.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(target_os = "linux")]
mod appinfo;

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
    pub app_id: u32,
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

#[cfg(target_os = "linux")]
pub fn proton_user_data(route: &ProtonRoute, relative: &str) -> PathBuf {
    route
        .compatdata
        .join("pfx/drive_c/users/steamuser/AppData/Local")
        .join(relative)
}

#[cfg(target_os = "linux")]
pub fn wine_path(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.contains('\\') {
        return None;
    }
    Some(format!("Z:{}", path.replace('/', "\\")))
}

#[cfg(target_os = "linux")]
pub fn native_user_data(relative: &str) -> Option<PathBuf> {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            let home = PathBuf::from(std::env::var_os("HOME")?);
            home.is_absolute().then(|| home.join(".local/share"))
        })?;
    Some(base.join(relative))
}

#[cfg(windows)]
pub fn native_user_data(relative: &str) -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    base.is_absolute().then(|| base.join(relative))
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
                app_id,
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
/// Both directories must reopen as real directories, checking `<game>` then
/// `<game> GOG`. Nothing is created and a missing directory is reported as
/// unavailable, never substituted.
pub fn settings_paths(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
) -> Option<SettingsPaths> {
    if !ordinary_component(settings_directory) {
        return None;
    }
    let plugins = resolve_verified_settings_dir(steamapps, app_id, settings_directory, |(p, _)| p)?;
    let ini = resolve_verified_settings_dir(steamapps, app_id, settings_directory, |(_, i)| i)?;
    Some(SettingsPaths { plugins, ini })
}

/// Resolve only the live INI settings directory for a matching Steam
/// registration, checking `<game>` then `<game> GOG`.
pub fn ini_settings_path(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
) -> Option<PathBuf> {
    if !ordinary_component(settings_directory) {
        return None;
    }
    resolve_verified_settings_dir(steamapps, app_id, settings_directory, |(_, i)| i)
}

/// Resolve only the live plugin settings directory for a matching Steam
/// registration. The read-only plugin view does not need the INI side, so a
/// missing INI directory must not hide an existing plugin directory. Nothing is
/// created; absence is reported, never substituted.
pub fn plugin_settings_path(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
) -> Option<PathBuf> {
    if !ordinary_component(settings_directory) {
        return None;
    }
    if let Some(verified) =
        resolve_verified_settings_dir(steamapps, app_id, settings_directory, |(p, _)| p)
    {
        return Some(verified);
    }
    let (plugins, _) = platform_settings(steamapps, app_id, settings_directory)?;
    Some(plugins)
}

fn resolve_verified_settings_dir(
    steamapps: &Path,
    app_id: u32,
    settings_directory: &str,
    pick: fn((PathBuf, PathBuf)) -> PathBuf,
) -> Option<PathBuf> {
    let primary = pick(platform_settings(steamapps, app_id, settings_directory)?);
    if crate::effects::directory_identity(&primary).is_ok() {
        return Some(primary);
    }
    let gog_name = format!("{settings_directory} GOG");
    let gog = pick(platform_settings(steamapps, app_id, &gog_name)?);
    if crate::effects::directory_identity(&gog).is_ok() {
        return Some(gog);
    }
    None
}

/// The Documents roots a host offers for one reviewed installation.
///
/// Returns `(native, prefix)`. On Linux a Windows target reads the game's
/// Proton prefix Documents and has no host native root; without a recorded
/// `steamapps` library it names no root at all, because the host's own
/// Documents folder is not the Windows user's. A native Linux target resolves
/// the host's Documents folder and no prefix. Nothing is created, and a root
/// the host cannot name stays `None`.
pub fn save_document_roots(
    steamapps: Option<&Path>,
    app_id: u32,
    windows_target: bool,
) -> (Option<PathBuf>, Option<PathBuf>) {
    platform_documents(steamapps, app_id, windows_target)
}

#[cfg(target_os = "linux")]
fn platform_documents(
    steamapps: Option<&Path>,
    app_id: u32,
    windows_target: bool,
) -> (Option<PathBuf>, Option<PathBuf>) {
    if windows_target {
        let Some(steamapps) = steamapps else {
            // The host's Documents folder belongs to the Linux user, not the
            // Windows user the executable runs as.
            return (None, None);
        };
        let user = steamapps
            .join("compatdata")
            .join(app_id.to_string())
            .join("pfx/drive_c/users/steamuser");
        return (None, Some(user.join("Documents")));
    }
    (
        host_documents(std::env::var_os("HOME").map(PathBuf::from)),
        None,
    )
}

/// The Documents root named by one host home directory. A relative home names
/// nothing.
#[cfg(target_os = "linux")]
fn host_documents(home: Option<PathBuf>) -> Option<PathBuf> {
    home.filter(|home| home.is_absolute())
        .map(|home| home.join("Documents"))
}

#[cfg(windows)]
fn platform_documents(
    _steamapps: Option<&Path>,
    _app_id: u32,
    _windows_target: bool,
) -> (Option<PathBuf>, Option<PathBuf>) {
    use windows_sys::Win32::UI::Shell::FOLDERID_Documents;

    (known_folder(&FOLDERID_Documents), None)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform_documents(
    _steamapps: Option<&Path>,
    _app_id: u32,
    _windows_target: bool,
) -> (Option<PathBuf>, Option<PathBuf>) {
    (None, None)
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
        VdfValue::Object(fields) => object_field_in(fields, name),
        VdfValue::String(_) => None,
    }
}

fn object_field_in<'a>(
    fields: &'a [(String, VdfValue)],
    name: &str,
) -> Option<&'a Vec<(String, VdfValue)>> {
    fields.iter().find_map(|(key, value)| {
        if key == name {
            match value {
                VdfValue::Object(fields) => Some(fields),
                VdfValue::String(_) => None,
            }
        } else {
            None
        }
    })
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

/// The Steam Linux Runtime entry point and the nested sandbox it starts.
pub const RUNTIME_ENTRY_POINT: &str = "_v2-entry-point";
pub const RUNTIME_SANDBOX: &str = "pressure-vessel/libexec/steam-runtime-tools-0/srt-bwrap";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtonToolSource {
    Custom,
    Valve { app_id: u32 },
}

/// A fully resolved Steam Play tool and its runtime.
///
/// Every path is an observed prerequisite, not a guess. The route is recorded
/// at Preview and re-verified from this record at Apply; a changed Steam
/// mapping is not consulted again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtonRoute {
    pub app_id: u32,
    pub tool_name: String,
    pub tool_source: ProtonToolSource,
    pub client_root: PathBuf,
    pub steamapps: PathBuf,
    pub compatdata: PathBuf,
    pub game_root: PathBuf,
    pub tool_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub library_paths: Vec<PathBuf>,
    pub tool_paths: Vec<PathBuf>,
}

impl ProtonRoute {
    pub fn entry_point(&self) -> PathBuf {
        self.runtime_dir.join(RUNTIME_ENTRY_POINT)
    }

    pub fn sandbox(&self) -> PathBuf {
        self.runtime_dir.join(RUNTIME_SANDBOX)
    }

    pub fn proton(&self) -> PathBuf {
        self.tool_dir.join("proton")
    }

    /// Encode this route for the durable launch record.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = match self.tool_source {
            ProtonToolSource::Custom => b"MRPR1".to_vec(),
            ProtonToolSource::Valve { .. } => b"MRPR2".to_vec(),
        };
        out.extend_from_slice(&self.app_id.to_le_bytes());
        encode_string(&mut out, &self.tool_name);
        for path in [
            &self.client_root,
            &self.steamapps,
            &self.compatdata,
            &self.game_root,
            &self.tool_dir,
            &self.runtime_dir,
        ] {
            encode_string(&mut out, &path.to_string_lossy());
        }
        encode_paths(&mut out, &self.library_paths);
        encode_paths(&mut out, &self.tool_paths);
        if let ProtonToolSource::Valve { app_id } = self.tool_source {
            out.extend_from_slice(&app_id.to_le_bytes());
        }
        out
    }

    /// Decode a recorded route. An unreadable record is a typed refusal at the
    /// caller, never a reason to re-discover a different tool.
    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let mut cursor = ByteCursor { bytes };
        let valve = match cursor.take(5)? {
            b"MRPR1" => false,
            b"MRPR2" => true,
            _ => return None,
        };
        let app_id = u32::from_le_bytes(cursor.take(4)?.try_into().ok()?);
        let tool_name = cursor.string()?;
        let client_root = PathBuf::from(cursor.string()?);
        let steamapps = PathBuf::from(cursor.string()?);
        let compatdata = PathBuf::from(cursor.string()?);
        let game_root = PathBuf::from(cursor.string()?);
        let tool_dir = PathBuf::from(cursor.string()?);
        let runtime_dir = PathBuf::from(cursor.string()?);
        let library_paths = cursor.paths()?;
        let tool_paths = cursor.paths()?;
        let tool_source = if valve {
            let tool_app_id = u32::from_le_bytes(cursor.take(4)?.try_into().ok()?);
            if tool_app_id == 0 {
                return None;
            }
            ProtonToolSource::Valve {
                app_id: tool_app_id,
            }
        } else {
            ProtonToolSource::Custom
        };
        if !cursor.bytes.is_empty() {
            return None;
        }
        Some(Self {
            app_id,
            tool_name,
            tool_source,
            client_root,
            steamapps,
            compatdata,
            game_root,
            tool_dir,
            runtime_dir,
            library_paths,
            tool_paths,
        })
    }
}

fn encode_string(out: &mut Vec<u8>, value: &str) {
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(value.as_bytes());
}

fn encode_paths(out: &mut Vec<u8>, paths: &[PathBuf]) {
    out.extend_from_slice(&(paths.len() as u32).to_le_bytes());
    for path in paths {
        encode_string(out, &path.to_string_lossy());
    }
}

struct ByteCursor<'a> {
    bytes: &'a [u8],
}

impl<'a> ByteCursor<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        if self.bytes.len() < len {
            return None;
        }
        let (taken, rest) = self.bytes.split_at(len);
        self.bytes = rest;
        Some(taken)
    }

    fn string(&mut self) -> Option<String> {
        let len = u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize;
        String::from_utf8(self.take(len)?.to_vec()).ok()
    }

    fn paths(&mut self) -> Option<Vec<PathBuf>> {
        let count = u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize;
        let mut paths = Vec::new();
        for _ in 0..count {
            paths.push(PathBuf::from(self.string()?));
        }
        Some(paths)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtonError {
    /// The compatibility prefix has not been created.
    PrefixUnavailable,
    /// No Steam client root owns this library.
    ClientUnavailable,
    /// More than one distinct Steam client root claims this library.
    ClientAmbiguous,
    /// The live client evidence (pid, comm and pipe) is absent or stale.
    ClientNotRunning,
    /// The Steam configuration names no compatibility tool for this app.
    MappingUnavailable,
    /// `config_info` exists but names no usable custom tool.
    ConfigInfoUnusable,
    /// The named custom tool could not be found.
    ToolUnavailable,
    ToolAmbiguous,
    ToolCatalogUnusable,
    /// The tool directory does not declare the mapped compat-tool name.
    ToolNotDeclared,
    /// The required Steam Linux Runtime is missing or incomplete.
    RuntimeUnavailable,
    /// The tool manifest does not declare a usable runtime app id.
    InvalidToolManifest,
}

impl ProtonError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::PrefixUnavailable => "the Steam compatibility prefix is missing",
            Self::ClientUnavailable => "no Steam client root owns this library",
            Self::ClientAmbiguous => "more than one Steam client root owns this library",
            Self::ClientNotRunning => "the Steam client is not running",
            Self::MappingUnavailable => "Steam names no compatibility tool for this app",
            Self::ConfigInfoUnusable => "the recorded compatibility tool path is unusable",
            Self::ToolUnavailable => "the named compatibility tool is missing",
            Self::ToolAmbiguous => "Steam names a custom and a Valve candidate for one alias",
            Self::ToolCatalogUnusable => "the Steam appinfo cache is unreadable or malformed",
            Self::ToolNotDeclared => "the compatibility tool does not declare the mapped name",
            Self::RuntimeUnavailable => "the required Steam Linux Runtime is missing",
            Self::InvalidToolManifest => "the compatibility tool manifest is invalid",
        }
    }
}

/// Explicit inputs for Steam discovery. Production reads the current user's
/// home and process table; the proof lane substitutes disposable evidence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SteamProbe {
    pub home: PathBuf,
    pub proc_root: PathBuf,
    pub extra_tool_paths: Vec<PathBuf>,
}

impl SteamProbe {
    pub fn current() -> Option<Self> {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())?;
        Some(Self {
            home,
            proc_root: PathBuf::from("/proc"),
            extra_tool_paths: std::env::var_os("STEAM_EXTRA_COMPAT_TOOLS_PATHS")
                .map(|value| std::env::split_paths(&value).collect())
                .unwrap_or_default(),
        })
    }
}

/// Resolve one custom Steam Play tool and runtime for a registered library.
///
/// The order is fixed: prefix, owning client, configured mapping, custom tool,
/// runtime, live client evidence. A missing observation is a typed refusal;
/// another tool or a plain launch is never substituted.
#[cfg(target_os = "linux")]
pub fn discover_proton_route(
    client_roots: &[PathBuf],
    install: &SteamInstall,
    app_id: u32,
    probe: &SteamProbe,
) -> Result<ProtonRoute, ProtonError> {
    if !install.root.is_dir() {
        return Err(ProtonError::ToolUnavailable);
    }
    let compatdata = install
        .steamapps
        .join("compatdata")
        .join(app_id.to_string());
    if !compatdata.join("pfx").is_dir() {
        return Err(ProtonError::PrefixUnavailable);
    }
    let client_root = owning_client_root(client_roots, &install.steamapps)?;
    let tool_name = mapped_tool_name(&client_root, app_id)?;
    let libraries = library_roots(&client_root);
    let custom = match config_info_tool(&compatdata, &tool_name) {
        Ok(Some(tool)) => Ok(Some(tool)),
        Ok(None) => custom_tool(
            &tool_name,
            &client_root,
            &libraries,
            &probe.extra_tool_paths,
        )
        .map(Some),
        Err(error) => Err(error),
    };
    let valve = valve_tool_dir(&client_root, &libraries, &tool_name);
    let (tool_source, tool_dir) = match (custom, valve) {
        // A usable custom candidate and a usable Valve tool are both named by
        // Steam: the recorded route never guesses between them.
        (Ok(Some(_)), Ok(Some(_))) => return Err(ProtonError::ToolAmbiguous),
        // A malformed or unreadable appinfo alone never breaks a custom route.
        (Ok(Some(custom_dir)), _) => (ProtonToolSource::Custom, custom_dir),
        (_, Ok(Some((tool_app_id, valve_dir)))) => (
            ProtonToolSource::Valve {
                app_id: tool_app_id,
            },
            valve_dir,
        ),
        // A malformed appinfo is the more fundamental refusal: no Valve
        // candidate could be considered at all, whatever `config_info` names.
        (_, Err(ProtonError::ToolCatalogUnusable)) => {
            return Err(ProtonError::ToolCatalogUnusable);
        }
        (Err(ProtonError::ConfigInfoUnusable), _) => {
            return Err(ProtonError::ConfigInfoUnusable);
        }
        (Err(error), _) => return Err(error),
        (_, Err(error)) => return Err(error),
        (Ok(None), Ok(None)) => return Err(ProtonError::ToolUnavailable),
    };
    let runtime_dir = runtime_dir(&client_root, &tool_dir, &libraries)?;
    // Proton validates the basename of every library path as `steamapps` and
    // launch-options searches `<path>/common`, so the environment lists the
    // existing `steamapps` directories, not the library roots.
    let mut library_paths = Vec::new();
    for root in &libraries {
        push_existing(&mut library_paths, &absolute(&root.join("steamapps")));
    }
    push_existing(&mut library_paths, &absolute(&install.steamapps));
    // The environment lists the directories that hold compatibility tools.
    let mut tool_paths = Vec::new();
    for root in &libraries {
        push_existing(&mut tool_paths, &root.join("compatibilitytools.d"));
    }
    for extra in &probe.extra_tool_paths {
        push_existing(&mut tool_paths, extra);
    }
    if let Some(parent) = tool_dir.parent() {
        push_existing(&mut tool_paths, parent);
    }
    let route = ProtonRoute {
        app_id,
        tool_name,
        tool_source,
        client_root,
        steamapps: install.steamapps.clone(),
        compatdata,
        game_root: install.root.clone(),
        tool_dir,
        runtime_dir,
        library_paths,
        tool_paths,
    };
    client_running(&route, probe)?;
    Ok(route)
}

/// Re-verify every recorded prerequisite without consulting the current Steam
/// mapping. A moved or removed artifact is a refusal, not a fallback.
#[cfg(target_os = "linux")]
pub fn verify_proton_route(route: &ProtonRoute, probe: &SteamProbe) -> Result<(), ProtonError> {
    if !route.compatdata.join("pfx").is_dir() || !route.game_root.is_dir() {
        return Err(ProtonError::PrefixUnavailable);
    }
    match route.tool_source {
        ProtonToolSource::Custom => {
            if !is_tool_dir(&route.tool_dir) || !declares_tool(&route.tool_dir, &route.tool_name) {
                return Err(ProtonError::ToolNotDeclared);
            }
        }
        ProtonToolSource::Valve { app_id } => {
            // The recorded Valve tool is re-resolved from the live alias: a
            // changed declaration, manifest or directory is a refusal, never a
            // new location to adopt.
            let libraries = library_roots(&route.client_root);
            match valve_tool_dir(&route.client_root, &libraries, &route.tool_name) {
                Ok(Some((tool_app_id, tool_dir)))
                    if tool_app_id == app_id && tool_dir == route.tool_dir => {}
                Ok(_) => return Err(ProtonError::ToolUnavailable),
                Err(error) => return Err(error),
            }
            // The runtime named by the current tool manifest must still be the
            // recorded one; a replacement runtime is never adopted.
            let current = runtime_dir(&route.client_root, &route.tool_dir, &libraries)
                .map_err(|_| ProtonError::RuntimeUnavailable)?;
            match (current.canonicalize(), route.runtime_dir.canonicalize()) {
                (Ok(current), Ok(recorded)) if current == recorded => {}
                _ => return Err(ProtonError::RuntimeUnavailable),
            }
        }
    }
    if !is_executable(&route.entry_point()) || !is_executable(&route.sandbox()) {
        return Err(ProtonError::RuntimeUnavailable);
    }
    client_running(route, probe)
}

#[cfg(target_os = "linux")]
fn owning_client_root(client_roots: &[PathBuf], steamapps: &Path) -> Result<PathBuf, ProtonError> {
    let mut owning: Vec<PathBuf> = Vec::new();
    for root in client_roots {
        let root = absolute(root);
        if !owns_library(&root, steamapps) {
            continue;
        }
        let identity = fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if !owning
            .iter()
            .any(|known| fs::canonicalize(known).unwrap_or_else(|_| known.clone()) == identity)
        {
            owning.push(root);
        }
    }
    match owning.len() {
        0 => Err(ProtonError::ClientUnavailable),
        1 => Ok(owning.remove(0)),
        _ => Err(ProtonError::ClientAmbiguous),
    }
}

#[cfg(target_os = "linux")]
fn owns_library(client_root: &Path, steamapps: &Path) -> bool {
    if client_root.join("steamapps") == steamapps {
        return true;
    }
    let vdf = client_root.join("steamapps/libraryfolders.vdf");
    match read_vdf(&vdf) {
        Ok(document) => library_paths(&document)
            .into_iter()
            .any(|library| library.join("steamapps") == steamapps),
        Err(_) => false,
    }
}

/// Every Steam library root under one client, including the client's own.
#[cfg(target_os = "linux")]
fn library_roots(client_root: &Path) -> Vec<PathBuf> {
    let mut roots = vec![client_root.to_path_buf()];
    let vdf = client_root.join("steamapps/libraryfolders.vdf");
    if let Ok(document) = read_vdf(&vdf) {
        for library in library_paths(&document) {
            if library.is_absolute() {
                push_unique_path(&mut roots, &library);
            }
        }
    }
    roots
}

#[cfg(target_os = "linux")]
fn mapped_tool_name(client_root: &Path, app_id: u32) -> Result<String, ProtonError> {
    let document = read_vdf(&client_root.join("config/config.vdf"))
        .map_err(|_| ProtonError::MappingUnavailable)?;
    let steam = object_field(&document, "InstallConfigStore")
        .and_then(|software| object_field_in(software, "Software"))
        .and_then(|valve| object_field_in(valve, "Valve"))
        .and_then(|steam| object_field_in(steam, "Steam"))
        .ok_or(ProtonError::MappingUnavailable)?;
    let app = app_id.to_string();
    let per_app = object_field_in(steam, "apps")
        .and_then(|apps| object_field_in(apps, &app))
        .and_then(|entry| object_field_in(entry, "CompatToolMapping"))
        .and_then(|mapping| mapping_name(mapping, "0"))
        .or_else(|| {
            object_field_in(steam, "CompatToolMapping")
                .and_then(|mapping| object_field_in(mapping, &app))
                .and_then(|entry| object_field_in(entry, "CompatToolMapping"))
                .and_then(|mapping| mapping_name(mapping, "0"))
        });
    let name = per_app
        .or_else(|| {
            object_field_in(steam, "CompatToolMapping")
                .and_then(|mapping| mapping_name(mapping, "0"))
        })
        .ok_or(ProtonError::MappingUnavailable)?;
    if name.is_empty() {
        return Err(ProtonError::MappingUnavailable);
    }
    Ok(name)
}

#[cfg(target_os = "linux")]
fn mapping_name(fields: &[(String, VdfValue)], key: &str) -> Option<String> {
    let entry = object_field_in(fields, key)?;
    string_field(entry, "name").map(str::to_owned)
}

#[cfg(target_os = "linux")]
fn config_info_tool(compatdata: &Path, tool_name: &str) -> Result<Option<PathBuf>, ProtonError> {
    let path = compatdata.join("config_info");
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(ProtonError::ConfigInfoUnusable),
    };
    if !metadata.is_file() || metadata.len() > MAX_INPUT {
        return Err(ProtonError::ConfigInfoUnusable);
    }
    let text = fs::read_to_string(&path).map_err(|_| ProtonError::ConfigInfoUnusable)?;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || !line.starts_with('/') {
            continue;
        }
        let mut spellings = vec![PathBuf::from(line)];
        if let Some(stripped) = line.strip_prefix("/run/host") {
            if !stripped.is_empty() {
                spellings.push(PathBuf::from(stripped));
            }
        }
        for spelling in spellings {
            for ancestor in spelling.ancestors() {
                if is_custom_tool_dir(ancestor)
                    && is_tool_dir(ancestor)
                    && declares_tool(ancestor, tool_name)
                {
                    return Ok(Some(ancestor.to_path_buf()));
                }
            }
        }
    }
    Err(ProtonError::ConfigInfoUnusable)
}

#[cfg(target_os = "linux")]
fn custom_tool(
    tool_name: &str,
    client_root: &Path,
    libraries: &[PathBuf],
    extra: &[PathBuf],
) -> Result<PathBuf, ProtonError> {
    let mut roots: Vec<PathBuf> = Vec::new();
    push_unique_path(&mut roots, &client_root.join("compatibilitytools.d"));
    for library in libraries {
        push_unique_path(&mut roots, &library.join("compatibilitytools.d"));
    }
    for path in extra {
        push_unique_path(&mut roots, path);
    }
    let mut found = Vec::new();
    for root in roots {
        let candidate = root.join(tool_name);
        if is_tool_dir(&candidate) && declares_tool(&candidate, tool_name) {
            found.push(candidate);
        }
    }
    match found.len() {
        0 => Err(ProtonError::ToolUnavailable),
        1 => Ok(found.remove(0)),
        _ => Err(ProtonError::ToolUnavailable),
    }
}

#[cfg(target_os = "linux")]
fn runtime_dir(
    client_root: &Path,
    tool_dir: &Path,
    libraries: &[PathBuf],
) -> Result<PathBuf, ProtonError> {
    let manifest = read_vdf(&tool_dir.join("toolmanifest.vdf"))
        .map_err(|_| ProtonError::InvalidToolManifest)?;
    let manifest = object_field(&manifest, "manifest").ok_or(ProtonError::InvalidToolManifest)?;
    let runtime_id = string_field(manifest, "require_tool_appid")
        .and_then(|value| value.parse::<u32>().ok())
        .ok_or(ProtonError::InvalidToolManifest)?;
    let mut roots = vec![client_root.to_path_buf()];
    for library in libraries {
        push_unique_path(&mut roots, library);
    }
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    for root in roots {
        let Some(candidate) = installed_common_dir(&root, runtime_id) else {
            continue;
        };
        if is_executable(&candidate.join(RUNTIME_ENTRY_POINT))
            && is_executable(&candidate.join(RUNTIME_SANDBOX))
        {
            // Two spellings of one library, such as a real path and a symlink
            // alias, name one physical runtime and must not look like two.
            let identity = fs::canonicalize(&candidate).unwrap_or_else(|_| candidate.clone());
            if !found.iter().any(|(known, _)| known == &identity) {
                found.push((identity, candidate));
            }
        }
    }
    match found.len() {
        0 => Err(ProtonError::RuntimeUnavailable),
        1 => Ok(found.remove(0).1),
        _ => Err(ProtonError::RuntimeUnavailable),
    }
}

/// Resolve one installed app's `steamapps/common/<installdir>` directory.
///
/// The manifest must name this app and its `installdir` must be exactly one
/// ordinary path component, so the result can never escape the library's
/// `common` directory by construction. Absence and invalid metadata are both
/// "no installed candidate"; the caller decides whether that is fatal.
#[cfg(target_os = "linux")]
fn installed_common_dir(root: &Path, app_id: u32) -> Option<PathBuf> {
    let steamapps = root.join("steamapps");
    let manifest = steamapps.join(format!("appmanifest_{app_id}.acf"));
    let installdir = read_manifest(&manifest, app_id).ok()?;
    Some(steamapps.join("common").join(installdir))
}

/// Resolve a Valve compatibility tool through the registry alias and its
/// installed manifest. Two distinct installations of the same tool app are an
/// ambiguity, never a first match.
#[cfg(target_os = "linux")]
fn valve_tool_dir(
    client_root: &Path,
    libraries: &[PathBuf],
    tool_name: &str,
) -> Result<Option<(u32, PathBuf)>, ProtonError> {
    let Some(tool_app_id) = appinfo::valve_tool_app_id(client_root, tool_name)
        .map_err(|_| ProtonError::ToolCatalogUnusable)?
    else {
        return Ok(None);
    };
    let mut roots: Vec<PathBuf> = Vec::new();
    push_unique_path(&mut roots, client_root);
    for library in libraries {
        push_unique_path(&mut roots, library);
    }
    let mut found: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Some(candidate) = installed_common_dir(&root, tool_app_id) else {
            continue;
        };
        if !is_tool_dir(&candidate) {
            continue;
        }
        let steamapps = root.join("steamapps");
        let (Ok(common), Ok(tool_dir)) = (
            fs::canonicalize(steamapps.join("common")),
            fs::canonicalize(&candidate),
        ) else {
            continue;
        };
        // A symlinked candidate may point outside the library that owns its
        // manifest, so containment is checked on the canonical path.
        if tool_dir.starts_with(&common) {
            push_unique_path(&mut found, &tool_dir);
        }
    }
    match found.len() {
        0 => Ok(None),
        1 => Ok(Some((tool_app_id, found.remove(0)))),
        _ => Err(ProtonError::ToolUnavailable),
    }
}

#[cfg(target_os = "linux")]
fn client_running(route: &ProtonRoute, probe: &SteamProbe) -> Result<(), ProtonError> {
    let candidates = [
        (
            probe.home.join(".steam/steam.pid"),
            probe.home.join(".steam/steam.pipe"),
        ),
        (
            route.client_root.join("steam.pid"),
            route.client_root.join("steam.pipe"),
        ),
    ];
    let Some((pid_file, pipe)) = candidates
        .iter()
        .find(|(pid_file, _)| fs::metadata(pid_file).is_ok())
    else {
        return Err(ProtonError::ClientNotRunning);
    };
    let Ok(text) = fs::read_to_string(pid_file) else {
        return Err(ProtonError::ClientNotRunning);
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return Err(ProtonError::ClientNotRunning);
    };
    if pid == 0 {
        return Err(ProtonError::ClientNotRunning);
    }
    let Ok(comm) = fs::read_to_string(probe.proc_root.join(pid.to_string()).join("comm")) else {
        return Err(ProtonError::ClientNotRunning);
    };
    if comm.trim() != "steam" {
        return Err(ProtonError::ClientNotRunning);
    }
    use std::os::unix::fs::FileTypeExt;
    match fs::symlink_metadata(pipe) {
        Ok(metadata) if metadata.file_type().is_fifo() => Ok(()),
        _ => Err(ProtonError::ClientNotRunning),
    }
}

#[cfg(target_os = "linux")]
fn is_tool_dir(dir: &Path) -> bool {
    is_executable(&dir.join("proton")) && dir.join("toolmanifest.vdf").is_file()
}

#[cfg(target_os = "linux")]
fn is_custom_tool_dir(dir: &Path) -> bool {
    dir.components()
        .any(|component| component.as_os_str() == "compatibilitytools.d")
}

#[cfg(target_os = "linux")]
fn declares_tool(dir: &Path, tool_name: &str) -> bool {
    let Ok(document) = read_vdf(&dir.join("compatibilitytool.vdf")) else {
        return false;
    };
    object_field(&document, "compatibilitytools")
        .and_then(|tools| object_field_in(tools, "compat_tools"))
        .is_some_and(|tools| object_field_in(tools, tool_name).is_some())
}

#[cfg(target_os = "linux")]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::symlink_metadata(path) {
        Ok(metadata) => metadata.is_file() && metadata.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

#[cfg(target_os = "linux")]
fn push_unique_path(paths: &mut Vec<PathBuf>, path: &Path) {
    if !paths.iter().any(|known| known == path) {
        paths.push(path.to_path_buf());
    }
}

#[cfg(target_os = "linux")]
fn push_existing(paths: &mut Vec<PathBuf>, path: &Path) {
    if path.is_dir() {
        push_unique_path(paths, path);
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn windows_target_names_only_the_proton_prefix_documents() {
        let library = Path::new("/games/SteamLibrary");
        let prefix = PathBuf::from(
            "/games/SteamLibrary/compatdata/489830/pfx/drive_c/users/steamuser/Documents",
        );
        assert_eq!(
            platform_documents(Some(library), 489830, true),
            (None, Some(prefix))
        );

        // No recorded library means no prefix. The host's Documents folder is
        // never substituted for the Windows user's.
        assert_eq!(platform_documents(None, 489830, true), (None, None));
    }

    #[test]
    fn native_target_names_a_documents_root_and_no_prefix() {
        let library = Path::new("/games/SteamLibrary");
        let (_, prefix) = platform_documents(Some(library), 489830, false);
        assert_eq!(prefix, None);
        // The native value comes from the live environment, so the mapping is
        // witnessed directly instead of by reading HOME.
        assert_eq!(
            host_documents(Some(PathBuf::from("/home/tester"))),
            Some(PathBuf::from("/home/tester/Documents"))
        );
        assert_eq!(host_documents(Some(PathBuf::from("relative"))), None);
    }

    #[test]
    fn settings_paths_fall_back_to_gog_sibling_directory() {
        let dir = tempfile::tempdir().unwrap();
        let steamapps = dir.path().join("steamapps");
        let user = steamapps.join("compatdata/999999/pfx/drive_c/users/steamuser");
        let plugins_gog = user.join("AppData/Local/SampleGame GOG");
        let ini_gog = user.join("Documents/My Games/SampleGame GOG");
        std::fs::create_dir_all(&plugins_gog).unwrap();
        std::fs::create_dir_all(&ini_gog).unwrap();

        let paths = settings_paths(&steamapps, 999999, "SampleGame").expect("gog fallback");
        assert_eq!(paths.plugins, plugins_gog);
        assert_eq!(paths.ini, ini_gog);
        assert_eq!(
            ini_settings_path(&steamapps, 999999, "SampleGame"),
            Some(ini_gog)
        );
        assert_eq!(
            plugin_settings_path(&steamapps, 999999, "SampleGame"),
            Some(plugins_gog)
        );
    }
}
