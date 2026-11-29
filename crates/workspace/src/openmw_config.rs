//! API-only OpenMW config review and publication. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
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
    let parent_metadata = match fs::symlink_metadata(parent) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Err(refused(Code::TargetUnavailable));
        }
        Err(_) => return Err(refused(Code::Io)),
    };
    if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
        return Err(refused(Code::InvalidPath));
    }
    // A link anywhere in the chain makes the identity lookup fail.
    let parent_identity =
        effects::directory_identity(parent).map_err(|_| refused(Code::InvalidPath))?;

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

/// Stage the reviewed bytes as one exclusively created, flushed sibling.
fn stage_sibling(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all());
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

impl Workspace {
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

        let published = match effects::publish_document(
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
