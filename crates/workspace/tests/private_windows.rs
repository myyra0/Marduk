//! Windows bound-route private view and managed launch: the frozen V02 oracle.
//!
//! The native cases need the bundled USVFS runtime and are `#[ignore]`d; run
//! them with a scratch `TMPDIR` and one thread:
//!
//! ```text
//! cargo test -p marduk-workspace --test private_windows -- --ignored --test-threads=1 --nocapture
//! ```
//!
//! The runtime is loaded from the packaged resource directory
//! (`MARDUK_USVFS_ARTIFACTS`, or the Tauri `resources/usvfs` path). The managed
//! child is built from `tests/fixtures/usvfs_child.rs` with `rustc` and installed
//! as the fixture game executable, because the reviewed route starts the
//! recorded executable with no arguments.

#![cfg(windows)]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use marduk_core::recovery::{Claim, Finalize, Journal};
use marduk_games::skyrim_se::LAYOUT;
use marduk_platform::windows_usvfs as usvfs;
use marduk_platform::{DeploymentOwner, DEPLOYMENT_MARKER};
use marduk_storage::operation_journal::OperationJournal;
use marduk_storage::private_views::PrivateViewStore;
use marduk_storage::Catalog;
use marduk_workspace::{Code, Envelope, Workspace};
use serde_json::{json, Value};
use support::{expect_error, expect_ok};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;

const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"post\n";
const ONLY: &[u8] = b"only\n";
const VANILLA_ONLY: &[u8] = b"vanilla\n";
const DELETE_ME: &[u8] = b"delete\n";
const EXE: &str = "SkyrimSE.exe";
const TITLE: &str = "Skyrim Special Edition";

/// The packaged runtime directory. The proof lane must run from the Tauri
/// resource path, not a copy inside the source tree.
fn artifacts() -> PathBuf {
    let path = std::env::var_os("MARDUK_USVFS_ARTIFACTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../app/src-tauri/resources/usvfs")
        });
    std::path::absolute(&path).expect("an absolute artifact path")
}

#[derive(Clone)]
struct SteamGame {
    client: PathBuf,
    game: PathBuf,
}

struct Roles {
    plugin: PathBuf,
    ini: PathBuf,
}

/// One qualified Steam library layout. The settings roles are fixture
/// directories: the Windows registration resolves them from the live user
/// profile, which a synthetic installation cannot own.
fn steam_game(temp: &Path, name: &str) -> (SteamGame, Roles) {
    let client = temp.join(format!("steam-{name}"));
    let library = temp.join(format!("library-{name}"));
    let steamapps = library.join("steamapps");
    let game = steamapps.join("common").join(TITLE);
    fs::create_dir_all(game.join("Data/textures")).unwrap();
    fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
    fs::write(game.join("Data/textures/vanilla-only.txt"), VANILLA_ONLY).unwrap();
    fs::write(game.join("Data/textures/delete-me.txt"), DELETE_ME).unwrap();
    fs::write(game.join(EXE), b"placeholder\n").unwrap();
    fs::create_dir_all(client.join("steamapps")).unwrap();
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    std::fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
            library.to_str().unwrap().replace('\\', "\\\\")
        ),
    )
    .unwrap();
    let roles = Roles {
        plugin: temp.join(format!("settings-{name}/plugin")),
        ini: temp.join(format!("settings-{name}/ini")),
    };
    fs::create_dir_all(&roles.plugin).unwrap();
    fs::write(roles.plugin.join("plugins.txt"), b"plugins-original\n").unwrap();
    fs::create_dir_all(&roles.ini).unwrap();
    fs::write(roles.ini.join("Skyrim.ini"), b"ini-original\n").unwrap();
    (SteamGame { client, game }, roles)
}

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    workspace: Workspace,
    a: SteamGame,
    roles: Roles,
}

impl Fixture {
    fn new() -> Self {
        Self::named("a")
    }

    fn named(name: &str) -> Self {
        Self::with_artifacts(name, Some(artifacts()))
    }

    fn with_artifacts(name: &str, artifacts: Option<PathBuf>) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let (a, roles) = steam_game(temp.path(), name);
        let mut workspace = Workspace::open(&app).unwrap();
        if let Some(directory) = artifacts {
            workspace.set_usvfs_artifacts(directory);
        }
        workspace.proof().set_settings_roles(vec![
            ("PluginSettings".to_owned(), roles.plugin.clone()),
            ("GameIni".to_owned(), roles.ini.clone()),
        ]);
        Self {
            temp,
            app,
            workspace,
            a,
            roles,
        }
    }

    /// Register the fixture installation and return its id.
    fn register(&mut self) -> String {
        self.setup_steam(&self.a.clone())
    }

    fn install_child(&self) {
        install_child(self);
    }

    fn token(&mut self) -> String {
        let status = expect_ok(self.send("status", json!({})));
        status["profile"]["revision"]
            .as_str()
            .expect("a readable Default profile")
            .to_owned()
    }

    fn send(&mut self, op: &str, mut args: Value) -> Envelope<Value> {
        if args.get("atRevision") == Some(&json!("0")) || args.get("at") == Some(&json!("0")) {
            let token = self.token();
            if args.get("atRevision").is_some() {
                args["atRevision"] = json!(token);
            } else {
                args["at"] = json!(token);
            }
        }
        self.workspace
            .dispatch(serde_json::from_value(json!({ "op": op, "args": args })).unwrap())
    }

    fn setup_steam(&mut self, game: &SteamGame) -> String {
        let scan = self
            .workspace
            .proof()
            .scan_installations(std::slice::from_ref(&game.client))
            .unwrap();
        assert_eq!(
            scan.candidates.len(),
            1,
            "one Steam candidate in this library"
        );
        let selection = scan.candidates[0].selection_id.clone();
        let status = expect_ok(self.send("setup", json!({ "selectionId": selection })));
        status["installation"]["id"].as_str().unwrap().to_owned()
    }

    fn import_and_order(&mut self) -> (String, u64) {
        let zip = self.temp.path().join("view.zip");
        fs::write(
            &zip,
            ClassicZip::new(&[
                Record::file(b"textures/winner.dds", POST),
                Record::file(b"textures/mod-only.dds", ONLY),
            ])
            .bytes,
        )
        .unwrap();
        let profile = expect_ok(self.send("status", json!({})))["profile"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let prepared = expect_ok(self.send(
            "import_preview",
            json!({
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": "0",
                "target": { "kind": "append", "name": "View" },
            }),
        ));
        let imported = expect_ok(self.send("import_apply", json!({ "importId": prepared["id"] })));
        let ordered = expect_ok(self.send(
            "order",
            json!({
                "atRevision": imported["revision"],
                "memberIds": [imported["members"][0]["id"].as_str().unwrap()],
            }),
        ));
        let revision = ordered["revision"].as_str().unwrap().to_owned();
        let installed = imported["members"][0]["modId"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        (revision, installed)
    }

    fn preview(&mut self, installation_id: &str, revision: &str) -> Value {
        expect_ok(self.preview_envelope(installation_id, revision))
    }

    fn preview_envelope(&mut self, installation_id: &str, revision: &str) -> Envelope<Value> {
        self.send(
            "launch_preview",
            json!({
                "installationId": installation_id,
                "atRevision": revision,
                "executable": { "kind": "game" },
            }),
        )
    }

    fn apply(&mut self, launch_id: &str) -> Value {
        expect_ok(self.send("launch_apply", json!({ "launchId": launch_id })))
    }

    fn status(&mut self, launch_id: &str) -> Value {
        expect_ok(self.send("launch_status", json!({ "launchId": launch_id })))
    }

    fn cleanup(&mut self, launch_id: &str) -> Value {
        expect_ok(self.send("launch_cleanup", json!({ "launchId": launch_id })))
    }

    fn wait_state(&mut self, launch_id: &str, state: &str) -> Value {
        for _ in 0..400 {
            let status = self.status(launch_id);
            if status["launch"]["state"] == json!(state) {
                return status;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!(
            "launch {launch_id} never reached {state}: {:?}",
            self.status(launch_id)
        );
    }

    fn wait_cleanup(&mut self, launch_id: &str) -> Value {
        for _ in 0..400 {
            let status = self.cleanup(launch_id);
            if status["cleanup"]["state"] == json!("complete") {
                return status;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!(
            "launch {launch_id} cleanup never completed: {:?}",
            self.cleanup(launch_id)
        );
    }

    fn view_root(&self, launch_id: &str) -> PathBuf {
        self.app.join("views").join(launch_id)
    }

    fn output(&self, relative: &str) -> PathBuf {
        self.app
            .join("profiles")
            .join("1")
            .join("output")
            .join(relative)
    }

    fn target(&self, relative: &str) -> PathBuf {
        self.a.game.join(relative)
    }
}

/// A fresh fixture registered at profile revision 0.
fn named_fixture(name: &str) -> (Fixture, String) {
    let mut fixture = Fixture::named(name);
    let installation = fixture.register();
    (fixture, installation)
}

/// Build the proof child once per fixture and install it as the game executable.
fn install_child(fixture: &Fixture) -> PathBuf {
    let directory = fixture.temp.path().join("child");
    fs::create_dir_all(&directory).unwrap();
    let source = directory.join("usvfs_child.rs");
    fs::write(&source, include_str!("fixtures/usvfs_child.rs")).unwrap();
    let exe = directory.join("usvfs_child.exe");
    let status = Command::new("rustc")
        .arg("--edition=2024")
        .arg("-O")
        .arg("-o")
        .arg(&exe)
        .arg(&source)
        .status()
        .expect("rustc must be available to build the proof child");
    assert!(status.success(), "rustc failed to build the proof child");
    let installed = fixture.a.game.join(EXE);
    fs::copy(&exe, &installed).unwrap();
    installed
}

/// Task and settings roles are passed through the client's environment, which
/// the reviewed route hands to the child unchanged.
fn proof_environment(fixture: &Fixture, task: &str) {
    unsafe {
        std::env::set_var("MARDUK_PROOF_TASK", task);
        std::env::set_var(
            "MARDUK_PROOF_PLUGINS",
            fixture.roles.plugin.join("plugins.txt"),
        );
        std::env::set_var("MARDUK_PROOF_INI", &fixture.roles.ini);
        std::env::set_var("MARDUK_PROOF_LOG", fixture.temp.path().join("child.log"));
    }
}

fn clear_proof_environment() {
    unsafe {
        std::env::remove_var("MARDUK_PROOF_TASK");
        std::env::remove_var("MARDUK_PROOF_PLUGINS");
        std::env::remove_var("MARDUK_PROOF_INI");
        std::env::remove_var("MARDUK_PROOF_LOG");
    }
}

fn wait_process(pid: u32) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while usvfs::running(pid) {
        assert!(Instant::now() < deadline, "the proof child never exited");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn pending_deploy(app: &Path) -> u64 {
    let mut journal = OperationJournal::open(app).unwrap();
    let selected = journal.selected_installation().unwrap().unwrap();
    let plan = journal
        .save_plan(
            marduk_core::ids::ProfileId::new(1),
            marduk_core::ids::ProfileRevision::from_u64(0),
            None,
            selected.installation,
            selected.data,
            marduk_core::deployment::DeploymentMode::Copy,
            marduk_core::deployment::DeploymentSettings::AssetsOnly,
            Vec::new(),
        )
        .unwrap();
    journal.claim(Claim::Deploy(plan)).unwrap().get()
}

fn cancel_pending(app: &Path, operation: u64) {
    let mut journal = OperationJournal::open(app).unwrap();
    let id = marduk_core::deployment::OperationId::try_from_u64(operation).unwrap();
    journal.finish(id, Finalize::Cancelled).unwrap();
}

fn id_of(launch_id: &str) -> u64 {
    launch_id.parse().unwrap()
}

/// The local proof lane runs one native case at a time; this keeps the process
/// environment and the runtime's single VFS per instance name unambiguous.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn checked_mapping_failure_prevents_spawn() {
    let _serial = serial();
    let fixture = Fixture::new();
    let directory = fixture.temp.path();
    let install = directory.join("install");
    fs::create_dir_all(install.join("Data")).unwrap();
    let good = directory.join("good.txt");
    fs::write(&good, b"good\n").unwrap();
    let view_settings = directory.join("view-settings");
    fs::create_dir_all(&view_settings).unwrap();
    let settings = directory.join("settings-real");
    fs::create_dir_all(&settings).unwrap();
    let child = install_child(&fixture);
    proof_environment(&fixture, "sentinel");
    let runtime = usvfs::Runtime::open(&artifacts(), None).unwrap();

    // One file mapping prepares, the next is refused: the session is cleared and
    // cannot start a child.
    let mut session = runtime.create("marduk-proof-map-file").unwrap();
    session
        .map_file(&good, &install.join("Data/good.txt"))
        .unwrap();
    assert!(
        session.proof_mappings().contains("good.txt"),
        "the first mapping is in the tree"
    );
    let error = session
        .map_file(&good, &directory.join("missing/x.txt"))
        .unwrap_err();
    assert_eq!(error, usvfs::ViewError::MappingRefused);
    let dump = session.proof_mappings();
    assert!(
        !dump.contains("good.txt"),
        "a refused mapping clears the partial tree: {dump}"
    );
    assert!(
        session.spawn_proof(&child, &[], &install).is_err(),
        "a poisoned session never spawns"
    );
    drop(session);
    assert!(
        !install.join("sentinel.txt").exists(),
        "no child started from a failed file mapping"
    );

    // The same rule for the output/settings role mapping.
    let mut session = runtime.create("marduk-proof-map-output").unwrap();
    session.map_directory(&view_settings, &settings).unwrap();
    assert!(!session.proof_mappings().is_empty());
    let error = session
        .map_directory(&view_settings, &directory.join("missing/role"))
        .unwrap_err();
    assert_eq!(error, usvfs::ViewError::MappingRefused);
    assert!(
        !session.proof_mappings().contains("settings-real"),
        "a refused output mapping clears the partial tree"
    );
    assert!(session.spawn_proof(&child, &[], &install).is_err());
    drop(session);
    assert!(!install.join("sentinel.txt").exists());
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn failed_hook_or_unsupported_child_does_not_succeed() {
    let _serial = serial();
    // A route that was never bound cannot be reviewed, let alone launched.
    {
        let mut fixture = Fixture::with_artifacts("unbound", None);
        let installation = fixture.register();
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
        assert!(!fixture.app.join("views").exists());
    }

    // A controller DLL that differs from the pinned digest is refused before
    // spawn. The adjacent `SHA256SUMS` is untouched here, so a swapped file is
    // refused even though the shipped list names the original bytes.
    {
        let mut fixture = Fixture::named("mismatch");
        let installation = fixture.register();
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let broken = fixture.temp.path().join("broken-runtime");
        copy_directory(&artifacts(), &broken);
        let dll = broken.join(usvfs::DLL_NAME);
        let mut bytes = fs::read(&dll).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&dll, &bytes).unwrap();
        fixture.workspace.set_usvfs_artifacts(broken);
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
        assert!(!fixture.app.join("views").exists());
    }

    // Every shipped binary is pinned, not only the controller DLL and not only
    // the opposite-architecture proxy: an altered same-architecture proxy is
    // refused too.
    {
        let mut fixture = Fixture::named("proxy-tamper");
        let installation = fixture.register();
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let broken = fixture.temp.path().join("tampered-proxy");
        copy_directory(&artifacts(), &broken);
        let name = if cfg!(target_arch = "x86_64") {
            "usvfs_proxy_x64.exe"
        } else {
            "usvfs_proxy_x86.exe"
        };
        let proxy = broken.join(name);
        let mut bytes = fs::read(&proxy).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 0xff;
        fs::write(&proxy, &bytes).unwrap();
        fixture.workspace.set_usvfs_artifacts(broken);
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
    }

    // A missing cross-architecture proxy also refuses the route.
    {
        let mut fixture = Fixture::named("proxy");
        let installation = fixture.register();
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let missing = fixture.temp.path().join("missing-proxy");
        copy_directory(&artifacts(), &missing);
        fs::remove_file(missing.join(usvfs::PROXY_NAME)).unwrap();
        fixture.workspace.set_usvfs_artifacts(missing);
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
    }

    // An executable that disappears after the review is a typed refusal, not a
    // plain launch of something else.
    {
        let mut fixture = Fixture::named("no-exe");
        let installation = fixture.register();
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let preview = fixture.preview(&installation, &revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
        fs::remove_file(fixture.a.game.join(EXE)).unwrap();
        let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
        assert_eq!(error["code"], json!("TargetUnavailable"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
        let record = PrivateViewStore::open(&fixture.app)
            .unwrap()
            .get(id_of(&launch_id))
            .unwrap()
            .unwrap();
        assert_eq!(record.pid, None);
    }
    clear_proof_environment();
}

fn copy_directory(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let target = destination.join(entry.file_name());
        if entry.path().is_dir() {
            copy_directory(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn overwrite_replays_into_hooked_child_and_moves_to_disabled_mod() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.register();
    let (revision, _) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "direct");

    let preview = fixture.preview(&installation, &revision);
    let launch = preview["launchId"].as_str().unwrap();
    fixture.apply(launch);
    fixture.wait_cleanup(launch);
    assert_eq!(
        fs::read(fixture.output("Data/textures/vanilla-only.txt")).unwrap(),
        b"vanilla-edited\n"
    );

    let archive = fixture.temp.path().join("lower-priority.zip");
    fs::write(
        &archive,
        ClassicZip::new(&[Record::file(b"Textures/Vanilla-Only.txt", POST)]).bytes,
    )
    .unwrap();
    let prepared = expect_ok(fixture.send(
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(), "profileId": "1", "at": "0",
            "target": { "kind": "append", "name": "Lower priority" },
        }),
    ));
    let lower = expect_ok(fixture.send("import_apply", json!({ "importId": prepared["id"] })));
    let lower_mod = lower["members"].as_array().unwrap().last().unwrap()["modId"]
        .as_str()
        .unwrap();
    let revision = fixture.token();
    let preview = fixture.preview(&installation, &revision);
    let launch = preview["launchId"].as_str().unwrap();
    fixture.apply(launch);
    fixture.wait_cleanup(launch);
    assert_eq!(
        fs::read_to_string(fixture.output("Data/observed.txt")).unwrap(),
        "edited\n|vanilla-edited\n|only\n|plugins-original\n|ini-original\n",
        "the second hooked child reads Overwrite ahead of the lower-priority mod"
    );
    assert_eq!(
        fs::read(
            fixture
                .app
                .join("mods")
                .join(lower_mod)
                .join("Textures/Vanilla-Only.txt")
        )
        .unwrap(),
        POST
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/vanilla-only.txt")).unwrap(),
        VANILLA_ONLY
    );

    let listed = expect_ok(fixture.send(
        "overwrite_list",
        json!({ "installationId": installation, "profileId": "1" }),
    ));
    let files = listed["files"].as_array().unwrap();
    assert!(files.iter().all(|file| file["role"] == "data"));
    let generated = files
        .iter()
        .find(|file| file["path"] == "textures/created.txt")
        .unwrap();
    let review = expect_ok(fixture.send(
        "overwrite_change_preview",
        json!({
            "installationId": installation, "profileId": "1", "at": listed["at"],
            "files": [generated], "action": {
                "kind": "move", "target": { "kind": "new", "name": "Generated" }
            },
        }),
    ));
    let applied = expect_ok(fixture.send(
        "overwrite_change_apply",
        json!({ "installationId": installation, "planId": review["planId"] }),
    ));
    assert_eq!(applied["entries"][0]["status"], "applied");
    let profile = expect_ok(fixture.send("profile_view", json!({ "profileId": "1" })));
    let member = profile["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["memberId"] == applied["memberId"])
        .unwrap();
    assert_eq!(member["enabled"], false);
    assert_eq!(
        fs::read(
            fixture
                .app
                .join("mods")
                .join(member["modId"].as_str().unwrap())
                .join("textures/created.txt")
        )
        .unwrap(),
        b"created\n"
    );
    assert!(!fixture.output("Data/textures/created.txt").exists());
    assert!(fixture.output("Data/observed.txt").exists());
    assert!(!fixture.target("Data/textures/created.txt").exists());

    let remaining = expect_ok(fixture.send(
        "overwrite_list",
        json!({ "installationId": installation, "profileId": "1" }),
    ));
    let observation = remaining["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["path"] == "observed.txt")
        .unwrap();
    let deletion = expect_ok(fixture.send(
        "overwrite_change_preview",
        json!({
            "installationId": installation, "profileId": "1", "at": remaining["at"],
            "files": [observation], "action": { "kind": "delete" },
        }),
    ));
    let deleted = expect_ok(fixture.send(
        "overwrite_change_apply",
        json!({ "installationId": installation, "planId": deletion["planId"] }),
    ));
    assert_eq!(deleted["entries"][0]["status"], "applied");
    assert!(!fixture.output("Data/observed.txt").exists());
    assert!(fixture.output("Data/textures/vanilla-only.txt").exists());
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn view_edit_changes_mod_and_captures_new_files() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, installed) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "direct");
    let plugin = fixture.roles.plugin.clone();
    let ini = fixture.roles.ini.clone();
    let payload = fixture.app.join("mods").join(installed.to_string());
    let winner = payload.join("textures/winner.dds");
    let mod_only = payload.join("textures/mod-only.dds");
    assert_eq!(fs::read(&winner).unwrap(), POST);
    assert_eq!(fs::read(&mod_only).unwrap(), ONLY);

    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    assert_eq!(preview["mode"], json!("windows_usvfs"));
    assert_eq!(preview["profileId"], json!("1"));
    let record = PrivateViewStore::open(&fixture.app)
        .unwrap()
        .get(id_of(&launch_id))
        .unwrap()
        .unwrap();
    assert_eq!(record.mode, "windows_usvfs");
    assert_eq!(
        record.runtime.as_deref(),
        Some(artifacts().as_path()),
        "the reviewed artifact directory is recorded"
    );
    let proof = usvfs::probe(&artifacts()).unwrap();
    assert_eq!(record.runtime_hash.as_deref(), Some(proof.hash().as_str()));

    let applied = fixture.apply(&launch_id);
    assert_eq!(applied["launch"]["state"], json!("running"));
    fixture.wait_state(&launch_id, "exited");
    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    // The child read the mapped winner, the vanilla file, the mod-only winner
    // and both settings roles through the view.
    let observed =
        fs::read_to_string(fixture.output("Data/observed.txt")).expect("captured observation");
    assert_eq!(
        observed, "post\n|vanilla\n|only\n|plugins-original\n|ini-original\n",
        "the view resolved the mapped winners, vanilla and settings"
    );

    // The edit to the mapped winner changed the mod folder itself. The mod-only
    // winner was only read and keeps its bytes.
    assert_eq!(
        fs::read(&winner).unwrap(),
        b"edited\n",
        "a write to a mapped winner changes the library file"
    );
    assert_eq!(
        fs::read(&mod_only).unwrap(),
        ONLY,
        "a read-only mapped winner is unchanged"
    );
    assert!(
        !fixture.output("Data/textures/winner.dds").exists(),
        "a mod edit is in the library, not captured as a new file"
    );

    // New and vanilla-only writes stayed in the view and were captured into the
    // launching profile's output role. The deletion is not a captured file.
    assert_eq!(
        fs::read(fixture.output("Data/textures/created.txt")).unwrap(),
        b"created\n"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/vanilla-only.txt")).unwrap(),
        b"vanilla-edited\n",
        "a vanilla-only edit is captured from the private copy"
    );
    assert!(
        !fixture.output("Data/textures/delete-me.txt").exists(),
        "a deletion is not a captured file"
    );
    assert_eq!(
        fs::read(fixture.output("PluginSettings/plugins.txt")).unwrap(),
        b"plugins-edited\n"
    );
    assert_eq!(
        fs::read(fixture.output("GameIni/SkyrimCustom.ini")).unwrap(),
        b"ini-created\n"
    );

    // The clean installation never saw the child's writes.
    assert_eq!(
        fs::read(fixture.target("Data/textures/winner.dds")).unwrap(),
        BASE,
        "outside the route the clean installation keeps its bytes"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/vanilla-only.txt")).unwrap(),
        VANILLA_ONLY
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/delete-me.txt")).unwrap(),
        DELETE_ME
    );
    assert!(!fixture.target("Data/textures/created.txt").exists());
    assert_eq!(
        fs::read(plugin.join("plugins.txt")).unwrap(),
        b"plugins-original\n"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), b"ini-original\n");
    assert!(!ini.join("SkyrimCustom.ini").exists());
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "cleanup removed the view"
    );

    // The controller is outside the managed launch: it reads the clean
    // installation directly and sees the vanilla bytes (asserted above).
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "cleanup removed the view"
    );

    // 32-bit child row: an x86 child under the x64 controller reads the direct
    // library mappings and writes only the private copy.
    let settings_real = fixture.temp.path().join("settings-x86");
    fs::create_dir_all(&settings_real).unwrap();
    let settings_ini = settings_real.join("Skyrim.ini");
    fs::write(&settings_ini, b"x86-original\n").unwrap();
    let view_root = fixture.temp.path().join("x86-view");
    let plan = usvfs::ViewPlan {
        game_root: fixture.a.game.clone(),
        data_name: "Data".to_owned(),
        working_directory: fixture.a.game.clone(),
        executable: fixture.a.game.join(EXE),
        view_root: view_root.clone(),
        output_directory: fixture.temp.path().join("x86-out"),
        settings: vec![usvfs::SettingsBinding {
            role: "GameIni".to_owned(),
            source: settings_real.clone(),
            view: view_root.join("settings/GameIni"),
        }],
        // The product route's exclusion is covered by the x64 row; this row
        // removes the vanilla copy of the winner and maps the library file.
        overlay: Vec::new(),
        launch_args: Vec::new(),
    };
    usvfs::prepare(&plan).expect("the x86 row prepares its own view");
    fs::remove_file(view_root.join("root/Data/textures/winner.dds")).unwrap();
    let library_winner = fs::read(&winner).unwrap();
    // The settings copy is authoritative inside the route: prove the child reads
    // it rather than the live source by changing the source after preparation.
    fs::write(&settings_ini, b"x86-real-changed\n").unwrap();
    let script = fixture.temp.path().join("x86.bat");
    fs::write(
        &script,
        format!(
            "@echo off\r\n\
type Data\\textures\\winner.dds > Data\\x86-observed.txt\r\n\
type Data\\textures\\mod-only.dds >> Data\\x86-observed.txt\r\n\
type Data\\textures\\vanilla-only.txt >> Data\\x86-observed.txt\r\n\
echo x86-edited> Data\\textures\\winner.dds\r\n\
type \"{}\" > Data\\x86-settings-observed.txt 2>&1\r\n\
echo x86-vanilla> Data\\textures\\vanilla-only.txt\r\n\
echo x86-created> Data\\textures\\x86-created.txt\r\n\
echo x86-ini> \"{}\"\r\n",
            settings_ini.display(),
            settings_ini.display()
        ),
    )
    .unwrap();
    let runtime = usvfs::Runtime::open(&artifacts(), None).unwrap();
    let mut session = runtime.create("marduk-proof-x86-direct").unwrap();
    session
        .map_directory(&usvfs::mapped_root(&plan), &plan.game_root)
        .unwrap();
    for setting in &plan.settings {
        session
            .map_directory(&setting.view, &setting.source)
            .unwrap();
    }
    session
        .map_file(&winner, &plan.game_root.join("Data/textures/winner.dds"))
        .unwrap();
    session
        .map_file(
            &mod_only,
            &plan.game_root.join("Data/textures/mod-only.dds"),
        )
        .unwrap();
    let command = format!("call \"{}\"", script.display());
    let started = Instant::now();
    let pid = session
        .spawn_proof(
            Path::new(r"C:\Windows\SysWOW64\cmd.exe"),
            &["/d", "/s", "/c", &command],
            &plan.working_directory,
        )
        .unwrap_or_else(|error| {
            panic!(
                "the 32-bit child failed to start through the proxy after {:?}: {error:?}",
                started.elapsed()
            )
        });
    wait_process(pid);
    drop(session);
    assert_eq!(
        fs::read_to_string(view_root.join("root/Data/x86-observed.txt")).unwrap(),
        format!(
            "{}only\nvanilla\n",
            String::from_utf8_lossy(&library_winner)
        ),
        "the 32-bit child reads the direct library winners and the vanilla copy"
    );
    assert_eq!(
        fs::read(&winner).unwrap(),
        b"x86-edited\r\n",
        "the 32-bit child's winner edit changes the library file"
    );
    assert_eq!(
        fs::read(view_root.join("root/Data/textures/vanilla-only.txt")).unwrap(),
        b"x86-vanilla\r\n"
    );
    assert!(view_root
        .join("root/Data/textures/x86-created.txt")
        .is_file());
    assert_eq!(
        fs::read(view_root.join("settings/GameIni/Skyrim.ini")).unwrap(),
        b"x86-ini\r\n"
    );
    assert_eq!(
        fs::read_to_string(view_root.join("root/Data/x86-settings-observed.txt")).unwrap(),
        "x86-original\n",
        "the settings read resolves to the prepared copy, not the live source"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/winner.dds")).unwrap(),
        BASE,
        "the 32-bit child does not reach the clean installation"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/vanilla-only.txt")).unwrap(),
        VANILLA_ONLY
    );
    assert!(!fixture.target("Data/textures/x86-created.txt").exists());
    assert_eq!(fs::read(&settings_ini).unwrap(), b"x86-real-changed\n");
    usvfs::remove_view(&view_root).unwrap();
    clear_proof_environment();
}

#[test]
fn capture_keeps_a_rename_over_inode() {
    let temp = tempfile::tempdir().unwrap();
    let view_root = temp.path().join("view");
    let data = view_root.join("root/Data/textures");
    fs::create_dir_all(&data).unwrap();
    let linked = data.join("winner.dds");
    fs::write(&linked, b"mod\n").unwrap();
    let identity = usvfs::proof_file_identity(&linked).unwrap();
    let plan = usvfs::ViewPlan {
        game_root: view_root.join("root"),
        data_name: "Data".to_owned(),
        working_directory: view_root.join("root"),
        executable: view_root.join("root").join(EXE),
        view_root: view_root.clone(),
        output_directory: temp.path().join("output"),
        settings: Vec::new(),
        overlay: Vec::new(),
        launch_args: Vec::new(),
    };
    let manifest = vec![usvfs::ManifestEntry {
        path: b"linked/root/Data/textures/winner.dds".to_vec(),
        len: 4,
        mtime: 0,
        mtime_nsec: 0,
        dev: identity.0,
        ino: identity.1,
    }];

    // The recorded name still carries the prepared identity: capture skips it.
    assert!(usvfs::capture(&plan, &manifest).unwrap().is_empty());
    assert!(!plan
        .output_directory
        .join("Data/textures/winner.dds")
        .exists());

    // A tool writes a temp file and renames it over the recorded name, which
    // installs a new identity at that path.
    let replaced = b"tool-wrote\n";
    let temporary = data.join(".tool.tmp");
    fs::write(&temporary, replaced).unwrap();
    fs::rename(&temporary, &linked).unwrap();
    assert_eq!(fs::read(&linked).unwrap(), replaced);

    let captured = usvfs::capture(&plan, &manifest).unwrap();
    assert_eq!(
        captured,
        vec![b"root/Data/textures/winner.dds".to_vec()],
        "the replacement identity is captured, not skipped by name"
    );
    let captured_path = plan.output_directory.join("Data/textures/winner.dds");
    assert_eq!(fs::read(&captured_path).unwrap(), replaced);

    // A deleted link is not a captured file, and cleanup keeps the captured
    // replacement bytes.
    fs::remove_file(&linked).unwrap();
    assert!(usvfs::capture(&plan, &manifest).unwrap().is_empty());
    usvfs::remove_view(&view_root).unwrap();
    assert_eq!(fs::read(&captured_path).unwrap(), replaced);
}

#[test]
fn capture_replaces_atomically_and_refuses_a_reparse_output_parent() {
    let temp = tempfile::tempdir().unwrap();
    let view_root = temp.path().join("view");
    let data = view_root.join("root/Data");
    fs::create_dir_all(data.join("textures")).unwrap();
    fs::create_dir_all(data.join("junction")).unwrap();
    let large: Vec<u8> = (0..512 * 1024).map(|index| (index % 251) as u8).collect();
    fs::write(data.join("textures/large.bin"), &large).unwrap();
    fs::write(data.join("junction/file.txt"), b"new\n").unwrap();
    let plan = usvfs::ViewPlan {
        game_root: view_root.join("root"),
        data_name: "Data".to_owned(),
        working_directory: view_root.join("root"),
        executable: view_root.join("root").join(EXE),
        view_root: view_root.clone(),
        output_directory: temp.path().join("output"),
        settings: Vec::new(),
        overlay: Vec::new(),
        launch_args: Vec::new(),
    };
    let destination = plan.output_directory.join("Data/textures/large.bin");
    fs::create_dir_all(destination.parent().unwrap()).unwrap();
    fs::write(&destination, b"old\n").unwrap();

    // The destination is replaced only after the complete new bytes exist:
    // no temporary name survives and the result is exactly the source.
    usvfs::capture(&plan, &[]).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), large);
    let leftovers: Vec<_> = fs::read_dir(destination.parent().unwrap())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".marduk-capture-")
        })
        .collect();
    assert!(leftovers.is_empty(), "no capture temporary survives");

    // A junction in the output chain is a reparse point: capture refuses rather
    // than writing through it.
    let outside = temp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let mut refused_plan = plan.clone();
    refused_plan.output_directory = temp.path().join("output-refused");
    let junction = refused_plan.output_directory.join("Data").join("junction");
    fs::create_dir_all(junction.parent().unwrap()).unwrap();
    let command = format!(
        "mklink /J \"{}\" \"{}\"",
        junction.display(),
        outside.display()
    );
    let status = Command::new("cmd")
        .arg("/C")
        .raw_arg(&command)
        .status()
        .expect("run mklink");
    assert!(status.success(), "a junction is created for the proof");
    let refused = usvfs::capture(&refused_plan, &[]).unwrap_err();
    assert_eq!(refused, usvfs::ViewError::UnsupportedObject);
    assert!(
        fs::read_dir(&outside).unwrap().next().is_none(),
        "capture did not follow the junction"
    );
    let _ = fs::remove_dir(&junction);
    usvfs::remove_view(&view_root).unwrap();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn view_capture_uses_launching_profile_after_restart() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let a = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "identity");
    let preview = fixture.preview(&a, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    let output = preview["outputDirectory"].as_str().unwrap().to_owned();
    assert_eq!(preview["profileId"], json!("1"));
    fixture.apply(&launch_id);
    fixture.wait_state(&launch_id, "exited");

    // Cut before capture: drop the workspace and reopen from the catalog.
    let app = fixture.app.clone();
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    workspace.set_usvfs_artifacts(artifacts());
    // A second profile on the same installation and the new P01 wire: the
    // capture must still land in the launching profile's output directory.
    let second = expect_ok(
        workspace.dispatch(
            serde_json::from_value(json!({
                "op": "create_profile",
                "args": { "installationId": a, "name": "Second" },
            }))
            .unwrap(),
        ),
    );
    let second_id = second["profile"]["id"].as_str().unwrap().to_owned();
    assert_ne!(second_id, "1");
    let selected = expect_ok(
        workspace.dispatch(
            serde_json::from_value(json!({
                "op": "select_profile",
                "args": { "installationId": a, "profileId": second_id },
            }))
            .unwrap(),
        ),
    );
    assert_eq!(selected["profile"]["id"], json!(second_id));
    assert_eq!(selected["profile"]["installationId"], json!(a));

    let status = expect_ok(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_status", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(status["launch"]["state"], json!("exited"));
    assert_eq!(
        Path::new(&output),
        app.join("profiles").join("1").join("output")
    );
    let cleaned = wait_cleanup(&mut workspace, &launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    assert_eq!(
        fs::read(app.join("profiles/1/output/Data/identity.txt")).unwrap(),
        b"A\n",
        "capture is bound to the launching profile, not the current selection"
    );
    assert!(
        fs::read_dir(app.join("profiles").join(&second_id).join("output"))
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(true),
        "the newly selected profile's output stays empty"
    );
    let record = PrivateViewStore::open(&app)
        .unwrap()
        .get(id_of(&launch_id))
        .unwrap()
        .unwrap();
    assert_eq!(record.installation_id.to_string(), a);
    assert_eq!(record.profile_id, 1);
    assert_eq!(
        record.revision,
        *marduk_core::ids::ProfileRevision::parse_hex(&revision)
            .expect("status exposes the scoped token")
            .as_bytes()
    );
    assert_eq!(record.mode, "windows_usvfs");

    // Reopening again must not duplicate or re-run capture.
    drop(workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    workspace.set_usvfs_artifacts(artifacts());
    let cleaned = wait_cleanup(&mut workspace, &launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    assert_eq!(
        fs::read(app.join("profiles/1/output/Data/identity.txt")).unwrap(),
        b"A\n"
    );
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn launch_refuses_a_profile_selection_change_after_preview() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let a = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    fixture.workspace.set_usvfs_artifacts(artifacts());
    let preview = fixture.preview(&a, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    assert_eq!(preview["profileId"], json!("1"));

    // A byte-identical copy is still a different profile: selecting it after
    // Preview is a stale launch.
    let copied = expect_ok(fixture.send(
        "copy_profile",
        json!({ "profileId": "1", "name": "Byte-identical" }),
    ));
    let copy_id = copied["profile"]["id"].as_str().unwrap().to_owned();
    assert_ne!(copy_id, "1");
    expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": a, "profileId": copy_id }),
    ));

    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "the reviewed profile's view was not prepared"
    );
}

fn wait_cleanup(workspace: &mut Workspace, launch_id: &str) -> Value {
    for _ in 0..400 {
        let status = expect_ok(
            workspace.dispatch(
                serde_json::from_value(
                    json!({ "op": "launch_cleanup", "args": { "launchId": launch_id } }),
                )
                .unwrap(),
            ),
        );
        if status["cleanup"]["state"] == json!("complete") {
            return status;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    panic!("cleanup never completed for launch {launch_id}");
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn uncertain_spawn_is_not_replayed() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "sentinel");
    let launch_id = fixture.preview(&installation, &revision)["launchId"]
        .as_str()
        .unwrap()
        .to_owned();

    // The crash window: the prepared view and the durable reservation exist,
    // but there is no spawn receipt and no pid.
    fs::create_dir_all(fixture.view_root(&launch_id).join("root")).unwrap();
    fs::write(
        fixture.view_root(&launch_id).join("root/sentinel"),
        b"kept\n",
    )
    .unwrap();
    PrivateViewStore::open(&fixture.app)
        .unwrap()
        .mark_spawning(id_of(&launch_id))
        .unwrap();
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&fixture.app).unwrap();
    workspace.set_usvfs_artifacts(artifacts());
    let error = expect_error(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_apply", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(error["code"], json!("LaunchFailed"), "{error}");
    let status = expect_ok(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_status", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(status["launch"]["state"], json!("failed"));
    assert_eq!(status["launch"]["pid"], Value::Null);
    let cleaned = expect_ok(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_cleanup", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(cleaned["cleanup"]["state"], json!("blocked"));
    assert!(
        !fixture.a.game.join("sentinel.txt").exists(),
        "an uncertain spawn is never replayed"
    );
    assert!(
        fixture.app.join("views").join(&launch_id).exists(),
        "uncertain ownership is preserved, not deleted"
    );
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn private_launch_refuses_physical_root() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "sentinel");

    let pending = pending_deploy(&fixture.app);
    let error = expect_error(fixture.preview_envelope(&installation, &revision));
    assert_eq!(error["code"], json!("Busy"), "{error}");
    cancel_pending(&fixture.app, pending);

    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    let pending = pending_deploy(&fixture.app);
    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("Busy"), "{error}");
    let status = fixture.status(&launch_id);
    assert_eq!(status["launch"]["state"], json!("prepared"));
    assert_eq!(status["launch"]["pid"], Value::Null);
    assert!(
        !fixture.view_root(&launch_id).join("root").exists(),
        "no view was prepared while a physical plan owns the root"
    );
    assert!(!fixture.a.game.join("sentinel.txt").exists());
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let selected = journal.selected_installation().unwrap().unwrap();
    let state = journal.root_state(&selected.data).unwrap();
    assert_eq!(state.pending.map(|id| id.get()), Some(pending));

    // The launch is still discardable because no spawn was attempted.
    let discarded = expect_ok(fixture.send("launch_discard", json!({ "launchId": launch_id })));
    assert_eq!(discarded["discarded"], json!(true));
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn private_launch_refuses_foreign_marker() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    fixture.install_child();
    proof_environment(&fixture, "sentinel");
    let foreign = fixture.temp.path().join("app-foreign");
    let catalog = Catalog::open(&foreign).unwrap();
    let owner = marduk_platform::bind_installation(&fixture.a.game, &LAYOUT)
        .unwrap()
        .claim_deployment(catalog.id(), &foreign)
        .unwrap();
    assert_eq!(owner, DeploymentOwner::Owned(foreign.clone()));
    let error = expect_error(fixture.preview_envelope(&installation, &revision));
    assert_eq!(error["code"], json!("ActiveDeployment"), "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains(foreign.to_str().unwrap()),
        "the refusal names the owner: {error}"
    );
    assert!(!fixture.a.game.join("sentinel.txt").exists());
    let marker = fixture.a.game.join(DEPLOYMENT_MARKER);
    assert!(marker.is_file(), "a foreign marker stays in place");
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn launch_never_falls_back_to_unvirtualized() {
    let _serial = serial();
    // A preparation failure after the review: the library payload is gone. The
    // child is never started.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, installed) = fixture.import_and_order();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let launch_id = fixture.preview(&installation, &revision)["launchId"]
            .as_str()
            .unwrap()
            .to_owned();
        fs::remove_file(
            fixture
                .app
                .join("mods")
                .join(installed.to_string())
                .join("textures/winner.dds"),
        )
        .unwrap();
        let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
        assert!(
            matches!(error["code"].as_str(), Some("StalePlan") | Some("Io")),
            "preparation failed with a typed code: {error}"
        );
        let record = PrivateViewStore::open(&fixture.app)
            .unwrap()
            .get(id_of(&launch_id))
            .unwrap()
            .unwrap();
        assert_eq!(record.pid, None);
        assert!(!fixture.a.game.join("sentinel.txt").exists());
    }
    // The view root cannot be pinned after the review: the prepared bind fails
    // and the command is never built.
    {
        let (mut fixture, installation) = named_fixture("blocked-view");
        let revision = fixture.token();
        fixture.install_child();
        proof_environment(&fixture, "sentinel");
        let launch_id = fixture.preview(&installation, &revision)["launchId"]
            .as_str()
            .unwrap()
            .to_owned();
        fs::create_dir_all(fixture.app.join("views")).unwrap();
        fs::write(fixture.app.join("views").join(&launch_id), b"occupied\n").unwrap();
        let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
        assert_eq!(error["code"], json!("InvalidPath"), "{error}");
        assert!(!fixture.a.game.join("sentinel.txt").exists());
        let record = PrivateViewStore::open(&fixture.app)
            .unwrap()
            .get(id_of(&launch_id))
            .unwrap()
            .unwrap();
        assert_eq!(record.pid, None);
        assert!(record.runtime_hash.is_some());
    }
    clear_proof_environment();
}

#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn attach_gate_refuses_a_child_the_runtime_never_registers() {
    let _serial = serial();
    let fixture = Fixture::new();
    let scratch = fixture.temp.path().join("gate");
    let install = scratch.join("install");
    fs::create_dir_all(install.join("Data")).unwrap();
    let view = scratch.join("view");
    fs::create_dir_all(&view).unwrap();
    let child = install_child(&fixture);
    proof_environment(&fixture, "sentinel");
    let runtime = usvfs::Runtime::open(&artifacts(), None).unwrap();

    // The pinned runtime patches the entry point of a suspended child so the
    // injected stub loads the hook, registers the pid, and only then jumps to
    // the real entry point. A child the runtime is told not to inject never
    // registers; the connector must refuse it instead of recording a launch.
    let mut session = runtime.create("marduk-proof-no-attach").unwrap();
    session.map_directory(&view, &install.join("Data")).unwrap();
    session.blacklist_proof(&child).unwrap();
    let error = session
        .spawn_proof(&child, &[], &install)
        .expect_err("a child that never registers is refused");
    assert_eq!(error, usvfs::ViewError::SpawnRefused);
    session.clear_blacklist_proof();
    drop(session);

    // A live child that never registers is terminated at the deadline and
    // refused, never reported as a successful spawn.
    let mut session = runtime.create("marduk-proof-live-no-attach").unwrap();
    session.map_directory(&view, &install.join("Data")).unwrap();
    session
        .blacklist_proof(Path::new(r"C:\Windows\System32\ping.exe"))
        .unwrap();
    let started = Instant::now();
    let error = session
        .spawn_proof(
            Path::new(r"C:\Windows\System32\ping.exe"),
            &["-n", "60", "127.0.0.1"],
            &install,
        )
        .expect_err("an unregistered child is never accepted");
    assert_eq!(error, usvfs::ViewError::SpawnRefused);
    assert!(
        started.elapsed() >= Duration::from_secs(9),
        "the controller waited for the registration deadline before refusing"
    );
    session.clear_blacklist_proof();
    drop(session);

    // A normal child registers, so its very first file write resolves through
    // the view; the child outlives the registration poll by a second.
    let mut session = runtime.create("marduk-proof-gated-cmd").unwrap();
    session.map_directory(&view, &install.join("Data")).unwrap();
    let pid = session
        .spawn_proof(
            Path::new(r"C:\Windows\System32\cmd.exe"),
            &[
                "/d",
                "/s",
                "/c",
                "echo fast>Data\\fast.txt&ping -n 2 127.0.0.1 >nul",
            ],
            &install,
        )
        .unwrap();
    wait_process(pid);
    drop(session);
    assert_eq!(
        fs::read_to_string(view.join("fast.txt")).unwrap(),
        "fast\r\n"
    );
    assert!(
        !install.join("Data/fast.txt").exists(),
        "the clean installation never saw the first write"
    );
    clear_proof_environment();
}

/// A spawned record whose exit was never observed is not permission to delete
/// the view: the pid is gone, no participants remain, and no exit evidence was
/// recorded, so cleanup stays blocked and the tree is preserved.
#[test]
#[ignore = "requires the packaged USVFS runtime"]
fn cut_before_exit_observation_blocks_cleanup() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let launch_id = fixture.preview(&installation, &revision)["launchId"]
        .as_str()
        .unwrap()
        .to_owned();
    let view_root = fixture.view_root(&launch_id);
    fs::create_dir_all(view_root.join("root")).unwrap();
    fs::write(view_root.join("root/sentinel"), b"kept\n").unwrap();

    // The durable state a client cut leaves: a spawn receipt, a pid this client
    // never held a handle for, no recorded exit, and no participants. Reading
    // the instance the record names proves the empty participant set, so the
    // only reason to block is the missing exit evidence.
    let missing = u32::MAX - 1;
    let mut store = PrivateViewStore::open(&fixture.app).unwrap();
    store.mark_prepared(id_of(&launch_id), &[]).unwrap();
    store.mark_spawning(id_of(&launch_id)).unwrap();
    store
        .mark_spawned(id_of(&launch_id), missing, missing, "0")
        .unwrap();
    drop(store);

    let status = fixture.status(&launch_id);
    assert_eq!(status["launch"]["state"], json!("exited"), "{status}");
    assert_eq!(status["cleanup"]["state"], json!("blocked"), "{status}");
    assert_eq!(
        status["cleanup"]["reason"],
        json!("exit_unobserved"),
        "{status}"
    );
    assert!(
        view_root.join("root/sentinel").is_file(),
        "an unproven exit never deletes the view"
    );
    let cleaned = fixture.cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("blocked"), "{cleaned}");
    assert_eq!(
        cleaned["cleanup"]["reason"],
        json!("exit_unobserved"),
        "{cleaned}"
    );
    assert!(view_root.exists());
}

#[test]
fn launch_codes_are_stable_strings() {
    assert_eq!(Code::LaunchFailed.as_str(), "LaunchFailed");
    assert_eq!(
        serde_json::to_value(Code::LaunchFailed).unwrap(),
        json!("LaunchFailed")
    );
}
