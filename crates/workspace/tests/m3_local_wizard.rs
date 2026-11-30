//! Y04 exact named local wizard: SKSE64 from a previously supplied artifact.
//!
//! Preview binds one absolute supplied artifact directory to one declared
//! release, records every regular file's size and digest, and maps each file to
//! a reviewed root role. It writes nothing. Apply stages verified app-owned
//! copies, publishes only the mapped targets through checked effects, rolls
//! back the effects it already published when one fails, and never rewrites a
//! destination that already holds the reviewed bytes.
//!
//! The pinned Linux filesystem is the witness. Native Windows and an installed
//! game are not qualified in this slice and are recorded separately.

#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use support::{Fixture, code, expect_error, expect_ok, read, sha256_hex};

mod support;

const WIZARD: &str = "skse64";
const GAME: &str = "skyrim_se";
const VERSION: &str = "2.2.6";
const DISTRIBUTION: &str = "steam";
const RUNTIME: &str = "1.6.1170";

const LOADER: &str = "skse64_loader.exe";
const DLL: &str = "skse64_1_6_1170.dll";
const README: &str = "skse64_readme.txt";
const WHATSNEW: &str = "skse64_whatsnew.txt";
const GOG_DLL: &str = "skse64_1_6_1179.dll";
const EXTRA: &str = "skse64_override.dll";

/// The declared release order. Every file is inert: the loader body would
/// create `wizard-ran` in its working directory if any route executed it.
const FILES: [(&str, &[u8]); 4] = [
    (
        LOADER,
        b"#!/bin/sh\n# inert supplied artifact\n: > wizard-ran\n",
    ),
    (DLL, b"inert reviewed dll bytes\n"),
    (README, b"inert reviewed readme\n"),
    (WHATSNEW, b"inert reviewed whatsnew\n"),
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
        let status = expect_ok(fixture.send(
            "setup",
            json!({ "gameDir": fixture.game.to_str().unwrap() }),
        ));
        let artifact = fixture.temp.path().join("supplied/skse64-2.2.6-steam");
        write_artifact(&artifact, &FILES);
        Self {
            installation: status["installation"]["id"].as_str().unwrap().to_owned(),
            profile: status["profile"]["id"].as_str().unwrap().to_owned(),
            revision: status["profile"]["revision"].as_str().unwrap().to_owned(),
            fixture,
            artifact,
        }
    }

    fn args(&self) -> Value {
        json!({
            "installationId": self.installation,
            "atRevision": self.revision,
            "wizard": WIZARD,
            "artifact": self.artifact,
            "version": VERSION,
            "distribution": DISTRIBUTION,
        })
    }

    fn preview(&mut self) -> Value {
        let args = self.args();
        expect_ok(self.fixture.send("local_wizard_preview", args))
    }

    fn preview_error(&mut self, args: Value) -> Value {
        expect_error(self.fixture.send("local_wizard_preview", args))
    }

    fn apply(&mut self, plan: &Value) -> Value {
        expect_ok(self.fixture.send(
            "local_wizard_apply",
            json!({ "installationId": self.installation, "planId": plan["planId"] }),
        ))
    }

    fn apply_error(&mut self, plan: &Value) -> Value {
        expect_error(self.fixture.send(
            "local_wizard_apply",
            json!({ "installationId": self.installation, "planId": plan["planId"] }),
        ))
    }

    fn destination(&self, name: &str) -> PathBuf {
        self.fixture.game.join(name)
    }
}

fn write_artifact(root: &Path, files: &[(&str, &[u8])]) {
    fs::create_dir_all(root).unwrap();
    for (name, bytes) in files {
        fs::write(root.join(name), bytes).unwrap();
    }
}

fn entries(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// Any object under the app-owned wizard stage root. A completed publication or
/// a completed rollback leaves no run directory.
fn staging_leftovers(app: &Path) -> Vec<PathBuf> {
    match fs::read_dir(app.join("wizards")) {
        Ok(entries) => entries.map(|entry| entry.unwrap().path()).collect(),
        Err(_) => Vec::new(),
    }
}

fn artifact_bytes(wizard: &Wizard) -> Vec<(String, Vec<u8>)> {
    FILES
        .iter()
        .map(|(name, _)| ((*name).to_owned(), read(&wizard.artifact.join(name))))
        .collect()
}

fn installation_revision(wizard: &mut Wizard) -> String {
    let id = wizard.installation.clone();
    let rows = expect_ok(wizard.fixture.send("list_installations", json!({})));
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(id))
        .unwrap_or_else(|| panic!("installation {id} is not listed"))["revision"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn relocate_game(wizard: &mut Wizard, destination: &Path) {
    let id = wizard.installation.clone();
    let at = installation_revision(wizard);
    let preview = expect_ok(wizard.fixture.send(
        "game_reconfigure_preview",
        json!({
            "installationId": id,
            "at": at,
            "destination": {
                "kind": "relocate",
                "gameDir": destination.to_str().unwrap(),
            },
        }),
    ));
    expect_ok(wizard.fixture.send(
        "game_reconfigure_apply",
        json!({ "installationId": id, "planId": preview["id"] }),
    ));
}

fn deploy_empty_profile(wizard: &mut Wizard) {
    let revision = expect_ok(wizard.fixture.send("status", json!({})))["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let preview = expect_ok(wizard.fixture.send(
        "deploy_preview",
        json!({
            "atRevision": revision,
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    ));
    let operation = expect_ok(
        wizard
            .fixture
            .send("deploy_apply", json!({ "planId": preview["id"] })),
    );
    assert_ne!(operation["phase"], json!("prepared"));
    assert!(
        expect_ok(wizard.fixture.send("status", json!({})))["activeGenerationId"].is_string(),
        "the fixture has an active generation"
    );
}

#[test]
fn local_wizard_requires_exact_supplied_artifact() {
    let mut wizard = Wizard::new();
    let expected_artifact = artifact_bytes(&wizard);

    // The supplied path is an absolute directory the client already has.
    let relative = json!("supplied/skse64-2.2.6-steam");
    let mut args = wizard.args();
    args["artifact"] = relative;
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidPath", "{error}");

    let missing = wizard.fixture.temp.path().join("supplied/absent");
    let mut args = wizard.args();
    args["artifact"] = json!(missing);
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");

    let not_a_directory = wizard.fixture.temp.path().join("supplied/artifact.7z");
    fs::write(&not_a_directory, b"not a directory\n").unwrap();
    let mut args = wizard.args();
    args["artifact"] = json!(not_a_directory);
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");

    // A declared file that is absent is a prerequisite, not a download.
    fs::remove_file(wizard.artifact.join(WHATSNEW)).unwrap();
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    fs::write(wizard.artifact.join(WHATSNEW), FILES[3].1).unwrap();

    // An unreviewed file is never installed, including the same version for
    // another store.
    fs::write(wizard.artifact.join(EXTRA), b"unreviewed\n").unwrap();
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");
    fs::remove_file(wizard.artifact.join(EXTRA)).unwrap();
    fs::write(wizard.artifact.join(GOG_DLL), b"other store build\n").unwrap();
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");
    fs::remove_file(wizard.artifact.join(GOG_DLL)).unwrap();

    // A declared entry is a supplied regular file, not a link.
    let outside = wizard.fixture.temp.path().join("outside-readme.txt");
    fs::write(&outside, FILES[2].1).unwrap();
    fs::remove_file(wizard.artifact.join(README)).unwrap();
    std::os::unix::fs::symlink(&outside, wizard.artifact.join(README)).unwrap();
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");
    fs::remove_file(wizard.artifact.join(README)).unwrap();
    fs::write(wizard.artifact.join(README), FILES[2].1).unwrap();

    // Only the declared version and distribution are admitted.
    let mut args = wizard.args();
    args["version"] = json!("2.0.20");
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    let mut args = wizard.args();
    args["distribution"] = json!("epic");
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    // A refused review creates and changes nothing.
    assert_eq!(entries(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);
    assert!(!wizard.fixture.app.join("wizards").exists());
    assert_eq!(artifact_bytes(&wizard), expected_artifact);

    // The exact supplied set is admitted and still writes nothing.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    assert!(!wizard.fixture.app.join("wizards").exists());
    assert_eq!(entries(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);
    assert_eq!(artifact_bytes(&wizard), expected_artifact);
}

#[test]
fn local_wizard_rolls_back_after_partial_publish() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    let expected_artifact = artifact_bytes(&wizard);

    // The first publication completes, then the forced cut fails the second.
    wizard.fixture.workspace.proof().fail_wizard_effect(2);
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "Io", "{error}");

    // The already-published file is removed; the cut file and the remaining
    // map are untouched, and no partial success is reported.
    assert_eq!(entries(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);
    for (name, _) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} survived a rolled-back apply"
        );
    }
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "a completed rollback leaves no app-owned stage"
    );
    assert_eq!(
        artifact_bytes(&wizard),
        expected_artifact,
        "the supplied artifact is the source, never a casualty of apply"
    );

    // The same review can be taken again and publishes the complete map.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    let applied = wizard.apply(&plan);
    assert_eq!(applied["noOp"], json!(false));
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    assert!(staging_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn local_wizard_rerun_is_a_noop() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.apply(&plan);

    let before: Vec<(String, u64, i64, i64)> = FILES
        .iter()
        .map(|(name, _)| {
            let metadata = fs::metadata(wizard.destination(name)).unwrap();
            (
                (*name).to_owned(),
                metadata.ino(),
                metadata.mtime(),
                metadata.mtime_nsec(),
            )
        })
        .collect();

    // An exactly installed release is a no-op: no stage, no write, no new name.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("complete"));
    let applied = wizard.apply(&plan);
    assert_eq!(applied["noOp"], json!(true));
    assert_eq!(applied["files"], json!([]));
    assert_eq!(applied["artifactKept"], json!(true));
    assert_eq!(applied["stageRemoved"], json!(true));
    assert!(
        !wizard.fixture.app.join("wizards").exists(),
        "a no-op creates no stage"
    );
    for (name, ino, seconds, nanos) in before {
        let metadata = fs::metadata(wizard.destination(&name)).unwrap();
        assert_eq!(metadata.ino(), ino, "{name} was rewritten");
        assert_eq!(
            (metadata.mtime(), metadata.mtime_nsec()),
            (seconds, nanos),
            "{name} kept its exact modification time"
        );
    }

    // A partial install publishes only the missing file.
    fs::remove_file(wizard.destination(README)).unwrap();
    let loader_before = fs::metadata(wizard.destination(LOADER)).unwrap().ino();
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("partial"));
    let applied = wizard.apply(&plan);
    assert_eq!(applied["noOp"], json!(false));
    assert_eq!(applied["files"].as_array().unwrap().len(), 1);
    assert_eq!(applied["files"][0]["target"], json!(README));
    assert_eq!(read(&wizard.destination(README)), FILES[2].1);
    assert_eq!(
        fs::metadata(wizard.destination(LOADER)).unwrap().ino(),
        loader_before,
        "an identical file is never rewritten to repair its sibling"
    );

    // A destination that changes after review is stale at Apply.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("complete"));
    fs::write(wizard.destination(DLL), b"changed after review\n").unwrap();
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(read(&wizard.destination(DLL)), b"changed after review\n");
    for (name, bytes) in [FILES[0], FILES[2], FILES[3]] {
        assert_eq!(read(&wizard.destination(name)), bytes);
    }

    // A different destination refuses before a new plan exists.
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "TargetCollision", "{error}");
    assert_eq!(read(&wizard.destination(DLL)), b"changed after review\n");
}

#[test]
fn local_wizard_publishes_the_reviewed_map() {
    let mut wizard = Wizard::new();
    let expected_artifact = artifact_bytes(&wizard);
    let plan = wizard.preview();

    assert_eq!(plan["wizard"], json!(WIZARD));
    assert_eq!(plan["version"], json!(VERSION));
    assert_eq!(plan["distribution"], json!(DISTRIBUTION));
    assert_eq!(plan["runtime"], json!(RUNTIME));
    assert_eq!(plan["gameKey"], json!(GAME));
    assert_eq!(plan["artifact"], json!(wizard.artifact));
    assert_eq!(plan["profileId"], json!(wizard.profile));
    assert_eq!(plan["at"], json!(wizard.revision));
    assert_eq!(plan["state"], json!("absent"));

    let expected_entries: Vec<Value> = FILES
        .iter()
        .map(|(name, bytes)| {
            json!({
                "path": name,
                "len": bytes.len(),
                "sha256": sha256_hex(bytes),
            })
        })
        .collect();
    assert_eq!(plan["artifactEntries"], Value::Array(expected_entries));

    let expected_files: Vec<Value> = FILES
        .iter()
        .map(|(name, bytes)| {
            json!({
                "role": "game_root",
                "source": name,
                "target": name,
                "len": bytes.len(),
                "sha256": sha256_hex(bytes),
            })
        })
        .collect();
    assert_eq!(plan["files"], Value::Array(expected_files.clone()));

    // Preview creates no stage and no target.
    assert!(!wizard.fixture.app.join("wizards").exists());
    for (name, _) in FILES {
        assert!(!wizard.destination(name).exists());
    }

    let applied = wizard.apply(&plan);
    assert_eq!(applied["planId"], plan["planId"]);
    assert_eq!(applied["wizard"], json!(WIZARD));
    assert_eq!(applied["version"], json!(VERSION));
    assert_eq!(applied["distribution"], json!(DISTRIBUTION));
    assert_eq!(applied["gameKey"], json!(GAME));
    assert_eq!(applied["noOp"], json!(false));
    assert_eq!(applied["artifactKept"], json!(true));
    assert_eq!(applied["stageRemoved"], json!(true));
    assert_eq!(applied["files"], Value::Array(expected_files));

    for (name, bytes) in FILES {
        let target = wizard.destination(name);
        assert_eq!(read(&target), bytes, "{name}");
        assert_eq!(sha256_hex(&read(&target)), sha256_hex(bytes));
    }

    // The supplied loader is published as inert bytes, never executed.
    assert!(
        !wizard.fixture.game.join("wizard-ran").exists(),
        "the local wizard starts no process"
    );
    assert!(!wizard.artifact.join("wizard-ran").exists());

    // Only the game root changed: the artifact and the Data role are untouched.
    assert_eq!(artifact_bytes(&wizard), expected_artifact);
    assert_eq!(
        entries(&wizard.fixture.game.join("Data")),
        Vec::<String>::new()
    );
    assert!(staging_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn local_wizard_publishes_the_gog_release() {
    let mut wizard = Wizard::new();
    let gog_dll_bytes: &[u8] = b"inert reviewed gog dll bytes\n";
    let gog_artifact = wizard.fixture.temp.path().join("supplied/skse64-2.2.6-gog");
    let gog_files = [
        (LOADER, FILES[0].1),
        (GOG_DLL, gog_dll_bytes),
        (README, FILES[2].1),
        (WHATSNEW, FILES[3].1),
    ];
    write_artifact(&gog_artifact, &gog_files);

    let mut args = wizard.args();
    args["artifact"] = json!(gog_artifact.clone());
    args["distribution"] = json!("gog");
    let plan = expect_ok(wizard.fixture.send("local_wizard_preview", args));
    assert_eq!(plan["artifact"], json!(gog_artifact));
    assert_eq!(plan["distribution"], json!("gog"));
    assert_eq!(plan["runtime"], json!("1.6.1179"));
    assert_eq!(plan["gameKey"], json!(GAME));
    assert_eq!(plan["files"][1]["source"], json!(GOG_DLL));
    assert_eq!(plan["files"][1]["target"], json!(GOG_DLL));

    let applied = wizard.apply(&plan);
    assert_eq!(applied["distribution"], json!("gog"));
    assert_eq!(applied["noOp"], json!(false));
    for (name, bytes) in gog_files {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    assert!(
        !wizard.destination(DLL).exists(),
        "the steam build is not part of the gog release"
    );
    assert!(staging_leftovers(&wizard.fixture.app).is_empty());
}

#[test]
fn local_wizard_artifact_changed_after_preview_is_stale() {
    let mut wizard = Wizard::new();
    let before = artifact_bytes(&wizard);
    let plan = wizard.preview();

    fs::write(wizard.artifact.join(DLL), b"changed supplied bytes\n").unwrap();
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    for (name, _) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} was published from a stale artifact"
        );
    }
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "a stale artifact creates no stage"
    );

    let after = artifact_bytes(&wizard);
    for (index, (entry, prior)) in FILES.iter().zip(&before).enumerate() {
        let name = entry.0;
        if name != DLL {
            assert_eq!(
                &after[index].1, &prior.1,
                "Marduk changed {name} in the supplied artifact"
            );
        }
    }
}

#[test]
fn local_wizard_ignores_extra_artifact_directories() {
    let mut wizard = Wizard::new();
    let extra = wizard.artifact.join("extras");
    fs::create_dir_all(extra.join("nested")).unwrap();
    fs::write(extra.join("unreviewed.bin"), b"never installed\n").unwrap();
    fs::write(extra.join("nested/deep.bin"), b"never installed\n").unwrap();

    let plan = wizard.preview();
    let reviewed: Vec<&str> = plan["artifactEntries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        reviewed,
        FILES.iter().map(|(name, _)| *name).collect::<Vec<_>>()
    );

    wizard.apply(&plan);
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    assert!(
        !wizard.fixture.game.join("extras").exists(),
        "an extra artifact directory is not installed"
    );
    assert!(!wizard.fixture.game.join("unreviewed.bin").exists());
    assert!(!wizard.fixture.game.join("nested").exists());
    assert!(
        extra.join("nested/deep.bin").exists(),
        "the supplied directory is never removed"
    );
}

#[test]
fn local_wizard_refuses_a_non_skyrim_detected_title() {
    let mut wizard = Wizard::new();
    let database = rusqlite::Connection::open(wizard.fixture.app.join("catalog.sqlite3")).unwrap();
    database
        .execute("UPDATE installations SET game_key = 'fallout4'", [])
        .unwrap();
    drop(database);
    wizard.fixture.workspace = wizard.fixture.reopen();

    let args = wizard.args();
    let error = wizard.preview_error(args);
    // A registered title without the wizard's tool is a typed refusal; only an
    // unknown key is an invalid request.
    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    assert!(!wizard.fixture.app.join("wizards").exists());
    assert_eq!(entries(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);
}

#[test]
fn local_wizard_rolls_back_a_post_rename_failure() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    let expected_artifact = artifact_bytes(&wizard);

    // The first publication completes and is journaled, the second rename
    // succeeds and is journaled before its post-rename check fails.
    wizard.fixture.workspace.proof().fail_wizard_post_publish(2);
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "Io", "{error}");

    // The just-created target is undone with the earlier one, and no partial
    // success is reported.
    assert_eq!(entries(&wizard.fixture.game), ["Data", "SkyrimSE.exe"]);
    for (name, _) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} survived a rolled-back post-rename failure"
        );
    }
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "a completed rollback leaves no app-owned stage"
    );
    assert_eq!(artifact_bytes(&wizard), expected_artifact);

    // The review can be taken again and publishes the complete map.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    wizard.apply(&plan);
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
}

#[test]
fn local_wizard_plan_is_stale_after_relocation() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));

    let relocated = wizard.fixture.temp.path().join("relocated game");
    relocate_game(&mut wizard, &relocated);

    // The plan still names the earlier installation/data binding.
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    for (name, _) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} was published into the old root after relocation"
        );
        assert!(
            !relocated.join(name).exists(),
            "{name} was published into the relocated root from a stale plan"
        );
    }
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "a stale plan creates no stage"
    );
}

#[test]
fn local_wizard_presence_changed_after_complete_review_is_stale() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    wizard.apply(&plan);

    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("complete"));

    // An identical target removed after review is a changed presence, not a
    // fresh partial install.
    fs::remove_file(wizard.destination(README)).unwrap();
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert!(!wizard.destination(README).exists());
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "a stale presence creates no stage"
    );

    // A fresh partial review publishes only the missing file.
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("partial"));
    let applied = wizard.apply(&plan);
    assert_eq!(applied["noOp"], json!(false));
    assert_eq!(applied["files"].as_array().unwrap().len(), 1);
    assert_eq!(applied["files"][0]["target"], json!(README));
    assert_eq!(read(&wizard.destination(README)), FILES[2].1);
}

#[test]
fn local_wizard_apply_refuses_an_active_deployment() {
    let mut wizard = Wizard::new();
    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));

    deploy_empty_profile(&mut wizard);

    // A deployment owns the live game root; an absent wizard target must not
    // be published into it, and no no-op may be inferred from deployed bytes.
    let error = wizard.apply_error(&plan);
    assert_eq!(code(&error), "ActiveDeployment", "{error}");
    for (name, _) in FILES {
        assert!(
            !wizard.destination(name).exists(),
            "{name} was published during an active deployment"
        );
    }
    assert!(
        staging_leftovers(&wizard.fixture.app).is_empty(),
        "an active deployment creates no wizard stage"
    );
}

#[test]
fn local_wizard_ignores_non_utf8_extra_directories() {
    let mut wizard = Wizard::new();
    let directory_name = std::ffi::OsString::from_vec(vec![b'e', b'x', b't', b'r', b'a', 0x80]);
    let extra = wizard.artifact.join(&directory_name);
    fs::create_dir_all(extra.join("nested")).unwrap();
    fs::write(extra.join("unreviewed.bin"), b"never installed\n").unwrap();

    let plan = wizard.preview();
    assert_eq!(plan["state"], json!("absent"));
    wizard.apply(&plan);
    for (name, bytes) in FILES {
        assert_eq!(read(&wizard.destination(name)), bytes, "{name}");
    }
    assert!(
        !wizard.fixture.game.join(&directory_name).exists(),
        "a non-UTF-8 extra directory is not installed"
    );
    assert!(extra.join("nested").exists());

    // A non-UTF-8 regular file is still an unreviewed payload.
    let file_name = std::ffi::OsString::from_vec(vec![b'f', b'i', b'l', b'e', 0x80]);
    fs::write(wizard.artifact.join(&file_name), b"unreviewed\n").unwrap();
    let args = wizard.args();
    let error = wizard.preview_error(args);
    assert_eq!(code(&error), "InvalidRequest", "{error}");
}
