#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::PathBuf;

use marduk_core::deployment::PlanId;
use marduk_storage::operation_journal::OperationJournal;
use marduk_workspace::{Code, Envelope, LINUX_HARDLINK, Operation, Request, RestoreResult};
use serde_json::json;
use support::{Fixture, expect_ok, ok, read};
use zip_fixture::{ClassicZip, Record};

const PAYLOAD: &[u8] = b"deployed\n";

struct Deployment {
    fixture: Fixture,
    data: PathBuf,
    installation: String,
    profile: String,
}

impl Deployment {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        assert!(
            marduk_platform::deploy_volume_qualified(&fixture.game),
            "this witness needs a qualified volume; point TMPDIR at tmpfs or Btrfs"
        );
        let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
            fixture.game.to_str().unwrap(),
            None,
        )));
        Self {
            data: fixture.game.join("Data"),
            installation: setup["installation"]["id"].as_str().unwrap().to_owned(),
            profile: setup["profile"]["id"].as_str().unwrap().to_owned(),
            fixture,
        }
    }

    fn revision(&mut self) -> String {
        expect_ok(self.fixture.workspace.dispatch(Request::status()))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn import(&mut self, name: &str, paths: &[&str]) -> String {
        let records: Vec<_> = paths
            .iter()
            .map(|path| Record::file(path.as_bytes(), PAYLOAD))
            .collect();
        let archive = self.fixture.temp.path().join(format!("{name}.zip"));
        fs::write(&archive, ClassicZip::new(&records).bytes).unwrap();
        let revision = self.revision();
        let prepared = expect_ok(self.fixture.workspace.dispatch(Request::import_preview(
            None,
            archive.to_str(),
            &self.profile,
            &revision,
            json!({ "kind": "append", "name": name }),
        )));
        let imported = expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::import_apply(prepared["id"].as_str().unwrap())),
        );
        let member = imported["members"].as_array().unwrap().last().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        self.set_enabled(&member, true);
        member
    }

    fn set_enabled(&mut self, member: &str, enabled: bool) {
        let view = ok(
            &mut self.fixture.workspace,
            "profile_view",
            json!({ "profileId": self.profile }),
        );
        expect_ok(self.fixture.workspace.dispatch(Request::edit_modlist(
            &self.profile,
            view["modlistAt"].as_str().unwrap(),
            json!({ "kind": "set_enabled", "memberIds": [member], "enabled": enabled }),
        )));
    }

    fn preview(&mut self) -> String {
        let revision = self.revision();
        expect_ok(self.fixture.workspace.dispatch(Request::deploy_preview(
            &revision,
            LINUX_HARDLINK,
            "assets_only",
        )))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn apply(&mut self, plan: &str) {
        let applied = expect_ok(self.fixture.workspace.dispatch(Request::deploy_apply(plan)));
        assert_completed(serde_json::from_value(applied).unwrap());
    }

    fn apply_refusal(&mut self, plan: &str) -> Code {
        match self.fixture.workspace.dispatch(Request::deploy_apply(plan)) {
            Envelope::Error { error } => error.code,
            Envelope::Ok { result } => panic!("expected a refusal, applied {result}"),
        }
    }

    fn restore(&mut self) {
        self.fixture.workspace = self.fixture.reopen();
        let restored = expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::restore(&self.installation)),
        );
        let RestoreResult::Operation { operation } = serde_json::from_value(restored).unwrap()
        else {
            panic!("expected a tracked Restore");
        };
        assert_completed(operation);
    }
}

#[track_caller]
fn assert_completed(operation: Operation) {
    assert_eq!(operation.phase, "completed", "{operation:?}");
    assert!(operation.blocker.is_none(), "{operation:?}");
}

#[test]
fn restore_keeps_a_parent_another_unclaimed_preview_binds() {
    let mut deploy = Deployment::new();
    deploy.import("Nested", &["shared/deep/file.dds"]);
    let first = deploy.preview();
    let second = deploy.preview();
    let shared = deploy.data.join("shared/deep");
    assert!(shared.is_dir(), "Preview did not create the shared parent");
    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    let first_id = PlanId::try_from_u64(first.parse().unwrap()).unwrap();
    let before = journal.preview_parents(first_id).unwrap();
    assert!(
        before
            .iter()
            .any(|parent| parent.path.as_str() == "shared/deep"),
        "{before:?}"
    );
    drop(journal);

    deploy.apply(&first);
    deploy.restore();

    assert!(
        shared.is_dir(),
        "Restore removed a parent another preview still binds"
    );
    let operation = OperationJournal::open(&deploy.fixture.app).unwrap();
    let after = operation.preview_parents(first_id).unwrap();
    assert_eq!(
        after, before,
        "Restore dropped the receipts of the parents it kept"
    );
    drop(operation);
    drop(second);
}

#[test]
fn a_discarded_plan_cannot_apply_after_the_profile_returns() {
    let mut deploy = Deployment::new();
    let member = deploy.import("Toggle", &["added/deep/file.dds"]);
    let plan = deploy.preview();
    let revision = deploy.revision();
    let plan_id = PlanId::try_from_u64(plan.parse().unwrap()).unwrap();
    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    assert!(
        !journal.preview_parents(plan_id).unwrap().is_empty(),
        "the witness plan must have created a recorded parent"
    );
    drop(journal);
    // Keep the created parent non-empty so the refused Apply's cleanup keeps
    // the tree and the later attempt differs only by the discard record.
    fs::write(deploy.data.join("added/deep/keep.txt"), b"keep\n").unwrap();
    let target = deploy.data.join("added/deep/file.dds");

    deploy.set_enabled(&member, false);
    assert_eq!(deploy.apply_refusal(&plan), Code::StalePlan);
    deploy.set_enabled(&member, true);
    assert_eq!(deploy.revision(), revision, "the profile did not return");

    assert_eq!(
        deploy.apply_refusal(&plan),
        Code::StalePlan,
        "a discarded plan applied without its creation receipts"
    );
    assert!(!target.exists());
    assert_eq!(read(&deploy.data.join("added/deep/keep.txt")), b"keep\n");

    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    assert!(journal.preview_parents_discarded(plan_id).unwrap());
}

#[test]
fn refused_apply_ignores_a_claimed_plans_intent() {
    let mut deploy = Deployment::new();
    deploy.import("Shared", &["shared/deep/file.dds"]);
    let first = deploy.preview();
    deploy.apply(&first);
    deploy.restore();

    let parent = deploy.data.join("shared/deep");
    assert!(!parent.exists(), "Restore left the recorded parent behind");

    let second = deploy.preview();
    assert!(
        parent.is_dir(),
        "Preview did not recreate the shared parent"
    );
    let second_id = PlanId::try_from_u64(second.parse().unwrap()).unwrap();
    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    let recorded = journal.preview_parents(second_id).unwrap();
    assert!(
        recorded
            .iter()
            .any(|record| record.path.as_str() == "shared/deep"),
        "{recorded:?}"
    );
    drop(journal);

    // The deployed plan is claimed and can never Apply again, so its intent
    // must not hold the directory the new preview recreated.
    let installation: u64 = deploy.installation.parse().unwrap();
    let other: u64 = expect_ok(deploy.fixture.send(
        "create_profile",
        json!({ "installationId": installation.to_string(), "name": "Other" }),
    ))["profile"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    expect_ok(deploy.fixture.send(
        "select_profile",
        json!({ "installationId": installation.to_string(), "profileId": other.to_string() }),
    ));

    assert_eq!(deploy.apply_refusal(&second), Code::StalePlan);
    assert!(
        !parent.exists(),
        "refused Apply kept a parent only a claimed plan referenced"
    );
}

#[test]
fn a_settings_only_plan_stays_replayable_after_a_stale_apply() {
    let mut deploy = Deployment::new();
    let installation: u64 = deploy.installation.parse().unwrap();
    let a: u64 = deploy.profile.parse().unwrap();
    let plugins = deploy.fixture.temp.path().join("settings/PluginSettings");
    let ini = deploy.fixture.temp.path().join("settings/GameIni");
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&ini).unwrap();
    fs::write(plugins.join("plugins.txt"), b"# pre\n").unwrap();
    deploy
        .fixture
        .workspace
        .proof()
        .set_settings_paths(installation, plugins.clone(), ini);
    fs::write(
        deploy
            .fixture
            .app
            .join("profiles")
            .join(a.to_string())
            .join("loadorder.txt"),
        b"*One.esp\n",
    )
    .unwrap();

    let revision = deploy.revision();
    let plan = expect_ok(deploy.fixture.workspace.dispatch(Request::deploy_preview(
        &revision,
        LINUX_HARDLINK,
        "full",
    )))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let plan_id = PlanId::try_from_u64(plan.parse().unwrap()).unwrap();
    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    assert!(
        journal.preview_parents(plan_id).unwrap().is_empty(),
        "a settings-only preview creates no Data parents"
    );
    drop(journal);

    let b: u64 = expect_ok(deploy.fixture.send(
        "create_profile",
        json!({ "installationId": installation.to_string(), "name": "B" }),
    ))["profile"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    expect_ok(deploy.fixture.send(
        "select_profile",
        json!({ "installationId": installation.to_string(), "profileId": b.to_string() }),
    ));
    assert_eq!(deploy.apply_refusal(&plan), Code::StalePlan);

    // Returning to A restores the exact reviewed revision, and because the
    // stale Apply had no creation receipts to discard, the plan still applies.
    expect_ok(deploy.fixture.send(
        "select_profile",
        json!({ "installationId": installation.to_string(), "profileId": a.to_string() }),
    ));
    assert_eq!(deploy.revision(), revision, "the profile did not return");
    deploy.apply(&plan);
    let replay = expect_ok(
        deploy
            .fixture
            .workspace
            .dispatch(Request::deploy_apply(&plan)),
    );
    let replay: Operation = serde_json::from_value(replay).unwrap();
    assert_completed(replay);

    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    assert!(!journal.preview_parents_discarded(plan_id).unwrap());
}
