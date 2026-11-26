mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{fs, path::Path, process::Command};

use marduk_storage::library::FILE_RULES_FILE;
use marduk_workspace::{
    FileBlacklistKind, FileBlacklistMatch, FileIndexRequest, FileIndexView, FileMutation,
    FileMutationApplyRequest, FileMutationPreview, FileMutationPreviewRequest, FileOriginDto,
    ModFile, Request, Snapshot, Workspace,
};
use serde_json::json;
use support::{Fixture, expect_ok, read, sha256_hex};
use zip_fixture::{ClassicZip, Record};

const A_PATH: &str = "textures/Winner.dds";
const B_PATH: &str = "textures/winner.dds";

struct Library {
    fixture: Fixture,
    installation: String,
    profile: String,
    a: ModFile,
    b: ModFile,
}

impl Library {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
            fixture.game.to_str().unwrap(),
            None,
        )));
        let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
        let profile = setup["profile"]["id"].as_str().unwrap().to_owned();
        let a = Self::import(&mut fixture, &profile, "A", A_PATH, b"a\n");
        let b = Self::import(&mut fixture, &profile, "B", B_PATH, b"b\n");
        let view = expect_ok(fixture.workspace.dispatch(Request::profile_view(&profile)));
        expect_ok(fixture.workspace.dispatch(Request::edit_modlist(
            &profile,
            view["modlistAt"].as_str().unwrap(),
            json!({ "kind": "set_enabled", "memberIds": [a.member_id, b.member_id], "enabled": true }),
        )));
        Self {
            fixture,
            installation,
            profile,
            a,
            b,
        }
    }

    fn import(
        fixture: &mut Fixture,
        profile: &str,
        name: &str,
        path: &str,
        bytes: &[u8],
    ) -> ModFile {
        let archive = fixture.temp.path().join(format!("{name}.zip"));
        fs::write(
            &archive,
            ClassicZip::new(&[Record::file(path.as_bytes(), bytes)]).bytes,
        )
        .unwrap();
        let at = expect_ok(fixture.workspace.dispatch(Request::status()))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        let preview = expect_ok(fixture.workspace.dispatch(Request::import_preview(
            None,
            archive.to_str(),
            profile,
            &at,
            json!({ "kind": "append", "name": name }),
        )));
        let snapshot: Snapshot = serde_json::from_value(expect_ok(
            fixture
                .workspace
                .dispatch(Request::import_apply(preview["id"].as_str().unwrap())),
        ))
        .unwrap();
        let row = snapshot.members.last().unwrap();
        ModFile {
            member_id: row.id.clone(),
            mod_id: row.mod_id.clone(),
            source: path.to_owned(),
        }
    }

    fn origin(&self, file: &ModFile) -> std::path::PathBuf {
        self.fixture
            .app
            .join("mods")
            .join(&file.mod_id)
            .join(&file.source)
    }

    fn index(&mut self) -> FileIndexView {
        serde_json::from_value(expect_ok(self.fixture.workspace.dispatch(
            Request::file_index(&FileIndexRequest {
                installation_id: self.installation.clone(),
                profile_id: self.profile.clone(),
            }),
        )))
        .unwrap()
    }

    fn preview(&mut self, changes: Vec<FileMutation>) -> FileMutationPreview {
        let scope = self.index().scope;
        serde_json::from_value(expect_ok(self.fixture.workspace.dispatch(
            Request::file_mutation_preview(&FileMutationPreviewRequest { scope, changes }),
        )))
        .unwrap()
    }

    fn apply(&mut self, changes: Vec<FileMutation>) {
        let preview = self.preview(changes);
        expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::file_mutation_apply(&FileMutationApplyRequest {
                    installation_id: self.installation.clone(),
                    plan_id: preview.plan_id,
                })),
        );
    }
}

fn replace(origin: &ModFile, bytes: &[u8], replacement: &[u8]) -> FileMutation {
    FileMutation::Replace {
        origin: origin.clone(),
        expected_sha256: sha256_hex(bytes),
        replacement: replacement.to_vec(),
    }
}

/// Serialized operation lanes share process-wide state; one file case at a time
/// keeps the default harness from racing into `Busy`.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[test]
fn mid_batch_cut_keeps_old_bytes_and_rolls_back_prefix() {
    let _serial = serial();
    if let Some(app) = std::env::var_os("MARDUK_TEST_FILE_EDIT_CUT") {
        let mut workspace = Workspace::open(Path::new(&app)).unwrap();
        let args: FileMutationPreviewRequest =
            serde_json::from_str(&std::env::var("MARDUK_TEST_FILE_EDIT_REQUEST").unwrap()).unwrap();
        let preview: FileMutationPreview = serde_json::from_value(expect_ok(
            workspace.dispatch(Request::file_mutation_preview(&args)),
        ))
        .unwrap();
        let result = workspace.dispatch_streaming(
            Request::file_mutation_apply(&FileMutationApplyRequest {
                installation_id: args.scope.installation_id,
                plan_id: preview.plan_id,
            }),
            |event| {
                if event.completed == Some(1) {
                    assert_eq!(event.phase, "applying");
                    assert_eq!(event.total, Some(2));
                    std::process::exit(42);
                }
            },
        );
        panic!("Apply returned before the cut: {result:?}");
    }
    let mut library = Library::new();
    let a = library.origin(&library.a);
    let b = library.origin(&library.b);
    let args = FileMutationPreviewRequest {
        scope: library.index().scope,
        changes: vec![
            replace(&library.a, b"a\n", b"new a\n"),
            replace(&library.b, b"b\n", b"new b\n"),
        ],
    };
    let cut = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "mid_batch_cut_keeps_old_bytes_and_rolls_back_prefix",
        ])
        .env("MARDUK_TEST_FILE_EDIT_CUT", &library.fixture.app)
        .env(
            "MARDUK_TEST_FILE_EDIT_REQUEST",
            serde_json::to_string(&args).unwrap(),
        )
        .output()
        .unwrap();
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    assert_eq!(read(&a), b"new a\n", "the applied prefix was published");
    assert_eq!(read(&b), b"b\n", "the unapplied file kept its old bytes");
    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    let prefix: i64 = db
        .query_row(
            "SELECT count(*) FROM file_edit_steps WHERE status = 'applied'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(prefix, 1);

    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"a\n", "reopen rolled the applied prefix back");
    assert_eq!(read(&b), b"b\n");
    assert_eq!(library.index().loose.len(), 1);
    let pending: i64 = db
        .query_row("SELECT count(*) FROM file_edit_steps", [], |row| row.get(0))
        .unwrap();
    assert_eq!(pending, 0);
}

#[test]
fn rules_survive_reopen_and_distinguish_exclusion_and_warning_from_deployment() {
    let _serial = serial();
    let mut library = Library::new();
    let target = library.index().loose.remove(0).target;
    library.apply(vec![
        FileMutation::SetOverride {
            target: target.clone(),
            origin: Some(library.a.clone()),
        },
        FileMutation::SetBlacklist {
            target: target.clone(),
            rule: FileBlacklistKind::ConflictWarning,
            matches: FileBlacklistMatch::File,
            enabled: true,
        },
    ]);
    library.fixture.workspace = library.fixture.reopen();
    let row = library.index().loose.remove(0);
    assert_eq!(row.winner, FileOriginDto::Mod(library.a.clone()));
    assert_eq!(row.candidates.len(), 2);
    assert!(row.warning_suppressed);

    library.apply(vec![
        FileMutation::SetOverride {
            target: row.target,
            origin: None,
        },
        FileMutation::SetExclusion {
            origin: library.b.clone(),
            excluded: true,
        },
    ]);
    let row = library.index().loose.remove(0);
    assert_eq!(row.candidates, [FileOriginDto::Mod(library.a.clone())]);
    library.apply(vec![FileMutation::SetBlacklist {
        target,
        rule: FileBlacklistKind::Deployment,
        matches: FileBlacklistMatch::File,
        enabled: true,
    }]);
    assert!(library.index().loose.is_empty());
    assert_eq!(read(&library.origin(&library.a)), b"a\n");
    assert_eq!(read(&library.origin(&library.b)), b"b\n");
}

/// The cut processes apply the serialized request from their parent and expect
/// the product to stop at the named journal point.
fn cut_child() {
    let Some(point) = std::env::var_os("MARDUK_TEST_FILE_EDIT_CUT_POINT") else {
        return;
    };
    let app = std::env::var_os("MARDUK_TEST_FILE_EDIT_APP").unwrap();
    let args: FileMutationPreviewRequest =
        serde_json::from_str(&std::env::var("MARDUK_TEST_FILE_EDIT_REQUEST").unwrap()).unwrap();
    let installation_id = args.scope.installation_id.clone();
    let mut workspace = Workspace::open(Path::new(&app)).unwrap();
    let preview: FileMutationPreview = serde_json::from_value(expect_ok(
        workspace.dispatch(Request::file_mutation_preview(&args)),
    ))
    .unwrap();
    let result = workspace.dispatch(Request::file_mutation_apply(&FileMutationApplyRequest {
        installation_id,
        plan_id: preview.plan_id,
    }));
    panic!("Apply returned before the {point:?} cut: {result:?}");
}

fn run_cut(
    test: &str,
    app: &Path,
    point: &str,
    request: &FileMutationPreviewRequest,
) -> std::process::Output {
    Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("MARDUK_TEST_FILE_EDIT_CUT_POINT", point)
        .env("MARDUK_TEST_FILE_EDIT_APP", app)
        .env(
            "MARDUK_TEST_FILE_EDIT_REQUEST",
            serde_json::to_string(request).unwrap(),
        )
        .output()
        .unwrap()
}

fn journal_counts(db: &rusqlite::Connection) -> (i64, i64) {
    let batches = db
        .query_row("SELECT count(*) FROM file_edit_batches", [], |row| {
            row.get(0)
        })
        .unwrap();
    let steps = db
        .query_row("SELECT count(*) FROM file_edit_steps", [], |row| row.get(0))
        .unwrap();
    (batches, steps)
}

#[test]
fn cleanup_failure_after_commit_reports_committed() {
    let _serial = serial();
    let mut library = Library::new();
    let a = library.origin(&library.a);
    let parent = a.parent().unwrap().to_path_buf();
    let preview = library.preview(vec![replace(&library.a, b"a\n", b"new a\n")]);
    let mut obstruction = None;
    let envelope = library.fixture.workspace.dispatch_streaming(
        Request::file_mutation_apply(&FileMutationApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        }),
        |event| {
            if event.completed == Some(1) {
                let id: u64 = event.operation_id.parse().unwrap();
                // The committed edit's pre-image spelling differs by platform.
                let retained = parent.join(if cfg!(windows) {
                    format!(".marduk-edit-{id}-0")
                } else {
                    format!(".marduk-edit-{id}-0.stage")
                });
                let keep = parent.join("cut-retained");
                fs::rename(&retained, &keep).unwrap();
                fs::create_dir(&retained).unwrap();
                obstruction = Some((keep, retained));
            }
        },
    );
    // The file edit committed; only pruning its retained artifacts failed.
    let _: marduk_workspace::FileMutationApplied =
        serde_json::from_value(expect_ok(envelope)).unwrap();
    let (keep, retained) = obstruction.expect("the cleanup cut ran");
    assert_eq!(
        read(&keep),
        b"a\n",
        "the retained pre-image stays recoverable"
    );
    assert_eq!(read(&a), b"new a\n");
    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    let committed: i64 = db
        .query_row(
            "SELECT count(*) FROM file_edit_batches WHERE committed = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(committed, 1, "the committed batch is still recorded");

    fs::remove_dir(&retained).unwrap();
    fs::rename(&keep, &retained).unwrap();
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"new a\n", "the durable edit survives reopening");
    assert_eq!(journal_counts(&db), (0, 0), "the retry pruned the batch");

    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"new a\n");
    assert_eq!(journal_counts(&db), (0, 0));
}

/// A refresh failure after the batch commits cannot turn a durable edit into a
/// reported failure; the retained pre-image stays hidden until reopen prunes it.
#[cfg(unix)]
#[test]
fn committed_edit_survives_post_commit_refresh_failure() {
    use std::os::unix::fs::PermissionsExt;

    let _serial = serial();
    let mut library = Library::new();
    let a = library.origin(&library.a);
    let parent = a.parent().unwrap().to_path_buf();
    let rules = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);
    let preview = library.preview(vec![replace(&library.a, b"a\n", b"new a\n")]);
    let mut artifact = None;
    let envelope = library.fixture.workspace.dispatch_streaming(
        Request::file_mutation_apply(&FileMutationApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        }),
        |event| {
            if event.completed == Some(1) {
                artifact =
                    Some(parent.join(format!(".marduk-edit-{}-0.stage", event.operation_id)));
                let mut permissions = fs::metadata(&parent).unwrap().permissions();
                permissions.set_mode(0o555);
                fs::set_permissions(&parent, permissions).unwrap();
                fs::write(&rules, b"not json").unwrap();
            }
        },
    );
    let mut permissions = fs::metadata(&parent).unwrap().permissions();
    permissions.set_mode(0o755);
    fs::set_permissions(&parent, permissions).unwrap();

    // The stored rules are now unreadable, so the refresh that follows the
    // committed batch fails; the Apply result must still be the committed one.
    let failed = library
        .fixture
        .workspace
        .dispatch(Request::file_index(&FileIndexRequest {
            installation_id: library.installation.clone(),
            profile_id: library.profile.clone(),
        }));
    assert!(
        matches!(&failed, marduk_workspace::Envelope::Error { .. }),
        "the injected refresh failure was not observed: {failed:?}"
    );
    let _: marduk_workspace::FileMutationApplied =
        serde_json::from_value(expect_ok(envelope)).unwrap();

    let artifact = artifact.expect("the refresh cut ran");
    assert_eq!(read(&a), b"new a\n", "the committed bytes are durable");
    assert_eq!(read(&artifact), b"a\n", "the pre-image waits to be pruned");
    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    let committed: i64 = db
        .query_row(
            "SELECT count(*) FROM file_edit_batches WHERE committed = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(committed, 1, "the committed batch is still recorded");

    fs::remove_file(&rules).unwrap();
    let view = library.index();
    assert_eq!(view.loose.len(), 1, "pending artifact listed as a mod file");
    assert!(
        view.loose
            .iter()
            .all(|row| !row.target.path.contains(".marduk-edit-")),
        "pending artifact listed as a mod file: {view:?}"
    );

    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"new a\n", "the durable edit survives reopening");
    assert!(!artifact.exists(), "the next open pruned the pre-image");
    assert_eq!(journal_counts(&db), (0, 0));
    assert_eq!(library.index().loose.len(), 1);
}

#[test]
fn pre_ack_cut_rolls_back_a_newly_created_rules_document() {
    let _serial = serial();
    cut_child();
    let mut library = Library::new();
    let target = library.index().loose.remove(0).target;
    let request = FileMutationPreviewRequest {
        scope: library.index().scope,
        changes: vec![FileMutation::SetOverride {
            target: target.clone(),
            origin: Some(library.a.clone()),
        }],
    };
    let cut = run_cut(
        "pre_ack_cut_rolls_back_a_newly_created_rules_document",
        &library.fixture.app,
        "before_ack",
        &request,
    );
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    let rules = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join(FILE_RULES_FILE);
    assert!(
        rules.exists(),
        "the rules document was published before the cut"
    );
    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    let committed: i64 = db
        .query_row(
            "SELECT count(*) FROM file_edit_batches WHERE committed = 1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(committed, 0, "the cut precedes the commit");
    let status: String = db
        .query_row("SELECT status FROM file_edit_steps", [], |row| row.get(0))
        .unwrap();
    assert_eq!(status, "attempting", "publication was not acknowledged");

    library.fixture.workspace = library.fixture.reopen();
    assert!(
        !rules.exists(),
        "recovery rolled back the newly created rules document"
    );
    assert_eq!(read(&library.origin(&library.a)), b"a\n");
    assert_eq!(read(&library.origin(&library.b)), b"b\n");
    assert_eq!(
        library.index().loose[0].winner,
        FileOriginDto::Mod(library.b.clone())
    );
    assert_eq!(journal_counts(&db), (0, 0));

    library.fixture.workspace = library.fixture.reopen();
    assert!(!rules.exists());
    assert_eq!(
        library.index().loose[0].winner,
        FileOriginDto::Mod(library.b)
    );
    assert_eq!(journal_counts(&db), (0, 0));
}

#[test]
fn after_commit_cut_keeps_durable_edits_until_pruned() {
    let _serial = serial();
    cut_child();
    let mut library = Library::new();
    let a = library.origin(&library.a);
    let request = FileMutationPreviewRequest {
        scope: library.index().scope,
        changes: vec![replace(&library.a, b"a\n", b"new a\n")],
    };
    let cut = run_cut(
        "after_commit_cut_keeps_durable_edits_until_pruned",
        &library.fixture.app,
        "after_commit",
        &request,
    );
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    assert_eq!(read(&a), b"new a\n");

    let db = rusqlite::Connection::open(library.fixture.app.join("catalog.sqlite3")).unwrap();
    let (id, committed): (i64, i64) = db
        .query_row("SELECT id, committed FROM file_edit_batches", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .unwrap();
    assert_eq!(committed, 1, "the cut follows the committed marker");
    let status: String = db
        .query_row("SELECT status FROM file_edit_steps", [], |row| row.get(0))
        .unwrap();
    assert_eq!(status, "applied");
    let retained = a.parent().unwrap().join(if cfg!(windows) {
        format!(".marduk-edit-{id}-0")
    } else {
        format!(".marduk-edit-{id}-0.stage")
    });
    assert_eq!(
        read(&retained),
        b"a\n",
        "the committed edit's pre-image waits to be pruned"
    );

    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(
        read(&a),
        b"new a\n",
        "the committed edit survived the first reopen"
    );
    assert!(!retained.exists(), "the retry pruned the pre-image");
    assert_eq!(journal_counts(&db), (0, 0));

    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(read(&a), b"new a\n");
    assert_eq!(journal_counts(&db), (0, 0));
}
