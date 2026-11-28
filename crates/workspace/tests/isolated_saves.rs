//! Checked local save Copy/Move/Remove and its recovery witnesses.
//!
//! Every case drives the shared workspace service (never a filesystem helper),
//! uses inert save fixtures and asserts real bytes. A Move publishes and
//! verifies its target before any source cleanup; the source-removal witnesses
//! use the journal cut seam and the proof failure seam.

#![cfg(any(target_os = "linux", windows))]

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use marduk_workspace::{
    Envelope, Request, SaveAvailabilityDto, SaveChange, SaveChangeApplied, SaveChangeApplyRequest,
    SaveChangeKind, SaveChangePreview, SaveChangePreviewRequest, SaveCleanupReason,
    SaveCleanupStatus, SaveEntriesRequest, SaveEntriesView, SaveEntryRef, SaveLocationKindDto,
    SaveLocationsView, SaveScope, SaveStore, Workspace,
};
use rusqlite::Connection;
use serde_json::Value;
use support::{Fixture, canonical_id, expect_code, expect_error, expect_ok, read};

struct Saves {
    fixture: Fixture,
    installation: String,
    profile: String,
    native_documents: PathBuf,
    prefix_documents: PathBuf,
    native_saves: PathBuf,
    prefix_saves: PathBuf,
    profile_saves: PathBuf,
}

fn path_text(path: &Path) -> String {
    path.to_str()
        .expect("the fixture uses a UTF-8 path")
        .to_owned()
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn names(path: &Path) -> Vec<String> {
    let mut names = fs::read_dir(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

/// Durable rows a restart leaves behind. No client route lists a pending save
/// cleanup in this packet, so the restart witnesses read the journal directly.
fn save_step_rows(app: &Path) -> Vec<(String, String)> {
    let db = Connection::open(app.join("catalog.sqlite3")).unwrap();
    let mut query = db
        .prepare("SELECT status, removed_slot FROM save_change_steps ORDER BY ordinal")
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap()
}

/// Whether the durable row still records the target it confirmed before the
/// restart. The pending reason itself is in-memory only.
fn has_confirmed_target(app: &Path) -> bool {
    let db = Connection::open(app.join("catalog.sqlite3")).unwrap();
    db.query_row(
        "SELECT published_sha256 IS NOT NULL FROM save_change_steps",
        [],
        |row| row.get(0),
    )
    .unwrap()
}

/// Record the journal state a crash inside a remove's rename/delete pair leaves.
/// No cut point lands between those two steps, so the witness completes the
/// rename by hand and writes the status the product settles before it.
fn mark_source_removing(app: &Path) {
    let db = Connection::open(app.join("catalog.sqlite3")).unwrap();
    let changed = db
        .execute(
            "UPDATE save_change_steps SET status = 'source_removing'",
            [],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

impl Saves {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
            fixture.game.to_str().unwrap(),
            None,
        )));
        let installation = setup["installation"]["id"]
            .as_str()
            .expect("setup selects an installation")
            .to_owned();
        let profile = setup["profile"]["id"]
            .as_str()
            .expect("setup selects the default profile")
            .to_owned();
        let native_documents = fixture.temp.path().join("Documents");
        let prefix_documents = fixture.temp.path().join("prefix-documents");
        let native_saves = native_documents.join("My Games/Skyrim Special Edition/Saves");
        let prefix_saves = prefix_documents.join("My Games/Skyrim Special Edition/Saves");
        fs::create_dir_all(&native_saves).unwrap();
        fs::create_dir_all(&prefix_saves).unwrap();
        let profile_saves = fixture.app.join("profiles").join(&profile).join("Saves");
        Self {
            fixture,
            installation,
            profile,
            native_documents,
            prefix_documents,
            native_saves,
            prefix_saves,
            profile_saves,
        }
    }

    fn scope(&self) -> SaveScope {
        SaveScope {
            installation_id: self.installation.clone(),
            profile_id: self.profile.clone(),
            store: SaveStore::Steam,
            native_documents: Some(path_text(&self.native_documents)),
            prefix_documents: Some(path_text(&self.prefix_documents)),
            manual: None,
        }
    }

    fn locations(&mut self) -> SaveLocationsView {
        serde_json::from_value(expect_ok(
            self.fixture
                .workspace
                .dispatch(Request::save_locations(&self.scope())),
        ))
        .unwrap()
    }

    fn locations_for(&mut self, scope: &SaveScope) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::save_locations(scope))
    }

    fn location_id(&mut self, kind: SaveLocationKindDto) -> String {
        self.locations()
            .locations
            .into_iter()
            .find(|location| location.kind == kind)
            .unwrap_or_else(|| panic!("missing {kind:?} location"))
            .id
    }

    fn entries(&mut self, location: &str) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::save_entries(&SaveEntriesRequest {
                scope: self.scope(),
                location: location.to_owned(),
            }))
    }

    fn entries_ok(&mut self, location: &str) -> SaveEntriesView {
        serde_json::from_value(expect_ok(self.entries(location))).unwrap()
    }

    fn entry(&mut self, location: &str, relative: &str) -> SaveEntryRef {
        let view = self.entries_ok(location);
        let entry = view
            .entries
            .iter()
            .find(|entry| entry.relative == relative)
            .unwrap_or_else(|| panic!("{relative:?} is not listed in {location:?}"));
        SaveEntryRef {
            location: location.to_owned(),
            relative: entry.relative.clone(),
            revision: entry.revision.clone(),
        }
    }

    fn native_entry(&mut self, relative: &str) -> SaveEntryRef {
        let location = self.location_id(SaveLocationKindDto::Native);
        self.entry(&location, relative)
    }

    fn preview(&mut self, changes: Vec<SaveChange>) -> Envelope<Value> {
        self.preview_in(&self.scope().clone(), changes)
    }

    fn preview_in(&mut self, scope: &SaveScope, changes: Vec<SaveChange>) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::save_change_preview(&SaveChangePreviewRequest {
                scope: scope.clone(),
                changes,
            }))
    }

    fn preview_ok(&mut self, changes: Vec<SaveChange>) -> SaveChangePreview {
        serde_json::from_value(expect_ok(self.preview(changes))).unwrap()
    }

    fn apply(&mut self, plan_id: &str) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::save_change_apply(&SaveChangeApplyRequest {
                installation_id: self.installation.clone(),
                plan_id: plan_id.to_owned(),
            }))
    }

    fn apply_ok(&mut self, plan_id: &str) -> SaveChangeApplied {
        serde_json::from_value(expect_ok(self.apply(plan_id))).unwrap()
    }
}

/// The cut child reopens the recorded catalog, reproduces the parent's preview
/// and stops the product at the named journal point.
fn cut_child() {
    let Some(_point) = std::env::var_os("MARDUK_TEST_SAVE_CUT_POINT") else {
        return;
    };
    let app = std::env::var_os("MARDUK_TEST_SAVE_CUT_APP").unwrap();
    let args: SaveChangePreviewRequest =
        serde_json::from_str(&std::env::var("MARDUK_TEST_SAVE_CUT_REQUEST").unwrap()).unwrap();
    let mut workspace = Workspace::open(Path::new(&app)).unwrap();
    let preview: SaveChangePreview = serde_json::from_value(expect_ok(
        workspace.dispatch(Request::save_change_preview(&args)),
    ))
    .unwrap();
    let result = workspace.dispatch(Request::save_change_apply(&SaveChangeApplyRequest {
        installation_id: args.scope.installation_id.clone(),
        plan_id: preview.plan_id,
    }));
    panic!("Apply returned before the save cut: {result:?}");
}

/// Run one named witness in a child that stops the product at `point`.
fn cut_at(saves: &Saves, test: &str, point: &str, request: &SaveChangePreviewRequest) {
    let cut = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("MARDUK_TEST_SAVE_CUT_POINT", point)
        .env("MARDUK_TEST_SAVE_CUT_APP", &saves.fixture.app)
        .env(
            "MARDUK_TEST_SAVE_CUT_REQUEST",
            serde_json::to_string(request).unwrap(),
        )
        .output()
        .unwrap();
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
}

/// Discovery at the workspace layer preserves the D01.1 distinction: a live
/// native root lists, a missing profile root stays visible and is not created.
#[test]
fn workspace_save_locations_preserve_missing_profile_and_live_native() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"save one");

    let locations = saves.locations();
    let native = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Native)
        .expect("the native root is discovered");
    assert_eq!(native.availability, SaveAvailabilityDto::Available);
    assert_eq!(Path::new(&native.path), saves.native_saves);

    let profile = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Profile)
        .expect("the profile root is discovered");
    assert_eq!(profile.availability, SaveAvailabilityDto::Missing);
    assert!(
        !saves.profile_saves.exists(),
        "a read must not create the missing profile root"
    );

    let error = expect_error(saves.entries(&profile.id));
    expect_code(&error, "TargetUnavailable");
    assert!(
        !saves.profile_saves.exists(),
        "listing a missing root must not create it"
    );

    let entries = saves.entries_ok(&native.id);
    assert_eq!(
        entries
            .entries
            .iter()
            .map(|entry| entry.relative.as_str())
            .collect::<Vec<_>>(),
        vec!["Save1.ess"]
    );
}

/// A desktop client sends only installation, profile and store. Platform
/// discovery must supply the Documents roots itself, so a bare scope still
/// lists the derived root for the game's reviewed relative save path: prefix
/// Documents on the Steam/Proton route, native Documents on the Windows host
/// route, never both and never a guess from the user profile.
#[test]
fn bare_scope_derives_native_and_prefix_roots() {
    let mut saves = Saves::new();
    let installation = canonical_id(&saves.installation);
    let steamapps = saves.fixture.temp.path().join("steamapps");
    let proton_documents = steamapps
        .join("compatdata/489830/pfx/drive_c/users/steamuser")
        .join("Documents");
    let native_documents = saves.fixture.temp.path().join("native-documents");
    let proton_saves = proton_documents.join("My Games/Skyrim Special Edition/Saves");
    let native_saves = native_documents.join("My Games/Skyrim Special Edition/Saves");
    fs::create_dir_all(&proton_saves).unwrap();
    fs::create_dir_all(&native_saves).unwrap();

    let bare = SaveScope {
        installation_id: saves.installation.clone(),
        profile_id: saves.profile.clone(),
        store: SaveStore::Steam,
        native_documents: None,
        prefix_documents: None,
        manual: None,
    };

    // Steam/Proton: discovery offers the prefix Documents under the app's
    // compatibility prefix and no native root.
    saves.fixture.workspace.proof().set_save_document_roots(
        installation,
        None,
        Some(proton_documents.clone()),
    );
    let locations: SaveLocationsView =
        serde_json::from_value(expect_ok(saves.locations_for(&bare))).unwrap();
    let prefix = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Prefix)
        .expect("the prefix root is derived for a bare Steam/Proton scope");
    assert_eq!(prefix.availability, SaveAvailabilityDto::Available);
    assert_eq!(Path::new(&prefix.path), proton_saves);
    assert!(
        locations
            .locations
            .iter()
            .all(|location| location.kind != SaveLocationKindDto::Native),
        "a Windows-target game on the Proton route has no native Documents root"
    );
    let profile = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Profile)
        .expect("the profile root is still listed");
    assert_eq!(profile.availability, SaveAvailabilityDto::Missing);

    // Windows host: discovery offers native Documents and no prefix root.
    saves.fixture.workspace.proof().set_save_document_roots(
        installation,
        Some(native_documents.clone()),
        None,
    );
    let locations: SaveLocationsView =
        serde_json::from_value(expect_ok(saves.locations_for(&bare))).unwrap();
    let native = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Native)
        .expect("the native root is derived for a bare non-Proton scope");
    assert_eq!(native.availability, SaveAvailabilityDto::Available);
    assert_eq!(Path::new(&native.path), native_saves);
    assert!(
        locations
            .locations
            .iter()
            .all(|location| location.kind != SaveLocationKindDto::Prefix),
        "a native Windows route has no prefix Documents root"
    );
    let profile = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Profile)
        .expect("the profile root is still listed");
    assert_eq!(profile.availability, SaveAvailabilityDto::Missing);
    assert!(
        !saves.profile_saves.exists(),
        "deriving roots must not create the missing profile root"
    );
}

/// Only the selected children are affected. Unreviewed siblings and unrelated
/// extensions keep their bytes, and a replayed plan performs nothing.
#[test]
fn save_batch_does_not_apply_to_unreviewed_children() {
    let mut saves = Saves::new();
    for (name, bytes) in [
        ("Save1.ess", b"save one".as_slice()),
        ("Save2.ess", b"save two".as_slice()),
        ("Save3.ess", b"save three".as_slice()),
        ("notes.txt", b"not a save".as_slice()),
    ] {
        write(&saves.native_saves.join(name), bytes);
    }
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let one = saves.native_entry("Save1.ess");
    let three = saves.native_entry("Save3.ess");
    let preview = saves.preview_ok(vec![
        SaveChange {
            kind: SaveChangeKind::Copy,
            source: one,
            destination: Some(destination.clone()),
        },
        SaveChange {
            kind: SaveChangeKind::Copy,
            source: three,
            destination: Some(destination.clone()),
        },
    ]);

    let applied = saves.apply_ok(&preview.plan_id);
    assert!(
        applied
            .entries
            .iter()
            .all(|entry| entry.status == SaveCleanupStatus::Applied)
    );
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess", "Save3.ess"]);
    assert_eq!(
        names(&saves.native_saves),
        ["Save1.ess", "Save2.ess", "Save3.ess", "notes.txt"],
        "the source location is unchanged by a copy"
    );
    assert_eq!(read(&saves.native_saves.join("Save2.ess")), b"save two");
    assert_eq!(read(&saves.native_saves.join("notes.txt")), b"not a save");

    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "StalePlan");
    assert_eq!(
        names(&saves.prefix_saves),
        ["Save1.ess", "Save3.ess"],
        "a lost reply or duplicate submission does not repeat the effect"
    );
}

/// A changed source refuses the whole review before any write, including a
/// remove whose staged rename has not started.
#[test]
fn save_change_refuses_a_stale_source_before_writing() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"save one");
    let source = saves.native_entry("Save1.ess");
    let preview = saves.preview_ok(vec![SaveChange {
        kind: SaveChangeKind::Remove,
        source,
        destination: None,
    }]);

    write(
        &saves.native_saves.join("Save1.ess"),
        b"changed after review",
    );
    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "StalePlan");
    assert_eq!(
        read(&saves.native_saves.join("Save1.ess")),
        b"changed after review"
    );
    assert_eq!(names(&saves.native_saves), ["Save1.ess"]);
}

/// A destination directory replaced after the review is stale; the source stays
/// intact and the new directory is never populated.
#[test]
fn save_change_refuses_a_replaced_destination_before_writing() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"save one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let source = saves.native_entry("Save1.ess");
    let preview = saves.preview_ok(vec![SaveChange {
        kind: SaveChangeKind::Copy,
        source,
        destination: Some(destination),
    }]);

    let displaced = saves.fixture.temp.path().join("displaced-prefix-saves");
    fs::rename(&saves.prefix_saves, &displaced).unwrap();
    fs::create_dir_all(&saves.prefix_saves).unwrap();

    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "StalePlan");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"save one");
    assert!(names(&saves.prefix_saves).is_empty());
    assert!(names(&displaced).is_empty());
}

/// A stale remove writes nothing: the exact entry survives and no journal
/// staging name is left in the folder.
#[test]
fn save_remove_writes_nothing_on_a_stale_entry() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"save one");
    let source = saves.native_entry("Save1.ess");
    let preview = saves.preview_ok(vec![SaveChange {
        kind: SaveChangeKind::Remove,
        source,
        destination: None,
    }]);

    write(
        &saves.native_saves.join("Save1.ess"),
        b"edited outside the review",
    );
    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "StalePlan");
    assert_eq!(
        names(&saves.native_saves),
        ["Save1.ess"],
        "a refused remove leaves no owned staging name"
    );
    assert_eq!(
        read(&saves.native_saves.join("Save1.ess")),
        b"edited outside the review"
    );
}

/// A manual folder that is another profile's save directory is an alias of
/// profile state, not an independent save location. The review refuses it
/// before any write.
#[test]
fn save_change_refuses_a_cross_profile_path_alias() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"save one");
    write(&saves.profile_saves.join("Mine.ess"), b"profile A");

    let other = expect_ok(
        saves
            .fixture
            .workspace
            .dispatch(Request::create_profile(&saves.installation, "Other")),
    );
    let other_id = other["profile"]["id"]
        .as_str()
        .expect("the created profile has an id")
        .to_owned();
    let other_saves = saves
        .fixture
        .app
        .join("profiles")
        .join(other_id)
        .join("Saves");
    write(&other_saves.join("Other.ess"), b"profile B");

    let mut scope = saves.scope();
    scope.manual = Some(path_text(&other_saves));
    let locations: SaveLocationsView =
        serde_json::from_value(expect_ok(saves.locations_for(&scope))).unwrap();
    let manual = locations
        .locations
        .iter()
        .find(|location| location.kind == SaveLocationKindDto::Manual)
        .expect("the explicit folder is visible to discovery");

    let source = saves.native_entry("Save1.ess");
    let error = expect_error(saves.preview_in(
        &scope,
        vec![SaveChange {
            kind: SaveChangeKind::Copy,
            source,
            destination: Some(manual.id.clone()),
        }],
    ));
    expect_code(&error, "InvalidPath");
    assert_eq!(read(&other_saves.join("Other.ess")), b"profile B");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"save one");
}

/// The named partial-cleanup witness: a cut after both targets are confirmed and
/// before any source cleanup leaves two complete targets and two complete
/// sources. Recovery removes only the source that still matches the review; an
/// externally edited source is retained, and a later cleanup retry removes it
/// once it matches again. No re-copy happens.
#[test]
fn save_move_keeps_complete_target_after_partial_source_cleanup() {
    cut_child();

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    write(&saves.native_saves.join("Save1.skse"), b"skse one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let request = SaveChangePreviewRequest {
        scope: saves.scope(),
        changes: vec![
            SaveChange {
                kind: SaveChangeKind::Move,
                source: saves.native_entry("Save1.ess"),
                destination: Some(destination.clone()),
            },
            SaveChange {
                kind: SaveChangeKind::Move,
                source: saves.native_entry("Save1.skse"),
                destination: Some(destination),
            },
        ],
    };

    let cut = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "save_move_keeps_complete_target_after_partial_source_cleanup",
        ])
        .env("MARDUK_TEST_SAVE_CUT_POINT", "after_target_confirmed:2")
        .env("MARDUK_TEST_SAVE_CUT_APP", &saves.fixture.app)
        .env(
            "MARDUK_TEST_SAVE_CUT_REQUEST",
            serde_json::to_string(&request).unwrap(),
        )
        .output()
        .unwrap();
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");

    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), b"skse one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.skse")), b"skse one");

    // An ordinary external edit lands on one source before recovery runs.
    write(
        &saves.native_saves.join("Save1.skse"),
        b"edited after the cut",
    );
    saves.fixture.workspace = saves.fixture.reopen();

    assert_eq!(
        read(&saves.prefix_saves.join("Save1.ess")),
        b"ess one",
        "the complete target is preserved"
    );
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), b"skse one");
    assert!(
        !saves.native_saves.join("Save1.ess").exists(),
        "only the matching source is cleaned"
    );
    assert_eq!(
        read(&saves.native_saves.join("Save1.skse")),
        b"edited after the cut",
        "an externally edited source is never deleted"
    );

    // A second open revalidates the same pending cleanup and still copies
    // nothing.
    saves.fixture.workspace = saves.fixture.reopen();
    assert_eq!(
        read(&saves.native_saves.join("Save1.skse")),
        b"edited after the cut"
    );
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess", "Save1.skse"]);

    // Once the source matches the reviewed bytes again, the retained pending
    // cleanup completes without a re-copy.
    write(&saves.native_saves.join("Save1.skse"), b"skse one");
    saves.fixture.workspace = saves.fixture.reopen();
    assert!(!saves.native_saves.join("Save1.skse").exists());
    assert_eq!(names(&saves.native_saves), Vec::<String>::new());
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), b"skse one");
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess", "Save1.skse"]);
}

/// A live source-removal failure after target publication reports pending
/// cleanup. The retry revalidates only that cleanup: an edited source blocks it,
/// the complete target is never recopied, and a matching source completes it.
#[test]
fn save_move_reports_cleanup_pending_and_retries_without_recopy() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    write(&saves.native_saves.join("Save1.skse"), b"skse one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let one = saves.native_entry("Save1.ess");
    let two = saves.native_entry("Save1.skse");
    let preview = saves.preview_ok(vec![
        SaveChange {
            kind: SaveChangeKind::Move,
            source: one,
            destination: Some(destination.clone()),
        },
        SaveChange {
            kind: SaveChangeKind::Move,
            source: two,
            destination: Some(destination),
        },
    ]);

    saves
        .fixture
        .workspace
        .proof()
        .fail_next_save_source_removal(2);
    let applied = saves.apply_ok(&preview.plan_id);
    assert_eq!(applied.entries.len(), 2);
    assert_eq!(applied.entries[0].status, SaveCleanupStatus::Applied);
    assert_eq!(applied.entries[1].status, SaveCleanupStatus::CleanupPending);
    assert_eq!(
        applied.entries[1].reason,
        Some(SaveCleanupReason::CleanupFailed)
    );
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), b"skse one");
    assert!(!saves.native_saves.join("Save1.ess").exists());
    assert_eq!(read(&saves.native_saves.join("Save1.skse")), b"skse one");

    let published = read(&saves.prefix_saves.join("Save1.skse"));
    write(
        &saves.native_saves.join("Save1.skse"),
        b"edited after the move",
    );
    let retried = saves.apply_ok(&preview.plan_id);
    assert_eq!(retried.entries[0].status, SaveCleanupStatus::Applied);
    assert_eq!(retried.entries[1].status, SaveCleanupStatus::CleanupPending);
    assert_eq!(
        retried.entries[1].reason,
        Some(SaveCleanupReason::SourceChanged)
    );
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), published);
    assert_eq!(
        names(&saves.prefix_saves),
        ["Save1.ess", "Save1.skse"],
        "no automatic re-copy"
    );
    assert_eq!(
        read(&saves.native_saves.join("Save1.skse")),
        b"edited after the move"
    );

    write(&saves.native_saves.join("Save1.skse"), b"skse one");
    let done = saves.apply_ok(&preview.plan_id);
    assert!(
        done.entries
            .iter()
            .all(|entry| entry.status == SaveCleanupStatus::Applied)
    );
    assert!(!saves.native_saves.join("Save1.skse").exists());
    assert_eq!(read(&saves.prefix_saves.join("Save1.skse")), published);

    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "StalePlan");
}

/// A successful copy publishes exactly the reviewed bytes and leaves the source
/// and unrelated entries untouched.
#[test]
fn save_copy_publishes_only_the_reviewed_entry() {
    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    write(&saves.native_saves.join("Save2.ess"), b"ess two");
    write(&saves.native_saves.join("notes.txt"), b"not a save");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let source = saves.native_entry("Save1.ess");
    let preview = saves.preview_ok(vec![SaveChange {
        kind: SaveChangeKind::Copy,
        source,
        destination: Some(destination),
    }]);

    let applied = saves.apply_ok(&preview.plan_id);
    assert_eq!(applied.entries.len(), 1);
    assert_eq!(applied.entries[0].status, SaveCleanupStatus::Applied);
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(
        names(&saves.native_saves),
        ["Save1.ess", "Save2.ess", "notes.txt"]
    );
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
}

/// A Copy cut after its target is confirmed is already complete: the verified
/// target is the whole effect and no source-cleanup step exists. Reopening must
/// keep the source, never run a move's cleanup on a copy.
#[test]
fn save_copy_cut_after_target_confirmed_keeps_source() {
    cut_child();

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let request = SaveChangePreviewRequest {
        scope: saves.scope(),
        changes: vec![SaveChange {
            kind: SaveChangeKind::Copy,
            source: saves.native_entry("Save1.ess"),
            destination: Some(destination),
        }],
    };
    cut_at(
        &saves,
        "save_copy_cut_after_target_confirmed_keeps_source",
        "after_target_confirmed:1",
        &request,
    );

    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");

    saves.fixture.workspace = saves.fixture.reopen();

    assert_eq!(
        read(&saves.native_saves.join("Save1.ess")),
        b"ess one",
        "a copy never removes its source during recovery"
    );
    assert_eq!(
        read(&saves.prefix_saves.join("Save1.ess")),
        b"ess one",
        "the published target is complete"
    );
    assert_eq!(names(&saves.native_saves), ["Save1.ess"]);
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
    assert!(
        save_step_rows(&saves.fixture.app).is_empty(),
        "recovery deletes the confirmed Copy row instead of keeping cleanup state"
    );

    // A second open changes nothing either.
    saves.fixture.workspace = saves.fixture.reopen();
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
}

/// A Move cut after publication but before confirmation leaves a complete
/// target and an untouched source; recovery discards only its own staging name,
/// and a retry refuses the already published leaf instead of copying again.
#[test]
fn save_move_cut_after_target_published_keeps_source() {
    cut_child();

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let request = SaveChangePreviewRequest {
        scope: saves.scope(),
        changes: vec![SaveChange {
            kind: SaveChangeKind::Move,
            source: saves.native_entry("Save1.ess"),
            destination: Some(destination),
        }],
    };
    cut_at(
        &saves,
        "save_move_cut_after_target_published_keeps_source",
        "after_target_published:1",
        &request,
    );

    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");

    saves.fixture.workspace = saves.fixture.reopen();

    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(
        read(&saves.native_saves.join("Save1.ess")),
        b"ess one",
        "the unconfirmed move keeps its source"
    );
    assert_eq!(names(&saves.native_saves), ["Save1.ess"]);

    // The retry finds the leaf already published: it refuses rather than
    // re-copying, and neither reviewed object changes.
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let source = saves.native_entry("Save1.ess");
    let error = expect_error(saves.preview(vec![SaveChange {
        kind: SaveChangeKind::Move,
        source,
        destination: Some(destination),
    }]));
    expect_code(&error, "TargetCollision");
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
}

/// A Move whose confirmed target disappears before reopen has no complete copy.
/// The row stays pending `target_unavailable`, the source is retained, and
/// recovery never recreates (re-copies) the vanished target.
#[test]
fn save_move_deleted_target_keeps_source_pending() {
    cut_child();

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let request = SaveChangePreviewRequest {
        scope: saves.scope(),
        changes: vec![SaveChange {
            kind: SaveChangeKind::Move,
            source: saves.native_entry("Save1.ess"),
            destination: Some(destination),
        }],
    };
    cut_at(
        &saves,
        "save_move_deleted_target_keeps_source_pending",
        "after_target_confirmed:1",
        &request,
    );
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");

    // An ordinary external deletion before the restart. The retained source is
    // the only copy left, so recovery must not finish the move.
    fs::remove_file(saves.prefix_saves.join("Save1.ess")).unwrap();

    saves.fixture.workspace = saves.fixture.reopen();

    assert_eq!(
        read(&saves.native_saves.join("Save1.ess")),
        b"ess one",
        "the source is the only remaining copy"
    );
    assert!(
        !saves.prefix_saves.join("Save1.ess").exists(),
        "recovery does not re-copy the deleted target"
    );
    assert!(names(&saves.prefix_saves).is_empty());

    // The reason is in-memory only, so the durable row pins the pending status.
    let rows = save_step_rows(&saves.fixture.app);
    assert_eq!(rows.len(), 1, "an unresolved cleanup survives recovery");
    assert_eq!(rows[0].0, "cleanup_pending");
    assert!(
        has_confirmed_target(&saves.fixture.app),
        "the row keeps the confirmed target it can no longer verify"
    );

    // Every later open revalidates the same row and still writes nothing.
    saves.fixture.workspace = saves.fixture.reopen();
    let rows = save_step_rows(&saves.fixture.app);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "cleanup_pending");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert!(names(&saves.prefix_saves).is_empty());
}

/// A Remove interrupted after the source moved into the journal-owned slot but
/// before the slot is deleted. Reopening completes exactly that deletion: the
/// source is neither reported as a missing copy nor left as a visible stray.
#[test]
fn save_remove_interruption_recovers() {
    cut_child();

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    let request = SaveChangePreviewRequest {
        scope: saves.scope(),
        changes: vec![SaveChange {
            kind: SaveChangeKind::Remove,
            source: saves.native_entry("Save1.ess"),
            destination: None,
        }],
    };
    cut_at(
        &saves,
        "save_remove_interruption_recovers",
        "before_source_remove:1",
        &request,
    );

    // Complete the one journaled rename the cut stops short of, producing the
    // crash state inside the rename/delete pair.
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    let rows = save_step_rows(&saves.fixture.app);
    assert_eq!(rows.len(), 1);
    let removed_slot = rows[0].1.clone();
    fs::rename(
        saves.native_saves.join("Save1.ess"),
        saves.native_saves.join(&removed_slot),
    )
    .unwrap();
    mark_source_removing(&saves.fixture.app);

    saves.fixture.workspace = saves.fixture.reopen();

    assert!(
        !saves.native_saves.join("Save1.ess").exists(),
        "the reviewed remove completed"
    );
    assert!(
        !saves.native_saves.join(&removed_slot).exists(),
        "the owned slot is deleted with the entry"
    );
    assert!(
        names(&saves.native_saves).is_empty(),
        "no visible or journal-owned stray remains"
    );
    assert!(
        save_step_rows(&saves.fixture.app).is_empty(),
        "a completed remove leaves no row"
    );

    saves.fixture.workspace = saves.fixture.reopen();
    assert!(names(&saves.native_saves).is_empty());
}

/// A copy whose stage file cannot be created fails the apply without
/// publishing anything, and the same reviewed plan then completes on retry.
/// This is a pre-create failure: it does not exercise the journal-owned stage
/// unlink after a partial write.
#[cfg(target_os = "linux")]
#[test]
fn save_copy_stage_failure_can_retry() {
    use std::os::unix::fs::PermissionsExt;

    if unsafe { libc::geteuid() } == 0 {
        eprintln!("skip: a root process can write into a read-only directory");
        return;
    }

    let mut saves = Saves::new();
    write(&saves.native_saves.join("Save1.ess"), b"ess one");
    let destination = saves.location_id(SaveLocationKindDto::Prefix);
    let source = saves.native_entry("Save1.ess");
    let preview = saves.preview_ok(vec![SaveChange {
        kind: SaveChangeKind::Copy,
        source,
        destination: Some(destination),
    }]);

    let mode = fs::metadata(&saves.prefix_saves)
        .unwrap()
        .permissions()
        .mode()
        & 0o7777;
    fs::set_permissions(&saves.prefix_saves, fs::Permissions::from_mode(0o555)).unwrap();
    let error = expect_error(saves.apply(&preview.plan_id));
    expect_code(&error, "Io");
    fs::set_permissions(&saves.prefix_saves, fs::Permissions::from_mode(mode)).unwrap();

    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert!(
        names(&saves.prefix_saves).is_empty(),
        "a pre-create stage failure leaves nothing published"
    );

    let applied = saves.apply_ok(&preview.plan_id);
    assert_eq!(applied.entries.len(), 1);
    assert_eq!(applied.entries[0].status, SaveCleanupStatus::Applied);
    assert_eq!(names(&saves.prefix_saves), ["Save1.ess"]);
    assert_eq!(read(&saves.prefix_saves.join("Save1.ess")), b"ess one");
    assert_eq!(read(&saves.native_saves.join("Save1.ess")), b"ess one");
    assert_eq!(names(&saves.native_saves), ["Save1.ess"]);
}
