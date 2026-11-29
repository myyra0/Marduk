//! D-17 safety witnesses: strict source evidence and apply re-checks.

#![cfg(target_os = "linux")]

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use marduk_workspace::{Envelope, Purpose, Workspace};
use serde_json::{Value, json};
use support::{expect_code, expect_error, expect_ok, message, ok, send};

const TITLE: &str = "Skyrim Special Edition";
const APP_ID: u32 = 489830;
const ASSET: &str = "Data/textures/base.dds";
static SERIAL: Mutex<()> = Mutex::new(());

struct Fixture {
    temp: tempfile::TempDir,
    source: PathBuf,
    workspace: Workspace,
    id: String,
    revision: String,
    _serial: MutexGuard<'static, ()>,
}

impl Fixture {
    fn new() -> Self {
        let serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let client = temp.path().join("client");
        let library = temp.path().join("old-library");
        let steamapps = library.join("steamapps");
        let source = steamapps.join("common").join(TITLE);
        game_at(&source);
        manifest(&steamapps, APP_ID, APP_ID, TITLE);
        fs::create_dir_all(client.join("steamapps")).unwrap();
        fs::write(
            client.join("steamapps/libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
                library.display()
            ),
        )
        .unwrap();

        let mut workspace = Workspace::open(&app).unwrap();
        let scan = workspace.proof().scan_installations(&[client]).unwrap();
        assert_eq!(scan.candidates.len(), 1);
        let status = ok(
            &mut workspace,
            "setup",
            json!({ "selectionId": scan.candidates[0].selection_id }),
        );
        let id = text(&status["installation"]["id"]).to_owned();
        let revision = text(&listed(&mut workspace)[0]["revision"]).to_owned();
        assert_eq!(listed(&mut workspace)[0]["target"]["available"], true);
        Self {
            temp,
            source,
            workspace,
            id,
            revision,
            _serial: serial,
        }
    }

    fn destination(&self) -> PathBuf {
        let steamapps = self.temp.path().join("new-library/steamapps");
        let root = steamapps.join("common").join(TITLE);
        game_at(&root);
        manifest(&steamapps, APP_ID, APP_ID, TITLE);
        root
    }

    fn park_source(&mut self) -> PathBuf {
        let parked = self.temp.path().join("parked");
        fs::rename(&self.source, &parked).unwrap();
        let steamapps = self.source.parent().unwrap().parent().unwrap();
        fs::remove_file(steamapps.join(format!("appmanifest_{APP_ID}.acf"))).unwrap();
        assert_eq!(listed(&mut self.workspace)[0]["target"]["available"], false);
        parked
    }

    fn review(&mut self, path: &Path) -> Envelope<Value> {
        let selection_id = self
            .workspace
            .remember_selection(Purpose::Installation, path.to_owned())
            .unwrap()
            .to_string();
        self.preview(json!({ "kind": "replace", "selectionId": selection_id }))
    }

    fn preview(&mut self, destination: Value) -> Envelope<Value> {
        preview(&mut self.workspace, &self.id, &self.revision, destination)
    }

    fn apply(&mut self, review: &Value) -> Envelope<Value> {
        apply(&mut self.workspace, &self.id, review)
    }

    fn refuse_without_write(&mut self, error: &Value, expected: &str) {
        let rows = listed(&mut self.workspace);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["revision"], self.revision);
        assert_eq!(rows[0]["id"], self.id);
        expect_code(error, expected);
    }
}

/// Restore the recorded source's permissions so the temporary tree can be
/// removed even when an assertion fails early.
struct RestoreMode {
    path: PathBuf,
    mode: u32,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.mode));
    }
}

fn game_at(path: &Path) {
    fs::create_dir_all(path.join("Data/textures")).unwrap();
    fs::write(path.join(ASSET), b"base\n").unwrap();
    fs::write(path.join("SkyrimSE.exe"), b"fixture\n").unwrap();
}

fn manifest(steamapps: &Path, file_id: u32, app_id: u32, directory: &str) {
    fs::write(
        steamapps.join(format!("appmanifest_{file_id}.acf")),
        format!(r#""AppState" {{ "appid" "{app_id}" "installdir" "{directory}" }}"#),
    )
    .unwrap();
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn listed(workspace: &mut Workspace) -> Vec<Value> {
    ok(workspace, "list_installations", json!({}))
        .as_array()
        .unwrap()
        .clone()
}

fn preview(workspace: &mut Workspace, id: &str, at: &str, destination: Value) -> Envelope<Value> {
    send(
        workspace,
        "game_reconfigure_preview",
        json!({ "installationId": id, "at": at, "destination": destination }),
    )
}

fn apply(workspace: &mut Workspace, id: &str, review: &Value) -> Envelope<Value> {
    send(
        workspace,
        "game_reconfigure_apply",
        json!({ "installationId": id, "planId": review["id"] }),
    )
}

#[test]
fn replace_refuses_when_the_source_probe_is_unverifiable() {
    let mut f = Fixture::new();
    let _restore = RestoreMode {
        path: f.source.clone(),
        mode: 0o755,
    };
    fs::set_permissions(&f.source, fs::Permissions::from_mode(0o000)).unwrap();
    let target = f.destination();

    // The recorded root exists but cannot be opened or compared, so its
    // unavailability is not evidence that Steam moved it.
    let error = expect_error(f.review(&target));
    f.refuse_without_write(&error, "TargetUnavailable");
    assert!(
        message(&error).contains("proved moved"),
        "the refusal must name the unproved move, not still-binding: {error}"
    );
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], false);
}

#[test]
fn replace_refuses_a_case_variant_data_directory_as_unverifiable() {
    let mut f = Fixture::new();
    let target = f.destination();

    // A reviewed replacement exists while the source is away.
    let parked = f.park_source();
    let review = expect_ok(f.review(&target));

    // The source comes back with both recorded identities intact, but its data
    // directory is spelled `data` and cannot be opened. Neither identity
    // changed, so the literal `Data` join must not be read as a move: Apply
    // and Preview must both refuse.
    fs::rename(&parked, &f.source).unwrap();
    let data = f.source.join("data");
    fs::rename(f.source.join("Data"), &data).unwrap();
    let _restore = RestoreMode {
        path: data.clone(),
        mode: 0o755,
    };
    fs::set_permissions(&data, fs::Permissions::from_mode(0o000)).unwrap();

    let error = expect_error(f.apply(&review));
    f.refuse_without_write(&error, "TargetUnavailable");
    assert!(fs::symlink_metadata(&data).unwrap().file_type().is_dir());

    // Preview refuses for the same reason and mints no plan.
    let error = expect_error(f.review(&target));
    f.refuse_without_write(&error, "TargetUnavailable");
    assert!(
        message(&error).contains("proved moved"),
        "the refusal must name the unproved move, not still-binding: {error}"
    );
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], false);
}

#[test]
fn replace_refuses_a_symlinked_recorded_location_as_unverifiable() {
    let mut f = Fixture::new();
    f.park_source();
    let target = f.destination();
    let review = expect_ok(f.review(&target));

    // The recorded path returns as a link to a different directory. The
    // no-follow walk refuses to follow it, so neither the old identity nor an
    // absent entry is proved and the replacement must not publish.
    let other = f.temp.path().join("other");
    game_at(&other);
    std::os::unix::fs::symlink(&other, &f.source).unwrap();

    let error = expect_error(f.apply(&review));
    f.refuse_without_write(&error, "TargetUnavailable");
    assert_eq!(fs::read(other.join(ASSET)).unwrap(), b"base\n");

    // Preview refuses for the same reason and leaves the plan unminted.
    let error = expect_error(f.review(&target));
    f.refuse_without_write(&error, "TargetUnavailable");
    assert!(
        message(&error).contains("proved moved"),
        "the refusal must name the unproved move, not still-binding: {error}"
    );
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], false);
}

#[test]
fn replace_apply_rechecks_a_returning_source() {
    let mut f = Fixture::new();
    let parked = f.park_source();
    let target = f.destination();
    let review = expect_ok(f.review(&target));

    // The recorded root comes back at its old path with its old identity.
    fs::rename(&parked, &f.source).unwrap();

    let error = expect_error(f.apply(&review));
    f.refuse_without_write(&error, "StalePlan");
    assert_eq!(fs::read(f.source.join(ASSET)).unwrap(), b"base\n");
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], true);
}

#[test]
fn replace_apply_rechecks_the_destination_manifest() {
    let mut f = Fixture::new();
    f.park_source();
    let target = f.destination();
    let review = expect_ok(f.review(&target));

    let steamapps = target.parent().unwrap().parent().unwrap();
    fs::remove_file(steamapps.join(format!("appmanifest_{APP_ID}.acf"))).unwrap();

    let error = expect_error(f.apply(&review));
    f.refuse_without_write(&error, "StalePlan");
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], false);
    assert_eq!(fs::read(target.join(ASSET)).unwrap(), b"base\n");
}
