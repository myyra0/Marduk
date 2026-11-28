//! Frozen G02.2 relocation-safety regressions.
//!
//! These witnesses review only what a client can observe through the typed API:
//! a relocation either refuses before it writes, or publishes a destination that
//! keeps the reviewed tree and never adopts the source's ownership marker. The
//! crash witness cuts the child after the copy is verified and before the
//! record is published, then proves the retained source is still the one the
//! registration names.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, OnceLock};

use marduk_games::skyrim_se::LAYOUT;
use marduk_platform::{DEPLOYMENT_MARKER, bind_installation};
use marduk_storage::Catalog;
use marduk_workspace::{Envelope, Purpose, Workspace};
use serde_json::{Value, json};
use support::{code, expect_ok, message, ok, send};

mod support;

const CUT_APP: &str = "MARDUK_TEST_RECONFIGURE_CUT_APP";
const CUT_TARGET: &str = "MARDUK_TEST_RECONFIGURE_CUT_TARGET";
const CUT_INSTALLATION: &str = "MARDUK_TEST_RECONFIGURE_CUT_INSTALLATION";

/// A cut child inherits another fixture's catalog until exec; one process-wide
/// lane keeps this suite's crash fixture from racing its own siblings.
fn serial() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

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
    let game = steamapps.join("common").join("Skyrim Special Edition");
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

fn relocate(path: &Path) -> Value {
    json!({ "kind": "relocate", "gameDir": path.to_str().unwrap() })
}

fn plan_id(preview: &Value) -> String {
    preview["id"]
        .as_str()
        .expect("preview carries a plan id")
        .to_owned()
}

fn refusal_code(envelope: Envelope<Value>) -> Option<String> {
    match envelope {
        Envelope::Error { error } => Some(error.code.as_str().to_owned()),
        Envelope::Ok { .. } => None,
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().permissions().mode() & 0o7777
}

fn listed_revision(workspace: &mut Workspace, id: &str) -> String {
    ok(workspace, "list_installations", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(id))
        .unwrap_or_else(|| panic!("installation {id} is not registered"))["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

struct Suite {
    temp: tempfile::TempDir,
    app: PathBuf,
    workspace: Workspace,
    _serial: MutexGuard<'static, ()>,
}

impl Suite {
    fn new() -> Self {
        let serial = serial();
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

    fn setup(&mut self, game: &Path) -> String {
        let status = ok(
            &mut self.workspace,
            "setup",
            json!({ "gameDir": game.to_str().unwrap() }),
        );
        status["installation"]["id"].as_str().unwrap().to_owned()
    }

    fn revision(&mut self, id: &str) -> String {
        listed_revision(&mut self.workspace, id)
    }

    fn preview(&mut self, id: &str, at: &str, destination: Value) -> Envelope<Value> {
        send(
            &mut self.workspace,
            "game_reconfigure_preview",
            json!({ "installationId": id, "at": at, "destination": destination }),
        )
    }

    fn apply(&mut self, id: &str, plan: &str) -> Envelope<Value> {
        send(
            &mut self.workspace,
            "game_reconfigure_apply",
            json!({ "installationId": id, "planId": plan }),
        )
    }

    fn list(&mut self) -> Vec<Value> {
        ok(&mut self.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .clone()
    }
}

fn before_publish_cut() {
    std::process::exit(42);
}

/// The child re-runs this test name with the reviewed inputs and stops at the
/// publish seam, leaving the verified destination unadopted.
fn cut_child() -> Option<()> {
    let app = std::env::var_os(CUT_APP)?;
    let target = PathBuf::from(std::env::var_os(CUT_TARGET).unwrap());
    let installation = std::env::var(CUT_INSTALLATION).unwrap();
    let mut workspace = Workspace::open(Path::new(&app)).unwrap();
    workspace
        .proof()
        .set_before_reconfigure_publish(before_publish_cut);
    let at = listed_revision(&mut workspace, &installation);
    let preview = expect_ok(send(
        &mut workspace,
        "game_reconfigure_preview",
        json!({
            "installationId": installation,
            "at": at,
            "destination": relocate(&target),
        }),
    ));
    let result = send(
        &mut workspace,
        "game_reconfigure_apply",
        json!({ "installationId": installation, "planId": plan_id(&preview) }),
    );
    panic!("Apply returned before the publish cut: {result:?}");
}

#[test]
fn interrupted_staging_move_preserves_working_source() {
    if cut_child().is_some() {
        return;
    }

    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("staged");
    let cut = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "interrupted_staging_move_preserves_working_source",
        ])
        .env(CUT_APP, &suite.app)
        .env(CUT_TARGET, &destination)
        .env(CUT_INSTALLATION, &id)
        .output()
        .unwrap();
    assert_eq!(
        cut.status.code(),
        Some(42),
        "{}\n{}",
        String::from_utf8_lossy(&cut.stdout),
        String::from_utf8_lossy(&cut.stderr)
    );

    // The child copied the reviewed tree but died before publishing the record.
    assert_eq!(
        fs::read(destination.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    // The source still resolves and its bytes are intact.
    let listed = suite.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(id));
    assert_eq!(
        listed[0]["revision"],
        json!(before),
        "the record did not move"
    );
    assert_eq!(listed[0]["label"], json!("first"));
    assert_eq!(listed[0]["target"]["available"], json!(true));
    assert_eq!(
        fs::read(source.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );

    // The unadopted destination is a collision for any fresh review.
    let error = support::expect_error(suite.preview(&id, &before, relocate(&destination)));
    assert_eq!(code(&error), "TargetCollision", "{error}");
    assert_eq!(suite.revision(&id), before);
}

#[test]
fn relocate_preserves_empty_directories() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    fs::create_dir(source.join("Data/empty")).unwrap();
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    expect_ok(suite.apply(&id, &plan_id(&preview)));

    assert!(
        destination.join("Data/empty").is_dir(),
        "the relocation keeps an empty source directory"
    );
    assert_eq!(
        fs::read(destination.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert!(source.join("Data/empty").is_dir(), "the source is retained");
}

#[test]
fn root_mode_change_after_preview_is_stale() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));

    // The reviewed root mode is part of the plan; changing it before Apply is
    // a binding change, not a request to publish the old review.
    fs::set_permissions(&source, fs::Permissions::from_mode(0o700)).unwrap();

    let error = support::expect_error(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(
        !destination.exists(),
        "a stale review publishes no destination"
    );
    assert_eq!(suite.revision(&id), before, "the record did not move");
    assert_eq!(mode(&source), 0o700, "the source keeps the caller's mode");
}

#[test]
fn root_mode_change_refuses_before_the_work_state_probe() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    // Pin the source mode explicitly so the reviewed plan does not depend on
    // the process umask that created the fixture.
    fs::set_permissions(&source, fs::Permissions::from_mode(0o755)).unwrap();

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));

    // Work state and the reviewed root mode both change after the review. The
    // root mode is part of the plan and refuses as stale before the work-state
    // probe reopens the source and names the foreign marker.
    let foreign = suite.temp.path().join("foreign-app");
    bind_installation(&source, &LAYOUT)
        .unwrap()
        .claim_deployment(Catalog::open(&foreign).unwrap().id(), &foreign)
        .unwrap();
    fs::set_permissions(&source, fs::Permissions::from_mode(0o750)).unwrap();

    let error = support::expect_error(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(
        !destination.exists(),
        "a stale review publishes no destination"
    );
    assert_eq!(suite.revision(&id), before, "the record did not move");
}

#[test]
fn relocation_refuses_a_destination_root_that_is_not_exactly_0700() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));

    // A umask that clears owner read leaves the created root at `0300`: still
    // owner-only, but not the exact mode the copy promises, so it is refused
    // and removed instead of publishing a root with a different mode.
    let previous = unsafe { libc::umask(0o400) };
    let result = suite.apply(&id, &plan_id(&preview));
    unsafe { libc::umask(previous) };

    let error = support::expect_error(result);
    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    let text = message(&error);
    assert!(
        text.contains("0700") && text.contains("destination root"),
        "the refusal names the destination permission reason: {error}"
    );
    assert!(
        !text.to_lowercase().contains("steam"),
        "the destination permission refusal is not the Steam remedy: {error}"
    );
    assert!(!destination.exists(), "the non-reviewed root is removed");
    assert_eq!(suite.revision(&id), before, "the record did not move");
}

#[test]
fn unreadable_source_after_preview_is_stale() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);
    let reviewed = mode(&source);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));

    // The source root became unreadable after the review. Apply must compare
    // the reviewed root mode before it binds or traverses, not fall through to
    // a traversal error.
    fs::set_permissions(&source, fs::Permissions::from_mode(0o000)).unwrap();
    let error = support::expect_error(suite.apply(&id, &plan_id(&preview)));
    let outcome = code(&error);
    fs::set_permissions(&source, fs::Permissions::from_mode(reviewed)).unwrap();

    assert_eq!(outcome, "StalePlan", "{error}");
    assert!(
        !destination.exists(),
        "a stale review creates no destination"
    );
    assert_eq!(suite.revision(&id), before, "the record did not move");
    assert_eq!(mode(&source), reviewed, "Apply did not change the source");
}

#[test]
fn relocate_preserves_directory_and_file_modes() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let private = source.join("Data/private");
    fs::create_dir(&private).unwrap();
    fs::write(private.join("secret.dds"), b"secret\n").unwrap();
    fs::set_permissions(&private, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(
        private.join("secret.dds"),
        fs::Permissions::from_mode(0o600),
    )
    .unwrap();
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    match suite.apply(&id, &plan_id(&preview)) {
        Envelope::Ok { .. } => {
            assert_eq!(
                mode(&destination.join("Data/private")),
                0o700,
                "the destination directory keeps its reviewed mode"
            );
            assert_eq!(
                mode(&destination.join("Data/private/secret.dds")),
                0o600,
                "the destination file keeps its reviewed mode"
            );
        }
        Envelope::Error { error } => {
            // A tree whose modes cannot be reproduced is refused, never
            // published with a widened mode.
            assert_eq!(
                error.code.as_str(),
                "UnsupportedTarget",
                "an unrepresentable reviewed mode is refused: {error:?}"
            );
            assert!(
                !destination.exists(),
                "a refused relocation leaves no widened destination"
            );
        }
    }
    assert_eq!(mode(&private), 0o700, "the source tree is kept as reviewed");
    assert_eq!(fs::read(private.join("secret.dds")).unwrap(), b"secret\n");
}

#[test]
fn relocate_preview_accepts_one_use_selection() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let picked = suite
        .workspace
        .remember_selection(Purpose::Relocate, destination.clone())
        .unwrap()
        .to_string();
    let review = |suite: &mut Suite| {
        send(
            &mut suite.workspace,
            "game_reconfigure_preview",
            json!({
                "installationId": id,
                "at": before,
                "destination": { "kind": "relocate", "selectionId": picked.clone() },
            }),
        )
    };
    let preview = expect_ok(review(&mut suite));
    assert_eq!(preview["kind"], json!("relocate"));
    assert_eq!(preview["installationId"], json!(id));

    // The reviewed handle was consumed; a renderer can never replay it.
    let error = support::expect_error(review(&mut suite));
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    // The raw path stays on the CLI/direct surface and still names this target.
    let direct = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    expect_ok(suite.apply(&id, &plan_id(&direct)));
    assert_eq!(
        fs::read(destination.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
}

#[test]
fn relocate_refuses_destination_inside_source() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    fs::create_dir(source.join("sub")).unwrap();
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let lexical = source.join("sub/../new");
    let link = suite.temp.path().join("link");
    symlink(&source, &link).unwrap();
    let through_link = link.join("new");
    let lexical_code = refusal_code(suite.preview(&id, &before, relocate(&lexical)));
    let symlink_code = refusal_code(suite.preview(&id, &before, relocate(&through_link)));
    assert_eq!(
        (lexical_code.as_deref(), symlink_code.as_deref()),
        (Some("InvalidPath"), Some("InvalidPath")),
        "a destination inside the source is refused before any write"
    );
    assert!(
        !source.join("new").exists(),
        "a refused destination writes nothing into the source"
    );
    assert_eq!(suite.revision(&id), before);
}

#[test]
fn relocate_does_not_copy_ownership_marker() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    bind_installation(&source, &LAYOUT)
        .unwrap()
        .claim_deployment(Catalog::open(&suite.app).unwrap().id(), &suite.app)
        .unwrap();
    assert!(source.join(DEPLOYMENT_MARKER).is_file());
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    let applied = expect_ok(suite.apply(&id, &plan_id(&preview)));

    assert_eq!(applied["kind"], json!("relocate"));
    assert!(
        !destination.join(DEPLOYMENT_MARKER).exists(),
        "the ownership marker is not part of the reviewed tree"
    );
    assert_eq!(
        fs::read(destination.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
}

#[test]
fn apply_refuses_a_destination_that_appeared_after_preview() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("appeared");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("keep"), b"keep\n").unwrap();

    let error = support::expect_error(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "TargetCollision", "{error}");
    assert_eq!(fs::read(destination.join("keep")).unwrap(), b"keep\n");
    assert_eq!(
        fs::read(source.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert_eq!(suite.revision(&id), before);
}

#[test]
fn apply_refuses_a_source_changed_after_preview() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    fs::write(source.join("Data/textures/late.dds"), b"late\n").unwrap();

    let error = support::expect_error(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(
        !destination.exists(),
        "a stale plan does not create the destination"
    );
    assert_eq!(suite.revision(&id), before);
}

#[test]
fn relocate_preserves_a_backslash_filename() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    fs::write(source.join("Data/textures/a\\b"), b"slash\n").unwrap();
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let preview = expect_ok(suite.preview(&id, &before, relocate(&destination)));
    assert_eq!(
        preview["manifest"]["files"],
        json!(3),
        "the reviewed tree counts a literal backslash name as one file: {preview}"
    );
    let applied = expect_ok(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(applied["manifest"]["files"], json!(3));

    assert_eq!(
        fs::read(destination.join("Data/textures/a\\b")).unwrap(),
        b"slash\n",
        "the copied name keeps its literal backslash"
    );
    assert!(
        !destination.join("Data/textures/a/b").exists(),
        "a backslash in a Linux filename is not a path separator"
    );
    assert_eq!(
        fs::read(source.join("Data/textures/a\\b")).unwrap(),
        b"slash\n",
        "the source name and bytes are retained"
    );
}

#[test]
fn relocate_refuses_a_steam_managed_installation() {
    let mut suite = Suite::new();
    let client = suite.temp.path().join("steam");
    let library = suite.temp.path().join("library");
    let root = steam_game(&client, &library);
    let scan = suite
        .workspace
        .proof()
        .scan_installations(&[client])
        .unwrap();
    assert_eq!(scan.candidates.len(), 1, "one Steam candidate");
    let status = ok(
        &mut suite.workspace,
        "setup",
        json!({ "selectionId": scan.candidates[0].selection_id }),
    );
    let id = status["installation"]["id"].as_str().unwrap().to_owned();
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let error = support::expect_error(suite.preview(&id, &before, relocate(&destination)));
    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    assert!(
        !destination.exists(),
        "a refused Steam relocation creates nothing"
    );
    assert_eq!(suite.revision(&id), before);

    // A path-only rebind within the same physical install is unaffected.
    let rebind = json!({ "kind": "rebind", "gameDir": root.to_str().unwrap() });
    let preview = expect_ok(suite.preview(&id, &before, rebind));
    let applied = expect_ok(suite.apply(&id, &plan_id(&preview)));
    assert_eq!(applied["kind"], json!("rebind"));
    assert_eq!(applied["at"], json!(before));
}

#[test]
fn relocate_refuses_a_foreign_deployment_marker() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let foreign = suite.temp.path().join("foreign-app");
    bind_installation(&source, &LAYOUT)
        .unwrap()
        .claim_deployment(Catalog::open(&foreign).unwrap().id(), &foreign)
        .unwrap();
    let before = suite.revision(&id);

    let destination = suite.temp.path().join("relocated");
    let error = support::expect_error(suite.preview(&id, &before, relocate(&destination)));
    assert_eq!(code(&error), "ActiveDeployment", "{error}");
    assert!(
        message(&error).contains(foreign.to_str().unwrap()),
        "the refusal names the owning catalog: {error}"
    );
    assert!(!destination.exists(), "a refused review creates nothing");
    assert_eq!(suite.revision(&id), before);
}

#[test]
fn picker_rebind_handle_is_one_use_and_identity_bound() {
    let mut suite = Suite::new();
    let source = game_at(&suite.temp.path().join("first"));
    let id = suite.setup(&source);
    let before = suite.revision(&id);

    let picked = suite
        .workspace
        .remember_selection(Purpose::Installation, source.clone())
        .unwrap()
        .to_string();
    let preview = expect_ok(send(
        &mut suite.workspace,
        "game_reconfigure_preview",
        json!({
            "installationId": id,
            "at": before,
            "destination": { "kind": "rebind", "selectionId": picked },
        }),
    ));
    assert_eq!(preview["installationId"], json!(id));

    // The picker handle was consumed by the review.
    let error = support::expect_error(send(
        &mut suite.workspace,
        "game_reconfigure_preview",
        json!({
            "installationId": id,
            "at": before,
            "destination": { "kind": "rebind", "selectionId": picked },
        }),
    ));
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    // A handle that binds a different physical installation cannot be used.
    let other = game_at(&suite.temp.path().join("other"));
    let picked_other = suite
        .workspace
        .remember_selection(Purpose::Installation, other.clone())
        .unwrap()
        .to_string();
    let error = support::expect_error(send(
        &mut suite.workspace,
        "game_reconfigure_preview",
        json!({
            "installationId": id,
            "at": before,
            "destination": { "kind": "rebind", "selectionId": picked_other },
        }),
    ));
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    assert_eq!(suite.revision(&id), before);
    assert_eq!(
        fs::read(source.join("Data/textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert!(other.join("SkyrimSE.exe").is_file());
}
