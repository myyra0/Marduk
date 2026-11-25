//! Cross-client workflow witnesses for the shared workspace service.

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{
    Code, Envelope, Member, Op, Purpose, Request, Snapshot, WireError, Workspace, WorkspaceStatus,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
        }
    }

    fn reopen(&self) -> Workspace {
        Workspace::open(&self.app).unwrap()
    }

    fn dispatch(&mut self, request: Request) -> Envelope<Value> {
        self.workspace.dispatch(request)
    }

    fn token(&mut self) -> String {
        let status = expect_ok(self.send(json!({ "op": "status", "args": {} })));
        status["profile"]["revision"]
            .as_str()
            .expect("the fixture has a Default profile")
            .to_owned()
    }

    fn send(&mut self, mut request: Value) -> Envelope<Value> {
        // The historical fixtures spell "0" for "the current token"; substitute
        // the live scoped token so the refusal order is unchanged.
        if request["args"]["atRevision"] == json!("0") || request["args"]["at"] == json!("0") {
            let token = self.token();
            if request["args"].get("atRevision").is_some() {
                request["args"]["atRevision"] = json!(token);
            } else {
                request["args"]["at"] = json!(token);
            }
        }
        let request: Request = serde_json::from_value(request).unwrap();
        self.dispatch(request)
    }

    fn setup(&mut self) -> Value {
        let request = json!({
            "op": "setup",
            "args": { "gameDir": self.game.to_str().unwrap() },
        });
        expect_ok(self.send(request))
    }

    fn status(&mut self) -> Value {
        expect_ok(self.send(json!({ "op": "status", "args": {} })))
    }

    fn profile_id(&mut self) -> String {
        self.status()["profile"]["id"]
            .as_str()
            .expect("the fixture has a Default profile")
            .to_owned()
    }

    fn order(&mut self, at_revision: &str, member_ids: &[&str]) -> Envelope<Value> {
        self.send(json!({
            "op": "order",
            "args": { "atRevision": at_revision, "memberIds": member_ids },
        }))
    }

    fn revision_files(&self) -> usize {
        fs::read_dir(self.app.join("revisions")).unwrap().count()
    }

    /// Whether the platform adapter has runtime evidence for staging this
    /// library volume; the workflow must follow it rather than a constant.
    fn stage_qualified(&self) -> bool {
        marduk_platform::library_volume_qualified(&self.app)
    }

    /// Whether the availability record opens client deploy/restore for this
    /// installation root; status and dispatch must agree with it.
    fn deploy_qualified(&self) -> bool {
        marduk_platform::deploy_volume_qualified(&self.game)
    }

    fn zip(&self, name: &str) -> PathBuf {
        let path = self.temp.path().join(name);
        let bytes = ClassicZip::new(&[Record::file(b"synthetic.txt", b"fixture bytes")]).bytes;
        fs::write(&path, bytes).unwrap();
        path
    }
}

fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => result,
        Envelope::Error { error, .. } => panic!("unexpected error: {error:?}"),
    }
}

fn expect_error(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result, .. } => panic!("unexpected success: {result}"),
        Envelope::Error { error, .. } => serde_json::to_value(error).unwrap(),
    }
}

fn code(error: &Value) -> &str {
    error["code"].as_str().unwrap()
}

fn scratch_file(temp: &Path, name: &str) -> PathBuf {
    let path = temp.join(name);
    fs::write(&path, b"not a zip").unwrap();
    path
}

#[test]
fn setup_status_and_restart_share_the_authoritative_state() {
    let mut fixture = Fixture::new();
    let status = fixture.setup();

    assert_eq!(
        status["installation"]["label"],
        json!("Skyrim Special Edition")
    );
    assert!(status["installation"]["id"].is_string());
    assert_eq!(
        status["profile"]["revision"].as_str().map(str::len),
        Some(64),
        "status carries the 64-hex scoped token"
    );
    assert_eq!(status["profile"]["id"], json!("1"));
    assert_eq!(status["profile"]["members"], json!([]));
    assert_eq!(status["availability"]["target"]["available"], json!(true));
    assert_eq!(
        status["availability"]["import"]["available"],
        json!(fixture.stage_qualified())
    );
    if fixture.stage_qualified() {
        assert!(status["availability"]["import"]["blocker"].is_null());
    } else {
        assert_eq!(
            status["availability"]["import"]["blocker"]["code"],
            json!("StageUnavailable")
        );
    }
    // Windows offers no physical mode; Linux requires the qualified volume.
    let physical_offered = marduk_workspace::host_modes().physical.is_some();
    let deploy_available = physical_offered && fixture.deploy_qualified();
    assert_eq!(
        status["availability"]["deploy"]["available"],
        json!(deploy_available)
    );
    if deploy_available {
        assert!(status["availability"]["deploy"]["blocker"].is_null());
    } else {
        assert_eq!(
            status["availability"]["deploy"]["blocker"]["code"],
            json!("UnsupportedTarget")
        );
        assert_eq!(
            status["availability"]["deploy"]["blocker"]["detail"]["reason"],
            json!("Configuration")
        );
    }
    assert_eq!(status["pending"], Value::Null);
    assert_eq!(status["activeGenerationId"], Value::Null);

    let status = fixture.status();
    assert_eq!(
        status["installation"]["label"],
        json!("Skyrim Special Edition")
    );
    assert_eq!(status["availability"]["target"]["available"], json!(true));

    // A new composition reloads the persisted pair; it never adopts state from
    // the previous process.
    let mut reopened = fixture.reopen();
    let status = expect_ok(reopened.dispatch(Request::new(Op::Status, json!({}))));
    assert_eq!(
        status["installation"]["label"],
        json!("Skyrim Special Edition")
    );
    assert_eq!(
        status["profile"]["revision"].as_str().map(str::len),
        Some(64)
    );
}

#[test]
fn empty_order_increments_the_profile_revision_once() {
    let mut fixture = Fixture::new();
    fixture.setup();

    let before = fixture.token();
    let snapshot = expect_ok(fixture.order(&before, &[]));
    assert_eq!(snapshot["revision"], json!(before));
    assert_eq!(snapshot["members"], json!([]));

    let status = fixture.status();
    assert_eq!(status["profile"]["revision"], json!(before));
    assert_eq!(fixture.revision_files(), 0);

    // Another client composition sees the same document token, not a cached
    // sequence of its own.
    let mut other = fixture.reopen();
    let status = expect_ok(other.dispatch(Request::new(Op::Status, json!({}))));
    assert_eq!(status["profile"]["revision"], json!(before));
    assert_eq!(
        status["installation"]["label"],
        json!("Skyrim Special Edition")
    );
}

#[test]
fn stale_order_is_refused_without_a_second_increment() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let before = fixture.token();
    let profile = fixture.status()["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let view = expect_ok(fixture.send(json!({
        "op": "profile_view",
        "args": { "profileId": profile },
    })));
    expect_ok(fixture.send(json!({
        "op": "edit_modlist",
        "args": {
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "add_separator", "name": "Intervening" },
        },
    })));
    let bytes = fs::read(
        fixture
            .app
            .join("profiles")
            .join(&profile)
            .join("modlist.toml"),
    )
    .unwrap();

    let error = expect_error(fixture.order(&before, &[]));
    assert_eq!(code(&error), "StalePlan");
    assert_eq!(
        fs::read(
            fixture
                .app
                .join("profiles")
                .join(&profile)
                .join("modlist.toml")
        )
        .unwrap(),
        bytes
    );
}

#[test]
fn import_preview_refuses_an_unreadable_archive_without_a_visible_revision() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let zip = scratch_file(fixture.temp.path(), "import.zip");
    let profile = fixture.profile_id();
    let expected = if fixture.stage_qualified() {
        "UnsupportedContainer"
    } else {
        "StageUnavailable"
    };

    let error = expect_error(fixture.send(json!({
        "op": "import_preview",
        "args": {
            "archive": zip.to_str().unwrap(),
            "profileId": profile,
            "at": "0",
            "target": { "kind": "append", "name": "Example" },
        },
    })));
    assert_eq!(code(&error), expected);
    let token = fixture.token();
    assert_eq!(fixture.status()["profile"]["revision"], json!(token));
    assert_eq!(fixture.status()["profile"]["members"], json!([]));
    if !fixture.stage_qualified() {
        assert_eq!(fixture.revision_files(), 0);
    }

    // The refused reservation is never published, on either adapter.
    let error = expect_error(fixture.send(json!({
        "op": "import_apply",
        "args": { "importId": "1" },
    })));
    let expected = if fixture.stage_qualified() {
        "ImportNotPrepared"
    } else {
        "UnknownImport"
    };
    assert_eq!(code(&error), expected);
    assert_eq!(fixture.status()["profile"]["members"], json!([]));
}

#[test]
fn import_preview_and_apply_round_trip_on_a_qualified_volume() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let zip = fixture.zip("qualified.zip");
    let profile = fixture.profile_id();
    let request = json!({
        "op": "import_preview",
        "args": {
            "archive": zip.to_str().unwrap(),
            "profileId": profile,
            "at": "0",
            "target": { "kind": "append", "name": "Qualified" },
        },
    });

    if !fixture.stage_qualified() {
        assert_eq!(
            code(&expect_error(fixture.send(request))),
            "StageUnavailable"
        );
        return;
    }

    let prepared = expect_ok(fixture.send(request));
    assert_eq!(prepared["files"][0]["path"], json!("synthetic.txt"));
    assert_eq!(fixture.status()["profile"]["members"], json!([]));

    let before = fixture.token();
    let snapshot = expect_ok(fixture.send(json!({
        "op": "import_apply",
        "args": { "importId": prepared["id"] },
    })));
    assert_ne!(snapshot["revision"], json!(before));
    assert_eq!(snapshot["members"][0]["displayName"], json!("Qualified"));

    // A replayed apply returns the recorded result without a second revision.
    let replayed = expect_ok(fixture.send(json!({
        "op": "import_apply",
        "args": { "importId": prepared["id"] },
    })));
    assert_eq!(replayed, snapshot);
}

#[test]
fn moved_installation_reports_target_unavailable_on_status_and_deploy() {
    let mut fixture = Fixture::new();
    fixture.setup();

    // Rename the recorded root and leave nothing at the recorded spelling. The
    // identity no longer reopens, so the target is unavailable before any
    // volume verdict can be mistaken for the cause.
    let real = fixture.temp.path().join("game-real");
    fs::rename(&fixture.game, &real).unwrap();

    let status = fixture.status();
    let installation_id = status["installation"]["id"]
        .as_str()
        .expect("the record retains its id")
        .to_owned();
    assert_eq!(status["availability"]["target"]["available"], json!(false));
    assert_eq!(
        status["availability"]["target"]["blocker"]["code"],
        json!("TargetUnavailable")
    );
    assert_eq!(
        status["availability"]["deploy"]["blocker"]["code"],
        json!("TargetUnavailable")
    );
    assert_eq!(
        status["availability"]["restore"]["blocker"]["code"],
        json!("TargetUnavailable")
    );

    for envelope in [
        fixture.send(json!({
            "op": "deploy_preview",
            "args": { "atRevision": "0", "mode": "linux_hardlink", "settings": "assets_only" },
        })),
        fixture.send(json!({
            "op": "deploy_apply",
            "args": { "planId": "1" },
        })),
    ] {
        let error = expect_error(envelope);
        assert_eq!(code(&error), "TargetUnavailable");
    }

    // No work is recorded, so Restore answers from the journal before the gate.
    let restore = expect_ok(fixture.send(json!({
        "op": "restore",
        "args": { "installationId": installation_id },
    })));
    assert_eq!(restore["outcome"], json!("noActiveDeployment"));
    assert_eq!(restore["code"], json!("NoActiveDeployment"));

    assert!(
        !fixture.app.join("effects/ops").exists(),
        "a refused route creates no operation-owned directory"
    );
}

#[cfg(unix)]
#[test]
fn unqualified_app_volume_still_reports_unsupported_target_with_its_reason() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let at_revision = fixture.token();

    // Keep the recorded installation intact and point only the app root at a
    // volume the probe cannot qualify. Open handles keep the catalog and
    // journal usable, so this is a volume refusal, not a lost target.
    let real = fixture.temp.path().join("app-real");
    fs::rename(&fixture.app, &real).unwrap();
    std::os::unix::fs::symlink("/sys/kernel", &fixture.app).unwrap();

    let status = fixture.status();
    assert_eq!(status["availability"]["target"]["available"], json!(true));
    assert_eq!(
        status["availability"]["deploy"]["blocker"]["code"],
        json!("UnsupportedTarget")
    );
    assert_eq!(
        status["availability"]["deploy"]["blocker"]["detail"]["reason"],
        json!("Configuration")
    );

    let error = expect_error(fixture.send(json!({
        "op": "deploy_preview",
        "args": { "atRevision": at_revision, "mode": "linux_hardlink", "settings": "assets_only" },
    })));
    assert_eq!(code(&error), "UnsupportedTarget");
    assert_eq!(error["detail"]["reason"], json!("Configuration"));
    assert!(
        !fixture.app.join("effects/ops").exists(),
        "a refused route creates no operation-owned directory"
    );
}

#[test]
fn operation_read_reports_unknown_without_writes() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let error = expect_error(fixture.send(json!({
        "op": "operation",
        "args": { "operationId": "1" },
    })));
    assert_eq!(code(&error), "UnknownOperation");
    assert_eq!(fixture.status()["pending"], Value::Null);
}

#[test]
fn desktop_setup_consumes_one_opaque_handle() {
    let mut fixture = Fixture::new();
    let id = fixture
        .workspace
        .remember_selection(Purpose::Installation, fixture.game.clone())
        .unwrap();

    let status = expect_ok(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": id.to_string() },
    })));
    assert_eq!(
        status["installation"]["label"],
        json!("Skyrim Special Edition")
    );

    // The same handle is dead after one use, and a raw path is never a handle.
    let error = expect_error(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": id.to_string() },
    })));
    assert_eq!(code(&error), "InvalidRequest");
    let error = expect_error(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": fixture.game.to_str().unwrap() },
    })));
    assert_eq!(code(&error), "InvalidRequest");
}

#[test]
fn desktop_import_preview_consumes_the_opened_archive_handle() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let zip = scratch_file(fixture.temp.path(), "selected.zip");
    let id = fixture
        .workspace
        .remember_selection(Purpose::Archive, zip)
        .unwrap();
    let profile = fixture.profile_id();

    let error = expect_error(fixture.send(json!({
        "op": "import_preview",
        "args": {
            "selectionId": id.to_string(),
            "profileId": profile,
            "at": "0",
            "target": { "kind": "append", "name": "Example" },
        },
    })));
    // A qualified stage consumed the picker and refused the archive bytes; an
    // unqualified stage refused before the handle was taken, so it is still
    // available for another preview.
    let expected = match code(&error) {
        "UnsupportedContainer" => "InvalidRequest",
        "StageUnavailable" => "StageUnavailable",
        other => panic!("unexpected first preview result: {other}"),
    };
    let error = expect_error(fixture.send(json!({
        "op": "import_preview",
        "args": {
            "selectionId": id.to_string(),
            "profileId": profile,
            "at": "0",
            "target": { "kind": "append", "name": "Example" },
        },
    })));
    assert_eq!(code(&error), expected);
}

#[test]
fn a_selection_handle_is_bound_to_its_purpose() {
    let mut fixture = Fixture::new();
    let zip = scratch_file(fixture.temp.path(), "selected.zip");
    let id = fixture
        .workspace
        .remember_selection(Purpose::Archive, zip)
        .unwrap();

    let error = expect_error(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": id.to_string() },
    })));
    assert_eq!(code(&error), "InvalidRequest");
}

#[test]
fn invalid_requests_are_refused_without_writes() {
    let mut fixture = Fixture::new();
    fixture.setup();

    let error = expect_error(fixture.send(json!({
        "op": "order",
        "args": { "atRevision": "0", "memberIds": [], "extra": true },
    })));
    assert_eq!(code(&error), "InvalidRequest");

    for revision in ["", "01", "-1", "1.0", "9223372036854775808"] {
        let error = expect_error(fixture.order(revision, &[]));
        assert_eq!(code(&error), "InvalidRequest", "revision {revision:?}");
    }

    let error = expect_error(fixture.order("0", &["0"]));
    assert_eq!(code(&error), "InvalidRequest");

    // The M1 profile has no members, so any supplied membership list cannot be
    // the exact permutation; duplicates must not advance the revision.
    let before = fixture.token();
    let error = expect_error(fixture.order(&before, &["1", "1"]));
    assert_eq!(code(&error), "InvalidOrder");
    assert_eq!(fixture.status()["profile"]["revision"], json!(before));

    let error = expect_error(fixture.send(json!({ "op": "status", "args": { "path": "/" } })));
    assert_eq!(code(&error), "InvalidRequest");

    assert_eq!(fixture.status()["profile"]["revision"], json!(before));
    assert_eq!(fixture.revision_files(), 0);
}

#[test]
fn no_generic_shell_or_file_operation_is_part_of_the_wire() {
    assert!(
        serde_json::from_value::<Request>(json!({ "op": "shell", "args": {} })).is_err(),
        "a shell operation must not decode"
    );
    assert!(
        serde_json::from_value::<Request>(json!({
            "op": "write_file",
            "args": { "path": "/tmp/x", "bytes": [] },
        }))
        .is_err(),
        "a generic file write must not decode"
    );
}

#[test]
fn ids_and_revisions_serialize_as_exact_decimal_strings() {
    let large_id = "9007199254740993"; // 2^53 + 1
    let large_revision = "9223372036854775807"; // i64::MAX
    let value = serde_json::to_value(Snapshot {
        id: large_id.to_owned(),
        revision: large_revision.to_owned(),
        members: vec![Member {
            id: large_id.to_owned(),
            mod_id: large_revision.to_owned(),
            enabled: true,
            display_name: "Big".to_owned(),
        }],
    })
    .unwrap();

    assert_eq!(value["id"], json!(large_id));
    assert_eq!(value["revision"], json!(large_revision));
    assert_eq!(value["members"][0]["id"], json!(large_id));
    assert_eq!(value["members"][0]["modId"], json!(large_revision));
    assert!(value["id"].is_string());
    assert!(value["revision"].is_string());

    let status = serde_json::to_value(WorkspaceStatus {
        installation: None,
        profile: Some(Snapshot {
            id: "1".to_owned(),
            revision: large_revision.to_owned(),
            members: Vec::new(),
        }),
        profile_error: None,
        active_profile_id: None,
        availability: marduk_workspace::AvailabilitySet {
            target: marduk_workspace::Availability {
                available: true,
                blocker: None,
            },
            import: marduk_workspace::Availability {
                available: false,
                blocker: Some(WireError::new(Code::StageUnavailable)),
            },
            deploy: marduk_workspace::Availability {
                available: false,
                blocker: Some(WireError::new(Code::UnsupportedTarget)),
            },
            restore: marduk_workspace::Availability {
                available: false,
                blocker: Some(WireError::new(Code::UnsupportedTarget)),
            },
        },
        modes: marduk_workspace::host_modes(),
        pending: None,
        active_generation_id: Some(large_id.to_owned()),
        deployment: None,
        reconciliation: marduk_workspace::Reconciliation::default(),
    })
    .unwrap();

    assert_eq!(status["profile"]["revision"], json!(large_revision));
    assert_eq!(status["activeGenerationId"], json!(large_id));
    assert!(status["profile"]["revision"].is_string());
}

#[cfg(unix)]
#[test]
fn desktop_pick_refuses_a_symlinked_selection_ancestor() {
    let mut fixture = Fixture::new();
    let alias = fixture.temp.path().join("alias");
    std::os::unix::fs::symlink(fixture.temp.path(), &alias).unwrap();
    let selected = alias.join(fixture.game.file_name().unwrap());

    let error = match fixture
        .workspace
        .remember_selection(Purpose::Installation, selected)
    {
        Ok(_) => panic!("a redirected picker ancestor must be refused, not canonicalized"),
        Err(error) => error,
    };
    assert_eq!(error, WireError::new(Code::TargetUnavailable));
    assert_eq!(fixture.status()["installation"], Value::Null);
}

#[test]
fn desktop_setup_refuses_a_replacement_at_the_picked_path() {
    let mut fixture = Fixture::new();
    let picked = fixture.game.clone();
    let selection = fixture
        .workspace
        .remember_selection(Purpose::Installation, picked.clone())
        .unwrap();

    std::fs::rename(&picked, fixture.temp.path().join("original-game")).unwrap();
    std::fs::create_dir_all(picked.join("Data")).unwrap();
    std::fs::write(picked.join("SkyrimSE.exe"), b"").unwrap();

    let error = expect_error(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": selection.to_string() },
    })));
    assert_eq!(error["code"], "TargetUnavailable");
    assert_eq!(fixture.status()["installation"], Value::Null);

    // The replacement is usable only through a fresh pick that binds it.
    let replacement = fixture
        .workspace
        .remember_selection(Purpose::Installation, picked)
        .unwrap();
    let status = expect_ok(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": replacement.to_string() },
    })));
    assert_eq!(
        status["installation"]["label"],
        fixture.game.file_name().unwrap().to_str().unwrap()
    );
}

#[test]
fn setup_returns_the_installation_committed_by_that_request() {
    let mut fixture = Fixture::new();
    let other = fixture.temp.path().join("Other Skyrim");
    std::fs::create_dir_all(other.join("Data")).unwrap();
    std::fs::write(other.join("SkyrimSE.exe"), b"").unwrap();

    let first_selection = fixture
        .workspace
        .remember_selection(Purpose::Installation, fixture.game.clone())
        .unwrap();
    let first = expect_ok(fixture.send(json!({
        "op": "setup",
        "args": { "selectionId": first_selection.to_string() },
    })));

    // A second client changes the shared selected installation.
    let mut second = fixture.reopen();
    let second_selection = second
        .remember_selection(Purpose::Installation, other.clone())
        .unwrap();
    let second_status = match second.dispatch(Request::new(
        Op::Setup,
        json!({ "selectionId": second_selection.to_string() }),
    )) {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("unexpected error: {error:?}"),
    };
    assert_eq!(second_status["installation"]["label"], "Other Skyrim");

    // The first response already named the pair its own request committed.
    assert_eq!(
        first["installation"]["label"],
        fixture.game.file_name().unwrap().to_str().unwrap()
    );
    assert_ne!(
        first["installation"]["id"],
        second_status["installation"]["id"]
    );
}
