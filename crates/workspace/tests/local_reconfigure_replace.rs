//! Frozen D-17 oracle: replace an unavailable Steam registration.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

mod support;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use marduk_core::{deployment::GenerationId, recovery::Journal};
use marduk_games::{GameTarget, skyrim_se::LAYOUT};
use marduk_platform::{DEPLOYMENT_MARKER, bind_installation};
use marduk_storage::{Catalog, operation_journal::OperationJournal};
use marduk_workspace::{Envelope, Purpose, Workspace};
use serde_json::{Value, json};
use support::{expect_code, expect_error, expect_ok, ok, send};
use zip_fixture::{ClassicZip, Record};

const TITLE: &str = "Skyrim Special Edition";
const APP_ID: u32 = 489830;
const ASSET: &str = "Data/textures/base.dds";
static SERIAL: Mutex<()> = Mutex::new(());

struct Fixture {
    temp: tempfile::TempDir,
    app: PathBuf,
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
            app,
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

    fn import_mod(&mut self) {
        let profile = ok(&mut self.workspace, "status", json!({}))["profile"].clone();
        let zip = self.temp.path().join("mod.zip");
        fs::write(
            &zip,
            ClassicZip::new(&[Record::file(b"textures/base.dds", b"mod\n")]).bytes,
        )
        .unwrap();
        let prepared = ok(
            &mut self.workspace,
            "import_preview",
            json!({
                "archive": zip,
                "profileId": profile["id"],
                "at": profile["revision"],
                "target": { "kind": "append", "name": "Mod" },
            }),
        );
        ok(
            &mut self.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        );
    }

    fn deployment(&mut self) -> Value {
        let status = ok(&mut self.workspace, "status", json!({}));
        ok(
            &mut self.workspace,
            "deploy_preview",
            json!({
                "atRevision": status["profile"]["revision"],
                "mode": "linux_hardlink",
                "settings": "assets_only",
            }),
        )
    }

    fn deploy(&mut self, plan: &Value) -> Value {
        ok(
            &mut self.workspace,
            "deploy_apply",
            json!({ "planId": plan["id"] }),
        )
    }

    fn refuse_without_write(&mut self, error: &Value, expected: &str) {
        let rows = listed(&mut self.workspace);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["revision"], self.revision);
        assert_eq!(rows[0]["id"], self.id);
        expect_code(error, expected);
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

fn operation(workspace: &mut Workspace, id: &Value) -> Value {
    ok(workspace, "operation", json!({ "operationId": id }))
}

#[test]
fn replace_adopts_moved_steam_root_and_keeps_identity_and_profiles() {
    let mut f = Fixture::new();
    f.import_mod();
    ok(
        &mut f.workspace,
        "create_profile",
        json!({ "installationId": f.id, "name": "Other profile" }),
    );
    let profiles = ok(
        &mut f.workspace,
        "list_profiles",
        json!({ "installationId": f.id }),
    );
    assert_eq!(profiles.as_array().unwrap().len(), 2);
    let profile = ok(&mut f.workspace, "status", json!({}))["profile"].clone();
    assert_eq!(profile["members"][0]["displayName"], "Mod");
    let deploy = f.deployment();
    let deployed = f.deploy(&deploy);
    assert_eq!(deployed["phase"], "completed");
    assert_eq!(fs::read(f.source.join(ASSET)).unwrap(), b"mod\n");
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({ "installationId": f.id }),
    );
    assert_eq!(restored["operation"]["phase"], "completed");
    let deploy_history = operation(&mut f.workspace, &deployed["id"]);
    let restore_history = operation(&mut f.workspace, &restored["operation"]["id"]);
    assert!(!deploy_history["retained"].as_array().unwrap().is_empty());
    let backups: Vec<_> = [&deploy_history, &restore_history]
        .into_iter()
        .filter_map(|op| op["retainedFiles"].as_array())
        .flatten()
        .map(|receipt| {
            let path = PathBuf::from(text(&receipt["path"]));
            let bytes = fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect();
    assert!(!backups.is_empty(), "the old operations retain bytes");

    let parked = f.park_source();
    game_at(&f.source);
    fs::write(f.source.join(ASSET), b"unrelated source occupant\n").unwrap();
    let target = f.destination();
    let target_asset = target.join(ASSET);
    fs::write(&target_asset, b"already moved by Steam\n").unwrap();
    let inode = fs::metadata(&target_asset).unwrap().ino();
    let before = listed(&mut f.workspace);
    assert_eq!(
        before[0]["target"]["available"], false,
        "different identities"
    );

    let reviewed = expect_ok(f.review(&target));
    assert_eq!(reviewed["kind"], "replace");
    assert_eq!(reviewed["installationId"], f.id);
    assert_eq!(reviewed["at"], f.revision);
    assert_eq!(reviewed["gameKey"], "skyrim_se");
    assert_eq!(reviewed["destinationLabel"], TITLE);
    assert_eq!(reviewed["sourceKept"], true);
    assert!(reviewed.get("manifest").is_none());
    assert_eq!(listed(&mut f.workspace), before, "Review does not publish");

    let applied = expect_ok(f.apply(&reviewed));
    assert_eq!(applied["kind"], "replace");
    assert_eq!(applied["installationId"], f.id);
    assert_eq!(applied["label"], TITLE);
    assert_eq!(applied["sourceKept"], true);
    assert!(applied.get("manifest").is_none());
    assert_ne!(applied["at"], f.revision);

    let mut reopened = Workspace::open(&f.app).unwrap();
    let rows = listed(&mut reopened);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], f.id);
    assert_eq!(rows[0]["label"], applied["label"]);
    assert_eq!(rows[0]["revision"], applied["at"]);
    assert_eq!(rows[0]["target"]["available"], true);
    assert_eq!(rows[0]["selected"], true);
    assert_eq!(
        ok(
            &mut reopened,
            "list_profiles",
            json!({ "installationId": f.id })
        ),
        profiles
    );
    let status = ok(&mut reopened, "status", json!({}));
    assert_eq!(status["profile"], profile);
    assert!(status["activeGenerationId"].is_null());
    assert_eq!(
        ok(&mut reopened, "restore", json!({ "installationId": f.id }))["code"],
        "NoActiveDeployment"
    );
    assert_eq!(operation(&mut reopened, &deployed["id"]), deploy_history);
    assert_eq!(
        operation(&mut reopened, &restored["operation"]["id"]),
        restore_history
    );
    let mut journal = OperationJournal::open(&f.app).unwrap();
    let record = journal.selected_installation().unwrap().unwrap();
    assert_eq!(record.locator, target);
    assert_eq!(
        record.steamapps.as_deref(),
        target.parent().unwrap().parent()
    );
    let generation =
        GenerationId::try_from_u64(text(&deployed["generationId"]).parse().unwrap()).unwrap();
    assert_eq!(
        journal
            .generation(generation)
            .unwrap()
            .deploy
            .get()
            .to_string(),
        deployed["id"]
    );
    for (path, bytes) in backups {
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
    assert_eq!(fs::metadata(&target_asset).unwrap().ino(), inode);
    assert_eq!(fs::read(target_asset).unwrap(), b"already moved by Steam\n");
    assert!(!target.join(DEPLOYMENT_MARKER).exists());
    assert_eq!(fs::read(parked.join(ASSET)).unwrap(), b"base\n");
    assert_eq!(
        fs::read(f.source.join(ASSET)).unwrap(),
        b"unrelated source occupant\n"
    );
}

#[test]
fn replace_refuses_when_the_recorded_root_still_binds() {
    let mut f = Fixture::new();
    let target = f.destination();
    let error = expect_error(f.review(&target));
    assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], true);
    f.refuse_without_write(&error, "TargetUnavailable");
}

#[test]
fn replace_refuses_a_different_steam_app_or_game() {
    let mut f = Fixture::new();
    f.park_source();
    let target = f.destination();
    let steamapps = target.parent().unwrap().parent().unwrap();
    let other = "Another game";
    game_at(&steamapps.join("common").join(other));

    manifest(steamapps, APP_ID, 22380, TITLE);
    let wrong_app = expect_error(f.review(&target));
    manifest(steamapps, APP_ID, APP_ID, other);
    let wrong_dir = expect_error(f.review(&target));
    manifest(steamapps, APP_ID, APP_ID, TITLE);

    // Only Skyrim can mint an installation handle today. Keep the picked
    // directories and Steam manifest but replace the Skyrim layout marker.
    let picked = f
        .workspace
        .remember_selection(Purpose::Installation, target.clone())
        .unwrap()
        .to_string();
    fs::rename(target.join("SkyrimSE.exe"), target.join("FalloutNV.exe")).unwrap();
    let wrong_game = expect_error(f.preview(json!({ "kind": "replace", "selectionId": picked })));
    let wrong_purpose = f
        .workspace
        .remember_selection(Purpose::Relocate, target.clone())
        .unwrap()
        .to_string();
    for destination in [
        json!({ "kind": "replace" }),
        json!({ "kind": "replace", "gameDir": target }),
        json!({ "kind": "replace", "selectionId": picked, "gameDir": target }),
    ] {
        expect_code(&expect_error(f.preview(destination)), "InvalidRequest");
    }
    let wrong_picker =
        expect_error(f.preview(json!({ "kind": "replace", "selectionId": wrong_purpose })));
    for error in [wrong_app, wrong_dir, wrong_game] {
        f.refuse_without_write(&error, "TargetUnavailable");
    }
    f.refuse_without_write(&wrong_picker, "InvalidRequest");
}

#[test]
fn replace_refuses_active_pending_or_launching_work() {
    let active = {
        let mut f = Fixture::new();
        f.import_mod();
        let plan = f.deployment();
        assert_eq!(f.deploy(&plan)["phase"], "completed");
        assert!(ok(&mut f.workspace, "status", json!({}))["activeGenerationId"].is_string());
        f.park_source();
        let target = f.destination();
        expect_error(f.review(&target))
    };
    let pending = {
        let mut f = Fixture::new();
        f.import_mod();
        let plan = f.deployment();
        f.workspace
            .proof()
            .set_before_effect(|| panic!("cut before the deployment effect"));
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.deploy(&plan)));
        assert!(cut.is_err());
        f.park_source();
        f.workspace = Workspace::open(&f.app).unwrap();
        assert!(ok(&mut f.workspace, "status", json!({}))["pending"].is_object());
        let target = f.destination();
        expect_error(f.review(&target))
    };
    let launch = {
        let mut f = Fixture::new();
        let wrapper = f.temp.path().join("bwrap");
        fs::set_permissions(
            f.source.join("SkyrimSE.exe"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        fs::write(
            &wrapper,
            "#!/bin/sh\ncase \"$*\" in\n  *--help*) printf '  --bind\\n  --dev-bind\\n'; exit 0;;\n  *) exit 0;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755)).unwrap();
        f.workspace.proof().set_game_target(GameTarget::Native);
        f.workspace.proof().set_settings_roles(Vec::new());
        f.workspace.proof().set_view_wrapper(wrapper);
        let status = ok(&mut f.workspace, "status", json!({}));
        let launch = ok(
            &mut f.workspace,
            "launch_preview",
            json!({
                "installationId": f.id,
                "atRevision": status["profile"]["revision"],
                "executable": { "kind": "game" },
            }),
        );
        assert!(launch["launchId"].is_string());
        f.park_source();
        let target = f.destination();
        expect_error(f.review(&target))
    };
    let mut f = Fixture::new();
    f.park_source();
    let target = f.destination();
    let binding = bind_installation(&target, &LAYOUT).unwrap();
    let own = Catalog::open(&f.app).unwrap().id();
    binding.claim_deployment(own, &f.app).unwrap();
    let owned = expect_error(f.review(&target));
    assert!(target.join(DEPLOYMENT_MARKER).is_file());
    binding.clear_deployment(own).unwrap();
    let foreign_app = f.temp.path().join("foreign");
    let foreign_id = Catalog::open(&foreign_app).unwrap().id();
    binding.claim_deployment(foreign_id, &foreign_app).unwrap();
    let foreign = expect_error(f.review(&target));
    assert!(target.join(DEPLOYMENT_MARKER).is_file());

    expect_code(&active, "ActiveDeployment");
    expect_code(&pending, "Busy");
    expect_code(&launch, "Busy");
    f.refuse_without_write(&owned, "ActiveDeployment");
    f.refuse_without_write(&foreign, "ActiveDeployment");

    binding.clear_deployment(foreign_id).unwrap();
    let reviewed = expect_ok(f.review(&target));
    binding.claim_deployment(own, &f.app).unwrap();
    let occupied_after_review = expect_error(f.apply(&reviewed));
    f.refuse_without_write(&occupied_after_review, "ActiveDeployment");
    assert!(target.join(DEPLOYMENT_MARKER).is_file());
}

#[test]
fn replace_apply_refuses_a_changed_destination_or_revision() {
    for (change_data_only, recreate) in [(true, true), (false, true), (false, false)] {
        let mut f = Fixture::new();
        f.park_source();
        let target = f.destination();
        let review = expect_ok(f.review(&target));

        let changed = if change_data_only {
            target.join("Data")
        } else {
            target.clone()
        };
        fs::rename(changed, f.temp.path().join("reviewed")).unwrap();
        if recreate {
            game_at(&target);
            fs::write(target.join(ASSET), b"unreviewed\n").unwrap();
        }
        let error = expect_error(f.apply(&review));
        f.refuse_without_write(&error, "StalePlan");
        assert_eq!(listed(&mut f.workspace)[0]["target"]["available"], false);
        if recreate {
            assert_eq!(fs::read(target.join(ASSET)).unwrap(), b"unreviewed\n");
        } else {
            assert!(!target.exists());
        }
    }

    let mut f = Fixture::new();
    let parked = f.park_source();
    let target = f.destination();
    let review = expect_ok(f.review(&target));
    let mut other = Workspace::open(&f.app).unwrap();
    let rebound = expect_ok(preview(
        &mut other,
        &f.id,
        &f.revision,
        json!({ "kind": "rebind", "gameDir": parked }),
    ));
    let rebound = expect_ok(apply(&mut other, &f.id, &rebound));
    assert_ne!(rebound["at"], f.revision);

    expect_code(&expect_error(f.apply(&review)), "StalePlan");
    let rows = listed(&mut f.workspace);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["revision"], rebound["at"]);
    assert_eq!(rows[0]["label"], "parked");
    assert_eq!(rows[0]["target"]["available"], true);
    assert_eq!(fs::read(target.join(ASSET)).unwrap(), b"base\n");
}
