//! Reviewed external program launch. See `docs/contracts/m3-openmw-config.md`.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use marduk_core::root_identity::{Fingerprint, NativeIdentity};
use marduk_games::LaunchCapability;
use marduk_storage::operation_journal::ConfigBinding;

use crate::config_deploy::{ConfigError, ConfigProjectPreview, bound_config_present};
use crate::{Code, Workspace};

#[derive(Clone, Debug)]
pub struct ExternalLaunchRequest {
    pub installation_id: u64,
    pub executable: PathBuf,
}

#[derive(Debug)]
pub struct ExternalLaunchPreview {
    argv: Vec<OsString>,
    working_directory: PathBuf,
    installation_id: u64,
    installation_revision: [u8; 32],
    binding: ConfigBinding,
    executable: PathBuf,
    executable_identity: NativeIdentity,
    executable_len: u64,
    executable_sha256: [u8; 32],
}

impl ExternalLaunchPreview {
    pub fn argv(&self) -> &[OsString] {
        &self.argv
    }

    pub fn working_directory(&self) -> &Path {
        &self.working_directory
    }

    pub fn environment(&self) -> &[(OsString, OsString)] {
        &[]
    }

    pub fn installation_id(&self) -> u64 {
        self.installation_id
    }

    /// The reviewed engine, for desktop state to remember between Play presses.
    pub fn program(&self) -> ExternalProgram {
        ExternalProgram {
            path: self.executable.clone(),
            identity: self.executable_identity,
            len: self.executable_len,
            sha256: self.executable_sha256,
        }
    }
}

/// An engine path with the native evidence recorded when it was picked or
/// reviewed. Desktop state keeps it for the process lifetime so a later Play
/// skips the picker; reuse rechecks the evidence first.
#[derive(Clone, Debug)]
pub struct ExternalProgram {
    path: PathBuf,
    identity: NativeIdentity,
    len: u64,
    sha256: [u8; 32],
}

impl ExternalProgram {
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn from_fingerprint(path: PathBuf, fingerprint: Fingerprint) -> Self {
        Self {
            path,
            identity: fingerprint.identity,
            len: fingerprint.len,
            sha256: fingerprint.sha256,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ExternalLaunchStarted {
    pub pid: u32,
    pub started: bool,
}

/// A refused combined Play. `Refused` and `Uncertain` leave the process
/// unstarted; `Uncertain` means publication may already have happened.
/// `NotStarted` means publication was confirmed and only the spawn failed.
#[derive(Debug, PartialEq, Eq)]
pub enum ExternalPlayError {
    Refused(Code),
    Uncertain { retained_path: PathBuf },
    NotStarted { code: Code },
}

impl From<ConfigError> for ExternalPlayError {
    fn from(error: ConfigError) -> Self {
        match error {
            ConfigError::Refused(code) => Self::Refused(code),
            ConfigError::Uncertain { retained_path } => Self::Uncertain { retained_path },
        }
    }
}

/// The reviewed executable must be an absolute regular native program. No
/// PATH search or shell is involved.
pub(crate) fn executable_fingerprint(path: &Path) -> Result<Fingerprint, Code> {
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

/// Observe a picked engine without spawning it. A path that cannot be
/// fingerprinted is not remembered; the launch preview still refuses it later.
pub fn external_program_identity(path: &Path) -> Result<ExternalProgram, Code> {
    let fingerprint = executable_fingerprint(path)?;
    Ok(ExternalProgram::from_fingerprint(
        path.to_owned(),
        fingerprint,
    ))
}

impl Workspace {
    /// True when the remembered engine is still exactly the file that was
    /// picked or reviewed.
    pub fn external_program_current(&self, program: &ExternalProgram) -> bool {
        match executable_fingerprint(&program.path) {
            Ok(fingerprint) => {
                fingerprint.identity == program.identity
                    && fingerprint.len == program.len
                    && fingerprint.sha256 == program.sha256
            }
            Err(_) => false,
        }
    }

    pub fn external_launch_preview(
        &mut self,
        request: ExternalLaunchRequest,
    ) -> Result<ExternalLaunchPreview, Code> {
        let ExternalLaunchRequest {
            installation_id,
            executable,
        } = request;
        let installation = self
            .journal
            .installation(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::TargetUnavailable)?;
        let title = self
            .game(&installation.game_key)
            .map_err(|_| Code::TargetUnavailable)?;
        let LaunchCapability::ExternalProgram(program) = title.launch() else {
            return Err(Code::UnsupportedTarget);
        };
        let installation_revision = self
            .journal
            .installation_revision(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::TargetUnavailable)?;
        let binding = self
            .journal
            .config_binding(installation_id)
            .map_err(|_| Code::TargetUnavailable)?
            .ok_or(Code::MissingPrerequisite)?;
        if !bound_config_present(&binding) {
            return Err(Code::TargetUnavailable);
        }
        marduk_platform::reopen_installation(
            &installation.locator,
            title.layout(),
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
        let mut argv = vec![executable.clone().into_os_string()];
        argv.extend(
            program
                .config_arguments()
                .iter()
                .map(|argument| OsString::from(*argument)),
        );
        argv.push(working_directory.clone().into_os_string());
        Ok(ExternalLaunchPreview {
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

    /// Recheck every reviewed launch input without spawning. The combined
    /// external-play Apply runs this before it writes anything.
    fn validate_launch(&mut self, preview: &ExternalLaunchPreview) -> Result<(), Code> {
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
            .config_binding(preview.installation_id)
            .map_err(|_| stale())?;
        if binding.as_ref() != Some(&preview.binding) || !bound_config_present(&preview.binding) {
            return Err(stale());
        }
        let installation = self
            .journal
            .installation(preview.installation_id)
            .map_err(|_| stale())?
            .ok_or_else(stale)?;
        let title = self.game(&installation.game_key).map_err(|_| stale())?;
        if !matches!(title.launch(), LaunchCapability::ExternalProgram(_)) {
            return Err(stale());
        }
        marduk_platform::reopen_installation(
            &installation.locator,
            title.layout(),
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
        Ok(())
    }

    pub fn external_launch_apply(
        &mut self,
        preview: ExternalLaunchPreview,
    ) -> Result<ExternalLaunchStarted, Code> {
        self.validate_launch(&preview)?;
        spawn_launch(&preview)
    }

    /// One reviewed external-play Apply: both the profile projection and the
    /// launch are rechecked before anything is written, the config is then
    /// published, and the reviewed program is spawned only after confirmed
    /// publication.
    pub fn external_play_apply(
        &mut self,
        projection: ConfigProjectPreview,
        launch: ExternalLaunchPreview,
    ) -> Result<ExternalLaunchStarted, ExternalPlayError> {
        if projection.installation_id() != launch.installation_id() {
            return Err(ExternalPlayError::Refused(stale()));
        }
        self.validate_launch(&launch)
            .map_err(ExternalPlayError::Refused)?;
        // Revalidates the projection inputs before publishing the config.
        self.config_project_apply(projection)?;
        spawn_launch(&launch).map_err(|code| ExternalPlayError::NotStarted { code })
    }
}

fn spawn_launch(preview: &ExternalLaunchPreview) -> Result<ExternalLaunchStarted, Code> {
    let pid = marduk_platform::external::spawn_external(
        &preview.executable,
        &preview.argv,
        &preview.working_directory,
    )
    .map_err(|_| Code::Io)?;
    Ok(ExternalLaunchStarted { pid, started: true })
}

fn me3_candidate(path: &Path) -> Option<(PathBuf, Fingerprint)> {
    let absolute = fs::canonicalize(path).ok()?;
    let fingerprint = executable_fingerprint(&absolute).ok()?;
    Some((absolute, fingerprint))
}

/// Resolve the me3 CLI from an explicit proof path, then the host convention
/// `~/.local/bin/me3`, then `PATH`. No shell is consulted.
pub(crate) fn review_me3_program(explicit: Option<&Path>) -> Option<(PathBuf, Fingerprint)> {
    if let Some(path) = explicit {
        return me3_candidate(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let candidate = Path::new(&home).join(".local/bin").join("me3");
        if let Some(program) = me3_candidate(&candidate) {
            return Some(program);
        }
    }
    let name = if cfg!(windows) { "me3.exe" } else { "me3" };
    for directory in std::env::split_paths(&std::env::var_os("PATH")?) {
        let candidate = directory.join(name);
        if let Some(program) = me3_candidate(&candidate) {
            return Some(program);
        }
    }
    None
}

/// The reviewed loader command. The Steam Play values pin the same prefix and
/// runtime the game route recorded; me3 discovers Proton itself.
pub(crate) fn me3_launch_command(
    program: &Path,
    args: &[String],
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))] route: Option<
        &marduk_platform::steam::ProtonRoute,
    >,
) -> Command {
    let mut command = Command::new(program);
    command.args(args);
    #[cfg(target_os = "linux")]
    if let Some(route) = route {
        command.env("STEAM_COMPAT_CLIENT_INSTALL_PATH", &route.client_root);
        command.env("STEAM_COMPAT_DATA_PATH", &route.compatdata);
        command.env("STEAM_COMPAT_INSTALL_PATH", &route.game_root);
        command.env("STEAM_COMPAT_APP_ID", route.app_id.to_string());
        command.env("SteamAppId", route.app_id.to_string());
        command.env("SteamGameId", route.app_id.to_string());
    }
    command
}
