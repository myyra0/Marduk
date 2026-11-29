//! API-only OpenMW config review and publication. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_core::ids::{ProfileId, ProfileRevision};
use marduk_core::import::ImportError;
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::root_identity::RootIdentity;
use marduk_games::openmw::{self, ConfigPlan, GroundcoverSelection, render_config};
use marduk_platform::effects::{self, DocumentPublish};
use sha2::{Digest, Sha256};

use crate::{Code, Workspace};

const OPENMW_CONFIG_NAME: &str = "openmw.cfg";
const GROUNDCOVER_FILE: &str = "groundcover.txt";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigPreviewRequest {
    pub destination: PathBuf,
    pub plan: ConfigPlan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigProjectRequest {
    pub installation_id: u64,
    pub profile_id: u64,
    pub morrowind_data_dir: PathBuf,
    pub destination: PathBuf,
    pub fallback_archives: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigBindRequest {
    pub installation_id: u64,
    pub destination: PathBuf,
}

/// Opaque config binding review consumed by apply.
#[derive(Debug)]
pub struct OpenMwConfigBindPreview {
    destination: PathBuf,
}

impl OpenMwConfigBindPreview {
    pub fn destination(&self) -> &Path {
        &self.destination
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigBoundProjectRequest {
    pub installation_id: u64,
    pub profile_id: u64,
    pub fallback_archives: Option<Vec<String>>,
}

/// Opaque profile projection consumed by apply.
#[derive(Debug)]
pub struct OpenMwConfigProjectPreview {
    request: OpenMwConfigProjectRequest,
    revision: ProfileRevision,
    loadorder: OpenMwConfigToken,
    groundcover: Option<OpenMwConfigToken>,
    managed: OpenMwConfigCounts,
    data_dirs: Vec<PathBuf>,
    content: Vec<String>,
    write: OpenMwConfigPreview,
}

impl OpenMwConfigProjectPreview {
    pub fn managed(&self) -> OpenMwConfigCounts {
        self.managed
    }

    pub fn data_dirs(&self) -> &[PathBuf] {
        &self.data_dirs
    }

    pub fn content(&self) -> &[String] {
        &self.content
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMwConfigToken {
    pub len: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMwConfigCounts {
    pub data: usize,
    pub content: usize,
    pub groundcover: usize,
    pub fallback_archives: usize,
}

/// Opaque reviewed write consumed by apply.
#[derive(Debug)]
pub struct OpenMwConfigPreview {
    current: OpenMwConfigToken,
    rendered: OpenMwConfigToken,
    managed: OpenMwConfigCounts,
    destination: PathBuf,
    parent: PathBuf,
    parent_identity: RootIdentity,
    bytes: Vec<u8>,
}

impl OpenMwConfigPreview {
    pub fn current(&self) -> OpenMwConfigToken {
        self.current
    }

    pub fn rendered(&self) -> OpenMwConfigToken {
        self.rendered
    }

    pub fn managed(&self) -> OpenMwConfigCounts {
        self.managed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigApplied {
    pub document: OpenMwConfigToken,
    pub retained_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenMwConfigError {
    Refused(Code),
    Uncertain { retained_path: PathBuf },
}

fn refused(code: Code) -> OpenMwConfigError {
    OpenMwConfigError::Refused(code)
}

fn stale() -> OpenMwConfigError {
    refused(Code::StalePlan)
}

fn token(bytes: &[u8]) -> OpenMwConfigToken {
    OpenMwConfigToken {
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

fn managed_counts(bytes: &[u8]) -> OpenMwConfigCounts {
    let mut counts = OpenMwConfigCounts {
        data: 0,
        content: 0,
        groundcover: 0,
        fallback_archives: 0,
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return counts;
    };
    for line in text.split('\n') {
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.eq_ignore_ascii_case("data") {
            counts.data += 1;
        } else if key.eq_ignore_ascii_case("content") {
            counts.content += 1;
        } else if key.eq_ignore_ascii_case("groundcover") {
            counts.groundcover += 1;
        } else if key.eq_ignore_ascii_case("fallback-archive") {
            counts.fallback_archives += 1;
        }
    }
    counts
}

/// The exact emitted values under one managed key, in document order.
fn emitted_names(bytes: &[u8], key: &str) -> Vec<String> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    text.split('\n')
        .filter_map(|line| line.strip_prefix(key))
        .filter_map(|rest| rest.strip_prefix('='))
        .map(str::to_owned)
        .collect()
}

/// The enabled plugin names of a profile `loadorder.txt`: `*Name` is on, a
/// bare row is off, and blank and `#` lines are ignored.
fn enabled_plugins(bytes: &[u8]) -> Result<Vec<String>, OpenMwConfigError> {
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

fn profile_error(error: ImportError) -> OpenMwConfigError {
    match error {
        ImportError::UnknownProfile | ImportError::StalePlan => stale(),
        ImportError::TargetUnavailable => refused(Code::TargetUnavailable),
        ImportError::InvalidPath => refused(Code::InvalidPath),
        ImportError::InvalidRequest => refused(Code::InvalidRequest),
        _ => refused(Code::Io),
    }
}

fn folder_error(error: ImportError) -> OpenMwConfigError {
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
fn discovered_archives(folders: &[PathBuf]) -> Result<Vec<String>, OpenMwConfigError> {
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
    write: OpenMwConfigPreview,
}

/// Refuse a parent chain with any link, junction or `..` component. The walk is
/// component-by-component because `symlink_metadata` only refuses to follow the
/// final component; each ancestor is checked at its own spelling, without
/// creating anything.
fn checked_directory_chain(parent: &Path) -> Result<(), OpenMwConfigError> {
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

fn checked_directory(path: &Path) -> Result<(), OpenMwConfigError> {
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
fn checked_parent_identity(parent: &Path) -> Result<RootIdentity, OpenMwConfigError> {
    checked_directory_chain(parent)?;
    effects::directory_identity(parent).map_err(|_| refused(Code::InvalidPath))
}

/// The destination is one existing `openmw.cfg` reached through an unlinked
/// parent chain; the review records its exact bytes and parent identity.
fn existing_document(destination: &Path) -> Result<(Vec<u8>, RootIdentity), OpenMwConfigError> {
    if !destination.is_absolute() || destination.file_name() != Some(OsStr::new(OPENMW_CONFIG_NAME))
    {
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
        request: &OpenMwConfigProjectRequest,
    ) -> Result<ProfileBinding, OpenMwConfigError> {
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
        request: &OpenMwConfigProjectRequest,
        binding: &ProfileBinding,
    ) -> Result<Projection, OpenMwConfigError> {
        let mut data_dirs = Vec::with_capacity(1 + binding.snapshot.members.len());
        data_dirs.push(request.morrowind_data_dir.clone());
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
                openmw::parse_selection(bytes).map_err(|_| refused(Code::InvalidRequest))?,
            ),
            None => GroundcoverSelection::Inherited(Vec::new()),
        };

        let plan = ConfigPlan {
            data_dirs: data_dirs.clone(),
            enabled_content: enabled_plugins(&binding.loadorder)?,
            groundcover,
            fallback_archives: Some(fallback_archives),
        };
        let write = self.openmw_config_preview(OpenMwConfigPreviewRequest {
            destination: request.destination.clone(),
            plan,
        })?;
        let content = emitted_names(&write.bytes, "content");
        Ok(Projection {
            data_dirs,
            content,
            write,
        })
    }

    pub fn openmw_config_bind_preview(
        &mut self,
        _request: OpenMwConfigBindRequest,
    ) -> Result<OpenMwConfigBindPreview, OpenMwConfigError> {
        Err(refused(Code::UnsupportedTarget))
    }

    pub fn openmw_config_bind_apply(
        &mut self,
        _preview: OpenMwConfigBindPreview,
    ) -> Result<PathBuf, OpenMwConfigError> {
        Err(refused(Code::UnsupportedTarget))
    }

    pub fn openmw_config_project_bound_preview(
        &mut self,
        _request: OpenMwConfigBoundProjectRequest,
    ) -> Result<OpenMwConfigProjectPreview, OpenMwConfigError> {
        Err(refused(Code::UnsupportedTarget))
    }

    pub fn openmw_config_project_preview(
        &mut self,
        request: OpenMwConfigProjectRequest,
    ) -> Result<OpenMwConfigProjectPreview, OpenMwConfigError> {
        let binding = self.profile_binding(&request)?;
        let projection = self.build_projection(&request, &binding)?;
        Ok(OpenMwConfigProjectPreview {
            request,
            revision: binding.snapshot.revision,
            loadorder: token(&binding.loadorder),
            groundcover: binding.groundcover.as_deref().map(token),
            managed: projection.write.managed(),
            data_dirs: projection.data_dirs,
            content: projection.content,
            write: projection.write,
        })
    }

    pub fn openmw_config_project_apply(
        &mut self,
        preview: OpenMwConfigProjectPreview,
    ) -> Result<OpenMwConfigApplied, OpenMwConfigError> {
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
            existing_document(&preview.request.destination).map_err(|_| stale())?;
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
                OpenMwConfigError::Refused(Code::InvalidRequest) => stale(),
                other => other,
            })?;
        if projection.write.current() != preview.write.current()
            || projection.write.rendered() != preview.write.rendered()
            || projection.write.parent_identity != preview.write.parent_identity
        {
            return Err(stale());
        }

        self.openmw_config_apply(preview.write)
    }

    pub fn openmw_config_preview(
        &self,
        request: OpenMwConfigPreviewRequest,
    ) -> Result<OpenMwConfigPreview, OpenMwConfigError> {
        let OpenMwConfigPreviewRequest { destination, plan } = request;
        let (current_bytes, parent_identity) = existing_document(&destination)?;
        let bytes =
            render_config(&current_bytes, &plan).map_err(|_| refused(Code::InvalidRequest))?;
        let managed = managed_counts(&bytes);
        Ok(OpenMwConfigPreview {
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

    pub fn openmw_config_apply(
        &mut self,
        preview: OpenMwConfigPreview,
    ) -> Result<OpenMwConfigApplied, OpenMwConfigError> {
        let OpenMwConfigPreview {
            current,
            rendered,
            managed: _,
            destination,
            parent,
            parent_identity,
            bytes,
        } = preview;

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

        let nonce = sibling_nonce();
        let temp = format!(".{OPENMW_CONFIG_NAME}.{nonce}.tmp");
        let retain = format!(".{OPENMW_CONFIG_NAME}.{nonce}.old");
        let temp_path = parent.join(&temp);
        stage_sibling(&temp_path, &bytes).map_err(|_| refused(Code::Io))?;

        let published = match effects::publish_document_protected(
            &directory,
            &parent,
            OPENMW_CONFIG_NAME,
            &temp,
            &retain,
        ) {
            Ok(outcome) => outcome,
            Err(_) => {
                let _ = fs::remove_file(&temp_path);
                return Err(refused(Code::Io));
            }
        };
        let (published, retained) = published;
        let retained_path = parent.join(retained);

        // Nothing is rolled back. A reread that misses the reviewed bytes, or a
        // helper that did not confirm publication, is an uncertain outcome with
        // the actual retained pre-image.
        let confirmed = read_document(&destination).is_ok_and(|read| read == bytes);
        if published == DocumentPublish::Uncertain || !confirmed {
            return Err(OpenMwConfigError::Uncertain { retained_path });
        }
        Ok(OpenMwConfigApplied {
            document: rendered,
            retained_path,
        })
    }
}
