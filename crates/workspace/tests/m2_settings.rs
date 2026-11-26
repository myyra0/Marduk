//! Frozen M2-H01 settings/plugin oracle.
//!
//! These witnesses drive the composed workspace service on disposable app,
//! installation and settings trees. Native cases that require a qualified
//! volume live in `crates/storage/tests/native_effects.rs`.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use marduk_workspace::{Envelope, Workspace};
use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

const MODE: &str = "linux_hardlink";

fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("unexpected error: {error:?}"),
    }
}

fn expect_error(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result } => panic!("unexpected success: {result}"),
        Envelope::Error { error } => serde_json::to_value(error).unwrap(),
    }
}

fn code(error: &Value) -> &str {
    error["code"].as_str().unwrap_or_default()
}

/// One TES4 header with the reviewed flags and `MAST` subrecords.
fn plugin(flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut data = Vec::new();
    for master in masters {
        data.extend_from_slice(b"MAST");
        data.extend_from_slice(&((master.len() + 1) as u16).to_le_bytes());
        data.extend_from_slice(master.as_bytes());
        data.push(0);
    }
    let mut out = b"TES4".to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&data);
    out
}

struct Fixture {
    _temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    settings: PathBuf,
    workspace: Workspace,
    installation_id: u64,
    profile_id: u64,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        let settings = temp.path().join("settings");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::create_dir_all(settings.join("PluginSettings")).unwrap();
        fs::create_dir_all(settings.join("GameIni")).unwrap();
        fs::write(settings.join("PluginSettings/plugins.txt"), b"").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        let mut fixture = Self {
            _temp: temp,
            app,
            game,
            settings,
            workspace,
            installation_id: 0,
            profile_id: 0,
        };
        fixture.setup();
        fixture
    }

    fn send(&mut self, op: &str, args: Value) -> Envelope<Value> {
        self.workspace
            .dispatch(serde_json::from_value(json!({ "op": op, "args": args })).unwrap())
    }

    fn setup(&mut self) {
        let status =
            expect_ok(self.send("setup", json!({ "gameDir": self.game.to_str().unwrap() })));
        self.installation_id = status["installation"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        self.profile_id = status["profile"]["id"].as_str().unwrap().parse().unwrap();
        self.workspace.proof().set_settings_paths(
            self.installation_id,
            self.settings.join("PluginSettings"),
            self.settings.join("GameIni"),
        );
    }

    fn status(&mut self) -> Value {
        expect_ok(self.send("status", json!({})))
    }

    fn token(&mut self) -> String {
        self.status()["profile"]["revision"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn header_at(&mut self) -> String {
        expect_ok(self.send(
            "profile_view",
            json!({ "profileId": self.profile_id.to_string() }),
        ))["profile"]["at"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn profile_dir(&self, profile: u64) -> PathBuf {
        self.app.join("profiles").join(profile.to_string())
    }

    fn write_profile(&self, profile: u64, name: &str, bytes: &[u8]) {
        fs::write(self.profile_dir(profile).join(name), bytes).unwrap();
    }

    fn write_loadorder(&self, loadorder: &str) {
        self.write_profile(self.profile_id, "loadorder.txt", loadorder.as_bytes());
    }

    fn live_plugins(&self) -> PathBuf {
        self.settings.join("PluginSettings/plugins.txt")
    }

    fn live_ini(&self, name: &str) -> PathBuf {
        self.settings.join("GameIni").join(name)
    }

    fn write_live_plugins(&self, bytes: &[u8]) {
        fs::write(self.live_plugins(), bytes).unwrap();
    }

    fn write_live_ini(&self, name: &str, bytes: &[u8]) {
        fs::write(self.live_ini(name), bytes).unwrap();
    }

    fn preview_full(&mut self) -> Envelope<Value> {
        let token = self.token();
        self.send(
            "deploy_preview",
            json!({ "atRevision": token, "mode": MODE, "settings": "full" }),
        )
    }

    fn preview_assets(&mut self) -> Envelope<Value> {
        let token = self.token();
        self.send(
            "deploy_preview",
            json!({ "atRevision": token, "mode": MODE, "settings": "assets_only" }),
        )
    }

    fn apply(&mut self, preview: &Value) -> Envelope<Value> {
        self.send(
            "deploy_apply",
            json!({ "planId": preview["id"].as_str().unwrap() }),
        )
    }

    fn deploy_full(&mut self) -> Value {
        let preview = expect_ok(self.preview_full());
        expect_ok(self.apply(&preview))
    }

    fn restore(&mut self) -> Envelope<Value> {
        self.send(
            "restore",
            json!({ "installationId": self.installation_id.to_string() }),
        )
    }

    fn recover(&mut self) -> Envelope<Value> {
        self.send(
            "recover",
            json!({ "installationId": self.installation_id.to_string() }),
        )
    }

    /// Import one archive of top-level plugin files.
    fn import_plugins(&mut self, records: &[(String, Vec<u8>)]) -> Value {
        let zip = self.app.join("plugins.zip");
        let built: Vec<Record> = records
            .iter()
            .map(|(name, bytes)| Record::file(name.as_bytes(), bytes))
            .collect();
        fs::write(&zip, ClassicZip::new(&built).bytes).unwrap();
        let token = self.token();
        let prepared = expect_ok(self.send(
            "import_preview",
            json!({
                "archive": zip.to_str().unwrap(),
                "profileId": self.profile_id.to_string(),
                "at": token,
                "target": { "kind": "append", "name": "Plugins" },
            }),
        ));
        expect_ok(self.send("import_apply", json!({ "importId": prepared["id"] })))
    }

    fn ccc(&self, body: &str) {
        fs::write(self.game.join("Skyrim.ccc"), body.as_bytes()).unwrap();
    }

    fn add_installation(&mut self, label: &str, plugins: &Path, ini: &Path) -> u64 {
        let game = self._temp.path().join(label);
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        let status = expect_ok(self.send("setup", json!({ "gameDir": game.to_str().unwrap() })));
        let id = status["installation"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        self.installation_id = id;
        self.profile_id = status["profile"]["id"].as_str().unwrap().parse().unwrap();
        self.workspace
            .proof()
            .set_settings_paths(id, plugins.to_path_buf(), ini.to_path_buf());
        id
    }

    fn create_profile(&mut self, name: &str) -> u64 {
        let view = expect_ok(self.send(
            "create_profile",
            json!({
                "installationId": self.installation_id.to_string(),
                "name": name,
            }),
        ));
        view["profile"]["id"].as_str().unwrap().parse().unwrap()
    }

    fn select_profile(&mut self, profile: u64) {
        expect_ok(self.send(
            "select_profile",
            json!({
                "installationId": self.installation_id.to_string(),
                "profileId": profile.to_string(),
            }),
        ));
        self.profile_id = profile;
    }

    fn pending_operation(&mut self) -> Option<Value> {
        self.status()["pending"]
            .as_object()
            .cloned()
            .map(Value::Object)
    }

    fn operation(&mut self, id: &str) -> Value {
        expect_ok(self.send("operation", json!({ "operationId": id })))
    }

    fn _temp_dir(&self) -> PathBuf {
        self._temp.path().to_path_buf()
    }

    fn reopen(&mut self) {
        self.workspace = Workspace::open(&self.app).unwrap();
        self.workspace.proof().set_settings_paths(
            self.installation_id,
            self.settings.join("PluginSettings"),
            self.settings.join("GameIni"),
        );
    }
}

const FIXTURE_LOADORDER: &str = "*Unofficial Skyrim Special Edition Patch.esp\n\
Lanterns Of Skyrim II.esm\n\
*Weapons Armor Clothing & Clothes.esp\n\
*MasterFlagged.esp\n\
*Alternate Start - Live Another Life.esp\n\
*WaS - Master.esm\n\
Disabled Mod.esp\n\
*WaS - Patch.esp\n";

const FIXTURE_CCC: &str = "Skyrim.esm\nUpdate.esm\nDawnguard.esm\nHearthFires.esm\nDragonborn.esm\n\
ccBGSSSE001-Fish.esm\nccQDRSSE001-SurvivalMode.esl\nccBGSSSE037-Curios.esl\n\
ccBGSSSE025-AdvDSGS.esm\n_ResourcePack.esl\n";

const FIXTURE_EXPECTED: &[u8] = b"Lanterns Of Skyrim II.esm\n\
*MasterFlagged.esp\n\
*WaS - Master.esm\n\
*Other.esp\n\
UnrelatedDisable.esp\n\
*Unofficial Skyrim Special Edition Patch.esp\n\
*Weapons Armor Clothing & Clothes.esp\n\
*Alternate Start - Live Another Life.esp\n\
Disabled Mod.esp\n\
*WaS - Patch.esp\n";

fn fixture_plugins() -> Vec<(String, Vec<u8>)> {
    vec![
        (
            "Unofficial Skyrim Special Edition Patch.esp".to_owned(),
            plugin(0, &[]),
        ),
        ("Lanterns Of Skyrim II.esm".to_owned(), plugin(0, &[])),
        (
            "Weapons Armor Clothing & Clothes.esp".to_owned(),
            plugin(0, &[]),
        ),
        ("MasterFlagged.esp".to_owned(), plugin(0x1, &[])),
        (
            "Alternate Start - Live Another Life.esp".to_owned(),
            plugin(0, &[]),
        ),
        ("WaS - Master.esm".to_owned(), plugin(0, &[])),
        ("Disabled Mod.esp".to_owned(), plugin(0, &[])),
        (
            "WaS - Patch.esp".to_owned(),
            plugin(0, &["WaS - Master.esm", "Update.esm"]),
        ),
    ]
}

fn fixture_full() -> Fixture {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&fixture_plugins());
    fixture.write_loadorder(FIXTURE_LOADORDER);
    fixture.ccc(FIXTURE_CCC);
    fixture.write_live_plugins(b"# manual list\n*Other.esp\nUnrelatedDisable.esp\n");
    fixture
}

#[test]
fn plugins_bytes_match_captured_fixture() {
    let mut fixture = fixture_full();
    let operation = fixture.deploy_full();
    assert_eq!(operation["phase"], json!("completed"), "{operation}");
    let bytes = fs::read(fixture.live_plugins()).unwrap();
    assert_eq!(
        bytes, FIXTURE_EXPECTED,
        "the generated payload is byte exact"
    );
    assert_eq!(bytes.len(), 253);
}

#[test]
fn implicit_and_ccc_entries_not_written() {
    let mut fixture = fixture_full();
    fixture.write_live_plugins(
        b"Skyrim.esm\n*Update.esm\nccBGSSSE001-Fish.esm\n*Other.esp\n# comment\n",
    );
    let preview = expect_ok(fixture.preview_full());
    let ignored: Vec<&str> = preview["ignoredLiveEntries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(ignored.contains(&"Skyrim.esm"));
    assert!(ignored.contains(&"ccBGSSSE001-Fish.esm"));
    assert!(ignored.contains(&"# comment"));

    // The view marks implicit rows once and the edit refuses an implicit name.
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    let rows = view["profile"].as_array().unwrap();
    let update_rows: Vec<&Value> = rows
        .iter()
        .filter(|row| row["name"] == json!("Update.esm"))
        .collect();
    assert_eq!(update_rows.len(), 1, "implicit rows are not duplicated");
    assert_eq!(update_rows[0]["implicit"], json!(true));
    assert_eq!(update_rows[0]["enabled"], json!(true));
    let at = view["at"].as_str().unwrap().to_owned();
    let error = expect_error(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [{ "name": "Update.esm", "enabled": false }],
        }),
    ));
    assert_eq!(code(&error), "InvalidOrder", "{error}");

    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    for name in [
        "Skyrim.esm",
        "Update.esm",
        "ccBGSSSE001-Fish.esm",
        "_ResourcePack.esl",
    ] {
        assert!(
            !bytes
                .lines()
                .any(|line| line.trim_start_matches('*') == name),
            "{name} is implicit"
        );
    }
}

#[test]
fn implicit_plugins_shipped_by_a_mod_are_not_written() {
    let mut fixture = Fixture::new();
    fixture.ccc("_ResourcePack.esl\n");
    fixture.import_plugins(&[
        ("Update.esm".to_owned(), plugin(0, &[])),
        ("_ResourcePack.esl".to_owned(), plugin(0, &[])),
        ("Cleaned.esp".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("*Update.esm\n*_ResourcePack.esl\n*Cleaned.esp\n");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    assert_eq!(bytes, "*Cleaned.esp\n");
    for name in ["Update.esm", "_ResourcePack.esl"] {
        assert!(
            !bytes
                .lines()
                .any(|line| line.trim_start_matches('*') == name),
            "{name} is implicit even when a managed mod ships it"
        );
    }

    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    for name in ["Update.esm", "_ResourcePack.esl"] {
        let rows: Vec<&Value> = view["profile"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["name"] == json!(name))
            .collect();
        assert_eq!(rows.len(), 1, "{name} appears once");
        assert_eq!(rows[0]["implicit"], json!(true), "{name} is implicit");
    }
}

#[test]
fn disabled_loadorder_plugin_is_not_preserved_from_live() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("A.esp\n");
    fixture.write_live_plugins(b"*A.esp\n*Other.esp\n");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    assert_eq!(
        bytes, "*Other.esp\n",
        "a profile-controlled disabled plugin is removed; an unrelated live line stays"
    );
}

#[test]
fn plugin_view_survives_missing_ini_root() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"*Other.esp\n");
    fs::remove_dir_all(fixture.settings.join("GameIni")).unwrap();
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    assert_eq!(view["live"]["absent"], json!(false));
    assert_eq!(view["live"]["entries"][0]["name"], json!("Other.esp"));
    let at = view["at"].as_str().unwrap().to_owned();
    let edited = expect_ok(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [{ "name": "One.esp", "enabled": false }],
        }),
    ));
    assert_eq!(edited["live"]["entries"][0]["name"], json!("Other.esp"));
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"*Other.esp\n");
}

#[test]
fn settings_missing_root_at_apply_is_unavailable_without_writes() {
    // A missing INI root after Preview: Apply refuses with no write.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"original\n");
    let preview = expect_ok(fixture.preview_full());
    fs::remove_dir_all(fixture.settings.join("GameIni")).unwrap();
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"original\n");
    assert!(fixture.pending_operation().is_none());

    // A missing plugin root after Preview: Apply refuses and does not recreate it.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"original\n");
    let preview = expect_ok(fixture.preview_full());
    let plugins = fixture.settings.join("PluginSettings");
    fs::remove_dir_all(&plugins).unwrap();
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    assert!(!plugins.exists(), "nothing is created in a settings root");
}

#[test]
fn settings_missing_root_at_restore_is_unavailable_without_writes() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"original\n");
    fixture.deploy_full();
    let live_before = fs::read(fixture.live_plugins()).unwrap();
    fs::remove_dir_all(fixture.settings.join("GameIni")).unwrap();
    let error = expect_error(fixture.restore());
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
}

#[test]
fn settings_missing_root_at_recover_is_unavailable_without_writes() {
    let _hooks = lock_cut_hooks();
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.import_plugins(&[("textures/x.dds".to_owned(), b"x\n".to_vec())]);
    CUT_EFFECTS.store(0, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(panic_second_cut_effect);
    let preview = expect_ok(fixture.preview_full());
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.send(
            "deploy_apply",
            json!({ "planId": preview["id"].as_str().unwrap() }),
        )
    }));
    let pending = fixture
        .pending_operation()
        .expect("a cut leaves pending work");
    fixture.reopen();
    fs::remove_dir_all(fixture.settings.join("GameIni")).unwrap();
    let blocked = expect_ok(fixture.recover());
    assert_eq!(
        blocked["blocker"]["code"],
        json!("TargetUnavailable"),
        "{blocked}"
    );
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    let operation = fixture.operation(pending["id"].as_str().unwrap());
    assert_eq!(operation["blocker"]["code"], json!("TargetUnavailable"));
}

#[test]
fn master_flag_and_esl_grouping() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("A.esl".to_owned(), plugin(0, &[])),
        ("B.esp".to_owned(), plugin(0x200, &[])),
        ("C.esp".to_owned(), plugin(0x1, &[])),
        ("D.esp".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("*D.esp\n*B.esp\n*C.esp\n*A.esl\n");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    assert_eq!(bytes, "*C.esp\n*A.esl\n*D.esp\n*B.esp\n");
}

#[test]
fn new_plugin_defaults_enabled_in_group() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("NewMaster.esm".to_owned(), plugin(0, &[])),
        ("NewDependent.esp".to_owned(), plugin(0, &["NewMaster.esm"])),
    ]);
    fixture.write_loadorder("");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    assert_eq!(bytes, "*NewMaster.esm\n*NewDependent.esp\n");
}

#[test]
fn unrelated_live_plugins_preserved() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Managed.esp".to_owned(), plugin(0, &[]))]);
    fixture.write_loadorder("*Managed.esp\n");
    fixture.write_live_plugins(b"Other.esp\n*UnrelatedDisable.esp\n# manual\n");
    let preview = expect_ok(fixture.preview_full());
    assert_eq!(preview["ignoredLiveEntries"], json!(["# manual"]));
    expect_ok(fixture.apply(&preview));
    let bytes = String::from_utf8(fs::read(fixture.live_plugins()).unwrap()).unwrap();
    assert_eq!(bytes, "Other.esp\n*UnrelatedDisable.esp\n*Managed.esp\n");
}

#[test]
fn missing_master_refuses_without_writes() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("NeedsAbsent.esp".to_owned(), plugin(0, &["Absent.esm"]))]);
    fixture.write_loadorder("*NeedsAbsent.esp\n");
    let before = fs::read(fixture.live_plugins()).unwrap();
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
    assert!(!fixture.app.join("effects/ops").exists());

    // An explicitly disabled master is also a missing prerequisite.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Master.esm".to_owned(), plugin(0, &[])),
        ("Dependent.esp".to_owned(), plugin(0, &["Master.esm"])),
    ]);
    fixture.write_loadorder("Master.esm\n*Dependent.esp\n");
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
}

#[test]
fn impossible_order_refuses_without_writes() {
    // A non-master above its master.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Dependent.esp".to_owned(), plugin(0, &["Master.esm"])),
        ("Master.esm".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("*Dependent.esp\n*Master.esm\n");
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "InvalidOrder", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    assert!(!fixture.app.join("effects/ops").exists());

    // A master that depends on a non-master.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Master.esm".to_owned(), plugin(0x1, &["Plain.esp"])),
        ("Plain.esp".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("*Plain.esp\n*Master.esm\n");
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "InvalidOrder", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    assert!(!fixture.app.join("effects/ops").exists());

    // A dependency cycle among new managed plugins.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("A.esp".to_owned(), plugin(0, &["B.esp"])),
        ("B.esp".to_owned(), plugin(0, &["A.esp"])),
    ]);
    fixture.write_loadorder("");
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "InvalidOrder", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    assert!(!fixture.app.join("effects/ops").exists());
}

#[test]
fn unreadable_plugin_header_refuses_full_preview_without_a_plan() {
    let mut oversized_header = b"TES4".to_vec();
    oversized_header.extend_from_slice(&((16 * 1024 * 1024u32) + 1).to_le_bytes());
    oversized_header.extend_from_slice(&[0u8; 16]);
    for (label, plugin_bytes) in [
        ("corrupt TES4", b"BROKEN".to_vec()),
        ("declared body above 16 MiB", oversized_header),
    ] {
        // The plugin is synthetic; no game install or live settings file is read
        // beyond the fixture's own allowed roots.
        let mut fixture = Fixture::new();
        fixture.import_plugins(&[("Broken.esp".to_owned(), plugin_bytes)]);
        fixture.write_loadorder("*Broken.esp\n");
        let before_plugins = fs::read(fixture.live_plugins()).unwrap();
        let before_ini = fs::read(fixture.live_ini("Skyrim.ini")).unwrap_or_default();
        let error = expect_error(fixture.preview_full());
        assert_eq!(code(&error), "UnsupportedTarget", "{label}: {error}");
        assert!(
            fixture.pending_operation().is_none(),
            "{label} publishes no plan"
        );
        assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before_plugins);
        assert_eq!(
            fs::read(fixture.live_ini("Skyrim.ini")).unwrap_or_default(),
            before_ini
        );
        assert!(
            !fixture.app.join("effects/ops").exists(),
            "{label} creates no effects"
        );
    }
}

#[test]
fn cp1252_names_and_unencodable_refusal() {
    // The live pre-image is CP1252; an unrelated name keeps its exact encoding.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"*Caf\xe9.esp\n");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        b"*Caf\xe9.esp\n",
        "CP1252, not UTF-8"
    );

    // A name outside the CP1252 repertoire is a typed refusal. Portable mod
    // targets are ASCII, so this is proved at the pure encoder seam.
    assert_eq!(
        marduk_games::skyrim_se::encode_cp1252("日本語.esp"),
        Err(marduk_games::skyrim_se::PluginError::UnsupportedTarget)
    );
}

#[test]
fn plugin_view_reads_only_and_edit_writes_loadorder() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("One.esp".to_owned(), plugin(0, &[])),
        ("Two.esp".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("*One.esp\nTwo.esp\n");
    let before = fs::read(fixture.live_plugins()).unwrap();
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
    let first_managed = view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["implicit"] == json!(false))
        .expect("a managed row");
    assert_eq!(first_managed["name"], json!("One.esp"));
    assert_eq!(first_managed["enabled"], json!(true));
    let at = view["at"].as_str().unwrap().to_owned();

    // A locked profile refuses the edit and leaves the live file untouched.
    let revision = fixture.header_at();
    expect_ok(fixture.send(
        "edit_profile",
        json!({
            "profileId": fixture.profile_id.to_string(),
            "at": revision,
            "patch": { "locked": true },
        }),
    ));
    let error = expect_error(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [
                { "name": "Two.esp", "enabled": false },
                { "name": "One.esp", "enabled": true },
            ],
        }),
    ));
    assert_eq!(code(&error), "ProfileLocked", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
    let revision = fixture.header_at();
    expect_ok(fixture.send(
        "edit_profile",
        json!({
            "profileId": fixture.profile_id.to_string(),
            "at": revision,
            "patch": { "locked": false },
        }),
    ));

    // A duplicate name is not a permutation.
    let error = expect_error(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [
                { "name": "One.esp", "enabled": true },
                { "name": "One.esp", "enabled": false },
            ],
        }),
    ));
    assert_eq!(code(&error), "InvalidOrder", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);

    // Stale token.
    let error = expect_error(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": "0".repeat(64),
            "entries": [
                { "name": "Two.esp", "enabled": false },
                { "name": "One.esp", "enabled": true },
            ],
        }),
    ));
    assert_eq!(code(&error), "StalePlan", "{error}");

    // Non-permutation.
    let error = expect_error(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [{ "name": "Two.esp", "enabled": false }],
        }),
    ));
    assert_eq!(code(&error), "InvalidOrder", "{error}");

    let edited = expect_ok(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [
                { "name": "Two.esp", "enabled": false },
                { "name": "One.esp", "enabled": true },
            ],
        }),
    ));
    let first_managed = edited["profile"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["implicit"] == json!(false))
        .expect("a managed row");
    assert_eq!(first_managed["name"], json!("Two.esp"));
    assert_eq!(first_managed["enabled"], json!(false));
    let loadorder = fs::read_to_string(
        fixture
            .profile_dir(fixture.profile_id)
            .join("loadorder.txt"),
    )
    .unwrap();
    assert_eq!(loadorder, "Two.esp\n*One.esp\n");
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        before,
        "live untouched"
    );
}

#[test]
fn plugin_view_and_edit_ignore_deploy_legality() {
    // A missing master is visible and editable; Preview still refuses.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("NeedsAbsent.esp".to_owned(), plugin(0, &["Absent.esm"]))]);
    fixture.write_loadorder("*NeedsAbsent.esp\n");
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    let at = view["at"].as_str().unwrap().to_owned();
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    let edited = expect_ok(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [{ "name": "NeedsAbsent.esp", "enabled": false }],
        }),
    ));
    let row = edited["profile"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == json!("NeedsAbsent.esp"))
        .expect("the managed row");
    assert_eq!(row["enabled"], json!(false));

    // Disabling a master is viewable/editable; Preview still refuses.
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Master.esm".to_owned(), plugin(0, &[])),
        ("Dependent.esp".to_owned(), plugin(0, &["Master.esm"])),
    ]);
    fixture.write_loadorder("*Master.esm\n*Dependent.esp\n");
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    let at = view["at"].as_str().unwrap().to_owned();
    let edited = expect_ok(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": at,
            "entries": [
                { "name": "Master.esm", "enabled": false },
                { "name": "Dependent.esp", "enabled": true },
            ],
        }),
    ));
    let master = edited["profile"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == json!("Master.esm"))
        .expect("the disabled master row");
    assert_eq!(master["enabled"], json!(false));
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "MissingPrerequisite", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
}

#[test]
fn settings_apply_stale_after_loadorder_edit() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"");
    let preview = expect_ok(fixture.preview_full());
    fixture.write_profile(fixture.profile_id, "loadorder.txt", b"*One.esp\n*Two.esp\n");
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");

    // A profile INI edit after Preview is stale in the same way.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"one\n");
    fixture.write_live_ini("Skyrim.ini", b"live\n");
    let preview = expect_ok(fixture.preview_full());
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"two\n");
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(fs::read(fixture.live_ini("Skyrim.ini")).unwrap(), b"live\n");
}

#[test]
fn settings_copy_not_link_in_hardlink_mode() {
    use std::os::unix::fs::MetadataExt;

    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_live_ini("Skyrim.ini", b"original\n");
    let operation = fixture.deploy_full();
    let op = operation["id"].as_str().unwrap();
    let live = fixture.live_plugins();
    let live_ini = fixture.live_ini("Skyrim.ini");
    let profile_ini = fixture.profile_dir(fixture.profile_id).join("Skyrim.ini");
    let plugin_stage = fixture.settings.join(format!(
        ".marduk-settings-plugin_settings-{op}/0/forward/stage"
    ));
    let ini_stage = fixture
        .settings
        .join(format!(".marduk-settings-game_ini-{op}/1/forward/stage"));
    assert!(plugin_stage.exists(), "{plugin_stage:?}");
    assert!(ini_stage.exists(), "{ini_stage:?}");

    // The deployed objects are copies: neither a link to the operation-owned
    // stage nor to the profile file that supplied the reviewed bytes.
    let plugin_meta = fs::metadata(&live).unwrap();
    assert_eq!(plugin_meta.nlink(), 1);
    assert_ne!(
        plugin_meta.ino(),
        fs::metadata(&plugin_stage).unwrap().ino(),
        "plugins.txt is copied from the stage, never linked"
    );
    let ini_meta = fs::metadata(&live_ini).unwrap();
    assert_eq!(ini_meta.nlink(), 1);
    assert_ne!(
        ini_meta.ino(),
        fs::metadata(&profile_ini).unwrap().ino(),
        "the live INI is not linked to the profile INI"
    );
    assert_ne!(
        ini_meta.ino(),
        fs::metadata(&ini_stage).unwrap().ino(),
        "the live INI is copied from the stage, never linked"
    );

    // A later live edit stays outside the profile.
    assert!(
        !fixture
            .profile_dir(fixture.profile_id)
            .join("plugins.txt")
            .exists()
    );
    let before = fs::read(&live).unwrap();
    fs::write(&live, b"*Changed.esp\n").unwrap();
    assert_eq!(fs::read(&live).unwrap(), b"*Changed.esp\n");
    assert_ne!(before, fs::read(&live).unwrap());
    assert_eq!(fs::read(&profile_ini).unwrap(), b"profile\n");
    fs::write(&live_ini, b"changed\n").unwrap();
    assert_eq!(fs::read(&profile_ini).unwrap(), b"profile\n");
}

#[test]
fn settings_deploy_writes_ini_and_reports_roles() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_live_ini("Skyrim.ini", b"original\n");
    let preview = expect_ok(fixture.preview_full());
    assert_eq!(preview["plugins"]["role"], json!("plugin_settings"));
    assert_eq!(preview["ini"][0]["role"], json!("game_ini"));
    expect_ok(fixture.apply(&preview));
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"profile\n"
    );
}

#[test]
fn settings_deploy_cut_after_first_settings_write_rolls_back() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"original\n");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_live_ini("Skyrim.ini", b"original-ini\n");
    SETTINGS_CUT_EFFECTS.store(0, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(panic_second_settings_cut_effect);
    let preview = expect_ok(fixture.preview_full());
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.send(
            "deploy_apply",
            json!({ "planId": preview["id"].as_str().unwrap() }),
        )
    }));
    fixture
        .pending_operation()
        .expect("a cut leaves pending work");
    fixture.reopen();
    let rolled = expect_ok(fixture.recover());
    assert_eq!(rolled["phase"], json!("rolled_back"), "{rolled}");
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        b"original\n",
        "the first settings write is rolled back to its original bytes"
    );
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original-ini\n",
        "the second settings write never ran"
    );
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
}

#[test]
fn restore_copies_live_ini_then_returns_original() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_profile(fixture.profile_id, "SkyrimPrefs.ini", b"uninvolved\n");
    fixture.write_live_ini("Skyrim.ini", b"original\n");
    fixture.write_live_ini("SkyrimPrefs.ini", b"untouched\n");
    let deployed_profile = fixture.profile_id;
    fixture.deploy_full();
    let other = fixture.create_profile("B");
    fixture.select_profile(other);
    fixture.write_live_ini("Skyrim.ini", b"game\n");
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(
        fs::read(fixture.profile_dir(deployed_profile).join("Skyrim.ini")).unwrap(),
        b"game\n",
        "the live state wins in the deployed profile, not the current selection"
    );
    assert!(
        !fixture.profile_dir(other).join("Skyrim.ini").exists(),
        "the currently selected profile is not the capture destination"
    );
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original\n"
    );
    assert_eq!(
        fs::read(fixture.live_ini("SkyrimPrefs.ini")).unwrap(),
        b"untouched\n"
    );
    let second = expect_ok(fixture.restore());
    assert_eq!(second["outcome"], json!("noActiveDeployment"));
}

/// Tests that share the process-global cut counters must not overlap, or one
/// test's reset makes another test's cut land on the wrong effect.
static CUT_HOOKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn lock_cut_hooks() -> std::sync::MutexGuard<'static, ()> {
    // A cut panics while the guard is held, so the mutex is routinely poisoned.
    CUT_HOOKS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

static CUT_EFFECTS: AtomicUsize = AtomicUsize::new(0);
static SETTINGS_CUT_EFFECTS: AtomicUsize = AtomicUsize::new(0);
static RESTORE_EFFECTS: AtomicUsize = AtomicUsize::new(0);
static EDIT_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
static EDITED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn panic_second_cut_effect() {
    if CUT_EFFECTS.fetch_add(1, Ordering::SeqCst) == 1 {
        panic!("proof deploy cut");
    }
}

fn panic_second_settings_cut_effect() {
    if SETTINGS_CUT_EFFECTS.fetch_add(1, Ordering::SeqCst) == 1 {
        panic!("proof settings deploy cut");
    }
}

fn panic_third_restore_effect() {
    if RESTORE_EFFECTS.fetch_add(1, Ordering::SeqCst) == 2 {
        panic!("proof restore cut");
    }
}

fn edit_live_plugins_once() {
    if !EDITED.swap(true, Ordering::SeqCst) {
        fs::write(EDIT_PATH.get().expect("edit path"), b"*Edited.esp\n").unwrap();
    }
}

#[test]
fn settings_selection_cannot_redirect_old_effect() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("*One.esp\n");
    fixture.write_live_plugins(b"# pre\n");
    let a = fixture.profile_id;
    let b = fixture.create_profile("B");
    fixture.select_profile(a);
    let preview = expect_ok(fixture.preview_full());
    let before = fs::read(fixture.live_plugins()).unwrap();

    // A selection change is stale even when the other profile is empty.
    fixture.select_profile(b);
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "StalePlan", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);

    // A wrong plan id is refused and never redirected.
    fixture.select_profile(a);
    let error = expect_error(fixture.send("deploy_apply", json!({ "planId": "999" })));
    assert_eq!(code(&error), "StalePlan", "{error}");

    let first = expect_ok(fixture.apply(&preview));
    assert_eq!(first["phase"], json!("completed"));
    let replay = expect_ok(fixture.apply(&preview));
    assert_eq!(replay["id"], first["id"]);
    assert_eq!(replay["phase"], json!("completed"));
    assert_eq!(replay["generationId"], first["generationId"]);
    let status = fixture.status();
    assert_eq!(status["activeGenerationId"], first["generationId"]);
}

#[test]
fn settings_shared_root_refuses_second_full() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    let a = fixture.installation_id;
    let a_profile = fixture.profile_id;
    let plugins_a = fixture.settings.join("PluginSettings");
    let shared_ini = fixture._temp_dir().join("shared-ini");
    let distinct_plugins = fixture._temp_dir().join("b-plugins");
    let distinct_ini = fixture._temp_dir().join("b-ini");
    fs::create_dir_all(&shared_ini).unwrap();
    fs::create_dir_all(&distinct_plugins).unwrap();
    fs::create_dir_all(&distinct_ini).unwrap();
    fs::write(shared_ini.join("Skyrim.ini"), b"shared\n").unwrap();
    fs::write(distinct_plugins.join("plugins.txt"), b"*BPlugin.esp\n").unwrap();
    fs::write(distinct_ini.join("Skyrim.ini"), b"b\n").unwrap();

    // Same plugin identity in two registrations.
    let b = fixture.add_installation("Skyrim B", &plugins_a, &shared_ini);
    let before = fs::read(fixture.live_plugins()).unwrap();
    let error = expect_error(fixture.preview_full());
    assert_eq!(code(&error), "Busy", "{error}");
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("Skyrim Special Edition"),
        "{error}"
    );
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
    assert!(!fixture.app.join("effects/ops").exists());
    // Assets-only is a separate explicit choice; it is not substituted.
    assert!(fixture.preview_assets().is_ok());

    // Distinct roots deploy and restore.
    fixture
        .workspace
        .proof()
        .set_settings_paths(b, distinct_plugins.clone(), distinct_ini.clone());
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"b-profile\n");
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    assert_eq!(
        fs::read(distinct_plugins.join("plugins.txt")).unwrap(),
        b"*BPlugin.esp\n",
        "B's own non-empty plugin payload is deployed"
    );
    assert_eq!(
        fs::read(distinct_ini.join("Skyrim.ini")).unwrap(),
        b"b-profile\n",
        "B's profile INI is deployed to its own INI root"
    );
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        before,
        "A settings untouched"
    );
    assert_eq!(
        fs::read(shared_ini.join("Skyrim.ini")).unwrap(),
        b"shared\n"
    );
    assert_eq!(
        fs::read(distinct_ini.join("Skyrim.ini")).unwrap(),
        b"b\n",
        "B's original INI bytes are restored"
    );
    assert_eq!(
        fs::read(fixture.profile_dir(fixture.profile_id).join("Skyrim.ini")).unwrap(),
        b"b-profile\n",
        "the live INI was captured into B's profile"
    );

    // Apply-side sharing: A has a valid full preview on distinct roots; a
    // registration added afterwards may share A's plugin directory, but Apply
    // refuses before any effect or live write.
    expect_ok(fixture.send(
        "select_installation",
        json!({ "installationId": a.to_string() }),
    ));
    fixture.profile_id = a_profile;
    let preview = expect_ok(fixture.preview_full());
    let c_ini = fixture._temp_dir().join("c-ini");
    fs::create_dir_all(&c_ini).unwrap();
    fixture.add_installation("Skyrim Shared C", &plugins_a, &c_ini);
    expect_ok(fixture.send(
        "select_installation",
        json!({ "installationId": a.to_string() }),
    ));
    fixture.profile_id = a_profile;
    let effects_before = effect_names(&fixture.app);
    let live_before = fs::read(fixture.live_plugins()).unwrap();
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "Busy", "{error}");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
    assert_eq!(
        effect_names(&fixture.app),
        effects_before,
        "Apply wrote no effect"
    );
    assert!(fixture.pending_operation().is_none());
}

fn effect_names(app: &Path) -> Vec<std::ffi::OsString> {
    let mut names: Vec<_> = fs::read_dir(app.join("effects"))
        .map(|entries| {
            entries
                .map(|entry| entry.unwrap().file_name())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    names.sort();
    names
}

#[test]
fn settings_roots_survive_one_installation_moved() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.deploy_full();
    let a = fixture.installation_id;
    let b_plugins = fixture._temp_dir().join("b2-plugins");
    let b_ini = fixture._temp_dir().join("b2-ini");
    fs::create_dir_all(&b_plugins).unwrap();
    fs::create_dir_all(&b_ini).unwrap();
    fs::write(b_plugins.join("plugins.txt"), b"").unwrap();
    let b = fixture.add_installation("Skyrim Moved B", &b_plugins, &b_ini);
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));

    // Move A's installation root away.
    let moved = fixture.game.with_extension("moved");
    fs::rename(&fixture.game, &moved).unwrap();
    let restore_a =
        expect_error(fixture.send("restore", json!({ "installationId": a.to_string() })));
    assert_eq!(code(&restore_a), "TargetUnavailable", "{restore_a}");
    let restore_b = expect_ok(fixture.send("restore", json!({ "installationId": b.to_string() })));
    assert_eq!(restore_b["operation"]["phase"], json!("completed"));
    assert_eq!(fs::read(&b_plugins.join("plugins.txt")).unwrap(), b"");
}

#[test]
fn apply_uses_recorded_settings_identities() {
    let _hooks = lock_cut_hooks();
    // Apply re-proves the recorded settings identities. Moving the INI root
    // after Preview is `TargetUnavailable`, and the replacement is untouched.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"original\n");
    let preview = expect_ok(fixture.preview_full());
    let ini = fixture.settings.join("GameIni");
    let moved = fixture._temp_dir().join("ini-moved");
    fs::rename(&ini, &moved).unwrap();
    fs::create_dir_all(&ini).unwrap();
    fs::write(ini.join("Skyrim.ini"), b"replacement\n").unwrap();
    let error = expect_error(fixture.apply(&preview));
    assert_eq!(code(&error), "TargetUnavailable", "{error}");
    assert_eq!(
        fs::read(ini.join("Skyrim.ini")).unwrap(),
        b"replacement\n",
        "the replacement settings directory is never written"
    );
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"original\n");
    assert!(fixture.pending_operation().is_none());

    // One Data intent and one settings intent, with a cut after Data.
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    // One Data intent and one settings intent, with a cut after Data.
    fixture.import_plugins(&[("textures/x.dds".to_owned(), b"x\n".to_vec())]);
    CUT_EFFECTS.store(0, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(panic_second_cut_effect);
    let token = fixture.token();
    let preview = expect_ok(fixture.send(
        "deploy_preview",
        json!({ "atRevision": token, "mode": MODE, "settings": "full" }),
    ));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.send(
            "deploy_apply",
            json!({ "planId": preview["id"].as_str().unwrap() }),
        )
    }));
    let pending = fixture
        .pending_operation()
        .expect("a cut leaves pending work");
    let op_id = pending["id"].as_str().unwrap().to_owned();
    fixture.reopen();

    // Move the recorded plugin root before recovery.
    let plugins = fixture.settings.join("PluginSettings");
    let moved = fixture._temp_dir().join("plugins-moved");
    fs::rename(&plugins, &moved).unwrap();
    fs::create_dir_all(&plugins).unwrap();
    fs::write(plugins.join("plugins.txt"), b"replacement\n").unwrap();
    let blocked = expect_ok(fixture.recover());
    assert_eq!(
        blocked["blocker"]["code"],
        json!("TargetUnavailable"),
        "{blocked}"
    );
    assert_eq!(
        fs::read(plugins.join("plugins.txt")).unwrap(),
        b"replacement\n",
        "recovery never writes the replacement"
    );
    // Reopen the recorded identities; recovery reopens the recorded roots.
    fs::remove_dir_all(&plugins).unwrap();
    fs::rename(&moved, &plugins).unwrap();
    fixture.reopen();
    let rolled = expect_ok(fixture.recover());
    assert_eq!(rolled["phase"], json!("rolled_back"), "{rolled}");
    assert!(!fixture.game.join("Data/textures/x.dds").exists());
    let operation = fixture.operation(&op_id);
    assert_eq!(operation["captures"].as_array().map_or(0, Vec::len), 0);
}

#[test]
fn restore_failed_ini_capture_keeps_live() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_live_ini("Skyrim.ini", b"original\n");
    fixture.deploy_full();
    fixture.write_live_ini("Skyrim.ini", b"game\n");
    fixture.workspace.proof().fail_next_capture();
    let error = expect_error(fixture.restore());
    assert_eq!(code(&error), "Io", "{error}");
    let pending = fixture
        .pending_operation()
        .expect("a failed capture stays pending");
    let op = fixture.operation(pending["id"].as_str().unwrap());
    assert_eq!(op["blocker"]["code"], json!("Io"), "{op}");
    assert_eq!(op["captures"][0]["phase"], json!("failed"), "{op}");
    assert_eq!(fs::read(fixture.live_ini("Skyrim.ini")).unwrap(), b"game\n");
    assert_eq!(
        fs::read(fixture.profile_dir(fixture.profile_id).join("Skyrim.ini")).unwrap(),
        b"profile\n"
    );
    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered["phase"], json!("completed"), "{recovered}");
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original\n"
    );
    assert_eq!(
        fs::read(fixture.profile_dir(fixture.profile_id).join("Skyrim.ini")).unwrap(),
        b"game\n"
    );
    let op = fixture.operation(pending["id"].as_str().unwrap());
    assert_eq!(op["captures"].as_array().unwrap().len(), 1, "{op}");
}

#[test]
fn restore_deleted_live_ini_records_absence() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile\n");
    fixture.write_profile(fixture.profile_id, "SkyrimPrefs.ini", b"other\n");
    fixture.write_live_ini("Skyrim.ini", b"original\n");
    fixture.write_live_ini("SkyrimPrefs.ini", b"prefs\n");
    fixture.deploy_full();
    fixture.write_live_ini("SkyrimPrefs.ini", b"game\n");
    fs::remove_file(fixture.live_ini("Skyrim.ini")).unwrap();
    let restored = expect_ok(fixture.restore());
    let op = fixture.operation(restored["operation"]["id"].as_str().unwrap());
    let capture = op["captures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|capture| capture["path"] == json!("Skyrim.ini"))
        .expect("a capture row");
    assert_eq!(capture["phase"], json!("absent"));
    assert!(
        !fixture
            .profile_dir(fixture.profile_id)
            .join("Skyrim.ini")
            .exists(),
        "absence is the captured state"
    );
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original\n"
    );
    assert_eq!(
        fs::read(fixture.live_ini("SkyrimPrefs.ini")).unwrap(),
        b"prefs\n"
    );
    assert_eq!(
        fs::read(
            fixture
                .profile_dir(fixture.profile_id)
                .join("SkyrimPrefs.ini")
        )
        .unwrap(),
        b"game\n"
    );
}

#[test]
fn restore_keeps_edited_plugins_as_one_file() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.deploy_full();
    let edited = b"*Edited.esp\nStillHere.esp\n";
    fixture.write_live_plugins(edited);
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    let retained = restored["operation"]["retainedFiles"]
        .as_array()
        .unwrap()
        .iter()
        .find(|file| file["role"] == json!("plugin_settings") && file["slot"] == json!("displaced"))
        .expect("a retained plugin_settings file");
    assert_eq!(
        fs::read(retained["path"].as_str().unwrap()).unwrap(),
        edited
    );
}

#[test]
fn restore_plugin_byte_change_after_observation_is_retained() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.deploy_full();
    EDIT_PATH.set(fixture.live_plugins()).unwrap();
    EDITED.store(false, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(edit_live_plugins_once);
    let error = expect_error(fixture.restore());
    assert_eq!(code(&error), "RecoveryConflict", "{error}");
    let pending = fixture.pending_operation().expect("conflict stays pending");
    let op = fixture.operation(pending["id"].as_str().unwrap());
    assert_eq!(op["blocker"]["code"], json!("RecoveryConflict"), "{op}");
    let slot = fixture
        .settings
        .join(format!(
            ".marduk-settings-plugin_settings-{}",
            pending["id"].as_str().unwrap()
        ))
        .join("0/forward");
    assert_eq!(
        fs::read(slot.join("stage")).unwrap(),
        b"*Edited.esp\n",
        "the new edit is retained"
    );
    let deploy_original = fixture
        .settings
        .join(".marduk-settings-plugin_settings-1")
        .join("0/forward/original");
    assert_eq!(
        fs::read(deploy_original).unwrap(),
        b"",
        "the original is retained"
    );
}

#[test]
fn settings_deploy_cut_after_data_before_settings() {
    let _hooks = lock_cut_hooks();
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.import_plugins(&[("textures/x.dds".to_owned(), b"x\n".to_vec())]);
    CUT_EFFECTS.store(0, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(panic_second_cut_effect);
    let token = fixture.token();
    let preview = expect_ok(fixture.send(
        "deploy_preview",
        json!({ "atRevision": token, "mode": MODE, "settings": "full" }),
    ));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        fixture.send(
            "deploy_apply",
            json!({ "planId": preview["id"].as_str().unwrap() }),
        )
    }));
    let pending = fixture
        .pending_operation()
        .expect("a cut leaves pending work");
    let op_id = pending["id"].as_str().unwrap().to_owned();
    fixture.reopen();
    let rolled = expect_ok(fixture.recover());
    assert_eq!(rolled["phase"], json!("rolled_back"), "{rolled}");
    assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
    assert!(!fixture.game.join("Data/textures/x.dds").exists());
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"");
    let operation = fixture.operation(&op_id);
    assert_eq!(operation["captures"].as_array().map_or(0, Vec::len), 0);
}

#[test]
fn settings_restore_cut_after_capture_and_one_write() {
    let mut fixture = Fixture::new();
    let original_plugins = b"# original list\n*Live.esp\n";
    fixture.write_loadorder("*Managed.esp\n");
    fixture.import_plugins(&[
        ("Managed.esp".to_owned(), plugin(0, &[])),
        ("textures/data.dds".to_owned(), b"data\n".to_vec()),
    ]);
    fixture.write_live_plugins(original_plugins);
    fixture.write_profile(fixture.profile_id, "Skyrim.ini", b"profile-one\n");
    fixture.write_profile(fixture.profile_id, "SkyrimPrefs.ini", b"profile-two\n");
    fixture.write_live_ini("Skyrim.ini", b"original-one\n");
    fixture.write_live_ini("SkyrimPrefs.ini", b"original-two\n");
    fixture.deploy_full();
    let deployed_plugins = fs::read(fixture.live_plugins()).unwrap();
    assert!(
        String::from_utf8_lossy(&deployed_plugins).contains("*Managed.esp"),
        "the deploy wrote a non-empty list before the cut: {deployed_plugins:?}"
    );
    fixture.write_live_ini("Skyrim.ini", b"game-one\n");
    fixture.write_live_ini("SkyrimPrefs.ini", b"game-two\n");
    RESTORE_EFFECTS.store(0, Ordering::SeqCst);
    fixture
        .workspace
        .proof()
        .set_before_effect(panic_third_restore_effect);
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fixture.restore()));
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        original_plugins,
        "the plugins.txt restore effect completed before the cut"
    );
    assert_eq!(
        fs::read(fixture.live_ini("SkyrimPrefs.ini")).unwrap(),
        b"original-two\n",
        "the first INI restore effect completed before the cut"
    );
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "the cut fires before the second INI restore effect"
    );
    let pending = fixture
        .pending_operation()
        .expect("a cut leaves pending work");
    let op_id = pending["id"].as_str().unwrap().to_owned();
    fixture.reopen();
    let completed = expect_ok(fixture.recover());
    assert_eq!(completed["phase"], json!("completed"), "{completed}");
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original-one\n"
    );
    assert_eq!(
        fs::read(fixture.live_ini("SkyrimPrefs.ini")).unwrap(),
        b"original-two\n"
    );
    assert_eq!(
        fs::read(fixture.profile_dir(fixture.profile_id).join("Skyrim.ini")).unwrap(),
        b"game-one\n"
    );
    assert_eq!(
        fs::read(
            fixture
                .profile_dir(fixture.profile_id)
                .join("SkyrimPrefs.ini")
        )
        .unwrap(),
        b"game-two\n"
    );
    let operation = fixture.operation(&op_id);
    let captures = operation["captures"].as_array().unwrap();
    assert_eq!(
        captures.len(),
        2,
        "one capture per touched INI: {operation}"
    );
    for capture in captures {
        assert_eq!(capture["phase"], json!("done"), "{operation}");
    }
    let mut names: Vec<&str> = operation["captures"]
        .as_array()
        .unwrap()
        .iter()
        .map(|capture| capture["path"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["Skyrim.ini", "SkyrimPrefs.ini"]);
    assert!(
        !fixture.game.join("Data/textures/data.dds").exists(),
        "the remaining Data restore step completed"
    );
    let settled = expect_ok(fixture.recover());
    assert_eq!(settled, Value::Null);
    assert_eq!(
        fs::read(fixture.live_ini("Skyrim.ini")).unwrap(),
        b"original-one\n"
    );
}

#[test]
fn settings_recover_is_noop_when_settled() {
    let mut fixture = Fixture::new();
    fixture.write_loadorder("");
    fixture.write_live_plugins(b"");
    fixture.deploy_full();
    let before = fs::read(fixture.live_plugins()).unwrap();
    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered, Value::Null);
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
    let restored = expect_ok(fixture.restore());
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    let recovered = expect_ok(fixture.recover());
    assert_eq!(recovered, Value::Null);
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), before);
}

#[test]
fn plugin_view_orders_new_dependencies_before_dependents() {
    let mut fixture = Fixture::new();
    // Inventory order puts the dependent first; the view must still offer a
    // dependency-safe order so saving it unchanged does not wedge Preview.
    fixture.import_plugins(&[
        ("Dependent.esp".to_owned(), plugin(0, &["NewMaster.esm"])),
        ("NewMaster.esm".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("");
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    let names: Vec<&str> = view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["implicit"] == json!(false))
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["NewMaster.esm", "Dependent.esp"]);

    let entries: Vec<Value> = view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["implicit"] == json!(false))
        .map(|row| json!({ "name": row["name"], "enabled": row["enabled"] }))
        .collect();
    expect_ok(fixture.send(
        "plugin_edit",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
            "at": view["at"],
            "entries": entries,
        }),
    ));
    let preview = expect_ok(fixture.preview_full());
    expect_ok(fixture.apply(&preview));
    assert_eq!(
        fs::read_to_string(fixture.live_plugins()).unwrap(),
        "*NewMaster.esm\n*Dependent.esp\n"
    );
}

#[test]
fn plugin_view_orders_same_group_dependencies() {
    let mut fixture = Fixture::new();
    // Both are non-masters; inventory order puts the patch first. The view must
    // still offer the dependency-safe order so an unchanged save is valid.
    fixture.import_plugins(&[
        ("Patch.esp".to_owned(), plugin(0, &["Base.esp"])),
        ("Base.esp".to_owned(), plugin(0, &[])),
    ]);
    fixture.write_loadorder("");
    let view = expect_ok(fixture.send(
        "plugin_view",
        json!({
            "installationId": fixture.installation_id.to_string(),
            "profileId": fixture.profile_id.to_string(),
        }),
    ));
    let names: Vec<&str> = view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["implicit"] == json!(false))
        .map(|row| row["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["Base.esp", "Patch.esp"]);
}
