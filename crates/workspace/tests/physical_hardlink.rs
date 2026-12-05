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
use support::{expect_error, expect_ok};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;

const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"b\n";
const ONLY: &[u8] = b"only-a\n";
const EDIT: &[u8] = b"edited\n";
const WINNER: &str = "textures/winner.dds";
const WINNER_COPY: &str = "textures/winner-copy.dds";
const ONLY_A: &str = "textures/a-only.dds";
const BULK: &str = "textures/bulk.dds";
const BULK_BYTES: [u8; 1 << 20] = [0u8; 1 << 20];
const MODE: &str = "linux_hardlink";

/// The one registered mod folder's payload for a relative target name.
fn library_payload(app: &Path, relative: &str) -> PathBuf {
    let mods: Vec<PathBuf> = fs::read_dir(app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(mods.len(), 1, "one registered mod folder");
    mods[0].join(relative)
}

fn identity(path: &Path) -> (u64, u64, u64) {
    let metadata = fs::metadata(path).unwrap();
    (metadata.dev(), metadata.ino(), metadata.nlink())
}

/// Allocated bytes under the paths, counting each inode once so a hardlink
/// does not look like a second copy.
fn allocated(paths: &[&Path]) -> u64 {
    use std::collections::HashSet;

    fn walk(path: &Path, seen: &mut HashSet<(u64, u64)>, total: &mut u64) {
        let metadata = fs::symlink_metadata(path).unwrap();
        if metadata.is_dir() {
            for entry in fs::read_dir(path).unwrap() {
                walk(&entry.unwrap().path(), seen, total);
            }
        } else if metadata.is_file() && seen.insert((metadata.dev(), metadata.ino())) {
            *total += metadata.blocks() * 512;
        }
    }

    let mut seen = HashSet::new();
    let mut total = 0;
    for path in paths {
        walk(path, &mut seen, &mut total);
    }
    total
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

    fn token(&mut self) -> String {
        self.status()["profile"]["revision"]
            .as_str()
            .expect("a readable Default profile")
            .to_owned()
    }

    /// Import one pair and order its single member, returning the token.
    fn import_and_order(&mut self) -> String {
        let zip = self.temp.path().join("hardlink.zip");
        fs::write(
            &zip,
            ClassicZip::new(&[
                Record::file(WINNER.as_bytes(), POST),
                Record::file(WINNER_COPY.as_bytes(), POST),
                Record::file(b"textures/a-only.dds", ONLY),
                Record::file(BULK.as_bytes(), &BULK_BYTES),
            ])
            .bytes,
        )
        .unwrap();
        let at_revision = self.token();
        let profile = self.status()["profile"]["id"]
            .as_str()
            .expect("a readable Default profile")
            .to_owned();
        let prepared = expect_ok(self.send(json!({
            "op": "import_preview",
            "args": {
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": at_revision,
                "target": { "kind": "append", "name": "Hardlink" },
            },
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
        ordered["revision"].as_str().unwrap().to_owned()
    }

    fn preview(&mut self, revision: &str) -> Value {
        expect_ok(self.send(json!({
            "op": "deploy_preview",
            "args": { "atRevision": revision, "mode": MODE, "settings": "assets_only" },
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
        let preview = self.preview(&revision);
        let operation = self.apply(&preview);
        (preview, operation)
    }

    fn deploy(&mut self) -> Value {
        self.deploy_with_preview().1
    }

    fn installation_id(&mut self) -> String {
        self.status()["installation"]["id"]
            .as_str()
            .expect("a bound installation")
            .to_owned()
    }

    fn restore(&mut self) -> Envelope<Value> {
        let installation_id = self.installation_id();
        self.send(json!({ "op": "restore", "args": { "installationId": installation_id } }))
    }

    fn recover(&mut self) -> Envelope<Value> {
        let installation_id = self.installation_id();
        self.send(json!({ "op": "recover", "args": { "installationId": installation_id } }))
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

    /// Make the second library path a hardlink of the first. Both rows carry
    /// the same catalogued length/digest, so the resolver deploys two targets
    /// from one library inode.
    fn share_library_inode(&self) {
        let winner = self.staged_winner();
        let copy = winner.with_file_name("winner-copy.dds");
        // The import already wrote an independent inode at the second path;
        // replace it with a link so both catalogued rows share one object.
        let _ = fs::remove_file(&copy);
        fs::hard_link(&winner, &copy).unwrap();
    }

    fn staged_winner(&self) -> PathBuf {
        library_payload(&self.app, WINNER)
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
fn hardlink_links_library_file() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    fixture.share_library_inode();
    let preview = fixture.preview(&revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));

    let library = fixture.staged_winner();
    let winner = fixture.target(WINNER);
    let copy = fixture.target(WINNER_COPY);
    let (target_dev, target_ino, target_links) = identity(&winner);
    let (library_dev, library_ino, library_links) = identity(&library);
    assert_eq!(
        (target_dev, target_ino),
        (library_dev, library_ino),
        "the public name is the approved library inode"
    );
    assert_eq!(
        identity(&copy).1,
        library_ino,
        "a second target of the same library inode shares it"
    );
    assert!(
        target_links >= 3 && library_links >= 3,
        "library, both targets and the library alias share one inode"
    );
    for relative in [WINNER, WINNER_COPY, ONLY_A] {
        let ordinal = Fixture::ordinal(&preview, relative);
        assert!(
            !fixture.step_dir(&operation, ordinal).join("stage").exists(),
            "no mod stage copy exists for {relative}"
        );
    }
    println!(
        "direct-link witness: library=(dev {library_dev}, ino {library_ino}, nlink {library_links}) \
         winner=(dev {target_dev}, ino {target_ino}, nlink {target_links})"
    );

    // Editing through the deployed name changes the mod in place.
    fs::write(&winner, EDIT).unwrap();
    assert_eq!(
        fs::read(&library).unwrap(),
        EDIT,
        "target edit is a mod edit"
    );
    assert_eq!(
        fs::read(&copy).unwrap(),
        EDIT,
        "the second target shares the mod edit"
    );

    // Editing the library changes every deployed name.
    fs::write(&library, b"library edit\n").unwrap();
    assert_eq!(fs::read(&winner).unwrap(), b"library edit\n");
    assert_eq!(fs::read(&copy).unwrap(), b"library edit\n");
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_deploy_adds_no_modlist_delta() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    fixture.share_library_inode();
    let before = allocated(&[&fixture.app, &fixture.game]);
    let preview = fixture.preview(&revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    let after = allocated(&[&fixture.app, &fixture.game]);
    // The 1 MiB bulk payload is linked; a copy fallback would add it here.
    let mod_bytes = 1 << 20;
    let delta = after.saturating_sub(before);
    println!("allocated before={before} after={after} delta={delta} bulk_mod_bytes={mod_bytes}");
    assert!(
        delta < mod_bytes / 2,
        "deploy must not add a modlist-sized copy (delta {delta}, bulk {mod_bytes})"
    );
    assert_eq!(
        identity(&fixture.target(WINNER)).1,
        identity(&fixture.staged_winner()).1,
        "the target remains the library inode"
    );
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
        "args": { "atRevision": revision, "mode": MODE, "settings": "assets_only" },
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
    let preview = fixture.preview(&revision);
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
fn foreign_inode_refuses() {
    let mut fixture = Fixture::new();
    let (preview, operation) = fixture.deploy_with_preview();
    assert_eq!(operation["phase"], json!("completed"));
    let ordinal = Fixture::ordinal(&preview, WINNER);

    // Replace the deployed name with a new inode. It does not name the
    // library file, so Restore must not overwrite or delete it.
    fs::remove_file(fixture.target(WINNER)).unwrap();
    fs::write(fixture.target(WINNER), POST).unwrap();
    let foreign = identity(&fixture.target(WINNER));
    assert_ne!(
        foreign.1,
        identity(&fixture.staged_winner()).1,
        "the replacement is a different inode"
    );

    let error = expect_error(fixture.restore());
    assert_eq!(error["code"], json!("RecoveryConflict"));
    assert_eq!(fixture.game_bytes(), POST);
    assert_eq!(
        identity(&fixture.target(WINNER)),
        foreign,
        "the foreign inode is left untouched"
    );
    assert!(
        !fixture.step_dir(&operation, ordinal).join("stage").exists(),
        "no mod stage copy exists"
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
        "args": { "atRevision": revision, "mode": MODE, "settings": "assets_only" },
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
    let preview = fixture.preview(&revision);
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
    let preview = fixture.preview(&revision);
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
    let preview = fixture.preview(&revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(fixture.game_bytes(), POST);
}

#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn hardlink_restore_adds_no_modlist_delta() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(&revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));

    let before = allocated(&[&fixture.app, &fixture.game]);
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    let after = allocated(&[&fixture.app, &fixture.game]);
    let mod_bytes = BULK_BYTES.len() as u64;
    let delta = after.saturating_sub(before);
    println!("restore allocated before={before} after={after} delta={delta} bulk={mod_bytes}");
    assert!(
        delta < mod_bytes / 2,
        "restore must not add a modlist-sized copy (delta {delta}, bulk {mod_bytes})"
    );

    // The restore step retained the deployed library inode as its pre-image
    // instead of copying it.
    let bulk_ordinal = Fixture::ordinal(&preview, BULK);
    let step_backup = fixture
        .step_dir(&restored["operation"], bulk_ordinal)
        .join("step");
    assert_eq!(
        identity(&step_backup).1,
        identity(&library_payload(&fixture.app, BULK)).1,
        "the restore pre-image is the published library inode"
    );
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
                // Cut on the winner's own publication: its library file gains
                // its second link when the public name is published, so this
                // point does not depend on the planned publish order.
                let library = library_payload(&app, WINNER);
                let mut seen = 0;
                let envelope = workspace.dispatch_streaming(
                    serde_json::from_value(plan).unwrap(),
                    |progress: Progress| {
                        if progress.phase == "applying" {
                            seen += 1;
                            if fs::metadata(&library).unwrap().nlink() == 2 {
                                // The winner link is published; no finalize.
                                std::process::exit(71);
                            }
                        }
                    },
                );
                panic!("deploy did not reach the cut after {seen} steps: {envelope:?}");
            }
            "restore" => {
                let status = expect_ok(workspace.dispatch(Request::new(Op::Status, json!({}))));
                let installation_id = status["installation"]["id"].as_str().unwrap();
                let request =
                    Request::new(Op::Restore, json!({ "installationId": installation_id }));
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
                let status = expect_ok(workspace.dispatch(Request::new(Op::Status, json!({}))));
                let installation_id = status["installation"]["id"].as_str().unwrap();
                let recovered = expect_ok(workspace.dispatch(Request::new(
                    Op::Recover,
                    json!({ "installationId": installation_id }),
                )));
                println!("recovered: {recovered}");
                return;
            }
            role => panic!("unknown child role {role}"),
        }
    }

    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(&revision);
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
    let preview = fixture.preview(&revision);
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
fn restore_keeps_edited_mod_bytes() {
    let mut fixture = Fixture::new();
    let (revision, preview) = {
        fixture.setup();
        let revision = fixture.import_and_order();
        let preview = fixture.preview(&revision);
        let operation = fixture.apply(&preview);
        assert_eq!(operation["phase"], json!("completed"));
        (revision, preview)
    };
    let winner_ordinal = Fixture::ordinal(&preview, WINNER);
    let only_ordinal = Fixture::ordinal(&preview, ONLY_A);
    fs::write(fixture.target(WINNER), EDIT).unwrap();
    fs::write(fixture.target(ONLY_A), EDIT).unwrap();
    assert_eq!(
        fs::read(fixture.staged_winner()).unwrap(),
        EDIT,
        "the edit through the deployed name is a mod edit"
    );

    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["outcome"], json!("operation"));
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    let restore = &restored["operation"];
    assert_eq!(fixture.game_bytes(), BASE, "the vanilla original is back");
    assert!(
        !fixture.target(ONLY_A).exists(),
        "the managed creation is detached"
    );
    assert_eq!(
        fs::read(fixture.staged_winner()).unwrap(),
        EDIT,
        "the edited mod bytes stay in the mod"
    );
    let only_library = fixture.staged_winner().with_file_name("a-only.dds");
    assert_eq!(
        fs::read(&only_library).unwrap(),
        EDIT,
        "the created mod's edited bytes also stay in the mod"
    );
    assert!(
        !fixture
            .step_dir(restore, winner_ordinal)
            .join("stage")
            .exists(),
        "no mod stage copy exists"
    );
    assert!(
        !fixture
            .step_dir(restore, only_ordinal)
            .join("stage")
            .exists(),
        "no mod stage copy exists for the created file"
    );

    // Restore is repeatable without touching the mod or the vanilla name.
    let second = expect_ok(fixture.restore());
    assert_eq!(second["outcome"], json!("noActiveDeployment"));
    assert_eq!(fixture.game_bytes(), BASE);
    assert_eq!(fs::read(fixture.staged_winner()).unwrap(), EDIT);
    let preview = fixture.preview(&revision);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    assert_eq!(fs::read(fixture.staged_winner()).unwrap(), EDIT);
    assert_eq!(
        fs::read(fixture.target(WINNER)).unwrap(),
        EDIT,
        "the next deploy reuses the edited library bytes"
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

/// The editable modlist and the live mod folder are the deployment input: a row
/// created through the wire deploys the bytes added by hand, and a recorded
/// generation still restores after the documents change.
#[test]
#[ignore = "requires TMPDIR on Btrfs or tmpfs"]
fn editable_membership_and_live_folder_define_hardlink_preview() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let profile = fixture.status()["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let current = expect_ok(fixture.send(json!({
        "op": "profile_view",
        "args": { "profileId": profile },
    })));
    let view = expect_ok(fixture.send(json!({
        "op": "edit_modlist",
        "args": {
            "profileId": profile,
            "at": current["modlistAt"],
            "edit": { "kind": "create_empty", "name": "Live" },
        },
    })));
    let row = &view["rows"][0];
    let member = row["memberId"].as_str().unwrap().to_owned();
    let mod_id = row["modId"].as_str().unwrap().to_owned();
    let directory = fixture.app.join("mods").join(&mod_id);
    fs::create_dir_all(directory.join("textures")).unwrap();
    fs::write(directory.join("textures/winner.dds"), POST).unwrap();

    expect_ok(fixture.send(json!({
        "op": "edit_modlist",
        "args": {
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "set_enabled", "memberIds": [member], "enabled": true },
        },
    })));
    let token = fixture.token();
    let preview = fixture.preview(&token);
    let operation = fixture.apply(&preview);
    assert_eq!(operation["phase"], json!("completed"));
    let (_, library_ino, _) = identity(&directory.join("textures/winner.dds"));
    assert_eq!(
        identity(&fixture.target(WINNER)).1,
        library_ino,
        "the public name links the live mod file"
    );

    // Hand edits after deployment keep the recorded generation restorable.
    let view = expect_ok(fixture.send(json!({
        "op": "profile_view",
        "args": { "profileId": profile },
    })));
    let renamed = expect_ok(fixture.send(json!({
        "op": "edit_modlist",
        "args": {
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "set_member", "memberId": member, "patch": { "name": "Renamed" } },
        },
    })));
    expect_ok(fixture.send(json!({
        "op": "edit_modlist",
        "args": {
            "profileId": profile,
            "at": renamed["modlistAt"],
            "edit": { "kind": "remove", "memberIds": [member] },
        },
    })));
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(
        fs::read(fixture.target(WINNER)).unwrap(),
        BASE,
        "restore publishes the recorded original bytes"
    );
    assert!(!fixture.target(ONLY_A).exists());
}

/// A new Preview and an unclaimed Apply require the layout marker, even when
/// the registered game and Data identities still reopen. This refusal is
/// specific to new work; recorded-operation recovery is covered separately.
#[test]
#[ignore = "requires TMPDIR on Btrfs or tmpfs"]
fn missing_layout_marker_refuses_new_preview_and_unclaimed_apply() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let revision = fixture.import_and_order();
    let preview = fixture.preview(&revision);
    fs::remove_file(fixture.game.join("SkyrimSE.exe")).unwrap();

    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");

    let error = expect_error(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": revision, "mode": MODE, "settings": "assets_only" },
    })));
    assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");

    assert!(!fixture.marker().exists());
    assert!(!fixture.app.join("effects/ops").exists());
}

/// A reviewed live inventory and winner are re-observed at apply; any change is
/// stale with no claim, marker, effect directory or game write.
#[test]
#[ignore = "requires TMPDIR on Btrfs or tmpfs"]
fn edited_inputs_refuse_reviewed_hardlink_plan() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let token = fixture.import_and_order();
    let preview = fixture.preview(&token);
    let before = fixture.game_bytes();
    let game = fixture.game.clone();

    // A new file under an reviewed parent changes the inventory seal.
    let directory = fixture
        .app
        .join("mods")
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("textures");
    fs::write(directory.join("unreviewed.dds"), b"new\n").unwrap();
    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert_eq!(fixture.game_bytes(), before);
    assert!(!fixture.game.join("effects/ops").exists());
    assert!(!fixture.marker().exists());

    // A fresh review sees it, and an in-place edit of the winner is then stale.
    let token = fixture.token();
    let preview = fixture.preview(&token);
    let winner = directory.join("winner.dds");
    fs::write(&winner, EDIT).unwrap();
    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert_eq!(fixture.game_bytes(), before);
    assert!(!game.join("effects/ops").exists());
    assert!(!fixture.marker().exists());

    // Identical bytes at a different inode are a different reviewed source.
    let token = fixture.token();
    let preview = fixture.preview(&token);
    let reviewed = fs::read(&winner).unwrap();
    let swap = directory.join("winner.swap");
    fs::write(&swap, &reviewed).unwrap();
    fs::rename(&swap, &winner).unwrap();
    let error = expect_error(fixture.send(json!({
        "op": "deploy_apply",
        "args": { "planId": preview["id"] },
    })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert_eq!(fixture.game_bytes(), before);
    assert!(
        !game.join("effects/ops").exists(),
        "a different inode claims no effect"
    );
    assert!(!fixture.marker().exists());
    let status = fixture.status();
    assert_eq!(status["pending"], Value::Null);
    assert_eq!(status["activeGenerationId"], Value::Null);
}

/// A mod may add a top-level directory the vanilla install does not contain.
/// The reviewed plan names the created parent; apply publishes the file and
/// Restore removes it and reclaims the recorded empty parents (ADR 0012).
#[test]
#[ignore = "requires TMPDIR on Btrfs"]
fn deploy_creates_missing_parent_directories_and_restore_removes_the_file() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let relative = "brandnew/deep/new.dds";
    let zip = fixture.temp.path().join("new-parent.zip");
    fs::write(
        &zip,
        ClassicZip::new(&[Record::file(relative.as_bytes(), b"new\n")]).bytes,
    )
    .unwrap();
    let at_revision = fixture.token();
    let profile = fixture.status()["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prepared = expect_ok(fixture.send(json!({
        "op": "import_preview",
        "args": {
            "archive": zip.to_str().unwrap(),
            "profileId": profile,
            "at": at_revision,
            "target": { "kind": "append", "name": "NewParent" },
        },
    })));
    let imported = expect_ok(fixture.send(json!({
        "op": "import_apply",
        "args": { "importId": prepared["id"] },
    })));
    let ordered = expect_ok(fixture.send(json!({
        "op": "order",
        "args": {
            "atRevision": imported["revision"],
            "memberIds": [imported["members"][0]["id"].as_str().unwrap()],
        },
    })));
    let revision = ordered["revision"].as_str().unwrap().to_owned();
    assert!(!fixture.target("brandnew").exists());

    let preview = fixture.preview(&revision);
    assert!(
        fixture.target("brandnew/deep").is_dir(),
        "the reviewed preview creates the missing empty parent"
    );
    assert!(
        !fixture.target(relative).exists(),
        "preview publishes no file"
    );
    assert_eq!(
        preview["files"],
        json!([{ "target": { "role": "data", "path": relative }, "winner": imported["members"][0]["id"], "candidates": [imported["members"][0]["id"]], "needsBackup": false }])
    );
    fixture.apply(&preview);

    let published = fixture.target(relative);
    assert_eq!(fs::read(&published).unwrap(), b"new\n");
    let source = library_payload(&fixture.app, relative);
    assert_eq!(identity(&published), identity(&source));
    assert_eq!(
        fs::read(fixture.target("textures/untouched.txt")).unwrap(),
        b"keep\n"
    );

    expect_ok(fixture.restore());
    assert!(!published.exists());
    assert_eq!(
        fs::read(fixture.target("textures/untouched.txt")).unwrap(),
        b"keep\n"
    );
    assert!(
        !fixture.target("brandnew").exists(),
        "Restore removes the empty parents created for this plan"
    );
}
