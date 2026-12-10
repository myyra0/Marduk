#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{Envelope, Request, Workspace};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

pub struct Fixture {
    pub temp: TempDir,
    pub app: PathBuf,
    pub game: PathBuf,
    pub workspace: Workspace,
}

impl Fixture {
    pub fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
        }
    }

    pub fn reopen(&self) -> Workspace {
        Workspace::open(&self.app).unwrap()
    }

    pub fn send(&mut self, op: &str, args: Value) -> Envelope<Value> {
        send(&mut self.workspace, op, args)
    }
}

pub fn send(workspace: &mut Workspace, op: &str, args: Value) -> Envelope<Value> {
    let request: Request = serde_json::from_value(json!({ "op": op, "args": args }))
        .unwrap_or_else(|error| panic!("wire op {op:?} does not decode in this tree: {error}"));
    workspace.dispatch(request)
}

pub fn ok(workspace: &mut Workspace, op: &str, args: Value) -> Value {
    match send(workspace, op, args) {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("{op} failed: {error:?}"),
    }
}

pub fn err(workspace: &mut Workspace, op: &str, args: Value) -> Value {
    match send(workspace, op, args) {
        Envelope::Ok { result } => panic!("{op} succeeded unexpectedly: {result}"),
        Envelope::Error { error } => serde_json::to_value(error).unwrap(),
    }
}

pub fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("unexpected error: {error:?}"),
    }
}

pub fn expect_error(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result } => panic!("unexpected success: {result}"),
        Envelope::Error { error } => serde_json::to_value(error).unwrap(),
    }
}

#[track_caller]
pub fn expect_code(error: &Value, expected: &str) {
    assert_eq!(
        error["code"].as_str().unwrap_or_default(),
        expected,
        "unexpected refusal: {error}"
    );
}

pub fn code(error: &Value) -> &str {
    error["code"].as_str().unwrap()
}

pub fn message(error: &Value) -> &str {
    error["message"].as_str().unwrap_or_default()
}

pub fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Canonical positive decimal string, bounded by `i64::MAX` on the wire.
pub fn canonical_id(value: &str) -> u64 {
    let parsed: u64 = value
        .parse()
        .unwrap_or_else(|_| panic!("not a decimal wire ID: {value:?}"));
    assert_eq!(
        parsed.to_string(),
        value,
        "wire ID is not canonical: {value:?}"
    );
    assert!(parsed > 0, "wire ID must be positive: {value:?}");
    assert!(
        parsed <= i64::MAX as u64,
        "wire ID exceeds i64::MAX: {value:?}"
    );
    parsed
}
