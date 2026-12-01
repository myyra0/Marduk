//! Positional argument and directory rules for the local xEdit-style tool.
//!
//! The reviewed executable receives one positional `-d:` argument naming the
//! Data view it may read, and runs from its own directory. That is the whole
//! command line: there is no shell, no script directory, no user-supplied
//! argument and no prefix translation in this slice. QuickAutoClean appends the
//! two batch switches after the data argument.
//!
//! The tool writes only into the Data view it was given. The workspace gives it
//! an app-owned staging view copied from the reviewed marker, then promotes the
//! one named artifact to reviewed generated output; see
//! `docs/contracts/m3-local-tools.md`.

use std::path::{Path, PathBuf};

/// Stable tool-family token named in a reviewed plan.
pub const TOOL: &str = "xedit";

/// The only output name the route reads from the tool's Data view and may
/// promote. A different name is never treated as the tool's result.
pub const ARTIFACT: &str = "xedit-output.esp";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// One interactive session; the tool decides what to write.
    Interactive,
    /// Batch clean: load, clean and exit without a window.
    QuickAutoCleanAll,
}

impl Mode {
    pub fn parse(value: &str) -> Result<Self, Error> {
        match value {
            "interactive" => Ok(Self::Interactive),
            "quickautoclean_all" => Ok(Self::QuickAutoCleanAll),
            _ => Err(Error::Mode),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Interactive => "interactive",
            Self::QuickAutoCleanAll => "quickautoclean_all",
        }
    }
}

/// The reviewed values one invocation is built from.
pub struct Invocation<'a> {
    /// Absolute reviewed executable. A relative spelling is refused; no PATH
    /// lookup ever resolves it.
    pub executable: &'a Path,
    /// Absolute Data view the tool may read and write.
    pub data: &'a Path,
    pub mode: Mode,
}

/// The exact command line and working directory. `argv[0]` is the executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub executable: PathBuf,
    pub argv: Vec<String>,
    pub working_directory: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The mode token is not one this tool family declares.
    Mode,
    /// The executable or Data path is relative.
    RelativePath,
    /// A reviewed path is not representable as an argument string.
    NotUtf8,
}

impl Error {
    pub fn reason(self) -> &'static str {
        match self {
            Self::Mode => "the selected tool mode is not supported",
            Self::RelativePath => "the tool executable and data view must be absolute",
            Self::NotUtf8 => "the tool path is not representable on the command line",
        }
    }
}

pub fn plan(invocation: &Invocation<'_>) -> Result<Effect, Error> {
    let executable = absolute(invocation.executable)?;
    let data = absolute(invocation.data)?;
    let executable_text = text(&executable)?;
    let data_text = text(&data)?;
    let working_directory = executable
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .ok_or(Error::RelativePath)?
        .to_path_buf();

    let mut argv = vec![executable_text.to_owned()];
    if invocation.mode == Mode::QuickAutoCleanAll {
        argv.push("-quickautoclean".to_owned());
    }
    argv.push(format!("-d:{data_text}"));
    if invocation.mode == Mode::QuickAutoCleanAll {
        // Load every configured plugin and leave when the batch ends; without
        // both switches QuickAutoClean stops at its first prompt.
        argv.push("-autoload".to_owned());
        argv.push("-autoexit".to_owned());
    }

    Ok(Effect {
        executable,
        argv,
        working_directory,
    })
}

fn absolute(path: &Path) -> Result<PathBuf, Error> {
    if !path.is_absolute() {
        return Err(Error::RelativePath);
    }
    Ok(path.to_path_buf())
}

fn text(path: &Path) -> Result<&str, Error> {
    path.to_str().ok_or(Error::NotUtf8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invocation<'a>(executable: &'a Path, data: &'a Path, mode: Mode) -> Invocation<'a> {
        Invocation {
            executable,
            data,
            mode,
        }
    }

    /// Native absolute paths; `is_absolute` is false for a Unix-style spelling
    /// on Windows, and the plan must accept the platform's own spelling.
    fn layout() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let tools = root.path().join("tools");
        let data = root.path().join("run").join("Data");
        std::fs::create_dir_all(&tools).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        (root, tools.join("xedit-inert"), data)
    }

    fn text(path: &Path) -> String {
        path.to_str().unwrap().to_owned()
    }

    #[test]
    fn interactive_argv_is_the_executable_and_the_data_view() {
        let (_root, executable, data) = layout();
        let effect = plan(&invocation(&executable, &data, Mode::Interactive)).unwrap();
        assert_eq!(
            effect.argv,
            [text(&executable), format!("-d:{}", text(&data))]
        );
        assert_eq!(effect.working_directory, executable.parent().unwrap());
    }

    #[test]
    fn quickautoclean_batches_without_a_window() {
        let (_root, executable, data) = layout();
        let effect = plan(&invocation(&executable, &data, Mode::QuickAutoCleanAll)).unwrap();
        assert_eq!(
            effect.argv,
            [
                text(&executable),
                "-quickautoclean".to_owned(),
                format!("-d:{}", text(&data)),
                "-autoload".to_owned(),
                "-autoexit".to_owned(),
            ]
        );
        assert_eq!(effect.working_directory, executable.parent().unwrap());
    }

    #[test]
    fn relative_paths_are_never_resolved() {
        let data = Path::new("/run/Data");
        assert_eq!(
            plan(&invocation(
                Path::new("xedit-inert"),
                data,
                Mode::Interactive
            )),
            Err(Error::RelativePath)
        );
        assert_eq!(
            plan(&invocation(
                Path::new("/tools/xedit-inert"),
                Path::new("Data"),
                Mode::Interactive
            )),
            Err(Error::RelativePath)
        );
    }

    #[test]
    fn unknown_modes_are_refused() {
        assert_eq!(Mode::parse("interactive"), Ok(Mode::Interactive));
        assert_eq!(
            Mode::parse("quickautoclean_all"),
            Ok(Mode::QuickAutoCleanAll)
        );
        assert_eq!(Mode::parse("qac_all"), Err(Error::Mode));
        assert_eq!(Mode::parse(""), Err(Error::Mode));
    }
}
