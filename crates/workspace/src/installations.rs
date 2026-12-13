//! Installation registration, scanning and import staging.

use std::collections::BTreeMap;
use std::fs;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use marduk_archive::{M1_ZIP_LIMITS, admit_archive_file};
use marduk_core::deployment::{OperationId, OperationKind, OperationStatus, Phase};
use marduk_core::ids::{MemberId, ProfileId};
use marduk_core::import::{
    BeginImport, ImportError, ImportId, ImportMapping, ImportTarget, NamedProfile, PreparedImport,
    SelectiveMapping,
};
use marduk_core::recovery::{
    BackupRef, BackupSlot, Journal, PreparedStep, StepDirection, StepRecord,
};
use marduk_core::root_identity::{GameLayout, RootIdentity};
use marduk_core::targets::RelativePath;
#[cfg_attr(
    not(all(test, any(target_os = "linux", windows))),
    allow(unused_imports)
)]
use marduk_games::{DEFAULT_GAME_KEY, DeployCapability, Title, titles};
use marduk_platform::steam::{SteamInstall, SteamIssue, SteamIssueKind, scan_libraries};
use marduk_storage::library::{QuarantineReason, ReconcileReport};
use marduk_storage::operation_journal::SelectedInstallation;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::selection;
use super::{
    Availability, Blocker, Code, Direction, ImportApplyArgs, InstallationCandidate,
    InstallationIssue, InstallationScan, Kind, ListedInstallation, Member, Operation,
    OperationArgs, Prepared, Purpose, QuarantinedLeftover, Reconciliation, ReconfigureKind,
    ReconfigureManifest, ReconfigurePreview, ReconfigureResult, ReinstallPreviewArgs, Retained,
    RetainedFile, Role, ScanIssueKind, Selection, SelectionId, Slot, Snapshot, Source, Target,
    WireError, Workspace, decimal, deploy_error, hex, import_error, io_error, label, parse_id,
    parse_revision, root_error,
};

#[cfg(all(test, any(target_os = "linux", windows)))]
mod p3_tests;
#[cfg(all(test, any(target_os = "linux", windows)))]
mod p3_witness_tests;

/// One reviewed installation change. `at` is the recorded binding revision the
/// client last read; a changed row or destination identity is `StalePlan`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReconfigurePreviewArgs {
    pub installation_id: String,
    pub at: String,
    pub destination: ReconfigureDestinationArgs,
}

impl ReconfigurePreviewArgs {
    pub(crate) fn destination(&self) -> Result<(ReconfigureKind, Selection), WireError> {
        let selection = self.destination.selection()?;
        Ok((self.destination.kind(), selection))
    }
}

/// The destination for a reviewed installation change.
#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ReconfigureDestinationArgs {
    Rebind {
        #[serde(default)]
        game_dir: Option<String>,
        #[serde(default)]
        selection_id: Option<String>,
    },
    Relocate {
        #[serde(default)]
        game_dir: Option<String>,
        #[serde(default)]
        selection_id: Option<String>,
    },
    Replace {
        selection_id: String,
    },
}

impl ReconfigureDestinationArgs {
    fn kind(&self) -> ReconfigureKind {
        match self {
            Self::Rebind { .. } => ReconfigureKind::Rebind,
            Self::Relocate { .. } => ReconfigureKind::Relocate,
            Self::Replace { .. } => ReconfigureKind::Replace,
        }
    }

    fn selection(&self) -> Result<Selection, WireError> {
        let (game_dir, selection_id) = match self {
            Self::Rebind {
                game_dir,
                selection_id,
            }
            | Self::Relocate {
                game_dir,
                selection_id,
            } => (game_dir.as_deref(), selection_id.as_deref()),
            Self::Replace { selection_id } => {
                return Ok(Selection::Desktop(SelectionId::parse(selection_id)?));
            }
        };
        // A rebind names an existing installation, so its handle is bound by a
        // picker. A relocation target does not exist yet, so its handle names
        // one absent path and binds no identity.
        selection::from_arguments(game_dir, selection_id)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ReconfigureApplyArgs {
    pub installation_id: String,
    pub plan_id: String,
}

/// One reviewed installation change, held in memory until Apply.
pub(crate) struct ReconfigurePlan {
    id: u64,
    installation_id: u64,
    revision: [u8; 32],
    kind: ReconfigureKind,
    game_key: String,
    destination: ReconfigureTarget,
    manifest: Option<ReviewedManifest>,
}

enum ReconfigureTarget {
    Existing {
        locator: PathBuf,
        installation: RootIdentity,
        data: RootIdentity,
    },
    Replace {
        locator: PathBuf,
        installation: RootIdentity,
        data: RootIdentity,
        steam: Option<(PathBuf, u32)>,
    },
    New {
        locator: PathBuf,
        parent: RootIdentity,
    },
}

/// The exact source tree a relocation reviewed, in path order.
#[derive(Clone, PartialEq, Eq)]
struct ReviewedManifest {
    /// The source root's reviewed mode, applied to the destination root. Zero
    /// where the platform has no POSIX modes.
    root_mode: u32,
    entries: Vec<ManifestEntry>,
    directories: Vec<ManifestDirectory>,
    files: usize,
    bytes: u64,
    sha256: [u8; 32],
}

#[derive(Clone, PartialEq, Eq)]
struct ManifestEntry {
    /// The exact source spelling. A name is a component, never a path string,
    /// so a literal backslash on Linux stays part of the file name.
    relative: PathBuf,
    key: String,
    len: u64,
    sha256: [u8; 32],
    /// The reviewed permission mode. Zero where the platform has no POSIX
    /// modes; the copy still relies on the platform's own metadata copy.
    mode: u32,
}

#[derive(Clone, PartialEq, Eq)]
struct ManifestDirectory {
    relative: PathBuf,
    key: String,
    mode: u32,
}

impl ReviewedManifest {
    fn dto(&self) -> ReconfigureManifest {
        ReconfigureManifest {
            files: self.files,
            bytes: self.bytes,
            sha256: hex(&self.sha256),
        }
    }
}

pub(crate) fn active_deployment_refusal() -> WireError {
    WireError::with_message(
        Code::ActiveDeployment,
        "this installation has an active deployment; use Recorded Restore, then retry the configuration change",
    )
}

pub(crate) fn recovery_refusal() -> WireError {
    WireError::with_message(
        Code::Busy,
        "this installation has unfinished recovery; use Recover for the recorded operation, then retry",
    )
}

fn launch_refusal() -> WireError {
    WireError::with_message(
        Code::Busy,
        "this installation has an unresolved launch; finish or discard it, then retry",
    )
}

/// The recorded root must be gone or hold different identities before a moved
/// folder may replace it. A root that still reopens as its recorded pair is a
/// rebind, and a reopen that fails for another reason is not evidence of a
/// move. `TargetUnavailable` covers both an unreadable source and a root that
/// still binds.
fn require_unavailable_source(
    selected: &SelectedInstallation,
    game: &Title,
) -> Result<(), WireError> {
    match marduk_platform::probe_installation_move(
        &selected.locator,
        game.layout(),
        &selected.installation,
        &selected.data,
    ) {
        marduk_platform::SourceMove::Moved => Ok(()),
        marduk_platform::SourceMove::StillBound => Err(WireError::with_message(
            Code::TargetUnavailable,
            "the recorded installation still binds; use Path to rebind it instead of replacing it",
        )),
        marduk_platform::SourceMove::Unverifiable => Err(WireError::with_message(
            Code::TargetUnavailable,
            "the recorded installation could not be proved moved; no replacement was published",
        )),
    }
}

fn reconfigure_publish_error(error: marduk_core::deployment::DeployError) -> WireError {
    match error {
        marduk_core::deployment::DeployError::ActiveDeployment => active_deployment_refusal(),
        marduk_core::deployment::DeployError::Busy => recovery_refusal(),
        other => deploy_error(other),
    }
}

fn copy_error(error: marduk_platform::effects::CopyError) -> WireError {
    use marduk_platform::effects::CopyError;
    match error {
        CopyError::DestinationExists => WireError::new(Code::TargetCollision),
        CopyError::TargetUnavailable => WireError::new(Code::StalePlan),
        CopyError::Unsupported(_) => WireError::new(Code::UnsupportedTarget),
        CopyError::Sharing | CopyError::Io => WireError::new(Code::Io),
    }
}

/// The reviewed new location must be absent and its parent must be an ordinary
/// directory whose identity the plan can bind. A parent that is the source
/// installation/data directory, and any destination equal to or inside the
/// source, is refused before a write.
fn resolve_relocation_target(
    path: &Path,
    selected: &SelectedInstallation,
) -> Result<(PathBuf, RootIdentity), WireError> {
    if path
        .components()
        .any(|component| component == std::path::Component::ParentDir)
    {
        return Err(WireError::new(Code::InvalidPath));
    }
    let locator = std::path::absolute(path).map_err(|_| WireError::new(Code::InvalidPath))?;
    if locator.starts_with(&selected.locator) || selected.locator.starts_with(&locator) {
        return Err(WireError::new(Code::InvalidPath));
    }
    match fs::symlink_metadata(&locator) {
        Ok(_) => return Err(WireError::new(Code::TargetCollision)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return Err(WireError::new(Code::Io)),
    }
    let parent = locator
        .parent()
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    if locator
        .file_name()
        .and_then(|name| name.to_str())
        .is_none_or(str::is_empty)
    {
        return Err(WireError::new(Code::InvalidPath));
    }
    // A redirected or missing parent is not a location the plan can bind.
    let identity = marduk_platform::effects::directory_identity(parent)
        .map_err(|_| WireError::new(Code::InvalidPath))?;
    if identity == selected.installation || identity == selected.data {
        return Err(WireError::new(Code::InvalidPath));
    }
    // A path-redirected parent can carry the source's real directory without
    // sharing its bound identity (Windows reparse points). Compare the real
    // spelling too; on Linux the identity walk above already refuses links.
    let real_parent = fs::canonicalize(parent).map_err(|_| WireError::new(Code::InvalidPath))?;
    let real_source =
        fs::canonicalize(&selected.locator).map_err(|_| WireError::new(Code::TargetUnavailable))?;
    if real_parent.starts_with(&real_source) {
        return Err(WireError::new(Code::InvalidPath));
    }
    Ok((locator, identity))
}

/// Every regular file and directory below `root`, in stable key order. The
/// deployment owner marker and any link or special object are never part of a
/// relocation.
fn reviewed_manifest(root: &Path) -> Result<ReviewedManifest, WireError> {
    let root_mode =
        permission_mode(&fs::symlink_metadata(root).map_err(|_| WireError::new(Code::Io))?);
    let mut entries = Vec::new();
    let mut directories = Vec::new();
    collect_manifest(Path::new(""), root, &mut entries, &mut directories)?;
    entries.sort_by(|left, right| left.key.cmp(&right.key));
    directories.sort_by(|left, right| left.key.cmp(&right.key));
    let files = entries.len();
    let bytes = entries.iter().map(|entry| entry.len).sum();
    let sha256 = manifest_digest(root_mode, &entries, &directories);
    Ok(ReviewedManifest {
        root_mode,
        entries,
        directories,
        files,
        bytes,
        sha256,
    })
}

fn collect_manifest(
    prefix: &Path,
    directory: &Path,
    entries: &mut Vec<ManifestEntry>,
    directories: &mut Vec<ManifestDirectory>,
) -> Result<(), WireError> {
    let mut children = fs::read_dir(directory)
        .map_err(|_| WireError::new(Code::Io))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| WireError::new(Code::Io))?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let name = child.file_name();
        let Some(name) = name.to_str() else {
            return Err(WireError::new(Code::InvalidPath));
        };
        if prefix.as_os_str().is_empty() && name == marduk_platform::DEPLOYMENT_MARKER {
            continue;
        }
        let relative = prefix.join(name);
        let key = manifest_key(&relative);
        let path = child.path();
        let metadata = fs::symlink_metadata(&path).map_err(|_| WireError::new(Code::Io))?;
        if metadata.file_type().is_symlink() {
            return Err(WireError::new(Code::UnsupportedTarget));
        }
        if metadata.is_dir() {
            directories.push(ManifestDirectory {
                relative: relative.clone(),
                key,
                mode: permission_mode(&metadata),
            });
            collect_manifest(&relative, &path, entries, directories)?;
        } else if metadata.is_file() {
            let (len, sha256) = file_digest(&path)?;
            entries.push(ManifestEntry {
                relative,
                key,
                len,
                sha256,
                mode: permission_mode(&metadata),
            });
        } else {
            return Err(WireError::new(Code::UnsupportedTarget));
        }
    }
    Ok(())
}

/// A slash-joined display key built from path components. It never reparses a
/// name, so a Linux backslash remains one file name rather than a separator.
fn manifest_key(relative: &Path) -> String {
    relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn file_digest(path: &Path) -> Result<(u64, [u8; 32]), WireError> {
    let mut file = File::open(path).map_err(|_| WireError::new(Code::Io))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut len = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|_| WireError::new(Code::Io))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        len += read as u64;
    }
    Ok((len, hasher.finalize().into()))
}

fn manifest_digest(
    root_mode: u32,
    entries: &[ManifestEntry],
    directories: &[ManifestDirectory],
) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"marduk.installation.manifest.v3\0");
    hasher.update(root_mode.to_le_bytes());
    for entry in entries {
        hasher.update([b'f']);
        hasher.update((entry.key.len() as u64).to_le_bytes());
        hasher.update(entry.key.as_bytes());
        hasher.update(entry.len.to_le_bytes());
        hasher.update(entry.sha256);
        hasher.update(entry.mode.to_le_bytes());
    }
    for directory in directories {
        hasher.update([b'd']);
        hasher.update((directory.key.len() as u64).to_le_bytes());
        hasher.update(directory.key.as_bytes());
        hasher.update(directory.mode.to_le_bytes());
    }
    hasher.finalize().into()
}

/// The permission bits a relocation must reproduce. Windows has no POSIX
/// modes; its file metadata copy lives in [`marduk_platform::effects::copy_file`],
/// and directories keep the platform defaults.
#[cfg(unix)]
fn permission_mode(metadata: &fs::Metadata) -> u32 {
    use std::os::unix::fs::MetadataExt;
    metadata.mode() & 0o7777
}

#[cfg(not(unix))]
fn permission_mode(_metadata: &fs::Metadata) -> u32 {
    0
}

/// Set an exact mode on a directory the copy owns. A mode the filesystem
/// refuses is an unrepresentable reviewed tree, never a widened destination.
#[cfg(unix)]
fn set_directory_mode(path: &Path, mode: u32) -> Result<(), WireError> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|_| WireError::new(Code::UnsupportedTarget))
}

#[cfg(not(unix))]
fn set_directory_mode(_path: &Path, _mode: u32) -> Result<(), WireError> {
    Ok(())
}

/// Create the relocation root with owner-only access from the first syscall, so
/// a copied tree is never briefly readable through a umask-derived mode. The
/// reviewed final root mode is applied after the verified copy.
fn create_destination_root(path: &Path) -> Result<(), WireError> {
    #[cfg(unix)]
    let created = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(path)
    };
    #[cfg(not(unix))]
    let created = fs::create_dir(path);
    created.map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => WireError::new(Code::TargetCollision),
        _ => WireError::new(Code::Io),
    })?;
    // The copy promises exactly owner-only access. A filesystem or a
    // restrictive umask that yields any other mode (a partial `0300`, a
    // widened `0755`) must not expose or later publish that root. Nothing has
    // been written yet, so the empty root is safe to remove.
    #[cfg(unix)]
    {
        let actual = fs::symlink_metadata(path).map_err(|_| {
            let _ = fs::remove_dir(path);
            WireError::new(Code::Io)
        })?;
        let mode = permission_mode(&actual);
        if mode != 0o700 {
            let _ = fs::remove_dir(path);
            return Err(WireError::with_message(
                Code::UnsupportedTarget,
                format!(
                    "the destination root is not an exact owner-only 0700 directory (found {mode:04o}); the filesystem or umask does not preserve the relocation permissions"
                ),
            ));
        }
    }
    Ok(())
}

/// Best-effort removal of a destination this call created and never adopted.
/// Owner write and search are restored first, because the reviewed modes may
/// have made a directory read-only; a failure is ignored and leaves the
/// unadopted tree for the next collision check.
fn remove_unadopted_tree(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fn make_owner_writable(path: &Path) {
            let Ok(metadata) = fs::symlink_metadata(path) else {
                return;
            };
            if !metadata.is_dir() {
                return;
            }
            let mode = metadata.permissions().mode() & 0o7777;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode | 0o700));
            if let Ok(children) = fs::read_dir(path) {
                for child in children.flatten() {
                    make_owner_writable(&child.path());
                }
            }
        }
        make_owner_writable(path);
    }
    let _ = fs::remove_dir_all(path);
}

/// Copy one reviewed file at a time without following links, then prove the
/// destination tree is exactly the reviewed manifest. Directory modes are
/// applied after the files exist, deepest first, because a reviewed directory
/// may be read-only. The root mode is reproduced too, and a tree whose modes
/// cannot be reproduced is refused. A failure leaves the partial destination
/// unadopted and the source untouched.
fn copy_reviewed_tree(
    source: &Path,
    destination: &Path,
    manifest: &ReviewedManifest,
) -> Result<(), WireError> {
    for directory in &manifest.directories {
        let path = destination.join(&directory.relative);
        fs::create_dir_all(&path).map_err(|_| WireError::new(Code::Io))?;
        // Keep the owner able to place the remaining entries; the reviewed mode
        // is applied once the tree is complete.
        set_directory_mode(&path, directory.mode | 0o700)?;
    }
    for entry in &manifest.entries {
        let from = source.join(&entry.relative);
        let to = destination.join(&entry.relative);
        let (len, sha256) = marduk_platform::effects::copy_file(&from, &to).map_err(copy_error)?;
        if len != entry.len || sha256 != entry.sha256 {
            return Err(WireError::new(Code::StalePlan));
        }
    }
    for directory in manifest.directories.iter().rev() {
        set_directory_mode(&destination.join(&directory.relative), directory.mode)?;
    }
    set_directory_mode(destination, manifest.root_mode)?;
    // The manifest equality is the mode proof: every file and directory mode,
    // including the root, was read from the destination and compared with the
    // reviewed one.
    if reviewed_manifest(destination)? != *manifest {
        return Err(WireError::new(Code::StalePlan));
    }
    sync_tree(destination)?;
    Ok(())
}

fn sync_tree(directory: &Path) -> Result<(), WireError> {
    let mut children = fs::read_dir(directory)
        .map_err(|_| WireError::new(Code::Io))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| WireError::new(Code::Io))?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        if fs::symlink_metadata(child.path())
            .map_err(|_| WireError::new(Code::Io))?
            .is_dir()
        {
            sync_tree(&child.path())?;
        }
    }
    marduk_platform::effects::sync_directory(directory).map_err(|_| WireError::new(Code::Io))
}

impl Workspace {
    pub(crate) fn setup(
        &mut self,
        selection: Selection,
        steam_library: Option<&Path>,
        game_key: Option<&str>,
    ) -> Result<SelectedInstallation, WireError> {
        self.setup_as(Purpose::Installation, selection, steam_library, game_key)
    }

    /// The shared registration path. The purpose decides which picker may have
    /// minted the handle: ordinary setup never accepts a config registration
    /// handle, and the config wrapper never accepts an unrelated pick.
    pub(crate) fn setup_as(
        &mut self,
        purpose: Purpose,
        selection: Selection,
        steam_library: Option<&Path>,
        game_key: Option<&str>,
    ) -> Result<SelectedInstallation, WireError> {
        if purpose != Purpose::Installation && !matches!(selection, Selection::Desktop(_)) {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let (path, picked) = match selection {
            Selection::CliPath(path) => (path, None),
            Selection::Desktop(id) => match self.selections.take(id, purpose)? {
                Source::Installation(picked) => (picked.path.clone(), Some(picked)),
                Source::Archive(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                    return Err(WireError::new(Code::InvalidRequest));
                }
            },
        };
        if purpose == Purpose::ConfigInstallation
            && picked.as_ref().is_none_or(|picked| {
                self.game(&picked.game_key).map_or(true, |title| {
                    !matches!(title.deploy(), DeployCapability::Config(_))
                })
            })
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        // A handle is bound to the title whose layout proved it. An explicit
        // client key may only confirm that title; it can never retarget the
        // handle, and a mismatch registers nothing.
        if purpose == Purpose::Installation
            && let (Some(requested), Some(picked)) = (game_key, picked.as_ref())
            && picked.game_key != requested
        {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        if path.as_os_str().is_empty() {
            return Err(WireError::new(Code::InvalidRequest));
        }
        // The locator is durable, so resolve it once and use that exact path
        // for both the bind and the journal record. A relative path must never
        // become the stored location.
        let selection =
            std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let game_key = picked.as_ref().map_or_else(
            || game_key.unwrap_or(DEFAULT_GAME_KEY).to_owned(),
            |picked| picked.game_key.clone(),
        );
        // Ordinary setup registers compiled titles and user `<app-data>/games`
        // catalogue titles. A pinned definition carries its own digest and must
        // go through `setup_with_definition`, or a deployment would skip drift checks.
        let game = self.selectable_game(&game_key)?;
        let binding =
            marduk_platform::bind_installation(&selection, game.layout()).map_err(root_error)?;
        let (installation, data) = binding.identities();
        if picked
            .as_ref()
            .is_some_and(|picked| picked.installation != *installation || picked.data != *data)
        {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let steam = match (picked.as_ref(), steam_library) {
            (Some(picked), _) => picked.steam.clone(),
            (None, Some(library)) => Some(verify_steam_library(
                library,
                installation,
                game.steam_app_ids(),
            )?),
            (None, None) => None,
        };
        // A title that declares no manual store is registered only from a
        // matching store-verified selection; a bare path is not edition proof.
        if steam.is_none() && !game.admits_manual_selection() {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = match steam.as_ref() {
            Some((steamapps, app_id)) => self.journal.select_verified_steam_installation(
                &selection,
                &game_key,
                (steamapps, *app_id),
                installation,
                data,
                binding.data_directory(),
            ),
            None => self.journal.select_verified_game_installation(
                &selection,
                &game_key,
                None,
                installation,
                data,
                binding.data_directory(),
            ),
        }
        .map_err(deploy_error)?;
        self.selection_changed(previous.as_ref(), &selected);
        self.ensure_default_profile(&selected)?;
        Ok(selected)
    }

    /// Report Steam's read-only observations and mint one-use handles for the
    /// candidates that bind as this game. Nothing is registered or selected.
    pub(crate) fn scan_installations_at(
        &mut self,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        self.scan_installations_for(DEFAULT_GAME_KEY, client_roots)
    }

    /// The title-scoped scan. Unknown keys are refused before Steam is read.
    pub(crate) fn scan_installations_for(
        &mut self,
        game_key: &str,
        client_roots: &[PathBuf],
    ) -> Result<InstallationScan, WireError> {
        let game = self.game(game_key)?;
        let (admitted, issues) =
            scan_steam_installations(client_roots, game.layout(), game.steam_app_ids());
        // Two installs of one title would otherwise carry identical labels.
        // Name the library folder and the game folder, leaf names only, so the
        // picker can tell them apart without exposing a full path. Identical
        // leaf names in distinct roots (D:\SteamLibrary and E:\SteamLibrary)
        // still collide, so a duplicate base label gains an ordinal suffix
        // fixed by this scan's order.
        let mut counted = Vec::with_capacity(admitted.len());
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in admitted {
            let base = Self::candidate_label(game.display_name(), &entry.install);
            *counts.entry(base.clone()).or_default() += 1;
            counted.push((entry, base));
        }
        let mut ordinals: BTreeMap<String, usize> = BTreeMap::new();
        let mut candidates = Vec::with_capacity(counted.len());
        for (entry, base) in counted {
            let label = if counts[&base] > 1 {
                let ordinal = ordinals.entry(base.clone()).or_default();
                *ordinal += 1;
                format!("{base} ({ordinal})")
            } else {
                base
            };
            let selection_id = self.remember_steam_installation(game.key(), entry)?;
            candidates.push(InstallationCandidate {
                selection_id: selection_id.to_string(),
                game_key: game.key().to_owned(),
                label,
            });
        }
        let issues = issues
            .into_iter()
            .map(|issue| InstallationIssue {
                label: issue.path.display().to_string(),
                kind: match issue.kind {
                    SteamIssueKind::Unreadable => ScanIssueKind::Unreadable,
                    SteamIssueKind::InvalidMetadata => ScanIssueKind::InvalidMetadata,
                },
            })
            .collect();
        Ok(InstallationScan { candidates, issues })
    }

    /// A picker label that distinguishes two Steam installs of the same title
    /// without revealing the full library path.
    fn candidate_label(display_name: &str, install: &SteamInstall) -> String {
        let leaf = |path: &Path| {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
        };
        match (
            install.steamapps.parent().and_then(leaf),
            leaf(&install.root),
        ) {
            (Some(library), Some(folder)) => format!("{display_name} — {library} / {folder}"),
            _ => display_name.to_owned(),
        }
    }

    fn remember_steam_installation(
        &mut self,
        game_key: &str,
        entry: SteamAdmission,
    ) -> Result<SelectionId, WireError> {
        self.selections.insert_installation_for(
            game_key,
            entry.install.root,
            entry.installation,
            entry.data,
            Some((entry.install.steamapps, entry.install.app_id)),
        )
    }

    /// Every registration in stable id order. Availability is observed now and
    /// never persisted.
    pub(crate) fn list_installations(&mut self) -> Result<Vec<ListedInstallation>, WireError> {
        let records = self.journal.installations().map_err(deploy_error)?;
        let mut listed = Vec::with_capacity(records.len());
        for record in records {
            let game = self.game(&record.game_key)?;
            let target = match marduk_platform::reopen_installation(
                &record.locator,
                game.layout(),
                &record.installation,
                &record.data,
            ) {
                Ok(_) => Availability {
                    available: true,
                    blocker: None,
                },
                Err(error) => Availability {
                    available: false,
                    blocker: Some(root_error(error)),
                },
            };
            let settings = if marduk_games::features::ini::files(game.settings()).is_none() {
                Availability {
                    available: false,
                    blocker: Some(WireError::with_message(
                        Code::UnsupportedTarget,
                        "the selected title has no INI settings route",
                    )),
                }
            } else {
                match record
                    .steamapps
                    .as_deref()
                    .zip(record.steam_app_id)
                    .filter(|_| crate::documents_ini(game))
                    .and_then(|(steamapps, app_id)| {
                        marduk_platform::steam::settings_paths(
                            steamapps,
                            app_id,
                            game.settings_directory(),
                        )
                    }) {
                    Some(_) => Availability {
                        available: true,
                        blocker: None,
                    },
                    None => Availability {
                        available: false,
                        blocker: Some(WireError::with_message(
                            Code::TargetUnavailable,
                            "settings paths are unavailable for this installation; re-register with the settings location",
                        )),
                    },
                }
            };
            listed.push(ListedInstallation {
                id: decimal(record.id),
                game_key: record.game_key,
                label: label(&record.locator),
                selected: record.selected,
                target,
                settings,
                revision: hex(&record.revision),
            });
        }
        Ok(listed)
    }

    /// Review one installation change against the exact recorded binding.
    ///
    /// A rebind must resolve to the same game/data identities as the record and
    /// never moves bytes. A relocation copies into a new owned destination and
    /// publishes the record last; the source stays usable until separate
    /// cleanup. Active deployment, unfinished recovery or an unresolved launch
    /// refuses with the recorded Restore/Recover step named.
    pub(crate) fn reconfigure_preview(
        &mut self,
        args: ReconfigurePreviewArgs,
    ) -> Result<ReconfigurePreview, WireError> {
        let installation_id = parse_id(&args.installation_id)?;
        let expected = *parse_revision(&args.at)?.as_bytes();
        let (kind, selection) = args.destination()?;
        let selected = self.installation(installation_id)?;
        let revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if revision != expected {
            return Err(WireError::new(Code::StalePlan));
        }
        self.reconfigure_work_state(installation_id, &selected)?;

        let game = self.game(&selected.game_key)?;
        let (destination, manifest) = match kind {
            ReconfigureKind::Rebind => {
                let (locator, installation, data) =
                    self.resolve_rebind_target(selection, &selected)?;
                (
                    ReconfigureTarget::Existing {
                        locator,
                        installation,
                        data,
                    },
                    None,
                )
            }
            ReconfigureKind::Relocate => {
                let path = match selection {
                    Selection::CliPath(path) => path,
                    Selection::Desktop(id) => match self.selections.take(id, Purpose::Relocate)? {
                        Source::Relocate(path) => path,
                        _ => return Err(WireError::new(Code::InvalidRequest)),
                    },
                };
                // A copied root no longer matches Steam's appmanifest, so a
                // Steam-managed installation is rebound (same physical root)
                // but never relocated.
                if selected.steamapps.is_some() {
                    return Err(WireError::with_message(
                        Code::UnsupportedTarget,
                        "a Steam-managed installation cannot be relocated; move it through Steam, then discover and add the new location",
                    ));
                }
                let (locator, parent) = resolve_relocation_target(&path, &selected)?;
                let source = marduk_platform::bind_installation(&selected.locator, game.layout())
                    .map_err(root_error)?;
                if source.identities() != (&selected.installation, &selected.data) {
                    return Err(WireError::new(Code::TargetUnavailable));
                }
                let manifest = reviewed_manifest(&selected.locator)?;
                (ReconfigureTarget::New { locator, parent }, Some(manifest))
            }
            ReconfigureKind::Replace => (
                self.resolve_replace_target(selection, &selected, game)?,
                None,
            ),
        };

        let destination_label = match &destination {
            ReconfigureTarget::Existing { locator, .. }
            | ReconfigureTarget::Replace { locator, .. }
            | ReconfigureTarget::New { locator, .. } => label(locator),
        };
        let id = self.plans.next_id();
        let plan = ReconfigurePlan {
            id,
            installation_id,
            revision,
            kind,
            game_key: selected.game_key.clone(),
            destination,
            manifest,
        };
        let preview = ReconfigurePreview {
            id: decimal(id),
            installation_id: decimal(installation_id),
            at: hex(&revision),
            kind,
            current_label: label(&selected.locator),
            destination_label,
            game_key: selected.game_key,
            manifest: plan.manifest.as_ref().map(ReviewedManifest::dto),
            source_kept: true,
        };
        self.reconfigure_plan = Some(plan);
        Ok(preview)
    }

    /// Apply the one reviewed installation change.
    pub(crate) fn reconfigure_apply(
        &mut self,
        args: ReconfigureApplyArgs,
    ) -> Result<ReconfigureResult, WireError> {
        let installation_id = parse_id(&args.installation_id)?;
        let plan_id = parse_id(&args.plan_id)?;
        let plan = match self.reconfigure_plan.take() {
            Some(plan) if plan.id == plan_id && plan.installation_id == installation_id => plan,
            _ => return Err(WireError::new(Code::StalePlan)),
        };
        let selected = self.installation(installation_id)?;
        let revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        if revision != plan.revision {
            return Err(WireError::new(Code::StalePlan));
        }
        if matches!(&plan.destination, ReconfigureTarget::New { .. }) {
            // The reviewed root mode is read before the work-state probe
            // reopens the source, so a widened or unreadable source refuses as
            // stale instead of surfacing another refusal or a traversal error.
            let manifest = plan
                .manifest
                .as_ref()
                .ok_or_else(|| WireError::new(Code::StalePlan))?;
            let current_root_mode = fs::symlink_metadata(&selected.locator)
                .map(|metadata| permission_mode(&metadata))
                .map_err(|_| WireError::new(Code::StalePlan))?;
            if current_root_mode != manifest.root_mode {
                return Err(WireError::new(Code::StalePlan));
            }
        }
        self.reconfigure_work_state(installation_id, &selected)?;
        let game = self.game(&plan.game_key)?;

        let (locator, installation, data, data_directory, steam) = match &plan.destination {
            ReconfigureTarget::Existing {
                locator,
                installation,
                data,
            } => {
                let current = marduk_platform::bind_installation(locator, game.layout())
                    .map_err(root_error)?;
                if current.identities() != (installation, data)
                    || current.identities() != (&selected.installation, &selected.data)
                {
                    return Err(WireError::new(Code::StalePlan));
                }
                (
                    locator.clone(),
                    installation.clone(),
                    data.clone(),
                    current.data_directory().map(str::to_owned),
                    selected.steamapps.clone().zip(selected.steam_app_id),
                )
            }
            ReconfigureTarget::Replace {
                locator,
                installation,
                data,
                steam,
            } => {
                // The reviewed destination is re-proved by binding it again;
                // an absent, replaced or relabelled root is a stale plan.
                let current = marduk_platform::bind_installation(locator, game.layout())
                    .map_err(|_| WireError::new(Code::StalePlan))?;
                if current.identities() != (installation, data) {
                    return Err(WireError::new(Code::StalePlan));
                }
                if current.identities() == (&selected.installation, &selected.data) {
                    return Err(WireError::new(Code::StalePlan));
                }
                self.require_vacant_destination(&current)?;
                // The source must still be absent or hold different identities:
                // a root that came back is a rebind now, and an unreadable root
                // is not proof of a move.
                match marduk_platform::probe_installation_move(
                    &selected.locator,
                    game.layout(),
                    &selected.installation,
                    &selected.data,
                ) {
                    marduk_platform::SourceMove::Moved => {}
                    marduk_platform::SourceMove::StillBound => {
                        return Err(WireError::new(Code::StalePlan));
                    }
                    marduk_platform::SourceMove::Unverifiable => {
                        return Err(WireError::new(Code::TargetUnavailable));
                    }
                }
                // A Steam row must still have a live manifest naming this exact
                // destination before the reviewed plan may publish it.
                if let Some((steamapps, app_id)) = steam {
                    let rechecked =
                        verify_steam_library(steamapps, installation, game.steam_app_ids())
                            .map_err(|_| WireError::new(Code::StalePlan))?;
                    if rechecked.0 != *steamapps || rechecked.1 != *app_id {
                        return Err(WireError::new(Code::StalePlan));
                    }
                }
                (
                    locator.clone(),
                    installation.clone(),
                    data.clone(),
                    current.data_directory().map(str::to_owned),
                    steam.clone(),
                )
            }
            ReconfigureTarget::New { locator, parent } => {
                let manifest = plan
                    .manifest
                    .as_ref()
                    .ok_or_else(|| WireError::new(Code::StalePlan))?;
                let source = marduk_platform::bind_installation(&selected.locator, game.layout())
                    .map_err(root_error)?;
                if source.identities() != (&selected.installation, &selected.data) {
                    return Err(WireError::new(Code::StalePlan));
                }
                if reviewed_manifest(&selected.locator)? != *manifest {
                    return Err(WireError::new(Code::StalePlan));
                }
                let parent_path = locator
                    .parent()
                    .ok_or_else(|| WireError::new(Code::InvalidPath))?;
                let parent_identity = marduk_platform::effects::directory_identity(parent_path)
                    .map_err(root_error)?;
                if &parent_identity != parent {
                    return Err(WireError::new(Code::StalePlan));
                }
                match fs::symlink_metadata(locator) {
                    Ok(_) => return Err(WireError::new(Code::TargetCollision)),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return Err(WireError::new(Code::Io)),
                }
                create_destination_root(locator)?;
                // A refusal after the destination exists must not leave an
                // unadopted tree behind; the reviewed source is untouched.
                if let Err(error) = copy_reviewed_tree(&selected.locator, locator, manifest) {
                    remove_unadopted_tree(locator);
                    return Err(error);
                }
                // Persist the new directory entry in its parent before the one
                // owning pointer can name it.
                if let Err(error) = marduk_platform::effects::sync_directory(parent_path) {
                    remove_unadopted_tree(locator);
                    return Err(WireError::with_message(
                        Code::Io,
                        format!(
                            "the relocated copy could not be published; the destination was removed: {error}"
                        ),
                    ));
                }
                if let Some(hook) = self.proof.before_reconfigure_publish {
                    hook();
                }
                let binding = match marduk_platform::bind_installation(locator, game.layout()) {
                    Ok(binding) => binding,
                    Err(error) => {
                        remove_unadopted_tree(locator);
                        return Err(root_error(error));
                    }
                };
                let (installation, data) = binding.identities();
                (
                    locator.clone(),
                    installation.clone(),
                    data.clone(),
                    binding.data_directory().map(str::to_owned),
                    selected.steamapps.clone().zip(selected.steam_app_id),
                )
            }
        };

        let published = self.journal.reconfigure_installation(
            installation_id,
            plan.revision,
            &locator,
            &installation,
            &data,
            data_directory.as_deref(),
            steam
                .as_ref()
                .map(|(steamapps, app_id)| (steamapps.as_path(), *app_id)),
        );
        if let Err(error) = published {
            // Only a destination this call created may be removed. A rebind's
            // locator is the user's existing game tree, never an unadopted copy.
            if matches!(&plan.destination, ReconfigureTarget::New { .. }) {
                // A journal write that never published leaves the destination
                // unadopted. A read that says the row already names it, or that
                // cannot be read, is kept: the journal may own it.
                let owned = self
                    .journal
                    .installation(installation_id)
                    .map(|row| {
                        row.is_some_and(|row| {
                            row.locator == locator && row.installation == installation
                        })
                    })
                    .unwrap_or(true);
                if !owned {
                    remove_unadopted_tree(&locator);
                }
            }
            return Err(reconfigure_publish_error(error));
        }
        let revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        Ok(ReconfigureResult {
            installation_id: decimal(installation_id),
            at: hex(&revision),
            kind: plan.kind,
            label: label(&locator),
            manifest: plan.manifest.as_ref().map(ReviewedManifest::dto),
            source_kept: true,
        })
    }

    pub(crate) fn reconfigure_work_state(
        &mut self,
        installation_id: u64,
        selected: &SelectedInstallation,
    ) -> Result<(), WireError> {
        if selected.active_generation.is_some() {
            return Err(active_deployment_refusal());
        }
        if selected.pending.is_some() {
            return Err(recovery_refusal());
        }
        if self.file_edit_error.is_some() {
            return Err(recovery_refusal());
        }
        if !self
            .catalog
            .pending_transfers(installation_id)
            .map_err(import_error)?
            .is_empty()
        {
            return Err(recovery_refusal());
        }
        if self
            .views
            .unresolved_for_installation(installation_id)
            .map_err(deploy_error)?
        {
            return Err(launch_refusal());
        }
        // Another catalog's marker owns the live root. Mirror deploy/launch and
        // name that owner; an unavailable recorded root is not a marker read.
        let game = self.game(&selected.game_key)?;
        if let Ok(binding) = marduk_platform::reopen_installation(
            &selected.locator,
            game.layout(),
            &selected.installation,
            &selected.data,
        ) {
            self.marker_owner(&binding)?;
        }
        Ok(())
    }

    /// Bind a moved Steam installation that replaces an unavailable
    /// registration. The recorded root must no longer bind its recorded pair,
    /// and the picked destination must bind as the same game with a matching
    /// live Steam manifest. Nothing is copied or removed.
    fn resolve_replace_target(
        &mut self,
        selection: Selection,
        selected: &SelectedInstallation,
        game: &Title,
    ) -> Result<ReconfigureTarget, WireError> {
        let (locator, picked) = match selection {
            Selection::CliPath(path) => (
                std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?,
                None,
            ),
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Installation)? {
                Source::Installation(picked) => {
                    if picked.game_key != selected.game_key {
                        return Err(WireError::new(Code::TargetUnavailable));
                    }
                    (picked.path.clone(), Some(picked))
                }
                Source::Archive(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                    return Err(WireError::new(Code::InvalidRequest));
                }
            },
        };
        let binding = marduk_platform::bind_installation(&locator, game.layout())
            .map_err(|_| WireError::new(Code::TargetUnavailable))?;
        let (installation, data) = binding.identities();
        if picked
            .as_ref()
            .is_some_and(|picked| picked.installation != *installation || picked.data != *data)
        {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        if *installation == selected.installation && *data == selected.data {
            // The same physical pair is a rebind, not a replacement.
            return Err(WireError::new(Code::TargetUnavailable));
        }
        require_unavailable_source(selected, game)?;
        self.require_vacant_destination(&binding)?;
        let steam = match selected.steamapps {
            Some(_) => {
                let library = locator
                    .parent()
                    .and_then(Path::parent)
                    .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
                Some(verify_steam_library(
                    library,
                    installation,
                    game.steam_app_ids(),
                )?)
            }
            None => None,
        };
        Ok(ReconfigureTarget::Replace {
            locator,
            installation: installation.clone(),
            data: data.clone(),
            steam,
        })
    }

    fn resolve_rebind_target(
        &mut self,
        selection: Selection,
        selected: &SelectedInstallation,
    ) -> Result<(PathBuf, RootIdentity, RootIdentity), WireError> {
        let game = self.game(&selected.game_key)?;
        let (locator, installation, data, cli_binding) = match selection {
            Selection::CliPath(path) => {
                let locator =
                    std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
                let binding = marduk_platform::bind_installation(&locator, game.layout())
                    .map_err(root_error)?;
                let (installation, data) = binding.identities();
                (locator, installation.clone(), data.clone(), Some(binding))
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Installation)? {
                Source::Installation(picked) => {
                    if picked.game_key != selected.game_key {
                        return Err(WireError::new(Code::TargetUnavailable));
                    }
                    let binding = marduk_platform::bind_installation(&picked.path, game.layout())
                        .map_err(root_error)?;
                    if binding.identities() != (&picked.installation, &picked.data) {
                        return Err(WireError::new(Code::TargetUnavailable));
                    }
                    self.marker_owner(&binding)?;
                    (picked.path, picked.installation, picked.data, None)
                }
                Source::Archive(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                    return Err(WireError::new(Code::InvalidRequest));
                }
            },
        };
        if installation != selected.installation || data != selected.data {
            return Err(WireError::new(Code::TargetUnavailable));
        }
        if let Some(binding) = &cli_binding {
            self.marker_owner(binding)?;
        }
        Ok((locator, installation, data))
    }

    /// Change only the selected registration. The record's files and journal
    /// are untouched even when its root is currently unavailable.
    pub(crate) fn select_installation(
        &mut self,
        id: u64,
    ) -> Result<SelectedInstallation, WireError> {
        let previous = self.journal.selected_installation().map_err(deploy_error)?;
        let selected = self
            .journal
            .select_installation(id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        self.selection_changed(previous.as_ref(), &selected);
        Ok(selected)
    }

    pub(crate) fn selection_changed(
        &mut self,
        before: Option<&SelectedInstallation>,
        after: &SelectedInstallation,
    ) {
        // Every selection change invalidates reviewed work bound to the old
        // selection, including a change away and back to the same row.
        self.selection_generation = self.selection_generation.wrapping_add(1);
        if before.map(|selected| selected.id) != Some(after.id) {
            self.content_plan = None;
            self.selections.discard(Purpose::Installation);
            self.selections.discard(Purpose::ConfigInstallation);
            self.selections.discard(Purpose::GameConfig);
            self.selections.discard(Purpose::ExternalProgram);
        }
    }

    pub(crate) fn import_preview(
        &mut self,
        selection: Selection,
        profile_id: String,
        at_revision: String,
        target: ImportTarget,
    ) -> Result<Prepared, WireError> {
        self.import_preview_for(selection, profile_id, at_revision, target, None)
    }

    pub(crate) fn import_preview_for(
        &mut self,
        selection: Selection,
        profile_id: String,
        at_revision: String,
        target: ImportTarget,
        override_behaviour: Option<(
            &dyn marduk_games::behaviour::GameBehaviour,
            &marduk_games::behaviour::SocketMeta<'_>,
            Option<&str>,
        )>,
    ) -> Result<Prepared, WireError> {
        let revision = parse_revision(&at_revision)?;
        let profile = ProfileId::new(parse_id(&profile_id)?);
        // The preview binds the profile the client is looking at; an import for
        // another installation's selection could never be applied.
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        // Validate the token and stage before consuming the picker handle, so a
        // refused preview leaves the selected file available.
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        // Lock and both documents are validated before consuming the handle.
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        let mut input = match selection {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                    return Err(WireError::new(Code::InvalidRequest));
                }
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target,
        };
        // The selected title maps the archive: a pinned definition keeps its
        // own data root, and a declared family policy may retarget admitted
        // entries.
        let owned;
        let (behaviour, socket, data_root) = match override_behaviour {
            Some((behaviour, socket, data_root)) => (behaviour, socket, data_root),
            None => {
                let (title, data_root) = self.selected_import_layout()?;
                owned = title.socket_meta();
                (title.behaviour(), &owned, data_root)
            }
        };
        let prepared = match peek_import_selection(&mut input, behaviour, socket, data_root) {
            ImportPeek::Selected { modinfos } => {
                let sha256 = super::installers::archive_sha(&mut input)?;
                self.catalog
                    .prepare_import_selected(input, plan, sha256, |entries| {
                        map_import_selected(entries, behaviour, socket, data_root, &modinfos)
                    })
            }
            ImportPeek::Mapped => self.catalog.prepare_import_mapped(input, plan, |entries| {
                map_import(entries, behaviour, socket, data_root)
            }),
        }
        .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    pub(crate) fn reinstall_preview(
        &mut self,
        args: ReinstallPreviewArgs,
    ) -> Result<Prepared, WireError> {
        let revision = parse_revision(&args.at)?;
        let profile = ProfileId::new(parse_id(&args.profile_id)?);
        let member = MemberId::new(parse_id(&args.member_id)?);
        if self.current_profile()? != profile {
            return Err(WireError::new(Code::StalePlan));
        }
        if !self.catalog.stage_available() {
            return Err(WireError::new(Code::StageUnavailable));
        }
        if self
            .catalog
            .profile_view(profile.get())
            .map_err(import_error)?
            .header
            .locked
        {
            return Err(WireError::new(Code::ProfileLocked));
        }
        if self.catalog.profile_token(profile).map_err(import_error)? != revision {
            return Err(WireError::new(Code::StalePlan));
        }
        self.catalog
            .ensure_member(profile, member.get())
            .map_err(import_error)?;
        let expected = self
            .catalog
            .member_import_digest(profile, member)
            .map_err(import_error)?;
        let mut input = match args.selection()? {
            Selection::CliPath(path) => {
                File::open(&path).map_err(|error| io_error("open the chosen archive", &error))?
            }
            Selection::Desktop(id) => match self.selections.take(id, Purpose::Archive)? {
                Source::Archive(file) => file,
                Source::Installation(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                    return Err(WireError::new(Code::InvalidRequest));
                }
            },
        };
        let plan = BeginImport {
            profile,
            expected_revision: revision,
            target: ImportTarget::Replace { member },
        };
        let (title, data_root) = self.selected_import_layout()?;
        let socket = title.socket_meta();
        let prepared =
            match peek_import_selection(&mut input, title.behaviour(), &socket, data_root) {
                ImportPeek::Selected { modinfos } => {
                    let sha256 = super::installers::archive_sha(&mut input)?;
                    if sha256 != expected {
                        return Err(import_error(ImportError::StageChanged));
                    }
                    self.catalog
                        .prepare_import_selected(input, plan, expected, |entries| {
                            map_import_selected(
                                entries,
                                title.behaviour(),
                                &socket,
                                data_root,
                                &modinfos,
                            )
                        })
                }
                ImportPeek::Mapped => {
                    self.catalog
                        .prepare_reinstall_mapped(input, plan, expected, |entries| {
                            map_import(entries, title.behaviour(), &socket, data_root)
                        })
                }
            }
            .map_err(import_error)?;
        Ok(prepared_dto(prepared))
    }

    pub(crate) fn import_apply(&mut self, args: ImportApplyArgs) -> Result<Snapshot, WireError> {
        let id = ImportId::try_from_u64(parse_id(&args.import_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        // Publication stays inside the app-owned library: the adapter re-observes
        // the staged bytes before the catalog records visible membership.
        let snapshot = self.catalog.publish_import(id).map_err(import_error)?;
        let names = self.catalog.import_result_names(id).map_err(import_error)?;
        Ok(snapshot_dto(NamedProfile { snapshot, names }))
    }

    pub(crate) fn operation(&mut self, args: OperationArgs) -> Result<Operation, WireError> {
        let id = OperationId::try_from_u64(parse_id(&args.operation_id)?)
            .map_err(|_| WireError::new(Code::InvalidRequest))?;
        let status = Journal::status(&mut self.journal, id)
            .map_err(deploy_error)?
            .ok_or_else(|| WireError::new(Code::UnknownOperation))?;
        self.recorded_operation(status)
    }

    /// Rebuild the client report for a recorded operation from the journal
    /// alone. Apply and a reconnected reader share this shape, so the retained
    /// receipt survives a lost response.
    pub(crate) fn recorded_operation(
        &mut self,
        status: OperationStatus,
    ) -> Result<Operation, WireError> {
        let id = status.id;
        let steps = self.journal.steps(id).unwrap_or_default();
        let receipts = retained_receipts(&status.retained, &steps, |step, at| {
            // Settings slots live beside their settings root. This read path
            // opens no settings binding, so reporting them is out of scope;
            // apply still reports them.
            if step.spec.target.target.root.is_settings()
                || step.spec.target.target.root.is_generated()
            {
                return None;
            }
            let path = marduk_storage::native_effects::retained_slot_path(&self.app_data, at)?;
            Some((Role::of(step.spec.target.target.root).ok()?, path))
        });
        let mut dto = operation(status);
        dto.retained_files = receipts;
        dto.captures = self.capture_views(id)?;
        Ok(dto)
    }
}

pub(crate) fn snapshot_dto(named: NamedProfile) -> Snapshot {
    let NamedProfile { snapshot, names } = named;
    let members = snapshot
        .members
        .into_iter()
        .map(|member| {
            let display_name = names
                .get(&member.id)
                .cloned()
                .unwrap_or_else(|| decimal(member.id.get()));
            Member {
                id: decimal(member.id.get()),
                mod_id: decimal(member.mod_id.get()),
                enabled: member.enabled,
                display_name,
            }
        })
        .collect();
    Snapshot {
        id: decimal(snapshot.id.get()),
        revision: snapshot.revision.to_hex(),
        members,
    }
}

fn prepared_dto(prepared: PreparedImport) -> Prepared {
    Prepared {
        id: decimal(prepared.id.get()),
        profile_id: decimal(prepared.profile.get()),
        expected_revision: prepared.expected_revision.to_hex(),
        archive_sha256: hex(&prepared.archive_sha256),
        files: prepared
            .files
            .into_iter()
            .map(|file| Target {
                role: Role::Data,
                path: file.relative.as_str().to_owned(),
            })
            .collect(),
        mapping: prepared.mapping,
    }
}

enum ValidatedImport {
    All {
        label: String,
        targets: Vec<RelativePath>,
    },
    Selective(SelectiveMapping),
}

const MAX_BUNDLE_MODINFO_BYTES: u64 = 64 * 1024;
const MAX_BUNDLE_MODINFOS: usize = 256;

enum ImportPeek {
    Mapped,
    Selected { modinfos: Vec<(String, Vec<u8>)> },
}

struct BoundedModinfoWriter {
    buf: Vec<u8>,
}

impl io::Write for BoundedModinfoWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if self.buf.len().saturating_add(data.len()) > MAX_BUNDLE_MODINFO_BYTES as usize {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "modinfo.ini exceeds cap",
            ));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Peek whether a valid plain archive yields any `ImportOutcome::ignored`
/// entries or a behaviour-recognized bundle so `import_preview` can route
/// selective imports through `prepare_import_selected` while keeping
/// `prepare_import_mapped` for full-archive imports and error paths. Always
/// rewinds `file` to offset 0.
fn peek_import_selection(
    file: &mut File,
    behaviour: &dyn marduk_games::behaviour::GameBehaviour,
    socket: &marduk_games::behaviour::SocketMeta<'_>,
    data_root: Option<&str>,
) -> ImportPeek {
    if file.seek(SeekFrom::Start(0)).is_err() {
        return ImportPeek::Mapped;
    }
    let Ok(mut admitted) = admit_archive_file(&mut *file, M1_ZIP_LIMITS) else {
        let _ = file.seek(SeekFrom::Start(0));
        return ImportPeek::Mapped;
    };
    let entries: Vec<RelativePath> = admitted
        .entries()
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let has_installer = marduk_archive::installers::detect_fomod_marker(&entries)
        .ok()
        .flatten()
        .is_some()
        || marduk_archive::installers::detect_bain(&entries)
            .ok()
            .flatten()
            .is_some();
    if has_installer {
        let _ = file.seek(SeekFrom::Start(0));
        return ImportPeek::Mapped;
    }

    if behaviour.supports_bundles() {
        let mut candidates = Vec::new();
        let mut bundle_aborted = false;
        for (idx, entry) in admitted.entries().iter().enumerate() {
            let path = entry.path.as_str();
            let (dir, filename) = path.rsplit_once('/').unwrap_or(("", path));
            if filename.eq_ignore_ascii_case("modinfo.ini") {
                if entry.uncompressed_len > MAX_BUNDLE_MODINFO_BYTES {
                    bundle_aborted = true;
                    break;
                }
                candidates.push((idx, dir.to_owned()));
            }
        }

        if !bundle_aborted && (2..=MAX_BUNDLE_MODINFOS).contains(&candidates.len()) {
            let mut modinfos = Vec::with_capacity(candidates.len());
            for (idx, dir) in candidates {
                let mut writer = BoundedModinfoWriter { buf: Vec::new() };
                if admitted
                    .copy_entry_within(idx, &mut writer, M1_ZIP_LIMITS.max_total_bytes)
                    .is_err()
                {
                    bundle_aborted = true;
                    break;
                }
                modinfos.push((dir, writer.buf));
            }
            if !bundle_aborted {
                let refs: Vec<(&str, &[u8])> = modinfos
                    .iter()
                    .map(|(dir, bytes)| (dir.as_str(), bytes.as_slice()))
                    .collect();
                if behaviour
                    .plan_bundle_import(socket, &entries, &refs, data_root)
                    .is_some()
                {
                    let _ = file.seek(SeekFrom::Start(0));
                    return ImportPeek::Selected { modinfos };
                }
            }
        }
    }

    let _ = file.seek(SeekFrom::Start(0));
    if behaviour
        .plan_import(socket, &entries, data_root)
        .is_ok_and(|outcome| !outcome.ignored.is_empty())
    {
        ImportPeek::Selected {
            modinfos: Vec::new(),
        }
    } else {
        ImportPeek::Mapped
    }
}

/// Validate a game behaviour's `ImportOutcome` alignment (`files` and
/// `ignored` partition `0..entries.len()` with zero missing or duplicate
/// indices) and check post-strip FOMOD and case-folded target collisions.
fn validate_import(
    entries: &[RelativePath],
    behaviour: &dyn marduk_games::behaviour::GameBehaviour,
    socket: &marduk_games::behaviour::SocketMeta<'_>,
    data_root: Option<&str>,
    modinfos: &[(String, Vec<u8>)],
) -> Result<ValidatedImport, ImportError> {
    // A recognized installer format is a separate session route. It never
    // becomes a plain import by falling through the layout mapper.
    if marduk_archive::installers::detect_fomod_marker(entries)
        .map_err(|_| ImportError::UnsupportedInstaller)?
        .is_some()
        || marduk_archive::installers::detect_bain(entries)
            .map_err(|_| ImportError::UnsupportedInstaller)?
            .is_some()
    {
        return Err(ImportError::UnsupportedInstaller);
    }
    use marduk_games::features::layout::LayoutError;
    let outcome = if !modinfos.is_empty() {
        let refs: Vec<(&str, &[u8])> = modinfos
            .iter()
            .map(|(dir, bytes)| (dir.as_str(), bytes.as_slice()))
            .collect();
        match behaviour.plan_bundle_import(socket, entries, &refs, data_root) {
            Some(result) => result,
            None => behaviour.plan_import(socket, entries, data_root),
        }
    } else {
        behaviour.plan_import(socket, entries, data_root)
    }
    .map_err(|error| match error {
        LayoutError::InvalidPath => ImportError::InvalidPath,
        LayoutError::UnsupportedInstaller => ImportError::UnsupportedInstaller,
    })?;

    let entry_count = entries.len();
    let mut seen = vec![false; entry_count];
    let mut ignored = outcome.ignored;
    ignored.sort_unstable();
    for &index in &ignored {
        if index >= entry_count || seen[index] {
            return Err(ImportError::InvalidPath);
        }
        seen[index] = true;
    }
    let mut files = outcome.files;
    for file in &files {
        if file.source >= entry_count || seen[file.source] {
            return Err(ImportError::InvalidPath);
        }
        seen[file.source] = true;
    }
    if !seen.into_iter().all(|covered| covered) {
        return Err(ImportError::InvalidPath);
    }

    files.sort_by_key(|file| file.source);
    let kept_targets: Vec<RelativePath> = files.iter().map(|file| file.target.clone()).collect();
    if marduk_archive::installers::detect_fomod_marker(&kept_targets)
        .map_err(|_| ImportError::UnsupportedInstaller)?
        .is_some()
    {
        return Err(ImportError::UnsupportedInstaller);
    }
    marduk_core::targets::portable_name_conflict(
        kept_targets
            .iter()
            .enumerate()
            .map(|(index, target)| (index, target.as_str(), false)),
    )
    .map_err(|_| ImportError::InvalidPath)?;

    let label = outcome.mapping.as_str().to_owned();
    if ignored.is_empty() {
        Ok(ValidatedImport::All {
            label,
            targets: kept_targets,
        })
    } else {
        let mut targets_by_entry = vec![Vec::new(); entry_count];
        for file in files {
            targets_by_entry[file.source] = vec![file.target];
        }
        Ok(ValidatedImport::Selective(SelectiveMapping {
            label,
            targets_by_entry,
        }))
    }
}

/// The game-owned layout rules, expressed as the adapter-neutral mapping the
/// staging seam consumes when no entries are ignored.
fn map_import(
    entries: &[RelativePath],
    behaviour: &dyn marduk_games::behaviour::GameBehaviour,
    socket: &marduk_games::behaviour::SocketMeta<'_>,
    data_root: Option<&str>,
) -> Result<ImportMapping, ImportError> {
    match validate_import(entries, behaviour, socket, data_root, &[])? {
        ValidatedImport::All { label, targets } => Ok(ImportMapping { label, targets }),
        ValidatedImport::Selective(_) => Err(ImportError::StalePlan),
    }
}

/// Selective layout mapping used when `ImportOutcome::ignored` drops entries.
fn map_import_selected(
    entries: &[RelativePath],
    behaviour: &dyn marduk_games::behaviour::GameBehaviour,
    socket: &marduk_games::behaviour::SocketMeta<'_>,
    data_root: Option<&str>,
    modinfos: &[(String, Vec<u8>)],
) -> Result<SelectiveMapping, ImportError> {
    match validate_import(entries, behaviour, socket, data_root, modinfos)? {
        ValidatedImport::All { label, targets } => Ok(SelectiveMapping {
            label,
            targets_by_entry: targets.into_iter().map(|target| vec![target]).collect(),
        }),
        ValidatedImport::Selective(mapping) => Ok(mapping),
    }
}

pub(crate) fn reconciliation(report: ReconcileReport) -> Reconciliation {
    let quarantined: Vec<QuarantinedLeftover> = report
        .quarantined
        .into_iter()
        .map(|entry| QuarantinedLeftover {
            id: decimal(entry.id.get()),
            reason: quarantine_reason(entry.reason).to_owned(),
        })
        .collect();
    Reconciliation {
        quarantined_count: quarantined.len(),
        reclaimed: report
            .reclaimed
            .into_iter()
            .map(|id| decimal(id.get()))
            .collect(),
        quarantined,
    }
}

/// Stable reason tokens for the client contract.
fn quarantine_reason(reason: QuarantineReason) -> &'static str {
    reason.as_str()
}

pub(crate) fn operation(status: OperationStatus) -> Operation {
    Operation {
        id: decimal(status.id.get()),
        kind: match status.kind {
            OperationKind::Deploy => Kind::Deploy,
            OperationKind::Restore => Kind::Restore,
        },
        phase: phase(status.phase).to_owned(),
        generation_id: status.generation.map(|value| decimal(value.get())),
        blocker: status.blocker.map(|error| {
            let error = deploy_error(error);
            Blocker {
                code: error.code,
                detail: error.detail,
                message: error.message,
            }
        }),
        retained: status.retained.into_iter().filter_map(retained).collect(),
        retained_files: Vec::new(),
        captures: Vec::new(),
    }
}

/// One receipt row per retained slot: the role comes from the step that owns
/// the slot, the operation from the backup that owns the bytes, and `locate`
/// supplies its operation-owned location. A slot whose step or location is not
/// resolvable is not reported, so the caller never invents a path.
pub(crate) fn retained_receipts(
    retained: &[BackupRef],
    steps: &[StepRecord],
    mut locate: impl FnMut(&PreparedStep, BackupRef) -> Option<(Role, PathBuf)>,
) -> Vec<RetainedFile> {
    let mut files = Vec::new();
    for at in retained {
        let Some(row) = steps
            .iter()
            .find(|row| row.prepared.ordinal == at.ordinal())
        else {
            continue;
        };
        let step = match at.direction() {
            StepDirection::Forward => &row.prepared,
            StepDirection::Undo => match &row.undo {
                Some(undo) => undo,
                None => continue,
            },
        };
        let Some((role, path)) = locate(step, *at) else {
            continue;
        };
        files.push(RetainedFile {
            operation_id: decimal(at.operation().get()),
            ordinal: at.ordinal(),
            direction: direction_dto(at.direction()),
            slot: slot_dto(at.slot()),
            role,
            path: path.display().to_string(),
        });
    }
    files
}

pub(crate) fn retained(retained: BackupRef) -> Option<Retained> {
    Some(Retained {
        operation_id: decimal(retained.operation().get()),
        ordinal: retained.ordinal(),
        direction: direction_dto(retained.direction()),
        slot: slot_dto(retained.slot()),
    })
}

fn direction_dto(direction: StepDirection) -> Direction {
    match direction {
        StepDirection::Forward => Direction::Forward,
        StepDirection::Undo => Direction::Undo,
    }
}

fn slot_dto(slot: BackupSlot) -> Slot {
    match slot {
        BackupSlot::Original => Slot::Original,
        BackupSlot::Step => Slot::Step,
        BackupSlot::Displaced => Slot::Displaced,
        BackupSlot::AlternateDisplaced => Slot::Alternate,
        BackupSlot::StageDisplaced => Slot::Stage,
    }
}

fn phase(phase: Phase) -> &'static str {
    match phase {
        Phase::Preparing => "preparing",
        Phase::Prepared => "prepared",
        Phase::Applying => "applying",
        Phase::RollingBack => "rolling_back",
        Phase::Restoring => "restoring",
        Phase::Completed => "completed",
        Phase::RolledBack => "rolled_back",
        Phase::Cancelled => "cancelled",
    }
}

struct SteamAdmission {
    install: SteamInstall,
    installation: RootIdentity,
    data: RootIdentity,
}

fn scan_steam_installations(
    client_roots: &[PathBuf],
    layout: &GameLayout,
    app_ids: impl IntoIterator<Item = u32>,
) -> (Vec<SteamAdmission>, Vec<SteamIssue>) {
    let mut admitted = Vec::<SteamAdmission>::new();
    let mut issues = Vec::<SteamIssue>::new();
    for app_id in app_ids {
        let scan = scan_libraries(client_roots, app_id);
        // A malformed manifest for one declared id is reported and does not
        // discard candidates another id admitted.
        issues.extend(scan.issues);
        for install in scan.installs {
            if admitted.len() >= selection::MAX_SELECTIONS {
                continue;
            }
            let Ok(binding) = marduk_platform::bind_installation(&install.root, layout) else {
                continue;
            };
            let (installation, data) = binding.identities();
            if admitted
                .iter()
                .any(|entry| &entry.installation == installation && &entry.data == data)
            {
                continue;
            }
            admitted.push(SteamAdmission {
                install,
                installation: installation.clone(),
                data: data.clone(),
            });
        }
    }
    (admitted, issues)
}

/// Verify a user-named `steamapps` directory against the bound game root.
///
/// The library must already exist as an ordinary absolute directory. Its
/// manifest must name a game root with the same identity as the bound
/// installation, so a stale or unrelated library cannot be recorded.
fn verify_steam_library(
    steamapps: &Path,
    installation: &RootIdentity,
    app_ids: impl IntoIterator<Item = u32>,
) -> Result<(PathBuf, u32), WireError> {
    // Absolutize a relative spelling before any identity or scan check, the
    // same way the game path is resolved. A missing/mismatched manifest still
    // refuses below, and nothing is registered on refusal.
    let steamapps =
        std::path::absolute(steamapps).map_err(|_| WireError::new(Code::InvalidPath))?;
    // `directory_identity` opens every component without following a link, so a
    // redirected library or missing directory is refused here.
    let library_identity = marduk_platform::effects::directory_identity(&steamapps)
        .map_err(|_| WireError::new(Code::TargetUnavailable))?;
    let parent = steamapps
        .parent()
        .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    // The verified Steam reader owns manifest parsing. The parent is the client
    // root whose `steamapps` child is the user-named library. Every declared id
    // is scanned, and an id only admits when both its library and its game root
    // match this registration; a first id pointing at another install in the
    // same library must not stop the search.
    let mut install = None;
    for app_id in app_ids {
        let scan = marduk_platform::steam::scan_libraries(&[parent.to_path_buf()], app_id);
        if let Some(found) = scan.installs.into_iter().find(|install| {
            marduk_platform::effects::directory_identity(&install.steamapps)
                .is_ok_and(|identity| identity == library_identity)
                && marduk_platform::effects::directory_identity(&install.root)
                    .is_ok_and(|identity| identity == *installation)
        }) {
            install = Some(found);
            break;
        }
    }
    let install = install.ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
    Ok((install.steamapps, install.app_id))
}
