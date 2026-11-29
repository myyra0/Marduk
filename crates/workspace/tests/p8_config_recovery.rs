//! Process-cut and drift oracle for the Linux protected config publication route.
#![cfg(target_os = "linux")]

mod support;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

use marduk_platform::effects::{directory_identity, observe_external_file};
use marduk_storage::operation_journal::{
    ConfigDocumentEvidence, ConfigWriteRecord, ConfigWriteState, OperationJournal,
};
use marduk_workspace::{
    Code, ConfigApplied, ConfigBindRequest, ConfigError, ConfigProjectPreview,
    ConfigProjectRequest, ConfigWritePoint, Workspace,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use support::{Fixture, expect_ok};

const BASELINE: &[u8] = b"# user settings  \r\ncontent=User.esp\r\n";
const FIRST: &str = "First.bsa";
const SECOND: &str = "Second.bsa";
const CUT_EXIT: i32 = 42;
const CONFLICT: ConfigError = ConfigError::Refused(Code::RecoveryConflict);

struct Project {
    fixture: Fixture,
    installation: u64,
    profile: u64,
    data: PathBuf,
    destination: PathBuf,
}

impl Project {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let game = fixture.temp.path().join("Morrowind");
        let data = game.join("Data Files");
        fs::create_dir_all(&data).unwrap();
        fs::write(game.join("Morrowind.exe"), b"morrowind marker").unwrap();
        let setup = expect_ok(fixture.send(
            "setup",
            json!({ "gameKey": "morrowind_openmw", "gameDir": game }),
        ));
        let id = |kind: &str| setup[kind]["id"].as_str().unwrap().parse::<u64>().unwrap();
        let parent = fixture.temp.path().join("cfg");
        fs::create_dir(&parent).unwrap();
        let destination = parent.join("openmw.cfg");
        fs::write(&destination, BASELINE).unwrap();
        fs::set_permissions(&destination, fs::Permissions::from_mode(0o640)).unwrap();
        let review = fixture
            .workspace
            .config_bind_preview(ConfigBindRequest {
                installation_id: id("installation"),
                destination: destination.clone(),
            })
            .unwrap();
        fixture.workspace.config_bind_apply(review).unwrap();
        Self {
            fixture,
            installation: id("installation"),
            profile: id("profile"),
            data,
            destination,
        }
    }

    fn request(&self, archive: &str) -> ConfigProjectRequest {
        request(self.installation, self.profile, archive)
    }

    fn preview(&mut self, archive: &str) -> ConfigProjectPreview {
        let request = self.request(archive);
        self.fixture
            .workspace
            .config_project_preview(request)
            .unwrap()
    }

    fn apply(&mut self, archive: &str) -> Result<ConfigApplied, ConfigError> {
        let preview = self.preview(archive);
        self.fixture.workspace.config_project_apply(preview)
    }

    fn restore(&mut self) -> Result<(), ConfigError> {
        self.fixture.workspace.config_restore(self.installation)
    }

    fn reopen(&mut self) {
        self.fixture.workspace = self.fixture.reopen();
    }

    fn parent(&self) -> &Path {
        self.destination.parent().unwrap()
    }

    fn records(&self) -> Vec<ConfigWriteRecord> {
        let mut journal = OperationJournal::open(&self.fixture.app).unwrap();
        journal.config_writes(self.installation).unwrap()
    }

    fn output(&self, archive: &str) -> Vec<u8> {
        format!(
            concat!(
                "# user settings  \n\n",
                "data=\"{}\"\n",
                "content=Morrowind.esm\ncontent=Tribunal.esm\ncontent=Bloodmoon.esm\n",
                "fallback-archive=Morrowind.bsa\nfallback-archive=Tribunal.bsa\n",
                "fallback-archive=Bloodmoon.bsa\nfallback-archive={}\n"
            ),
            self.data.to_str().unwrap().replace('&', "&&"),
            archive
        )
        .into_bytes()
    }

    #[track_caller]
    fn cut(&self, test: &str, point: &str, archive: &str) {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env("MARDUK_P8_CUT", point)
            .env("MARDUK_P8_APP", &self.fixture.app)
            .env("MARDUK_P8_INSTALLATION", self.installation.to_string())
            .env("MARDUK_P8_PROFILE", self.profile.to_string())
            .env("MARDUK_P8_ARCHIVE", archive)
            .output()
            .unwrap();
        assert_eq!(
            child.status.code(),
            Some(CUT_EXIT),
            "{point} cut not reached: {}{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }

    #[track_caller]
    fn only_record(&self, state: ConfigWriteState) -> ConfigWriteRecord {
        let rows = self.records();
        assert_eq!(rows.len(), 1, "expected one durable write record: {rows:?}");
        let row = rows.into_iter().next().unwrap();
        assert_eq!(row.state, state);
        assert_eq!(row.installation_id, self.installation);
        assert_eq!(row.destination, self.destination);
        assert_eq!(
            row.parent_identity,
            directory_identity(self.parent()).unwrap()
        );
        row
    }
}

fn request(installation_id: u64, profile_id: u64, archive: &str) -> ConfigProjectRequest {
    ConfigProjectRequest {
        installation_id,
        profile_id,
        fallback_archives: Some(vec![archive.to_owned()]),
    }
}

fn cut_child() {
    let Ok(cut) = std::env::var("MARDUK_P8_CUT") else {
        return;
    };
    let point = match cut.as_str() {
        "before_publish" => ConfigWritePoint::BeforePublish,
        "before_ack" => ConfigWritePoint::BeforeAck,
        other => panic!("unknown config cut: {other}"),
    };
    let app = PathBuf::from(std::env::var_os("MARDUK_P8_APP").unwrap());
    let number = |var| std::env::var(var).unwrap().parse().unwrap();
    let mut workspace = Workspace::open(&app).unwrap();
    let preview = workspace
        .config_project_preview(request(
            number("MARDUK_P8_INSTALLATION"),
            number("MARDUK_P8_PROFILE"),
            &std::env::var("MARDUK_P8_ARCHIVE").unwrap(),
        ))
        .unwrap();
    workspace
        .proof()
        .set_config_write_hook(point, || process::exit(CUT_EXIT));
    let result = workspace.config_project_apply(preview);
    panic!("apply returned before the {cut} cut: {result:?}");
}

fn evidence(path: &Path, expected: &[u8]) -> ConfigDocumentEvidence {
    ConfigDocumentEvidence {
        identity: observe_external_file(path).unwrap().identity,
        len: expected.len() as u64,
        sha256: Sha256::digest(expected).into(),
    }
}

#[track_caller]
fn assert_bytes(path: &Path, expected: &[u8]) {
    assert_eq!(fs::read(path).unwrap(), expected, "{}", path.display());
}

#[test]
fn cut_before_ack_confirms_only_the_owned_publication_on_reopen() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let output = project.output(FIRST);
    project.cut(
        "cut_before_ack_confirms_only_the_owned_publication_on_reopen",
        "before_ack",
        FIRST,
    );
    let pending = project.only_record(ConfigWriteState::Pending);
    assert_eq!(pending.original, Some(original));
    assert_eq!(pending.output, evidence(&project.destination, &output));
    let retained = pending.retained_path.as_deref().unwrap();
    assert_eq!(retained.parent(), Some(project.parent()));
    assert_bytes(retained, BASELINE);
    assert_eq!(evidence(retained, BASELINE), original);
    assert_bytes(&project.destination, &output);

    project.reopen();
    let confirmed = project.only_record(ConfigWriteState::Confirmed);
    assert_eq!(confirmed.id, pending.id);
    assert_bytes(&project.destination, &output);
    project.reopen();
    assert_eq!(project.only_record(ConfigWriteState::Confirmed), confirmed);
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
}

#[test]
fn cut_before_publication_marks_the_unchanged_original_not_applied() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let output = project.output(FIRST);
    project.cut(
        "cut_before_publication_marks_the_unchanged_original_not_applied",
        "before_publish",
        FIRST,
    );
    let pending = project.only_record(ConfigWriteState::Pending);
    assert_eq!(pending.original, Some(original));
    assert_eq!(pending.output.len, output.len() as u64);
    assert_eq!(
        pending.output.sha256,
        <[u8; 32]>::from(Sha256::digest(&output))
    );
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);

    project.reopen();
    assert_eq!(
        project.only_record(ConfigWriteState::NotApplied).id,
        pending.id
    );
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(
        project.restore(),
        Err(ConfigError::Refused(Code::NoActiveDeployment))
    );
    let applied = project.apply(FIRST);
    assert!(
        applied.is_ok(),
        "a settled abort still gates apply: {applied:?}"
    );
}

#[test]
fn a_failed_ack_returns_uncertain_with_the_actual_preimage() {
    let mut project = Project::new();
    project
        .fixture
        .workspace
        .proof()
        .set_config_write_hook(ConfigWritePoint::BeforeAck, || {
            Err(io::Error::other("ACK cut"))
        });
    let result = project.apply(FIRST);
    assert!(
        matches!(&result, Err(ConfigError::Uncertain { .. })),
        "failed ACK did not report uncertain publication: {result:?}"
    );
    let Err(ConfigError::Uncertain { retained_path }) = result else {
        unreachable!()
    };
    assert_eq!(
        project.only_record(ConfigWriteState::Pending).retained_path,
        Some(retained_path.clone())
    );
    assert_bytes(&retained_path, BASELINE);
    assert_bytes(&project.destination, &project.output(FIRST));
    project.reopen();
    project.only_record(ConfigWriteState::Confirmed);
}

#[test]
fn restore_after_confirmed_redeploy_recovers_the_exact_first_baseline() {
    let mut project = Project::new();
    let first = project.apply(FIRST).unwrap();
    assert_bytes(&first.retained_path, BASELINE);
    project.apply(SECOND).unwrap();
    assert_bytes(&project.destination, &project.output(SECOND));

    // A different live selection must not redirect Restore.
    let other = project.fixture.game.clone();
    expect_ok(project.fixture.send("setup", json!({ "gameDir": other })));
    project.reopen();
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(
        fs::metadata(&project.destination)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o640
    );
    project.reopen();
    assert_eq!(
        project.restore(),
        Err(ConfigError::Refused(Code::NoActiveDeployment))
    );
    assert_bytes(&project.destination, BASELINE);
}

#[test]
fn restore_accepts_the_recorded_original_already_live() {
    let mut project = Project::new();
    let applied = project.apply(FIRST).unwrap();
    let saved_output = project.parent().join("saved-output");
    fs::rename(&project.destination, &saved_output).unwrap();
    fs::rename(&applied.retained_path, &project.destination).unwrap();
    project.reopen();

    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    assert_bytes(&saved_output, &project.output(FIRST));
}

#[test]
fn restore_refuses_drift_without_consuming_the_record_or_preimage() {
    for identical_replacement in [false, true] {
        let mut project = Project::new();
        let applied = project.apply(FIRST).unwrap();
        let records = project.records();
        let mut live = project.output(FIRST);
        if identical_replacement {
            let replacement = project.parent().join("saved-by-engine");
            fs::write(&replacement, &live).unwrap();
            fs::rename(replacement, &project.destination).unwrap();
        } else {
            live[2] = b'U';
            fs::write(&project.destination, &live).unwrap();
        }
        let external = evidence(&project.destination, &live);
        project.reopen();

        assert_eq!(
            project.restore(),
            Err(CONFLICT),
            "replacement={identical_replacement}"
        );
        assert_bytes(&project.destination, &live);
        assert_eq!(evidence(&project.destination, &live), external);
        assert_bytes(&applied.retained_path, BASELINE);
        assert_eq!(project.records(), records);
    }
}

#[test]
fn restore_refuses_a_changed_preimage_without_touching_the_live_output() {
    let mut project = Project::new();
    let applied = project.apply(FIRST).unwrap();
    let records = project.records();
    let mut damaged = BASELINE.to_vec();
    damaged[2] = b'U';
    fs::write(&applied.retained_path, &damaged).unwrap();
    project.reopen();

    assert_eq!(project.restore(), Err(CONFLICT));
    assert_bytes(&project.destination, &project.output(FIRST));
    assert_bytes(&applied.retained_path, &damaged);
    assert_eq!(project.records(), records);
}

#[test]
fn a_record_write_refusal_leaves_the_destination_and_siblings_untouched() {
    let mut project = Project::new();
    let preview = project.preview(FIRST);
    let db = rusqlite::Connection::open(project.fixture.app.join("catalog.sqlite3")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let result = project.fixture.workspace.config_project_apply(preview);
    db.execute_batch("ROLLBACK").unwrap();

    assert_eq!(result, Err(ConfigError::Refused(Code::Io)));
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(fs::read_dir(project.parent()).unwrap().count(), 1);
    assert!(project.records().is_empty());
}

#[test]
fn reopen_reports_unowned_matching_bytes_and_gates_further_config_writes() {
    cut_child();
    let mut project = Project::new();
    let output = project.output(FIRST);
    project.cut(
        "reopen_reports_unowned_matching_bytes_and_gates_further_config_writes",
        "before_ack",
        FIRST,
    );
    let pending = project.only_record(ConfigWriteState::Pending);
    let retained = pending.retained_path.as_ref().unwrap();
    let replacement = project.parent().join("saved-by-engine");
    fs::write(&replacement, &output).unwrap();
    fs::rename(replacement, &project.destination).unwrap();
    let external = evidence(&project.destination, &output);
    assert_ne!(
        pending.output, external,
        "fixture must replace the published inode"
    );

    for _ in 0..2 {
        project.reopen();
        let request = project.request(SECOND);
        let result = project
            .fixture
            .workspace
            .config_project_preview(request)
            .and_then(|preview| project.fixture.workspace.config_project_apply(preview));
        assert_eq!(result, Err(CONFLICT));
        assert_eq!(project.restore(), Err(CONFLICT));
        assert_bytes(&project.destination, &output);
        assert_eq!(evidence(&project.destination, &output), external);
        assert_bytes(retained, BASELINE);
        assert_eq!(project.only_record(ConfigWriteState::Pending), pending);
    }
}

#[test]
fn reopen_does_not_confirm_published_bytes_under_a_different_parent() {
    cut_child();
    let mut project = Project::new();
    project.cut(
        "reopen_does_not_confirm_published_bytes_under_a_different_parent",
        "before_ack",
        FIRST,
    );
    let pending = project.only_record(ConfigWriteState::Pending);
    let parent = project.parent();
    let moved = parent.with_extension("moved");
    fs::rename(parent, &moved).unwrap();
    fs::create_dir(parent).unwrap();
    for leaf in [
        project.destination.file_name().unwrap(),
        pending.retained_path.as_ref().unwrap().file_name().unwrap(),
    ] {
        fs::rename(moved.join(leaf), parent.join(leaf)).unwrap();
    }
    let output = project.output(FIRST);
    assert_eq!(evidence(&project.destination, &output), pending.output);

    project.reopen();
    assert_eq!(project.restore(), Err(CONFLICT));
    assert_bytes(&project.destination, &output);
    assert_bytes(pending.retained_path.as_deref().unwrap(), BASELINE);
    assert_eq!(project.records(), [pending]);
}

#[test]
fn aborted_redeploy_keeps_the_committed_baseline_and_prior_output() {
    cut_child();
    let mut project = Project::new();
    let first = project.apply(FIRST).unwrap();
    let confirmed = project.only_record(ConfigWriteState::Confirmed);
    let output = project.output(FIRST);
    project.cut(
        "aborted_redeploy_keeps_the_committed_baseline_and_prior_output",
        "before_publish",
        SECOND,
    );
    let rows = project.records();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], confirmed);
    assert_eq!(rows[1].state, ConfigWriteState::Pending);
    assert_eq!(
        rows[1].original,
        Some(evidence(&project.destination, &output))
    );
    assert_bytes(&first.retained_path, BASELINE);
    assert_bytes(&project.destination, &output);

    project.reopen();
    let rows = project.records();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0], confirmed);
    assert_eq!(rows[1].state, ConfigWriteState::NotApplied);
    assert_bytes(&first.retained_path, BASELINE);
    assert_bytes(&project.destination, &output);
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
}
