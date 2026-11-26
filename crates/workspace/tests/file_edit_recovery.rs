mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::{fs, path::Path, process::Command};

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

    fn apply(&mut self, changes: Vec<FileMutation>) {
        let scope = self.index().scope;
        let preview = expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::file_mutation_preview(
                    &FileMutationPreviewRequest { scope, changes },
                )),
        );
        expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::file_mutation_apply(&FileMutationApplyRequest {
                    installation_id: self.installation.clone(),
                    plan_id: preview["planId"].as_str().unwrap().to_owned(),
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

#[test]
fn mid_batch_cut_keeps_old_bytes_and_rolls_back_prefix() {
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
