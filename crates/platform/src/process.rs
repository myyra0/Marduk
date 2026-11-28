//! One reviewed local tool process.
//!
//! The caller supplies an absolute executable, an argument vector, a working
//! directory and the complete environment. There is no shell and no PATH
//! lookup: the program is resolved from the reviewed path only. The child runs
//! in its own process group so the route can tell whether anything it started
//! is still alive after the direct child exits.
//!
//! A relative program, an unspawnable program and a failed child observation
//! are typed refusals. A nonzero exit is not an error here: the caller decides
//! what the reviewed artifact and exit code mean.

use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolRunError {
    /// The reviewed path is not absolute; it is never resolved through PATH.
    ProgramNotAbsolute,
    /// The executable does not exist or cannot be executed.
    ProgramMissing,
    /// The operating system refused the spawn.
    Spawn,
    /// The child or its process group could not be observed.
    Observe,
    /// This build has no qualified native route for the reviewed run.
    Unsupported,
}

impl ToolRunError {
    pub fn reason(self) -> &'static str {
        match self {
            Self::ProgramNotAbsolute => "the tool executable must be an absolute path",
            Self::ProgramMissing => "the reviewed tool executable is missing",
            Self::Spawn => "the operating system refused the tool process",
            Self::Observe => "the tool process could not be observed",
            Self::Unsupported => "running a local tool is not qualified on this platform",
        }
    }
}

/// One reviewed invocation. Arguments are passed positionally; no string is
/// re-parsed by a shell.
pub struct ToolRun<'a> {
    pub program: &'a Path,
    pub args: &'a [String],
    pub current_dir: &'a Path,
    pub environment: &'a [(String, String)],
}

/// What the route observed after the direct child exited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolExit {
    /// The direct child's exit code, or `None` when the OS reported a signal.
    pub code: Option<i32>,
    /// No process remains in the child's process group.
    pub quiescent: bool,
}

#[cfg(target_os = "linux")]
pub fn run_tool(run: &ToolRun<'_>) -> Result<ToolExit, ToolRunError> {
    use std::os::unix::process::CommandExt;

    if !run.program.is_absolute() {
        return Err(ToolRunError::ProgramNotAbsolute);
    }
    let mut command = Command::new(run.program);
    command
        .args(run.args)
        .current_dir(run.current_dir)
        .env_clear()
        .envs(run.environment.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            ToolRunError::ProgramMissing
        }
        _ => ToolRunError::Spawn,
    })?;
    let pid = child.id();
    let status = child.wait().map_err(|_| ToolRunError::Observe)?;
    Ok(ToolExit {
        code: status.code(),
        quiescent: group_empty(pid)?,
    })
}

/// The group is empty only when the kernel reports no member. A member this
/// process may not signal is still a member.
#[cfg(target_os = "linux")]
fn group_empty(pgid: u32) -> Result<bool, ToolRunError> {
    if pgid == 0 || pgid > i32::MAX as u32 {
        return Err(ToolRunError::Observe);
    }
    let result = unsafe { libc::kill(-(pgid as libc::pid_t), 0) };
    if result == 0 {
        return Ok(false);
    }
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => Ok(true),
        Some(libc::EPERM) => Ok(false),
        _ => Err(ToolRunError::Observe),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn run_tool(_run: &ToolRun<'_>) -> Result<ToolExit, ToolRunError> {
    Err(ToolRunError::Unsupported)
}
