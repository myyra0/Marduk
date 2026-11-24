//! Linux physical hardlink deployment: the frozen H01 oracle.
//!
//! These witnesses run the composed workspace service on disposable app and
//! installation trees under `TMPDIR`. The installation root must sit on a
//! qualified volume (Btrfs) and the app root must share its link domain. Run
//! them with `--ignored` and a qualified `TMPDIR`.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use marduk_workspace::{Envelope, Op, Request, Workspace};
use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"b\n";
const ONLY: &[u8] = b"only-a\n";
const EDIT: &[u8] = b"edited\n";
const WINNER: &str = "textures/winner.dds";
const ONLY_A: &str = "textures/a-only.dds";
const MODE: &str = "linux_hardlink";

fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => result,
        Envelope::Error { error, .. } => panic!("unexpected error: {error:?}"),
    }
}

fn expect_error(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => panic!("unexpected success: {result}"),
        Envelope::Error { error, .. } => serde_json::to_value(error).unwrap(),
    }
}

fn identity(path: &Path) -> (u64, u64, u64) {
    let metadata = fs::metadata(path).unwrap();
    (metadata.dev(), metadata.ino(), metadata.nlink())
}

struct Fixture {
    _subvolume: Option<Subvolume>,
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        assert!(
            marduk_platform::effects::volume_qualified(temp.path()),
            "this witness needs a qualified volume; point TMPDIR at Btrfs"
        );
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data/textures")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
        fs::write(game.join("Data/textures/untouched.txt"), b"keep\n").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        Self {
            _subvolume: None,
            temp,
            app,
            game,
            workspace,
        }
    }

    fn send(&mut self, request: Value) -> Envelope<Value> {
        self.workspace
            .dispatch(serde_json::from_value(request).unwrap())
    }

    fn setup(&mut self) -> Value {
        expect_ok(self.send(json!({
            "op": "setup",
            "args": { "gameDir": self.game.to_str().unwrap() },
        })))
    }

    /// Import one pair and order its single member, returning the revision.
    fn import_and_order(&mut self) -> u64 {
        let zip = self.temp.path().join("hardlink.zip");
        fs::write(
            &zip,
            ClassicZip::new(&[
                Record::file(WINNER.as_bytes(), POST),
                Record::file(b"textures/a-only.dds", ONLY),
            ])
            .bytes,
        )
        .unwrap();
        let prepared = expect_ok(self.send(json!({
            "op": "import_preview",
            "args": { "zip": zip.to_str().unwrap(), "name": "Hardlink", "atRevision": "0" },
        })));
        let imported = expect_ok(self.send(json!({
            "op": "import_apply",
            "args": { "importId": prepared["id"] },
        })));
        let ordered = expect_ok(self.send(json!({
            "op": "order",
            "args": {
                "atRevision": imported["revision"],
                "memberIds": [imported["members"][0]["id"].as_str().unwrap()],
            },
        })));
        ordered["revision"].as_str().unwrap().parse().unwrap()
    }

    fn preview(&mut self, revision: u64) -> Value {
        expect_ok(self.send(json!({
            "op": "deploy_preview",
            "args": { "atRevision": revision.to_string(), "mode": MODE },
        })))
    }

    fn apply(&mut self, preview: &Value) -> Value {
        expect_ok(self.send(json!({
            "op": "deploy_apply",
            "args": { "planId": preview["id"] },
        })))
    }

    fn deploy_with_preview(&mut self) -> (Value, Value) {
        self.setup();
        let revision = self.import_and_order();
        let preview = self.preview(revision);
        let operation = self.apply(&preview);
        (preview, operation)
    }

    fn deploy(&mut self) -> Value {
        self.deploy_with_preview().1
    }

    fn restore(&mut self) -> Envelope<Value> {
        self.send(json!({ "op": "restore", "args": {} }))
    }

    fn recover(&mut self) -> Envelope<Value> {
        self.send(json!({ "op": "recover", "args": {} }))
    }

    fn status(&mut self) -> Value {
        expect_ok(self.send(json!({ "op": "status", "args": {} })))
    }

    fn target(&self, relative: &str) -> PathBuf {
        self.game.join("Data").join(relative)
    }

    /// The ordinal of a planned target in canonical publish order.
    fn ordinal(preview: &Value, relative: &str) -> u32 {
        preview["files"]
            .as_array()
            .unwrap()
            .iter()
            .position(|file| file["target"]["path"] == json!(relative))
            .unwrap() as u32
    }

    fn step_dir(&self, operation: &Value, ordinal: u32) -> PathBuf {
        self.app
            .join("effects/ops")
            .join(operation["id"].as_str().unwrap())
            .join(ordinal.to_string())
            .join("forward")
    }

    fn staged_winner(&self) -> PathBuf {
        let revisions: Vec<PathBuf> = fs::read_dir(self.app.join("revisions"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(revisions.len(), 1, "one imported revision");
        revisions[0].join("payload/textures/winner.dds")
    }

    fn marker(&self) -> PathBuf {
        self.game.join(marduk_platform::DEPLOYMENT_MARKER)
    }

    fn game_bytes(&self) -> Vec<u8> {
        fs::read(self.target(WINNER)).unwrap()
    }
}

/// Create a nested Btrfs subvolume for the installation root. The parent
/// scratch must be Btrfs; the guard removes the subvolume after the test.
struct Subvolume {
    path: PathBuf,
}

impl Subvolume {
    fn create(path: &Path) -> Option<Self> {
        let status = Command::new("btrfs")
            .arg("subvolume")
            .arg("create")
            .arg(path)
            .status()
            .ok()?;
        status.success().then(|| Self {
            path: path.to_path_buf(),
        })
    }
}

impl Drop for Subvolume {
    fn drop(&mut self) {
        let _ = Command::new("btrfs")
            .arg("subvolume")
            .arg("delete")
            .arg(&self.path)
            .status();
    }
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_uses_owned_source() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(revision);
    let winner_ordinal = Fixture::ordinal(&preview, WINNER);
    let only_ordinal = Fixture::ordinal(&preview, ONLY_A);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));

    let target = fixture.target(WINNER);
    let stage = fixture.step_dir(&operation, winner_ordinal).join("stage");
    let library = fixture.staged_winner();
    let (target_dev, target_ino, target_links) = identity(&target);
    let (stage_dev, stage_ino, stage_links) = identity(&stage);
    assert_eq!(
        (target_dev, target_ino),
        (stage_dev, stage_ino),
        "the public name is a link to the operation-owned stage inode"
    );
    assert_eq!(
        (target_links, stage_links),
        (2, 2),
        "exactly one extra link"
    );
    assert_ne!(
        identity(&library).1,
        target_ino,
        "the shared library payload must never be the published inode"
    );
    println!(
        "hardlink witness: target=(dev {target_dev}, ino {target_ino}, nlink {target_links}) \
         stage=(dev {stage_dev}, ino {stage_ino}, nlink {stage_links}) library_ino={}",
        identity(&library).1
    );

    fs::write(&target, EDIT).unwrap();
    assert_eq!(
        fs::read(&library).unwrap(),
        POST,
        "editing the deployed target never writes the library"
    );
    assert_eq!(
        fs::read(fixture.target(ONLY_A)).unwrap(),
        ONLY,
        "a second target is a different inode"
    );
    let step = fixture.step_dir(&operation, winner_ordinal);
    assert_eq!(fs::read(step.join("original")).unwrap(), BASE);
    assert_eq!(fs::read(step.join("step")).unwrap(), BASE);
    assert_eq!(
        fs::read(fixture.step_dir(&operation, only_ordinal).join("stage")).unwrap(),
        ONLY,
        "the second file keeps its own working inode"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_shared_mod_edit_does_not_change_deployed() {
    let mut fixture = Fixture::new();
    let operation = fixture.deploy();
    assert_eq!(operation["phase"], json!("completed"));
    let before = identity(&fixture.target(WINNER));

    fs::write(fixture.staged_winner(), b"library edit\n").unwrap();

    assert_eq!(fixture.game_bytes(), POST);
    assert_eq!(identity(&fixture.target(WINNER)), before);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn different_link_domain_refuses_without_fallback() {
    let temp = tempfile::tempdir().unwrap();
    assert!(
        marduk_platform::effects::volume_qualified(temp.path()),
        "this witness needs a qualified volume; point TMPDIR at Btrfs"
    );
    let app = temp.path().join("app");
    let game = temp.path().join("Skyrim Special Edition");
    let subvolume = Subvolume::create(&game).unwrap_or_else(|| {
        panic!("this witness needs a Btrfs scratch so a nested subvolume can be created")
    });
    fs::create_dir_all(game.join("Data/textures")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
    let mut fixture = Fixture {
        _subvolume: Some(subvolume),
        temp,
        workspace: Workspace::open(&app).unwrap(),
        app,
        game,
    };
    fixture.setup();
    let revision = fixture.import_and_order();
    let before = identity(&fixture.target(WINNER));

    let error = expect_error(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": revision.to_string(), "mode": MODE },
    })));
    assert_eq!(
        error["code"],
        json!("UnsupportedTarget"),
        "a cross-domain layout is refused before any public write: {error}"
    );
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(
        identity(&fixture.target(WINNER)),
        before,
        "no copy bytes and no second name appeared at the target"
    );
    assert!(
        !fixture.app.join("effects/ops").exists(),
        "no operation directory was prepared for a refused domain"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs and ordinary access denial"]
fn hardlink_io_failure_does_not_commit() {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(revision);
    let parents = [fixture.game.join("Data/textures")];
    for parent in &parents {
        fs::set_permissions(parent, fs::Permissions::from_mode(0o500)).unwrap();
    }
    // A root or capability-holding test process can write through the mode
    // bits; probe the ordinary denial instead of assuming the user identity.
    let probe = parents[0].join("access-probe");
    let denied = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .is_err();
    if !denied {
        fs::remove_file(&probe).ok();
        for parent in &parents {
            fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).unwrap();
        }
        eprintln!("skipped: access denial does not apply to this test process");
        return;
    }

    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    for parent in &parents {
        fs::set_permissions(parent, fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert!(
        matches!(
            error["code"].as_str(),
            Some("Io" | "TargetUnavailable" | "RecoveryConflict")
        ),
        "a native link failure is typed, not success: {error}"
    );
    assert_eq!(fixture.game_bytes(), BASE, "the original bytes remain");
    assert!(
        !fixture.target(ONLY_A).exists(),
        "the second planned file was not published"
    );
    let status = fixture.status();
    assert_eq!(status["activeGenerationId"], Value::Null);
    assert!(
        status["pending"].is_object(),
        "the failed operation stays recorded for recovery: {status}"
    );

    // Recovery settles the blocked operation without a success commit.
    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered["kind"], json!("deploy"));
    assert!(matches!(
        recovered["phase"].as_str(),
        Some("rolled_back" | "cancelled")
    ));
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn unexpected_alias_refuses() {
    let mut fixture = Fixture::new();
    let (preview, operation) = fixture.deploy_with_preview();
    assert_eq!(operation["phase"], json!("completed"));
    let ordinal = Fixture::ordinal(&preview, WINNER);
    let stage = fixture.step_dir(&operation, ordinal).join("stage");
    let extra = fixture.temp.path().join("third-alias.dds");
    fs::hard_link(fixture.target(WINNER), &extra).unwrap();

    let error = expect_error(fixture.restore());
    assert!(
        matches!(
            error["code"].as_str(),
            Some("RecoveryConflict" | "UnsupportedTarget")
        ),
        "an unexpected alias is not a success: {error}"
    );
    assert_eq!(fixture.game_bytes(), POST);
    assert_eq!(fs::read(&stage).unwrap(), POST);
    assert_eq!(
        fs::read(&extra).unwrap(),
        POST,
        "an unknown alias is never removed"
    );
    assert!(fixture.target(WINNER).exists());
    assert_eq!(
        identity(&fixture.target(WINNER)).2,
        3,
        "the third alias is still present"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn pre_existing_two_link_original_refuses() {
    let mut fixture = Fixture::new();
    fixture.setup();
    // An unmanaged vanilla file that already carries a second, unrelated name
    // is not proof of an operation-owned publication.
    let extra = fixture.temp.path().join("vanilla-alias.dds");
    fs::hard_link(fixture.target(WINNER), &extra).unwrap();
    assert_eq!(identity(&fixture.target(WINNER)).2, 2);

    let revision = fixture.import_and_order();
    let error = expect_error(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": revision.to_string(), "mode": MODE },
    })));
    assert!(
        matches!(
            error["code"].as_str(),
            Some("UnsupportedTarget" | "RecoveryConflict")
        ),
        "a two-link unmanaged original is not a valid preview: {error}"
    );
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(fs::read(&extra).unwrap(), BASE);
    assert_eq!(
        identity(&fixture.target(WINNER)).2,
        2,
        "the unrelated alias is never removed"
    );
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);

    // A reviewed plan is re-observed under the lease: an alias that appears
    // after the preview still refuses before any publication or displacement.
    fs::remove_file(&extra).unwrap();
    let preview = fixture.preview(revision);
    fs::hard_link(fixture.target(WINNER), &extra).unwrap();
    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    assert!(
        matches!(
            error["code"].as_str(),
            Some("UnsupportedTarget" | "RecoveryConflict")
        ),
        "the apply re-observation refuses the alias: {error}"
    );
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(fs::read(&extra).unwrap(), BASE);
    assert_eq!(identity(&fixture.target(WINNER)).2, 2);
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn restore_leaves_single_link_target() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(
        identity(&fixture.target(WINNER)).2,
        2,
        "a deploy keeps its operation-owned working link"
    );

    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(
        identity(&fixture.target(WINNER)).2,
        1,
        "the restored public name holds one link"
    );
    let winner_ordinal = Fixture::ordinal(&preview, WINNER);
    assert!(
        !fixture
            .step_dir(&restored["operation"], winner_ordinal)
            .join("stage")
            .exists(),
        "the restore's own working link is reclaimed after the operation is final"
    );

    // A following deploy must not be refused by the restored link count.
    let preview = fixture.preview(revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(fixture.game_bytes(), POST);
}

#[test]
#[ignore = "requires a qualified volume and separate cut and recovery processes"]
fn hardlink_publish_and_detach_process_cuts() {
    use marduk_workspace::Progress;

    const ROOT: &str = "MARDUK_HARDLINK_CUT_ROOT";
    const ROLE: &str = "MARDUK_HARDLINK_CUT_ROLE";
    if let Some(root) = std::env::var_os(ROOT) {
        let app = PathBuf::from(root);
        let mut workspace = Workspace::open(&app).unwrap();
        match std::env::var(ROLE).unwrap().as_str() {
            "deploy" => {
                let plan = json!({
                    "op": "deploy_apply",
                    "args": { "planId": "1" },
                });
                let mut seen = 0;
                let envelope = workspace.dispatch_streaming(
                    serde_json::from_value(plan).unwrap(),
                    |progress: Progress| {
                        if progress.phase == "applying" {
                            seen += 1;
                            if seen == 2 {
                                // Both links are published; no finalize.
                                std::process::exit(71);
                            }
                        }
                    },
                );
                panic!("deploy did not reach the cut: {envelope:?}");
            }
            "restore" => {
                let request = Request::new(Op::Restore, json!({}));
                let mut seen = 0;
                let envelope = workspace.dispatch_streaming(request, |progress: Progress| {
                    if progress.phase == "restoring" {
                        seen += 1;
                        if seen == 1 {
                            // One reverse detach is published; no finalize.
                            std::process::exit(72);
                        }
                    }
                });
                panic!("restore did not reach the cut: {envelope:?}");
            }
            "recover" => {
                let recovered = expect_ok(workspace.dispatch(Request::new(Op::Recover, json!({}))));
                println!("recovered: {recovered}");
                return;
            }
            role => panic!("unknown child role {role}"),
        }
    }

    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(revision);
    assert_eq!(preview["id"], json!("1"));
    let app = fixture.app.clone();
    let child = move |role: &str| {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "hardlink_publish_and_detach_process_cuts",
                "--nocapture",
            ])
            .env(ROOT, &app)
            .env(ROLE, role)
            .status()
            .unwrap()
    };
    assert_eq!(child("deploy").code(), Some(71), "the deploy child cut");
    assert_eq!(fixture.game_bytes(), POST);
    assert_eq!(fs::read(fixture.target(ONLY_A)).unwrap(), ONLY);
    assert!(
        fixture.status()["activeGenerationId"].is_null(),
        "the cut deploy has no active generation"
    );

    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered["kind"], json!("deploy"));
    assert!(matches!(
        recovered["phase"].as_str(),
        Some("rolled_back" | "cancelled")
    ));
    assert_eq!(fixture.game_bytes(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    assert_eq!(
        expect_ok(fixture.recover()),
        Value::Null,
        "a resolved deploy recovery is a no-op"
    );
    assert_eq!(fixture.game_bytes(), BASE);

    // Publish a complete generation, then cut the restore after its first
    // reverse detach. Recovery completes the remaining work.
    let preview = fixture.preview(revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(child("restore").code(), Some(72), "the restore child cut");
    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered["kind"], json!("restore"));
    assert_eq!(recovered["phase"], json!("completed"));
    assert_eq!(fixture.game_bytes(), BASE);
    assert!(!fixture.target(ONLY_A).exists());
    assert_eq!(
        fs::read(fixture.target("textures/untouched.txt")).unwrap(),
        b"keep\n"
    );
    let status = fixture.status();
    assert_eq!(status["activeGenerationId"], Value::Null);
    assert_eq!(
        expect_ok(fixture.recover()),
        Value::Null,
        "a resolved restore recovery is a no-op"
    );
    assert_eq!(fixture.game_bytes(), BASE);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn restore_retains_edit_and_refuses_foreign_replacement() {
    let mut fixture = Fixture::new();
    let (revision, preview) = {
        fixture.setup();
        let revision = fixture.import_and_order();
        let preview = fixture.preview(revision);
        let operation = fixture.apply(&preview);
        assert_eq!(operation["phase"], json!("completed"));
        (revision, preview)
    };
    let winner_ordinal = Fixture::ordinal(&preview, WINNER);
    let only_ordinal = Fixture::ordinal(&preview, ONLY_A);
    fs::write(fixture.target(WINNER), EDIT).unwrap();
    fs::write(fixture.target(ONLY_A), EDIT).unwrap();

    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["outcome"], json!("operation"));
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    let restore = &restored["operation"];
    assert_eq!(
        fixture.game_bytes(),
        BASE,
        "the original bytes are restored"
    );
    assert!(
        !fixture.target(ONLY_A).exists(),
        "the managed creation is detached"
    );
    let displaced = fixture.step_dir(restore, winner_ordinal).join("displaced");
    assert_eq!(
        fs::read(&displaced).unwrap(),
        EDIT,
        "the edited deployed bytes are retained at the recorded displaced slot"
    );
    assert_eq!(
        fs::read(fixture.step_dir(restore, only_ordinal).join("displaced")).unwrap(),
        EDIT,
        "an edited created file is detached and its bytes retained"
    );

    // A new deployment, then a foreign replacement inode with matching bytes.
    let preview = fixture.preview(revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    fs::remove_file(fixture.target(WINNER)).unwrap();
    fs::write(fixture.target(WINNER), POST).unwrap();
    let foreign = identity(&fixture.target(WINNER));

    let error = expect_error(fixture.restore());
    assert_eq!(error["code"], json!("RecoveryConflict"));
    assert_eq!(
        fixture.game_bytes(),
        POST,
        "the foreign inode is never overwritten"
    );
    assert_eq!(
        identity(&fixture.target(WINNER)),
        foreign,
        "the foreign replacement is left untouched"
    );
    assert!(
        !fixture.marker().exists() || fs::read(fixture.marker()).is_ok(),
        "the marker stays readable"
    );
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn restore_twice_is_noop() {
    let mut fixture = Fixture::new();
    let operation = fixture.deploy();
    assert_eq!(operation["phase"], json!("completed"));
    let sentinel = fs::read(fixture.target("textures/untouched.txt")).unwrap();

    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["outcome"], json!("operation"));
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(fixture.game_bytes(), BASE);
    let after_first = identity(&fixture.target(WINNER));
    assert_eq!(
        after_first.2, 1,
        "the completed restore reclaims its working link"
    );

    let second = expect_ok(fixture.restore());
    assert_eq!(second["outcome"], json!("noActiveDeployment"));
    assert_eq!(second["code"], json!("NoActiveDeployment"));
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(
        identity(&fixture.target(WINNER)),
        after_first,
        "a second restore changes no object"
    );
    assert_eq!(
        fs::read(fixture.target("textures/untouched.txt")).unwrap(),
        sentinel
    );
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
}
