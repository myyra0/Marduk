//! API-only OpenMW config review and publication. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use marduk_core::root_identity::RootIdentity;
use marduk_games::openmw::{ConfigPlan, render_config};
use marduk_platform::effects::{self, DocumentPublish};
use sha2::{Digest, Sha256};

use crate::{Code, Workspace};

const OPENMW_CONFIG_NAME: &str = "openmw.cfg";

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

/// Opaque profile projection consumed by apply.
#[derive(Debug)]
pub struct OpenMwConfigProjectPreview {
    managed: OpenMwConfigCounts,
    data_dirs: Vec<PathBuf>,
    content: Vec<String>,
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
    pub fn openmw_config_project_preview(
        &mut self,
        _request: OpenMwConfigProjectRequest,
    ) -> Result<OpenMwConfigProjectPreview, OpenMwConfigError> {
        Err(refused(Code::UnsupportedTarget))
    }

    pub fn openmw_config_project_apply(
        &mut self,
        _preview: OpenMwConfigProjectPreview,
    ) -> Result<OpenMwConfigApplied, OpenMwConfigError> {
        Err(refused(Code::UnsupportedTarget))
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
