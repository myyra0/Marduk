//! A01 client witnesses: the mode matrix, explicit refusals and the managed
//! launch route shared by the CLI and the desktop shell.
//!
//! These drive the typed dispatcher, not a hidden menu entry. Linux route cases
//! use an injected wrapper so they run without a real namespace or game.

use std::fs;
use std::path::PathBuf;

#[cfg(target_os = "linux")]
use std::os::unix::fs::PermissionsExt;

use marduk_workspace::{
    Envelope, LINUX_HARDLINK, LINUX_PRIVATE_VIEW, ModeMatrix, Platform, WINDOWS_USVFS, Workspace,
};
use serde_json::{Value, json};
use tempfile::TempDir;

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
    error["code"].as_str().unwrap()
}

struct Fixture {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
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
        std::fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
        }
    }

    /// The current scoped profile token, read from status.
    fn token(&mut self) -> String {
        let status = self
            .workspace
            .dispatch(serde_json::from_value(json!({ "op": "status", "args": {} })).unwrap());
        let status = expect_ok(status);
        status["profile"]["revision"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    }

    fn send(&mut self, op: &str, mut args: Value) -> Envelope<Value> {
        // The historical fixtures spell "0" for "the current token"; substitute
        // the live scoped token so they exercise the same refusal order.
        if args.get("atRevision") == Some(&json!("0")) {
            let token = self.token();
            args["atRevision"] = json!(token);
        }
        self.workspace
            .dispatch(serde_json::from_value(json!({ "op": op, "args": args })).unwrap())
    }

    fn setup(&mut self) -> Value {
        expect_ok(self.send("setup", json!({ "gameDir": self.game.to_str().unwrap() })))
    }

    fn status(&mut self) -> Value {
        expect_ok(self.send("status", json!({})))
    }

    #[cfg(target_os = "linux")]
    fn write_exe(&self, body: &str) {
        let path = self.game.join("SkyrimSE.exe");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Two existing settings sources and an executable wrapper that passes the
    /// route probe and exits without running the game.
    #[cfg(target_os = "linux")]
    fn arm_managed_route(&mut self) {
        let settings = self.temp.path().join("settings");
        let plugin = settings.join("PluginSettings");
        let ini = settings.join("GameIni");
        fs::create_dir_all(&plugin).unwrap();
        fs::create_dir_all(&ini).unwrap();
        fs::write(plugin.join("plugins.txt"), b"plugins\n").unwrap();
        fs::write(ini.join("Skyrim.ini"), b"ini\n").unwrap();
        self.workspace.proof_set_settings_roles(vec![
            ("PluginSettings".to_owned(), plugin),
            ("GameIni".to_owned(), ini),
        ]);
        self.workspace
            .proof_set_view_wrapper(self.fake_wrapper("probe-ok"));
        // The synthetic executable is a native script, not a Windows target.
        self.workspace
            .proof_set_game_target(marduk_games::GameTarget::Native);
    }

    #[cfg(target_os = "linux")]
    fn fake_wrapper(&self, name: &str) -> PathBuf {
        let bin = self.temp.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let path = bin.join(name);
        fs::write(
            &path,
            "#!/bin/sh\ncase \"$*\" in\n  *--help*) printf '  --bind\\n  --dev-bind\\n'; exit 0;;\n  *) exit 0;;\nesac\n",
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn views_empty(&self) -> bool {
        let views = self.app.join("views");
        fs::read_dir(views)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(true)
    }
}

/// This sandbox occasionally reports a spurious `EWOULDBLOCK` from `flock`, so
/// the witnesses that open a second journal or spawn a managed wrapper run one
/// at a time. The durable gate behavior itself is unchanged.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Create a non-Default profile, change its modlist document and select it.
/// Returns the profile ID and the exact scoped token the edit produced.
fn select_edited_profile(fixture: &mut Fixture, installation: &str) -> (String, String) {
    let created = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Selected" }),
    ));
    let profile = created["profile"]["id"].as_str().unwrap().to_owned();
    let edited = expect_ok(fixture.send(
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": created["modlistAt"],
            "edit": { "kind": "add_separator", "name": "Owned" },
        }),
    ));
    assert_eq!(edited["profile"]["id"], json!(profile));
    expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let status = fixture.status();
    (
        status["profile"]["id"].as_str().unwrap().to_owned(),
        status["profile"]["revision"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn copy_is_not_selectable_or_a_fallback() {
    let mut fixture = Fixture::new();
    fixture.setup();
    let before = fixture.token();

    // A mode is required; omission is an invalid request, not Copy.
    let error = expect_error(fixture.send("deploy_preview", json!({ "atRevision": "0" })));
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    // Copy is not a mode and is refused before a plan or a write exists.
    let error = expect_error(fixture.send(
        "deploy_preview",
        json!({ "atRevision": "0", "mode": "copy", "settings": "assets_only" }),
    ));
    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    assert_eq!(error["detail"]["reason"], json!("Configuration"));
    assert!(
        error["message"]
            .as_str()
            .unwrap_or_default()
            .contains("copy"),
        "the refusal names the refused token: {error}"
    );

    // A private-route token is not a physical mode either.
    for refused in ["windows_usvfs", "linux_private_view", "windows_hardlink"] {
        let error = expect_error(fixture.send(
            "deploy_preview",
            json!({ "atRevision": "0", "mode": refused, "settings": "assets_only" }),
        ));
        assert_eq!(code(&error), "UnsupportedTarget", "{refused}: {error}");
        assert_eq!(error["detail"]["reason"], json!("Configuration"));
    }

    // No refusal recorded a plan, prepared a view or created an effect directory.
    assert!(!fixture.app.join("effects/ops").exists());
    assert!(fixture.views_empty());

    // The status surface itself never advertises Copy.
    let status = fixture.status();
    let modes = &status["modes"];
    for value in [&modes["physical"], &modes["managed"]] {
        if let Some(mode) = value.as_str() {
            assert_ne!(mode, "copy");
        }
    }
    assert_eq!(
        status["profile"]["revision"],
        json!(before),
        "a refused mode consumed no revision"
    );
}

#[test]
fn windows_hardlink_is_not_offered() {
    let windows = ModeMatrix::for_platform(Platform::Windows);
    assert_eq!(windows.physical, None, "Windows offers no physical mode");
    assert_eq!(windows.managed.as_deref(), Some(WINDOWS_USVFS));
    for mode in windows.physical.iter().chain(windows.managed.iter()) {
        assert!(
            !mode.contains("hardlink"),
            "no Windows hardlink route or stub: {mode}"
        );
    }

    let linux = ModeMatrix::for_platform(Platform::Linux);
    assert_eq!(linux.physical.as_deref(), Some(LINUX_HARDLINK));
    assert_eq!(linux.managed.as_deref(), Some(LINUX_PRIVATE_VIEW));
    assert!(!linux.physical.as_deref().unwrap().contains("windows"));

    // Both Windows-specific tokens are refused by the physical dispatcher.
    let mut fixture = Fixture::new();
    fixture.setup();
    for refused in ["windows_hardlink", "windows_usvfs"] {
        let error = expect_error(fixture.send(
            "deploy_preview",
            json!({ "atRevision": "0", "mode": refused, "settings": "assets_only" }),
        ));
        assert_eq!(code(&error), "UnsupportedTarget", "{refused}: {error}");
    }
    assert!(!fixture.app.join("effects/ops").exists());
}

#[cfg(target_os = "linux")]
#[test]
fn unqualified_route_is_explained_without_spawn() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let installation = status["installation"]["id"].as_str().unwrap().to_owned();
    fixture.arm_managed_route();
    let ran = fixture.temp.path().join("ran.txt");
    fixture.write_exe(&format!("printf ran >> '{}'", ran.display()));
    let missing = fixture.temp.path().join("no-such-bwrap");
    fixture.workspace.proof_set_view_wrapper(missing);

    let error = expect_error(fixture.send(
        "launch_preview",
        json!({
            "installationId": installation,
            "atRevision": "0",
            "executable": { "kind": "game" },
        }),
    ));

    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    assert_eq!(error["detail"]["reason"], json!("Configuration"));
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains(LINUX_PRIVATE_VIEW), "{message}");
    assert!(message.contains("bind wrapper"), "{message}");
    assert!(!ran.exists(), "no plain launch was substituted");
    assert!(fixture.views_empty(), "a refused route prepares no view");
    assert_eq!(
        fixture.status()["modes"]["managed"],
        json!(LINUX_PRIVATE_VIEW),
        "status names the managed route instead of hiding it"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn managed_launch_uses_selected_profile_without_physical_deploy() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let installation = status["installation"]["id"].as_str().unwrap().to_owned();
    // Select and edit a non-Default profile: the launch must record that exact
    // profile and token rather than a default or an empty order.
    let before = status["profile"]["revision"].as_str().unwrap().to_owned();
    let (profile, _) = select_edited_profile(&mut fixture, &installation);
    assert_ne!(profile, "1");
    // The reviewed profile carries a real mod row and payload, so the launch
    // overlay must include that file rather than only document metadata.
    let current = expect_ok(fixture.send("profile_view", json!({ "profileId": profile })));
    let view = expect_ok(fixture.send(
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": current["modlistAt"],
            "edit": { "kind": "create_empty", "name": "Live" },
        }),
    ));
    let row = view["rows"].as_array().unwrap().last().unwrap();
    let member = row["memberId"].as_str().unwrap().to_owned();
    let mod_id = row["modId"].as_str().unwrap().to_owned();
    let payload = fixture.app.join("mods").join(&mod_id).join("textures");
    fs::create_dir_all(&payload).unwrap();
    fs::write(payload.join("launched.dds"), b"launched").unwrap();
    expect_ok(fixture.send(
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": view["modlistAt"],
            "edit": { "kind": "set_enabled", "memberIds": [member], "enabled": true },
        }),
    ));
    let revision = fixture.status()["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(revision, before, "the edited document changes the token");
    fixture.arm_managed_route();
    fixture.write_exe("exit 0");

    let intent = expect_ok(fixture.send(
        "launch_preview",
        json!({
            "installationId": installation,
            "atRevision": revision,
            "executable": { "kind": "game" },
        }),
    ));
    let launch_id = intent["launchId"].as_str().unwrap().to_owned();
    assert_eq!(intent["mode"], json!(LINUX_PRIVATE_VIEW));
    assert_eq!(intent["revision"], json!(revision));
    assert_eq!(intent["profileId"], json!(profile));
    assert_eq!(intent["executable"]["kind"], json!("game"));

    let applied = expect_ok(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    assert!(applied["launchId"].is_string());
    assert_eq!(
        fs::read(
            fixture
                .app
                .join("views")
                .join(&launch_id)
                .join("root/Data/textures/launched.dds")
        )
        .unwrap(),
        b"launched",
        "the reviewed profile's mod file is in the prepared view"
    );
    assert!(
        applied["launch"]["state"].is_string(),
        "launch state is reported"
    );
    assert!(
        applied["cleanup"]["state"].is_string(),
        "cleanup state is reported separately"
    );

    // A managed launch records no physical generation and no effect work.
    let mut journal =
        marduk_storage::operation_journal::OperationJournal::open(&fixture.app).unwrap();
    let selected = journal.selected_installation().unwrap().unwrap();
    let state = marduk_core::recovery::Journal::root_state(&mut journal, &selected.data).unwrap();
    assert_eq!(state.active, None);
    assert_eq!(state.pending, None);
    assert!(!fixture.app.join("effects/ops").exists());

    // The status read reconciles only the recorded launch; it creates no
    // physical work either.
    let status = expect_ok(fixture.send("launch_status", json!({ "launchId": launch_id })));
    assert!(status["launch"]["state"].is_string());
    assert!(status["cleanup"]["state"].is_string());
    assert_eq!(status["outputDirectory"], json!(intent["outputDirectory"]));
}

#[cfg(target_os = "linux")]
#[test]
fn restore_stays_reachable_for_active_state() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let installation = status["installation"]["id"].as_str().unwrap().to_owned();
    let (profile, revision) = select_edited_profile(&mut fixture, &installation);
    fixture.arm_managed_route();
    fixture.write_exe("exit 0");
    let intent = expect_ok(fixture.send(
        "launch_preview",
        json!({
            "installationId": installation,
            "atRevision": revision,
            "executable": { "kind": "game" },
        }),
    ));
    let launch_id = intent["launchId"].as_str().unwrap().to_owned();
    expect_ok(fixture.send("launch_apply", json!({ "launchId": launch_id })));
    let restore = expect_ok(fixture.send("restore", json!({ "installationId": installation })));
    assert_eq!(restore["outcome"], json!("noActiveDeployment"), "{restore}");
    assert_eq!(restore["code"], json!("NoActiveDeployment"));

    // Record a supported active physical generation. Restore/recovery stays
    // reachable for it: on a qualified volume it completes, and elsewhere the
    // refusal is the volume, never a missing mode or a Copy substitution.
    {
        use marduk_core::deployment::Phase;
        use marduk_core::ids::{ProfileId, ProfileRevision};
        use marduk_core::recovery::{Claim, Finalize, Journal as _};
        let mut journal =
            marduk_storage::operation_journal::OperationJournal::open(&fixture.app).unwrap();
        let selected = journal.selected_installation().unwrap().unwrap();
        let plan = journal
            .save_plan(
                ProfileId::new(profile.parse().unwrap()),
                ProfileRevision::parse_hex(&revision).expect("the edited token"),
                None,
                selected.installation,
                selected.data,
                marduk_core::deployment::DeploymentMode::LinuxHardlink,
                marduk_core::deployment::DeploymentSettings::AssetsOnly,
                Vec::new(),
            )
            .unwrap();
        let operation = journal.claim(Claim::Deploy(plan)).unwrap();
        journal.seal(operation, Vec::new()).unwrap();
        journal
            .set_phase(operation, Phase::Prepared, Phase::Applying)
            .unwrap();
        let committed = journal
            .finish(operation, Finalize::DeployCommitted)
            .unwrap();
        assert!(committed.generation.is_some());
    }

    // The physical generation belongs to the edited profile. Selecting another
    // profile on the same installation must not redirect Restore.
    let observer = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Observer" }),
    ));
    let observer = observer["profile"]["id"].as_str().unwrap().to_owned();
    expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": observer }),
    ));
    assert_ne!(fixture.status()["profile"]["id"], json!(profile));

    let status = fixture.status();
    assert!(status["activeGenerationId"].is_string());
    let qualified = marduk_workspace::physical_mode().is_ok()
        && marduk_platform::deploy_volume_qualified(&fixture.app)
        && marduk_platform::deploy_volume_qualified(&fixture.game);
    if qualified {
        assert_eq!(status["availability"]["restore"]["available"], json!(true));
        let restored =
            expect_ok(fixture.send("restore", json!({ "installationId": installation })));
        assert_eq!(restored["outcome"], json!("operation"), "{restored}");
        assert_eq!(restored["operation"]["kind"], json!("restore"));
        assert_eq!(restored["operation"]["phase"], json!("completed"));
        assert_eq!(fixture.status()["activeGenerationId"], Value::Null);
    } else {
        // An unqualified volume is the only reason this active state cannot be
        // restored here; the recorded generation is retained for recovery.
        assert_eq!(
            status["availability"]["restore"]["blocker"]["code"],
            json!("UnsupportedTarget")
        );
        assert!(
            status["activeGenerationId"].is_string(),
            "the active generation stays recorded"
        );
    }
}

#[test]
fn full_settings_requires_verified_roots_and_never_downgrades() {
    // Without a verified settings pair, `full` is a typed refusal. It never
    // becomes an assets-only plan.
    let mut fixture = Fixture::new();
    fixture.setup();
    let before = fixture.token();

    let error = expect_error(fixture.send(
        "deploy_preview",
        json!({ "atRevision": "0", "mode": "linux_hardlink", "settings": "full" }),
    ));
    assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    assert_eq!(error["detail"]["reason"], json!("Configuration"));
    let message = error["message"].as_str().unwrap_or_default();
    assert!(message.contains("settings"), "{message}");
    assert!(message.contains("plugins.txt"), "{message}");

    // Omission is invalid, never an implicit assets-only request.
    let error = expect_error(fixture.send(
        "deploy_preview",
        json!({ "atRevision": "0", "mode": "linux_hardlink" }),
    ));
    assert_eq!(code(&error), "InvalidRequest", "{error}");

    assert!(!fixture.app.join("effects/ops").exists());
    assert!(fixture.views_empty());
    assert_eq!(fixture.status()["profile"]["revision"], json!(before));

    // With verified settings roles bound, `full` creates a full plan and writes
    // the reviewed settings payload. The physical route exists only on Linux;
    // Windows has no physical mode to exercise this branch.
    #[cfg(target_os = "linux")]
    {
        fixture.arm_managed_route();
        let plugins = fixture.temp.path().join("settings/PluginSettings");
        let ini = fixture.temp.path().join("settings/GameIni");
        fs::write(plugins.join("plugins.txt"), b"# manual\n*Other.esp\n").unwrap();
        fs::write(ini.join("Skyrim.ini"), b"live\n").unwrap();

        let preview = expect_ok(fixture.send(
            "deploy_preview",
            json!({ "atRevision": "0", "mode": "linux_hardlink", "settings": "full" }),
        ));
        assert_eq!(preview["settings"], json!("full"));
        assert_eq!(preview["plugins"]["role"], json!("plugin_settings"));
        assert_eq!(
            fs::read(plugins.join("plugins.txt")).unwrap(),
            b"# manual\n*Other.esp\n",
            "a preview writes no live setting"
        );
        let operation = expect_ok(fixture.send("deploy_apply", json!({ "planId": preview["id"] })));
        assert_eq!(operation["phase"], json!("completed"));
        assert_eq!(
            fs::read(plugins.join("plugins.txt")).unwrap(),
            b"*Other.esp\n",
            "the reviewed plugins.txt payload is written"
        );
    }
}

#[test]
fn restore_and_recover_route_by_requested_installation() {
    let _serial = serial();
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let first = status["installation"]["id"].as_str().unwrap().to_owned();
    let (profile, revision) = select_edited_profile(&mut fixture, &first);

    // Record an active generation and a later pending operation while the first
    // installation is selected; Claim requires the selected record.
    {
        use marduk_core::deployment::Phase;
        use marduk_core::ids::{ProfileId, ProfileRevision};
        use marduk_core::recovery::{Claim, Finalize, Journal as _};
        let mut journal =
            marduk_storage::operation_journal::OperationJournal::open(&fixture.app).unwrap();
        let record = journal
            .installation(first.parse().unwrap())
            .unwrap()
            .expect("the first installation row");
        let plan = journal
            .save_plan(
                ProfileId::new(profile.parse().unwrap()),
                ProfileRevision::parse_hex(&revision).expect("the edited token"),
                None,
                record.installation,
                record.data,
                marduk_core::deployment::DeploymentMode::LinuxHardlink,
                marduk_core::deployment::DeploymentSettings::AssetsOnly,
                Vec::new(),
            )
            .unwrap();
        let operation = journal.claim(Claim::Deploy(plan)).unwrap();
        journal.seal(operation, Vec::new()).unwrap();
        journal
            .set_phase(operation, Phase::Prepared, Phase::Applying)
            .unwrap();
        assert!(
            journal
                .finish(operation, Finalize::DeployCommitted)
                .unwrap()
                .generation
                .is_some()
        );
    }

    // Bind a second installation, then leave it selected. Restore and Recover
    // must still address the requested record, not the current selection.
    let second_game = fixture.temp.path().join("Skyrim Second Edition");
    fs::create_dir_all(second_game.join("Data")).unwrap();
    fs::write(second_game.join("SkyrimSE.exe"), b"").unwrap();
    let status =
        expect_ok(fixture.send("setup", json!({ "gameDir": second_game.to_str().unwrap() })));
    let second = status["installation"]["id"].as_str().unwrap().to_owned();
    assert_ne!(first, second);
    assert_eq!(fixture.status()["installation"]["id"], json!(second));

    let qualified = marduk_workspace::physical_mode().is_ok()
        && marduk_platform::deploy_volume_qualified(&fixture.app)
        && marduk_platform::deploy_volume_qualified(&fixture.game);
    let restored = fixture.send("restore", json!({ "installationId": first }));
    if qualified {
        let restored = expect_ok(restored);
        assert_eq!(restored["outcome"], json!("operation"), "{restored}");
        assert_eq!(restored["operation"]["phase"], json!("completed"));
    } else {
        let error = expect_error(restored);
        assert_eq!(code(&error), "UnsupportedTarget", "{error}");
    }

    // Recovery routing has the same rule. Use a fresh catalog so the refused
    // platform restore above cannot leave an active lease in the way.
    let mut fixture = Fixture::new();
    let status = fixture.setup();
    let first = status["installation"]["id"].as_str().unwrap().to_owned();
    let (profile, revision) = select_edited_profile(&mut fixture, &first);
    {
        use marduk_core::deployment::Phase;
        use marduk_core::ids::{ProfileId, ProfileRevision};
        use marduk_core::recovery::{Claim, Journal as _};
        let mut journal =
            marduk_storage::operation_journal::OperationJournal::open(&fixture.app).unwrap();
        let record = journal
            .installation(first.parse().unwrap())
            .unwrap()
            .expect("the first installation row");
        let plan = journal
            .save_plan(
                ProfileId::new(profile.parse().unwrap()),
                ProfileRevision::parse_hex(&revision).expect("the edited token"),
                None,
                record.installation,
                record.data,
                marduk_core::deployment::DeploymentMode::LinuxHardlink,
                marduk_core::deployment::DeploymentSettings::AssetsOnly,
                Vec::new(),
            )
            .unwrap();
        let operation = journal.claim(Claim::Deploy(plan)).unwrap();
        journal.seal(operation, Vec::new()).unwrap();
        journal
            .set_phase(operation, Phase::Prepared, Phase::Applying)
            .unwrap();
    }

    let second_game = fixture.temp.path().join("Skyrim Second Edition");
    fs::create_dir_all(second_game.join("Data")).unwrap();
    fs::write(second_game.join("SkyrimSE.exe"), b"").unwrap();
    let status =
        expect_ok(fixture.send("setup", json!({ "gameDir": second_game.to_str().unwrap() })));
    let second = status["installation"]["id"].as_str().unwrap().to_owned();
    assert_eq!(fixture.status()["installation"]["id"], json!(second));

    let recovered = fixture.send("recover", json!({ "installationId": first }));
    match recovered {
        Envelope::Ok { result } => {
            assert!(
                !result.is_null(),
                "Recover answered the selected installation"
            );
            assert_eq!(result["phase"], json!("rolled_back"), "{result}");
        }
        Envelope::Error { error } => {
            assert_eq!(error.code.as_str(), "UnsupportedTarget", "{error:?}");
        }
    }

    // The second installation was never selected away by the routed calls.
    assert_eq!(fixture.status()["installation"]["id"], json!(second));
}
