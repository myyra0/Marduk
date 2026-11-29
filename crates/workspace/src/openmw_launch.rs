//! Native OpenMW engine launch. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use marduk_core::root_identity::{Fingerprint, NativeIdentity};
use marduk_storage::operation_journal::OpenMwConfigBinding;

use crate::openmw_config::bound_config_present;
use crate::{Code, Workspace};

#[derive(Clone, Debug)]
pub struct OpenMwLaunchRequest {
    pub installation_id: u64,
    pub executable: PathBuf,
}

#[derive(Debug)]
pub struct OpenMwLaunchPreview {
    argv: Vec<OsString>,
    working_directory: PathBuf,
    installation_id: u64,
    installation_revision: [u8; 32],
    binding: OpenMwConfigBinding,
    executable: PathBuf,
    executable_identity: NativeIdentity,
    executable_len: u64,
    executable_sha256: [u8; 32],
}

impl OpenMwLaunchPreview {
    pub fn argv(&self) -> &[OsString] {
        &self.argv
    }

    pub fn working_directory(&self) -> &Path {
        &self.working_directory
    }

    pub fn environment(&self) -> &[(OsString, OsString)] {
        &[]
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct OpenMwLaunchStarted {
    pub pid: u32,
    pub started: bool,
}

/// The reviewed executable must be an absolute regular native program. No
/// PATH search or shell is involved.
fn executable_fingerprint(path: &Path) -> Result<Fingerprint, Code> {
    if !path.is_absolute() {
        return Err(Code::InvalidPath);
    }
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(Code::MissingPrerequisite);
        }
        Err(_) => return Err(Code::Io),
    };
    if !metadata.file_type().is_file() {
        return Err(Code::MissingPrerequisite);
    }
    // The effective user must be able to start the file as itself: Windows
    // accepts only a native `.exe`, and Linux asks for effective-user execute
    // access rather than accepting any execute bit.
    if !marduk_platform::external::native_program_executable(path).map_err(|_| Code::Io)? {
        return Err(Code::MissingPrerequisite);
    }
    marduk_platform::effects::observe_external_file(path).map_err(|_| Code::Io)
}

fn stale() -> Code {
    Code::StalePlan
}

impl Workspace {
    pub fn openmw_launch_preview(
        &mut self,
        request: OpenMwLaunchRequest,
    ) -> Result<OpenMwLaunchPreview, Code> {
        let OpenMwLaunchRequest {
            installation_id,
            executable,
        } = request;
        let installation = self
            .journal
            .installation(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::TargetUnavailable)?;
        let definition =
            crate::definition(&installation.game_key).ok_or(Code::TargetUnavailable)?;
        if !definition.config_only {
            return Err(Code::UnsupportedTarget);
        }
        let installation_revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::TargetUnavailable)?;
        let binding = self
            .journal
            .openmw_config_binding(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::MissingPrerequisite)?;
        if !bound_config_present(&binding) {
            return Err(Code::TargetUnavailable);
        }
        marduk_platform::reopen_installation(
            &installation.locator,
            &definition.layout,
            &installation.installation,
            &installation.data,
        )
        .map_err(|_| Code::TargetUnavailable)?;

        let fingerprint = executable_fingerprint(&executable)?;
        let working_directory = binding
            .destination
            .parent()
            .ok_or(Code::TargetUnavailable)?
            .to_owned();
        let argv = vec![
            executable.clone().into_os_string(),
            OsString::from("--replace"),
            OsString::from("config"),
            OsString::from("--config"),
            working_directory.clone().into_os_string(),
        ];
        Ok(OpenMwLaunchPreview {
            argv,
            working_directory,
            installation_id,
            installation_revision,
            binding,
            executable,
            executable_identity: fingerprint.identity,
            executable_len: fingerprint.len,
            executable_sha256: fingerprint.sha256,
        })
    }

    pub fn openmw_launch_apply(
        &mut self,
        preview: OpenMwLaunchPreview,
    ) -> Result<OpenMwLaunchStarted, Code> {
        let revision = self
            .journal
            .installation_revision(preview.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        if revision != preview.installation_revision {
            return Err(stale());
        }
        let binding = self
            .journal
            .openmw_config_binding(preview.installation_id)
            .map_err(|_| stale())?;
        if binding.as_ref() != Some(&preview.binding) || !bound_config_present(&preview.binding) {
            return Err(stale());
        }
        let installation = self
            .journal
            .installation(preview.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        let definition = crate::definition(&installation.game_key).ok_or_else(stale)?;
        if !definition.config_only {
            return Err(stale());
        }
        marduk_platform::reopen_installation(
            &installation.locator,
            &definition.layout,
            &installation.installation,
            &installation.data,
        )
        .map_err(|_| stale())?;

        let fingerprint = executable_fingerprint(&preview.executable).map_err(|_| stale())?;
        if fingerprint.identity != preview.executable_identity
            || fingerprint.len != preview.executable_len
            || fingerprint.sha256 != preview.executable_sha256
        {
            return Err(stale());
        }

        let pid = marduk_platform::external::spawn_external(
            &preview.executable,
            &preview.argv,
            &preview.working_directory,
        )
        .map_err(|_| Code::Io)?;
        Ok(OpenMwLaunchStarted { pid, started: true })
    }
}
