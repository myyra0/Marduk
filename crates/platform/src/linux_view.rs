//! Bound-route private view primitives: wrapper probe, materialised shadow,
//! winner links, settings bindings, managed spawn and capture.
//!
//! A view is an independent copy of one installation exposed at its canonical
//! game root inside a `bwrap` namespace. The copy never aliases the clean
//! installation, and the prepared manifest records every winner name so capture
//! can leave it alone. Winner names are hardlinks to the approved library
//! payload: a write through the view is a write to that mod file, not a copy of
//! it. The clean installation is never an effect destination.
//!
//! `docs/contracts/m2-deployment-and-launch.md` owns the guarantees; the
//! manifests, process-group observation and capture here only enforce them.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use sha2::{Digest, Sha256};

use marduk_core::root_identity::RootError;

/// The wrapper this route is qualified against. It is resolved through `PATH`
/// unless a proof lane names another program.
pub const WRAPPER: &str = "bwrap";

/// The durable token for this private-view route.
pub const MODE: &str = "linux_private_view";

/// What a successful route probe proved. This route has no artifact to record;
/// the wrapper is resolved from `PATH` by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteProof;

/// `FICLONE` from `linux/fs.h`: `_IOW(0x94, 9, int)`.
const FICLONE: libc::c_ulong = 0x4004_9409;

/// Marker namespace for a prepared name that is a hardlink to the approved
/// library file. The entry is recorded in the durable manifest so capture can
/// skip it after a restart: the bytes already live in the mod, and copying the
/// name into the output role would duplicate the mod payload.
const MOD_LINK_PREFIX: &[u8] = b"linked/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewError {
    /// The wrapper binary is missing or cannot be executed.
    WrapperUnavailable,
    /// `bwrap --help` does not advertise `--bind`/`--dev-bind`.
    WrapperWithoutBind,
    /// A real namespace probe failed (denied namespaces or another refusal).
    WrapperDenied,
    MissingExecutable,
    MissingSettings,
    /// A symlink would alias the original tree or leave the copied tree.
    EscapingSymlink,
    /// A special file cannot be represented in the view.
    UnsupportedObject,
    /// The library and the view root cannot share one link domain, so a winner
    /// cannot be linked and is never copied instead.
    CrossDevice,
    /// The source bytes no longer match the reviewed fingerprint.
    SourceChanged,
    InvalidPath,
    Io,
}

impl ViewError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::WrapperUnavailable => "the bind wrapper is unavailable",
            Self::WrapperWithoutBind => "the bind wrapper does not support --bind",
            Self::WrapperDenied => "the namespace bind probe was denied",
            Self::MissingExecutable => "the launch executable is missing or not executable",
            Self::MissingSettings => "a required settings role is unavailable",
            Self::EscapingSymlink => "a symlink would alias the original tree",
            Self::UnsupportedObject => "the game tree holds an unsupported object",
            Self::CrossDevice => "the library and the view are not one link domain",
            Self::SourceChanged => "the library payload changed before preparation",
            Self::InvalidPath => "the view path is not independent of the game root",
            Self::Io => "a private view operation failed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct SettingsBinding {
    pub role: String,
    pub source: PathBuf,
    pub view: PathBuf,
}

/// Which installation root an overlay target resolves against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayRoot {
    Data,
    GameRoot,
    UserData,
}

/// One winner published over the shadow at its exact relative path.
///
/// `source` is the approved library payload. Preparation links it, so a write
/// through the view reaches that mod file in place; the plan never carries a
/// private copy of the payload.
#[derive(Clone, Debug)]
pub struct OverlayFile {
    pub root: OverlayRoot,
    pub source: PathBuf,
    pub relative: String,
    pub len: u64,
    pub sha256: [u8; 32],
}

/// Everything preparation needs. The caller has already bound the installation
/// and resolved the winners against one profile revision.
///
/// The overlay list is the plan's record of the mod-link paths: every entry
/// becomes a hardlink in the view and a `linked/` manifest entry that capture
/// skips.
#[derive(Clone, Debug)]
pub struct ViewPlan {
    pub game_root: PathBuf,
    /// The data child name, or empty when Data is the install root.
    pub data_name: String,
    pub working_directory: PathBuf,
    pub executable: PathBuf,
    /// A native route executes this file directly and needs the execute bit; a
    /// Proton route hands a Windows image to the compatibility tool, where the
    /// Linux execute bit is not part of the requirement.
    pub executable_is_native: bool,
    pub view_root: PathBuf,
    pub output_directory: PathBuf,
    pub settings: Vec<SettingsBinding>,
    pub overlay: Vec<OverlayFile>,
    pub wine_dll_overrides: Vec<(String, String)>,
    pub native_launch_wrappers: Vec<String>,
    pub launch_args: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub path: Vec<u8>,
    pub len: u64,
    pub mtime: i64,
    pub mtime_nsec: u32,
    /// Device and inode of the prepared name. A `linked/` entry is skipped by
    /// capture only while the name still carries this identity.
    pub dev: u64,
    pub ino: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitObservation {
    Running,
    Exited,
    /// `waitpid` reported `ECHILD`: this process is not the waiter (a restart).
    Gone,
}

/// Probe the wrapper before any preparation.
///
/// A missing binary, an advertised `--bind`/`--dev-bind` gap and a refused real
/// namespace are typed refusals. Nothing falls back to a plain launch.
pub fn probe(program: &Path) -> Result<RouteProof, ViewError> {
    let help = Command::new(program)
        .arg("--help")
        .output()
        .map_err(|_| ViewError::WrapperUnavailable)?;
    let mut text = help.stdout;
    text.extend_from_slice(&help.stderr);
    let text = String::from_utf8_lossy(&text);
    if !text.contains("--bind") || !text.contains("--dev-bind") {
        return Err(ViewError::WrapperWithoutBind);
    }
    let status = Command::new(program)
        .args([
            "--die-with-parent",
            "--dev-bind",
            "/",
            "/",
            "--",
            "/bin/sh",
            "-c",
            "exit 0",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|_| ViewError::WrapperUnavailable)?;
    if !status.success() {
        return Err(ViewError::WrapperDenied);
    }
    Ok(RouteProof)
}

/// Materialise `plan.view_root` from the bound installation, link the resolved
/// winners and return the prepared manifest.
///
/// The view root must be independent of the game root. A previous partial view
/// for the same launch is removed first, so a retry starts from a clean tree.
///
/// A winner is a hardlink to the approved library file: the vanilla copy at
/// that path is removed, the library inode is linked in, and the linked name is
/// checked against the resolved identity and digest. A refused link (different
/// filesystem or a link-capable-domain error) refuses the route; the payload is
/// never copied as a fallback.
pub fn prepare(plan: &ViewPlan) -> Result<Vec<ManifestEntry>, ViewError> {
    prepare_with_executable(plan, false)
}

pub fn prepare_with_executable(
    plan: &ViewPlan,
    reviewed_tool: bool,
) -> Result<Vec<ManifestEntry>, ViewError> {
    prepare_with_overwrite(plan, reviewed_tool, &[])
}

/// Captured output is copied into the writable view and observed by capture.
pub fn prepare_with_overwrite(
    plan: &ViewPlan,
    reviewed_tool: bool,
    overwrite: &[OverlayFile],
) -> Result<Vec<ManifestEntry>, ViewError> {
    if overlaps(&plan.game_root, &plan.view_root) {
        return Err(ViewError::InvalidPath);
    }
    let data = plan.game_root.join(&plan.data_name);
    match fs::symlink_metadata(&data) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        _ => return Err(ViewError::InvalidPath),
    }
    if !plan.executable.is_absolute()
        || (!reviewed_tool && !plan.executable.starts_with(&plan.game_root))
    {
        return Err(ViewError::MissingExecutable);
    }
    let executable =
        fs::symlink_metadata(&plan.executable).map_err(|_| ViewError::MissingExecutable)?;
    if !executable.file_type().is_file()
        || (plan.executable_is_native && executable.permissions().mode() & 0o111 == 0)
    {
        return Err(ViewError::MissingExecutable);
    }

    // Create and pin the app-owned view root before writing beneath it.
    let handle = crate::native::open_private_directory(&plan.view_root)
        .map_err(|_| ViewError::InvalidPath)?;
    drop(handle);

    let root = plan.view_root.join("root");
    let settings_root = plan.view_root.join("settings");
    if root.exists() {
        fs::remove_dir_all(&root).map_err(|_| ViewError::Io)?;
    }
    if settings_root.exists() {
        fs::remove_dir_all(&settings_root).map_err(|_| ViewError::Io)?;
    }
    fs::create_dir(&root).map_err(|_| ViewError::Io)?;
    fs::create_dir(&settings_root).map_err(|_| ViewError::Io)?;

    copy_tree(&plan.game_root, &root)?;

    for setting in &plan.settings {
        if !setting.source.is_dir() {
            return Err(ViewError::MissingSettings);
        }
        fs::create_dir_all(&setting.view).map_err(|_| ViewError::Io)?;
        copy_tree(&setting.source, &setting.view)?;
    }

    let data_view = root.join(&plan.data_name);
    let data_prefix = crate::private_view_data_prefix(&plan.data_name);
    let mut manifest = Vec::new();
    let mut mod_links = std::collections::BTreeSet::new();
    for overlay in &plan.overlay {
        let (target_view, target_prefix) = match overlay.root {
            OverlayRoot::Data => (&data_view, data_prefix.as_str()),
            OverlayRoot::GameRoot => (&root, "root/"),
            OverlayRoot::UserData => (&user_data(plan)?.view, "settings/UserData/"),
        };
        let (destination, relative) = resolve_shadow_spelling(target_view, &overlay.relative)?;
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
        match fs::remove_file(&destination) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(ViewError::Io),
        }
        fs::hard_link(&overlay.source, &destination).map_err(|error| {
            match error.raw_os_error() {
                Some(libc::EXDEV) | Some(libc::EPERM) | Some(libc::EOPNOTSUPP) => {
                    ViewError::CrossDevice
                }
                _ => ViewError::Io,
            }
        })?;
        let linked = verify_linked(overlay, &destination)?;
        let mut key = target_prefix.as_bytes().to_vec();
        key.extend_from_slice(relative.as_bytes());
        mod_links.insert(key.clone());
        let mut link = MOD_LINK_PREFIX.to_vec();
        link.extend_from_slice(&key);
        manifest.push(ManifestEntry {
            path: link,
            len: linked.len(),
            mtime: linked.mtime(),
            mtime_nsec: linked.mtime_nsec() as u32,
            dev: linked.dev(),
            ino: linked.ino(),
        });
    }

    for file in overwrite {
        let (destination, _) = resolve_shadow_spelling(&data_view, &file.relative)?;
        let parent = destination.parent().ok_or(ViewError::InvalidPath)?;
        fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        match fs::remove_file(&destination) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(ViewError::Io),
        }
        let (len, digest) = crate::effects::copy_file(&file.source, &destination)
            .map_err(|_| ViewError::Io)?;
        if len != file.len || digest != file.sha256 {
            return Err(ViewError::SourceChanged);
        }
    }

    walk_files(&root, b"root/", &mod_links, &mut manifest)?;
    for setting in &plan.settings {
        let prefix = format!("settings/{}/", setting.role);
        walk_files(&setting.view, prefix.as_bytes(), &mod_links, &mut manifest)?;
    }
    manifest.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(manifest)
}

/// The install destination a direct file mapping targets.
pub fn overlay_target(plan: &ViewPlan, overlay: &OverlayFile) -> Result<PathBuf, ViewError> {
    let base = match overlay.root {
        OverlayRoot::Data => plan.game_root.join(&plan.data_name),
        OverlayRoot::GameRoot => plan.game_root.clone(),
        OverlayRoot::UserData => user_data(plan)?.source.clone(),
    };
    join_relative(&base, &overlay.relative)
}

fn user_data(plan: &ViewPlan) -> Result<&SettingsBinding, ViewError> {
    plan.settings
        .iter()
        .find(|setting| setting.role == "UserData")
        .ok_or(ViewError::MissingSettings)
}

/// Copy files that are new or differ from the prepared manifest into the
/// recorded output role, preserving their relative paths.
///
/// Repeat capture writes the same bytes to the same names; it never appends or
/// duplicates. Capture walks the data root and every settings role only, and
/// skips a recorded mod link only while the name still carries the prepared
/// inode: the bytes already live in the mod. If a tool replaced that name (a
/// temp file renamed over it, a delete followed by a create), the new inode's
/// bytes are captured, and a deleted name is never visited.
pub fn capture(plan: &ViewPlan, manifest: &[ManifestEntry]) -> Result<Vec<Vec<u8>>, ViewError> {
    let known: std::collections::BTreeMap<&[u8], (u64, i64, u32)> = manifest
        .iter()
        .filter(|entry| !is_mod_link(&entry.path))
        .map(|entry| {
            (
                entry.path.as_slice(),
                (entry.len, entry.mtime, entry.mtime_nsec),
            )
        })
        .collect();
    let mut mod_links = std::collections::BTreeMap::new();
    for entry in manifest {
        if let Some(key) = entry.path.strip_prefix(MOD_LINK_PREFIX) {
            mod_links.insert(key.to_vec(), (entry.dev, entry.ino));
        }
    }
    let mut captured = Vec::new();
    let data_relative = plan.view_root.join("root").join(&plan.data_name);
    capture_area(
        &data_relative,
        crate::private_view_data_prefix(&plan.data_name).as_bytes(),
        &plan.output_directory.join(&plan.data_name),
        &known,
        &mod_links,
        &mut captured,
    )?;
    for setting in &plan.settings {
        capture_area(
            &setting.view,
            format!("settings/{}/", setting.role).as_bytes(),
            &plan.output_directory.join(&setting.role),
            &known,
            &mod_links,
            &mut captured,
        )?;
    }
    Ok(captured)
}

fn is_mod_link(path: &[u8]) -> bool {
    path.starts_with(MOD_LINK_PREFIX)
}

fn capture_area(
    source_root: &Path,
    key_prefix: &[u8],
    output_root: &Path,
    known: &std::collections::BTreeMap<&[u8], (u64, i64, u32)>,
    mod_links: &std::collections::BTreeMap<Vec<u8>, (u64, u64)>,
    captured: &mut Vec<Vec<u8>>,
) -> Result<(), ViewError> {
    let mut entries = Vec::new();
    walk_regular(source_root, |relative, path, metadata| {
        entries.push((
            relative.to_vec(),
            path.to_path_buf(),
            metadata.len(),
            metadata.mtime(),
            metadata.mtime_nsec() as u32,
            metadata.dev(),
            metadata.ino(),
        ));
    })?;
    for (relative, source, len, mtime, mtime_nsec, dev, ino) in entries {
        let mut key = key_prefix.to_vec();
        key.extend_from_slice(&relative);
        if let Some((link_dev, link_ino)) = mod_links.get(&key) {
            // The recorded name is still the prepared library inode, so an
            // edit landed in the mod. A different inode means a tool replaced
            // the name: those bytes are new and belong in the output role.
            if (*link_dev, *link_ino) == (dev, ino) {
                continue;
            }
        }
        let changed =
            known
                .get(key.as_slice())
                .map_or(true, |(known_len, known_mtime, known_nsec)| {
                    *known_len != len || *known_mtime != mtime || *known_nsec != mtime_nsec as u32
                });
        if !changed {
            continue;
        }
        let destination = if key_prefix.starts_with(b"root/")
            && let Ok(relative) = std::str::from_utf8(&relative)
        {
            let (destination, spelling) = crate::effects::capture_spelling(output_root, relative)
                .map_err(|_| ViewError::InvalidPath)?;
            key.truncate(key_prefix.len());
            key.extend_from_slice(spelling.as_bytes());
            destination
        } else {
            output_root.join(OsStr::from_bytes(&relative))
        };
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|_| ViewError::Io)?;
        }
        copy_replace(&source, &destination)?;
        captured.push(key);
    }
    Ok(())
}

/// Build the managed wrapper command. The order is the reviewed route: the
/// whole namespace first, then the private game root and settings overlays.
pub fn command(program: &Path, plan: &ViewPlan) -> Command {
    let mut command = Command::new(program);
    command.arg("--die-with-parent");
    command.arg("--dev-bind").arg("/").arg("/");
    command
        .arg("--bind")
        .arg(plan.view_root.join("root"))
        .arg(&plan.game_root);
    for setting in &plan.settings {
        command
            .arg("--bind")
            .arg(&setting.view)
            .arg(&setting.source);
    }
    command.arg("--chdir").arg(&plan.working_directory);
    // `env` ends its own option parsing before the assignments; a second `--`
    // after the assignments would be read as the program name.
    command.arg("--").arg("/usr/bin/env").arg("--");
    command.arg("PATH=/usr/local/bin:/usr/bin:/bin");
    if let Some(home) = std::env::var_os("HOME") {
        let mut value = OsString::from("HOME=");
        value.push(home);
        command.arg(value);
    }
    if let Some(wrapper) = resolve_native_launch_wrapper(plan) {
        command.arg("/bin/sh").arg(wrapper);
    }
    command.arg(&plan.executable);
    command.args(&plan.launch_args);
    command
}

fn resolve_native_launch_wrapper(plan: &ViewPlan) -> Option<PathBuf> {
    if !plan.executable_is_native {
        return None;
    }
    let view_root = plan.view_root.join("root");
    for wrapper in &plan.native_launch_wrappers {
        if let Ok(found) = crate::effects::resolve_existing_spelling(&view_root, wrapper)
            && fs::symlink_metadata(&found).is_ok_and(|meta| meta.file_type().is_file())
            && let Ok(rel) = found.strip_prefix(&view_root)
        {
            return Some(plan.game_root.join(rel));
        }
    }
    None
}

/// Build the Steam Linux Runtime command for a Windows game.
///
/// The private view is bound by the runtime's own `srt-bwrap`, inside the
/// container, so the game sees its canonical root. No prefix directory is
/// bound and no shell is involved. Missing prerequisites are refused during
/// discovery, not repaired here.
pub fn proton_command(plan: &ViewPlan, route: &crate::steam::ProtonRoute) -> Command {
    let mut command = Command::new(route.entry_point());
    command.arg("--verb=waitforexitandrun").arg("--");
    command.arg(route.sandbox());
    command.arg("--die-with-parent");
    command.arg("--dev-bind").arg("/").arg("/");
    command
        .arg("--bind")
        .arg(plan.view_root.join("root"))
        .arg(&plan.game_root);
    for setting in &plan.settings {
        command
            .arg("--bind")
            .arg(&setting.view)
            .arg(&setting.source);
    }
    command.arg("--chdir").arg(&plan.working_directory);
    command.arg("--");
    command.arg(route.proton());
    command.arg("waitforexitandrun");
    command.arg(&plan.executable);
    command.args(&plan.launch_args);

    // The reviewed Steam Play environment: only these values are inherited.
    // Pressure-vessel/Proton need the user's display, session and audio
    // endpoints; clearing them produces a running container with no window.
    command.env_clear();
    command.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    if let Some(home) = std::env::var_os("HOME") {
        command.env("HOME", home);
    }
    for key in SESSION_ENV {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &route.client_root);
    command.env("STEAM_COMPAT_DATA_PATH", &route.compatdata);
    command.env("STEAM_COMPAT_INSTALL_PATH", &route.game_root);
    command.env(
        "STEAM_COMPAT_LIBRARY_PATHS",
        join_paths(&route.library_paths),
    );
    command.env("STEAM_COMPAT_TOOL_PATHS", join_paths(&route.tool_paths));
    let mut mounts = vec![plan.game_root.clone(), plan.view_root.clone()];
    if !plan.executable.starts_with(&plan.game_root)
        && let Some(parent) = plan.executable.parent()
    {
        mounts.push(parent.to_path_buf());
    }
    command.env("STEAM_COMPAT_MOUNTS", join_paths(&mounts));
    let app_id = route.app_id.to_string();
    command.env("STEAM_COMPAT_APP_ID", &app_id);
    command.env("SteamAppId", &app_id);
    command.env("SteamGameId", &app_id);
    command.env("SteamOverlayGameId", &app_id);
    let existing_overrides = std::env::var("WINEDLLOVERRIDES").ok();
    if let Some(merged) =
        format_wine_dll_overrides(existing_overrides.as_deref(), &plan.wine_dll_overrides)
    {
        command.env("WINEDLLOVERRIDES", merged);
    }
    command
}

fn short_override_mode(mode: &str) -> String {
    mode.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part {
            "native" => "n",
            "builtin" => "b",
            other => other,
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn format_wine_dll_overrides(
    existing: Option<&str>,
    overrides: &[(String, String)],
) -> Option<String> {
    if overrides.is_empty() && existing.is_none_or(|raw| raw.trim().is_empty()) {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(raw) = existing {
        for entry in raw.split(';').map(str::trim).filter(|s| !s.is_empty()) {
            let dll = entry.split('=').next().unwrap_or("").trim();
            if overrides
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(dll))
            {
                continue;
            }
            parts.push(entry.to_owned());
        }
    }
    for (dll, mode) in overrides {
        parts.push(format!("{dll}={}", short_override_mode(mode)));
    }
    (!parts.is_empty()).then(|| parts.join(";"))
}

/// Desktop/session variables the Steam Linux Runtime and Proton inherit. This
/// is an allowlist, not the whole manager environment.
const SESSION_ENV: &[&str] = &[
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XDG_RUNTIME_DIR",
    "XAUTHORITY",
    "DBUS_SESSION_BUS_ADDRESS",
    "PULSE_SERVER",
    "PULSE_RUNTIME_PATH",
];

fn join_paths(paths: &[PathBuf]) -> OsString {
    let mut value = OsString::new();
    for (index, path) in paths.iter().enumerate() {
        if index > 0 {
            value.push(":");
        }
        value.push(path);
    }
    value
}

/// Spawn the wrapper in its own process group. The caller has already written
/// the durable reservation; the returned `(pid, pgid)` is the receipt.
pub fn spawn(mut command: Command) -> Result<(u32, u32), ViewError> {
    command.stdin(Stdio::null());
    command.stdout(Stdio::null());
    command.stderr(Stdio::null());
    command.process_group(0);
    let child = command.spawn().map_err(|_| ViewError::Io)?;
    let pid = child.id();
    // The child is not reaped here: `launch_status`/`launch_cleanup` observe it
    // with `waitpid` across a restart, and `Child`'s drop never waits.
    drop(child);
    Ok((pid, pid))
}

/// Observe the recorded wrapper without blocking.
pub fn observe_exit(pid: u32) -> Result<ExitObservation, ViewError> {
    let mut status = 0;
    loop {
        let result = unsafe { libc::waitpid(pid as libc::pid_t, &mut status, libc::WNOHANG) };
        if result == pid as libc::pid_t {
            return Ok(ExitObservation::Exited);
        }
        if result == 0 {
            return Ok(ExitObservation::Running);
        }
        let error = io::Error::last_os_error();
        match error.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::ECHILD) => return Ok(ExitObservation::Gone),
            _ => return Err(ViewError::Io),
        }
    }
}

/// Whether any process still participates in the managed group.
pub fn group_alive(pgid: u32) -> Result<bool, ViewError> {
    if pgid == 0 || pgid > i32::MAX as u32 {
        return Err(ViewError::Io);
    }
    let result = unsafe { libc::kill(-(pgid as libc::pid_t), 0) };
    if result == 0 {
        return Ok(true);
    }
    match io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        // A process we may not signal is still a participating process.
        Some(libc::EPERM) => Ok(true),
        _ => Err(ViewError::Io),
    }
}

/// Remove the private view tree. The caller has proved the group is empty.
pub fn remove_view(view_root: &Path) -> Result<(), ViewError> {
    match fs::remove_dir_all(view_root) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err(ViewError::Io),
    }
}

fn overlaps(left: &Path, right: &Path) -> bool {
    left == right || left.starts_with(right) || right.starts_with(left)
}

fn join_relative(root: &Path, relative: &str) -> Result<PathBuf, ViewError> {
    let mut path = root.to_path_buf();
    for component in relative.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ViewError::InvalidPath);
        }
        path.push(component);
    }
    Ok(path)
}

/// Resolve every existing component to the shadow's spelling and keep the
/// planned spelling for a name the shadow does not contain.
///
/// The overlay names the archive spelling, which may differ in case from the
/// vanilla file. Linking under the archive spelling would leave the vanilla
/// name in place, so the game would read the wrong file. Each component uses
/// the platform spelling rule; a missing component is a new name, so it and
/// everything below it keep the planned spelling.
fn resolve_shadow_spelling(root: &Path, relative: &str) -> Result<(PathBuf, String), ViewError> {
    let mut path = root.to_path_buf();
    let mut resolved = String::new();
    for component in relative.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err(ViewError::InvalidPath);
        }
        let name = match crate::effects::resolve_existing_spelling(&path, component) {
            Ok(existing) => existing
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(ViewError::InvalidPath)?
                .to_owned(),
            Err(RootError::MissingParent) => component.to_owned(),
            Err(RootError::AmbiguousName | RootError::OutsideBoundary) => {
                return Err(ViewError::InvalidPath);
            }
            Err(_) => return Err(ViewError::Io),
        };
        if !resolved.is_empty() {
            resolved.push('/');
        }
        resolved.push_str(&name);
        path.push(&name);
    }
    Ok((path, resolved))
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), ViewError> {
    let metadata = fs::symlink_metadata(source).map_err(|_| ViewError::Io)?;
    if metadata.file_type().is_symlink() {
        return Err(ViewError::EscapingSymlink);
    }
    if !metadata.is_dir() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut entries: Vec<_> = fs::read_dir(source)
        .map_err(|_| ViewError::Io)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ViewError::Io)?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let from = entry.path();
        let to = destination.join(&name);
        let metadata = fs::symlink_metadata(&from).map_err(|_| ViewError::Io)?;
        if metadata.file_type().is_symlink() {
            let target = fs::read_link(&from).map_err(|_| ViewError::Io)?;
            if target.is_absolute()
                || !lexically_within(source, from.parent().unwrap_or(source), &target)
            {
                return Err(ViewError::EscapingSymlink);
            }
            std::os::unix::fs::symlink(&target, &to).map_err(|_| ViewError::Io)?;
            continue;
        }
        if metadata.is_dir() {
            fs::create_dir(&to).map_err(|_| ViewError::Io)?;
            fs::set_permissions(&to, metadata.permissions()).map_err(|_| ViewError::Io)?;
            copy_tree(&from, &to)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(ViewError::UnsupportedObject);
        }
        clone_file(&from, &to)?;
    }
    Ok(())
}

/// Prove that the prepared name is the approved library inode with the reviewed
/// bytes. A mismatch removes the name (it is the library link, never a copy) and
/// reports the source as changed.
fn verify_linked(overlay: &OverlayFile, destination: &Path) -> Result<fs::Metadata, ViewError> {
    let source = fs::symlink_metadata(&overlay.source).map_err(|_| ViewError::SourceChanged)?;
    let linked = fs::symlink_metadata(destination).map_err(|_| ViewError::Io)?;
    if !linked.is_file() || (linked.dev(), linked.ino()) != (source.dev(), source.ino()) {
        let _ = fs::remove_file(destination);
        return Err(ViewError::SourceChanged);
    }
    let (len, sha256) = digest_file(destination)?;
    if len != overlay.len || sha256 != overlay.sha256 {
        let _ = fs::remove_file(destination);
        return Err(ViewError::SourceChanged);
    }
    Ok(linked)
}

/// Length and SHA-256 of one regular file, opened without following a link.
fn digest_file(path: &Path) -> Result<(u64, [u8; 32]), ViewError> {
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| ViewError::Io)?;
    let metadata = input.metadata().map_err(|_| ViewError::Io)?;
    if !metadata.is_file() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut len = 0u64;
    loop {
        let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        len += read as u64;
    }
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&hasher.finalize());
    Ok((len, sha256))
}

/// Copy one regular file, trying a reflink first. Metadata (mode and mtime) is
/// applied before success is reported. The returned digest is of the bytes that
/// actually landed in the destination.
fn clone_file(source: &Path, destination: &Path) -> Result<(u64, [u8; 32]), ViewError> {
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(source)
        .map_err(|_| ViewError::Io)?;
    let metadata = input.metadata().map_err(|_| ViewError::Io)?;
    if !metadata.is_file() {
        return Err(ViewError::UnsupportedObject);
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(destination)
        .map_err(|_| ViewError::Io)?;

    let cloned = unsafe {
        libc::ioctl(
            output.as_raw_fd(),
            FICLONE,
            input.as_raw_fd() as libc::c_int,
        ) == 0
    };
    let mut hasher = Sha256::new();
    let mut len = 0u64;
    if cloned {
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            len += read as u64;
        }
    } else {
        // Restart the copy from the beginning; a refused ioctl moved nothing.
        drop(output);
        fs::remove_file(destination).map_err(|_| ViewError::Io)?;
        output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(destination)
            .map_err(|_| ViewError::Io)?;
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|_| ViewError::Io)?;
            hasher.update(&buffer[..read]);
            len += read as u64;
        }
    }
    apply_metadata(&output, &metadata)?;
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&hasher.finalize());
    Ok((len, sha256))
}

/// Copy over an existing capture destination through a temporary file, so an
/// interrupted capture never leaves a truncated final artifact.
fn copy_replace(source: &Path, destination: &Path) -> Result<(), ViewError> {
    let mut input = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(source)
        .map_err(|_| ViewError::Io)?;
    let metadata = input.metadata().map_err(|_| ViewError::Io)?;
    if !metadata.is_file() {
        return Err(ViewError::UnsupportedObject);
    }
    let parent = destination.parent().ok_or(ViewError::InvalidPath)?;
    let temporary = parent.join(format!(".marduk-capture-{}.tmp", std::process::id()));
    let _ = fs::remove_file(&temporary);
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&temporary)
        .map_err(|_| ViewError::Io)?;
    let result = (|| {
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = input.read(&mut buffer).map_err(|_| ViewError::Io)?;
            if read == 0 {
                break;
            }
            output
                .write_all(&buffer[..read])
                .map_err(|_| ViewError::Io)?;
        }
        apply_metadata(&output, &metadata)
    })();
    drop(output);
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
        return result;
    }
    fs::rename(&temporary, destination).map_err(|_| {
        let _ = fs::remove_file(&temporary);
        ViewError::Io
    })
}

fn apply_metadata(file: &File, metadata: &fs::Metadata) -> Result<(), ViewError> {
    let mode = metadata.mode() & 0o7777;
    if unsafe { libc::fchmod(file.as_raw_fd(), mode as libc::mode_t) } != 0 {
        return Err(ViewError::Io);
    }
    let times = [
        libc::timespec {
            tv_sec: metadata.atime(),
            tv_nsec: metadata.atime_nsec(),
        },
        libc::timespec {
            tv_sec: metadata.mtime(),
            tv_nsec: metadata.mtime_nsec(),
        },
    ];
    if unsafe { libc::futimens(file.as_raw_fd(), times.as_ptr()) } != 0 {
        return Err(ViewError::Io);
    }
    Ok(())
}

fn walk_files(
    root: &Path,
    prefix: &[u8],
    skip: &std::collections::BTreeSet<Vec<u8>>,
    out: &mut Vec<ManifestEntry>,
) -> Result<(), ViewError> {
    walk_regular(root, |relative, _path, metadata| {
        let mut path = prefix.to_vec();
        path.extend_from_slice(relative);
        if skip.contains(&path) {
            return;
        }
        out.push(ManifestEntry {
            path,
            len: metadata.len(),
            mtime: metadata.mtime(),
            mtime_nsec: metadata.mtime_nsec() as u32,
            dev: metadata.dev(),
            ino: metadata.ino(),
        });
    })
}

/// Visit every non-symlink regular file beneath `root`, in a stable order.
fn walk_regular(
    root: &Path,
    mut visit: impl FnMut(&[u8], &Path, &fs::Metadata),
) -> Result<(), ViewError> {
    fn walk(
        directory: &Path,
        relative: &mut Vec<u8>,
        visit: &mut impl FnMut(&[u8], &Path, &fs::Metadata),
    ) -> Result<(), ViewError> {
        let mut entries: Vec<_> = fs::read_dir(directory)
            .map_err(|_| ViewError::Io)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| ViewError::Io)?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|_| ViewError::Io)?;
            let name = entry.file_name();
            let name = name.as_bytes();
            let saved = relative.len();
            if !relative.is_empty() {
                relative.push(b'/');
            }
            relative.extend_from_slice(name);
            if metadata.file_type().is_symlink() {
                // A symlink is never captured or followed.
            } else if metadata.is_dir() {
                walk(&path, relative, visit)?;
            } else if metadata.is_file() {
                visit(relative, &path, &metadata);
            } else {
                return Err(ViewError::UnsupportedObject);
            }
            relative.truncate(saved);
        }
        Ok(())
    }
    if !root.is_dir() {
        return Ok(());
    }
    let mut relative = Vec::new();
    walk(root, &mut relative, &mut visit)
}

/// Lexically resolve `base/target` and require it to stay under `root`.
fn lexically_within(root: &Path, base: &Path, target: &Path) -> bool {
    let root_components: Vec<Component<'_>> = root.components().collect();
    let mut stack: Vec<Component<'_>> = Vec::new();
    let joined = base.join(target);
    for component in joined.components() {
        match component {
            Component::RootDir => {
                stack.clear();
                stack.push(component);
            }
            Component::Prefix(_) => return false,
            Component::CurDir => {}
            Component::ParentDir => match stack.pop() {
                None | Some(Component::RootDir) | Some(Component::Prefix(_)) => return false,
                Some(_) => {}
            },
            Component::Normal(_) => stack.push(component),
        }
    }
    stack.len() >= root_components.len()
        && stack
            .iter()
            .zip(root_components.iter())
            .all(|(left, right)| left == right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_join_rejects_escapes() {
        let root = Path::new("/view/root/Data");
        assert!(join_relative(root, "textures/a.dds").is_ok());
        for bad in ["", "../a", "/abs", "a//b", "a/./b"] {
            assert!(join_relative(root, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn lexical_containment_rejects_escaping_links() {
        let root = Path::new("/game");
        assert!(lexically_within(
            root,
            Path::new("/game/Data"),
            Path::new("x/y")
        ));
        assert!(lexically_within(
            root,
            Path::new("/game/Data"),
            Path::new("../Data/y")
        ));
        assert!(!lexically_within(
            root,
            Path::new("/game/Data"),
            Path::new("../../etc")
        ));
        assert!(!lexically_within(
            root,
            Path::new("/game/Data"),
            Path::new("/etc/passwd")
        ));
    }

    #[test]
    fn proton_command_binds_the_view_inside_the_runtime_without_a_shell() {
        let plan = ViewPlan {
            game_root: PathBuf::from("/games/Skyrim"),
            data_name: "Data".to_owned(),
            working_directory: PathBuf::from("/games/Skyrim"),
            executable: PathBuf::from("/games/Skyrim/SkyrimSE.exe"),
            executable_is_native: false,
            view_root: PathBuf::from("/app/views/7"),
            output_directory: PathBuf::from("/app/output"),
            settings: vec![SettingsBinding {
                role: "GameIni".to_owned(),
                source: PathBuf::from("/steam/ini"),
                view: PathBuf::from("/app/views/7/settings/GameIni"),
            }],
            overlay: Vec::new(),
            wine_dll_overrides: vec![("dinput8".to_owned(), "native,builtin".to_owned())],
            native_launch_wrappers: Vec::new(),
            launch_args: Vec::new(),
        };
        let route = crate::steam::ProtonRoute {
            app_id: 489830,
            tool_name: "proton-custom".to_owned(),
            tool_source: crate::steam::ProtonToolSource::Custom,
            client_root: PathBuf::from("/home/u/.local/share/Steam"),
            steamapps: PathBuf::from("/lib/steamapps"),
            compatdata: PathBuf::from("/lib/steamapps/compatdata/489830"),
            game_root: PathBuf::from("/games/Skyrim"),
            tool_dir: PathBuf::from("/usr/share/steam/compatibilitytools.d/proton-custom"),
            runtime_dir: PathBuf::from("/lib/steamapps/common/SteamLinuxRuntime_4"),
            library_paths: vec![PathBuf::from("/lib/steamapps")],
            tool_paths: vec![PathBuf::from("/usr/share/steam/compatibilitytools.d")],
        };
        let command = proton_command(&plan, &route);
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "--verb=waitforexitandrun",
                "--",
                "/lib/steamapps/common/SteamLinuxRuntime_4/pressure-vessel/libexec/steam-runtime-tools-0/srt-bwrap",
                "--die-with-parent",
                "--dev-bind",
                "/",
                "/",
                "--bind",
                "/app/views/7/root",
                "/games/Skyrim",
                "--bind",
                "/app/views/7/settings/GameIni",
                "/steam/ini",
                "--chdir",
                "/games/Skyrim",
                "--",
                "/usr/share/steam/compatibilitytools.d/proton-custom/proton",
                "waitforexitandrun",
                "/games/Skyrim/SkyrimSE.exe",
            ]
        );
        assert_eq!(
            command.get_program().to_string_lossy(),
            "/lib/steamapps/common/SteamLinuxRuntime_4/_v2-entry-point"
        );
        let env: Vec<_> = command
            .get_envs()
            .map(|(key, value)| {
                (
                    key.to_string_lossy().into_owned(),
                    value.map(|value| value.to_string_lossy().into_owned()),
                )
            })
            .collect();
        assert!(env.contains(&(
            "STEAM_COMPAT_DATA_PATH".to_owned(),
            Some("/lib/steamapps/compatdata/489830".to_owned())
        )));
        assert!(env.contains(&(
            "STEAM_COMPAT_LIBRARY_PATHS".to_owned(),
            Some("/lib/steamapps".to_owned())
        )));
        assert!(env.contains(&(
            "STEAM_COMPAT_MOUNTS".to_owned(),
            Some("/games/Skyrim:/app/views/7".to_owned())
        )));
        assert!(env.contains(&("SteamOverlayGameId".to_owned(), Some("489830".to_owned()))));
        assert!(env.contains(&(
            "PATH".to_owned(),
            Some("/usr/local/bin:/usr/bin:/bin".to_owned())
        )));
        assert!(env.contains(&(
            "WINEDLLOVERRIDES".to_owned(),
            Some("dinput8=n,b".to_owned())
        )));
        assert_eq!(
            format_wine_dll_overrides(
                Some("dxgi=n,b;dinput8=b"),
                &[("dinput8".to_owned(), "native,builtin".to_owned())],
            ),
            Some("dxgi=n,b;dinput8=n,b".to_owned())
        );
        assert!(
            !args.iter().any(|arg| arg == "/bin/sh" || arg == "-c"),
            "the route never constructs a shell command"
        );
    }

    #[test]
    fn manifest_round_trip_shape_is_stable() {
        let entry = ManifestEntry {
            path: b"root/Data/a".to_vec(),
            len: 3,
            mtime: 7,
            mtime_nsec: 9,
            dev: 1,
            ino: 2,
        };
        assert_eq!(entry.path, b"root/Data/a");
    }

    #[test]
    fn overlay_target_resolves_data_and_game_root() {
        let plan = ViewPlan {
            game_root: PathBuf::from("/games/Skyrim"),
            data_name: "Data".to_owned(),
            working_directory: PathBuf::from("/games/Skyrim"),
            executable: PathBuf::from("/games/Skyrim/SkyrimSE.exe"),
            executable_is_native: false,
            view_root: PathBuf::from("/app/views/7"),
            output_directory: PathBuf::from("/app/output"),
            settings: Vec::new(),
            overlay: Vec::new(),
            wine_dll_overrides: Vec::new(),
            native_launch_wrappers: Vec::new(),
            launch_args: Vec::new(),
        };
        let data_overlay = OverlayFile {
            root: OverlayRoot::Data,
            source: PathBuf::from("/app/mods/1/example.esp"),
            relative: "example.esp".to_owned(),
            len: 1,
            sha256: [0; 32],
        };
        let game_overlay = OverlayFile {
            root: OverlayRoot::GameRoot,
            source: PathBuf::from("/app/mods/1/dinput8.dll"),
            relative: "dinput8.dll".to_owned(),
            len: 1,
            sha256: [0; 32],
        };
        assert_eq!(
            overlay_target(&plan, &data_overlay).unwrap(),
            PathBuf::from("/games/Skyrim/Data/example.esp")
        );
        assert_eq!(
            overlay_target(&plan, &game_overlay).unwrap(),
            PathBuf::from("/games/Skyrim/dinput8.dll")
        );
    }
}
