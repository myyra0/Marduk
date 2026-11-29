//! Y04 crash-boundary coverage added after the frozen recovery oracle.

#![cfg(target_os = "linux")]

use std::fs;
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
    profile: String,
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
            profile: status["profile"]["id"].as_str().unwrap().to_owned(),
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

    fn refresh_revision(&mut self) {
        self.revision = expect_ok(self.fixture.send("status", json!({})))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned();
    }

    fn reopen(&mut self) {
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

fn is_file(path: &Path) -> bool {
    path.symlink_metadata().unwrap().is_file()
}

fn name(path: &Path) -> String {
    path.file_name().unwrap().to_str().unwrap().to_owned()
}

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn crash_before_record_visibility_writes_no_record_or_stage_and_arms_no_gate() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard
        .fixture
        .workspace
        .proof()
        .crash_wizard_before_record();
    expect_code(&expect_error(wizard.apply(&plan)), "Io");

    // At most the owned temporary is left; no visible record and no stage.
    let leftovers = wizard_leftovers(&wizard.fixture.app);
    assert!(
        leftovers.iter().all(|path| !path.is_dir()),
        "a cut before the record rename left a stage"
    );
    assert!(
        leftovers
            .iter()
            .all(|path| name(path).ends_with(".json.tmp")),
        "a cut before the record rename left a visible record"
    );
    assert!(!wizard.destination(LOADER).exists());

    wizard.reopen();
    let leftover_names: Vec<String> = wizard_leftovers(&wizard.fixture.app)
        .iter()
        .map(|path| name(path))
        .collect();
    assert!(
        leftover_names.is_empty(),
        "leftovers after reopen: {leftover_names:?}"
    );

    // The next open neither gates writes nor leaves a stage/record.
    let plan = wizard.preview();
    let applied = expect_ok(wizard.apply(&plan));
    assert_eq!(applied["noOp"], json!(false));
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn anonymous_publish_leaves_no_named_temporary_in_the_game_root() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.fixture.workspace.proof().crash_wizard_before_link(1);
    expect_code(&expect_error(wizard.apply(&plan)), "Io");

    // The first link never became visible, and no staging name was created in
    // the game root.
    assert!(!wizard.destination(LOADER).exists());
    assert_eq!(names(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);

    let leftovers = wizard_leftovers(&wizard.fixture.app);
    assert!(leftovers.iter().any(|path| path.is_dir()), "recorded stage");
    assert!(leftovers.iter().any(|path| is_file(path)), "durable record");

    wizard.reopen();
    assert!(!wizard.destination(LOADER).exists());
    assert!(wizard_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn failed_stage_removal_keeps_the_record_and_gates_later_writes() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.fixture.workspace.proof().fail_wizard_stage_removal();
    expect_code(&expect_error(wizard.apply(&plan)), "RecoveryConflict");

    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    let leftovers = wizard_leftovers(&wizard.fixture.app);
    assert!(
        leftovers.iter().any(|path| path.is_dir()),
        "the stage stayed"
    );
    assert!(
        leftovers.iter().any(|path| is_file(path)),
        "the pending record stayed"
    );

    // The session is gated until a restart resolves the retained record.
    let plan = wizard.preview();
    expect_code(&expect_error(wizard.apply(&plan)), "RecoveryConflict");
}

#[test]
fn preview_refuses_missing_parents_while_recovery_is_unresolved() {
    let mut wizard = Wizard::new();

    // A live mod file under a Data parent that does not exist yet. A passing
    // preview would create the missing Data parents during native resolution.
    let view = expect_ok(
        wizard
            .fixture
            .send("profile_view", json!({ "profileId": wizard.profile })),
    );
    let edited = expect_ok(wizard.fixture.send(
        "edit_modlist",
        json!({
            "profileId": wizard.profile,
            "at": view["modlistAt"],
            "edit": { "kind": "create_empty", "name": "Nested" },
        }),
    ));
    let mod_id = edited["rows"].as_array().unwrap().last().unwrap()["modId"]
        .as_str()
        .unwrap()
        .to_owned();
    let nested = wizard
        .fixture
        .app
        .join("mods")
        .join(mod_id)
        .join("missing/deep");
    fs::create_dir_all(&nested).unwrap();
    fs::write(nested.join("keep.txt"), b"keep\n").unwrap();
    wizard.refresh_revision();

    let first = expect_ok(wizard.fixture.send(
        "deploy_preview",
        json!({
            "atRevision": wizard.revision,
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    ));
    assert!(
        first["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|file| file["target"]["path"] == json!("missing/deep/keep.txt")),
        "the fixture must resolve a Data target with a missing parent"
    );
    fs::remove_dir_all(wizard.destination("Data/missing")).unwrap();

    let plan = wizard.preview();
    wizard.crash_after(&plan, 2);
    let mut changed = FILES[1].1.to_vec();
    changed[0] ^= 1;
    fs::write(wizard.destination(DLL), &changed).unwrap();
    wizard.reopen();

    assert!(!wizard.destination("Data/missing").exists());
    expect_code(
        &expect_error(wizard.fixture.send(
            "deploy_preview",
            json!({
                "atRevision": wizard.revision,
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        )),
        "RecoveryConflict",
    );
    assert!(
        !wizard.destination("Data/missing").exists(),
        "the gated preview created a missing Data parent"
    );
}

#[test]
fn tampered_record_filename_never_removes_an_unrelated_directory() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.crash_after(&plan, 2);

    let record = wizard_leftovers(&wizard.fixture.app)
        .into_iter()
        .find(|path| is_file(path))
        .expect("one durable record");
    let unrelated = wizard.fixture.app.join("wizards/run-1-2");
    fs::create_dir(&unrelated).unwrap();
    fs::write(unrelated.join("keep.txt"), b"keep\n").unwrap();

    // Same shape, but the name now claims a nonce the record does not carry.
    let renamed = wizard.fixture.app.join("wizards/wizard-record-1-2.json");
    fs::rename(&record, &renamed).unwrap();
    wizard.reopen();

    assert_eq!(read(&unrelated.join("keep.txt")), b"keep\n");
    assert!(
        renamed.symlink_metadata().is_ok(),
        "recovery removed a record whose name does not match its contents"
    );
    assert_eq!(
        read(&wizard.destination(LOADER)),
        FILES[0].1,
        "recovery removed a published file named only by a mismatched record"
    );
}
