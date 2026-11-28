//! Frozen G02.2 oracle: reviewed installation reconfiguration.
//!
//! These witnesses drive the composed workspace over disposable roots. The
//! native copy/list contract lives in the platform and storage tests; here the
//! public requests decide what a client may review, apply and refuse.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use marduk_games::GameTarget;
use marduk_workspace::{Code, Envelope, Purpose, Workspace};
use serde_json::{json, Value};
use support::{code, expect_ok, message, ok, send};
use zip_fixture::{ClassicZip, Record};

mod support;

const TITLE: &str = "Skyrim Special Edition";

fn game_at(root: &Path) -> PathBuf {
    fs::create_dir_all(root.join("Data/textures")).unwrap();
    fs::write(root.join("Data/textures/base.dds"), b"base\n").unwrap();
    let exe = root.join("SkyrimSE.exe");
    fs::write(&exe, b"fixture\n").unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
    root.to_path_buf()
}

fn steam_game(client: &Path, library: &Path) -> PathBuf {
    let steamapps = library.join("steamapps");
    let game = steamapps.join("common").join(TITLE);
    game_at(&game);
    fs::create_dir_all(client.join("steamapps")).unwrap();
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
            library.to_str().unwrap()
        ),
    )
    .unwrap();
    game
}

struct Fixture {
    temp: tempfile::TempDir,
    app: PathBuf,
    workspace: Workspace,
    // The workspace lane is process-wide; parallel siblings can observe a
    // released lock before this fixture's own state settles.
    _serial: MutexGuard<'static, ()>,
}

// One process-wide lane for the suite's fixtures.
static SERIAL: Mutex<()> = Mutex::new(());

impl Fixture {
    fn new() -> Self {
        let serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            workspace,
            _serial: serial,
        }
    }

    fn reopen(&self) -> Workspace {
        Workspace::open(&self.app).unwrap()
    }

    fn setup(&mut self, game: &Path) -> String {
        let status = ok(
            &mut self.workspace,
            "setup",
            json!({ "gameDir": game.to_str().unwrap() }),
        );
        status["installation"]["id"].as_str().unwrap().to_owned()
    }

    fn token(&mut self) -> String {
        ok(&mut self.workspace, "status", json!({}))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn list(&mut self) -> Vec<Value> {
        ok(&mut self.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .clone()
    }

    fn revision(&mut self, id: &str) -> String {
        self.list()
            .into_iter()
            .find(|row| row["id"] == json!(id))
            .unwrap_or_else(|| panic!("installation {id} is not registered"))["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn import_one(&mut self) -> Value {
        let profile = ok(&mut self.workspace, "status", json!({}))["profile"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let zip = self.temp.path().join("mod.zip");
        fs::write(
            &zip,
            ClassicZip::new(&[Record::file(b"textures/mod.dds", b"mod\n")]).bytes,
        )
        .unwrap();
        let token = self.token();
        let prepared = ok(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": token,
                "target": { "kind": "append", "name": "Mod" },
            }),
        );
        ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        )
    }

    fn deploy(&mut self) -> Value {
        let token = self.token();
        let preview = ok(
            &mut self.workspace,
            "deploy_preview",
            json!({ "atRevision": token, "mode": "linux_hardlink", "settings": "assets_only" }),
        );
        ok(
            &mut self.workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        )
    }

    fn preview(&mut self, id: &str, at: &str, destination: Value) -> Envelope<Value> {
        send(
            &mut self.workspace,
            "game_reconfigure_preview",
            json!({ "installationId": id, "at": at, "destination": destination }),
        )
    }

    fn apply(&mut self, id: &str, plan_id: &str) -> Envelope<Value> {
        send(
            &mut self.workspace,
            "game_reconfigure_apply",
            json!({ "installationId": id, "planId": plan_id }),
        )
    }
}

fn rebind(path: &Path) -> Value {
    json!({ "kind": "rebind", "gameDir": path.to_str().unwrap() })
}

fn relocate(path: &Path) -> Value {
    json!({ "kind": "relocate", "gameDir": path.to_str().unwrap() })
}

fn plan_id(preview: &Value) -> String {
    preview["id"]
        .as_str()
        .expect("preview carries a plan id")
        .to_owned()
}

#[test]
fn config_only_rebind_keeps_stable_id() {
    let mut fixture = Fixture::new();
    let first = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&first);
    let before = fixture.revision(&id);

    let moved = fixture.temp.path().join("second");
    fs::rename(&first, &moved).unwrap();
    // The recorded root is now unavailable; the row is not rewritten by the
    // move, so only an explicit reviewed rebind may point it at `second`.
    let listed = fixture.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["revision"], json!(before));
    assert_eq!(listed[0]["target"]["available"], json!(false));

    let preview = expect_ok(fixture.preview(&id, &before, rebind(&moved)));
    assert_eq!(preview["installationId"], json!(id));
    assert_eq!(preview["at"], json!(before));
    assert_eq!(preview["kind"], json!("rebind"));
    assert_eq!(preview["currentLabel"], json!("first"));
    assert_eq!(preview["destinationLabel"], json!("second"));
    assert_eq!(preview["sourceKept"], json!(true));
    assert!(preview.get("manifest").is_none(), "a rebind moves no bytes");

    let applied = expect_ok(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(applied["installationId"], json!(id));
    assert_eq!(applied["kind"], json!("rebind"));
    assert_eq!(applied["label"], json!("second"));
    assert_eq!(applied["sourceKept"], json!(true));
    assert_ne!(applied["at"], json!(before), "the recorded locator changed");

    let listed = fixture.list();
    assert_eq!(listed.len(), 1, "a rebind never registers a second row");
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["label"], json!("second"));
    assert_eq!(listed[0]["revision"], applied["at"]);
    assert_eq!(listed[0]["target"]["available"], json!(true));

    // A stale review cannot be replayed against the accepted record.
    let error = support::expect_error(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(fixture.revision(&id), applied["at"].as_str().unwrap());
}

#[test]
fn relocate_keeps_stable_id_and_preserves_source() {
    let mut fixture = Fixture::new();
    let first = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&first);
    let before = fixture.revision(&id);

    let destination = fixture.temp.path().join("relocated");
    let preview = expect_ok(fixture.preview(&id, &before, relocate(&destination)));
    assert_eq!(preview["installationId"], json!(id));
    assert_eq!(preview["at"], json!(before));
    assert_eq!(preview["kind"], json!("relocate"));
    assert_eq!(preview["destinationLabel"], json!("relocated"));
    assert_eq!(preview["sourceKept"], json!(true));
    let manifest = &preview["manifest"];
    assert!(manifest["files"].as_u64().unwrap() >= 2, "{preview}");
    assert_eq!(
        manifest["sha256"].as_str().unwrap().len(),
        64,
        "the manifest is an exact reviewed digest: {preview}"
    );
    let files = manifest["files"].as_u64().unwrap();
    let bytes = manifest["bytes"].as_u64().unwrap();
    assert!(
        bytes >= 12,
        "the manifest covers the copied bytes: {preview}"
    );

    let applied = expect_ok(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(applied["installationId"], json!(id));
    assert_eq!(applied["kind"], json!("relocate"));
    assert_eq!(applied["label"], json!("relocated"));
    assert_eq!(applied["sourceKept"], json!(true));
    assert_eq!(applied["manifest"]["files"], json!(files));
    assert_ne!(applied["at"], json!(before));

    // The source is the accepted bytes and stays in place until separate
    // cleanup; the destination is a verified copy of the same tree.
    assert_eq!(
        fs::read(first.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert_eq!(
        fs::read(destination.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert_eq!(
        fs::read(destination.join("SkyrimSE.exe")).unwrap(),
        b"fixture\n"
    );

    // Availability follows the recorded destination, not the retained source.
    let parked = fixture.temp.path().join("parked");
    fs::rename(&destination, &parked).unwrap();
    let listed = fixture.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["target"]["available"], json!(false));
}

#[test]
fn reconfigure_refuses_active_restore_binding() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    fixture.import_one();
    let deployed = fixture.deploy();
    assert_ne!(deployed["phase"], json!("prepared"));
    assert!(
        ok(&mut fixture.workspace, "status", json!({}))["activeGenerationId"].is_string(),
        "the fixture has an active generation"
    );
    let before = fixture.revision(&id);

    let error = support::expect_error(fixture.preview(&id, &before, rebind(&root)));
    assert_eq!(code(&error), "ActiveDeployment", "{error}");
    assert!(
        message(&error).contains("Recorded Restore"),
        "the refusal names Restore instead of falling through: {error}"
    );
    assert_eq!(fixture.revision(&id), before, "a refusal writes nothing");

    expect_ok(send(
        &mut fixture.workspace,
        "restore",
        json!({ "installationId": id }),
    ));
    let preview = expect_ok(fixture.preview(&id, &before, rebind(&root)));
    expect_ok(fixture.apply(&id, &plan_id(&preview)));
}

#[test]
fn reconfigure_refuses_unfinished_recovery() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    fixture.import_one();
    let before = fixture.revision(&id);

    fixture
        .workspace
        .proof()
        .set_before_effect(panic_before_effect);
    let token = fixture.token();
    let preview = expect_ok(send(
        &mut fixture.workspace,
        "deploy_preview",
        json!({ "atRevision": token, "mode": "linux_hardlink", "settings": "assets_only" }),
    ));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.send_apply(&preview);
    }));

    let mut reopened = fixture.reopen();
    let error = support::expect_error(send(
        &mut reopened,
        "game_reconfigure_preview",
        json!({ "installationId": id, "at": before, "destination": rebind(&root) }),
    ));
    assert_eq!(code(&error), "Busy", "{error}");
    assert!(
        message(&error).contains("Recover"),
        "the refusal names recovery instead of falling through: {error}"
    );

    let recovered = ok(&mut reopened, "recover", json!({ "installationId": id }));
    assert_ne!(recovered["phase"], json!("applying"));
    let rerun = expect_ok(send(
        &mut reopened,
        "game_reconfigure_preview",
        json!({ "installationId": id, "at": before, "destination": rebind(&root) }),
    ));
    assert_eq!(rerun["installationId"], json!(id));
}

#[test]
fn reconfigure_refuses_unresolved_launch() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"));
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_settings_roles(Vec::new());
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let profile = fixture.token();
    let before = fixture.revision(&id);

    let launch = ok(
        &mut fixture.workspace,
        "launch_preview",
        json!({
            "installationId": id,
            "atRevision": profile,
            "executable": { "kind": "game" },
        }),
    );
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();

    let error = support::expect_error(fixture.preview(&id, &before, rebind(&root)));
    assert_eq!(code(&error), "Busy", "{error}");
    assert!(
        message(&error).contains("launch"),
        "the refusal names the unresolved launch: {error}"
    );
    // Status names the same launch so a client can offer Discard and Cleanup
    // without guessing an id from the refusal text.
    let status = ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        status["unresolvedLaunches"],
        json!([{ "launchId": launch_id, "launch": "prepared", "cleanup": "pending" }]),
        "status lists the unresolved launch: {status}"
    );

    ok(
        &mut fixture.workspace,
        "launch_discard",
        json!({ "launchId": launch_id }),
    );
    let status = ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        status["unresolvedLaunches"],
        json!([]),
        "discarding the launch empties the list: {status}"
    );
    let preview = expect_ok(fixture.preview(&id, &before, rebind(&root)));
    expect_ok(fixture.apply(&id, &plan_id(&preview)));
}

#[test]
fn launch_list_is_scoped_to_the_requested_installation() {
    let mut fixture = Fixture::new();
    let first = game_at(&fixture.temp.path().join("first"));
    let first_id = fixture.setup(&first);
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"));
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Native);
    fixture.workspace.proof().set_settings_roles(Vec::new());
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let profile = fixture.token();

    let launch = ok(
        &mut fixture.workspace,
        "launch_preview",
        json!({
            "installationId": first_id,
            "atRevision": profile,
            "executable": { "kind": "game" },
        }),
    );
    let launch_id = launch["launchId"].as_str().unwrap().to_owned();

    // A second registration becomes selected; the first installation's launch
    // stays recorded and must not appear in the second installation's list.
    let second = game_at(&fixture.temp.path().join("second"));
    let second_id = fixture.setup(&second);

    let first_list = ok(
        &mut fixture.workspace,
        "launch_list",
        json!({ "installationId": first_id }),
    );
    assert_eq!(
        first_list,
        json!([{ "launchId": launch_id, "launch": "prepared", "cleanup": "pending" }]),
        "the first installation lists its own unresolved launch"
    );
    let second_list = ok(
        &mut fixture.workspace,
        "launch_list",
        json!({ "installationId": second_id }),
    );
    assert_eq!(
        second_list,
        json!([]),
        "the other installation lists no launch it does not own"
    );
    let status = ok(&mut fixture.workspace, "status", json!({}));
    assert_eq!(
        status["unresolvedLaunches"],
        json!([]),
        "status follows the selected second installation"
    );
}

#[test]
fn default_path_changes_future_only() {
    let mut fixture = Fixture::new();
    let registered = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&registered);
    let before = fixture.revision(&id);

    // A different discovery root is a changed client input. It may produce new
    // candidates, but it never rewrites an existing registration.
    let client = fixture.temp.path().join("steam");
    let library = fixture.temp.path().join("library");
    let discovered = steam_game(&client, &library);
    let scan = fixture
        .workspace
        .proof()
        .scan_installations(&[client])
        .unwrap();
    assert_eq!(scan.candidates.len(), 1, "one candidate in the new root");
    let selected = scan.candidates[0].selection_id.clone();
    let listed = fixture.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["revision"], json!(before));
    assert_eq!(listed[0]["label"], json!("first"));
    assert_eq!(listed[0]["target"]["available"], json!(true));

    let second = ok(
        &mut fixture.workspace,
        "setup",
        json!({ "selectionId": selected }),
    );
    assert_ne!(second["installation"]["id"], json!(id));
    let listed = fixture.list();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["revision"], json!(before));
    assert_eq!(listed[0]["selected"], json!(false));
    assert_eq!(listed[1]["selected"], json!(true));

    // The reviewed change still binds the original recorded root; discovery
    // only decided which candidates were offered.
    let preview = expect_ok(fixture.preview(&id, &before, rebind(&registered)));
    assert_eq!(preview["installationId"], json!(id));
    assert_eq!(preview["currentLabel"], json!("first"));
    let applied = expect_ok(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(applied["installationId"], json!(id));
    assert_eq!(applied["at"], json!(before), "a no-op rebind is stable");
    assert_eq!(fixture.list()[0]["revision"], json!(before));
    assert!(discovered.is_dir());
}

#[test]
fn apply_refuses_work_recorded_after_preview() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    fixture.import_one();
    let before = fixture.revision(&id);

    let preview = expect_ok(fixture.preview(&id, &before, rebind(&root)));
    // Work starts between the review and Apply: the plan must not publish.
    fixture.deploy();
    let error = support::expect_error(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "ActiveDeployment", "{error}");
    assert!(
        message(&error).contains("Recorded Restore"),
        "Apply names Restore too: {error}"
    );
    assert_eq!(fixture.revision(&id), before);
}

#[test]
fn stale_plan_writes_nothing() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let before = fixture.revision(&id);

    let moved = fixture.temp.path().join("moved");
    fs::rename(&root, &moved).unwrap();
    let preview = expect_ok(fixture.preview(&id, &before, rebind(&moved)));

    // Replace the reviewed destination with a different physical game before
    // Apply. The recorded row still names the old root.
    let parked = fixture.temp.path().join("parked");
    fs::rename(&moved, &parked).unwrap();
    game_at(&moved);

    let error = support::expect_error(fixture.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(
        fs::read(moved.join("SkyrimSE.exe")).unwrap(),
        b"fixture\n",
        "the unreviewed destination is untouched"
    );
    let listed = fixture.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(listed[0]["revision"], json!(before));
    assert_eq!(listed[0]["target"]["available"], json!(false));
}

#[test]
fn rebind_refuses_a_different_installation() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let before = fixture.revision(&id);
    let other = game_at(&fixture.temp.path().join("other"));

    let error = support::expect_error(fixture.preview(&id, &before, rebind(&other)));
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    let listed = fixture.list();
    assert_eq!(listed[0]["revision"], json!(before));
    assert_eq!(listed[0]["target"]["available"], json!(true));
    assert!(other.join("SkyrimSE.exe").is_file());
}

#[test]
fn relocate_refuses_an_existing_target() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let before = fixture.revision(&id);
    let occupied = game_at(&fixture.temp.path().join("occupied"));
    fs::write(occupied.join("Data/textures/keep.dds"), b"keep\n").unwrap();

    let error = support::expect_error(fixture.preview(&id, &before, relocate(&occupied)));
    assert_eq!(code(&error), "TargetCollision", "{error}");
    assert_eq!(
        fs::read(occupied.join("Data/textures/keep.dds")).unwrap(),
        b"keep\n"
    );
    assert_eq!(fixture.revision(&id), before);
}

impl Fixture {
    fn send_apply(&mut self, preview: &Value) {
        let _ = send(
            &mut self.workspace,
            "deploy_apply",
            json!({ "planId": preview["id"] }),
        );
    }
}

fn panic_before_effect() {
    panic!("cut before the first deployment effect");
}

fn fake_wrapper(directory: &Path) -> PathBuf {
    fs::create_dir_all(directory).unwrap();
    let path = directory.join("bwrap");
    fs::write(
        &path,
        "#!/bin/sh\ncase \"$*\" in\n  *--help*) printf '  --bind\\n  --dev-bind\\n'; exit 0;;\n  *) exit 0;;\nesac\n",
    )
    .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

#[test]
fn invalid_reconfigure_shapes_are_invalid_request() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let at = fixture.revision(&id);

    for args in [
        json!({ "installationId": id, "at": at, "destination": { "kind": "rebind" } }),
        json!({
            "installationId": id,
            "at": at,
            "destination": { "kind": "rebind", "gameDir": "", },
        }),
        json!({
            "installationId": id,
            "at": at,
            "destination": { "kind": "relocate", "selectionId": "1" },
        }),
        json!({ "installationId": id, "at": at, "destination": { "kind": "move" } }),
        json!({ "installationId": id, "at": at }),
    ] {
        match send(
            &mut fixture.workspace,
            "game_reconfigure_preview",
            args.clone(),
        ) {
            Envelope::Error { error } => assert_eq!(
                error.code,
                Code::InvalidRequest,
                "arguments: {args}, got {error:?}"
            ),
            Envelope::Ok { result } => panic!("invalid shape was accepted: {args} -> {result}"),
        }
    }
    assert_eq!(fixture.revision(&id), at);
}

#[test]
fn purpose_installations_are_still_bound_by_picker() {
    let mut fixture = Fixture::new();
    let root = game_at(&fixture.temp.path().join("first"));
    let id = fixture.setup(&root);
    let at = fixture.revision(&id);

    let picked = fixture
        .workspace
        .remember_selection(Purpose::Installation, root.clone())
        .unwrap()
        .to_string();
    let preview = expect_ok(send(
        &mut fixture.workspace,
        "game_reconfigure_preview",
        json!({
            "installationId": id,
            "at": at,
            "destination": { "kind": "rebind", "selectionId": picked },
        }),
    ));
    assert_eq!(preview["installationId"], json!(id));
    assert_eq!(preview["kind"], json!("rebind"));
}
