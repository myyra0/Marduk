//! Captured local output review and promotion: the frozen X03.3 oracle.
//!
//! The native cases drive a real `bwrap`-less bound view by injecting the
//! wrapper command; preparation and capture are the production primitives. The
//! launching profile is recorded at preview, so a later selection change must
//! never re-home already captured bytes.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use marduk_games::GameTarget;
use marduk_workspace::{Code, Envelope, Workspace};
use serde_json::{json, Value};
use support::{canonical_id, expect_code, expect_error, expect_ok, sha256_hex};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;

const BASE: &[u8] = b"base\n";
const POST: &[u8] = b"post\n";
const ONLY: &[u8] = b"only\n";
const CAPTURED: &[u8] = b"captured\n";
const CHANGED: &[u8] = b"changed-after-review\n";
const TARGET: &[u8] = b"target-original\n";
const SENTINEL: &[u8] = b"unrelated\n";
const EXE: &str = "SkyrimSE.exe";
const TITLE: &str = "Skyrim Special Edition";
const SETTINGS_FILES: [(&str, &str); 2] =
    [("PluginSettings", "plugins.txt"), ("GameIni", "Skyrim.ini")];

#[derive(Clone)]
struct SteamGame {
    client: PathBuf,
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
    SteamGame { client }
}

fn write_exe(game: &Path, body: &str) {
    let path = game.join(EXE);
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A wrapper that answers the capability probe and otherwise does nothing. The
/// prepared view and the capture path are the real ones; only the child command
/// is inert.
const PROBE_OK_NOOP: &str = r#"case "$*" in
  *--help*) printf '  --bind\n  --dev-bind\n'; exit 0;;
  *) exit 0;;
esac"#;

fn fake_wrapper(bin: &Path, body: &str) -> PathBuf {
    let path = bin.join("bwrap");
    fs::create_dir_all(bin).unwrap();
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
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

    /// Import one mod and order it. Returns the ordered revision plus the
    /// installed mod and profile member ids.
    fn import(&mut self, records: &[Record]) -> (String, String, String) {
        let zip = self.temp.path().join("view.zip");
        fs::write(&zip, ClassicZip::new(records).bytes).unwrap();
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
        let member_id = imported["members"][0]["id"].as_str().unwrap().to_owned();
        let mod_id = imported["members"][0]["modId"].as_str().unwrap().to_owned();
        let ordered = expect_ok(self.send(
            "order",
            json!({
                "atRevision": imported["revision"],
                "memberIds": [member_id],
            }),
        ));
        let revision = ordered["revision"].as_str().unwrap().to_owned();
        (revision, mod_id, member_id)
    }

    fn base_import(&mut self) -> (String, String, String) {
        self.import(&[
            Record::file(b"textures/winner.dds", POST),
            Record::file(b"textures/mod-only.dds", ONLY),
        ])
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

    fn apply(&mut self, launch_id: &str) -> Value {
        expect_ok(self.send("launch_apply", json!({ "launchId": launch_id })))
    }

    fn wait_state(&mut self, launch_id: &str, state: &str) -> Value {
        for _ in 0..400 {
            let status = expect_ok(self.send("launch_status", json!({ "launchId": launch_id })));
            if status["launch"]["state"] == json!(state) {
                return status;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("launch {launch_id} never reached {state}");
    }

    fn wait_cleanup(&mut self, launch_id: &str) -> Value {
        for _ in 0..400 {
            let status = expect_ok(self.send("launch_cleanup", json!({ "launchId": launch_id })));
            if status["cleanup"]["state"] == json!("complete") {
                return status;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("launch {launch_id} cleanup never completed");
    }

    fn use_inert_wrapper(&mut self) {
        let wrapper = fake_wrapper(&self.temp.path().join("bin"), PROBE_OK_NOOP);
        self.workspace.proof().set_view_wrapper(wrapper);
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

    /// Prepare, apply and observe one launch whose child wrote one file inside
    /// the prepared view, then capture by cleanup.
    ///
    /// `over_winner` installs the bytes the way a tool replaces a name: write a
    /// temporary and rename it over the prepared link, which installs a new
    /// inode. A plain write would follow the mod hardlink and edit the library.
    fn capture_one(&mut self, installation_id: &str, revision: &str, over_winner: bool) -> String {
        self.use_inert_wrapper();
        let preview = self.preview(installation_id, revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
        self.apply(&launch_id);
        let written = self
            .view_root(&launch_id)
            .join("root/Data/textures/captured.txt");
        fs::create_dir_all(written.parent().unwrap()).unwrap();
        if over_winner {
            let temporary = written.parent().unwrap().join(".tool.tmp");
            fs::write(&temporary, CAPTURED).unwrap();
            fs::rename(&temporary, &written).unwrap();
        } else {
            fs::write(&written, CAPTURED).unwrap();
        }
        self.wait_state(&launch_id, "exited");
        let cleaned = self.wait_cleanup(&launch_id);
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"), "{cleaned}");
        assert_eq!(
            fs::read(self.output("Data/textures/captured.txt")).unwrap(),
            CAPTURED,
            "capture wrote the launching profile's output"
        );
        launch_id
    }

    /// Prepare, apply and observe one launch whose child rewrote the copied
    /// settings files, then capture by cleanup. Settings capture is a receipt
    /// source even though only `data` output is promotable.
    fn capture_settings(&mut self, installation_id: &str, revision: &str) -> String {
        self.use_inert_wrapper();
        let preview = self.preview(installation_id, revision);
        let launch_id = preview["launchId"].as_str().unwrap().to_owned();
        self.apply(&launch_id);
        for (role, relative) in SETTINGS_FILES {
            let written = self
                .view_root(&launch_id)
                .join("settings")
                .join(role)
                .join(relative);
            fs::write(&written, CAPTURED).unwrap();
        }
        self.wait_state(&launch_id, "exited");
        let cleaned = self.wait_cleanup(&launch_id);
        assert_eq!(cleaned["cleanup"]["state"], json!("complete"), "{cleaned}");
        for (role, relative) in SETTINGS_FILES {
            assert_eq!(
                fs::read(self.output(&format!("{role}/{relative}"))).unwrap(),
                CAPTURED,
                "capture wrote the launching profile's {role} output"
            );
        }
        launch_id
    }
}

fn promoted_payloads(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_dir() => files.extend(promoted_payloads(&path)),
            Ok(metadata) if metadata.is_file() => files.push(path),
            _ => {}
        }
    }
    files
}

fn payload_named(root: &Path, name: &str) -> Vec<PathBuf> {
    promoted_payloads(root)
        .into_iter()
        .filter(|path| path.file_name().is_some_and(|file| file == name))
        .collect()
}

/// Every staging or retained pre-image name promotion may create. A completed
/// publication discards both; a failed one removes or retains them as recorded.
fn staging_leftovers(root: &Path) -> Vec<PathBuf> {
    promoted_payloads(root)
        .into_iter()
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with(".marduk-promote-"))
        })
        .collect()
}

#[test]
fn switch_profile_before_exit_does_not_rehome_output() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _, _) = fixture.base_import();
    fixture.use_inert_wrapper();
    let preview = fixture.preview(&installation, &revision);
    let launch_id = preview["launchId"].as_str().unwrap().to_owned();
    assert_eq!(preview["profileId"], json!("1"));
    fixture.apply(&launch_id);

    // A second profile is created and selected before the launching child's
    // capture runs. Its sibling output root already holds an unrelated file.
    let second = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Second" }),
    ));
    let second_id = second["profile"]["id"].as_str().unwrap().to_owned();
    assert_ne!(second_id, "1");
    let selected = expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": second_id }),
    ));
    let second_revision = selected["profile"]["revision"].as_str().unwrap().to_owned();
    let sibling = fixture
        .app
        .join("profiles")
        .join(&second_id)
        .join("output/Data/sentinel.txt");
    fs::create_dir_all(sibling.parent().unwrap()).unwrap();
    fs::write(&sibling, SENTINEL).unwrap();
    // The launching profile's own output holds a sibling-role file that no
    // recorded capture owns.
    let role_sentinel = fixture.output("GameIni/sentinel.txt");
    fs::create_dir_all(role_sentinel.parent().unwrap()).unwrap();
    fs::write(&role_sentinel, SENTINEL).unwrap();

    let written = fixture
        .view_root(&launch_id)
        .join("root/Data/textures/captured.txt");
    fs::create_dir_all(written.parent().unwrap()).unwrap();
    fs::write(&written, CAPTURED).unwrap();

    fixture.wait_state(&launch_id, "exited");
    let cleaned = fixture.wait_cleanup(&launch_id);
    assert_eq!(cleaned["cleanup"]["state"], json!("complete"), "{cleaned}");

    let listed = expect_ok(fixture.send("output_list", json!({ "launchId": launch_id })));
    assert_eq!(listed["launchId"], json!(launch_id));
    assert_eq!(listed["installationId"], json!(installation));
    let files = listed["files"].as_array().unwrap();
    assert_eq!(
        files.len(),
        1,
        "only the recorded capture is listed: {listed}"
    );
    let file = &files[0];
    assert_eq!(file["profileId"], json!("1"), "{listed}");
    assert_eq!(file["role"], json!("data"), "{listed}");
    assert_eq!(file["path"], json!("textures/captured.txt"), "{listed}");
    assert_eq!(file["sha256"], json!(sha256_hex(CAPTURED)), "{listed}");
    assert!(
        !file["identity"].as_str().unwrap_or_default().is_empty(),
        "the recorded capture carries a native identity: {listed}"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CAPTURED
    );
    assert_eq!(fs::read(&sibling).unwrap(), SENTINEL);
    assert_eq!(
        fs::read(&role_sentinel).unwrap(),
        SENTINEL,
        "capture and listing own only the recorded file"
    );

    // The newly selected profile cannot claim another profile's output.
    let error = expect_error(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": second_id,
            "at": second_revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "new", "name": "Rehomed" },
            "conflict": "refuse",
        }),
    ));
    assert_eq!(error["code"], json!("StalePlan"), "{error}");
    assert!(
        payload_named(&fixture.app.join("mods"), "captured.txt").is_empty(),
        "a refused review publishes nothing"
    );
}

#[test]
fn settings_capture_is_listed_but_not_promoted() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let revision = fixture.token();
    let launch_id = fixture.capture_settings(&installation, &revision);

    // Both settings roles are recorded receipts, so List reports them with the
    // exact captured bytes.
    let listed = expect_ok(fixture.send("output_list", json!({ "launchId": launch_id })));
    let files = listed["files"].as_array().unwrap();
    assert_eq!(files.len(), SETTINGS_FILES.len(), "{listed}");
    for (role, path) in [
        ("plugin_settings", "plugins.txt"),
        ("game_ini", "Skyrim.ini"),
    ] {
        let file = files
            .iter()
            .find(|file| file["role"] == json!(role) && file["path"] == json!(path))
            .unwrap_or_else(|| panic!("missing {role}/{path}: {listed}"));
        assert_eq!(file["profileId"], json!("1"), "{listed}");
        assert_eq!(file["sha256"], json!(sha256_hex(CAPTURED)), "{listed}");
    }

    // Promotion is data-only. Preview must not mint a settings plan; if the
    // tree still does, Apply must refuse that plan for the same reason.
    for (role, path) in [
        ("plugin_settings", "plugins.txt"),
        ("game_ini", "Skyrim.ini"),
    ] {
        let preview = fixture.send(
            "output_promote_preview",
            json!({
                "installationId": installation,
                "launchId": launch_id,
                "profileId": "1",
                "at": revision,
                "role": role,
                "path": path,
                "target": { "kind": "new", "name": "Settings" },
                "conflict": "refuse",
            }),
        );
        match preview {
            Envelope::Error { error } => {
                expect_code(&serde_json::to_value(error).unwrap(), "UnsupportedTarget");
            }
            Envelope::Ok { result } => {
                let plan_id = result["planId"]
                    .as_str()
                    .expect("a settings preview returns a plan to refuse")
                    .to_owned();
                let error = expect_error(fixture.send(
                    "output_promote_apply",
                    json!({ "installationId": installation, "planId": plan_id }),
                ));
                expect_code(&error, "UnsupportedTarget");
            }
        }
    }
    assert!(
        staging_leftovers(&fixture.app).is_empty(),
        "a refused settings promotion leaves no staging name"
    );
}

#[test]
fn new_output_name_accepts_printable_labels() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _, _) = fixture.base_import();
    let launch_id = fixture.capture_one(&installation, &revision, false);

    // A new mod's name is a display label, not a path component: non-ASCII
    // letters and a colon are ordinary printable characters.
    for name in ["Café Patch", "Half-Life 2: Update"] {
        let preview = expect_ok(fixture.send(
            "output_promote_preview",
            json!({
                "installationId": installation,
                "launchId": launch_id,
                "profileId": "1",
                "at": revision,
                "role": "data",
                "path": "textures/captured.txt",
                "target": { "kind": "new", "name": name },
                "conflict": "refuse",
            }),
        ));
        assert_eq!(preview["target"]["kind"], json!("new"), "{name}");
        assert_eq!(preview["target"]["name"], json!(name), "{name}");
    }
}

#[test]
fn promote_refuses_changed_origin() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _, _) = fixture.base_import();
    let launch_id = fixture.capture_one(&installation, &revision, false);

    let listed = expect_ok(fixture.send("output_list", json!({ "launchId": launch_id })));
    let listed_file = listed["files"][0].clone();
    let preview = expect_ok(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "new", "name": "Promoted" },
            "conflict": "refuse",
        }),
    ));
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    assert_eq!(preview["at"], json!(revision));
    assert_eq!(preview["launchId"], json!(launch_id));
    assert_eq!(preview["profileId"], json!("1"));
    assert_eq!(preview["files"][0]["sha256"], listed_file["sha256"]);
    assert_eq!(preview["files"][0]["identity"], listed_file["identity"]);

    // The game or a tool rewrote the captured file after the review.
    fs::write(fixture.output("Data/textures/captured.txt"), CHANGED).unwrap();
    let error = expect_error(fixture.send(
        "output_promote_apply",
        json!({ "installationId": installation, "planId": plan_id }),
    ));
    expect_code(&error, "StalePlan");
    assert!(
        payload_named(&fixture.app.join("mods"), "captured.txt").is_empty(),
        "no destination received the changed origin"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CHANGED,
        "the changed origin is the only copy and stays in place"
    );

    // A fresh review compares the live bytes with the recorded capture, so the
    // changed origin is stale before a new plan exists.
    let error = expect_error(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "new", "name": "Promoted" },
            "conflict": "refuse",
        }),
    ));
    expect_code(&error, "StalePlan");
}

#[test]
fn failed_promotion_keeps_only_complete_copy() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, mod_id, member_id) = fixture.import(&[
        Record::file(b"textures/winner.dds", POST),
        Record::file(b"textures/mod-only.dds", ONLY),
        Record::file(b"textures/captured.txt", TARGET),
    ]);
    let launch_id = fixture.capture_one(&installation, &revision, true);
    let target_payload = fixture
        .app
        .join("mods")
        .join(&mod_id)
        .join("textures/captured.txt");
    assert_eq!(fs::read(&target_payload).unwrap(), TARGET);

    let preview = expect_ok(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "existing", "memberId": member_id },
            "conflict": "replace",
        }),
    ));
    assert_eq!(
        preview["files"][0]["target"],
        json!("textures/captured.txt")
    );
    assert_eq!(preview["conflict"], json!("replace"));
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    let before = promoted_payloads(&fixture.app.join("mods"));

    // The publication cannot verify the reviewed origin, so it must not touch
    // the destination: the target's original bytes and the captured source are
    // the only complete copies, and no temporary staging file survives.
    fs::write(fixture.output("Data/textures/captured.txt"), CHANGED).unwrap();
    let error = expect_error(fixture.send(
        "output_promote_apply",
        json!({ "installationId": installation, "planId": plan_id }),
    ));
    expect_code(&error, "StalePlan");
    assert_eq!(
        fs::read(&target_payload).unwrap(),
        TARGET,
        "a failed promotion never truncates or replaces the destination"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CHANGED,
        "the captured source remains a complete copy"
    );
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "promotion never revives or captures a torn-down view"
    );
    let mut after = promoted_payloads(&fixture.app.join("mods"));
    after.sort();
    let mut before = before;
    before.sort();
    assert_eq!(after, before, "failure left no partial destination file");
    assert!(
        after
            .iter()
            .all(|path| !path.file_name().unwrap().to_string_lossy().starts_with('.')),
        "no staging temporary survives: {after:?}"
    );
}

#[test]
fn replace_existing_publishes_exact_bytes_and_keeps_source() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, mod_id, member_id) = fixture.import(&[
        Record::file(b"textures/captured.txt", TARGET),
        Record::file(b"textures/mod-only.dds", ONLY),
    ]);
    let launch_id = fixture.capture_one(&installation, &revision, true);
    let target_payload = fixture
        .app
        .join("mods")
        .join(&mod_id)
        .join("textures/captured.txt");
    assert_eq!(fs::read(&target_payload).unwrap(), TARGET);
    let before_inode = fs::metadata(&target_payload).unwrap().ino();

    let preview = expect_ok(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "existing", "memberId": member_id },
            "conflict": "replace",
        }),
    ));
    assert_eq!(preview["conflict"], json!("replace"));
    assert_eq!(
        preview["files"][0]["target"],
        json!("textures/captured.txt")
    );
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    let promoted = expect_ok(fixture.send(
        "output_promote_apply",
        json!({ "installationId": installation, "planId": plan_id }),
    ));
    assert_eq!(promoted["target"]["kind"], json!("existing"));
    assert_eq!(promoted["sourceKept"], json!(true));
    assert_eq!(promoted["files"][0]["sha256"], json!(sha256_hex(CAPTURED)));

    // The verified staging copy replaced the reviewed destination byte for
    // byte, and the destination is a new name rather than an in-place write.
    assert_eq!(fs::read(&target_payload).unwrap(), CAPTURED);
    assert_ne!(
        fs::metadata(&target_payload).unwrap().ino(),
        before_inode,
        "replace publishes the staging name after its digest is rechecked"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CAPTURED,
        "publication keeps the captured source"
    );
    assert!(
        staging_leftovers(&fixture.app).is_empty(),
        "a completed replace leaves no staging or retained name"
    );
}

#[test]
fn refuse_existing_destination_collides_at_preview_and_apply() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, mod_id, member_id) = fixture.import(&[
        Record::file(b"textures/captured.txt", TARGET),
        Record::file(b"textures/mod-only.dds", ONLY),
    ]);
    let launch_id = fixture.capture_one(&installation, &revision, true);
    let target_payload = fixture
        .app
        .join("mods")
        .join(&mod_id)
        .join("textures/captured.txt");
    assert_eq!(fs::read(&target_payload).unwrap(), TARGET);

    // Preview sees the existing destination and refuses before a plan exists.
    let error = expect_error(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "existing", "memberId": member_id },
            "conflict": "refuse",
        }),
    ));
    expect_code(&error, "TargetCollision");
    assert_eq!(
        fs::read(&target_payload).unwrap(),
        TARGET,
        "a refused preview leaves the existing destination"
    );
    assert!(staging_leftovers(&fixture.app).is_empty());

    // A destination that appears after Preview succeeded is checked again at
    // Apply; refuse never replaces it.
    fs::remove_file(&target_payload).unwrap();
    let preview = expect_ok(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "existing", "memberId": member_id },
            "conflict": "refuse",
        }),
    ));
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    fs::write(&target_payload, TARGET).unwrap();

    let error = expect_error(fixture.send(
        "output_promote_apply",
        json!({ "installationId": installation, "planId": plan_id }),
    ));
    expect_code(&error, "TargetCollision");
    assert_eq!(
        fs::read(&target_payload).unwrap(),
        TARGET,
        "a refused apply leaves the destination it found"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CAPTURED,
        "a refused apply keeps the captured source"
    );
    assert!(staging_leftovers(&fixture.app).is_empty());
}

#[test]
fn promote_publishes_the_reviewed_bytes_into_a_new_mod() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let installation = fixture.setup_steam(&fixture.a.clone());
    let (revision, _, _) = fixture.base_import();
    let launch_id = fixture.capture_one(&installation, &revision, false);

    let preview = expect_ok(fixture.send(
        "output_promote_preview",
        json!({
            "installationId": installation,
            "launchId": launch_id,
            "profileId": "1",
            "at": revision,
            "role": "data",
            "path": "textures/captured.txt",
            "target": { "kind": "new", "name": "Promoted" },
            "conflict": "refuse",
        }),
    ));
    let plan_id = preview["planId"].as_str().unwrap().to_owned();
    let promoted = expect_ok(fixture.send(
        "output_promote_apply",
        json!({ "installationId": installation, "planId": plan_id }),
    ));
    let mod_id = canonical_id(promoted["modId"].as_str().unwrap()).to_string();
    let member_id = canonical_id(promoted["memberId"].as_str().unwrap()).to_string();
    assert_eq!(promoted["target"]["kind"], json!("new"));
    assert_eq!(promoted["target"]["name"], json!("Promoted"));
    assert_eq!(promoted["sourceKept"], json!(true));
    assert_ne!(promoted["revision"], json!(revision));

    let payload = fixture
        .app
        .join("mods")
        .join(&mod_id)
        .join("textures/captured.txt");
    assert_eq!(
        fs::read(&payload).unwrap(),
        CAPTURED,
        "the published target is exactly the reviewed capture"
    );
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CAPTURED,
        "publication keeps the captured source"
    );
    assert!(
        !fixture.view_root(&launch_id).exists(),
        "promotion runs independently of view teardown and capture"
    );

    let view = expect_ok(fixture.send("profile_view", json!({ "profileId": "1" })));
    assert!(
        view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| { row["memberId"] == json!(member_id) && row["modId"] == json!(mod_id) }),
        "the new mod is a reviewed member of the owning profile: {view}"
    );
}

#[test]
fn output_codes_are_stable_strings() {
    assert_eq!(Code::StalePlan.as_str(), "StalePlan");
    assert_eq!(
        serde_json::to_value(Code::StalePlan).unwrap(),
        json!("StalePlan")
    );
}

/// The local sandbox occasionally reports a spurious `EWOULDBLOCK` from `flock`
/// while unrelated app roots hold their own locks; production gate semantics are
/// unchanged and this test file does not race itself.
#[test]
fn overwrite_lists_one_current_receipt_and_moves_only_reviewed_data() {
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let (at, _, _) = fixture.base_import();
    fixture.capture_one(&installation, &at, false);
    let launch = fixture.capture_one(&installation, &at, false);
    let unowned = fixture.output("Data/textures/unowned.txt");
    fs::write(&unowned, SENTINEL).unwrap();

    let scoped = json!({"installationId": installation, "profileId": "1"});
    let listed = expect_ok(fixture.send("overwrite_list", scoped.clone()));
    let files = listed["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["launchId"], launch);
    assert_eq!(files[0]["path"], "textures/captured.txt");

    let review = expect_ok(fixture.send(
        "overwrite_change_preview",
        json!({
            "installationId": installation,
            "profileId": "1",
            "at": listed["at"],
            "files": files,
            "action": {"kind": "move", "target": {"kind": "new", "name": "Tool Output"}}
        }),
    ));
    let applied = expect_ok(fixture.send(
        "overwrite_change_apply",
        json!({"installationId": installation, "planId": review["planId"]}),
    ));
    assert_eq!(applied["entries"][0]["status"], "applied");
    assert_eq!(
        fs::read(
            payload_named(&fixture.app.join("mods"), "captured.txt")
                .pop()
                .unwrap()
        )
        .unwrap(),
        CAPTURED
    );
    assert!(!fixture.output("Data/textures/captured.txt").exists());
    assert_eq!(fs::read(unowned).unwrap(), SENTINEL);
    let listed = expect_ok(fixture.send("overwrite_list", scoped));
    assert_eq!(listed["files"], json!([]));
}

#[test]
fn captured_data_is_visible_on_the_next_managed_launch() {
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let (at, _, _) = fixture.base_import();
    fixture.capture_one(&installation, &at, false);
    let data = fixture
        .temp
        .path()
        .join("library-a/steamapps/common")
        .join(TITLE)
        .join("Data");
    fs::rename(data.join("textures"), data.join("Textures")).unwrap();

    let review = fixture.preview(&installation, &at);
    let launch_id = review["launchId"].as_str().unwrap();
    fixture.apply(launch_id);
    let materialized = fixture
        .view_root(launch_id)
        .join("root/Data/Textures/captured.txt");
    let visible = fs::read(&materialized);
    assert_eq!(visible.as_deref().ok(), Some(CAPTURED), "{visible:?}");
    fs::write(materialized, CHANGED).unwrap();
    let source = fixture.output("Data/textures/captured.txt");
    assert_eq!(fs::read(&source).unwrap(), CAPTURED);
    fixture.wait_state(launch_id, "exited");
    fixture.wait_cleanup(launch_id);
    assert_eq!(fs::read(source).unwrap(), CHANGED);
    assert!(!fixture.output("Data/Textures/captured.txt").exists());
}

#[test]
fn overwrite_priority_matches_file_index_and_physical_deploy() {
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let at = fixture.token();
    fixture.capture_one(&installation, &at, false);
    let (at, _, member) = fixture.import(&[Record::file(b"Textures/CAPTURED.txt", POST)]);

    let index = expect_ok(fixture.send(
        "file_index",
        json!({"installationId": installation, "profileId": "1"}),
    ));
    let row = &index["loose"][0];
    assert_eq!(row["winner"]["kind"], "captured_output");
    assert_eq!(row["candidates"][0]["memberId"], member);

    let review = expect_ok(fixture.send(
        "deploy_preview",
        json!({
            "atRevision": at, "mode": "linux_hardlink", "settings": "assets_only",
        }),
    ));
    assert_eq!(review["overwriteFiles"][0]["path"], "textures/captured.txt");
    let applied = expect_ok(fixture.send("deploy_apply", json!({"planId": review["id"]})));
    assert_eq!(applied["phase"], "completed");
    let destination = fixture
        .temp
        .path()
        .join("library-a/steamapps/common")
        .join(TITLE)
        .join("Data/textures/captured.txt");
    assert_eq!(fs::read(&destination).unwrap(), CAPTURED);
    expect_ok(fixture.send("restore", json!({"installationId": installation})));
    assert!(!destination.exists());
    assert_eq!(
        fs::read(fixture.output("Data/textures/captured.txt")).unwrap(),
        CAPTURED
    );
}

#[test]
fn captured_plugin_is_available_in_profile_order() {
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let at = fixture.token();
    fixture.use_inert_wrapper();
    let review = fixture.preview(&installation, &at);
    let launch = review["launchId"].as_str().unwrap();
    fixture.apply(launch);
    let mut plugin = [0; 24];
    plugin[..4].copy_from_slice(b"TES4");
    fs::write(
        fixture.view_root(launch).join("root/Data/Generated.esp"),
        plugin,
    )
    .unwrap();
    fixture.wait_cleanup(launch);
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": installation, "profileId": "1",
        }),
    ));
    assert!(view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["name"] == "Generated.esp" && entry["implicit"] == false));
    let sort = fixture
        .workspace
        .plugin_sort_proposal(installation.parse().unwrap(), 1, &[])
        .unwrap();
    assert!(sort
        .entries
        .iter()
        .any(|entry| entry.name == "Generated.esp"));
}

#[test]
fn overwrite_refuses_case_collision_and_stale_delete() {
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let at = fixture.token();
    fixture.capture_one(&installation, &at, false);
    let (_, _, member) = fixture.import(&[Record::file(b"Textures/CAPTURED.txt", POST)]);
    let listed = expect_ok(fixture.send(
        "overwrite_list",
        json!({"installationId": installation, "profileId": "1"}),
    ));
    let request = json!({
        "installationId": installation, "profileId": "1", "at": listed["at"],
        "files": listed["files"], "action": {
            "kind": "move", "target": {"kind": "existing", "memberId": member}
        },
    });
    expect_code(
        &expect_error(fixture.send("overwrite_change_preview", request.clone())),
        "TargetCollision",
    );
    let mut deletion = request;
    deletion["action"] = json!({"kind": "delete"});
    let review = expect_ok(fixture.send("overwrite_change_preview", deletion.clone()));
    let source = fixture.output("Data/textures/captured.txt");
    fs::write(&source, CHANGED).unwrap();
    expect_code(
        &expect_error(fixture.send(
            "overwrite_change_apply",
            json!({
                "installationId": installation, "planId": review["planId"],
            }),
        )),
        "StalePlan",
    );
    assert_eq!(fs::read(&source).unwrap(), CHANGED);
    assert_eq!(
        fs::read(
            payload_named(&fixture.app.join("mods"), "CAPTURED.txt")
                .pop()
                .unwrap()
        )
        .unwrap(),
        POST,
    );
    fs::write(&source, CAPTURED).unwrap();
    let review = expect_ok(fixture.send("overwrite_change_preview", deletion));
    let applied = expect_ok(fixture.send(
        "overwrite_change_apply",
        json!({
            "installationId": installation, "planId": review["planId"],
        }),
    ));
    assert_eq!(applied["entries"][0]["status"], "applied");
    assert!(!source.exists());
}

#[test]
fn overwrite_recovers_interrupted_move_after_verified_publication() {
    if let Some(app) = std::env::var_os("MARDUK_OVERWRITE_CUT_APP") {
        let mut workspace = Workspace::open(Path::new(&app)).unwrap();
        let args: Value =
            serde_json::from_str(&std::env::var("MARDUK_OVERWRITE_CUT_ARGS").unwrap()).unwrap();
        let review = expect_ok(
            workspace.dispatch(
                serde_json::from_value(json!({
                    "op": "overwrite_change_preview", "args": args,
                }))
                .unwrap(),
            ),
        );
        let result = workspace.dispatch(
            serde_json::from_value(json!({
                "op": "overwrite_change_apply",
                "args": {"installationId": args["installationId"], "planId": review["planId"]},
            }))
            .unwrap(),
        );
        panic!("move returned before the journal cut: {result:?}");
    }
    let _guard = serial();
    let mut fixture = Fixture::new();
    let game = fixture.a.clone();
    let installation = fixture.setup_steam(&game);
    let at = fixture.token();
    fixture.capture_one(&installation, &at, false);
    let listed = expect_ok(fixture.send(
        "overwrite_list",
        json!({"installationId": installation, "profileId": "1"}),
    ));
    let args = json!({
        "installationId": installation, "profileId": "1", "at": listed["at"],
        "files": listed["files"], "action": {"kind": "move",
            "target": {"kind": "new", "name": "Recovered output"}},
    });
    let app = fixture.app.clone();
    let source = fixture.output("Data/textures/captured.txt");
    let _temp = fixture.temp;
    drop(fixture.workspace);
    let cut = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "overwrite_recovers_interrupted_move_after_verified_publication",
        ])
        .env("MARDUK_TEST_SAVE_CUT_POINT", "after_target_confirmed")
        .env("MARDUK_OVERWRITE_CUT_APP", &app)
        .env("MARDUK_OVERWRITE_CUT_ARGS", args.to_string())
        .output()
        .unwrap();
    assert_eq!(cut.status.code(), Some(42), "{cut:?}");
    assert_eq!(fs::read(&source).unwrap(), CAPTURED);

    let _reopened = Workspace::open(&app).unwrap();
    assert!(!source.exists());
    let files = payload_named(&app.join("mods"), "captured.txt");
    assert_eq!(files.len(), 1);
    assert_eq!(fs::read(&files[0]).unwrap(), CAPTURED);
}

fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}
