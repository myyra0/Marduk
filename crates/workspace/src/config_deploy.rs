//! Config review and publication. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::import::ImportError;
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::root_identity::{FileMetadata, Fingerprint, NativeIdentity, RootIdentity};
use marduk_games::{ConfigCounts, ConfigPlan, ConfigSpec, DeployCapability, GroundcoverSelection};
use marduk_platform::effects::{self, DocumentPublish};
use marduk_storage::operation_journal::{
    ConfigBinding, ConfigDocumentEvidence, ConfigWriteRecord, ConfigWriteState,
};
use sha2::{Digest, Sha256};

use crate::{Code, Workspace};

const GROUNDCOVER_FILE: &str = "groundcover.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPreviewRequest {
    pub destination: PathBuf,
    pub spec: ConfigSpec,
    pub plan: ConfigPlan,
}

/// Inputs resolved from one registered installation and its config binding.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ProjectionRequest {
    installation_id: u64,
    profile_id: u64,
    data_dir: PathBuf,
    destination: PathBuf,
    spec: ConfigSpec,
    fallback_archives: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigBindRequest {
    pub installation_id: u64,
    pub destination: PathBuf,
}

/// Opaque config binding review consumed by apply.
#[derive(Debug)]
pub struct ConfigBindPreview {
    installation_id: u64,
    destination: PathBuf,
    filename: &'static str,
    parent_identity: RootIdentity,
    file_identity: NativeIdentity,
    token: ConfigToken,
    installation_revision: [u8; 32],
    prior: Option<ConfigBinding>,
}

impl ConfigBindPreview {
    pub fn destination(&self) -> &Path {
        &self.destination
    }

    /// The reviewed document length, read from the token the review already
    /// holds. No second filesystem observation is made.
    pub fn bytes(&self) -> u64 {
        self.token.len
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigProjectRequest {
    pub installation_id: u64,
    pub profile_id: u64,
    pub fallback_archives: Option<Vec<String>>,
}

/// The association one bound projection was reviewed against.
#[derive(Debug)]
struct BoundProjection {
    installation_revision: [u8; 32],
    binding: ConfigBinding,
}

/// Opaque profile projection consumed by apply.
#[derive(Debug)]
pub struct ConfigProjectPreview {
    request: ProjectionRequest,
    revision: ProfileRevision,
    loadorder: ConfigToken,
    groundcover: Option<ConfigToken>,
    managed: ConfigCounts,
    data_dirs: Vec<PathBuf>,
    content: Vec<String>,
    write: ConfigPreview,
    bound: BoundProjection,
}

impl ConfigProjectPreview {
    pub fn installation_id(&self) -> u64 {
        self.request.installation_id
    }

    pub fn managed(&self) -> ConfigCounts {
        self.managed
    }

    pub fn data_dirs(&self) -> &[PathBuf] {
        &self.data_dirs
    }

    pub fn content(&self) -> &[String] {
        &self.content
    }

    pub(crate) fn fallback_archives(&self) -> Vec<String> {
        self.request
            .spec
            .format()
            .fallback_archives(&self.write.bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigToken {
    pub len: u64,
    pub sha256: [u8; 32],
}

/// Opaque reviewed write consumed by apply.
#[derive(Debug)]
pub struct ConfigPreview {
    current: ConfigToken,
    rendered: ConfigToken,
    managed: ConfigCounts,
    destination: PathBuf,
    parent: PathBuf,
    parent_identity: RootIdentity,
    bytes: Vec<u8>,
}

impl ConfigPreview {
    pub fn current(&self) -> ConfigToken {
        self.current
    }

    pub fn rendered(&self) -> ConfigToken {
        self.rendered
    }

    pub fn managed(&self) -> ConfigCounts {
        self.managed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigApplied {
    pub document: ConfigToken,
    pub retained_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigError {
    Refused(Code),
    Uncertain { retained_path: PathBuf },
}

fn refused(code: Code) -> ConfigError {
    ConfigError::Refused(code)
}

fn stale() -> ConfigError {
    refused(Code::StalePlan)
}

fn conflict() -> ConfigError {
    refused(Code::RecoveryConflict)
}

fn document_evidence(fingerprint: &Fingerprint) -> ConfigDocumentEvidence {
    ConfigDocumentEvidence {
        identity: fingerprint.identity,
        len: fingerprint.len,
        sha256: fingerprint.sha256,
    }
}

/// One observed file is the recorded object only when its identity and content
/// both match. Identical bytes in a replacement inode are not this write.
fn records_document(evidence: &ConfigDocumentEvidence, fingerprint: &Fingerprint) -> bool {
    evidence.identity == fingerprint.identity
        && evidence.len == fingerprint.len
        && evidence.sha256 == fingerprint.sha256
}

enum ConfigWriteVerdict {
    Confirmed,
    NotApplied,
    Conflict,
}

/// What the confirmed rows and the live files say about a cut Restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestoreGate {
    /// No interrupted Restore: the confirmed rows are an active baseline.
    Clear,
    /// The original is live and the displaced output was proven and settled.
    Settled,
    /// The original is live but its displaced output is missing or altered, so
    /// the rows are neither an active baseline nor a completed Restore.
    Unproven,
}

/// Classify one unfinished write from its own recorded identities. Unowned
/// bytes, a changed parent and drift are all conflicts: nothing is adopted. A
/// pre-stage intent row has no observed output yet, so only the original can
/// prove it did not apply.
fn classify_config_write(record: &ConfigWriteRecord) -> ConfigWriteVerdict {
    let Some(parent) = record.destination.parent() else {
        return ConfigWriteVerdict::Conflict;
    };
    if checked_directory_chain(parent).is_err()
        || !effects::directory_identity(parent)
            .is_ok_and(|identity| identity == record.parent_identity)
    {
        return ConfigWriteVerdict::Conflict;
    }
    let Ok(live) = effects::observe_external_file(&record.destination) else {
        return ConfigWriteVerdict::Conflict;
    };
    if record.staged && records_document(&record.output, &live) {
        return ConfigWriteVerdict::Confirmed;
    }
    if record
        .original
        .as_ref()
        .is_some_and(|original| records_document(original, &live))
    {
        return ConfigWriteVerdict::NotApplied;
    }
    ConfigWriteVerdict::Conflict
}

/// Remove destination-side siblings a run created but never published. Called
/// only once the live destination proves the write did not apply; a retained
/// pre-image at the same path on Linux still holds the staged bytes then.
fn discard_unpublished_siblings(record: &ConfigWriteRecord) {
    for path in [
        record.staged_path.as_deref(),
        record.retained_path.as_deref(),
    ] {
        if let Some(path) = path {
            if path != record.destination {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// Whether `bytes` are exactly the evidence's document.
#[allow(dead_code)]
fn bytes_are(evidence: &ConfigDocumentEvidence, bytes: &[u8]) -> bool {
    evidence.len == bytes.len() as u64 && evidence.sha256 == <[u8; 32]>::from(Sha256::digest(bytes))
}

fn token(bytes: &[u8]) -> ConfigToken {
    ConfigToken {
        len: bytes.len() as u64,
        sha256: Sha256::digest(bytes).into(),
    }
}

fn read_document(path: &Path) -> Result<Vec<u8>, ()> {
    // The no-follow kind check runs before the open: opening a FIFO read-only
    // blocks until a writer appears, even though it would be refused after.
    let metadata = fs::symlink_metadata(path).map_err(|_| ())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(());
    }
    let mut file = effects::open_file(path).map_err(|_| ())?;
    if !file.metadata().map_err(|_| ())?.is_file() {
        return Err(());
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|_| ())?;
    Ok(bytes)
}

/// The enabled plugin names of a profile `loadorder.txt`: `*Name` is on, a
/// bare row is off, and blank and `#` lines are ignored.
fn enabled_plugins(bytes: &[u8]) -> Result<Vec<String>, ConfigError> {
    let text = std::str::from_utf8(bytes).map_err(|_| refused(Code::InvalidRequest))?;
    let mut names = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('*') {
            names.push(name.trim().to_owned());
        }
    }
    Ok(names)
}

fn profile_error(error: ImportError) -> ConfigError {
    match error {
        ImportError::UnknownProfile | ImportError::StalePlan => stale(),
        ImportError::TargetUnavailable => refused(Code::TargetUnavailable),
        ImportError::InvalidPath => refused(Code::InvalidPath),
        ImportError::InvalidRequest => refused(Code::InvalidRequest),
        _ => refused(Code::Io),
    }
}

fn folder_error(error: ImportError) -> ConfigError {
    match error {
        ImportError::TargetUnavailable | ImportError::UnknownProfile | ImportError::StalePlan => {
            refused(Code::TargetUnavailable)
        }
        _ => refused(Code::Io),
    }
}

fn has_bsa_extension(name: &OsStr) -> bool {
    let bytes = name.as_encoded_bytes();
    bytes.len() > 4
        && bytes[bytes.len() - 4] == b'.'
        && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b"bsa")
}

/// Immediate regular `.bsa` files of the enabled folders, in data order, with
/// names sorted ASCII-folded and then exactly within each folder.
fn discovered_archives(folders: &[PathBuf]) -> Result<Vec<String>, ConfigError> {
    let mut archives = Vec::new();
    for folder in folders {
        let mut local = Vec::new();
        let entries = fs::read_dir(folder).map_err(|_| refused(Code::Io))?;
        for entry in entries {
            let entry = entry.map_err(|_| refused(Code::Io))?;
            let file_type = entry.file_type().map_err(|_| refused(Code::Io))?;
            if !file_type.is_file() {
                continue;
            }
            let name = entry.file_name();
            if !has_bsa_extension(&name) {
                continue;
            }
            let name = name.to_str().ok_or_else(|| refused(Code::InvalidRequest))?;
            local.push(name.to_owned());
        }
        local.sort_by(|left, right| {
            left.to_ascii_lowercase()
                .cmp(&right.to_ascii_lowercase())
                .then_with(|| left.cmp(right))
        });
        archives.extend(local);
    }
    Ok(archives)
}

/// The profile documents one projection reads, before folders are validated.
struct ProfileBinding {
    snapshot: ProfileSnapshot,
    loadorder: Vec<u8>,
    groundcover: Option<Vec<u8>>,
}

/// The projection recomputed from current profile documents, plus the writer
/// review that binds the destination.
struct Projection {
    data_dirs: Vec<PathBuf>,
    content: Vec<String>,
    managed: ConfigCounts,
    write: ConfigPreview,
}

/// Refuse a parent chain with any link, junction or `..` component. The walk is
/// component-by-component because `symlink_metadata` only refuses to follow the
/// final component; each ancestor is checked at its own spelling, without
/// creating anything.
fn checked_directory_chain(parent: &Path) -> Result<(), ConfigError> {
    let mut walked = PathBuf::new();
    for component in parent.components() {
        match component {
            Component::Prefix(prefix) => walked.push(prefix.as_os_str()),
            Component::RootDir => {
                walked.push(component.as_os_str());
                checked_directory(&walked)?;
            }
            Component::Normal(name) => {
                walked.push(name);
                checked_directory(&walked)?;
            }
            Component::CurDir | Component::ParentDir => {
                return Err(refused(Code::InvalidPath));
            }
        }
    }
    Ok(())
}

fn checked_directory(path: &Path) -> Result<(), ConfigError> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(refused(Code::TargetUnavailable));
        }
        Err(_) => return Err(refused(Code::Io)),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(refused(Code::InvalidPath));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;

        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(refused(Code::InvalidPath));
        }
    }
    Ok(())
}

/// The reviewed parent chain identity, after every ancestor component passed
/// the no-link check.
fn checked_parent_identity(parent: &Path) -> Result<RootIdentity, ConfigError> {
    checked_directory_chain(parent)?;
    effects::directory_identity(parent).map_err(|_| refused(Code::InvalidPath))
}

/// The destination is the reviewed config document reached through an unlinked
/// parent chain; the review records its exact bytes and parent identity.
fn existing_document(
    destination: &Path,
    filename: &str,
) -> Result<(Vec<u8>, RootIdentity), ConfigError> {
    if !destination.is_absolute() || destination.file_name() != Some(OsStr::new(filename)) {
        return Err(refused(Code::InvalidPath));
    }
    let Some(parent) = destination.parent() else {
        return Err(refused(Code::InvalidPath));
    };
    let parent_identity = checked_parent_identity(parent)?;

    let metadata = match fs::symlink_metadata(destination) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(refused(Code::TargetUnavailable));
        }
        Err(_) => return Err(refused(Code::Io)),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(refused(Code::InvalidPath));
    }

    let bytes = read_document(destination).map_err(|_| refused(Code::InvalidPath))?;
    Ok((bytes, parent_identity))
}

fn single_link(metadata: &FileMetadata) -> bool {
    match metadata {
        FileMetadata::Linux { nlink, .. } => *nlink == 1,
        FileMetadata::Windows { links, .. } => *links == 1,
    }
}

/// The reviewed regular config document: its exact bytes, object identity and
/// the identity of the directory that holds it. A multiply linked file is
/// refused: the association names one document, not every name of its inode.
fn binding_document(
    destination: &Path,
    filename: &str,
) -> Result<(ConfigToken, NativeIdentity, RootIdentity), ConfigError> {
    let (_, parent_identity) = existing_document(destination, filename)?;
    // An external config may carry filesystem labels (for example SELinux
    // xattrs, NTFS compression or extended attributes) that an app-owned file
    // may not. Observe it as an ordinary external regular file, then refuse a
    // multiply linked inode here.
    #[cfg(any(target_os = "linux", windows))]
    let fingerprint =
        effects::observe_external_file(destination).map_err(|_| refused(Code::InvalidPath))?;
    #[cfg(not(any(target_os = "linux", windows)))]
    let fingerprint =
        effects::fingerprint_path(destination).map_err(|_| refused(Code::InvalidPath))?;
    if !single_link(&fingerprint.metadata) {
        return Err(refused(Code::InvalidPath));
    }
    Ok((
        ConfigToken {
            len: fingerprint.len,
            sha256: fingerprint.sha256,
        },
        fingerprint.identity,
        parent_identity,
    ))
}

fn bound_parent_matches(binding: &ConfigBinding) -> bool {
    let Some(parent) = binding.destination.parent() else {
        return false;
    };
    checked_directory_chain(parent).is_ok()
        && effects::directory_identity(parent)
            .is_ok_and(|identity| identity == binding.parent_identity)
}

/// The bound config document is still a regular file in its reviewed parent. The
/// document's bytes and object identity are not part of this check: a normal
/// config save may replace the file in place.
pub(crate) fn bound_config_present(binding: &ConfigBinding) -> bool {
    bound_parent_matches(binding)
        && fs::symlink_metadata(&binding.destination)
            .is_ok_and(|metadata| metadata.file_type().is_file())
}

fn sibling_nonce() -> u128 {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let count = u128::from(COUNTER.fetch_add(1, Ordering::Relaxed));
    nanos ^ (u128::from(std::process::id()) << 64) ^ count
}

/// Stage the reviewed bytes as one exclusively created, flushed sibling whose
/// access is no broader than its owner's. Publication then reproduces the
/// displaced document's own mode or ACL on these bytes. The platform helper
/// refuses a filesystem that cannot store owner-only access, so a broader
/// document is never staged.
fn stage_sibling(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = effects::create_private_document(path)
        .map_err(|_| io::Error::other("owner-only staged document is unavailable"))?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    if written.is_err() {
        drop(file);
        let _ = fs::remove_file(path);
    }
    written
}

impl Workspace {
    /// Read the profile documents a projection binds. The selected profile and
    /// its installation owner are checked before any document is read.
    fn profile_binding(
        &mut self,
        request: &ProjectionRequest,
    ) -> Result<ProfileBinding, ConfigError> {
        let owner = self
            .catalog
            .profile_installation_id(request.profile_id)
            .map_err(|_| stale())?;
        if owner != request.installation_id {
            return Err(stale());
        }
        let selected = self
            .catalog
            .selected_profile(request.installation_id)
            .map_err(|_| stale())?;
        if selected != Some(request.profile_id) {
            return Err(stale());
        }

        let snapshot = self
            .catalog
            .named_profile(ProfileId::new(request.profile_id))
            .map_err(profile_error)?
            .snapshot;
        let loadorder = self
            .catalog
            .read_loadorder(request.profile_id)
            .map_err(profile_error)?;
        let directory = self
            .catalog
            .profile_path_for(request.profile_id)
            .map_err(profile_error)?;
        let groundcover = match fs::read(directory.join(GROUNDCOVER_FILE)) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(_) => return Err(refused(Code::Io)),
        };
        Ok(ProfileBinding {
            snapshot,
            loadorder,
            groundcover,
        })
    }

    /// Build the render plan and writer review from one binding. Missing or
    /// unbound enabled folders are refused here, after the token checks.
    fn build_projection(
        &mut self,
        request: &ProjectionRequest,
        binding: &ProfileBinding,
    ) -> Result<Projection, ConfigError> {
        let mut data_dirs = Vec::with_capacity(1 + binding.snapshot.members.len());
        data_dirs.push(request.data_dir.clone());
        let mut folders = Vec::new();
        for member in binding
            .snapshot
            .members
            .iter()
            .filter(|member| member.enabled)
        {
            let folder = self
                .catalog
                .mod_path_for(member.mod_id.get())
                .map_err(folder_error)?;
            data_dirs.push(folder.clone());
            folders.push(folder);
        }
        let fallback_archives = match &request.fallback_archives {
            Some(names) => names.clone(),
            None => discovered_archives(&folders)?,
        };
        let groundcover = match &binding.groundcover {
            Some(bytes) => GroundcoverSelection::Explicit(
                request
                    .spec
                    .format()
                    .parse_selection(bytes)
                    .map_err(|_| refused(Code::InvalidRequest))?,
            ),
            None => GroundcoverSelection::Inherited(Vec::new()),
        };

        let plan = ConfigPlan {
            data_dirs: data_dirs.clone(),
            enabled_content: enabled_plugins(&binding.loadorder)?,
            groundcover,
            fallback_archives: Some(fallback_archives),
        };
        let write = self.config_preview(ConfigPreviewRequest {
            destination: request.destination.clone(),
            spec: request.spec,
            plan,
        })?;
        let content = request.spec.format().emitted_names(&write.bytes);
        let managed = write.managed;
        Ok(Projection {
            data_dirs,
            content,
            managed,
            write,
        })
    }

    pub fn config_bind_preview(
        &mut self,
        request: ConfigBindRequest,
    ) -> Result<ConfigBindPreview, ConfigError> {
        let ConfigBindRequest {
            installation_id,
            destination,
        } = request;
        let installation = self
            .journal
            .installation(installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?
            .ok_or_else(|| refused(Code::TargetUnavailable))?;
        let title = self
            .game(&installation.game_key)
            .map_err(|_| refused(Code::TargetUnavailable))?;
        let DeployCapability::Config(config) = title.deploy() else {
            return Err(refused(Code::UnsupportedTarget));
        };
        let installation_revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?
            .ok_or_else(|| refused(Code::TargetUnavailable))?;
        let prior = self
            .journal
            .config_binding(installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?;
        let filename = config.file().filename();
        let (token, file_identity, parent_identity) = binding_document(&destination, filename)?;
        Ok(ConfigBindPreview {
            installation_id,
            destination,
            filename,
            parent_identity,
            file_identity,
            token,
            installation_revision,
            prior,
        })
    }

    pub fn config_bind_apply(
        &mut self,
        preview: ConfigBindPreview,
    ) -> Result<PathBuf, ConfigError> {
        let current_revision = self
            .journal
            .installation_revision(preview.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        if current_revision != preview.installation_revision {
            return Err(stale());
        }
        let current_prior = self
            .journal
            .config_binding(preview.installation_id)
            .map_err(|_| stale())?;
        if current_prior.as_ref() != preview.prior.as_ref() {
            return Err(stale());
        }
        // A committed baseline owns the destination and its parent. Moving the
        // association elsewhere while that generation is active would strand
        // Restore; rebinding is allowed only at the same reviewed location, or
        // after Restore settled the baseline.
        let active = self
            .journal
            .config_writes(preview.installation_id)
            .map_err(|_| stale())?;
        let relocates = active.iter().any(|record| {
            record.state == ConfigWriteState::Confirmed
                && (record.destination != preview.destination
                    || record.parent_identity != preview.parent_identity)
        });
        if relocates {
            return Err(conflict());
        }

        let Some(parent) = preview.destination.parent() else {
            return Err(stale());
        };
        checked_directory_chain(parent).map_err(|_| stale())?;
        let parent_identity = effects::directory_identity(parent).map_err(|_| stale())?;
        if parent_identity != preview.parent_identity {
            return Err(stale());
        }
        let (token, file_identity, reviewed_parent) =
            binding_document(&preview.destination, preview.filename).map_err(|_| stale())?;
        if token != preview.token
            || file_identity != preview.file_identity
            || reviewed_parent != preview.parent_identity
        {
            return Err(stale());
        }

        self.journal
            .bind_config(
                preview.installation_id,
                preview.installation_revision,
                preview.prior.as_ref(),
                &preview.destination,
                &preview.parent_identity,
            )
            .map_err(|_| stale())?;
        Ok(preview.destination)
    }

    pub fn config_project_preview(
        &mut self,
        request: ConfigProjectRequest,
    ) -> Result<ConfigProjectPreview, ConfigError> {
        if self.config_write_gate(request.installation_id)? == RestoreGate::Unproven {
            return Err(conflict());
        }
        let installation = self
            .journal
            .installation(request.installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?
            .ok_or_else(|| refused(Code::TargetUnavailable))?;
        let title = self
            .game(&installation.game_key)
            .map_err(|_| refused(Code::TargetUnavailable))?;
        let DeployCapability::Config(config) = title.deploy() else {
            return Err(refused(Code::UnsupportedTarget));
        };
        let installation_revision = self
            .journal
            .installation_revision(request.installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?
            .ok_or_else(|| refused(Code::TargetUnavailable))?;
        let binding = self
            .journal
            .config_binding(request.installation_id)
            .map_err(|_| refused(Code::TargetUnavailable))?
            .ok_or_else(|| refused(Code::MissingPrerequisite))?;
        if !bound_parent_matches(&binding) {
            return Err(refused(Code::TargetUnavailable));
        }
        if binding.destination.file_name() != Some(OsStr::new(config.file().filename())) {
            return Err(refused(Code::TargetUnavailable));
        }
        let live = marduk_platform::reopen_installation(
            &installation.locator,
            title.layout(),
            &installation.installation,
            &installation.data,
        )
        .map_err(|_| refused(Code::TargetUnavailable))?;
        let projection_request = ProjectionRequest {
            installation_id: request.installation_id,
            profile_id: request.profile_id,
            data_dir: live.data_path(),
            destination: binding.destination.clone(),
            spec: config,
            fallback_archives: request.fallback_archives,
        };
        let profile = self.profile_binding(&projection_request)?;
        let projection = self.build_projection(&projection_request, &profile)?;
        Ok(ConfigProjectPreview {
            request: projection_request,
            revision: profile.snapshot.revision,
            loadorder: token(&profile.loadorder),
            groundcover: profile.groundcover.as_deref().map(token),
            managed: projection.managed,
            data_dirs: projection.data_dirs,
            content: projection.content,
            write: projection.write,
            bound: BoundProjection {
                installation_revision,
                binding,
            },
        })
    }

    pub fn config_project_apply(
        &mut self,
        preview: ConfigProjectPreview,
    ) -> Result<ConfigApplied, ConfigError> {
        if self.config_write_gate(preview.request.installation_id)? == RestoreGate::Unproven {
            return Err(conflict());
        }
        // A projection is stale when the installation or its config
        // association moved since the review, even if the old config still
        // exists and renders the same bytes.
        let bound = &preview.bound;
        let current_revision = self
            .journal
            .installation_revision(preview.request.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        if current_revision != bound.installation_revision {
            return Err(stale());
        }
        let current_binding = self
            .journal
            .config_binding(preview.request.installation_id)
            .map_err(|_| stale())?;
        if current_binding.as_ref() != Some(&bound.binding) {
            return Err(stale());
        }
        // The installation revision does not change when its Data directory
        // is replaced. Reopen the recorded pair and re-read the native data
        // spelling so a substituted or renamed root is stale, not published.
        let installation = self
            .journal
            .installation(preview.request.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        let title = self.game(&installation.game_key).map_err(|_| stale())?;
        let DeployCapability::Config(config) = title.deploy() else {
            return Err(stale());
        };
        let live = marduk_platform::reopen_installation(
            &installation.locator,
            title.layout(),
            &installation.installation,
            &installation.data,
        )
        .map_err(|_| stale())?;
        if live.data_path() != preview.request.data_dir {
            return Err(stale());
        }
        // Bound tokens and the selection are judged before folder validation:
        // a changed profile or config refuses as stale, never as an input that
        // happens to have vanished. A document edited into a shape that cannot
        // be read is that same drift, so no re-establishment failure is
        // reported as an I/O or input fault here.
        let binding = self
            .profile_binding(&preview.request)
            .map_err(|_| stale())?;
        if binding.snapshot.revision != preview.revision
            || token(&binding.loadorder) != preview.loadorder
            || binding.groundcover.as_deref().map(token) != preview.groundcover
        {
            return Err(stale());
        }
        let (current, parent_identity) =
            existing_document(&preview.request.destination, config.file().filename())
                .map_err(|_| stale())?;
        if token(&current) != preview.write.current()
            || parent_identity != preview.write.parent_identity
        {
            return Err(stale());
        }

        // Recompute the projection. A changed rendered output (for example a
        // new archive name) is also stale, and so is a plan the renderer now
        // refuses for the same reason; folder refusals keep their own code.
        let projection = self
            .build_projection(&preview.request, &binding)
            .map_err(|error| match error {
                ConfigError::Refused(Code::InvalidRequest) => stale(),
                other => other,
            })?;
        if projection.write.current() != preview.write.current()
            || projection.write.rendered() != preview.write.rendered()
            || projection.write.parent_identity != preview.write.parent_identity
        {
            return Err(stale());
        }

        self.apply_config(preview.write, Some(preview.request.installation_id))
    }

    /// Reconcile every unfinished config write once per open. A conflict stays
    /// pending and keeps gating its installation; proven outcomes settle.
    pub(crate) fn reconcile_config_writes(&mut self) {
        let Ok(records) = self.journal.pending_config_writes() else {
            return;
        };
        for record in records {
            let state = match classify_config_write(&record) {
                ConfigWriteVerdict::Confirmed => ConfigWriteState::Confirmed,
                ConfigWriteVerdict::NotApplied => ConfigWriteState::NotApplied,
                ConfigWriteVerdict::Conflict => continue,
            };
            if state == ConfigWriteState::NotApplied {
                discard_unpublished_siblings(&record);
            }
            let _ = self.journal.set_config_write_state(record.id, state);
        }
    }

    /// Settle this installation's pending writes and refuse when any of them is
    /// an unprovable conflict. Preference and restore both pass through here.
    ///
    /// `Settled` means the interrupted Restore's rows are already restored, not
    /// an active baseline; `Unproven` means the original is live but its
    /// displaced output cannot be proven, so a projection must refuse rather
    /// than move that original under the old row.
    fn config_write_gate(&mut self, installation_id: u64) -> Result<RestoreGate, ConfigError> {
        let records = self
            .journal
            .config_writes(installation_id)
            .map_err(|_| refused(Code::Io))?;
        for record in records
            .iter()
            .filter(|record| record.state == ConfigWriteState::Pending)
        {
            let state = match classify_config_write(record) {
                ConfigWriteVerdict::Confirmed => ConfigWriteState::Confirmed,
                ConfigWriteVerdict::NotApplied => ConfigWriteState::NotApplied,
                ConfigWriteVerdict::Conflict => return Err(conflict()),
            };
            if state == ConfigWriteState::NotApplied {
                discard_unpublished_siblings(record);
            }
            self.journal
                .set_config_write_state(record.id, state)
                .map_err(|_| refused(Code::Io))?;
        }
        self.settle_interrupted_restore(installation_id)
    }

    /// A Restore exchanges the recorded original back and preserves the
    /// displaced output at the baseline sibling until its ACK. A cut in that
    /// window leaves every row confirmed even though the original is already
    /// live. Detect that exact pair and settle the rows through the same ACK a
    /// completed Restore uses; otherwise a new projection would record the live
    /// original again and move it away from the first baseline's sibling.
    fn settle_interrupted_restore(
        &mut self,
        installation_id: u64,
    ) -> Result<RestoreGate, ConfigError> {
        let records = self
            .journal
            .config_writes(installation_id)
            .map_err(|_| refused(Code::Io))?;
        let confirmed: Vec<&ConfigWriteRecord> = records
            .iter()
            .filter(|record| record.state == ConfigWriteState::Confirmed)
            .collect();
        let (Some(baseline), Some(current)) =
            (confirmed.first().copied(), confirmed.last().copied())
        else {
            return Ok(RestoreGate::Clear);
        };
        if baseline.destination != current.destination {
            return Ok(RestoreGate::Clear);
        }
        let (Some(original), Some(displaced)) = (
            baseline.original.as_ref(),
            baseline.retained_path.as_deref(),
        ) else {
            return Ok(RestoreGate::Clear);
        };
        let Some(parent) = current.destination.parent() else {
            return Ok(RestoreGate::Clear);
        };
        if checked_directory_chain(parent).is_err()
            || !effects::directory_identity(parent).is_ok_and(|identity| {
                identity == baseline.parent_identity && identity == current.parent_identity
            })
        {
            return Ok(RestoreGate::Clear);
        }
        // Both halves of the exchange must be the recorded objects: the live
        // original's own inode, and the exact output displaced to the baseline
        // sibling. A same-byte replacement proves nothing and stays unproven.
        let live_is_original = effects::observe_external_file(&current.destination)
            .is_ok_and(|live| records_document(original, &live));
        if !live_is_original {
            return Ok(RestoreGate::Clear);
        }
        let displaced_is_output = effects::observe_external_file(displaced)
            .is_ok_and(|observed| records_document(&current.output, &observed));
        if !displaced_is_output {
            return Ok(RestoreGate::Unproven);
        }

        self.settle_config_restored(installation_id)
            .map_err(|_| ConfigError::Uncertain {
                retained_path: displaced.to_owned(),
            })?;
        let _ = fs::remove_file(displaced);
        Ok(RestoreGate::Settled)
    }

    /// Restore the first committed baseline when the live document is still
    /// this installation's recorded output, or already the recorded original.
    ///
    /// Linux exchanges the retained original object back into place, so the
    /// destination keeps that inode's bytes and mode; the displaced output stays
    /// at the exchange sibling until ACK. Every confirmed generation settles in
    /// one transaction, so a cut before ACK leaves a retryable original-live
    /// shape rather than a partial generation list.
    pub fn config_restore(&mut self, installation_id: u64) -> Result<(), ConfigError> {
        if self.config_write_gate(installation_id)? == RestoreGate::Settled {
            return Ok(());
        }
        let records = self
            .journal
            .config_writes(installation_id)
            .map_err(|_| refused(Code::Io))?;
        let confirmed: Vec<&ConfigWriteRecord> = records
            .iter()
            .filter(|record| record.state == ConfigWriteState::Confirmed)
            .collect();
        let Some(baseline) = confirmed.first().copied() else {
            return Err(refused(Code::NoActiveDeployment));
        };
        let current = confirmed.last().copied().unwrap();

        if current.destination != baseline.destination {
            return Err(conflict());
        }
        let Some(parent) = current.destination.parent() else {
            return Err(conflict());
        };
        checked_directory_chain(parent).map_err(|_| conflict())?;
        let identity = effects::directory_identity(parent).map_err(|_| conflict())?;
        if identity != current.parent_identity || identity != baseline.parent_identity {
            return Err(conflict());
        }

        let live = effects::observe_external_file(&current.destination).map_err(|_| conflict())?;
        let live_is_current = records_document(&current.output, &live);
        let original = baseline.original.ok_or_else(conflict)?;
        let live_is_original = records_document(&original, &live);
        // A Windows Restore publishes a copy, so a cut after publication but
        // before ACK leaves the original bytes under a new file ID. The
        // displaced output at the retained sibling is what proves that shape;
        // a bare same-bytes replacement has no such sibling and stays a
        // conflict.
        #[cfg(windows)]
        let live_is_restored_copy = !live_is_current
            && live.len == original.len
            && live.sha256 == original.sha256
            && baseline.retained_path.as_deref().is_some_and(|path| {
                effects::observe_external_file(path).is_ok_and(|observed| {
                    observed.len == current.output.len && observed.sha256 == current.output.sha256
                })
            });
        #[cfg(not(windows))]
        let live_is_restored_copy = false;

        // The recorded original is already live (for example it was moved
        // back). Nothing needs publishing, and that move may have consumed the
        // retained path. A displaced output left by an interrupted exchange is
        // still removed once the outcome is acknowledged here.
        if live_is_original || live_is_restored_copy {
            self.settle_config_restored(installation_id)?;
            if let Some(path) = baseline.retained_path.as_deref() {
                if effects::observe_external_file(path).is_ok_and(|observed| {
                    observed.len == current.output.len && observed.sha256 == current.output.sha256
                }) {
                    let _ = fs::remove_file(path);
                }
            }
            return Ok(());
        }
        if !live_is_current {
            return Err(conflict());
        }

        let retained_path = baseline.retained_path.clone().ok_or_else(conflict)?;
        if retained_path.parent() != Some(parent) {
            return Err(conflict());
        }
        let retained = effects::observe_external_file(&retained_path).map_err(|_| conflict())?;
        if let Some(evidence) = baseline.retained.as_ref() {
            if !records_document(evidence, &retained) {
                return Err(conflict());
            }
        }
        if retained.len != original.len || retained.sha256 != original.sha256 {
            return Err(conflict());
        }

        let Some(filename) = current.destination.file_name().and_then(OsStr::to_str) else {
            return Err(conflict());
        };
        let Some(retained_name) = retained_path.file_name().and_then(OsStr::to_str) else {
            return Err(conflict());
        };
        let directory = effects::open_directory(parent).map_err(|_| conflict())?;

        #[cfg(target_os = "linux")]
        {
            let published = effects::exchange_documents(&directory, filename, retained_name)
                .map_err(|_| refused(Code::Io))?;
            let displaced_path = retained_path.clone();
            if published == DocumentPublish::Uncertain {
                return Err(ConfigError::Uncertain {
                    retained_path: displaced_path,
                });
            }
            if let Some(hook) = self.proof.config_after_restore_exchange {
                if hook().is_err() {
                    return Err(ConfigError::Uncertain {
                        retained_path: displaced_path,
                    });
                }
            }
            let restored = effects::observe_external_file(&current.destination)
                .is_ok_and(|observed| records_document(&original, &observed));
            if !restored {
                return Err(ConfigError::Uncertain {
                    retained_path: displaced_path,
                });
            }
            if let Some(hook) = self.proof.config_before_ack {
                if hook().is_err() {
                    return Err(ConfigError::Uncertain {
                        retained_path: displaced_path,
                    });
                }
            }
            self.settle_config_restored(installation_id)
                .map_err(|_| ConfigError::Uncertain {
                    retained_path: displaced_path.clone(),
                })?;
            let _ = effects::discard_document_retain(&directory, parent, retained_name);
            return Ok(());
        }

        #[cfg(windows)]
        {
            let retained_bytes = read_document(&retained_path).map_err(|_| conflict())?;
            let nonce = sibling_nonce();
            let temp = format!(".{filename}.{nonce}.tmp");
            let retain = format!(".{filename}.{nonce}.old");
            let temp_path = parent.join(&temp);
            stage_sibling(&temp_path, &retained_bytes).map_err(|_| refused(Code::Io))?;
            let (published, displaced_name) = match effects::publish_document_protected(
                &directory, parent, filename, &temp, &retain,
            ) {
                Ok(outcome) => outcome,
                Err(_) => {
                    let _ = fs::remove_file(&temp_path);
                    return Err(refused(Code::Io));
                }
            };
            let displaced_path = parent.join(displaced_name);
            if published == DocumentPublish::Uncertain {
                return Err(ConfigError::Uncertain {
                    retained_path: displaced_path,
                });
            }
            if let Some(hook) = self.proof.config_after_restore_exchange {
                if hook().is_err() {
                    return Err(ConfigError::Uncertain {
                        retained_path: displaced_path,
                    });
                }
            }
            let restored =
                read_document(&current.destination).is_ok_and(|read| bytes_are(&original, &read));
            if !restored {
                return Err(ConfigError::Uncertain {
                    retained_path: displaced_path,
                });
            }
            if let Some(hook) = self.proof.config_before_ack {
                if hook().is_err() {
                    return Err(ConfigError::Uncertain {
                        retained_path: displaced_path,
                    });
                }
            }
            self.settle_config_restored(installation_id)
                .map_err(|_| ConfigError::Uncertain {
                    retained_path: displaced_path.clone(),
                })?;
            let _ = effects::discard_document_retain(&directory, parent, displaced_name);
            return Ok(());
        }

        #[cfg(not(any(target_os = "linux", windows)))]
        {
            let _ = (&directory, filename, retained_name);
            Err(refused(Code::UnsupportedTarget))
        }
    }

    fn settle_config_restored(&mut self, installation_id: u64) -> Result<(), ConfigError> {
        self.journal
            .restore_config_writes(installation_id)
            .map(|_| ())
            .map_err(|_| refused(Code::Io))
    }

    pub fn config_preview(
        &self,
        request: ConfigPreviewRequest,
    ) -> Result<ConfigPreview, ConfigError> {
        let ConfigPreviewRequest {
            destination,
            spec,
            plan,
        } = request;
        let (current_bytes, parent_identity) =
            existing_document(&destination, spec.file().filename())?;
        let bytes = spec
            .format()
            .render(&current_bytes, &plan)
            .map_err(|_| refused(Code::InvalidRequest))?;
        let managed = spec.format().counts(&bytes);
        Ok(ConfigPreview {
            current: token(&current_bytes),
            rendered: token(&bytes),
            managed,
            parent: destination
                .parent()
                .ok_or_else(|| refused(Code::InvalidPath))?
                .to_owned(),
            destination,
            parent_identity,
            bytes,
        })
    }

    pub fn config_apply(&mut self, preview: ConfigPreview) -> Result<ConfigApplied, ConfigError> {
        self.apply_config(preview, None)
    }

    fn apply_config(
        &mut self,
        preview: ConfigPreview,
        installation_id: Option<u64>,
    ) -> Result<ConfigApplied, ConfigError> {
        let ConfigPreview {
            current,
            rendered,
            managed: _,
            destination,
            parent,
            parent_identity,
            bytes,
        } = preview;
        let Some(filename) = destination.file_name().and_then(OsStr::to_str) else {
            return Err(stale());
        };

        // Revalidate the parent chain and its identity before anything is
        // written.
        checked_directory_chain(&parent).map_err(|_| stale())?;
        let directory = effects::open_directory(&parent).map_err(|_| stale())?;
        let identity = effects::directory_identity(&parent).map_err(|_| stale())?;
        if identity != parent_identity {
            return Err(stale());
        }

        // Recheck the exact reviewed document. A vanished, relinked or changed
        // document is stale without writing anything.
        let current_bytes = read_document(&destination).map_err(|_| stale())?;
        if token(&current_bytes) != current {
            return Err(stale());
        }

        let original = match installation_id {
            Some(_) => Some(document_evidence(
                &effects::observe_external_file(&destination).map_err(|_| refused(Code::Io))?,
            )),
            None => None,
        };

        let nonce = sibling_nonce();
        let temp = format!(".{filename}.{nonce}.tmp");
        let retain = format!(".{filename}.{nonce}.old");
        let temp_path = parent.join(&temp);
        let predicted_retained_name = effects::document_retain_name(&temp, &retain).to_owned();
        let retained_path = parent.join(&predicted_retained_name);

        // The intent, including both destination-side sibling locators, is
        // durable before either sibling exists. A cut during staging therefore
        // leaves a recorded path, never an unjournaled sibling.
        let record = match installation_id {
            Some(installation_id) => {
                let Some(original_evidence) = original.as_ref() else {
                    return Err(refused(Code::Io));
                };
                #[cfg(target_os = "linux")]
                let retained_evidence = Some(original_evidence);
                #[cfg(not(target_os = "linux"))]
                let retained_evidence: Option<&ConfigDocumentEvidence> = None;
                match self.journal.record_config_intent(
                    installation_id,
                    &destination,
                    &parent_identity,
                    original_evidence,
                    rendered.len,
                    &rendered.sha256,
                    &temp_path,
                    &retained_path,
                    retained_evidence,
                ) {
                    Ok(id) => Some(id),
                    Err(_) => return Err(refused(Code::Io)),
                }
            }
            None => None,
        };

        if stage_sibling(&temp_path, &bytes).is_err() {
            let _ = fs::remove_file(&temp_path);
            if let Some(record) = record {
                let _ = self
                    .journal
                    .set_config_write_state(record, ConfigWriteState::NotApplied);
            }
            return Err(refused(Code::Io));
        }

        // The staged object's identity is recorded before it can be published.
        let staged = match effects::observe_external_file(&temp_path) {
            Ok(fingerprint)
                if fingerprint.len == rendered.len && fingerprint.sha256 == rendered.sha256 =>
            {
                document_evidence(&fingerprint)
            }
            _ => {
                let _ = fs::remove_file(&temp_path);
                if let Some(record) = record {
                    let _ = self
                        .journal
                        .set_config_write_state(record, ConfigWriteState::NotApplied);
                }
                return Err(refused(Code::Io));
            }
        };
        if let Some(record) = record {
            if self
                .journal
                .set_config_write_staged(record, &staged)
                .is_err()
            {
                let _ = fs::remove_file(&temp_path);
                let _ = self
                    .journal
                    .set_config_write_state(record, ConfigWriteState::NotApplied);
                return Err(refused(Code::Io));
            }
        }

        if let Some(hook) = self.proof.config_before_publish {
            if hook().is_err() {
                let _ = fs::remove_file(&temp_path);
                if let Some(record) = record {
                    let _ = self
                        .journal
                        .set_config_write_state(record, ConfigWriteState::NotApplied);
                }
                return Err(refused(Code::Io));
            }
        }

        let published = match effects::publish_document_protected(
            &directory, &parent, filename, &temp, &retain,
        ) {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = fs::remove_file(&temp_path);
                let _ = fs::remove_file(&retained_path);
                if let Some(record) = record {
                    let _ = self
                        .journal
                        .set_config_write_state(record, ConfigWriteState::NotApplied);
                }
                return Err(refused(Code::Io));
            }
        };
        let (published, retained_name) = published;
        let retained_path = parent.join(retained_name);
        debug_assert_eq!(retained_path, parent.join(&predicted_retained_name));

        if let Some(hook) = self.proof.config_after_exchange {
            if hook().is_err() {
                return Err(ConfigError::Uncertain { retained_path });
            }
        }

        // Record the retained pre-image's own identity. Linux retained the
        // original object; Windows retains a copy whose file ID differs from
        // the live original used for reconciliation.
        if let Some(record) = record {
            let observed = match effects::observe_external_file(&retained_path) {
                Ok(fingerprint) => document_evidence(&fingerprint),
                Err(_) => {
                    return Err(ConfigError::Uncertain { retained_path });
                }
            };
            if self
                .journal
                .set_config_write_retained_evidence(record, &observed)
                .is_err()
            {
                return Err(ConfigError::Uncertain { retained_path });
            }
        }

        if let Some(hook) = self.proof.config_before_ack {
            if hook().is_err() {
                return Err(ConfigError::Uncertain { retained_path });
            }
        }

        // Nothing is rolled back. A reread that misses the reviewed bytes, or a
        // helper that did not confirm publication, is an uncertain outcome with
        // the actual retained pre-image.
        let confirmed = read_document(&destination).is_ok_and(|read| read == bytes);
        if published == DocumentPublish::Uncertain || !confirmed {
            return Err(ConfigError::Uncertain { retained_path });
        }
        if let Some(record) = record {
            if self
                .journal
                .set_config_write_state(record, ConfigWriteState::Confirmed)
                .is_err()
            {
                return Err(ConfigError::Uncertain { retained_path });
            }
        }
        Ok(ConfigApplied {
            document: rendered,
            retained_path,
        })
    }
}
