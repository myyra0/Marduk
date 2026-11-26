//! CLI workflow witnesses against the real shared workspace service.
//!
//! The shared resolver reads `XDG_DATA_HOME`/`HOME` on Unix. Windows resolves
//! the roaming known folder with no environment input, so a subprocess cannot
//! be isolated there without touching the runner's real catalog; these
//! witnesses are Unix-only and the pure resolver test covers the layout.

#![cfg(unix)]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

const ZERO_TOKEN: &str = "0000000000000000000000000000000000000000000000000000000000000000";

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

struct Fixture {
    temp: TempDir,
    data: PathBuf,
    game: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let data = temp.path().join("data");
        let game = temp.path().join("Skyrim Special Edition");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        Self { temp, data, game }
    }

    fn command(&self, cwd: &Path, arguments: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_marduk"));
        command
            .args(arguments)
            .current_dir(cwd)
            .env("XDG_DATA_HOME", &self.data)
            .env("XDG_RUNTIME_DIR", self.temp.path().join("runtime"))
            .env("HOME", self.temp.path())
            .env_remove("APPDATA")
            .env_remove("LOCALAPPDATA");
        command
    }

    fn run(&self, arguments: &[&str]) -> Output {
        self.command(self.temp.path(), arguments).output().unwrap()
    }

    fn run_at(&self, cwd: &Path, arguments: &[&str]) -> Output {
        self.command(cwd, arguments).output().unwrap()
    }

    fn app_root(&self) -> PathBuf {
        marduk_workspace::app_data_root_in(&self.data)
    }

    fn game_dir(&self) -> &str {
        self.game.to_str().unwrap()
    }
}

fn envelope(output: &Output) -> Value {
    assert_eq!(
        output.stdout.iter().filter(|byte| **byte == b'\n').count(),
        1,
        "expected one JSON line, stdout: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn code(value: &Value) -> &str {
    value["error"]["code"].as_str().unwrap()
}

fn tree(root: &Path) -> Vec<PathBuf> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        entries.push(path.clone());
        if path.is_dir() {
            entries.extend(tree(&path));
        }
    }
    entries.sort();
    entries
}

#[test]
fn setup_status_and_empty_order_workflow() {
    let fixture = Fixture::new();

    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let value = envelope(&output);
    assert_eq!(value["ok"], json!(true));
    let installation_id = value["result"]["installation"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        value["result"]["installation"]["label"],
        json!("Skyrim Special Edition")
    );
    let setup_revision = value["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(setup_revision.len(), 64);
    assert_eq!(
        value["result"]["availability"]["target"]["available"],
        json!(true)
    );
    let import = &value["result"]["availability"]["import"];
    if import["available"] == json!(true) {
        assert!(import["blocker"].is_null());
    } else {
        assert_eq!(import["blocker"]["code"], json!("StageUnavailable"));
    }

    let output = fixture.run(&["status", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let value = envelope(&output);
    assert_eq!(
        value["result"]["profile"]["revision"],
        json!(setup_revision),
        "status reports the exact persisted token"
    );
    // Availability follows the volume class the fixture landed on.
    let deploy = &value["result"]["availability"]["deploy"];
    if deploy["available"] == json!(true) {
        assert!(deploy["blocker"].is_null());
    } else {
        assert_eq!(deploy["blocker"]["code"], json!("UnsupportedTarget"));
        assert_eq!(
            deploy["blocker"]["detail"]["reason"],
            json!("Configuration")
        );
    }

    // A clean root has no pending work; reconciliation answers null without a
    // native effect.
    let output = fixture.run(&["recover", "--installation-id", &installation_id, "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(envelope(&output)["result"], Value::Null);

    // The current token is accepted as a byte-identical no-op: the document
    // bytes and the token do not change.
    let token = envelope(&fixture.run(&["status", "--json"]))["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let output = fixture.run(&["order", "--at-revision", &token, "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(envelope(&output)["result"]["revision"], json!(token));

    // A token that does not name the current document is stale and rewrites
    // nothing.
    let output = fixture.run(&["order", "--at-revision", ZERO_TOKEN, "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(code(&envelope(&output)), "StalePlan");
}

#[test]
fn setup_leaves_the_game_tree_unchanged_and_writes_no_revision() {
    let fixture = Fixture::new();
    let before = tree(&fixture.game);

    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let setup_token = envelope(&output)["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(tree(&fixture.game), before);
    assert_eq!(
        fs::read_dir(fixture.app_root().join("revisions"))
            .unwrap()
            .count(),
        0
    );

    let output = fixture.run(&["status", "--json"]);
    let value = envelope(&output);
    assert_eq!(
        value["result"]["profile"]["revision"],
        json!(setup_token),
        "the status token is the persisted one"
    );
    assert_eq!(value["result"]["pending"], Value::Null);
    assert_eq!(value["result"]["activeGenerationId"], Value::Null);
}

#[test]
fn relative_setup_persists_an_absolute_locator() {
    let fixture = Fixture::new();
    let relative = fixture.game.file_name().unwrap().to_str().unwrap();

    // Bind through a relative argument from the parent directory.
    let output = fixture.run_at(
        fixture.temp.path(),
        &["setup", "--game-dir", relative, "--json"],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // A different working directory proves the durable locator is absolute.
    let elsewhere = fixture.temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let output = fixture.run_at(&elsewhere, &["status", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let value = envelope(&output);
    assert_eq!(
        value["result"]["installation"]["label"],
        json!("Skyrim Special Edition")
    );
    assert_eq!(
        value["result"]["availability"]["target"]["available"],
        json!(true)
    );
}

#[test]
fn human_mode_keeps_the_stable_code_and_serialized_detail() {
    let fixture = Fixture::new();

    // No bound installation is a typed refusal, never a simulated clean root.
    let output = fixture.run(&["recover", "--installation-id", "1"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr).trim(),
        "TargetUnavailable"
    );

    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir()]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let setup: Value = serde_json::from_slice(&output.stdout).unwrap();
    let installation_id = setup["installation"]["id"].as_str().unwrap().to_owned();
    let token = setup["profile"]["revision"].as_str().unwrap().to_owned();

    let output = fixture.run(&["recover", "--installation-id", &installation_id]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "null");

    let output = fixture.run(&["deploy", "preview", "--at-revision", &token]);
    if output.status.code() == Some(1) {
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("UnsupportedTarget"), "stderr: {stderr}");
        assert!(stderr.contains("Configuration"), "stderr: {stderr}");
    } else {
        // A qualified volume answers preview instead of a blocker.
        assert_eq!(
            output.status.code(),
            Some(0),
            "stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let output = fixture.run(&["order", "--at-revision", &token, "1"]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.trim(), "InvalidOrder");
}

#[test]
fn installation_and_profile_lists_bind_the_same_selection() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0));
    let setup = envelope(&setup);
    let installation = setup["result"]["installation"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = setup["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let installations = fixture.run(&["installations", "--json"]);
    assert_eq!(installations.status.code(), Some(0));
    let installations = envelope(&installations);
    assert_eq!(installations["result"][0]["id"], json!(installation));
    assert_eq!(installations["result"][0]["selected"], json!(true));

    let profiles = fixture.run(&["profiles", "--installation-id", &installation, "--json"]);
    assert_eq!(profiles.status.code(), Some(0));
    let profiles = envelope(&profiles);
    assert_eq!(profiles["result"][0]["id"], json!(profile));

    let selected = fixture.run(&[
        "select-profile",
        "--installation-id",
        &installation,
        "--profile-id",
        &profile,
        "--json",
    ]);
    assert_eq!(selected.status.code(), Some(0));
    let status = fixture.run(&["status", "--json"]);
    assert_eq!(envelope(&status)["result"]["profile"]["id"], json!(profile));
}

#[test]
fn import_availability_matches_the_stage_route() {
    let fixture = Fixture::new();
    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let available = envelope(&output)["result"]["availability"]["import"]["available"]
        .as_bool()
        .unwrap();
    let token = envelope(&output)["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = envelope(&output)["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let zip = fixture.temp.path().join("qualified.zip");
    let bytes = ClassicZip::new(&[Record::file(b"synthetic.txt", b"fixture bytes")]).bytes;
    fs::write(&zip, bytes).unwrap();
    let output = fixture.run(&[
        "import",
        "preview",
        "--archive",
        zip.to_str().unwrap(),
        "--profile",
        &profile,
        "--at",
        &token,
        "--name",
        "Example",
        "--json",
    ]);

    if available {
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            envelope(&output)["result"]["files"][0]["path"],
            json!("synthetic.txt")
        );
    } else {
        assert_eq!(code(&envelope(&output)), "StageUnavailable");
        assert_eq!(
            fs::read_dir(fixture.app_root().join("revisions"))
                .unwrap()
                .count(),
            0
        );
    }
}

#[test]
fn replay_of_a_failed_apply_exits_nonzero_but_the_operation_query_succeeds() {
    let fixture = Fixture::new();
    let setup = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(setup.status.code(), Some(0));
    if envelope(&setup)["result"]["availability"]["deploy"]["available"] != true {
        return;
    }
    let token = envelope(&setup)["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = envelope(&setup)["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let target = fixture.game.join("Data/winner.dds");
    fs::write(&target, b"base\n").unwrap();
    let zip = fixture.temp.path().join("mod.zip");
    fs::write(
        &zip,
        ClassicZip::new(&[Record::file(b"winner.dds", b"mod\n")]).bytes,
    )
    .unwrap();
    let preview = fixture.run(&[
        "import",
        "preview",
        "--archive",
        zip.to_str().unwrap(),
        "--profile",
        &profile,
        "--at",
        &token,
        "--name",
        "Example",
        "--json",
    ]);
    assert_eq!(preview.status.code(), Some(0), "{preview:?}");
    let preview = envelope(&preview);
    let imported = fixture.run(&[
        "import",
        "apply",
        preview["result"]["id"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(imported.status.code(), Some(0), "{imported:?}");
    let imported = envelope(&imported);
    let preview = fixture.run(&[
        "deploy",
        "preview",
        "--at-revision",
        imported["result"]["revision"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(preview.status.code(), Some(0), "{preview:?}");
    let preview = envelope(&preview);
    let plan = preview["result"]["id"].as_str().unwrap();
    assert_eq!(
        preview["result"]["files"][0]["target"]["path"],
        "winner.dds"
    );

    // Block private preparation, after Apply has recorded the claim.
    fs::write(fixture.app_root().join("effects/ops"), b"unusable scratch").unwrap();
    let failed = fixture.run(&["deploy", "apply", plan, "--json"]);
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(envelope(&failed)["ok"], false);

    let replay = fixture.run(&["deploy", "apply", plan, "--json"]);
    let recorded = envelope(&replay);
    assert_eq!(recorded["ok"], true);
    assert_eq!(recorded["result"]["phase"], "cancelled");
    assert!(recorded["result"]["blocker"].is_null());
    assert_eq!(replay.status.code(), Some(1), "{replay:?}");
    let query = fixture.run(&[
        "operation",
        recorded["result"]["id"].as_str().unwrap(),
        "--json",
    ]);
    assert_eq!(query.status.code(), Some(0));
    assert_eq!(envelope(&query), recorded);
    assert_eq!(fs::read(target).unwrap(), b"base\n");
}

#[test]
fn blocked_routes_are_typed_unavailable() {
    let fixture = Fixture::new();
    let zip = fixture.temp.path().join("import.zip");
    fs::write(&zip, b"not a zip").unwrap();

    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let status = envelope(&output);
    let installation = status["result"]["installation"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let token = status["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = status["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // A bound installation answers Recover even when no work is pending.
    let output = fixture.run(&["recover", "--installation-id", &installation, "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(envelope(&output)["result"], Value::Null);

    // The archive route reaches admission: an unqualified stage refuses first,
    // and where staging is available the bytes themselves are refused.
    let output = fixture.run(&[
        "import",
        "preview",
        "--archive",
        zip.to_str().unwrap(),
        "--profile",
        &profile,
        "--at",
        &token,
        "--name",
        "Example",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let preview_envelope = envelope(&output);
    let preview_code = code(&preview_envelope);
    assert!(
        matches!(
            preview_code,
            "StageUnavailable" | "InvalidContainer" | "UnsupportedContainer"
        ),
        "the archive route reaches admission: {preview_envelope}"
    );

    let output = fixture.run(&["import", "apply", "999", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(code(&envelope(&output)), "UnknownImport");

    // A new physical plan is admitted only where the volume is qualified; an
    // unqualified root names the missing capability, never an empty success.
    let output = fixture.run(&["deploy", "preview", "--at-revision", &token, "--json"]);
    if status["result"]["availability"]["deploy"]["available"] == json!(true) {
        assert_eq!(output.status.code(), Some(0));
        assert!(
            envelope(&output)["result"]["id"].is_string(),
            "a qualified root returns a reviewed plan"
        );
    } else {
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(code(&envelope(&output)), "UnsupportedTarget");
    }

    let output = fixture.run(&["deploy", "apply", "999", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = envelope(&output);
    assert_eq!(code(&value), "StalePlan");

    // With no recorded generation, Restore is a clean no-work answer.
    let output = fixture.run(&["restore", "--installation-id", &installation, "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        envelope(&output)["result"]["outcome"],
        json!("noActiveDeployment")
    );

    let output = fixture.run(&["operation", "1", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(code(&envelope(&output)), "UnknownOperation");
}

#[test]
fn usage_and_id_syntax_exit_two() {
    let fixture = Fixture::new();

    for arguments in [
        vec!["shell", "--json"],
        vec!["write-file", "--json"],
        vec!["order", "--at-revision", "nope", "--json"],
        vec!["order", "--at-revision", "0", "0", "--json"],
        vec!["setup", "--json"],
    ] {
        let output = fixture.run(&arguments);
        assert_eq!(
            output.status.code(),
            Some(2),
            "arguments: {arguments:?}, stdout: {}, stderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(code(&envelope(&output)), "InvalidRequest");
    }

    let output = fixture.run(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    assert!(!help.contains("shell"));
    assert!(!help.contains("write file"));
    assert!(!help.contains("write-file"));
}

#[test]
fn id_and_revision_syntax_stops_at_the_signed_boundary() {
    let fixture = Fixture::new();
    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let token = envelope(&output)["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();

    // A valid token with an in-range ID parses the ID and refuses the incomplete
    // permutation, proving the large positive value was not rejected as syntax.
    let output = fixture.run(&[
        "order",
        "--at-revision",
        &token,
        "9223372036854775807",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(code(&envelope(&output)), "InvalidOrder");

    // A revision is a 64-character lowercase hex token, not a decimal sequence.
    for arguments in [
        vec!["order", "--at-revision", "9223372036854775807", "--json"],
        vec!["order", "--at-revision", "9223372036854775808", "--json"],
        vec![
            "order",
            "--at-revision",
            ZERO_TOKEN,
            "9223372036854775808",
            "--json",
        ],
    ] {
        let output = fixture.run(&arguments);
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(code(&envelope(&output)), "InvalidRequest");
    }
}

#[test]
fn a_running_client_makes_the_next_one_busy() {
    let fixture = Fixture::new();
    let lock_dir = fixture.app_root();
    fs::create_dir_all(&lock_dir).unwrap();
    let gate =
        marduk_platform::WriterGate::open(lock_dir.join("instance.lock")).expect("open gate");
    let held = gate.try_lock().expect("hold the instance gate");

    let output = fixture
        .command(fixture.temp.path(), &["status", "--json"])
        .env("HOME", fixture.temp.path().join("second-home"))
        .env(
            "XDG_RUNTIME_DIR",
            fixture.temp.path().join("second-runtime"),
        )
        .env("XDG_DATA_HOME", fixture.data.join("."))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let value = envelope(&output);
    assert_eq!(code(&value), "Busy");
    assert_eq!(
        value["error"]["message"].as_str(),
        Some("another Marduk client is using this catalog")
    );

    drop(held);
    let output = fixture.run(&["status", "--json"]);
    let value = envelope(&output);
    assert_ne!(
        value["error"]["code"].as_str(),
        Some("Busy"),
        "gate frees after release"
    );
}

#[test]
fn cli_managed_launch_apply_is_a_typed_route_refusal() {
    let fixture = Fixture::new();
    let output = fixture.run(&["launch", "apply", "1", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let value = envelope(&output);
    assert_eq!(code(&value), "UnsupportedTarget");
    assert_eq!(value["error"]["detail"]["reason"], json!("Configuration"));
    let message = value["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("marduk play"), "{message}");
    assert!(message.contains("desktop"), "{message}");
    assert!(
        !fixture.app_root().join("views").exists(),
        "a refused CLI apply prepares no view"
    );

    // Preview, status, cleanup and discard remain typed routes the CLI exposes;
    // without an installation they refuse rather than spawning anything.
    for arguments in [
        vec![
            "launch",
            "preview",
            "--installation-id",
            "1",
            "--at-revision",
            ZERO_TOKEN,
            "--json",
        ],
        vec!["launch", "status", "1", "--json"],
        vec!["launch", "cleanup", "1", "--json"],
        vec!["launch", "discard", "1", "--json"],
    ] {
        let output = fixture.run(&arguments);
        assert_eq!(
            output.status.code(),
            Some(1),
            "arguments: {arguments:?}, stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_ne!(code(&envelope(&output)), "InvalidRequest", "{arguments:?}");
    }
}

#[test]
fn cli_play_wait_without_a_selection_refuses_typed() {
    let fixture = Fixture::new();
    for flag in [vec![], vec!["--wait"]] {
        let mut arguments = vec![
            "play",
            "--installation-id",
            "1",
            "--at-revision",
            ZERO_TOKEN,
            "--json",
        ];
        arguments.extend(flag.iter().copied());
        let output = fixture.run(&arguments);
        assert_eq!(output.status.code(), Some(1), "{arguments:?}");
        assert_eq!(
            code(&envelope(&output)),
            "TargetUnavailable",
            "{arguments:?}"
        );
        assert!(
            !fixture.app_root().join("views").exists(),
            "a refused CLI play {flag:?} prepares no view"
        );
    }
}

#[test]
fn cli_play_refuses_the_removed_no_wait_flag() {
    let fixture = Fixture::new();
    let output = fixture.run(&[
        "play",
        "--installation-id",
        "1",
        "--at-revision",
        ZERO_TOKEN,
        "--no-wait",
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(code(&envelope(&output)), "InvalidRequest");
    // clap rejects the unknown flag before the workspace opens, so no catalog
    // exists and nothing can be left behind for a later cleanup.
    assert!(
        !fixture.app_root().exists(),
        "a refused CLI play opens no workspace"
    );
}

fn fake_game(root: &Path) -> PathBuf {
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("SkyrimSE.exe"), b"fixture\n").unwrap();
    root.to_path_buf()
}

/// A synthetic Steam library whose manifest names `installdir` under `common`.
fn synthetic_library(library: &Path, installdir: &str) -> PathBuf {
    let steamapps = library.join("steamapps");
    fake_game(&steamapps.join("common").join(installdir));
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        format!(r#""AppState" {{ "appid" "489830" "installdir" "{installdir}" }}"#),
    )
    .unwrap();
    steamapps
}

fn seed_prefix_settings(steamapps: &Path) {
    let user = steamapps.join("compatdata/489830/pfx/drive_c/users/steamuser");
    fs::create_dir_all(user.join("AppData/Local/Skyrim Special Edition")).unwrap();
    fs::create_dir_all(user.join("Documents/My Games/Skyrim Special Edition")).unwrap();
}

fn assert_typed_refusal(value: &Value) {
    assert_eq!(
        code(value),
        "TargetUnavailable",
        "expected the one library-refusal code: {value}"
    );
}

fn installation_rows(fixture: &Fixture) -> Vec<Value> {
    let output = fixture.run(&["installations", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let value = envelope(&output);
    value["result"].as_array().cloned().unwrap_or_default()
}

#[test]
fn installer_open_reads_local_fomod_choices() {
    let fixture = Fixture::new();
    let output = fixture.run(&["setup", "--game-dir", fixture.game_dir(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let status = envelope(&output);
    let profile = status["result"]["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let at = status["result"]["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();

    let module = r#"<config>
  <moduleName>Fixture</moduleName>
  <requiredInstallFiles><file source="base.dds" destination="textures/base.dds"/></requiredInstallFiles>
  <installSteps><installStep name="Step"><optionalFileGroups>
    <group name="Choice" type="SelectExactlyOne"><plugins>
      <plugin name="A"><files><file source="a.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
      <plugin name="B"><files><file source="b.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group>
  </optionalFileGroups></installStep></installSteps>
</config>"#;
    let archive = fixture.temp.path().join("fomod.zip");
    fs::write(
        &archive,
        ClassicZip::new(&[
            Record::file(b"fomod/ModuleConfig.xml", module.as_bytes()),
            Record::file(b"base.dds", b"base\n"),
            Record::file(b"a.dds", b"a\n"),
            Record::file(b"b.dds", b"b\n"),
        ])
        .bytes,
    )
    .unwrap();

    let output = fixture.run(&[
        "installer",
        "open",
        "--archive",
        archive.to_str().unwrap(),
        "--profile",
        &profile,
        "--at",
        &at,
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}, stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = envelope(&output);
    assert_eq!(value["ok"], json!(true));
    assert_eq!(value["result"]["format"], json!("fomod"));
}

#[test]
fn setup_with_steam_library_records_verified_settings_route() {
    let fixture = Fixture::new();
    let library = fixture.temp.path().join("library");
    let steamapps = synthetic_library(&library, "Skyrim Special Edition");
    let game = steamapps.join("common/Skyrim Special Edition");
    seed_prefix_settings(&steamapps);

    let output = fixture.run(&[
        "setup",
        "--game-dir",
        game.to_str().unwrap(),
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}, stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = envelope(&output);
    assert_eq!(value["ok"], json!(true));

    let rows = installation_rows(&fixture);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["selected"], json!(true));
    assert_eq!(
        rows[0]["settings"]["available"],
        json!(true),
        "the recorded library resolves the synthetic prefix settings: {rows:?}"
    );

    let output = fixture.run(&["status", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        envelope(&output)["result"]["availability"]["target"]["available"],
        json!(true)
    );

    // The help text names the managed Proton route the library feeds.
    let output = fixture.run(&["setup", "--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    assert!(
        help.contains("verified steam metadata for the managed proton route"),
        "help: {help}"
    );
}

#[test]
fn setup_with_relative_steam_library_resolves_and_registers() {
    let fixture = Fixture::new();
    let library = fixture.temp.path().join("library");
    let steamapps = synthetic_library(&library, "Skyrim Special Edition");
    let game = steamapps.join("common/Skyrim Special Edition");
    seed_prefix_settings(&steamapps);

    let relative_game = game.strip_prefix(fixture.temp.path()).unwrap();
    let relative_library = steamapps.strip_prefix(fixture.temp.path()).unwrap();
    let output = fixture.run_at(
        fixture.temp.path(),
        &[
            "setup",
            "--game-dir",
            relative_game.to_str().unwrap(),
            "--steam-library",
            relative_library.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(0),
        "stdout: {}, stderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let value = envelope(&output);
    assert_eq!(value["ok"], json!(true));

    let rows = installation_rows(&fixture);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["selected"], json!(true));
    assert_eq!(rows[0]["settings"]["available"], json!(true));

    // The durable locator is absolute: a different working directory still resolves
    // and still projects the settings route from the recorded row.
    let elsewhere = fixture.temp.path().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let output = fixture.run_at(&elsewhere, &["status", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        envelope(&output)["result"]["availability"]["target"]["available"],
        json!(true)
    );
    let output = fixture.run_at(&elsewhere, &["installations", "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let rows = envelope(&output)["result"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["settings"]["available"], json!(true));
}

#[test]
fn setup_refuses_a_library_that_does_not_own_the_game() {
    let fixture = Fixture::new();
    let manual_game = fake_game(&fixture.temp.path().join("manual copy"));

    // Same title in the manifest but the game root is a different directory.
    let library = fixture.temp.path().join("stale");
    let steamapps = synthetic_library(&library, "Skyrim Special Edition");
    let output = fixture.run(&[
        "setup",
        "--game-dir",
        manual_game.to_str().unwrap(),
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_typed_refusal(&envelope(&output));
    assert!(installation_rows(&fixture).is_empty());

    // A different installdir names a game root that is not the bound one.
    let library = fixture.temp.path().join("wrong-installdir");
    let steamapps = synthetic_library(&library, "Other Game");
    let output = fixture.run(&[
        "setup",
        "--game-dir",
        manual_game.to_str().unwrap(),
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_typed_refusal(&envelope(&output));
    assert!(installation_rows(&fixture).is_empty());

    // A library with no manifest for the game is unavailable.
    let library = fixture.temp.path().join("no-manifest");
    let steamapps = library.join("steamapps");
    let game = fake_game(&steamapps.join("common").join("Skyrim Special Edition"));
    let output = fixture.run(&[
        "setup",
        "--game-dir",
        game.to_str().unwrap(),
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_typed_refusal(&envelope(&output));
    assert!(installation_rows(&fixture).is_empty());

    // A malformed manifest for the game is unavailable.
    let library = fixture.temp.path().join("malformed-manifest");
    let steamapps = library.join("steamapps");
    let game = fake_game(&steamapps.join("common").join("Skyrim Special Edition"));
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        b"\"AppState\" { \"appid\" \"489830\" ",
    )
    .unwrap();
    let output = fixture.run(&[
        "setup",
        "--game-dir",
        game.to_str().unwrap(),
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_typed_refusal(&envelope(&output));
    assert!(installation_rows(&fixture).is_empty());

    // A missing library path is unavailable.
    let output = fixture.run(&[
        "setup",
        "--game-dir",
        game.to_str().unwrap(),
        "--steam-library",
        fixture
            .temp
            .path()
            .join("missing/steamapps")
            .to_str()
            .unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert_typed_refusal(&envelope(&output));
    assert!(installation_rows(&fixture).is_empty());
}

#[test]
fn setup_without_a_library_does_not_infer_one() {
    let fixture = Fixture::new();
    let library = fixture.temp.path().join("library");
    let steamapps = synthetic_library(&library, "Skyrim Special Edition");
    seed_prefix_settings(&steamapps);
    let game = steamapps.join("common/Skyrim Special Edition");

    let output = fixture.run(&["setup", "--game-dir", game.to_str().unwrap(), "--json"]);
    assert_eq!(output.status.code(), Some(0));
    let rows = installation_rows(&fixture);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows[0]["settings"]["available"],
        json!(false),
        "a path-only setup stores no library, even beside a populated one"
    );
}

#[test]
fn setup_library_requires_a_game_dir() {
    let fixture = Fixture::new();
    let library = fixture.temp.path().join("library");
    let steamapps = synthetic_library(&library, "Skyrim Special Edition");

    // Neither identity.
    let output = fixture.run(&["setup", "--json"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(code(&envelope(&output)), "InvalidRequest");

    // A library alone is not an identity.
    let output = fixture.run(&[
        "setup",
        "--steam-library",
        steamapps.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(code(&envelope(&output)), "InvalidRequest");
    assert!(installation_rows(&fixture).is_empty());
}
