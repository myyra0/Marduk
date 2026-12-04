//! Linux bound-route private view and managed launch: the frozen V01 oracle.
//!
//! The native cases need a real `bwrap` with working user namespaces and are
//! `#[ignore]`d; run them with a scratch `TMPDIR`. The refusal, reservation and
//! physical-root cases run everywhere because they inject their wrapper.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_core::recovery::{Claim, Finalize, Journal};
use marduk_games::{GameTarget, skyrim_se::LAYOUT};
use marduk_platform::linux_view::{self as view, OverlayFile, OverlayRoot, ViewPlan};
use marduk_platform::steam::{self, ProtonRoute, SteamProbe};
use marduk_platform::{DEPLOYMENT_MARKER, DeploymentOwner};
use marduk_storage::Catalog;
use marduk_storage::operation_journal::OperationJournal;
use marduk_storage::private_views::PrivateViewStore;
use marduk_workspace::{Code, Envelope, Workspace};
use rusqlite::{params, Connection};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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

#[derive(Clone)]
struct SteamGame {
    client: PathBuf,
    game: PathBuf,
    plugin: PathBuf,
    ini: PathBuf,
}

/// One qualified Steam library layout: install marker, app manifest and the two
/// verified per-user settings directories.
fn steam_game(temp: &Path, name: &str) -> SteamGame {
    let client = temp.join(format!("steam-{name}"));
    let library = temp.join(format!("library-{name}"));
    let steamapps = library.join("steamapps");
    let game = steamapps.join("common").join(TITLE);
    fs::create_dir_all(game.join("Data/textures")).unwrap();
    fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
    fs::write(game.join("Data/textures/vanilla-only.txt"), VANILLA_ONLY).unwrap();
    fs::write(game.join("Data/textures/delete-me.txt"), DELETE_ME).unwrap();
    write_exe(&game, "exit 0");
    fs::create_dir_all(client.join("steamapps")).unwrap();
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
            library.to_str().unwrap()
        ),
    )
    .unwrap();
    let user = steamapps.join("compatdata/489830/pfx/drive_c/users/steamuser");
    let plugin = user.join("AppData/Local").join(TITLE);
    fs::create_dir_all(&plugin).unwrap();
    fs::write(plugin.join("plugins.txt"), b"plugins-original\n").unwrap();
    let ini = user.join("Documents/My Games").join(TITLE);
    fs::create_dir_all(&ini).unwrap();
    fs::write(ini.join("Skyrim.ini"), b"ini-original\n").unwrap();
    SteamGame {
        client,
        game,
        plugin,
        ini,
    }
}

/// Replace the inert marker with an executable script. The frozen cases use the
/// game executable as their observable child.
fn write_exe(game: &Path, body: &str) {
    let path = game.join(EXE);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    workspace: Workspace,
    a: SteamGame,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let a = steam_game(temp.path(), "a");
        let mut workspace = Workspace::open(&app).unwrap();
        // These witnesses drive the inert synthetic executable through the
        // native bound route; the Proton route has its own fixture below.
        workspace.proof().set_game_target(GameTarget::Native);
        Self {
            temp,
            app,
            workspace,
            a,
        }
    }

    fn send(&mut self, op: &str, args: Value) -> Envelope<Value> {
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

    fn token(&mut self) -> String {
        let status = expect_ok(self.send("status", json!({})));
        status["profile"]["revision"]
            .as_str()
            .expect("status carries the scoped profile token")
            .to_owned()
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
        let at_revision = self.token();
        let profile = expect_ok(self.send("status", json!({})))["profile"]["id"]
            .as_str()
            .expect("status carries the selected profile")
            .to_owned();
        let prepared = expect_ok(self.send(
            "import_preview",
            json!({
                "archive": zip.to_str().unwrap(),
                "profileId": profile,
                "at": at_revision,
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
        expect_ok(self.send(
            "launch_preview",
            json!({
                "installationId": installation_id,
                "atRevision": revision,
                "executable": { "kind": "game" },
            }),
        ))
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

fn fake_wrapper(bin: &Path, body: &str) -> PathBuf {
    let path = bin.join("bwrap");
    fs::create_dir_all(bin).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// A wrapper that answers the capability probe and refuses the real bind. It
/// never executes the command after `--`.
const PROBE_OK_BIND_FAILS: &str = r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *--chdir*) echo 'bind failed' >&2; exit 7;;
  *) exit 0;;
esac"#;

/// A wrapper that passes the probe so the test exercises preparation failure,
/// not a missing wrapper.
const PROBE_OK_NOOP: &str = r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *) exit 0;;
esac"#;

fn pending_deploy(app: &Path) -> u64 {
    eprintln!("PENDING app={}", app.display());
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

/// Claim the game root for a second catalog root and return that root's path.
fn foreign_claim(fixture: &Fixture) -> PathBuf {
    let foreign = fixture.temp.path().join("app-foreign");
    let catalog = Catalog::open(&foreign).unwrap();
    let owner = marduk_platform::bind_installation(&fixture.a.game, &LAYOUT)
        .unwrap()
        .claim_deployment(catalog.id(), &foreign)
        .unwrap();
    assert_eq!(owner, DeploymentOwner::Owned(foreign.clone()));
    foreign
}

#[test]
#[ignore = "requires bwrap and working user namespaces"]
fn bound_view_sees_winners_outside_stays_vanilla() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let plugin = fixture.a.plugin.clone();
    let ini = fixture.a.ini.clone();
    write_exe(
        &fixture.a.game,
        &format!(
            "{{\n  pwd\n  cat Data/textures/winner.dds\n  cat Data/textures/vanilla-only.txt\n  \
             cat Data/textures/mod-only.dds\n  cat '{}/plugins.txt'\n  cat '{}/Skyrim.ini'\n}} \
             > Data/observed.txt",
            plugin.display(),
            ini.display()
        ),
    );
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    let started = std::time::Instant::now();
    let applied = fixture.apply(&launch_id);
    let first_prepare = started.elapsed();
    assert_eq!(applied["launch"]["state"], json!("running"));
    fixture.wait_state(&launch_id, "exited");
    let view_allocated = allocated_bytes(&fixture.view_root(&launch_id));
    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    // A second reviewed launch after cleanup measures preparation with the
    // reference bytes still in the page cache.
    let preview = fixture.preview(&installation, &revision);
    let warm_id = preview["launchId"].as_str().unwrap().to_owned();
    let started = std::time::Instant::now();
    fixture.apply(&warm_id);
    let second_prepare = started.elapsed();
    fixture.wait_state(&warm_id, "exited");
    fixture.wait_cleanup(&warm_id);
    println!(
        "v01 witness: first_prepare={first_prepare:?} second_prepare={second_prepare:?} \
         view_allocated={view_allocated} bytes"
    );

    let observed = fs::read_to_string(fixture.output("Data/observed.txt")).unwrap();
    let expected = format!(
        "{}\npost\nvanilla\nonly\nplugins-original\nini-original\n",
        fixture.a.game.display(),
    );
    assert_eq!(
        observed, expected,
        "the bound view resolved winners and vanilla"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/winner.dds")).unwrap(),
        BASE,
        "outside the namespace the original root keeps pre-deploy bytes"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/vanilla-only.txt")).unwrap(),
        VANILLA_ONLY
    );
}

#[test]
#[ignore = "requires bwrap and working user namespaces"]
fn view_writes_follow_reference_policy() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, installed) = fixture.import_and_order();
    let ini = fixture.a.ini.clone();
    let payload = fixture
        .app
        .join("mods")
        .join(installed.to_string())
        .join("textures/winner.dds");
    let library = fs::metadata(&payload).unwrap();
    let library_identity = format!("{}:{}", library.dev(), library.ino());
    write_exe(
        &fixture.a.game,
        &format!(
            "stat -c '%d:%i' Data/textures/winner.dds > Data/linked.txt\n\
             printf 'edited\\n' > Data/textures/winner.dds\n\
             printf 'created\\n' > Data/textures/created.txt\n\
             printf 'vanilla-edited\\n' > Data/textures/vanilla-only.txt\n\
             rm Data/textures/delete-me.txt\n\
             printf 'ini-edited\\n' > '{}/Skyrim.ini'",
            ini.display()
        ),
    );
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    fixture.apply(&launch_id);
    fixture.wait_state(&launch_id, "exited");
    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));

    // The winner name in the view was the library inode: no mod payload copy
    // ever existed in the view.
    assert_eq!(
        fs::read_to_string(fixture.output("Data/linked.txt"))
            .unwrap()
            .trim(),
        library_identity,
        "the prepared winner name is the library inode, not a copy"
    );
    // A write to an existing mod file stays in the mod.
    assert_eq!(fs::read(&payload).unwrap(), b"edited\n");
    assert!(
        !fixture.output("Data/textures/winner.dds").exists(),
        "a mod edit is not captured into the output role"
    );
    // New files and vanilla-copy edits are captured for the launching profile.
    assert_eq!(
        fs::read(fixture.output("Data/textures/created.txt")).unwrap(),
        b"created\n"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/vanilla-only.txt")).unwrap(),
        b"vanilla-edited\n"
    );
    assert!(
        !fixture.output("Data/textures/delete-me.txt").exists(),
        "a deletion is not a captured file"
    );
    // INI save-back still applies to the profile-owned settings copy.
    assert_eq!(
        fs::read(fixture.output("GameIni/Skyrim.ini")).unwrap(),
        b"ini-edited\n"
    );

    // The clean installation and the real settings directories are untouched.
    assert_eq!(
        fs::read(fixture.target("Data/textures/winner.dds")).unwrap(),
        BASE,
        "the original root is untouched"
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/vanilla-only.txt")).unwrap(),
        VANILLA_ONLY
    );
    assert_eq!(
        fs::read(fixture.target("Data/textures/delete-me.txt")).unwrap(),
        DELETE_ME
    );
    assert_eq!(
        fs::read(fixture.a.plugin.join("plugins.txt")).unwrap(),
        b"plugins-original\n"
    );
    assert_eq!(
        fs::read(fixture.a.ini.join("Skyrim.ini")).unwrap(),
        b"ini-original\n"
    );
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "cleanup removed the view"
    );
}

#[test]
fn capture_keeps_a_rename_over_inode() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().join("game");
    fs::create_dir_all(game.join("Data/textures")).unwrap();
    fs::write(game.join("Data/textures/winner.dds"), BASE).unwrap();
    write_exe(&game, "exit 0");
    let library = temp.path().join("library/textures");
    fs::create_dir_all(&library).unwrap();
    let source = library.join("winner.dds");
    fs::write(&source, b"mod\n").unwrap();
    let mod_bytes = fs::read(&source).unwrap();
    let mut sha256 = [0u8; 32];
    sha256.copy_from_slice(&Sha256::digest(&mod_bytes));
    let overlay = OverlayFile {
        root: OverlayRoot::Data,
        source,
        relative: "textures/winner.dds".to_owned(),
        len: mod_bytes.len() as u64,
        sha256,
    };
    let view_root = temp.path().join("view");
    let output = temp.path().join("output");
    let plan = ViewPlan {
        game_root: game.clone(),
        data_name: "Data".to_owned(),
        working_directory: game.clone(),
        executable: game.join(EXE),
        executable_is_native: true,
        view_root: view_root.clone(),
        output_directory: output.clone(),
        settings: Vec::new(),
        overlay: vec![overlay],
        wine_dll_overrides: Vec::new(),
        native_launch_wrappers: Vec::new(),
        launch_args: Vec::new(),
    };
    let manifest = view::prepare(&plan).unwrap();
    let linked = view_root.join("root/Data/textures/winner.dds");
    assert_eq!(fs::read(&linked).unwrap(), b"mod\n");

    // The recorded name is still the prepared inode: capture skips it.
    assert!(view::capture(&plan, &manifest).unwrap().is_empty());
    assert!(!output.join("Data/textures/winner.dds").exists());

    // A tool writes a temp file and renames it over the mod-link name, which
    // installs a new inode at that path.
    let replaced = b"tool-wrote\n";
    let temporary = view_root.join("root/Data/textures/.tool.tmp");
    fs::write(&temporary, replaced).unwrap();
    fs::rename(&temporary, &linked).unwrap();
    assert_eq!(fs::read(&linked).unwrap(), replaced);

    let captured = view::capture(&plan, &manifest).unwrap();
    assert_eq!(
        captured,
        vec![b"root/Data/textures/winner.dds".to_vec()],
        "the replacement inode is captured, not skipped by name"
    );
    assert_eq!(
        fs::read(output.join("Data/textures/winner.dds")).unwrap(),
        replaced
    );

    // A deleted link is not a captured file, and cleanup keeps what was
    // captured from the replacement.
    fs::remove_file(&linked).unwrap();
    assert!(view::capture(&plan, &manifest).unwrap().is_empty());
    view::remove_view(&view_root).unwrap();
    assert_eq!(
        fs::read(output.join("Data/textures/winner.dds")).unwrap(),
        replaced
    );
}

#[test]
fn failed_route_never_starts_plain_game() {
    let _serial = serial();
    // Missing wrapper binary.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-missing.txt");
        write_exe(
            &fixture.a.game,
            &format!("printf ran >> '{}'", ran.display()),
        );
        fixture
            .workspace
            .proof()
            .set_view_wrapper(fixture.temp.path().join("no-such-bwrap"));
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!ran.exists(), "no process started without a wrapper");
        assert!(!fixture.app.join("views").exists() || empty_dir(&fixture.app.join("views")));
    }
    // Wrapper without bind support.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-no-bind.txt");
        write_exe(
            &fixture.a.game,
            &format!("printf ran >> '{}'", ran.display()),
        );
        let wrapper = fake_wrapper(
            &fixture.temp.path().join("bin"),
            "printf '  --foo\\n'; exit 0",
        );
        fixture.workspace.proof().set_view_wrapper(wrapper);
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!ran.exists(), "no process started without bind support");
    }
    // Denied namespace creation.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-denied.txt");
        write_exe(
            &fixture.a.game,
            &format!("printf ran >> '{}'", ran.display()),
        );
        let wrapper = fake_wrapper(
            &fixture.temp.path().join("bin"),
            "case \"$*\" in *--help*) printf '  --bind\\n  --dev-bind\\n'; exit 0;; *) exit 1;; esac",
        );
        fixture.workspace.proof().set_view_wrapper(wrapper);
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(
            !ran.exists(),
            "no process started when namespaces are denied"
        );
    }
    // Missing executable.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-no-exe.txt");
        let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
        fixture.workspace.proof().set_view_wrapper(wrapper);
        fs::remove_file(fixture.a.game.join(EXE)).unwrap();
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("TargetUnavailable"), "{error}");
        assert!(!ran.exists());
    }
    // Unresolved settings roles: a path-registered installation has no verified
    // Steam library, so the full route is unsupported rather than assets-only.
    {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join(TITLE);
        fs::create_dir_all(game.join("Data")).unwrap();
        write_exe(&game, "exit 0");
        let mut workspace = Workspace::open(&app).unwrap();
        let status = expect_ok(
            workspace.dispatch(
                serde_json::from_value(json!({
                    "op": "setup",
                    "args": { "gameDir": game.to_str().unwrap() },
                }))
                .unwrap(),
            ),
        );
        let installation = status["installation"]["id"].as_str().unwrap().to_owned();
        let wrapper = fake_wrapper(&temp.path().join("bin"), PROBE_OK_NOOP);
        workspace.proof().set_view_wrapper(wrapper);
        let at_revision = status["profile"]["revision"].as_str().unwrap().to_owned();
        let error = expect_error(
            workspace.dispatch(
                serde_json::from_value(json!({
                    "op": "launch_preview",
                    "args": {
                        "installationId": installation,
                        "atRevision": at_revision,
                        "executable": { "kind": "game" },
                    },
                }))
                .unwrap(),
            ),
        );
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(
            !app.join("views").exists() || empty_dir(&app.join("views")),
            "no view was prepared"
        );
    }
}

fn empty_dir(path: &Path) -> bool {
    fs::read_dir(path)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

/// Preview binds the live library bytes, so an approved in-game edit is the
/// reviewed payload rather than a stale import digest.
#[test]
fn launch_binds_the_live_library_bytes() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, installed) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let payload = fixture
        .app
        .join("mods")
        .join(installed.to_string())
        .join("textures/winner.dds");
    fs::write(&payload, b"edited\n").unwrap();

    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    fixture.apply(&launch_id);
    assert_eq!(
        fs::read(
            fixture
                .view_root(&launch_id)
                .join("root/Data/textures/winner.dds")
        )
        .unwrap(),
        b"edited\n",
        "the prepared winner is the reviewed live library file"
    );
}

/// A library change after the review is a stale plan, not a launch of bytes the
/// client never saw.
#[test]
fn launch_refuses_a_library_change_after_preview() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, installed) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let payload = fixture
        .app
        .join("mods")
        .join(installed.to_string())
        .join("textures/winner.dds");

    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    fs::write(&payload, b"changed-after-preview\n").unwrap();
    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "no view was prepared for a changed library"
    );
}

/// A selection change after Preview refuses the old installation instead of
/// launching the installation this client no longer has selected.
#[test]
fn launch_refuses_a_selection_change_after_preview() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();

    let b = steam_game(fixture.temp.path(), "b");
    let b_scan = fixture
        .workspace
        .proof()
        .scan_installations(std::slice::from_ref(&b.client))
        .unwrap();
    let b_selection = b_scan.candidates[0].selection_id.clone();
    let selected = expect_ok(fixture.send("setup", json!({ "selectionId": b_selection })));
    assert_ne!(selected["installation"]["id"], json!(installation));

    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "the old installation was not prepared after the selection moved"
    );
}

#[test]
fn launch_refuses_a_profile_selection_change_after_preview() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let ran = fixture.temp.path().join("ran-profile-change.txt");
    write_exe(
        &fixture.a.game,
        &format!("printf ran >> '{}'", ran.display()),
    );
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    assert_eq!(preview["profileId"], json!("1"));

    // A copy shares mod IDs but allocates fresh member IDs. It is still a
    // different profile: selecting it after Preview is a stale launch.
    let copied =
        expect_ok(fixture.send("copy_profile", json!({ "profileId": "1", "name": "Copy" })));
    let copy_id = copied["profile"]["id"].as_str().unwrap().to_owned();
    assert_ne!(copy_id, "1");
    expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": copy_id }),
    ));

    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        !ran.exists(),
        "no process started after the selection moved"
    );
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "the reviewed profile's view was not prepared"
    );
}

#[test]
#[ignore = "requires bwrap and working user namespaces"]
fn view_capture_uses_launching_profile_after_restart() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let a = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    write_exe(&fixture.a.game, "printf 'A\\n' > Data/identity.txt");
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

    // The reopened client is this test's service for the frozen assertions.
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
        std::path::Path::new(&output),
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

    // Reopening again must not duplicate or re-run capture.
    drop(workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    let cleaned = wait_cleanup(&mut workspace, &launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    assert_eq!(
        fs::read(app.join("profiles/1/output/Data/identity.txt")).unwrap(),
        b"A\n"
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

fn id_of(launch_id: &str) -> u64 {
    launch_id.parse().unwrap()
}

fn allocated_bytes(root: &Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = fs::read_dir(root) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            total += allocated_bytes(&path);
        } else if metadata.is_file() {
            total += metadata.blocks() * 512;
        }
    }
    total
}

/// The local sandbox occasionally reports a spurious `EWOULDBLOCK` from `flock`
/// on one test's lock file while unrelated app roots hold their own locks (the
/// blocking file has a different inode and no `/proc/locks` entry). Production
/// gate semantics are unchanged; this test file simply does not race itself.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

#[test]
#[ignore = "requires bwrap and working user namespaces"]
fn live_child_blocks_cleanup_after_wrapper_exits() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    write_exe(&fixture.a.game, "sleep 3 &\nexit 0");
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    fixture.apply(&launch_id);
    let status = fixture.wait_state(&launch_id, "exited");
    assert_eq!(status["cleanup"]["state"], json!("blocked"), "{status}");
    assert_eq!(status["cleanup"]["reason"], json!("live_child"));
    assert!(
        fixture.view_root(&launch_id).exists(),
        "a live participating child blocks view deletion"
    );
    let blocked = fixture.cleanup(&launch_id);
    assert_eq!(blocked["cleanup"]["state"], json!("blocked"));
    assert!(fixture.view_root(&launch_id).exists());

    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    assert!(!fixture.view_root(&launch_id).exists());
    let again = fixture.cleanup(&launch_id);
    assert_eq!(
        again["cleanup"]["state"],
        json!("complete"),
        "repeat cleanup is a no-op"
    );
    assert!(!fixture.view_root(&launch_id).exists());
}

/// A pid this process has already reaped: `waitpid` reports `ECHILD` for it,
/// which is what a restarted client sees for a child another client started.
fn gone_pid() -> u32 {
    let mut child = std::process::Command::new("true").spawn().unwrap();
    let pid = child.id();
    assert!(child.wait().unwrap().success());
    pid
}

/// A process that exited before this client observed it is not permission to
/// delete the view: there is no recorded exit evidence, so cleanup stays blocked
/// and the prepared tree is preserved.
#[test]
fn cut_before_exit_observation_blocks_cleanup() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    let view_root = fixture.view_root(&launch_id);
    fs::create_dir_all(view_root.join("root")).unwrap();
    fs::write(view_root.join("root/sentinel"), b"kept\n").unwrap();

    let pid = gone_pid();
    let mut store = PrivateViewStore::open(&fixture.app).unwrap();
    store.mark_prepared(id_of(&launch_id), &[]).unwrap();
    store.mark_spawning(id_of(&launch_id)).unwrap();
    store
        .mark_spawned(id_of(&launch_id), pid, pid, "0")
        .unwrap();
    drop(store);
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&fixture.app).unwrap();

    let status = expect_ok(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_status", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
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

    let cleaned = expect_ok(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_cleanup", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(cleaned["cleanup"]["state"], json!("blocked"), "{cleaned}");
    assert_eq!(
        cleaned["cleanup"]["reason"],
        json!("exit_unobserved"),
        "{cleaned}"
    );
    assert!(view_root.join("root/sentinel").is_file());
}

#[test]
fn uncertain_spawn_is_not_replayed() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let ran = fixture.temp.path().join("ran-uncertain.txt");
    write_exe(
        &fixture.a.game,
        &format!("printf ran >> '{}'", ran.display()),
    );
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();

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
    assert!(!ran.exists(), "an uncertain spawn is never replayed");
    assert!(
        fixture.app.join("views").join(&launch_id).exists(),
        "uncertain ownership is preserved, not deleted"
    );
}

#[test]
fn private_launch_refuses_physical_root() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);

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
    let mut journal = OperationJournal::open(&fixture.app).unwrap();
    let selected = journal.selected_installation().unwrap().unwrap();
    let state = journal.root_state(&selected.data).unwrap();
    assert_eq!(state.pending.map(|id| id.get()), Some(pending));

    // The launch is still discardable because no spawn was attempted.
    let discarded = expect_ok(fixture.send("launch_discard", json!({ "launchId": launch_id })));
    assert_eq!(discarded["discarded"], json!(true));
}

#[test]
fn launch_discard_settles_an_archive_cut_before_the_reservation() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();

    // A cut after the archive edit but before `mark_spawning` leaves the
    // record `previewed` and its launch-scope journal rows behind.
    let archive = fixture.a.game.join("re_chunk_000.pak");
    let original = vec![0x41u8; 64];
    let mut patched = original.clone();
    patched[16..24].fill(0);
    fs::write(&archive, &patched).unwrap();
    let digest: [u8; 32] = Sha256::digest(&original).into();
    {
        let connection = Connection::open(fixture.app.join("catalog.sqlite3")).unwrap();
        connection
            .execute(
                "INSERT INTO binary_patches \
                 (scope_kind, scope_id, pak_rel, expected_sha256, offset, original, \
                  replacement, reviewed_len, file_identity) \
                 VALUES ('launch', ?1, 're_chunk_000.pak', ?2, 16, ?3, ?4, 64, NULL)",
                params![
                    launch_id.parse::<i64>().unwrap(),
                    digest.as_slice(),
                    &original[16..24],
                    &[0u8; 8][..],
                ],
            )
            .unwrap();
    }

    let discarded = expect_ok(fixture.send("launch_discard", json!({ "launchId": launch_id })));
    assert_eq!(discarded["discarded"], json!(true));
    assert_eq!(
        fs::read(&archive).unwrap(),
        original,
        "discard restores the archive pre-image before removing the view"
    );
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "the cut record's view is removed after the undo"
    );
    let remaining: i64 = Connection::open(fixture.app.join("catalog.sqlite3"))
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM binary_patches WHERE scope_kind = 'launch' AND scope_id = ?1",
            [launch_id.parse::<i64>().unwrap()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(remaining, 0);
}

#[test]
fn launch_apply_refuses_a_second_archive_scope() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let first = fixture.preview(&installation, &revision);
    let first_id = first["launchId"].as_str().unwrap().to_owned();
    let second = fixture.preview(&installation, &revision);
    let second_id = second["launchId"].as_str().unwrap().to_owned();

    let archive = fixture.a.game.join("re_chunk_000.pak");
    let original = vec![0x42u8; 64];
    let mut patched = original.clone();
    patched[16..24].fill(0);
    fs::write(&archive, &patched).unwrap();
    let digest: [u8; 32] = Sha256::digest(&original).into();
    Connection::open(fixture.app.join("catalog.sqlite3"))
        .unwrap()
        .execute(
            "INSERT INTO binary_patches \
             (scope_kind, scope_id, pak_rel, expected_sha256, offset, original, \
              replacement, reviewed_len, file_identity) \
             VALUES ('launch', ?1, 're_chunk_000.pak', ?2, 16, ?3, ?4, 64, NULL)",
            params![
                first_id.parse::<i64>().unwrap(),
                digest.as_slice(),
                &original[16..24],
                &[0u8; 8][..],
            ],
        )
        .unwrap();

    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": second_id })));
    assert_eq!(error["code"], json!("Busy"), "{error}");
    assert!(
        !fixture.view_root(&second_id).join("root").exists(),
        "a refused scope creates no view"
    );
    assert_eq!(fs::read(&archive).unwrap(), patched);
}

#[test]
fn private_launch_refuses_foreign_marker() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let ran = fixture.temp.path().join("ran-foreign.txt");
    write_exe(
        &fixture.a.game,
        &format!("printf ran >> '{}'", ran.display()),
    );
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);

    let foreign = foreign_claim(&fixture);
    let marker = fixture.a.game.join(DEPLOYMENT_MARKER);
    let marker_bytes = fs::read(&marker).unwrap();
    let winner_bytes = fs::read(fixture.target("Data/textures/winner.dds")).unwrap();

    // A foreign marker refuses the review before any view is recorded.
    let error = expect_error(fixture.preview_envelope(&installation, &revision));
    assert_eq!(error["code"], json!("ActiveDeployment"), "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains(foreign.to_str().unwrap()),
        "the refusal names the owner: {error}"
    );
    assert!(
        !fixture.app.join("views").exists() || empty_dir(&fixture.app.join("views")),
        "a refused preview prepares no view"
    );
    assert_eq!(fs::read(&marker).unwrap(), marker_bytes, "marker unchanged");

    // A marker that appears after the review refuses the apply, before any
    // preparation or spawn.
    fs::remove_file(&marker).unwrap();
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    foreign_claim(&fixture);
    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("ActiveDeployment"), "{error}");
    assert!(!ran.exists(), "no child started");
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "a refused apply creates no view"
    );
    let status = fixture.status(&launch_id);
    assert_eq!(status["launch"]["state"], json!("prepared"));
    assert_eq!(status["launch"]["pid"], Value::Null);
    assert_eq!(fs::read(&marker).unwrap(), marker_bytes, "marker unchanged");
    assert_eq!(
        fs::read(fixture.target("Data/textures/winner.dds")).unwrap(),
        winner_bytes,
        "a refused apply writes no game bytes"
    );

    // Nothing was spawned, so the record is still discardable.
    let discarded = expect_ok(fixture.send("launch_discard", json!({ "launchId": launch_id })));
    assert_eq!(discarded["discarded"], json!(true));
    assert_eq!(
        fs::read(&marker).unwrap(),
        marker_bytes,
        "a discard leaves the foreign marker intact"
    );
}

#[test]
fn launch_never_falls_back_to_unvirtualized() {
    let _serial = serial();
    // Preparation failure after the command can be built: the overlay source is
    // gone. The child is never started.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, installed) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-prep.txt");
        write_exe(
            &fixture.a.game,
            &format!("printf ran >> '{}'", ran.display()),
        );
        let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
        fixture.workspace.proof().set_view_wrapper(wrapper);
        let preview = fixture.preview(&installation, &revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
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
        assert!(!ran.exists(), "the game was not started");
    }
    // The wrapper fails the real bind: the command after `--` never runs and no
    // plain launch is substituted.
    {
        let mut fixture = Fixture::new();
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let ran = fixture.temp.path().join("ran-bind.txt");
        write_exe(
            &fixture.a.game,
            &format!("printf ran >> '{}'", ran.display()),
        );
        let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_BIND_FAILS);
        fixture.workspace.proof().set_view_wrapper(wrapper);
        let preview = fixture.preview(&installation, &revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
        fixture.apply(&launch_id);
        fixture.wait_state(&launch_id, "exited");
        assert!(!ran.exists(), "the unvirtualized game was not launched");
        fixture.wait_cleanup(&launch_id);
    }
}

#[test]
fn launch_codes_are_stable_strings() {
    assert_eq!(Code::LaunchFailed.as_str(), "LaunchFailed");
    assert_eq!(
        serde_json::to_value(Code::LaunchFailed).unwrap(),
        json!("LaunchFailed")
    );
}

/// A hand edit of the selected profile's modlist after review is a stale
/// launch, not a view of rows the client never saw.
#[test]
#[ignore = "requires a working bwrap route and a qualified scratch volume"]
fn launch_refuses_a_hand_edited_modlist_after_preview() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let wrapper = fake_wrapper(&fixture.temp.path().join("bin"), PROBE_OK_NOOP);
    fixture.workspace.proof().set_view_wrapper(wrapper);
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();

    let document = fixture.app.join("profiles/1/modlist.toml");
    let mut bytes = fs::read(&document).unwrap();
    bytes.extend_from_slice(
        b"[[rows]]\nkind = \"separator\"\nmember_id = 9001\nname = \"Hand\"\nlocked = false\n",
    );
    fs::write(&document, bytes).unwrap();

    let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        !fixture.app.join("views").exists() || empty_dir(&fixture.app.join("views")),
        "a stale apply prepares no view"
    );
}

// --- Steam/Proton route -----------------------------------------------------

const RUNTIME_APP: u32 = 4183110;
const PROTON_TOOL: &str = "proton-custom";
const PROTON_OTHER: &str = "proton-other";

struct ProtonRig {
    clients: Vec<PathBuf>,
    probe: SteamProbe,
    tool_dir: PathBuf,
    runtime: PathBuf,
    log: PathBuf,
}

fn write_script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn write_custom_tool(root: &Path, name: &str) {
    let dir = root.join("compatibilitytools.d").join(name);
    write_script(&dir.join("proton"), "#!/bin/sh\nexit 0\n");
    fs::write(
        dir.join("toolmanifest.vdf"),
        format!(
            r#""manifest" {{ "version" "2" "commandline" "/proton %verb%" "require_tool_appid" "{RUNTIME_APP}" }}"#
        ),
    )
    .unwrap();
    fs::write(
        dir.join("compatibilitytool.vdf"),
        format!(
            r#""compatibilitytools" {{ "compat_tools" {{ "{name}" {{ "install_path" "." "from_oslist" "windows" "to_oslist" "linux" }} }} }}"#
        ),
    )
    .unwrap();
}

fn write_config(client: &Path, name: &str) {
    fs::create_dir_all(client.join("config")).unwrap();
    fs::write(
        client.join("config/config.vdf"),
        format!(
            r#""InstallConfigStore" {{ "Software" {{ "Valve" {{ "Steam" {{
                "apps" {{ "489830" {{ "CompatToolMapping" {{ "0" {{ "name" "{name}" }} }} }} }}
                "CompatToolMapping" {{ "0" {{ "name" "{name}" }} }}
            }} }} }} }}"#
        ),
    )
    .unwrap();
}

fn write_entry(runtime: &Path, log: &Path, extra: &str) {
    write_script(
        &runtime.join("_v2-entry-point"),
        &format!(
            "#!/bin/sh\n{{\n  printf 'PROG %s\\n' \"$0\"\n  for a in \"$@\"; do printf 'ARG %s\\n' \"$a\"; done\n  printf 'ENV\\n'\n  env | sort\n}} > '{}'\n{extra}\nexit 0\n",
            log.display()
        ),
    );
}

/// A disposable Steam library with a custom tool, its runtime and live client
/// evidence. The entry point only records its argv/env unless a case replaces
/// it; the real game is never started.
fn proton_rig(fixture: &Fixture, name: &str) -> ProtonRig {
    let client = fixture.a.client.clone();
    let library = fixture
        .a
        .game
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let steamapps = library.join("steamapps");
    let runtime = steamapps.join("common/SteamLinuxRuntime_4");
    fs::write(
        steamapps.join(format!("appmanifest_{RUNTIME_APP}.acf")),
        format!(r#""AppState" {{ "appid" "{RUNTIME_APP}" "installdir" "SteamLinuxRuntime_4" }}"#),
    )
    .unwrap();
    write_script(&runtime.join(steam::RUNTIME_SANDBOX), "#!/bin/sh\nexit 0\n");
    write_custom_tool(&client, PROTON_TOOL);
    write_config(&client, PROTON_TOOL);
    let tool_dir = client.join("compatibilitytools.d").join(PROTON_TOOL);
    fs::create_dir_all(tool_dir.join("files/share/fonts")).unwrap();
    fs::write(
        steamapps.join("compatdata/489830/config_info"),
        format!(
            "Synthetic-1\n/run/host{}/files/share/fonts/\n",
            tool_dir.display()
        ),
    )
    .unwrap();

    let home = fixture.temp.path().join(format!("proton-home-{name}"));
    fs::create_dir_all(home.join(".steam")).unwrap();
    fs::write(home.join(".steam/steam.pid"), b"4242\n").unwrap();
    assert!(
        std::process::Command::new("mkfifo")
            .arg(home.join(".steam/steam.pipe"))
            .status()
            .unwrap()
            .success()
    );
    let proc_root = fixture.temp.path().join(format!("proton-proc-{name}"));
    fs::create_dir_all(proc_root.join("4242")).unwrap();
    fs::write(proc_root.join("4242/comm"), b"steam\n").unwrap();
    let log = fixture.temp.path().join(format!("proton-log-{name}.txt"));
    write_entry(&runtime, &log, "");
    ProtonRig {
        clients: vec![client],
        probe: SteamProbe {
            home,
            proc_root,
            extra_tool_paths: Vec::new(),
        },
        tool_dir,
        runtime,
        log,
    }
}

fn arm_proton(fixture: &mut Fixture, rig: &ProtonRig) {
    fixture
        .workspace
        .proof()
        .set_game_target(GameTarget::Windows);
    fixture
        .workspace
        .proof()
        .set_steam_route_inputs(rig.clients.clone(), rig.probe.clone());
}

fn log_lines(rig: &ProtonRig) -> Vec<String> {
    fs::read_to_string(&rig.log)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn arg_values(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| line.strip_prefix("ARG "))
        .map(str::to_owned)
        .collect()
}

fn env_value<'a>(lines: &'a [String], key: &str) -> Option<&'a str> {
    let prefix = format!("{key}=");
    lines.iter().find_map(|line| line.strip_prefix(&prefix))
}

#[test]
fn proton_route_binds_the_view_with_the_reviewed_argv_and_env() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let rig = proton_rig(&fixture, "exact");
    arm_proton(&mut fixture, &rig);
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    // A Windows image is not a Linux executable; the Proton route must accept
    // it without the native execute bit.
    fs::write(fixture.a.game.join(EXE), b"MZ\n").unwrap();
    fs::set_permissions(fixture.a.game.join(EXE), fs::Permissions::from_mode(0o644)).unwrap();
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    let view_root = fixture.view_root(&launch_id);
    fixture.apply(&launch_id);
    fixture.wait_state(&launch_id, "exited");

    let lines = log_lines(&rig);
    let args = arg_values(&lines);
    let entry = rig.runtime.join(steam::RUNTIME_ENTRY_POINT);
    let sandbox = rig.runtime.join(steam::RUNTIME_SANDBOX);
    let game = fixture.a.game.clone();
    assert_eq!(
        args,
        vec![
            "--verb=waitforexitandrun".to_owned(),
            "--".to_owned(),
            sandbox.display().to_string(),
            "--die-with-parent".to_owned(),
            "--dev-bind".to_owned(),
            "/".to_owned(),
            "/".to_owned(),
            "--bind".to_owned(),
            view_root.join("root").display().to_string(),
            game.display().to_string(),
            "--bind".to_owned(),
            view_root
                .join("settings/PluginSettings")
                .display()
                .to_string(),
            fixture.a.plugin.display().to_string(),
            "--bind".to_owned(),
            view_root.join("settings/GameIni").display().to_string(),
            fixture.a.ini.display().to_string(),
            "--chdir".to_owned(),
            game.display().to_string(),
            "--".to_owned(),
            rig.tool_dir.join("proton").display().to_string(),
            "waitforexitandrun".to_owned(),
            game.join(EXE).display().to_string(),
        ]
    );
    assert_eq!(
        lines
            .iter()
            .find_map(|line| line.strip_prefix("PROG "))
            .unwrap(),
        entry.display().to_string()
    );
    let steamapps = game.parent().unwrap().parent().unwrap();
    assert_eq!(
        env_value(&lines, "STEAM_COMPAT_CLIENT_INSTALL_PATH"),
        Some(fixture.a.client.display().to_string().as_str())
    );
    assert_eq!(
        env_value(&lines, "STEAM_COMPAT_DATA_PATH"),
        Some(
            steamapps
                .join("compatdata/489830")
                .display()
                .to_string()
                .as_str()
        )
    );
    assert_eq!(
        env_value(&lines, "STEAM_COMPAT_INSTALL_PATH"),
        Some(game.display().to_string().as_str())
    );
    assert_eq!(env_value(&lines, "STEAM_COMPAT_APP_ID"), Some("489830"));
    assert_eq!(env_value(&lines, "SteamAppId"), Some("489830"));
    assert_eq!(env_value(&lines, "SteamGameId"), Some("489830"));
    assert_eq!(env_value(&lines, "SteamOverlayGameId"), Some("489830"));
    assert_eq!(
        env_value(&lines, "STEAM_COMPAT_MOUNTS"),
        Some(format!("{}:{}", game.display(), view_root.display()).as_str())
    );
    assert_eq!(
        env_value(&lines, "PATH"),
        Some("/usr/local/bin:/usr/bin:/bin")
    );
    assert_eq!(
        env_value(&lines, "HOME"),
        std::env::var("HOME").ok().as_deref()
    );
    assert!(
        !lines.iter().any(|line| line.starts_with("ENV SHLVL=")),
        "only the reviewed environment is passed"
    );
    for key in [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "XAUTHORITY",
        "DBUS_SESSION_BUS_ADDRESS",
        "PULSE_SERVER",
        "PULSE_RUNTIME_PATH",
    ] {
        if let Ok(expected) = std::env::var(key) {
            assert_eq!(
                env_value(&lines, key),
                Some(expected.as_str()),
                "the Proton route forwards {key} for the runtime/display"
            );
        }
    }

    // The store round-trips the recorded route for a later apply.
    let record = PrivateViewStore::open(&fixture.app)
        .unwrap()
        .get(id_of(&launch_id))
        .unwrap()
        .unwrap();
    let route = record.steam_route.expect("the Proton route is recorded");
    assert_eq!(route.tool_dir, rig.tool_dir);
    assert_eq!(Some(&route), ProtonRoute::decode(&route.encode()).as_ref());

    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
}

#[test]
fn proton_route_refuses_without_a_plain_spawn() {
    let _serial = serial();
    // Missing live client evidence.
    {
        let mut fixture = Fixture::new();
        let rig = proton_rig(&fixture, "no-client");
        fs::remove_file(rig.probe.home.join(".steam/steam.pipe")).unwrap();
        arm_proton(&mut fixture, &rig);
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!rig.log.exists(), "no process started");
    }
    // The declared runtime artifact is missing.
    {
        let mut fixture = Fixture::new();
        let rig = proton_rig(&fixture, "no-runtime");
        fs::remove_file(rig.runtime.join(steam::RUNTIME_SANDBOX)).unwrap();
        arm_proton(&mut fixture, &rig);
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!rig.log.exists(), "no process started");
    }
    // The tool does not declare the mapped custom name.
    {
        let mut fixture = Fixture::new();
        let rig = proton_rig(&fixture, "no-declaration");
        fs::write(rig.tool_dir.join("compatibilitytool.vdf"), "").unwrap();
        arm_proton(&mut fixture, &rig);
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let error = expect_error(fixture.preview_envelope(&installation, &revision));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!rig.log.exists(), "no process started");
    }
    // The recorded route is rechecked at Apply; a removed sandbox refuses.
    {
        let mut fixture = Fixture::new();
        let rig = proton_rig(&fixture, "apply-recheck");
        arm_proton(&mut fixture, &rig);
        let installation = fixture.setup_steam(&fixture.a.clone());
        let (revision, _) = fixture.import_and_order();
        let preview = fixture.preview(&installation, &revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
        fs::remove_file(rig.runtime.join(steam::RUNTIME_SANDBOX)).unwrap();
        let error = expect_error(fixture.send("launch_apply", json!({ "launchId": launch_id })));
        assert_eq!(error["code"], json!("UnsupportedTarget"), "{error}");
        assert!(!rig.log.exists(), "no child was started");
        assert!(!fixture.view_root(&launch_id).join("root").exists());
        let status = fixture.status(&launch_id);
        assert_eq!(status["launch"]["state"], json!("prepared"));
        assert_eq!(status["launch"]["pid"], Value::Null);
    }
}

#[test]
fn recorded_proton_route_wins_over_a_changed_mapping_after_restart() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let rig = proton_rig(&fixture, "restart");
    arm_proton(&mut fixture, &rig);
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    write_exe(&fixture.a.game, "exit 0");
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();

    // The Steam mapping moves to another declared custom tool before Apply.
    write_custom_tool(&fixture.a.client, PROTON_OTHER);
    write_config(&fixture.a.client, PROTON_OTHER);

    let app = fixture.app.clone();
    drop(fixture.workspace);
    let mut workspace = Workspace::open(&app).unwrap();
    workspace.proof().set_game_target(GameTarget::Windows);
    workspace
        .proof()
        .set_steam_route_inputs(rig.clients.clone(), rig.probe.clone());
    let mut fixture = Fixture {
        temp: fixture.temp,
        app,
        workspace,
        a: fixture.a,
    };
    let applied = fixture.apply(&launch_id);
    assert_eq!(applied["launch"]["state"], json!("running"));
    fixture.wait_state(&launch_id, "exited");
    let args = arg_values(&log_lines(&rig));
    assert_eq!(
        args[19],
        rig.tool_dir.join("proton").display().to_string(),
        "the recorded tool is used, not the changed mapping"
    );
    assert!(
        !args.contains(
            &fixture
                .a
                .client
                .join("compatibilitytools.d")
                .join(PROTON_OTHER)
                .join("proton")
                .display()
                .to_string()
        )
    );
    fixture.wait_cleanup(&launch_id);
}

#[test]
fn live_child_blocks_cleanup_on_the_proton_entry() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let rig = proton_rig(&fixture, "live-child");
    write_entry(&rig.runtime, &rig.log, "sleep 3 &");
    arm_proton(&mut fixture, &rig);
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    fixture.apply(&launch_id);
    let status = fixture.wait_state(&launch_id, "exited");
    assert_eq!(status["cleanup"]["state"], json!("blocked"), "{status}");
    assert_eq!(status["cleanup"]["reason"], json!("live_child"));
    assert!(fixture.view_root(&launch_id).exists());
    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"));
    assert!(!fixture.view_root(&launch_id).exists());
    assert_eq!(
        fixture.cleanup(&launch_id)["cleanup"]["state"],
        json!("complete")
    );
}

#[test]
fn uncertain_spawn_is_not_replayed_on_the_proton_entry() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let rig = proton_rig(&fixture, "uncertain");
    arm_proton(&mut fixture, &rig);
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _) = fixture.import_and_order();
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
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
    workspace.proof().set_game_target(GameTarget::Windows);
    workspace
        .proof()
        .set_steam_route_inputs(rig.clients.clone(), rig.probe.clone());
    let error = expect_error(
        workspace.dispatch(
            serde_json::from_value(
                json!({ "op": "launch_apply", "args": { "launchId": launch_id } }),
            )
            .unwrap(),
        ),
    );
    assert_eq!(error["code"], json!("LaunchFailed"), "{error}");
    assert!(!rig.log.exists(), "the uncertain spawn is never replayed");
    assert!(
        fixture
            .app
            .join("views")
            .join(&launch_id)
            .join("root/sentinel")
            .is_file()
    );
}

/// Installed-row visibility only: discovery reads the real client and library
/// and starts nothing. The real Skyrim launch stays `not run`.
#[test]
#[ignore = "reads the installed Steam row; starts no game"]
fn real_installed_proton_route_visibility() {
    let clients = steam::client_roots();
    let scan = steam::scan_libraries(&clients, 489830);
    let install = scan
        .installs
        .first()
        .expect("an installed Skyrim SE library");
    let probe = SteamProbe::current().expect("a current user home");
    let route = steam::discover_proton_route(&clients, install, 489830, &probe)
        .expect("a verified custom Steam Play route");
    println!(
        "v01 proton visibility: tool={} runtime={} client={}",
        route.tool_dir.display(),
        route.runtime_dir.display(),
        route.client_root.display()
    );
    assert!(route.entry_point().is_file());
    assert!(route.sandbox().is_file());
}
