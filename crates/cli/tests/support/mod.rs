//! Shared fixtures and child-process helpers for the CLI integration tests.
//!
//! Each test crate compiles its own copy, so a helper unused by one of them is
//! not dead code in the crate that uses it.

#![allow(dead_code)]

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

/// One isolated catalog and game root. The shared resolver reads
/// `XDG_DATA_HOME`/`HOME` on Unix, so every subprocess is redirected here.
pub struct Fixture {
    pub temp: TempDir,
    pub data: PathBuf,
    pub game: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        Self { temp, data, game }
    }

    pub fn command(&self, cwd: &Path, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_marduk"));
        command
            .args(arguments)
            .current_dir(cwd)
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_RUNTIME_DIR", self.temp.path().join("runtime"))
            .env("HOME", self.temp.path())
            .env_remove("APPDATA")
            .env_remove("LOCALAPPDATA");
        command
    }

    pub fn run(&self, arguments: &[&str]) -> Output {
        self.command(self.temp.path(), arguments).output().unwrap()
    }

    pub fn run_at(&self, cwd: &Path, arguments: &[&str]) -> Output {
        self.command(cwd, arguments).output().unwrap()
    }

    /// Start `marduk headless` with piped stdio over this fixture.
    pub fn stdio(&self) -> Headless {
        Headless::spawn(self)
    }

    pub fn app_root(&self) -> PathBuf {
        marduk_workspace::app_data_root_in(&self.data)
    }

    pub fn game_dir(&self) -> &str {
        self.game.to_str().unwrap()
    }
}

/// The single envelope a `--json` CLI command prints.
pub fn envelope(output: &Output) -> Value {
    assert_eq!(
        output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        1,
        "expected one JSON line, stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

pub fn tree(root: &Path) -> Vec<PathBuf> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        entries.push(path.clone());
        if path.is_dir() {
            entries.extend(tree(&path));
        }
    }
    entries.sort();
    entries
}

/// One running `marduk headless` process and its request/response frames.
///
/// The child is killed on drop so a failing assertion cannot leave a writer
/// holding the instance gate.
pub struct Headless {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
}

impl Headless {
    pub fn spawn(fixture: &Fixture) -> Self {
        let mut child = fixture
            .command(fixture.temp.path(), &["headless"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the headless child starts");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().map(BufReader::new);
        Self {
            child: Some(child),
            stdin,
            stdout,
        }
    }

    pub fn send(&mut self, bytes: &[u8]) {
        self.stdin
            .as_mut()
            .expect("stdin is open")
            .write_all(bytes)
            .expect("the headless child accepts the frame");
    }

    /// Send one frame value as one compact line.
    pub fn send_frame(&mut self, frame: &Value) {
        let mut line = serde_json::to_vec(frame).expect("frame serializes");
        line.push(b'\n');
        self.send(&line);
    }

    /// Send raw bytes as one line, adding the newline.
    pub fn send_line(&mut self, line: &[u8]) {
        let mut bytes = line.to_vec();
        bytes.push(b'\n');
        self.send(&bytes);
    }

    /// Read exactly one response line.
    pub fn frame(&mut self) -> Value {
        let mut line = Vec::new();
        let read = self
            .stdout
            .as_mut()
            .expect("stdout is open")
            .read_until(b'\n', &mut line)
            .expect("the headless child answers");
        assert!(
            read > 0,
            "the headless child closed stdout before the expected frame"
        );
        assert_eq!(
            line.last(),
            Some(&b'\n'),
            "a response must end on a line boundary: {}",
            String::from_utf8_lossy(&line)
        );
        serde_json::from_slice(&line).unwrap_or_else(|error| {
            panic!(
                "one JSON document per response line, got {error}: {}",
                String::from_utf8_lossy(&line)
            )
        })
    }

    /// Close the request stream without ending the process early; the server
    /// answers everything already accepted before it exits.
    pub fn close_stdin(&mut self) {
        drop(self.stdin.take());
    }

    /// Stop reading stdout. The child's next response write fails, which the
    /// server must treat as a closed client rather than retrying the effect.
    pub fn drop_stdout(&mut self) {
        drop(self.stdout.take());
    }

    pub fn finish(mut self) -> Finished {
        self.close_stdin();
        let mut trailing_stdout = String::new();
        if let Some(mut stdout) = self.stdout.take() {
            let _ = stdout.read_to_string(&mut trailing_stdout);
        }
        let mut child = self.child.take().expect("the child is still present");
        let mut stderr = String::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_string(&mut stderr);
        }
        let status = child.wait().expect("the headless child is waited");
        Finished {
            status,
            trailing_stdout,
            stderr,
        }
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Debug)]
pub struct Finished {
    pub status: ExitStatus,
    /// Any response bytes left after the frames the test read.
    pub trailing_stdout: String,
    pub stderr: String,
}

impl Finished {
    pub fn assert_clean(&self) {
        assert_eq!(
            self.status.code(),
            Some(0),
            "headless exit code, stderr: {}",
            self.stderr
        );
        assert!(
            self.trailing_stdout.is_empty(),
            "unread stdout: {}",
            self.trailing_stdout
        );
        assert!(
            self.stderr.is_empty(),
            "a clean session writes no diagnostics: {}",
            self.stderr
        );
    }
}
