#![cfg(any(target_os = "linux", windows))]

use std::fs;

use marduk_core::{
    deployment::{DeployError, deploy_preview, launch_preview},
    resolve::{ReviewedRoute, RouteReason},
    root_identity::{RootError, UnsupportedReason},
    targets::{RelativePath, RootRole, TargetFile},
};
use marduk_games::skyrim_se::LAYOUT;
use marduk_storage::native_effects::inspect_installation_target;
use marduk_workspace::{Op, Request, Workspace};
use serde_json::json;
use support::expect_ok;

mod support;
#[cfg(target_os = "linux")]
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

fn target(root: RootRole, path: &str) -> TargetFile {
    TargetFile {
        root,
        relative: RelativePath::parse(path).unwrap(),
    }
}

fn route(target: TargetFile) -> ReviewedRoute {
    let reason = match target.root {
        RootRole::Data | RootRole::UserData => RouteReason::ModFile,
        RootRole::GameRoot => RouteReason::ReviewedGameRootFile,
        RootRole::PluginSettings | RootRole::GameIni => RouteReason::ProfileSettings,
    };
    ReviewedRoute { target, reason }
}

fn game(root: &std::path::Path) -> std::path::PathBuf {
    let game = root.join("Skyrim");
    fs::create_dir_all(game.join("Data")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"fixture").unwrap();
    game
}

#[test]
fn both_previews_reject_an_existing_directory_at_the_leaf() {
    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    fs::create_dir(game.join("Data/existing")).unwrap();
    fs::create_dir(game.join("existing")).unwrap();
    let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
    let outcomes = [RootRole::Data, RootRole::GameRoot].map(|root| {
        let target = target(root, "EXISTING");
        let claims = std::slice::from_ref(&target);
        let routes = [route(target.clone())];
        let inspect = |target: &TargetFile| inspect_installation_target(&binding, target);
        (
            inspect(&target).map(|_| ()),
            deploy_preview(claims, &routes, inspect),
            launch_preview(claims, &routes, inspect),
        )
    });
    assert_eq!(
        outcomes,
        [RootRole::Data, RootRole::GameRoot].map(|_| (
            Err(RootError::UnsupportedTarget(UnsupportedReason::ObjectKind)),
            Err(DeployError::UnsupportedTarget),
            Err(DeployError::UnsupportedTarget),
        ))
    );
}

#[cfg(target_os = "linux")]
mod physical {
    use super::*;
    use marduk_core::{
        deployment::{
            DeploymentMode, DeploymentPlan, DeploymentSettings, Phase, SettingsFile,
            SettingsInputs, SettingsRoots, StepEvent, commit_deployment_with_progress,
            preview_deployment_with_resolution,
        },
        ids::ProfileId,
        recovery::{CopyEffects, Journal, StepPhase},
        resolve::{ResolvedInputs, resolve_files},
    };
    use marduk_platform::{effects, steam::SettingsPaths};
    use marduk_storage::{
        Catalog,
        native_effects::NativeEffects,
        operation_journal::{OperationJournal, SelectedInstallation},
    };
    use rusqlite::Connection;
    use sha2::{Digest, Sha256};
    use std::{
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
    };
    use zip_fixture::{ClassicZip, Record};

    const DATA: &str = "Data/Z.dds";
    const FIRST: &str = "Data/a.dds";
    const LOADER: &str = "extras/loader.toml";
    const ORIGINAL: &[u8] = b"original\n";
    const MODDED: &[u8] = b"modded\n";

    struct Fixture {
        temp: tempfile::TempDir,
        app: PathBuf,
        game: PathBuf,
        workspace: Workspace,
        selected: SelectedInstallation,
        profile: ProfileId,
        settings: SettingsPaths,
    }

    impl Fixture {
        fn new() -> Self {
            Self::with_extra_source(None)
        }

        fn with_extra_source(extra: Option<&str>) -> Self {
            let temp = tempfile::tempdir().unwrap();
            let app = temp.path().join("app");
            let game = game(temp.path());
            fs::create_dir(game.join("extras")).unwrap();
            fs::write(game.join(LOADER), ORIGINAL).unwrap();
            for path in [FIRST, DATA] {
                fs::write(game.join(path), ORIGINAL).unwrap();
            }
            let mut workspace = Workspace::open(&app).unwrap();
            expect_ok(workspace.dispatch(Request::new(Op::Setup, json!({ "gameDir": game }))));
            let selected = OperationJournal::open(&app)
                .unwrap()
                .selected_installation()
                .unwrap()
                .unwrap();
            let status = expect_ok(workspace.dispatch(Request::new(Op::Status, json!({}))));
            let profile =
                ProfileId::new(status["profile"]["id"].as_str().unwrap().parse().unwrap());
            let zip = temp.path().join("reviewed.zip");
            let entries: Vec<_> = ["Z.dds", "a.dds", LOADER]
                .into_iter()
                .chain(extra)
                .map(|path| Record::file(path.as_bytes(), MODDED))
                .collect();
            fs::write(&zip, ClassicZip::new(&entries).bytes).unwrap();
            let import = expect_ok(workspace.dispatch(Request::new(Op::ImportPreview, json!({
                "archive": zip, "profileId": status["profile"]["id"],
                "at": status["profile"]["revision"], "target": { "kind": "append", "name": "Reviewed" },
            }))));
            let imported = expect_ok(workspace.dispatch(Request::new(
                Op::ImportApply,
                json!({
                    "importId": import["id"],
                }),
            )));
            expect_ok(workspace.dispatch(Request::new(
                Op::Order,
                json!({
                    "atRevision": imported["revision"], "memberIds": [imported["members"][0]["id"]],
                }),
            )));
            let settings = settings(temp.path(), "reviewed");
            Self {
                temp,
                app,
                game,
                workspace,
                selected,
                profile,
                settings,
            }
        }

        fn port(&self, settings: Option<SettingsPaths>) -> NativeEffects {
            NativeEffects::open_with_mode_and_settings(
                &self.app,
                &self.game,
                LAYOUT,
                DeploymentMode::LinuxHardlink,
                settings,
            )
            .expect("native witness requires a qualified TMPDIR")
        }

        fn journal(&self) -> OperationJournal {
            OperationJournal::open(&self.app).unwrap()
        }

        fn plan(
            &self,
            port: &mut NativeEffects,
            paths: &[TargetFile],
            full: bool,
        ) -> DeploymentPlan {
            let profile = Catalog::open(&self.app)
                .unwrap()
                .snapshot(self.profile)
                .unwrap();
            let [member] = profile.members.as_slice() else {
                panic!("one enabled mod fixture")
            };
            assert!(member.enabled);
            let routes: Vec<_> = paths.iter().cloned().map(route).collect();
            let binding = marduk_platform::bind_installation(&self.game, &LAYOUT).unwrap();
            let review = deploy_preview(paths, &routes, |target| {
                inspect_installation_target(&binding, target)
            });
            assert!(
                review.is_ok(),
                "read-only approval of the named targets: {review:?}"
            );
            let resolved = resolve_files(
                &profile,
                &ResolvedInputs {
                    manifests: [(member.mod_id, paths.to_vec())].into(),
                    inventory: None,
                },
            )
            .unwrap();
            let reviewed_settings = full.then(|| SettingsInputs {
                roots: SettingsRoots {
                    plugins: effects::directory_identity(&self.settings.plugins).unwrap(),
                    ini: effects::directory_identity(&self.settings.ini).unwrap(),
                },
                files: vec![SettingsFile {
                    role: RootRole::PluginSettings,
                    relative: RelativePath::parse("plugins.txt").unwrap(),
                    sha256: Sha256::digest(MODDED).into(),
                    len: MODDED.len() as u64,
                    bytes: MODDED.to_vec(),
                }],
                seal: [9; 32],
            });
            let plan = preview_deployment_with_resolution(
                &mut self.journal(),
                port,
                &profile,
                None,
                &self.selected.installation,
                &self.selected.data,
                DeploymentMode::LinuxHardlink,
                if full {
                    DeploymentSettings::Full
                } else {
                    DeploymentSettings::AssetsOnly
                },
                reviewed_settings,
                &resolved,
            );
            assert!(
                plan.is_ok(),
                "durable plan for reviewed targets: {:?}",
                plan.as_ref().err()
            );
            plan.unwrap()
        }

        fn run(
            &self,
            plan: &DeploymentPlan,
            port: &mut NativeEffects,
            progress: impl FnMut(StepEvent),
        ) -> Result<marduk_core::deployment::OperationStatus, DeployError> {
            commit_deployment_with_progress(&mut self.journal(), port, plan.id, || false, progress)
        }

        fn recover(&mut self) -> serde_json::Value {
            expect_ok(self.workspace.dispatch(Request::new(
                Op::Recover,
                json!({
                    "installationId": self.selected.id.to_string()
                }),
            )))
        }

        fn bytes(&self, path: &str) -> Vec<u8> {
            fs::read(self.game.join(path)).unwrap()
        }
    }

    fn settings(parent: &Path, name: &str) -> SettingsPaths {
        let result = SettingsPaths {
            plugins: parent.join(name).join("plugins"),
            ini: parent.join(name).join("ini"),
        };
        fs::create_dir_all(&result.plugins).unwrap();
        fs::create_dir_all(&result.ini).unwrap();
        fs::write(result.plugins.join("plugins.txt"), ORIGINAL).unwrap();
        result
    }

    #[test]
    fn failed_second_root_keeps_first_root_original() {
        let mut fixture = Fixture::new();
        let mut port = fixture.port(None);
        let plan = fixture.plan(
            &mut port,
            &[
                target(RootRole::GameRoot, LOADER),
                target(RootRole::Data, "Z.dds"),
            ],
            false,
        );
        let parent = fixture.game.join("extras");
        let mut first_applied = false;
        let result = fixture.run(&plan, &mut port, |event| {
            if event.phase == Phase::Applying && event.completed == 1 {
                assert_eq!(fixture.bytes(DATA), MODDED);
                assert_eq!(fixture.bytes(LOADER), ORIGINAL);
                first_applied = true;
                fs::set_permissions(&parent, fs::Permissions::from_mode(0o555)).unwrap();
            }
        });
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(first_applied, "the fault must follow the first publication");
        assert_eq!(result, Err(DeployError::Io));
        drop(port);
        let operation = fixture.recover();
        assert_eq!(operation["phase"], "rolled_back");
        assert_eq!(fixture.bytes(DATA), ORIGINAL);
        assert_eq!(fixture.bytes(LOADER), ORIGINAL);
        assert_eq!(fixture.recover(), serde_json::Value::Null);
    }

    #[test]
    fn restore_uses_old_bindings_after_reconfigure() {
        let mut fixture = Fixture::new();
        let mut port = fixture.port(Some(fixture.settings.clone()));
        let plan = fixture.plan(
            &mut port,
            &[
                target(RootRole::GameRoot, LOADER),
                target(RootRole::Data, "Z.dds"),
            ],
            true,
        );
        let old = fixture.settings.plugins.join("plugins.txt");
        let status = fixture.run(&plan, &mut port, |event| {
            if event.phase == Phase::Applying && event.completed == 2 {
                assert_eq!(fixture.bytes(DATA), MODDED);
                assert_eq!(fs::read(&old).unwrap(), MODDED, "settings precede GameRoot");
                assert_eq!(fixture.bytes(LOADER), ORIGINAL);
            }
        });
        assert!(
            status.is_ok(),
            "commit both library roots and settings: {status:?}"
        );
        assert_eq!(status.unwrap().phase, Phase::Completed);
        assert_eq!(fixture.bytes(DATA), MODDED);
        assert_eq!(fixture.bytes(LOADER), MODDED);
        assert_eq!(fs::read(&old).unwrap(), MODDED);
        drop(port);
        let new = settings(fixture.temp.path(), "replacement");
        let replacement = new.plugins.join("plugins.txt");
        fs::write(&replacement, b"untouched replacement\n").unwrap();
        let mut catalog = Catalog::open(&fixture.app).unwrap();
        let other = catalog
            .create_profile(fixture.selected.id, "Other", &[])
            .unwrap();
        catalog
            .select_profile(fixture.selected.id, other.header.id)
            .unwrap();
        drop(catalog);
        fixture.workspace = Workspace::open(&fixture.app).unwrap();
        fixture
            .workspace
            .proof()
            .set_settings_paths(fixture.selected.id, new.plugins, new.ini);
        let response = expect_ok(fixture.workspace.dispatch(Request::new(
            Op::Restore,
            json!({
                "installationId": fixture.selected.id.to_string()
            }),
        )));
        assert_eq!(response["operation"]["phase"], "completed");
        assert_eq!(fixture.bytes(DATA), ORIGINAL);
        assert_eq!(fixture.bytes(LOADER), ORIGINAL);
        assert_eq!(fs::read(old).unwrap(), ORIGINAL);
        assert_eq!(fs::read(replacement).unwrap(), b"untouched replacement\n");
    }

    #[test]
    fn cut_after_game_root_publication_before_ack_compensates_in_reverse() {
        let mut fixture = Fixture::new();
        let mut port = fixture.port(None);
        let plan = fixture.plan(
            &mut port,
            &[
                target(RootRole::GameRoot, LOADER),
                target(RootRole::Data, "Z.dds"),
                target(RootRole::Data, "a.dds"),
            ],
            false,
        );
        let db = Connection::open(fixture.app.join("catalog.sqlite3")).unwrap();
        db.execute_batch(
            "CREATE TRIGGER cut_ack BEFORE UPDATE OF phase ON operation_steps
             WHEN OLD.ordinal = 2 AND OLD.phase = 'attempting' AND NEW.phase = 'applied'
             BEGIN SELECT RAISE(ABORT, 'publication acknowledged'); END;",
        )
        .unwrap();
        let order = [
            (RootRole::Data, "a.dds"),
            (RootRole::Data, "Z.dds"),
            (RootRole::GameRoot, LOADER),
        ];
        let mut journal = fixture.journal();
        let mut inspection = fixture.port(None);
        let mut pending = None;
        let result = fixture.run(&plan, &mut port, |event| {
            if event.phase == Phase::Preparing {
                pending = Some(event.operation);
                let rows = journal.steps(event.operation).unwrap();
                assert_eq!(rows.len(), order.len());
                for (row, (role, path)) in rows.iter().zip(order) {
                    assert_eq!(row.phase, StepPhase::Ready);
                    let step = &row.prepared;
                    assert_eq!(step.op, event.operation);
                    assert_eq!(step.spec.target.target.root, role);
                    assert_eq!(step.spec.target.target.relative.as_str(), path);
                    let preimage = &step.spec.original;
                    let marduk_core::deployment::PreState::Regular(expected) =
                        &preimage.observation
                    else {
                        panic!("fixture has an original for each target");
                    };
                    inspection
                        .validate_backup_for(&step.spec.target, preimage.backup.unwrap(), expected)
                        .unwrap();
                }
                for path in [FIRST, DATA, LOADER] {
                    assert_eq!(fixture.bytes(path), ORIGINAL);
                }
            } else if event.phase == Phase::Applying && event.completed == 1 {
                assert_eq!(fixture.bytes(FIRST), MODDED);
                assert_eq!(fixture.bytes(DATA), ORIGINAL);
                assert_eq!(fixture.bytes(LOADER), ORIGINAL);
            }
        });
        assert_eq!(result, Err(DeployError::Io));
        let pending = pending.expect("the cut follows durable preparation");
        assert_eq!(
            fixture.journal().steps(pending).unwrap()[2].phase,
            StepPhase::Attempting
        );
        for path in [FIRST, DATA, LOADER] {
            assert_eq!(
                fixture.bytes(path),
                MODDED,
                "cut must follow publication: {path}"
            );
        }
        drop(port);
        db.execute_batch(
            "DROP TRIGGER cut_ack;
             CREATE TABLE compensated (seq INTEGER PRIMARY KEY, ordinal INTEGER);
             CREATE TRIGGER compensation_order AFTER UPDATE OF phase ON operation_steps
             WHEN NEW.phase = 'undone' BEGIN INSERT INTO compensated(ordinal) VALUES (NEW.ordinal); END;",
        ).unwrap();
        let operation = fixture.recover();
        assert_eq!(operation["id"], pending.get().to_string());
        assert_eq!(operation["phase"], "rolled_back");
        let ordinals = db
            .prepare("SELECT ordinal FROM compensated ORDER BY seq")
            .unwrap()
            .query_map([], |row| row.get::<_, u32>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(ordinals, [2, 1, 0]);
        for path in [FIRST, DATA, LOADER] {
            assert_eq!(fixture.bytes(path), ORIGINAL);
        }
        assert_eq!(fixture.recover(), serde_json::Value::Null);
    }

    #[test]
    fn crash_after_sole_marker_retain_recovers_without_discovery() {
        use marduk_core::deployment::PlanId;
        use std::{os::unix::fs::MetadataExt, process};

        const APP: &str = "MARDUK_SOLE_MARKER_CUT_APP";
        const PLAN: &str = "MARDUK_SOLE_MARKER_CUT_PLAN";
        const MARKER: &str = "SkyrimSE.exe";
        const CUT: i32 = 74;

        if let Some(app) = std::env::var_os(APP) {
            let app = PathBuf::from(app);
            let mut journal = OperationJournal::open(&app).unwrap();
            let selected = journal.selected_installation().unwrap().unwrap();
            let mut port = NativeEffects::open_with_mode(
                &app,
                &selected.locator,
                LAYOUT,
                DeploymentMode::LinuxHardlink,
            )
            .unwrap();
            port.proof().before_effect(|| {
                let app = PathBuf::from(std::env::var_os(APP).unwrap());
                let mut journal = OperationJournal::open(&app).unwrap();
                let selected = journal.selected_installation().unwrap().unwrap();
                let pending = journal.root_state(&selected.data).unwrap().pending.unwrap();
                let rows = journal.steps(pending).unwrap();
                let [data, marker] = rows.as_slice() else {
                    panic!("expected the Data and GameRoot replacement steps");
                };
                if data.phase == StepPhase::Attempting {
                    return;
                }
                assert_eq!(data.phase, StepPhase::Applied);
                assert_eq!(marker.phase, StepPhase::Attempting);
                let claim = &marker.prepared.spec.target.target;
                assert_eq!(claim.root, RootRole::GameRoot);
                assert_eq!(claim.relative.as_str(), MARKER);
                let retained = app.join(format!(
                    "effects/ops/{}/{}/forward",
                    pending.get(),
                    marker.prepared.ordinal
                ));
                // Perform the first syscall of the linked exchange, then exit
                // before the publication link or any acknowledgement.
                effects::move_noreplace_between(
                    &effects::open_directory(&selected.locator).unwrap(),
                    MARKER,
                    &effects::open_directory(&retained).unwrap(),
                    "displaced",
                )
                .unwrap();
                process::exit(CUT);
            });
            let plan = PlanId::try_from_u64(std::env::var(PLAN).unwrap().parse().unwrap()).unwrap();
            commit_deployment_with_progress(&mut journal, &mut port, plan, || false, |_| {})
                .unwrap();
            panic!("deploy did not reach the retain cut");
        }

        let fixture = Fixture::with_extra_source(Some(MARKER));
        let marker_path = fixture.game.join(MARKER);
        let original = fs::read(&marker_path).unwrap();
        let original_inode = fs::metadata(&marker_path).unwrap().ino();
        let targets = [
            target(RootRole::Data, "Z.dds"),
            target(RootRole::GameRoot, MARKER),
        ];
        let mut port = fixture.port(None);
        let plan = fixture.plan(&mut port, &targets, false);
        drop(port);
        drop(fixture.workspace);
        let child = process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "physical::crash_after_sole_marker_retain_recovers_without_discovery",
            ])
            .env(APP, &fixture.app)
            .env(PLAN, plan.id.get().to_string())
            .status()
            .unwrap();
        assert_eq!(child.code(), Some(CUT));

        let mut journal = OperationJournal::open(&fixture.app).unwrap();
        let selected = fixture.selected;
        let pending = journal.root_state(&selected.data).unwrap().pending.unwrap();
        let rows = journal.steps(pending).unwrap();
        let marker = &rows[1];
        assert_eq!(marker.phase, StepPhase::Attempting);
        let retained = fixture.app.join(format!(
            "effects/ops/{}/{}/forward/displaced",
            pending.get(),
            marker.prepared.ordinal
        ));
        assert_eq!(fs::read(retained).unwrap(), original);
        assert_eq!(fs::read(fixture.game.join(DATA)).unwrap(), MODDED);
        assert_eq!(
            fs::symlink_metadata(&marker_path).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        assert_eq!(
            marduk_platform::bind_installation(&fixture.game, &LAYOUT).unwrap_err(),
            RootError::UnsupportedTarget(UnsupportedReason::Configuration)
        );
        let reopened = marduk_platform::reopen_installation(
            &selected.locator,
            &LAYOUT,
            &selected.installation,
            &selected.data,
        )
        .unwrap();
        assert_eq!(
            reopened.identities(),
            (&selected.installation, &selected.data)
        );
        drop(reopened);

        let mut workspace = Workspace::open(&fixture.app).unwrap();
        let result = expect_ok(workspace.dispatch(Request::recover(&selected.id.to_string())));
        assert_eq!(result["id"], pending.get().to_string());
        assert_eq!(result["phase"], "rolled_back");
        assert_eq!(fs::read(&marker_path).unwrap(), original);
        assert_eq!(fs::metadata(&marker_path).unwrap().ino(), original_inode);
        assert_eq!(fs::read(fixture.game.join(DATA)).unwrap(), ORIGINAL);
        let state = journal.root_state(&selected.data).unwrap();
        assert_eq!((state.pending, state.active), (None, None));
        assert_eq!(
            expect_ok(workspace.dispatch(Request::recover(&selected.id.to_string()))),
            serde_json::Value::Null
        );
    }
}

#[cfg(windows)]
#[test]
fn windows_refuses_physical_game_effect() {
    use marduk_platform::windows_usvfs as usvfs;
    use sha2::{Digest, Sha256};
    use support::expect_error;

    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let app = temp.path().join("app");
    let mut workspace = Workspace::open(&app).unwrap();
    expect_ok(workspace.dispatch(Request::new(Op::Setup, json!({ "gameDir": game }))));
    let status = expect_ok(workspace.dispatch(Request::new(Op::Status, json!({}))));
    let data_file = game.join("Data/asset.dds");
    let root_file = game.join("loader.toml");
    fs::write(&data_file, b"public data").unwrap();
    fs::write(&root_file, b"public root").unwrap();
    let physical = expect_error(workspace.dispatch(Request::new(
        Op::DeployPreview,
        json!({
            "atRevision": status["profile"]["revision"],
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    )));
    assert_eq!(physical["code"], "UnsupportedTarget");

    let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
    let game_claim = target(RootRole::GameRoot, "loader.toml");
    let evidence = inspect_installation_target(&binding, &game_claim);
    assert!(
        evidence.is_ok(),
        "Windows must distinguish a real binding from an unsupported physical route: {evidence:?}"
    );
    assert_eq!(&evidence.unwrap().directory, binding.identities().0);

    let view_root = app.join("view");
    let source = app.join("asset.dds");
    fs::write(&source, b"overlay").unwrap();
    let settings =
        [("PluginSettings", "plugins.txt"), ("GameIni", "Skyrim.ini")].map(|(role, leaf)| {
            let source = temp.path().join(role);
            fs::create_dir(&source).unwrap();
            fs::write(source.join(leaf), role).unwrap();
            usvfs::SettingsBinding {
                role: role.to_owned(),
                source,
                view: view_root.join("settings").join(role),
            }
        });
    let plan = usvfs::ViewPlan {
        game_root: game.clone(),
        data_name: "Data".to_owned(),
        working_directory: game.clone(),
        executable: game.join("SkyrimSE.exe"),
        view_root,
        output_directory: app.join("output"),
        settings: Vec::from(settings),
        overlay: vec![usvfs::OverlayFile {
            root: usvfs::OverlayRoot::Data,
            source,
            relative: "asset.dds".to_owned(),
            len: 7,
            sha256: Sha256::digest(b"overlay").into(),
        }],
        launch_args: Vec::new(),
    };
    usvfs::prepare(&plan).unwrap();
    assert_eq!(
        usvfs::overlay_target(&plan, &plan.overlay[0]).unwrap(),
        data_file
    );
    assert!(!usvfs::mapped_root(&plan).join("Data/asset.dds").exists());
    for (setting, leaf) in plan.settings.iter().zip(["plugins.txt", "Skyrim.ini"]) {
        assert_eq!(
            fs::read(setting.view.join(leaf)).unwrap(),
            setting.role.as_bytes()
        );
    }
    assert_eq!(fs::read(&data_file).unwrap(), b"public data");
    assert_eq!(fs::read(&root_file).unwrap(), b"public root");
    assert!(!game.join(marduk_platform::DEPLOYMENT_MARKER).exists());
}

#[cfg(windows)]
#[test]
#[ignore = "requires native NTFS"]
fn windows_native_resolve_target_refuses_game_root() {
    use marduk_core::deployment::DeploymentInputs;
    use marduk_storage::native_effects::NativeEffects;

    let temp = tempfile::tempdir().unwrap();
    let game = game(temp.path());
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(game.join("Data/asset.dds"), b"public data").unwrap();
    fs::write(game.join("loader.toml"), b"public root").unwrap();
    let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
    let claim = target(RootRole::GameRoot, "loader.toml");
    assert_eq!(
        &inspect_installation_target(&binding, &claim)
            .unwrap()
            .directory,
        binding.identities().0
    );
    let mut port = NativeEffects::open(&app, &game, LAYOUT).expect("qualified NTFS fixture");
    assert!(
        port.resolve_target(&target(RootRole::Data, "asset.dds"))
            .is_ok()
    );
    assert_eq!(
        port.resolve_target(&claim).unwrap_err(),
        RootError::UnsupportedTarget(UnsupportedReason::Configuration)
    );
    assert_eq!(
        fs::read(game.join("Data/asset.dds")).unwrap(),
        b"public data"
    );
    assert_eq!(fs::read(game.join("loader.toml")).unwrap(), b"public root");
    assert_eq!(fs::read(game.join("SkyrimSE.exe")).unwrap(), b"fixture");
    assert!(!game.join(marduk_platform::DEPLOYMENT_MARKER).exists());
}
