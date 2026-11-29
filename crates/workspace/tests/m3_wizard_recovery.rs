//! Y04 restart recovery for the pinned Linux supplied-artifact wizard.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use marduk_workspace::{Envelope, Workspace};
use serde_json::{Value, json};
use support::{Fixture, expect_code, expect_error, expect_ok, read};

mod support;

const LOADER: &str = "skse64_loader.exe";
const DLL: &str = "skse64_1_6_1170.dll";
const FILES: [(&str, &[u8]); 4] = [
    (LOADER, b"inert supplied loader\n"),
    (DLL, b"inert supplied dll\n"),
    ("skse64_readme.txt", b"inert supplied readme\n"),
    ("skse64_whatsnew.txt", b"inert supplied whatsnew\n"),
];

struct Wizard {
    fixture: Fixture,
    installation: String,
    revision: String,
    artifact: PathBuf,
}

impl Wizard {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let status = expect_ok(fixture.send("setup", json!({ "gameDir": fixture.game })));
        let artifact = fixture.temp.path().join("supplied");
        fs::create_dir(&artifact).unwrap();
        for (name, bytes) in FILES {
            fs::write(artifact.join(name), bytes).unwrap();
        }
        Self {
            fixture,
            installation: status["installation"]["id"].as_str().unwrap().to_owned(),
            revision: status["profile"]["revision"].as_str().unwrap().to_owned(),
            artifact,
        }
    }

    fn preview(&mut self) -> Value {
        expect_ok(self.fixture.send(
            "local_wizard_preview",
            json!({
                "installationId": self.installation,
                "atRevision": self.revision,
                "wizard": "skse64",
                "artifact": self.artifact,
                "version": "2.2.6",
                "distribution": "steam",
            }),
        ))
    }

    fn apply(&mut self, plan: &Value) -> Envelope<Value> {
        self.fixture.send(
            "local_wizard_apply",
            json!({ "installationId": self.installation, "planId": plan["planId"] }),
        )
    }

    fn crash_after(&mut self, plan: &Value, ordinal: u32) {
        self.fixture.workspace.proof().crash_wizard_after(ordinal);
        expect_code(&expect_error(self.apply(plan)), "Io");
    }

    fn destination(&self, name: &str) -> PathBuf {
        self.fixture.game.join(name)
    }

    fn reopen(&mut self) {
        // The shared fixture owns a Workspace directly. Park an unrelated one
        // there so the interrupted Workspace is dropped before opening its app-data.
        let scratch = self.fixture.temp.path().join("restart-scratch");
        let placeholder = Workspace::open(&scratch).unwrap();
        drop(std::mem::replace(&mut self.fixture.workspace, placeholder));
        self.fixture.workspace = self.fixture.reopen();
    }
}

fn wizard_leftovers(app: &Path) -> Vec<PathBuf> {
    match fs::read_dir(app.join("wizards")) {
        Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => panic!("read wizard directory: {error}"),
    }
}

#[test]
fn crash_after_publication_rolls_back_on_next_open() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.crash_after(&plan, 2);
    assert_eq!(read(&wizard.destination(LOADER)), FILES[0].1);
    assert_eq!(read(&wizard.destination(DLL)), FILES[1].1);
    assert!(
        wizard_leftovers(&wizard.fixture.app)
            .iter()
            .any(|path| path.is_dir()),
        "the cut must leave its stage"
    );

    wizard.reopen();

    for (name, bytes) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} survived crash recovery"
        );
        assert_eq!(read(&wizard.artifact.join(name)), bytes, "{name}");
    }
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn wizard_recovery_leaves_changed_effect_and_reports_conflict() {
    for replace_root in [false, true] {
        let mut wizard = Wizard::new();
        let deploy = expect_ok(wizard.fixture.send(
            "deploy_preview",
            json!({
                "atRevision": wizard.revision,
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        ));
        let plan = wizard.preview();
        wizard.crash_after(&plan, 2);
        let loader = wizard.destination(LOADER);
        let dll = wizard.destination(DLL);
        let old_root = wizard.fixture.temp.path().join("moved game");
        let expected = if replace_root {
            fs::rename(&wizard.fixture.game, &old_root).unwrap();
            fs::create_dir_all(wizard.destination("Data")).unwrap();
            fs::write(wizard.destination("SkyrimSE.exe"), b"").unwrap();
            fs::write(&loader, FILES[0].1).unwrap();
            fs::write(&dll, FILES[1].1).unwrap();
            FILES[1].1.to_vec()
        } else {
            // Same length isolates the digest check from the length check.
            let mut changed = FILES[1].1.to_vec();
            changed[0] ^= 1;
            fs::write(&dll, &changed).unwrap();
            changed
        };

        wizard.reopen();

        assert_eq!(read(&dll), expected, "conflicting target must be untouched");
        expect_code(
            &expect_error(
                wizard
                    .fixture
                    .send("deploy_apply", json!({ "planId": deploy["id"] })),
            ),
            "RecoveryConflict",
        );
        if replace_root {
            assert_eq!(read(&loader), FILES[0].1);
            assert_eq!(read(&old_root.join(LOADER)), FILES[0].1);
            assert_eq!(read(&old_root.join(DLL)), FILES[1].1);
        } else {
            assert!(!loader.exists(), "matching sibling must still roll back");
            // A new valid review would publish the absent siblings, so a
            // stale-plan or collision refusal would not prove the write gate.
            fs::write(wizard.artifact.join(DLL), &expected).unwrap();
            let plan = wizard.preview();
            expect_code(&expect_error(wizard.apply(&plan)), "RecoveryConflict");
            assert!(!loader.exists(), "refused apply published into the game");
        }
        assert_eq!(read(&dll), expected);
        assert!(
            wizard_leftovers(&wizard.fixture.app)
                .iter()
                .any(|path| path.is_file()),
            "an unresolved conflict must retain the record"
        );
    }
}

#[test]
fn wizard_recovery_does_not_remove_unrecorded_files() {
    let mut wizard = Wizard::new();
    // The existing loader matches the release but is skipped, not pending.
    let loader = wizard.destination(LOADER);
    fs::write(&loader, FILES[0].1).unwrap();
    let loader_ino = fs::metadata(&loader).unwrap().ino();
    let unrelated = wizard.destination("unreviewed.txt");
    fs::write(&unrelated, FILES[1].1).unwrap();
    let plan = wizard.preview();
    assert_eq!(plan["state"], "partial");
    wizard.crash_after(&plan, 1);
    let dll = wizard.destination(DLL);
    assert_eq!(read(&dll), FILES[1].1);

    wizard.reopen();

    assert_eq!(read(&loader), FILES[0].1);
    assert_eq!(fs::metadata(&loader).unwrap().ino(), loader_ino);
    assert_eq!(read(&unrelated), FILES[1].1);
    assert!(!dll.exists(), "only the recorded create should roll back");
}

#[test]
fn wizard_recovery_is_idempotent_and_clears_the_record() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.crash_after(&plan, 2);
    let records: Vec<_> = wizard_leftovers(&wizard.fixture.app)
        .into_iter()
        .filter(|path| path.symlink_metadata().unwrap().is_file())
        .collect();
    assert_eq!(records.len(), 1, "one durable record before restart");
    assert_eq!(fs::metadata(&records[0]).unwrap().mode() & 0o777, 0o600);
    let loader = wizard.destination(LOADER);
    let dll = wizard.destination(DLL);
    fs::remove_file(&dll).unwrap();

    wizard.reopen();
    assert!(!loader.exists(), "absent sibling must not block recovery");
    assert!(!dll.exists());
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());

    // A later file with the same bytes is no longer owned by the old run.
    fs::write(&loader, FILES[0].1).unwrap();
    wizard.reopen();
    assert_eq!(read(&loader), FILES[0].1);
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn completed_wizard_leaves_no_recovery_record() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.fixture.workspace.proof().fail_wizard_effect(2);
    expect_code(&expect_error(wizard.apply(&plan)), "Io");
    assert!(!wizard.destination(LOADER).exists());
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());

    let plan = wizard.preview();
    let applied = expect_ok(wizard.apply(&plan));
    assert_eq!(applied["noOp"], false);
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());

    wizard.reopen();
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    let plan = wizard.preview();
    let applied = expect_ok(wizard.apply(&plan));
    assert_eq!(applied["noOp"], true);
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());
}
