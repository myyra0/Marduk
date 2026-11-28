//! Y05 checked content-flag and OpenMW groundcover oracle.
//!
//! A flag edit changes one exact reviewed plugin through the recoverable
//! file-edit journal. Groundcover is a profile classification that never
//! rewrites a plugin and never changes the load order.

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use marduk_games::openmw::{GroundcoverSelection, generate_config};
use marduk_workspace::{
    Code, ContentEdit, ContentEditApplied, ContentEditApplyRequest, ContentEditDisposition,
    ContentEditPreview, ContentEditPreviewRequest, ContentEditSkip, ContentEditTarget,
    FileIndexRow, FileIndexView, FileOriginDto, GroundcoverEditRequest, ModFile, Workspace,
};
use serde_json::json;
use support::{Fixture, expect_ok, sha256_hex};
use zip_fixture::{ClassicZip, Record};

/// Serialized operation lanes share process-wide state; one case at a time
/// keeps the default harness from racing into `Busy`.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

fn plugin(flags: u32, trailing: &[u8]) -> Vec<u8> {
    let mut data = b"MAST".to_vec();
    data.extend_from_slice(&11u16.to_le_bytes());
    data.extend_from_slice(b"Skyrim.esm\0");
    let mut bytes = b"TES4".to_vec();
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&flags.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 8]);
    bytes.extend_from_slice(&data);
    bytes.extend_from_slice(trailing);
    bytes
}

fn flags(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[8..12].try_into().unwrap())
}

/// A plugin whose single record carries `form_id` as its local FormID.
fn with_record(flags: u32, form_id: u32) -> Vec<u8> {
    let mut bytes = plugin(flags, b"");
    bytes.extend_from_slice(b"WEAP");
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&form_id.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

struct Content {
    fixture: Fixture,
    installation: String,
    profile: String,
}

impl Content {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let status = expect_ok(fixture.send(
            "setup",
            json!({ "gameDir": fixture.game.to_str().unwrap() }),
        ));
        let installation = status["installation"]["id"].as_str().unwrap().to_owned();
        let profile = status["profile"]["id"].as_str().unwrap().to_owned();
        Self {
            fixture,
            installation,
            profile,
        }
    }

    fn import(&mut self, name: &str, files: &[(&str, &[u8])]) {
        let archive = self.fixture.temp.path().join(format!("{name}.zip"));
        let records: Vec<Record> = files
            .iter()
            .map(|(path, bytes)| Record::file(path.as_bytes(), bytes))
            .collect();
        fs::write(&archive, ClassicZip::new(&records).bytes).unwrap();
        let at = expect_ok(self.fixture.send("status", json!({})))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        let preview = expect_ok(self.fixture.send(
            "import_preview",
            json!({
                "archive": archive.to_str().unwrap(),
                "profileId": self.profile,
                "at": at,
                "target": { "kind": "append", "name": name },
            }),
        ));
        expect_ok(
            self.fixture
                .send("import_apply", json!({ "importId": preview["id"] })),
        );
    }

    fn index(&mut self) -> FileIndexView {
        let profile = self.profile.clone();
        self.index_for(&profile)
    }

    fn index_for(&mut self, profile: &str) -> FileIndexView {
        serde_json::from_value(expect_ok(self.fixture.send(
            "file_index",
            json!({ "installationId": self.installation, "profileId": profile }),
        )))
        .unwrap()
    }

    fn byte_profile(&self) -> u64 {
        self.profile.parse().unwrap()
    }

    fn file(&self, file: &ModFile) -> PathBuf {
        self.fixture
            .app
            .join("mods")
            .join(&file.mod_id)
            .join(&file.source)
    }

    fn bytes(&self, file: &ModFile) -> Vec<u8> {
        fs::read(self.file(file)).unwrap()
    }

    fn target(&self, file: &ModFile) -> ContentEditTarget {
        ContentEditTarget {
            origin: file.clone(),
            expected_sha256: sha256_hex(&self.bytes(file)),
        }
    }
}

fn row<'a>(view: &'a FileIndexView, path: &str) -> &'a FileIndexRow {
    view.loose
        .iter()
        .find(|row| row.target.path.eq_ignore_ascii_case(path))
        .unwrap_or_else(|| panic!("no reviewed row for {path}: {view:?}"))
}

fn winner(row: &FileIndexRow) -> ModFile {
    match &row.winner {
        FileOriginDto::Mod(file) => file.clone(),
        other => panic!("unexpected winner {other:?}"),
    }
}

/// A same-name candidate that did not win the Data path.
fn sibling(row: &FileIndexRow, winner: &ModFile) -> ModFile {
    row.candidates
        .iter()
        .filter_map(|candidate| match candidate {
            FileOriginDto::Mod(file) => Some(file.clone()),
            _ => None,
        })
        .find(|file| file.mod_id != winner.mod_id)
        .unwrap_or_else(|| panic!("no sibling candidate in {row:?}"))
}

fn tree(root: &Path) -> BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, path: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
        let Ok(entries) = fs::read_dir(path) else {
            return;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                walk(base, &path, out);
            } else if metadata.is_file() {
                let key = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(key, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn journal_counts(app: &Path) -> (i64, i64) {
    let db = rusqlite::Connection::open(app.join("catalog.sqlite3")).unwrap();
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
fn content_edits_reject_unsupported_flags_and_show_skipped_items() {
    let _serial = serial();
    let mut library = Content::new();
    let eligible = plugin(0, b"");
    let shared = plugin(0, b"");
    let light = plugin(0x200, b"");
    let other = plugin(0, b"");
    let broken = b"not a TES4 plugin record at all".to_vec();
    // High byte 1 is this plugin's own record because it has one master.
    let high = with_record(0, 0x0100_1000);
    library.import(
        "Lower",
        &[
            ("Eligible.esp", eligible.as_slice()),
            ("Shared.esp", shared.as_slice()),
            ("Light.esl", light.as_slice()),
            ("Other.esp", other.as_slice()),
            ("Broken.esp", broken.as_slice()),
            ("High.esp", high.as_slice()),
        ],
    );
    library.import("Upper", &[("Shared.esp", shared.as_slice())]);

    let before = tree(&library.fixture.app);
    let view = library.index();
    let eligible_file = winner(row(&view, "Eligible.esp"));
    let shared_row = row(&view, "Shared.esp");
    let shared_winner = winner(shared_row);
    let shared_sibling = sibling(shared_row, &shared_winner);
    let light_file = winner(row(&view, "Light.esl"));
    let other_file = winner(row(&view, "Other.esp"));
    let broken_file = winner(row(&view, "Broken.esp"));
    let high_file = winner(row(&view, "High.esp"));

    let edits = vec![
        ContentEdit::SetFlag {
            target: library.target(&eligible_file),
            flag: 0x200,
            enabled: true,
        },
        ContentEdit::SetFlag {
            target: library.target(&shared_sibling),
            flag: 0x200,
            enabled: true,
        },
        ContentEdit::SetFlag {
            target: library.target(&light_file),
            flag: 0x200,
            enabled: true,
        },
        ContentEdit::SetFlag {
            target: library.target(&other_file),
            flag: 0x1,
            enabled: true,
        },
        ContentEdit::SetFlag {
            target: library.target(&broken_file),
            flag: 0x200,
            enabled: true,
        },
        ContentEdit::SetFlag {
            target: library.target(&high_file),
            flag: 0x200,
            enabled: true,
        },
    ];
    let preview = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits,
        })
        .expect("preview");
    assert_eq!(
        tree(&library.fixture.app),
        before,
        "preview must not write anything"
    );
    assert_eq!(
        preview
            .items
            .iter()
            .map(|item| item.plugin.as_str())
            .collect::<Vec<_>>(),
        [
            "Eligible.esp",
            "Shared.esp",
            "Light.esl",
            "Other.esp",
            "Broken.esp",
            "High.esp"
        ],
        "one item per request entry, in request order"
    );
    assert_eq!(
        preview
            .items
            .iter()
            .map(|item| item.disposition.clone())
            .collect::<Vec<_>>(),
        [
            ContentEditDisposition::WouldEdit,
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::ContentOwner
            },
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::AlreadyLight
            },
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::UnsupportedFlag
            },
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::UnreadableHeader
            },
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::EligibilityUnavailable
            },
        ],
        "ineligible candidates are skipped with their reason, never repaired"
    );

    let applied: ContentEditApplied = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id.clone(),
        })
        .expect("apply");
    assert_eq!(applied.items, preview.items);

    let edited = library.bytes(&eligible_file);
    assert_eq!(flags(&edited), 0x200);
    assert_eq!(&edited[..8], &eligible[..8]);
    assert_eq!(&edited[12..], &eligible[12..], "only the flag word changed");
    for (file, original) in [
        (&shared_winner, &shared),
        (&shared_sibling, &shared),
        (&light_file, &light),
        (&other_file, &other),
        (&broken_file, &broken),
        (&high_file, &high),
    ] {
        assert_eq!(
            &library.bytes(file),
            original,
            "{} stayed unchanged",
            file.source
        );
    }

    // A review is bound to the profile it reviewed. Switching profiles before
    // Apply refuses without touching the reviewed file.
    let review = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits: vec![ContentEdit::SetFlag {
                target: library.target(&other_file),
                flag: 0x200,
                enabled: true,
            }],
        })
        .expect("second preview");
    assert_eq!(
        review.items[0].disposition,
        ContentEditDisposition::WouldEdit
    );
    let created = expect_ok(library.fixture.send(
        "create_profile",
        json!({ "installationId": library.installation, "name": "Elsewhere" }),
    ));
    let other_profile = created["profile"]["id"].as_str().unwrap().to_owned();
    expect_ok(library.fixture.send(
        "select_profile",
        json!({ "installationId": library.installation, "profileId": other_profile }),
    ));
    let error = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: review.plan_id,
        })
        .expect_err("a cross-profile apply must refuse");
    assert_eq!(error.code, Code::StalePlan);
    assert_eq!(
        library.bytes(&other_file),
        other,
        "the stale review wrote nothing"
    );

    // Apply rechecks the reviewed header: a changed byte in the reviewed record
    // refuses instead of publishing a replacement built from older bytes.
    expect_ok(library.fixture.send(
        "select_profile",
        json!({ "installationId": library.installation, "profileId": library.profile }),
    ));
    let review = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope,
            edits: vec![ContentEdit::SetFlag {
                target: library.target(&other_file),
                flag: 0x200,
                enabled: true,
            }],
        })
        .expect("header review");
    let mut tampered = other.clone();
    tampered[8] ^= 0x04;
    fs::write(library.file(&other_file), &tampered).unwrap();
    let error = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: review.plan_id,
        })
        .expect_err("a changed reviewed header must refuse");
    assert_eq!(error.code, Code::StalePlan);
    assert_eq!(
        library.bytes(&other_file),
        tampered,
        "the refused review kept the current bytes"
    );
}

/// The cut children replay one serialized review and stop at the journal point
/// named by the parent.
fn cut_child() {
    let Some(app) = std::env::var_os("MARDUK_TEST_CONTENT_EDIT_APP") else {
        return;
    };
    let request: ContentEditPreviewRequest =
        serde_json::from_str(&std::env::var("MARDUK_TEST_CONTENT_EDIT_REQUEST").unwrap()).unwrap();
    let installation_id = request.scope.installation_id.clone();
    let mut workspace = Workspace::open(Path::new(&app)).unwrap();
    let preview = workspace
        .content_edit_preview(request)
        .expect("the child previews the reviewed edit");
    let result = workspace.content_edit_apply(ContentEditApplyRequest {
        installation_id,
        plan_id: preview.plan_id,
    });
    panic!("Apply returned before the cut: {result:?}");
}

fn run_cut(test: &str, app: &Path, point: &str, request: &ContentEditPreviewRequest) -> Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test])
        .env("MARDUK_TEST_FILE_EDIT_CUT_POINT", point)
        .env("MARDUK_TEST_CONTENT_EDIT_APP", app)
        .env(
            "MARDUK_TEST_CONTENT_EDIT_REQUEST",
            serde_json::to_string(request).unwrap(),
        );
    command.output().unwrap()
}

#[test]
fn content_edit_restores_after_interruption() {
    let _serial = serial();
    cut_child();
    let mut library = Content::new();
    let original = plugin(0, b"");
    library.import("Plugin", &[("Eligible.esp", original.as_slice())]);
    let view = library.index();
    let file = winner(row(&view, "Eligible.esp"));
    let request = ContentEditPreviewRequest {
        scope: view.scope,
        edits: vec![ContentEdit::SetFlag {
            target: library.target(&file),
            flag: 0x200,
            enabled: true,
        }],
    };
    let expected = {
        let mut bytes = original.clone();
        bytes[8..12].copy_from_slice(&0x200u32.to_le_bytes());
        bytes
    };

    // A cut before publication leaves the original at its name.
    let cut = run_cut(
        "content_edit_restores_after_interruption",
        &library.fixture.app,
        "before_publish",
        &request,
    );
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    assert_eq!(
        library.bytes(&file),
        original,
        "a pre-publication cut keeps the original bytes"
    );
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(library.bytes(&file), original);
    assert_eq!(journal_counts(&library.fixture.app), (0, 0));

    // A cut after publication but before the batch commits restores the
    // original pre-image when the workspace reopens.
    let cut = run_cut(
        "content_edit_restores_after_interruption",
        &library.fixture.app,
        "before_ack",
        &request,
    );
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    assert_eq!(library.bytes(&file), expected, "the edit was published");
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(
        library.bytes(&file),
        original,
        "recovery restored the original"
    );
    assert_eq!(journal_counts(&library.fixture.app), (0, 0));

    // A completed review commits the exact replacement and survives reopening.
    let preview: ContentEditPreview = library
        .fixture
        .workspace
        .content_edit_preview(request)
        .expect("preview");
    library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        })
        .expect("apply");
    assert_eq!(library.bytes(&file), expected);
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(
        library.bytes(&file),
        expected,
        "the committed edit is durable"
    );
    assert_eq!(journal_counts(&library.fixture.app), (0, 0));
}

#[test]
fn content_edit_leaves_other_mods_and_profiles_unchanged() {
    let _serial = serial();
    let mut library = Content::new();
    let alpha = plugin(0, b"");
    let shared = plugin(0, b"");
    let beta = plugin(0, b"");
    library.import(
        "Alpha",
        &[
            ("Alpha.esp", alpha.as_slice()),
            ("Shared.esp", shared.as_slice()),
        ],
    );
    library.import(
        "Beta",
        &[
            ("Beta.esp", beta.as_slice()),
            ("Shared.esp", shared.as_slice()),
        ],
    );
    let copied = expect_ok(library.fixture.send(
        "copy_profile",
        json!({ "profileId": library.profile, "name": "Copy" }),
    ));
    let copy = copied["profile"]["id"].as_str().unwrap().to_owned();
    // The copy references the same mod folders, so every plugin imported before
    // it is shared. A later import belongs to the reviewed profile alone and is
    // the only candidate this edit may rewrite.
    let solo = plugin(0, b"");
    library.import("Solo", &[("Solo.esp", solo.as_slice())]);

    let view = library.index();
    let alpha_file = winner(row(&view, "Alpha.esp"));
    let shared_row = row(&view, "Shared.esp");
    let shared_winner = winner(shared_row);
    let solo_file = winner(row(&view, "Solo.esp"));
    let copy_before = library.index_for(&copy);
    let mods_before = tree(&library.fixture.app.join("mods"));
    let profiles_before = tree(&library.fixture.app.join("profiles"));

    let preview = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits: vec![
                ContentEdit::SetFlag {
                    target: library.target(&alpha_file),
                    flag: 0x200,
                    enabled: true,
                },
                ContentEdit::SetFlag {
                    target: library.target(&shared_winner),
                    flag: 0x200,
                    enabled: true,
                },
                ContentEdit::SetFlag {
                    target: library.target(&solo_file),
                    flag: 0x200,
                    enabled: true,
                },
            ],
        })
        .expect("preview");
    assert_eq!(
        preview
            .items
            .iter()
            .map(|item| item.disposition.clone())
            .collect::<Vec<_>>(),
        [
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::Shared
            },
            ContentEditDisposition::Skipped {
                reason: ContentEditSkip::Shared
            },
            ContentEditDisposition::WouldEdit,
        ],
        "a mod folder another profile still reads is skipped; a single-profile candidate is edited"
    );
    let applied = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        })
        .expect("apply");
    assert_eq!(applied.items, preview.items);

    let mods_after = tree(&library.fixture.app.join("mods"));
    let changed: Vec<&String> = mods_before
        .keys()
        .filter(|key| mods_after.get(*key) != mods_before.get(*key))
        .collect();
    let expected = format!("{}/Solo.esp", solo_file.mod_id);
    assert_eq!(
        changed,
        [&expected],
        "only the single-profile plugin changed; shared and sibling mods are untouched"
    );
    assert_eq!(
        library.bytes(&alpha_file),
        alpha,
        "a shared plugin was not rewritten"
    );
    assert_eq!(library.bytes(&shared_winner), shared);
    assert_eq!(
        tree(&library.fixture.app.join("profiles")),
        profiles_before,
        "no profile document was rewritten"
    );
    let copy_after = library.index_for(&copy);
    assert_eq!(
        copy_after
            .loose
            .iter()
            .map(|row| (row.target.path.clone(), row.winner.clone()))
            .collect::<Vec<_>>(),
        copy_before
            .loose
            .iter()
            .map(|row| (row.target.path.clone(), row.winner.clone()))
            .collect::<Vec<_>>(),
        "the other profile still resolves the same reviewed inventory"
    );
}

#[test]
fn content_edit_clears_a_flag_through_preview_and_apply() {
    let _serial = serial();
    let mut library = Content::new();
    let original = plugin(0x200, b"");
    library.import("Light", &[("Light.esp", original.as_slice())]);
    let view = library.index();
    let file = winner(row(&view, "Light.esp"));
    let preview = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits: vec![ContentEdit::SetFlag {
                target: library.target(&file),
                flag: 0x200,
                enabled: false,
            }],
        })
        .expect("preview");
    assert_eq!(
        preview.items[0].disposition,
        ContentEditDisposition::WouldEdit,
        "clearing the light bit is a supported edit"
    );
    assert_eq!(library.bytes(&file), original, "preview wrote nothing");

    library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        })
        .expect("apply");
    let edited = library.bytes(&file);
    assert_eq!(flags(&edited), 0, "only the light bit was cleared");
    assert_eq!(&edited[..8], &original[..8]);
    assert_eq!(&edited[12..], &original[12..]);
}

#[test]
fn content_edit_preview_refuses_a_foreign_origin() {
    let _serial = serial();
    let mut library = Content::new();
    let original = plugin(0, b"");
    library.import("Alpha", &[("Alpha.esp", original.as_slice())]);
    let copied = expect_ok(library.fixture.send(
        "copy_profile",
        json!({ "profileId": library.profile, "name": "Copy" }),
    ));
    let copy = copied["profile"]["id"].as_str().unwrap().to_owned();

    let view = library.index();
    let file = winner(row(&view, "Alpha.esp"));
    let copy_file = winner(row(&library.index_for(&copy), "Alpha.esp"));
    assert_eq!(copy_file.mod_id, file.mod_id);
    assert_ne!(
        copy_file.member_id, file.member_id,
        "another profile owns a different member for the same mod"
    );

    let before = tree(&library.fixture.app);
    let preview = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits: vec![ContentEdit::SetFlag {
                target: library.target(&copy_file),
                flag: 0x200,
                enabled: true,
            }],
        })
        .expect("preview");
    assert_eq!(
        preview.items[0].disposition,
        ContentEditDisposition::Skipped {
            reason: ContentEditSkip::ContentOwner
        },
        "a foreign profile's origin never owns the reviewed Data path"
    );
    let applied = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        })
        .expect("apply");
    assert_eq!(applied.items, preview.items);
    assert_eq!(library.bytes(&file), original);
    assert_eq!(
        tree(&library.fixture.app),
        before,
        "a refused origin wrote nothing"
    );
}

#[test]
fn content_edit_apply_rechecks_a_newly_shared_origin() {
    let _serial = serial();
    let mut library = Content::new();
    let original = plugin(0, b"");
    library.import("Alpha", &[("Alpha.esp", original.as_slice())]);
    let view = library.index();
    let file = winner(row(&view, "Alpha.esp"));
    let preview = library
        .fixture
        .workspace
        .content_edit_preview(ContentEditPreviewRequest {
            scope: view.scope.clone(),
            edits: vec![ContentEdit::SetFlag {
                target: library.target(&file),
                flag: 0x200,
                enabled: true,
            }],
        })
        .expect("preview");
    assert_eq!(
        preview.items[0].disposition,
        ContentEditDisposition::WouldEdit
    );

    // A profile created after the review references the same mod folder. Apply
    // rechecks under the library lock and must not rewrite shared bytes.
    expect_ok(library.fixture.send(
        "copy_profile",
        json!({ "profileId": library.profile, "name": "Copy" }),
    ));
    let applied = library
        .fixture
        .workspace
        .content_edit_apply(ContentEditApplyRequest {
            installation_id: library.installation.clone(),
            plan_id: preview.plan_id,
        })
        .expect("apply");
    assert_eq!(
        applied.items[0].disposition,
        ContentEditDisposition::Skipped {
            reason: ContentEditSkip::Shared
        }
    );
    assert_eq!(
        library.bytes(&file),
        original,
        "Apply published nothing for a newly shared origin"
    );
}

#[test]
fn openmw_groundcover_is_separate_from_content_and_survives_profile_switch() {
    let _serial = serial();
    let mut library = Content::new();
    let grass = plugin(0x200, b"");
    let trees = plugin(0, b"");
    library.import(
        "Grass",
        &[
            ("Grass.esp", grass.as_slice()),
            ("Trees.omwaddon", trees.as_slice()),
        ],
    );
    let loadorder = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join("loadorder.txt");
    fs::write(&loadorder, b"*Grass.esp\n*Trees.omwaddon\n").unwrap();
    let loadorder_before = fs::read(&loadorder).unwrap();
    let mods_before = tree(&library.fixture.app.join("mods"));
    let profile = library.byte_profile();
    let installation = library.installation.clone();

    let inherited = library
        .fixture
        .workspace
        .groundcover_view(profile)
        .expect("view");
    assert_eq!(inherited.at, None, "no profile document yet");
    assert!(
        inherited.plugins.is_empty(),
        "inherited is not explicit empty"
    );

    let explicit = |names: &[&str], classified: bool, at: Option<String>| GroundcoverEditRequest {
        profile_id: profile.to_string(),
        at,
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        classified,
    };
    let classified = library
        .fixture
        .workspace
        .groundcover_edit(explicit(
            &["Grass.esp", "Trees.omwaddon"],
            true,
            inherited.at,
        ))
        .expect("classify");
    assert!(classified.at.is_some(), "the profile document is explicit");
    assert_eq!(classified.plugins, ["Grass.esp", "Trees.omwaddon"]);

    // Persistence is per profile and survives a reopen.
    library.fixture.workspace = library.fixture.reopen();
    assert_eq!(
        library
            .fixture
            .workspace
            .groundcover_view(profile)
            .expect("view after reopen"),
        classified
    );

    let created = expect_ok(library.fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Other" }),
    ));
    let other: u64 = created["profile"]["id"].as_str().unwrap().parse().unwrap();
    expect_ok(library.fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": other.to_string() }),
    ));
    let other_view = library
        .fixture
        .workspace
        .groundcover_view(other)
        .expect("other view");
    assert_eq!(other_view.at, None, "another profile is inherited");
    assert!(other_view.plugins.is_empty());

    let other_explicit = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: other.to_string(),
            at: other_view.at,
            names: vec!["Grass.esp".to_owned()],
            classified: true,
        })
        .expect("classify in the other profile");
    let other_empty = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: other.to_string(),
            at: other_explicit.at,
            names: vec!["Grass.esp".to_owned()],
            classified: false,
        })
        .expect("remove in the other profile");
    assert!(
        other_empty.at.is_some(),
        "an explicit empty selection is not inherited"
    );
    assert!(other_empty.plugins.is_empty());

    expect_ok(library.fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile.to_string() }),
    ));
    let restored = library
        .fixture
        .workspace
        .groundcover_view(profile)
        .expect("restored view");
    assert_eq!(
        restored, classified,
        "the first profile keeps its selection across the switch"
    );

    // A profile switch invalidates a review of the profile that is no longer
    // selected, even when its token still matches.
    let error = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: other.to_string(),
            at: other_empty.at.clone(),
            names: vec!["Other.esp".to_owned()],
            classified: true,
        })
        .expect_err("a non-selected profile is stale");
    assert_eq!(error.code, Code::StalePlan);
    assert_eq!(
        library
            .fixture
            .workspace
            .groundcover_view(other)
            .expect("the non-selected profile is unchanged"),
        other_empty,
        "the stale review wrote nothing"
    );

    // The generated config keeps groundcover entries out of ordinary content.
    let enabled: Vec<String> = ["Morrowind.esm", "Grass.esp", "Trees.omwaddon", "Other.esp"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let config = generate_config(
        &enabled,
        &GroundcoverSelection::Explicit(restored.plugins.clone()),
    );
    assert_eq!(config.content, ["Morrowind.esm", "Other.esp"]);
    assert_eq!(config.groundcover, ["Grass.esp", "Trees.omwaddon"]);
    assert_eq!(
        config.bytes,
        b"content=Morrowind.esm\ncontent=Other.esp\ngroundcover=Grass.esp\ngroundcover=Trees.omwaddon\n"
            .to_vec()
    );
    let empty = generate_config(
        &enabled,
        &GroundcoverSelection::Explicit(other_empty.plugins.clone()),
    );
    assert!(empty.groundcover.is_empty());
    assert_eq!(empty.content, enabled);
    let inherited_config = generate_config(
        &enabled,
        &GroundcoverSelection::Inherited(vec!["Moss.esp".to_owned()]),
    );
    assert_eq!(inherited_config.groundcover, ["Moss.esp"]);
    assert_eq!(inherited_config.content, enabled);

    // Ineligible names and a stale token leave the prior classification alone.
    let error = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: profile.to_string(),
            at: restored.at.clone(),
            names: vec!["Scripts.omwscripts".to_owned()],
            classified: true,
        })
        .expect_err("an ineligible name is refused");
    assert_eq!(error.code, Code::UnsupportedTarget);
    assert_eq!(
        library
            .fixture
            .workspace
            .groundcover_view(profile)
            .expect("unchanged view"),
        restored
    );

    let error = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: profile.to_string(),
            at: None,
            names: vec!["Other.esp".to_owned()],
            classified: true,
        })
        .expect_err("a stale token is refused");
    assert_eq!(error.code, Code::StalePlan);
    assert_eq!(
        library
            .fixture
            .workspace
            .groundcover_view(profile)
            .expect("prior selection survives"),
        restored
    );

    // No plugin file and no load-order entry changed: classification is not
    // activation and not a TES4 edit.
    assert_eq!(tree(&library.fixture.app.join("mods")), mods_before);
    assert_eq!(fs::read(&loadorder).unwrap(), loadorder_before);
}

#[test]
fn groundcover_corrupt_document_is_invalid() {
    let _serial = serial();
    let mut library = Content::new();
    let profile = library.byte_profile();
    let document = library
        .fixture
        .app
        .join("profiles")
        .join(&library.profile)
        .join("groundcover.txt");
    let corrupt = b"Scripts.omwscripts\n".to_vec();
    fs::write(&document, &corrupt).unwrap();
    let before = tree(&library.fixture.app);

    let error = library
        .fixture
        .workspace
        .groundcover_view(profile)
        .expect_err("a malformed document is not a selection");
    assert_eq!(error.code, Code::InvalidProfileFile);

    let error = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: library.profile.clone(),
            at: None,
            names: vec!["Grass.esp".to_owned()],
            classified: true,
        })
        .expect_err("a malformed document refuses the edit");
    assert_eq!(error.code, Code::InvalidProfileFile);

    assert_eq!(
        fs::read(&document).unwrap(),
        corrupt,
        "the malformed document was not rewritten or truncated"
    );
    assert_eq!(tree(&library.fixture.app), before, "nothing was written");
}

#[test]
fn groundcover_edit_refuses_a_locked_profile() {
    let _serial = serial();
    let mut library = Content::new();
    let profile = library.byte_profile();
    let at = expect_ok(
        library
            .fixture
            .send("profile_view", json!({ "profileId": library.profile })),
    )["profile"]["at"]
        .as_str()
        .unwrap()
        .to_owned();
    expect_ok(library.fixture.send(
        "edit_profile",
        json!({
            "profileId": library.profile,
            "at": at,
            "patch": { "locked": true },
        }),
    ));
    let before = tree(&library.fixture.app);

    let error = library
        .fixture
        .workspace
        .groundcover_edit(GroundcoverEditRequest {
            profile_id: profile.to_string(),
            at: None,
            names: vec!["Grass.esp".to_owned()],
            classified: true,
        })
        .expect_err("a locked profile refuses the document write");
    assert_eq!(error.code, Code::ProfileLocked);
    assert_eq!(
        tree(&library.fixture.app),
        before,
        "the locked profile was not rewritten"
    );
}
