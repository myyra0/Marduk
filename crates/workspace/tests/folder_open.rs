//! Registered-ID folder-open witnesses.
//!
//! Every request names catalog identities; the workspace resolves and verifies
//! the directory before the proof seam records it. No file manager runs here.

use std::fs;
use std::path::PathBuf;

use marduk_workspace::{Code, Envelope, Op, Request, Workspace};
use serde_json::{Value, json};
use tempfile::TempDir;

struct Fixture {
    _temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    settings: PathBuf,
    workspace: Workspace,
    installation_id: String,
    profile_id: String,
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
        let mut workspace = Workspace::open(&app).unwrap();
        workspace.proof().record_folder_opens();
        let status = expect_ok(workspace.dispatch(Request::new(
            Op::Setup,
            json!({ "gameDir": game.to_str().unwrap() }),
        )));
        let installation_id = status["installation"]["id"].as_str().unwrap().to_owned();
        let profile_id = status["profile"]["id"].as_str().unwrap().to_owned();
        workspace.proof().set_settings_paths(
            installation_id.parse().unwrap(),
            settings.join("PluginSettings"),
            settings.join("GameIni"),
        );
        Self {
            _temp: temp,
            app,
            game,
            settings,
            workspace,
            installation_id,
            profile_id,
        }
    }

    fn open(&mut self, args: Value) -> Envelope<Value> {
        self.workspace.dispatch(Request::new(Op::OpenFolder, args))
    }

    fn opened(&mut self) -> Vec<PathBuf> {
        self.workspace
            .proof()
            .opened_folders()
            .expect("the fixture records folder opens")
            .to_vec()
    }

    fn last_opened(&mut self) -> PathBuf {
        self.opened()
            .last()
            .cloned()
            .expect("one folder was opened")
    }

    fn create_empty_mod(&mut self) -> String {
        let view = expect_ok(self.workspace.dispatch(Request::new(
            Op::ProfileView,
            json!({ "profileId": self.profile_id }),
        )));
        let at = view["modlistAt"].as_str().unwrap().to_owned();
        let view = expect_ok(self.workspace.dispatch(Request::new(
            Op::EditModlist,
            json!({
                "profileId": self.profile_id,
                "at": at,
                "edit": { "kind": "create_empty", "name": "Empty" },
            }),
        )));
        view["rows"].as_array().unwrap().last().unwrap()["modId"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

fn expect_ok(envelope: Envelope<Value>) -> Value {
    match envelope {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("unexpected error: {error:?}"),
    }
}

fn expect_error(envelope: Envelope<Value>, code: Code) -> Value {
    match envelope {
        Envelope::Ok { result } => panic!("unexpected success: {result}"),
        Envelope::Error { error } => {
            assert_eq!(error.code, code, "unexpected refusal: {error:?}");
            serde_json::to_value(error).unwrap()
        }
    }
}

#[test]
fn resolves_every_registered_kind_and_refuses_unknown_identities() {
    let mut fixture = Fixture::new();
    let installation = fixture.installation_id.clone();
    let profile = fixture.profile_id.clone();
    let mod_id = fixture.create_empty_mod();

    expect_ok(fixture.open(json!({ "kind": "library" })));
    assert_eq!(fixture.last_opened(), fixture.app.join("mods"));

    expect_ok(fixture.open(json!({
        "kind": "game",
        "installationId": installation,
    })));
    assert_eq!(fixture.last_opened(), fixture.game);

    expect_ok(fixture.open(json!({
        "kind": "profile",
        "installationId": installation,
        "profileId": profile,
    })));
    assert_eq!(
        fixture.last_opened(),
        fixture.app.join("profiles").join(&profile)
    );

    expect_ok(fixture.open(json!({ "kind": "mod", "modId": mod_id })));
    assert_eq!(
        fixture.last_opened(),
        fixture.app.join("mods").join(&mod_id)
    );

    let before = fixture.opened().len();

    expect_error(
        fixture.open(json!({ "kind": "game", "installationId": "999" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "profile", "profileId": "999" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "profile", "profileId": "not-a-number" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "profile" })),
        Code::InvalidRequest,
    );
    expect_error(fixture.open(json!({ "kind": "mod" })), Code::InvalidRequest);
    expect_error(
        fixture.open(json!({ "kind": "mod", "modId": "999" })),
        Code::TargetUnavailable,
    );
    expect_error(
        fixture.open(json!({ "kind": "settings" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "unknown" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "library", "path": "/tmp" })),
        Code::InvalidRequest,
    );
    expect_error(
        fixture.open(json!({ "kind": "library", "profileId": "1" })),
        Code::InvalidRequest,
    );
    assert_eq!(
        fixture.opened().len(),
        before,
        "a refusal never opens a folder"
    );

    fs::remove_dir_all(fixture.app.join("mods").join(&mod_id)).unwrap();
    expect_error(
        fixture.open(json!({ "kind": "mod", "modId": mod_id })),
        Code::TargetUnavailable,
    );

    fs::remove_dir_all(fixture.app.join("profiles").join(&profile)).unwrap();
    expect_error(
        fixture.open(json!({ "kind": "profile", "profileId": profile })),
        Code::Storage,
    );

    fs::remove_dir_all(fixture.app.join("mods")).unwrap();
    expect_error(
        fixture.open(json!({ "kind": "library" })),
        Code::TargetUnavailable,
    );
    assert_eq!(
        fixture.opened().len(),
        before,
        "a refusal never opens a folder"
    );
}

#[test]
fn refuses_a_replaced_game_locator_without_opening() {
    let mut fixture = Fixture::new();
    let before = fixture.opened().len();

    // Move the recorded installation away and put a fresh ordinary directory
    // with the same layout at the old path. The recorded identity no longer
    // matches, so the opener must not receive the replacement.
    let moved = fixture._temp.path().join("moved-game");
    fs::rename(&fixture.game, &moved).unwrap();
    fs::create_dir_all(fixture.game.join("Data")).unwrap();
    fs::write(fixture.game.join("SkyrimSE.exe"), b"").unwrap();

    expect_error(
        fixture.open(json!({
            "kind": "game",
            "installationId": fixture.installation_id,
        })),
        Code::TargetUnavailable,
    );
    assert_eq!(
        fixture.opened().len(),
        before,
        "a replaced locator never opens"
    );
}

#[test]
fn refuses_a_regular_file_or_symlink_at_a_registered_mod_path() {
    let mut fixture = Fixture::new();
    let mod_id = fixture.create_empty_mod();
    let mod_path = fixture.app.join("mods").join(&mod_id);
    let before = fixture.opened().len();

    fs::remove_dir_all(&mod_path).unwrap();
    fs::write(&mod_path, b"").unwrap();
    expect_error(
        fixture.open(json!({ "kind": "mod", "modId": mod_id })),
        Code::TargetUnavailable,
    );
    assert_eq!(
        fixture.opened().len(),
        before,
        "a regular file is not an openable directory"
    );

    #[cfg(unix)]
    {
        fs::remove_file(&mod_path).unwrap();
        let outside = fixture._temp.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        std::os::unix::fs::symlink(&outside, &mod_path).unwrap();
        expect_error(
            fixture.open(json!({ "kind": "mod", "modId": mod_id })),
            Code::TargetUnavailable,
        );
        assert_eq!(
            fixture.opened().len(),
            before,
            "a symlink is never followed by the opener"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn settings_uses_the_live_root_only_for_the_deployed_profile() {
    let mut fixture = Fixture::new();
    let profile = fixture.profile_id.clone();

    // Nothing is deployed yet: the selected profile folder is the target.
    expect_ok(fixture.open(json!({
        "kind": "settings",
        "installationId": fixture.installation_id,
        "profileId": profile,
    })));
    assert_eq!(
        fixture.last_opened(),
        fixture.app.join("profiles").join(&profile)
    );

    fixture.create_empty_mod();
    let revision = expect_ok(
        fixture
            .workspace
            .dispatch(Request::new(Op::Status, json!({}))),
    )["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let preview = expect_ok(fixture.workspace.dispatch(Request::new(
        Op::DeployPreview,
        json!({
            "atRevision": revision,
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    )));
    expect_ok(fixture.workspace.dispatch(Request::new(
        Op::DeployApply,
        json!({ "planId": preview["id"] }),
    )));

    // The deployed profile opens the live PluginSettings root.
    expect_ok(fixture.open(json!({
        "kind": "settings",
        "installationId": fixture.installation_id,
        "profileId": profile,
    })));
    assert_eq!(
        fixture.last_opened(),
        fixture.settings.join("PluginSettings")
    );

    // A different selected profile is not the deployed one, so it opens its
    // own profile folder rather than the live settings root.
    let created = expect_ok(fixture.workspace.dispatch(Request::new(
        Op::CreateProfile,
        json!({ "installationId": fixture.installation_id, "name": "Other" }),
    )));
    let other = created["profile"]["id"].as_str().unwrap().to_owned();
    expect_ok(fixture.workspace.dispatch(Request::new(
        Op::SelectProfile,
        json!({ "installationId": fixture.installation_id, "profileId": other }),
    )));
    expect_ok(fixture.open(json!({
        "kind": "settings",
        "installationId": fixture.installation_id,
        "profileId": other,
    })));
    assert_eq!(
        fixture.last_opened(),
        fixture.app.join("profiles").join(&other)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn settings_refuses_a_missing_live_root_without_falling_back() {
    let mut fixture = Fixture::new();
    let profile = fixture.profile_id.clone();
    fixture.create_empty_mod();
    let revision = expect_ok(
        fixture
            .workspace
            .dispatch(Request::new(Op::Status, json!({}))),
    )["profile"]["revision"]
        .as_str()
        .unwrap()
        .to_owned();
    let preview = expect_ok(fixture.workspace.dispatch(Request::new(
        Op::DeployPreview,
        json!({
            "atRevision": revision,
            "mode": "linux_hardlink",
            "settings": "full",
        }),
    )));
    expect_ok(fixture.workspace.dispatch(Request::new(
        Op::DeployApply,
        json!({ "planId": preview["id"] }),
    )));
    let before = fixture.opened().len();

    fs::remove_dir_all(&fixture.settings).unwrap();
    expect_error(
        fixture.open(json!({
            "kind": "settings",
            "installationId": fixture.installation_id,
            "profileId": profile,
        })),
        Code::TargetUnavailable,
    );
    assert_eq!(
        fixture.opened().len(),
        before,
        "the live route never falls back to another folder"
    );
}
