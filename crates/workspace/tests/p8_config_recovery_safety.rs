//! Process-cut, rebind and blocking-leaf oracles for P8 config recovery.
#![cfg(target_os = "linux")]

mod support;

use std::ffi::CString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{self, Command};
use std::sync::atomic::{AtomicBool, Ordering};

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
        let installation = id("installation");
        let review = fixture
            .workspace
            .config_bind_preview(ConfigBindRequest {
                installation_id: installation,
                destination: destination.clone(),
            })
            .unwrap();
        fixture.workspace.config_bind_apply(review).unwrap();
        Self {
            fixture,
            installation,
            profile: id("profile"),
            data,
            destination,
        }
    }

    fn request(&self, archive: &str) -> ConfigProjectRequest {
        ConfigProjectRequest {
            installation_id: self.installation,
            profile_id: self.profile,
            fallback_archives: Some(vec![archive.to_owned()]),
        }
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

    fn bind(&mut self, destination: &Path) -> Result<PathBuf, ConfigError> {
        let preview = self
            .fixture
            .workspace
            .config_bind_preview(ConfigBindRequest {
                installation_id: self.installation,
                destination: destination.to_owned(),
            })?;
        self.fixture.workspace.config_bind_apply(preview)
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

fn cut_child() {
    let Ok(cut) = std::env::var("MARDUK_P8_CUT") else {
        return;
    };
    let app = PathBuf::from(std::env::var_os("MARDUK_P8_APP").unwrap());
    let number = |var| std::env::var(var).unwrap().parse().unwrap();
    let mut workspace = Workspace::open(&app).unwrap();
    if cut == "after_restore_exchange" {
        workspace
            .proof()
            .set_config_write_hook(ConfigWritePoint::AfterRestoreExchange, || {
                process::exit(CUT_EXIT)
            });
        let result = workspace.config_restore(number("MARDUK_P8_INSTALLATION"));
        panic!("restore returned before the {cut} cut: {result:?}");
    }
    let point = match cut.as_str() {
        "before_publish" => ConfigWritePoint::BeforePublish,
        "after_exchange" => ConfigWritePoint::AfterExchange,
        "before_ack" => ConfigWritePoint::BeforeAck,
        other => panic!("unknown config cut: {other}"),
    };
    let preview = workspace
        .config_project_preview(ConfigProjectRequest {
            installation_id: number("MARDUK_P8_INSTALLATION"),
            profile_id: number("MARDUK_P8_PROFILE"),
            fallback_archives: Some(vec![std::env::var("MARDUK_P8_ARCHIVE").unwrap()]),
        })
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

static ACK_FAILURE: AtomicBool = AtomicBool::new(false);

fn ack_failure() -> io::Result<()> {
    if ACK_FAILURE.load(Ordering::Relaxed) {
        Err(io::Error::other("ACK cut"))
    } else {
        Ok(())
    }
}

#[test]
fn cut_immediately_after_exchange_keeps_a_recorded_preimage_for_restore() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let output = project.output(FIRST);
    project.cut(
        "cut_immediately_after_exchange_keeps_a_recorded_preimage_for_restore",
        "after_exchange",
        FIRST,
    );
    let pending = project.only_record(ConfigWriteState::Pending);
    let retained = pending.retained_path.as_deref().unwrap();
    assert_eq!(retained.parent(), Some(project.parent()));
    assert_bytes(retained, BASELINE);
    assert_eq!(evidence(retained, BASELINE), original);
    assert_eq!(pending.original, Some(original));
    assert_eq!(pending.output, evidence(&project.destination, &output));
    assert_eq!(pending.retained, Some(original));

    project.reopen();
    let confirmed = project.only_record(ConfigWriteState::Confirmed);
    assert_eq!(confirmed.id, pending.id);
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
}

#[test]
fn restore_reports_a_post_exchange_ack_failure_as_uncertain_and_retries() {
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let output = project.output(FIRST);
    project.apply(FIRST).unwrap();

    ACK_FAILURE.store(true, Ordering::Relaxed);
    project
        .fixture
        .workspace
        .proof()
        .set_config_write_hook(ConfigWritePoint::BeforeAck, ack_failure);
    let result = project.restore();
    let Err(ConfigError::Uncertain { retained_path }) = result else {
        panic!("a post-exchange ACK failure must be uncertain: {result:?}");
    };
    assert_bytes(&retained_path, &output);
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    project.only_record(ConfigWriteState::Confirmed);

    ACK_FAILURE.store(false, Ordering::Relaxed);
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    project.reopen();
    assert_eq!(
        project.restore(),
        Err(ConfigError::Refused(Code::NoActiveDeployment))
    );
}

#[test]
fn restore_retries_after_a_crash_before_ack() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let output = project.output(FIRST);
    let applied = project.apply(FIRST).unwrap();
    project.cut(
        "restore_retries_after_a_crash_before_ack",
        "after_restore_exchange",
        FIRST,
    );

    // The exchange already put the exact original object back; the displaced
    // output is still preserved at the recorded retained sibling.
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    assert_bytes(&applied.retained_path, &output);
    project.only_record(ConfigWriteState::Confirmed);

    project.reopen();
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    project.reopen();
    assert_eq!(
        project.restore(),
        Err(ConfigError::Refused(Code::NoActiveDeployment))
    );
}

#[test]
fn projection_after_a_crash_before_ack_settles_the_baseline_first() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let applied = project.apply(FIRST).unwrap();
    project.cut(
        "projection_after_a_crash_before_ack_settles_the_baseline_first",
        "after_restore_exchange",
        FIRST,
    );

    // The restore's exchange put the exact original object back and left the
    // displaced output at the baseline sibling, but the ACK never landed.
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    assert_bytes(&applied.retained_path, &project.output(FIRST));
    project.only_record(ConfigWriteState::Confirmed);

    // A new projection settles that Restore before recording its own intent.
    // Without that, it moves the still-live original to a new sibling and the
    // first baseline's sibling no longer holds it.
    let redeployed = project.apply(SECOND);
    assert!(
        redeployed.is_ok(),
        "projection after a cut before ACK: {redeployed:?}"
    );
    let redeployed = redeployed.unwrap();
    assert_bytes(&project.destination, &project.output(SECOND));
    assert_bytes(&redeployed.retained_path, BASELINE);
    assert_eq!(evidence(&redeployed.retained_path, BASELINE), original);

    // The settled projection is the new baseline, and Restore still recovers
    // the exact original object.
    project.reopen();
    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    project.reopen();
    assert_eq!(
        project.restore(),
        Err(ConfigError::Refused(Code::NoActiveDeployment))
    );
}

#[test]
fn projections_refuse_an_unproven_displaced_output_without_moving_the_original() {
    for missing in [true, false] {
        cut_child();
        let mut project = Project::new();
        let original = evidence(&project.destination, BASELINE);
        let applied = project.apply(FIRST).unwrap();
        // A review taken while the baseline is still provable; apply must
        // refuse on the recovery gate before it judges this stale.
        let reviewed = project.preview(SECOND);
        project.cut(
            "projections_refuse_an_unproven_displaced_output_without_moving_the_original",
            "after_restore_exchange",
            FIRST,
        );

        // The cut left the recorded original live and the displaced output at
        // the baseline sibling; remove or alter that proof.
        let displaced = applied.retained_path.clone();
        assert_bytes(&project.destination, BASELINE);
        assert_bytes(&displaced, &project.output(FIRST));
        let damaged: &[u8] = b"altered displaced output";
        if missing {
            fs::remove_file(&displaced).unwrap();
        } else {
            fs::write(&displaced, damaged).unwrap();
        }

        let preview = project
            .fixture
            .workspace
            .config_project_preview(project.request(SECOND));
        assert_eq!(preview.unwrap_err(), CONFLICT, "missing={missing}");
        let applied_again = project.fixture.workspace.config_project_apply(reviewed);
        assert_eq!(applied_again, Err(CONFLICT), "missing={missing}");

        // Neither entry point moved the original or recorded a new intent.
        assert_eq!(evidence(&project.destination, BASELINE), original);
        if missing {
            assert!(!displaced.exists());
        } else {
            assert_bytes(&displaced, damaged);
        }
        let records = project.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].state, ConfigWriteState::Confirmed);
        assert_eq!(
            records[0].retained_path.as_deref(),
            Some(displaced.as_path())
        );
    }
}

#[test]
fn a_projection_whose_restore_ack_fails_publishes_nothing() {
    cut_child();
    let mut project = Project::new();
    let original = evidence(&project.destination, BASELINE);
    let applied = project.apply(FIRST).unwrap();
    project.cut(
        "a_projection_whose_restore_ack_fails_publishes_nothing",
        "after_restore_exchange",
        FIRST,
    );

    // Hold the journal's write lock so the settlement ACK cannot commit.
    let db = rusqlite::Connection::open(project.fixture.app.join("catalog.sqlite3")).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    let request = project.request(SECOND);
    let result = project.fixture.workspace.config_project_preview(request);
    db.execute_batch("ROLLBACK").unwrap();

    let Err(ConfigError::Uncertain { retained_path }) = result else {
        panic!("a failed settlement ACK must be uncertain: {result:?}");
    };
    assert_eq!(retained_path, applied.retained_path);
    assert_bytes(&project.destination, BASELINE);
    assert_eq!(evidence(&project.destination, BASELINE), original);
    assert_bytes(&applied.retained_path, &project.output(FIRST));
}

#[test]
fn rebinding_a_different_parent_waits_for_restore() {
    let mut project = Project::new();
    project.apply(FIRST).unwrap();

    // Repeating the reviewed location is not a relocation.
    let same = project.destination.clone();
    assert_eq!(project.bind(&same), Ok(same));

    let other_parent = project.fixture.temp.path().join("cfg-b");
    fs::create_dir(&other_parent).unwrap();
    let other = other_parent.join("openmw.cfg");
    fs::write(&other, BASELINE).unwrap();
    assert_eq!(project.bind(&other), Err(CONFLICT));
    assert_bytes(&project.destination, &project.output(FIRST));
    assert_bytes(&other, BASELINE);

    assert_eq!(project.restore(), Ok(()));
    assert_bytes(&project.destination, BASELINE);

    assert_eq!(project.bind(&other), Ok(other.clone()));
    let applied = project.apply(FIRST).unwrap();
    assert_eq!(applied.retained_path.parent(), Some(other_parent.as_path()));
    assert_bytes(&other, &project.output(FIRST));
    assert_bytes(&applied.retained_path, BASELINE);
    assert_bytes(&project.destination, BASELINE);
}

#[test]
fn fifo_destination_reports_a_recovery_conflict_instead_of_blocking() {
    let mut project = Project::new();
    project.apply(FIRST).unwrap();
    fs::remove_file(&project.destination).unwrap();
    let spelling = CString::new(project.destination.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(spelling.as_ptr(), 0o600) }, 0);

    project.reopen();
    assert_eq!(project.restore(), Err(CONFLICT));
    assert!(
        fs::symlink_metadata(&project.destination)
            .unwrap()
            .file_type()
            .is_fifo()
    );
}
