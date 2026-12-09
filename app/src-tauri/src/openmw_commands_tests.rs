use std::fs;
use std::path::Path;

use marduk_workspace::{ConfigBindRequest, ListedInstallation, Op, WorkspaceStatus};
use serde_json::{Value, json};

use super::*;

const GAME: &str = "morrowind_openmw";
const ORIGINAL: &[u8] = b"# keep this\ncontent=Old.esp\n";

struct Fixture {
    dir: tempfile::TempDir,
    state: DesktopState,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let state = DesktopState::new(dir.path().join("catalog"), None);
        Self { dir, state }
    }

    fn morrowind(&self) -> PathBuf {
        let root = self.dir.path().join("Morrowind");
        fs::create_dir_all(root.join("Data Files")).unwrap();
        fs::write(root.join("Morrowind.exe"), b"inert marker").unwrap();
        root
    }

    fn seed(&self, root: &Path, game: &str) -> (String, String) {
        // Seed through the accepted Workspace route, independently of the
        // new registration command, so failures don't mask later actions.
        let status: WorkspaceStatus = ok(self.state.dispatch(Request::new(
            Op::Setup,
            json!({ "gameDir": root, "gameKey": game }),
        )));
        (status.installation.unwrap().id, status.profile.unwrap().id)
    }

    fn config(&self) -> PathBuf {
        let folder = self.dir.path().join("Separate profile ; & folder");
        fs::create_dir(&folder).unwrap();
        let path = folder.join("openmw.cfg");
        fs::write(&path, ORIGINAL).unwrap();
        path
    }

    fn seed_binding(&self, installation: &str, config: &Path) {
        let mut guard = self.state.open_workspace().unwrap();
        let workspace = guard.as_mut().unwrap();
        let reviewed = workspace
            .config_bind_preview(ConfigBindRequest {
                installation_id: installation.parse().unwrap(),
                destination: config.into(),
            })
            .unwrap();
        workspace.config_bind_apply(reviewed).unwrap();
    }

    fn pick(&self, kind: GamePick, path: PathBuf, expected_label: &str) -> String {
        let selection = ok(finish_game_pick(&self.state, kind, Picked::Path(path))).unwrap();
        assert_eq!(
            serde_json::to_value(&selection).unwrap(),
            json!({ "selectionId": selection.selection_id, "label": expected_label })
        );
        selection.selection_id
    }
}

#[track_caller]
fn ok<T>(envelope: Envelope<T>) -> T {
    match envelope {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("expected success, got {error:?}"),
    }
}

#[track_caller]
fn refusal<T>(envelope: Envelope<T>, expected: Code) {
    match envelope {
        Envelope::Error { error } => assert_eq!(error, WireError::new(expected)),
        Envelope::Ok { .. } => panic!("expected {expected:?}, got success"),
    }
}

#[test]
fn registration_uses_only_the_openmw_folder_pick_and_rechecks_its_pair() {
    let f = Fixture::new();
    let root = f.morrowind();
    let skyrim = f.dir.path().join("Skyrim");
    fs::create_dir_all(skyrim.join("Data")).unwrap();
    fs::write(skyrim.join("SkyrimSE.exe"), b"inert marker").unwrap();
    refusal(
        f.state.register_config_installation(root.to_str().unwrap()),
        Code::InvalidRequest,
    );
    refusal(
        f.state.register_config_installation(
            &f.state
                .remember(Purpose::Installation, skyrim)
                .unwrap()
                .to_string(),
        ),
        Code::InvalidRequest,
    );
    assert!(
        ok(finish_game_pick(
            &f.state,
            GamePick::Installation,
            Picked::Cancelled
        ))
        .is_none()
    );

    let stale = f.pick(GamePick::Installation, root.clone(), "Morrowind");
    fs::rename(root.join("Data Files"), root.join("old")).unwrap();
    fs::create_dir(root.join("Data Files")).unwrap();
    refusal(
        f.state.register_config_installation(&stale),
        Code::TargetUnavailable,
    );
    let listed: Vec<ListedInstallation> = ok(f.state.dispatch(Request::list_installations()));
    assert!(listed.is_empty());

    let ordinary_setup = f.pick(GamePick::Installation, root.clone(), "Morrowind");
    refusal(
        f.state
            .dispatch::<WorkspaceStatus>(Request::setup_from_selection(&ordinary_setup)),
        Code::InvalidRequest,
    );
    let selected = f.pick(GamePick::Installation, root, "Morrowind");
    ok(f.state.register_config_installation(&selected));
    refusal(
        f.state.register_config_installation(&selected),
        Code::InvalidRequest,
    );
    let listed: Vec<ListedInstallation> = ok(f.state.dispatch(Request::list_installations()));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].game_key, GAME);
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert_eq!(scope["installationId"], listed[0].id);
    assert!(scope["profileId"].is_string());
    assert!(scope["configLabel"].is_null());
    assert!(scope["programLabel"].is_null());
}

#[test]
fn bind_requires_the_config_pick_and_applies_only_the_reviewed_file() {
    let f = Fixture::new();
    let (installation, profile) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    refusal(
        f.state
            .review_config_bind(&installation, config.to_str().unwrap()),
        Code::InvalidRequest,
    );
    let wrong = f.pick(GamePick::Program, config.clone(), "openmw.cfg");
    refusal(
        f.state.review_config_bind(&installation, &wrong),
        Code::InvalidRequest,
    );
    let selected = f.pick(GamePick::Config, config.clone(), "openmw.cfg");
    let review = ok(f.state.review_config_bind(&installation, &selected));
    refusal(
        f.state.review_config_bind(&installation, &selected),
        Code::InvalidRequest,
    );
    assert_eq!(
        serde_json::to_value(&review).unwrap(),
        json!({ "planId": review.plan_id, "label": "openmw.cfg", "bytes": ORIGINAL.len() })
    );
    let status = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert_eq!(
        status,
        json!({ "installationId": installation, "profileId": profile, "configLabel": null, "programLabel": null })
    );
    refusal(
        f.state.apply_config_project(&review.plan_id),
        Code::StalePlan,
    );
    ok(f.state.apply_config_bind(&review.plan_id));
    refusal(f.state.apply_config_bind(&review.plan_id), Code::StalePlan);
    assert_eq!(fs::read(&config).unwrap(), ORIGINAL);
    assert_eq!(fs::read_dir(config.parent().unwrap()).unwrap().count(), 1);

    let reopened = DesktopState::new(f.state.app_data.clone(), None);
    assert_eq!(
        serde_json::to_value(ok(reopened.config_status())).unwrap(),
        json!({ "installationId": installation, "profileId": profile, "configLabel": "openmw.cfg", "programLabel": null })
    );
}

#[test]
fn bind_refusal_preserves_backend_code_and_consumes_review() {
    let f = Fixture::new();
    let (installation, _) = f.seed(&f.morrowind(), GAME);
    let missing = f.dir.path().join("missing").join("openmw.cfg");
    let selected = f.pick(GamePick::Config, missing, "openmw.cfg");
    refusal(
        f.state.review_config_bind(&installation, &selected),
        Code::TargetUnavailable,
    );
    refusal(
        f.state.review_config_bind(&installation, &selected),
        Code::InvalidRequest,
    );
    let config = f.config();
    let selected = f.pick(GamePick::Config, config.clone(), "openmw.cfg");
    let plan = ok(f.state.review_config_bind(&installation, &selected)).plan_id;
    fs::write(&config, b"# changed\n").unwrap();
    refusal(f.state.apply_config_bind(&plan), Code::StalePlan);
    fs::write(&config, ORIGINAL).unwrap();
    refusal(f.state.apply_config_bind(&plan), Code::StalePlan);
    let status = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert!(status["configLabel"].is_null());
}

#[test]
fn projection_reviews_the_selected_profile_and_publishes_only_once() {
    let f = Fixture::new();
    let root = f.morrowind();
    let (installation, profile) = f.seed(&root, GAME);
    refusal(
        f.state.review_config_project(&installation, &profile),
        Code::MissingPrerequisite,
    );
    let config = f.config();
    f.seed_binding(&installation, &config);
    refusal(
        f.state
            .review_config_project(&installation, "9223372036854775807"),
        Code::StalePlan,
    );
    let review = ok(f.state.review_config_project(&installation, &profile));
    let counts = json!({ "data": 1, "content": 3, "groundcover": 0, "fallbackArchives": 3 });
    assert_eq!(
        serde_json::to_value(&review).unwrap(),
        json!({ "planId": review.plan_id, "counts": counts })
    );
    assert_eq!(fs::read(&config).unwrap(), ORIGINAL);
    refusal(
        f.state.apply_config_project("9223372036854775807"),
        Code::StalePlan,
    );
    assert_eq!(fs::read(&config).unwrap(), ORIGINAL);
    assert_eq!(
        serde_json::to_value(ok(f.state.apply_config_project(&review.plan_id))).unwrap(),
        counts
    );
    let projected = fs::read_to_string(&config).unwrap();
    let data = projected
        .lines()
        .find_map(|line| line.strip_prefix("data="))
        .unwrap();
    let data_path = data
        .strip_prefix('"')
        .and_then(|path| path.strip_suffix('"'))
        .unwrap()
        .replace("&&", "&");
    assert_eq!(
        fs::canonicalize(data_path).unwrap(),
        fs::canonicalize(root.join("Data Files")).unwrap()
    );
    assert_eq!(
        projected,
        format!(
            "# keep this\n\ndata={data}\ncontent=Morrowind.esm\ncontent=Tribunal.esm\ncontent=Bloodmoon.esm\n\
                 fallback-archive=Morrowind.bsa\nfallback-archive=Tribunal.bsa\nfallback-archive=Bloodmoon.bsa\n"
        )
    );
    let retained: Vec<_> = fs::read_dir(config.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path != &config)
        .collect();
    assert_eq!(retained.len(), 1);
    assert_eq!(fs::read(&retained[0]).unwrap(), ORIGINAL);
    refusal(
        f.state.apply_config_project(&review.plan_id),
        Code::StalePlan,
    );
}

#[test]
fn changing_selected_installation_refuses_a_reviewed_projection() {
    let f = Fixture::new();
    let (installation, profile) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    f.seed_binding(&installation, &config);
    let plan = ok(f.state.review_config_project(&installation, &profile)).plan_id;
    let second = f.dir.path().join("Another Morrowind");
    fs::create_dir_all(second.join("Data Files")).unwrap();
    fs::write(second.join("Morrowind.exe"), b"inert marker").unwrap();
    f.seed(&second, GAME);
    refusal(f.state.apply_config_project(&plan), Code::StalePlan);
    assert_eq!(fs::read(config).unwrap(), ORIGINAL);
}

#[test]
fn a_review_survives_an_installation_round_trip_only_with_the_same_generation() {
    let f = Fixture::new();
    let (installation, profile) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    f.seed_binding(&installation, &config);
    let plan = ok(f.state.review_config_project(&installation, &profile)).plan_id;

    let second = f.dir.path().join("Another Morrowind");
    fs::create_dir_all(second.join("Data Files")).unwrap();
    fs::write(second.join("Morrowind.exe"), b"inert marker").unwrap();
    f.seed(&second, GAME);
    let selected: WorkspaceStatus = ok(f
        .state
        .dispatch(Request::select_installation(&installation)));
    assert_eq!(selected.installation.unwrap().id, installation);

    // The id matches the reviewed one again, but the selection changed twice.
    refusal(f.state.apply_config_project(&plan), Code::StalePlan);
    assert_eq!(fs::read(&config).unwrap(), ORIGINAL);

    // A review from the current generation still applies.
    let plan = ok(f.state.review_config_project(&installation, &profile)).plan_id;
    ok(f.state.apply_config_project(&plan));
}

#[cfg(target_os = "linux")]
fn fake_program(path: &Path, bytes: &[u8]) {
    use std::os::unix::fs::PermissionsExt;

    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn play_spawns_the_reviewed_argv_and_cwd_only_when_applied() {
    use std::time::{Duration, Instant};

    let f = Fixture::new();
    let (installation, _) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    f.seed_binding(&installation, &config);
    let executable = f.dir.path().join("fake OpenMW ; &");
    fake_program(
        &executable,
        br#"#!/bin/sh
base=${0%/*}
printf '%s\000' "$0" "$@" "$(pwd -P)" "$$" > "$base/argv.tmp"
/bin/mv -- "$base/argv.tmp" "$base/argv"
"#,
    );

    refusal(
        f.state
            .review_external_launch(&installation, Some(executable.to_str().unwrap())),
        Code::InvalidRequest,
    );
    let unrelated = f.pick(GamePick::Config, config.clone(), "openmw.cfg");
    refusal(
        f.state
            .review_external_launch(&installation, Some(&unrelated)),
        Code::InvalidRequest,
    );
    let pick = f.pick(GamePick::Program, executable.clone(), "fake OpenMW ; &");
    let review = ok(f.state.review_external_launch(&installation, Some(&pick)));
    refusal(
        f.state.review_external_launch(&installation, Some(&pick)),
        Code::InvalidRequest,
    );
    let cwd = config.parent().unwrap().to_str().unwrap();
    let argv = [
        executable.to_str().unwrap(),
        "--replace",
        "config",
        "--config",
        cwd,
    ];
    assert_eq!(
        serde_json::to_value(&review).unwrap(),
        json!({ "planId": review.plan_id, "argv": argv, "cwd": cwd, "encoding": "utf8" })
    );
    let observed = f.dir.path().join("argv");
    refusal(
        f.state.apply_external_launch("9223372036854775807"),
        Code::StalePlan,
    );
    std::thread::sleep(Duration::from_millis(150));
    assert!(!observed.exists());
    assert!(!f.dir.path().join("argv.tmp").exists());
    let started: Value =
        serde_json::to_value(ok(f.state.apply_external_launch(&review.plan_id))).unwrap();
    let pid = started["pid"].as_u64().unwrap();
    assert_ne!(pid, 0);
    assert_eq!(started, json!({ "pid": pid }));
    refusal(
        f.state.apply_external_launch(&review.plan_id),
        Code::StalePlan,
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while !observed.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let actual = fs::read_to_string(observed).unwrap();
    assert_eq!(actual, format!("{}\0{cwd}\0{pid}\0", argv.join("\0")));
    assert_eq!(
        fs::read(config).unwrap(),
        ORIGINAL,
        "Play must not project the profile"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn launch_reviews_non_utf8_cwd_losslessly_and_refuses_executable_drift() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    fn hex(value: &OsStr) -> String {
        value
            .as_bytes()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    let f = Fixture::new();
    let (installation, _) = f.seed(&f.morrowind(), GAME);
    let cwd = f.dir.path().join(OsStr::from_bytes(b"config-\xff"));
    fs::create_dir(&cwd).unwrap();
    let config = cwd.join("openmw.cfg");
    fs::write(&config, ORIGINAL).unwrap();
    f.seed_binding(&installation, &config);
    let executable = f.dir.path().join("engine");
    fake_program(&executable, b"#!/bin/sh\nexit 0\n");
    let pick = f.pick(GamePick::Program, executable.clone(), "engine");
    let review = ok(f.state.review_external_launch(&installation, Some(&pick)));
    assert_eq!(
        serde_json::to_value(&review).unwrap(),
        json!({
            "planId": review.plan_id,
            "encoding": "unixHex",
            "argv": [
                hex(executable.as_os_str()),
                "2d2d7265706c616365", "636f6e666967", "2d2d636f6e666967", hex(cwd.as_os_str())
            ],
            "cwd": hex(cwd.as_os_str())
        })
    );
    fake_program(&executable, b"#!/bin/sh\n: > must-not-run\n");
    refusal(
        f.state.apply_external_launch(&review.plan_id),
        Code::StalePlan,
    );
    fake_program(&executable, b"#!/bin/sh\nexit 0\n");
    refusal(
        f.state.apply_external_launch(&review.plan_id),
        Code::StalePlan,
    );
    assert!(!cwd.join("must-not-run").exists());
}

#[test]
fn setup_bind_failure_keeps_the_registration_and_reports_it() {
    let f = Fixture::new();
    let folder = f.pick(GamePick::Installation, f.morrowind(), "Morrowind");
    ok(f.state.register_config_installation(&folder));
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    let installation = scope["installationId"].as_str().unwrap().to_owned();

    // The desktop setup applies the registration before the config review, so
    // a refused config leaves exactly the registered, unbound installation.
    let missing = f.dir.path().join("missing").join("openmw.cfg");
    let config = f.pick(GamePick::Config, missing, "openmw.cfg");
    refusal(
        f.state.review_config_bind(&installation, &config),
        Code::TargetUnavailable,
    );
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert_eq!(scope["installationId"], installation);
    assert!(scope["configLabel"].is_null());
    let listed: Vec<ListedInstallation> = ok(f.state.dispatch(Request::list_installations()));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, installation);

    // The retry completes the binding without registering again.
    let config = f.pick(GamePick::Config, f.config(), "openmw.cfg");
    let review = ok(f.state.review_config_bind(&installation, &config));
    ok(f.state.apply_config_bind(&review.plan_id));
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert_eq!(scope["configLabel"], "openmw.cfg");
}

#[cfg(target_os = "linux")]
#[test]
fn combined_play_consumes_both_reviews_and_rechecks_the_executable() {
    let f = Fixture::new();
    let (installation, profile) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    f.seed_binding(&installation, &config);
    let executable = f.dir.path().join("engine");
    fake_program(&executable, b"#!/bin/sh\nexit 0\n");
    let pick = f.pick(GamePick::Program, executable.clone(), "engine");
    let project = ok(f.state.review_config_project(&installation, &profile));
    let launch = ok(f.state.review_external_launch(&installation, Some(&pick)));

    fake_program(&executable, b"#!/bin/sh\n: > must-not-run\n");
    refusal(
        f.state
            .apply_external_play(&project.plan_id, &launch.plan_id),
        Code::StalePlan,
    );
    assert_eq!(fs::read(&config).unwrap(), ORIGINAL);
    assert!(!f.dir.path().join("must-not-run").exists());

    // One Apply consumes both reviews, even when it refuses.
    refusal(
        f.state
            .apply_external_play(&project.plan_id, &launch.plan_id),
        Code::StalePlan,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn a_remembered_program_is_reused_by_launch_preview() {
    let f = Fixture::new();
    let (installation, _) = f.seed(&f.morrowind(), GAME);
    let config = f.config();
    f.seed_binding(&installation, &config);
    let executable = f.dir.path().join("engine");
    fake_program(&executable, b"#!/bin/sh\nexit 0\n");

    // The pick itself is remembered, before any review exists.
    let pick = f.pick(GamePick::Program, executable.clone(), "engine");
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert_eq!(scope["programLabel"], "engine");

    let reviewed = ok(f.state.review_external_launch(&installation, Some(&pick)));
    let reused = ok(f.state.review_external_launch(&installation, None));
    assert_eq!(
        serde_json::to_value(&reused).unwrap(),
        json!({
            "planId": reused.plan_id,
            "argv": reviewed.argv,
            "cwd": reviewed.cwd,
            "encoding": "utf8",
        })
    );

    // Reuse is refused, and the memory cleared, once the file is replaced.
    fake_program(&executable, b"#!/bin/sh\nexit 1\n");
    match f.state.review_external_launch(&installation, None) {
        Envelope::Error { error } => assert_eq!(error.code, Code::MissingPrerequisite),
        Envelope::Ok { .. } => panic!("a replaced program must not be reviewed"),
    }
    let scope = serde_json::to_value(ok(f.state.config_status())).unwrap();
    assert!(scope["programLabel"].is_null());
}

#[test]
fn combined_play_uncertain_write_reports_a_generic_remedy() {
    let error = external_play_error(ExternalPlayError::Uncertain {
        retained_path: PathBuf::from("/native/private/openmw.cfg"),
    });
    assert_eq!(error.code, Code::Io);
    let message = error.message.as_deref().unwrap();
    assert_eq!(
        message,
        "could not confirm the write; a backup was retained beside the config file; check before retrying"
    );
    assert!(
        !message.contains("openmw.cfg"),
        "{message} names no config file"
    );
    assert!(!message.contains('/'), "{message} carries no path");
}
