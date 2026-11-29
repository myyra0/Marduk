#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::process::Command;

use marduk_core::{deployment::PlanId, root_identity::NativeIdentity, targets::RootRole};
use marduk_storage::operation_journal::OperationJournal;
use marduk_workspace::{
    Code, Envelope, LINUX_HARDLINK, Operation, Request, RestoreResult, Workspace,
};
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

    fn deploy(&mut self, paths: &[&str]) {
        self.import("Deployment", paths);
        let plan = self.preview();
        self.apply(&plan);
        for path in paths {
            assert_eq!(read(&self.data.join(path)), PAYLOAD);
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
fn restore_removes_only_empty_recorded_parents() {
    let mut deploy = Deployment::new();
    let outer = deploy.data.join("added");
    let inner = outer.join("deep");
    deploy.import("Nested", &["added/deep/file.dds"]);
    assert!(!outer.exists());
    let plan = deploy.preview();
    assert_eq!(fs::read_dir(&inner).unwrap().count(), 0);
    let outer_ino = fs::metadata(&outer).unwrap().ino();
    let inner_ino = fs::metadata(&inner).unwrap().ino();
    let journal = OperationJournal::open(&deploy.fixture.app).unwrap();
    let plan_id = PlanId::try_from_u64(plan.parse().unwrap()).unwrap();
    let recorded = journal.preview_parents(plan_id).unwrap();
    deploy.apply(&plan);
    assert_eq!(read(&inner.join("file.dds")), PAYLOAD);
    assert_eq!(journal.preview_parents(plan_id).unwrap(), recorded);

    deploy.restore();

    assert!(!inner.exists(), "Restore left the recorded deepest parent");
    assert!(!outer.exists(), "Restore did not reclaim its ancestor");
    assert!(deploy.data.is_dir(), "Restore removed the Data root");
    let mut paths: Vec<_> = recorded
        .iter()
        .map(|parent| {
            let NativeIdentity::Linux { ino, .. } = parent.identity.evidence() else {
                panic!("expected a Linux directory identity");
            };
            (parent.path.as_str(), parent.role, *ino)
        })
        .collect();
    paths.sort_by_key(|(path, _, _)| *path);
    assert_eq!(
        paths,
        [
            ("added", RootRole::Data, outer_ino),
            ("added/deep", RootRole::Data, inner_ino)
        ],
        "Preview did not persist the exact directory creation records"
    );
    assert!(journal.preview_parents(plan_id).unwrap().is_empty());
}

#[test]
fn restore_keeps_a_recorded_parent_with_a_remaining_file() {
    let mut deploy = Deployment::new();
    deploy.deploy(&["added/used/file.dds", "added/empty/file.dds"]);
    let remaining = deploy.data.join("added/used/user.txt");
    fs::write(&remaining, b"keep\n").unwrap();

    deploy.restore();

    assert_eq!(read(&remaining), b"keep\n");
    assert!(!deploy.data.join("added/used/file.dds").exists());
    assert!(
        !deploy.data.join("added/empty").exists(),
        "a non-empty parent must not stop cleanup of its empty sibling"
    );
}

#[test]
fn restore_keeps_a_directory_whose_identity_changed() {
    let mut deploy = Deployment::new();
    deploy.deploy(&["added/deep/file.dds"]);
    let replaced = deploy.data.join("added");
    let original = deploy.data.join("moved");
    fs::rename(&replaced, &original).unwrap();
    fs::create_dir(&replaced).unwrap();
    // Keep the deployed file's immediate parent intact so Restore can run.
    fs::rename(original.join("deep"), replaced.join("deep")).unwrap();

    deploy.restore();

    assert!(replaced.is_dir(), "Restore removed a replacement directory");
    assert!(original.is_dir(), "Restore followed the moved original");
    assert_eq!(
        fs::read_dir(&replaced).unwrap().count(),
        0,
        "Restore kept the recorded child with unchanged identity"
    );
}

#[test]
fn restore_never_removes_an_unrecorded_directory() {
    let mut deploy = Deployment::new();
    let preexisting = deploy.data.join("preexisting");
    fs::create_dir(&preexisting).unwrap();
    let unrelated = deploy.import("Other", &["other/file.dds"]);
    deploy.preview();
    deploy.set_enabled(&unrelated, false);
    deploy.deploy(&["preexisting/file.dds", "preexisting/new/file.dds"]);

    deploy.restore();

    assert!(
        preexisting.is_dir(),
        "Restore removed a pre-existing parent"
    );
    assert!(
        deploy.data.join("other").is_dir(),
        "Restore removed a directory from a different plan"
    );
    assert_eq!(
        fs::read_dir(&preexisting).unwrap().count(),
        0,
        "Restore kept the child that Preview actually created"
    );
}

#[test]
fn refused_apply_cleanup_uses_the_recorded_rule() {
    const APP: &str = "MARDUK_D15_REFUSED_APP";
    const PLAN: &str = "MARDUK_D15_REFUSED_PLAN";
    if let Some(app) = std::env::var_os(APP) {
        let mut workspace = Workspace::open(std::path::Path::new(&app)).unwrap();
        let plan = std::env::var(PLAN).unwrap();
        let result = workspace.dispatch(Request::deploy_apply(&plan));
        assert!(
            matches!(&result, Envelope::Error { error } if error.code == Code::StalePlan),
            "{result:?}"
        );
        return;
    }

    let mut deploy = Deployment::new();
    let unrecorded = deploy.data.join("preexisting");
    fs::create_dir(&unrecorded).unwrap();
    let old = deploy.import(
        "Old",
        &[
            "obsolete/deep/file.dds",
            "shared/deep/old.dds",
            "replaced/file.dds",
            "missing/file.dds",
            "nonempty/file.dds",
            "preexisting/file.dds",
        ],
    );
    let stale = deploy.preview();
    let replaced = deploy.data.join("replaced");
    fs::rename(&replaced, deploy.data.join("moved")).unwrap();
    fs::create_dir(&replaced).unwrap();
    fs::remove_dir(deploy.data.join("missing")).unwrap();
    let remaining = deploy.data.join("nonempty/user.txt");
    fs::write(&remaining, b"keep\n").unwrap();
    deploy.set_enabled(&old, false);
    deploy.import("New", &["shared/deep/new.dds"]);
    let live = deploy.preview();

    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "refused_apply_cleanup_uses_the_recorded_rule"])
        .env(APP, &deploy.fixture.app)
        .env(PLAN, &stale)
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "stale Apply failed in child: {}{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
    assert!(replaced.is_dir(), "cleanup removed a replacement directory");
    assert!(unrecorded.is_dir(), "cleanup removed an unrecorded parent");
    assert!(!deploy.data.join("missing").exists());
    assert_eq!(read(&remaining), b"keep\n");
    assert!(
        deploy.data.join("shared/deep").is_dir(),
        "cleanup removed a directory the live plan references"
    );
    assert!(
        !deploy.data.join("obsolete").exists(),
        "stale Apply in a fresh process did not reclaim the recorded parents"
    );
    deploy.apply(&live);
    assert_eq!(read(&deploy.data.join("shared/deep/new.dds")), PAYLOAD);
}
