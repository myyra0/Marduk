//! Frozen P10 oracle. Native selection is separate from the ordinary effect requests.
#![cfg(target_os = "linux")]

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fmt::Debug;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use marduk_games::{DefinitionError, DefinitionSource, load_definition};
use marduk_workspace::{
    Code, DefinitionChangeReview, DefinitionInput, DefinitionPin, GameArchiveKind, GameDeployKind,
    GameLaunchKind, GamePluginKind, GameSaveKind, GameSettingsKind, WireError, Workspace,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::{err, expect_code, ok, read};
use zip_fixture::{ClassicZip, Record};

const KEY: &str = "fixture_title";
const OLD: &str = "Assets";
const NEW: &str = "OtherAssets";
const VANILLA: &[u8] = b"original assets\n";
const MOD: &[u8] = b"reviewed replacement\n";

struct Fixture {
    temp: tempfile::TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = game_at(&temp.path().join("game"));
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
        }
    }

    fn source(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.temp.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn local(&mut self, key: &str) -> u64 {
        let bytes = document(key, OLD);
        let path = self.source(&format!("{key}.json"), &bytes);
        accepted(self.workspace.setup_with_definition(
            &self.game,
            DefinitionInput::UserLocal(&path),
            key,
            digest(&bytes),
        ))
    }

    fn reopen(&mut self) {
        self.workspace = Workspace::open(&self.app).unwrap();
    }
}

fn game_at(root: &Path) -> PathBuf {
    for (directory, data) in [(OLD, VANILLA), (NEW, b"other\n"), ("Data", b"decoy\n")] {
        fs::create_dir_all(root.join(directory)).unwrap();
        fs::write(root.join(directory).join("sample.dds"), data).unwrap();
    }
    fs::write(root.join("title.bin"), b"marker, not a program").unwrap();
    fs::write(root.join("SkyrimSE.exe"), b"lookalike").unwrap();
    root.to_owned()
}

fn document(key: &str, data: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "id": key,
        "name": "Data-only witness",
        "behaviour": "plain_files",
        "folder": "game",
        "markers": [{ "root": "install", "any_of": ["title.bin"] }],
        "data": data,
        "stores": ["manual"],
    }))
    .unwrap()
}

fn legacy_document(key: &str, data: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "schema": 1,
        "key": key,
        "display_name": "Data-only witness",
        "executable": "title.bin",
        "data_root": data,
        "target": "native",
        "stores": [{ "kind": "manual", "id": "fixture" }],
        "roles": [{ "role": "data", "path": data }],
    }))
    .unwrap()
}

fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[track_caller]
fn accepted<T: Debug>(result: Result<T, WireError>) -> T {
    assert!(
        result.is_ok(),
        "selected definition was refused: {result:?}"
    );
    result.unwrap()
}

#[track_caller]
fn refused<T: Debug>(result: Result<T, WireError>, expected: Code) {
    assert_eq!(
        result.as_ref().err().map(|error| error.code),
        Some(expected),
        "{result:?}",
    );
}

fn installation(workspace: &mut Workspace, id: u64) -> Value {
    let rows = ok(workspace, "list_installations", json!({}));
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == json!(id.to_string()))
        .unwrap_or_else(|| panic!("{id} absent from {rows}"))
        .clone()
}

fn profile(workspace: &mut Workspace) -> Value {
    ok(workspace, "status", json!({}))["profile"].clone()
}

fn preview(
    workspace: &mut Workspace,
    id: u64,
    input: DefinitionInput<'_>,
    key: &str,
    hash: [u8; 32],
) -> Result<DefinitionChangeReview, WireError> {
    let row = installation(workspace, id);
    workspace.preview_definition_change(id, row["revision"].as_str().unwrap(), input, key, hash)
}

#[test]
fn bundled_selection_is_exact_and_has_no_compatibility_fallback() {
    let mut f = Fixture::new();
    refused(
        Workspace::bundled_definition_pin("not_a_bundled_title"),
        Code::TargetUnavailable,
    );
    let pin = accepted(Workspace::bundled_definition_pin("skyrim_se"));
    assert_eq!(pin.source, DefinitionSource::BuiltIn);
    assert_eq!(pin.key, "skyrim_se");
    assert_ne!(
        pin.sha256,
        accepted(Workspace::bundled_definition_pin("morrowind_openmw")).sha256
    );
    let mut wrong = pin.sha256;
    wrong[0] ^= 1;
    refused(
        f.workspace
            .setup_with_definition(&f.game, DefinitionInput::BuiltIn, &pin.key, wrong),
        Code::StalePlan,
    );
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({})),
        json!([])
    );
    let id = accepted(f.workspace.setup_with_definition(
        &f.game,
        DefinitionInput::BuiltIn,
        &pin.key,
        pin.sha256,
    ));
    f.reopen();
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, pin);
    assert_eq!(status.issue, None);
}

#[test]
fn invalid_v1_path_is_refused_without_registration() {
    refuse_document(&document(KEY, "../Data"), KEY, Code::InvalidPath);
}

#[test]
fn legacy_definition_document_shape_is_refused() {
    let legacy = legacy_document(KEY, OLD);
    assert_eq!(
        load_definition(DefinitionSource::UserLocal, &legacy),
        Err(DefinitionError::InvalidDocument)
    );
    refuse_document(&legacy, KEY, Code::InvalidRequest);

    let mut f = Fixture::new();
    let id = f.local(KEY);
    drop(f.workspace);
    let db_path = f.app.join("catalog.sqlite3");
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    conn.execute(
        "UPDATE installation_definitions SET document = ?1 WHERE installation_id = ?2",
        rusqlite::params![legacy, id as i64],
    )
    .unwrap();
    drop(conn);
    let reopened = Workspace::open(&f.app).map(|_| ()).map_err(|e| e.code);
    assert!(
        matches!(reopened, Err(Code::TargetUnavailable | Code::InvalidPath)),
        "expected TargetUnavailable or InvalidPath, got {reopened:?}"
    );
}

#[test]
fn data_only_marker_does_not_fall_back_to_a_bundled_lookalike() {
    let mut f = Fixture::new();
    fs::remove_file(f.game.join("title.bin")).unwrap();
    let bytes = document(KEY, OLD);
    let path = f.source("candidate.json", &bytes);
    refused(
        f.workspace.setup_with_definition(
            &f.game,
            DefinitionInput::UserLocal(&path),
            KEY,
            digest(&bytes),
        ),
        Code::UnsupportedTarget,
    );
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({})),
        json!([])
    );
    // A skeleton that refuses all definitions is not a valid marker check.
    fs::write(f.game.join("title.bin"), b"marker").unwrap();
    f.local(KEY);
}

#[test]
fn unknown_behaviour_is_refused_even_at_the_expected_digest() {
    let mut bad: Value = serde_json::from_slice(&document(KEY, OLD)).unwrap();
    bad["behaviour"] = json!("nonexistent_plug");
    refuse_document(
        &serde_json::to_vec(&bad).unwrap(),
        KEY,
        Code::InvalidRequest,
    );
}

#[test]
fn matching_digest_does_not_substitute_the_documents_key() {
    refuse_document(&document(KEY, OLD), "other_title", Code::TargetUnavailable);
}

#[test]
fn local_document_cannot_shadow_a_bundled_key() {
    refuse_document(
        &document("skyrim_se", OLD),
        "skyrim_se",
        Code::TargetCollision,
    );
}

fn refuse_document(bytes: &[u8], key: &str, expected: Code) {
    let mut f = Fixture::new();
    let path = f.source("candidate.json", bytes);
    refused(
        f.workspace.setup_with_definition(
            &f.game,
            DefinitionInput::UserLocal(&path),
            key,
            digest(bytes),
        ),
        expected,
    );
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({})),
        json!([])
    );
}

#[test]
fn local_digest_mismatch_refuses_instead_of_adopting_the_current_bytes() {
    let mut f = Fixture::new();
    let path = f.source("changed.json", &document(KEY, NEW));
    refused(
        f.workspace.setup_with_definition(
            &f.game,
            DefinitionInput::UserLocal(&path),
            KEY,
            digest(&document(KEY, OLD)),
        ),
        Code::StalePlan,
    );
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({})),
        json!([])
    );
}

#[test]
fn setup_refuses_duplicate_key_from_a_different_source_even_at_equal_digest() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;
    let other = game_at(&f.temp.path().join("other"));
    for content in [document(KEY, OLD), document(KEY, NEW)] {
        let path = f.source("verified.json", &content);
        refused(
            f.workspace.setup_with_definition(
                &other,
                DefinitionInput::VerifiedCache(&path),
                KEY,
                digest(&content),
            ),
            Code::TargetCollision,
        );
    }
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn data_only_capabilities_do_not_inherit_bundled_policies() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let capabilities = accepted(f.workspace.definition_status(id)).capabilities;
    assert_eq!(capabilities.key, KEY);
    assert_eq!(capabilities.display_name, "Data-only witness");
    assert_eq!(capabilities.deploy, GameDeployKind::Files);
    assert_eq!(capabilities.launch, GameLaunchKind::None);
    assert_eq!(capabilities.plugin, GamePluginKind::None);
    assert_eq!(capabilities.settings, GameSettingsKind::None);
    assert_eq!(capabilities.save, GameSaveKind::None);
    assert_eq!(capabilities.archive, GameArchiveKind::None);
}

#[test]
fn pinned_data_only_route_imports_deploys_and_restores_through_common_lanes() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    f.reopen();
    let pin = DefinitionPin {
        source: DefinitionSource::UserLocal,
        key: KEY.to_owned(),
        sha256: digest(&document(KEY, OLD)),
    };
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, pin);
    assert_eq!(status.issue, None);

    let profile = profile(&mut f.workspace);
    let archive = f.source(
        "one.zip",
        &ClassicZip::new(&[
            Record::file(b"sample.dds", MOD),
            Record::file(b"Data/literal.txt", b"not a wrapper"),
        ])
        .bytes,
    );
    let prepared = ok(
        &mut f.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile["id"],
            "at": profile["revision"],
            "target": { "kind": "append", "name": "One" },
        }),
    );
    let imported = ok(
        &mut f.workspace,
        "import_apply",
        json!({ "importId": prepared["id"] }),
    );
    let deployed_file = f.game.join(OLD).join("sample.dds");
    let plan = ok(
        &mut f.workspace,
        "deploy_preview",
        json!({ "atRevision": imported["revision"], "mode": "linux_hardlink", "settings": "assets_only" }),
    );
    assert_eq!(plan["installationId"], json!(id.to_string()));
    assert_eq!(plan["blockers"], json!([]));
    let files = plan["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    for path in ["sample.dds", "Data/literal.txt"] {
        assert!(
            files
                .iter()
                .any(|file| file["target"] == json!({ "role": "data", "path": path }))
        );
    }
    assert_eq!(read(&deployed_file), VANILLA);
    let applied = ok(
        &mut f.workspace,
        "deploy_apply",
        json!({ "planId": plan["id"] }),
    );
    assert_eq!(applied["phase"], "completed", "{applied}");
    assert_eq!(read(&deployed_file), MOD);
    assert_eq!(
        read(&f.game.join(OLD).join("Data/literal.txt")),
        b"not a wrapper"
    );
    assert_eq!(read(&f.game.join("Data/sample.dds")), b"decoy\n");
    assert_eq!(read(&f.game.join(NEW).join("sample.dds")), b"other\n");

    let next = document("next_title", NEW);
    let other_path = f.source("next.json", &next);
    refused(
        preview(
            &mut f.workspace,
            id,
            DefinitionInput::UserLocal(&other_path),
            "next_title",
            digest(&next),
        ),
        Code::ActiveDeployment,
    );

    fs::remove_file(f.temp.path().join(format!("{KEY}.json"))).unwrap();
    f.reopen();
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, pin);
    assert_eq!(status.issue, Some(Code::TargetUnavailable));
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({ "installationId": id.to_string() }),
    );
    assert_eq!(restored["operation"]["phase"], "completed", "{restored}");
    assert_eq!(read(&deployed_file), VANILLA);
    assert!(!f.game.join(OLD).join("Data/literal.txt").exists());
    assert_eq!(read(&f.game.join("Data/sample.dds")), b"decoy\n");
    assert_eq!(read(&f.game.join(NEW).join("sample.dds")), b"other\n");
}

#[test]
fn edited_custom_data_root_does_not_redirect_restore_or_recover() {
    for operation in ["restore", "recover"] {
        let mut f = Fixture::new();
        let games = f.app.join("games");
        fs::create_dir_all(&games).unwrap();
        let definition = games.join(format!("{KEY}.json"));
        fs::write(&definition, document(KEY, OLD)).unwrap();
        f.reopen();
        let installation = ok(
            &mut f.workspace,
            "setup",
            json!({ "gameDir": f.game, "gameKey": KEY }),
        );
        let profile = profile(&mut f.workspace);
        let archive = f.source(
            "change.zip",
            &ClassicZip::new(&[Record::file(b"sample.dds", MOD)]).bytes,
        );
        let prepared = ok(
            &mut f.workspace,
            "import_preview",
            json!({
                "archive": archive,
                "profileId": profile["id"],
                "at": profile["revision"],
                "target": { "kind": "append", "name": "One" },
            }),
        );
        let imported = ok(
            &mut f.workspace,
            "import_apply",
            json!({ "importId": prepared["id"] }),
        );
        let plan = ok(
            &mut f.workspace,
            "deploy_preview",
            json!({ "atRevision": imported["revision"], "mode": "linux_hardlink", "settings": "assets_only" }),
        );
        let apply = json!({ "planId": plan["id"] });
        let old = f.game.join(OLD).join("sample.dds");
        if operation == "recover" {
            use marduk_workspace::{Op, Request};
            let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                f.workspace
                    .dispatch_streaming(Request::new(Op::DeployApply, apply), |event| {
                        if event.phase == "applying" && read(&old) == MOD {
                            panic!("interrupt after placement");
                        }
                    });
            }));
            assert!(cut.is_err());
        } else {
            ok(&mut f.workspace, "deploy_apply", apply);
        }
        assert_eq!(read(&old), MOD);

        fs::write(&definition, document(KEY, NEW)).unwrap();
        f.reopen();
        if operation == "restore" {
            let status = ok(&mut f.workspace, "status", json!({}));
            assert_eq!(
                status["availability"]["restore"]["available"], true,
                "{status}"
            );
            assert_eq!(
                status["availability"]["deploy"]["available"], false,
                "{status}"
            );
            let saved = f.game.join("SavedAssets");
            fs::rename(f.game.join(OLD), &saved).unwrap();
            fs::create_dir(f.game.join(OLD)).unwrap();
            fs::write(&old, b"replacement directory").unwrap();
            let error = err(
                &mut f.workspace,
                "restore",
                json!({ "installationId": installation["installation"]["id"] }),
            );
            expect_code(&error, "TargetUnavailable");
            assert_eq!(read(&old), b"replacement directory");
            assert_eq!(read(&saved.join("sample.dds")), MOD);
            fs::rename(f.game.join(OLD), f.game.join("ReplacementAssets")).unwrap();
            fs::rename(&saved, f.game.join(OLD)).unwrap();
        }
        let result = ok(
            &mut f.workspace,
            operation,
            json!({ "installationId": installation["installation"]["id"] }),
        );
        if operation == "recover" {
            assert_eq!(result["phase"], "rolled_back", "{result}");
        } else {
            assert_eq!(result["operation"]["phase"], "completed", "{result}");
        }
        assert_eq!(read(&old), VANILLA);
        assert_eq!(read(&f.game.join(NEW).join("sample.dds")), b"other\n");
    }
}

#[test]
fn cached_drift_preserves_the_pin_until_a_fresh_review_is_applied() {
    let mut f = Fixture::new();
    let old = document(KEY, OLD);
    let path = f.source("cache.json", &old);
    let id = accepted(f.workspace.setup_with_definition(
        &f.game,
        DefinitionInput::VerifiedCache(&path),
        KEY,
        digest(&old),
    ));
    let before = installation(&mut f.workspace, id);
    let old_pin = accepted(f.workspace.definition_status(id)).pin;
    assert_eq!(old_pin.source, DefinitionSource::VerifiedCache);
    assert_eq!(old_pin.sha256, digest(&old));
    let next = document(KEY, NEW);
    fs::write(&path, &next).unwrap();
    f.reopen();
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, old_pin);
    assert_eq!(status.issue, Some(Code::StalePlan));
    assert_eq!(
        installation(&mut f.workspace, id)["revision"],
        before["revision"]
    );
    let at = profile(&mut f.workspace)["revision"].clone();
    expect_code(
        &err(
            &mut f.workspace,
            "deploy_preview",
            json!({ "atRevision": at, "mode": "linux_hardlink", "settings": "assets_only" }),
        ),
        "StalePlan",
    );
    refused(
        preview(
            &mut f.workspace,
            id,
            DefinitionInput::VerifiedCache(&path),
            KEY,
            digest(&old),
        ),
        Code::StalePlan,
    );

    let proposal = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::VerifiedCache(&path),
        KEY,
        digest(&next),
    ));
    let expected = DefinitionPin {
        sha256: digest(&next),
        ..old_pin.clone()
    };
    assert_eq!(proposal.pin, expected);
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, old_pin);
    accepted(f.workspace.apply_definition_change(id, proposal.id));
    refused(
        f.workspace.apply_definition_change(id, proposal.id),
        Code::StalePlan,
    );
    f.reopen();
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, expected);
    assert_eq!(status.issue, None);
    let after = installation(&mut f.workspace, id);
    assert_ne!(after["revision"], before["revision"]);
    assert_eq!(after["target"]["available"], true);
}

#[test]
fn changed_candidate_bytes_after_review_do_not_switch_the_route() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;
    let next = document("next_title", NEW);
    let path = f.source("next.json", &next);
    let proposal = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::UserLocal(&path),
        "next_title",
        digest(&next),
    ));
    fs::write(&path, document("next_title", OLD)).unwrap();
    refused(
        f.workspace.apply_definition_change(id, proposal.id),
        Code::StalePlan,
    );
    f.reopen();
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
}

#[test]
fn definition_change_refuses_a_collision_and_stale_selection() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;
    let other = game_at(&f.temp.path().join("other"));
    let other_bytes = document("other_title", OLD);
    let other_path = f.source("other.json", &other_bytes);
    let other_id = accepted(f.workspace.setup_with_definition(
        &other,
        DefinitionInput::UserLocal(&other_path),
        "other_title",
        digest(&other_bytes),
    ));
    let select = |workspace: &mut Workspace, id: u64| {
        ok(
            workspace,
            "select_installation",
            json!({ "installationId": id.to_string() }),
        );
    };
    select(&mut f.workspace, id);
    refused(
        preview(
            &mut f.workspace,
            id,
            DefinitionInput::VerifiedCache(&other_path),
            "other_title",
            digest(&other_bytes),
        ),
        Code::TargetCollision,
    );
    let next = document("next_title", NEW);
    let path = f.source("next.json", &next);
    let proposal = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::UserLocal(&path),
        "next_title",
        digest(&next),
    ));
    select(&mut f.workspace, other_id);
    select(&mut f.workspace, id);
    refused(
        f.workspace.apply_definition_change(id, proposal.id),
        Code::StalePlan,
    );
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
}

#[test]
fn interruption_before_definition_publication_preserves_the_old_route() {
    const CHILD_APP: &str = "MARDUK_P10_CUT_APP";
    const CHILD_ID: &str = "MARDUK_P10_CUT_ID";
    const CHILD_INPUT: &str = "MARDUK_P10_CUT_INPUT";
    const CUT_EXIT: i32 = 42;
    let next = document("next_title", NEW);
    if let Some(app) = std::env::var_os(CHILD_APP) {
        let mut workspace = Workspace::open(Path::new(&app)).unwrap();
        let id = std::env::var(CHILD_ID).unwrap().parse().unwrap();
        let path = PathBuf::from(std::env::var_os(CHILD_INPUT).unwrap());
        let proposal = accepted(preview(
            &mut workspace,
            id,
            DefinitionInput::UserLocal(&path),
            "next_title",
            digest(&next),
        ));
        workspace
            .proof()
            .set_before_reconfigure_publish(|| std::process::exit(CUT_EXIT));
        let result = workspace.apply_definition_change(id, proposal.id);
        panic!("Apply returned before the publication cut: {result:?}");
    }

    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = installation(&mut f.workspace, id);
    let before_profile = profile(&mut f.workspace);
    let before_pin = accepted(f.workspace.definition_status(id)).pin;
    let path = f.source("next.json", &next);
    let cut = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "interruption_before_definition_publication_preserves_the_old_route",
        ])
        .env(CHILD_APP, &f.app)
        .env(CHILD_ID, id.to_string())
        .env(CHILD_INPUT, &path)
        .output()
        .unwrap();
    assert_eq!(
        cut.status.code(),
        Some(CUT_EXIT),
        "{}\n{}",
        String::from_utf8_lossy(&cut.stdout),
        String::from_utf8_lossy(&cut.stderr),
    );
    f.reopen();
    assert_eq!(installation(&mut f.workspace, id), before);
    assert_eq!(profile(&mut f.workspace), before_profile);
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, before_pin);
    assert_eq!(status.issue, None);
    assert_eq!(read(&f.game.join(OLD).join("sample.dds")), VANILLA);
    assert_eq!(read(&f.game.join(NEW).join("sample.dds")), b"other\n");

    // A renderer-shaped request cannot inject a source path into a reconfiguration.
    expect_code(
        &err(
            &mut f.workspace,
            "game_reconfigure_preview",
            json!({
                "installationId": id.to_string(),
                "at": before["revision"],
                "destination": { "kind": "definition", "path": path },
            }),
        ),
        "InvalidRequest",
    );

    let reviewed = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::UserLocal(&path),
        "next_title",
        digest(&next),
    ));
    accepted(f.workspace.apply_definition_change(id, reviewed.id));
    f.reopen();
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.pin, reviewed.pin);
    assert_eq!(status.pin.key, "next_title");
    assert_eq!(status.issue, None);
    let after = installation(&mut f.workspace, id);
    assert_ne!(after["revision"], before["revision"]);
    assert_eq!(after["gameKey"], "next_title");
    assert_eq!(after["target"]["available"], true);
    assert_eq!(profile(&mut f.workspace)["id"], before_profile["id"]);
}

#[test]
fn ordinary_setup_cannot_register_a_loaded_definition() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;
    let other = game_at(&f.temp.path().join("other"));
    expect_code(
        &err(
            &mut f.workspace,
            "setup",
            json!({ "gameDir": other, "gameKey": KEY }),
        ),
        "TargetUnavailable",
    );
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
}

#[test]
fn a_second_installation_on_the_same_pin_keeps_the_old_title() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let path = f.temp.path().join(format!("{KEY}.json"));
    let other = game_at(&f.temp.path().join("other"));
    let other_id = accepted(f.workspace.setup_with_definition(
        &other,
        DefinitionInput::UserLocal(&path),
        KEY,
        digest(&document(KEY, OLD)),
    ));
    let next = document("next_title", NEW);
    let next_path = f.source("next.json", &next);
    let proposal = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::UserLocal(&next_path),
        "next_title",
        digest(&next),
    ));
    accepted(f.workspace.apply_definition_change(id, proposal.id));

    let status = accepted(f.workspace.definition_status(other_id));
    assert_eq!(status.pin.key, KEY);
    assert_eq!(status.issue, None);
    let restored = ok(
        &mut f.workspace,
        "restore",
        json!({ "installationId": other_id.to_string() }),
    );
    assert_eq!(restored["outcome"], "noActiveDeployment", "{restored}");
}

#[test]
fn a_second_registration_of_one_installation_is_refused_across_data_roots() {
    let mut f = Fixture::new();
    let first = document(KEY, OLD);
    let first_path = f.source("first.json", &first);
    let id = accepted(f.workspace.setup_with_definition(
        &f.game,
        DefinitionInput::UserLocal(&first_path),
        KEY,
        digest(&first),
    ));
    let second = document("second_title", NEW);
    let second_path = f.source("second.json", &second);
    refused(
        f.workspace.setup_with_definition(
            &f.game,
            DefinitionInput::UserLocal(&second_path),
            "second_title",
            digest(&second),
        ),
        Code::TargetCollision,
    );
    let rows = ok(&mut f.workspace, "list_installations", json!({}));
    assert_eq!(rows.as_array().unwrap().len(), 1, "{rows}");
    assert_eq!(rows[0]["id"], json!(id.to_string()));
}

#[test]
fn replacing_the_candidate_directory_after_review_is_stale() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;
    let next = document("next_title", NEW);
    let path = f.source("next.json", &next);
    let proposal = accepted(preview(
        &mut f.workspace,
        id,
        DefinitionInput::UserLocal(&path),
        "next_title",
        digest(&next),
    ));
    let backup = f.temp.path().join("game-before");
    fs::rename(&f.game, &backup).unwrap();
    game_at(&f.game);
    refused(
        f.workspace.apply_definition_change(id, proposal.id),
        Code::StalePlan,
    );
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
}

#[test]
fn preview_refuses_a_substituted_installation_at_the_recorded_path() {
    let mut f = Fixture::new();
    let id = f.local(KEY);
    let before = accepted(f.workspace.definition_status(id)).pin;

    // Move A aside and place a different installation at A's recorded path,
    // registered under the same pin.
    let moved = f.temp.path().join("game-a");
    fs::rename(&f.game, &moved).unwrap();
    game_at(&f.game);
    let other = document(KEY, OLD);
    let other_path = f.source("other.json", &other);
    let other_id = accepted(f.workspace.setup_with_definition(
        &f.game,
        DefinitionInput::UserLocal(&other_path),
        KEY,
        digest(&other),
    ));
    assert_ne!(other_id, id);
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .len(),
        2,
    );

    // The candidate would bind to B's root, so the review is refused and no
    // plan is held for Apply.
    let next = document("next_title", NEW);
    let next_path = f.source("next.json", &next);
    refused(
        preview(
            &mut f.workspace,
            id,
            DefinitionInput::UserLocal(&next_path),
            "next_title",
            digest(&next),
        ),
        Code::TargetUnavailable,
    );
    refused(f.workspace.apply_definition_change(id, 1), Code::StalePlan);

    // Neither route nor registration changed.
    assert_eq!(accepted(f.workspace.definition_status(id)).pin, before);
    let other_status = accepted(f.workspace.definition_status(other_id));
    assert_eq!(other_status.pin.key, KEY);
    assert_eq!(other_status.pin.sha256, digest(&other));
    assert_eq!(
        ok(&mut f.workspace, "list_installations", json!({}))
            .as_array()
            .unwrap()
            .len(),
        2,
    );
}

#[test]
fn nested_executable_and_data_root_bind_and_map() {
    let mut f = Fixture::new();
    fs::create_dir_all(f.game.join("bin")).unwrap();
    fs::write(f.game.join("bin/MyGame.exe"), b"marker").unwrap();
    fs::create_dir_all(f.game.join("Content/Data")).unwrap();
    let mut definition: Value = serde_json::from_slice(&document(KEY, OLD)).unwrap();
    definition.as_object_mut().unwrap().remove("markers");
    definition["exe"] = json!("bin/MyGame.exe");
    definition["data"] = json!("Content/Data");
    let bytes = serde_json::to_vec(&definition).unwrap();
    let path = f.source("nested.json", &bytes);
    let id = accepted(f.workspace.setup_with_definition(
        &f.game,
        DefinitionInput::UserLocal(&path),
        KEY,
        digest(&bytes),
    ));
    let status = accepted(f.workspace.definition_status(id));
    assert_eq!(status.issue, None);

    let profile = profile(&mut f.workspace);
    let archive = f.source(
        "nested.zip",
        &ClassicZip::new(&[Record::file(b"sample.dds", MOD)]).bytes,
    );
    let prepared = ok(
        &mut f.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile["id"],
            "at": profile["revision"],
            "target": { "kind": "append", "name": "Nested" },
        }),
    );
    assert_eq!(
        prepared["files"],
        json!([{ "role": "data", "path": "sample.dds" }]),
        "{prepared}"
    );
}

#[test]
fn unknown_fields_in_socket_document_are_refused() {
    for (field, value) in [
        (
            "routing",
            json!([{ "role": "game_root", "destination": "", "extensions": [".dll"] }]),
        ),
        (
            "blacklist",
            json!([{ "role": "data", "filenames": ["thumbs.db"] }]),
        ),
        ("inherits", json!("skyrim_se")),
        ("command", json!("calc.exe")),
    ] {
        let mut f = Fixture::new();
        let mut definition: Value = serde_json::from_slice(&document(KEY, OLD)).unwrap();
        definition[field] = value;
        let bytes = serde_json::to_vec(&definition).unwrap();
        let path = f.source("rules.json", &bytes);
        refused(
            f.workspace.setup_with_definition(
                &f.game,
                DefinitionInput::UserLocal(&path),
                KEY,
                digest(&bytes),
            ),
            Code::InvalidRequest,
        );
        assert_eq!(
            ok(&mut f.workspace, "list_installations", json!({})),
            json!([])
        );
    }
}

#[test]
fn a_literal_data_directory_is_not_a_wrapper_for_another_root() {
    let mut f = Fixture::new();
    f.local(KEY);
    let profile = profile(&mut f.workspace);
    let archive = f.source(
        "literal.zip",
        &ClassicZip::new(&[Record::file(b"Data/textures/a.dds", MOD)]).bytes,
    );
    let prepared = ok(
        &mut f.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile["id"],
            "at": profile["revision"],
            "target": { "kind": "append", "name": "Literal" },
        }),
    );
    assert_eq!(
        prepared["files"],
        json!([{ "role": "data", "path": "Data/textures/a.dds" }]),
        "{prepared}"
    );

    let wrapped = f.source(
        "wrapped.zip",
        &ClassicZip::new(&[Record::file(b"Wrapper/Assets/textures/b.dds", MOD)]).bytes,
    );
    let prepared = ok(
        &mut f.workspace,
        "import_preview",
        json!({
            "archive": wrapped.to_str().unwrap(),
            "profileId": profile["id"],
            "at": profile["revision"],
            "target": { "kind": "append", "name": "Wrapped" },
        }),
    );
    assert_eq!(
        prepared["files"],
        json!([{ "role": "data", "path": "textures/b.dds" }]),
        "{prepared}"
    );
}
