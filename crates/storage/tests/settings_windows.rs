//! Windows two-volume settings witness.
//!
//! Creates disposable settings, app data and game trees; it never reads or
//! writes a real Skyrim settings directory. Settings and app data are
//! disposable directories in the user's temp area on `C:`; the game fixture is
//! on `D:`. Publication moves the staged object intact into the target name;
//! no bytes cross volumes. Run with `--ignored` on a Windows host that has a
//! `D:` volume.
//!
//! The settings tree deliberately does not live at the `C:\` root: that
//! directory inherits an `Authenticated Users` modify grant, which the copy
//! source-DACL guard refuses to launder into the private effect area. Real
//! settings live under the user profile, whose inherited grants are the same
//! user, SYSTEM and Administrators baseline that `%TEMP%` has.

#![cfg(windows)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use marduk_core::deployment::{
    DeploymentInputs, DeploymentMode, DeploymentSettings, OperationId, Phase, PreState,
    SettingsDigest, SettingsFile, SettingsInputs, SettingsRead, SettingsRoots, commit_deployment,
    preview_deployment_with_settings, restore,
};
use marduk_core::ids::ProfileId;
use marduk_core::recovery::{
    CopyEffects, EffectOutcome, Observation, PreImage, StepDirection, StepOutput, StepSpec,
    recover_pending,
};
use marduk_core::root_identity::{GameLayout, NativeIdentity, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::Catalog;
use marduk_storage::native_effects::NativeEffects;
use marduk_storage::operation_journal::OperationJournal;
use sha2::{Digest, Sha256};

const LAYOUT: GameLayout = GameLayout::nested(
    "Data",
    &[marduk_core::root_identity::MarkerGroup::install(&[
        "SkyrimSE.exe",
    ])],
);

fn volume_serial(identity: &RootIdentity) -> u64 {
    match identity.evidence() {
        NativeIdentity::Windows { volume_serial, .. } => *volume_serial,
        other => panic!("expected a Windows volume identity: {other:?}"),
    }
}

fn entries(path: &Path) -> Vec<String> {
    fs::read_dir(path)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect()
}

#[test]
#[ignore = "requires a Windows host with a D: volume"]
fn settings_windows_two_volumes() {
    // Settings and app data stay on C: (the user's temp area, not the drive
    // root); the game fixture is on D:. Both are disposable temp trees, never
    // the host's real settings.
    let settings_root = tempfile::tempdir().expect("writable C: temp");
    let app = tempfile::tempdir().expect("writable C: temp");
    let game_root = tempfile::tempdir_in(r"D:\").expect("a D: volume");
    let settings_path = settings_root.path().to_string_lossy().to_ascii_lowercase();
    let app_path = app.path().to_string_lossy().to_ascii_lowercase();
    let game_path = game_root.path().to_string_lossy().to_ascii_lowercase();
    assert!(
        settings_path.starts_with("c:"),
        "settings must be on C:, got {settings_path}"
    );
    assert!(
        app_path.starts_with("c:"),
        "app data must be on C:, got {app_path}"
    );
    assert!(
        game_path.starts_with("d:"),
        "the game fixture must be on D:, got {game_path}"
    );

    let game = game_root.path().join("Skyrim Special Edition");
    let plugins = settings_root.path().join("PluginSettings");
    let ini = settings_root.path().join("GameIni");
    fs::create_dir_all(game.join("Data")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
    fs::create_dir_all(&plugins).unwrap();
    fs::create_dir_all(&ini).unwrap();
    fs::create_dir_all(app.path().join("profiles/1")).unwrap();
    fs::write(plugins.join("plugins.txt"), b"original\n").unwrap();

    let paths = marduk_platform::steam::SettingsPaths {
        plugins: plugins.clone(),
        ini: ini.clone(),
    };
    let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini).unwrap();
    let settings_volume = volume_serial(binding.identities().0);
    let game_volume = volume_serial(&marduk_platform::effects::directory_identity(&game).unwrap());
    assert_ne!(
        settings_volume, game_volume,
        "the settings and game fixtures must sit on different volumes"
    );

    let roots = SettingsRoots {
        plugins: binding.identities().0.clone(),
        ini: binding.identities().1.clone(),
    };
    let mut port = NativeEffects::open_with_mode_and_settings(
        app.path(),
        &game,
        LAYOUT,
        DeploymentMode::Copy,
        Some(paths),
    )
    .unwrap();
    port.verify_settings(&roots).unwrap();

    let op = OperationId::try_from_u64(1).unwrap();
    let target = TargetFile {
        root: RootRole::PluginSettings,
        relative: RelativePath::parse("plugins.txt").unwrap(),
    };
    let bound = port.resolve_target(&target).unwrap();
    assert_eq!(
        &bound.parent,
        binding.identities().0,
        "the settings leaf binds to the settings root"
    );
    let pre = match port.observe(&bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a live plugins.txt: {other:?}"),
    };
    let payload = b"*A.esp\n";
    let mut hasher = Sha256::new();
    hasher.update(payload);
    let step = port
        .prepare(
            op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(pre.clone()),
                    backup: None,
                },
                pre: PreState::Regular(pre.clone()),
                output: StepOutput::Settings(SettingsDigest {
                    sha256: hasher.finalize().into(),
                    len: payload.len() as u64,
                }),
            },
            Some(payload),
        )
        .unwrap();

    // The operation-owned stage sits beside the settings root on C:, never in
    // the game tree on D:, so publication is a same-volume move of the staged
    // object into the target name.
    let slot = format!(
        ".marduk-settings-{}-{}",
        RootRole::PluginSettings.as_str(),
        op.get()
    );
    let stage_path = settings_root
        .path()
        .join(&slot)
        .join("0")
        .join("forward")
        .join("stage");
    assert!(stage_path.is_file(), "the settings stage must exist on C:");
    assert!(
        entries(settings_root.path()).contains(&slot),
        "the settings stage must be beside the settings root on C:"
    );
    let data = game.join("Data");
    for directory in [game_root.path(), game.as_path(), data.as_path()] {
        assert!(
            entries(directory)
                .iter()
                .all(|name| !name.starts_with(".marduk-settings-")),
            "no settings stage may be created on the game volume ({})",
            directory.display()
        );
    }

    let staged = step
        .staged
        .as_ref()
        .expect("the prepared settings step has a stage")
        .1
        .clone();
    let outcome = port.replace_existing_retain_displaced(
        &bound,
        &pre,
        step.staged.as_ref().unwrap().0,
        step.retain,
    );
    assert!(matches!(outcome, EffectOutcome::Observed(_)), "{outcome:?}");
    assert_eq!(fs::read(plugins.join("plugins.txt")).unwrap(), payload);

    // Publication moves the stage object intact into the target name.
    let published = match port.observe(&bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the published plugins.txt: {other:?}"),
    };
    assert_eq!(
        published.identity, staged.identity,
        "publication must publish the prepared stage object itself"
    );
    assert!(
        !stage_path.exists(),
        "publication must vacate the stage, not copy out of it"
    );
    assert_ne!(
        published.identity, pre.identity,
        "publication must differ from the object it replaced"
    );

    // Restore the original bytes with the stage beside the settings root.
    let restore = port
        .prepare(
            OperationId::try_from_u64(2).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: step.spec.original.clone(),
                pre: PreState::Regular(published.clone()),
                output: StepOutput::Original(step.spec.original.backup.unwrap()),
            },
            None,
        )
        .unwrap();
    let restore_staged = restore
        .staged
        .as_ref()
        .expect("the prepared restore step has a stage")
        .1
        .clone();
    let restored = port.replace_existing_retain_displaced(
        &bound,
        &published,
        restore.staged.as_ref().unwrap().0,
        restore.retain,
    );
    assert!(
        matches!(restored, EffectOutcome::Observed(_)),
        "{restored:?}"
    );
    assert_eq!(
        fs::read(plugins.join("plugins.txt")).unwrap(),
        b"original\n"
    );
    let restored_pre = match port.observe(&bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the restored plugins.txt: {other:?}"),
    };
    assert_eq!(
        restored_pre.identity, restore_staged.identity,
        "restore must publish the prepared restore stage object itself"
    );
    assert_ne!(
        restored_pre.identity, published.identity,
        "restore must differ from the object it replaced"
    );

    // Game INI publication on the same tree: the profile bytes are staged on
    // C: and published over the live file, exactly as a deploy would. The seed
    // stands in for an existing profile copy, which publication must not touch.
    let profile_ini = app.path().join("profiles/1/Skyrim.ini");
    fs::write(&profile_ini, b"seeded-profile\n").unwrap();
    fs::write(ini.join("Skyrim.ini"), b"original-ini\n").unwrap();
    let ini_target = TargetFile {
        root: RootRole::GameIni,
        relative: RelativePath::parse("Skyrim.ini").unwrap(),
    };
    let ini_bound = port.resolve_target(&ini_target).unwrap();
    assert_eq!(
        &ini_bound.parent,
        binding.identities().1,
        "the game INI leaf binds to the settings root"
    );
    let ini_pre = match port.observe(&ini_bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected a live Skyrim.ini: {other:?}"),
    };
    let ini_payload = b"profile-ini\n";
    let ini_op = OperationId::try_from_u64(3).unwrap();
    let ini_step = port
        .prepare(
            ini_op,
            0,
            StepDirection::Forward,
            &StepSpec {
                target: ini_bound.clone(),
                original: PreImage {
                    observation: PreState::Regular(ini_pre.clone()),
                    backup: None,
                },
                pre: PreState::Regular(ini_pre.clone()),
                output: StepOutput::Settings(SettingsDigest {
                    sha256: Sha256::digest(ini_payload).into(),
                    len: ini_payload.len() as u64,
                }),
            },
            Some(ini_payload),
        )
        .unwrap();
    let ini_staged = ini_step
        .staged
        .as_ref()
        .expect("the prepared game INI step has a stage")
        .1
        .clone();
    let ini_stage_slot = format!(
        ".marduk-settings-{}-{}",
        RootRole::GameIni.as_str(),
        ini_op.get()
    );
    let ini_stage_path = settings_root
        .path()
        .join(&ini_stage_slot)
        .join("0")
        .join("forward")
        .join("stage");
    assert!(
        ini_stage_path.is_file(),
        "the game INI stage must exist on C: before publication"
    );
    for directory in [game_root.path(), game.as_path(), data.as_path()] {
        assert!(
            entries(directory)
                .iter()
                .all(|name| !name.starts_with(".marduk-settings-")),
            "no settings stage may be created on the game volume ({})",
            directory.display()
        );
    }
    let ini_outcome = port.replace_existing_retain_displaced(
        &ini_bound,
        &ini_pre,
        ini_step.staged.as_ref().unwrap().0,
        ini_step.retain,
    );
    assert!(
        matches!(ini_outcome, EffectOutcome::Observed(_)),
        "{ini_outcome:?}"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), ini_payload);

    // Publication of the game INI moves the prepared stage object itself into
    // the target name and leaves no stage behind on either volume.
    let ini_published = match port.observe(&ini_bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the published Skyrim.ini: {other:?}"),
    };
    assert_eq!(
        ini_published.identity, ini_staged.identity,
        "publication must publish the prepared game INI stage object itself"
    );
    assert_ne!(
        ini_published.identity, ini_pre.identity,
        "game INI publication must differ from the object it replaced"
    );
    assert!(
        !ini_stage_path.exists(),
        "game INI publication must vacate the stage, not copy out of it"
    );
    for directory in [game_root.path(), game.as_path(), data.as_path()] {
        assert!(
            entries(directory)
                .iter()
                .all(|name| !name.starts_with(".marduk-settings-")),
            "no settings stage may be created on the game volume ({})",
            directory.display()
        );
    }

    assert_eq!(
        fs::read(&profile_ini).unwrap(),
        b"seeded-profile\n",
        "publishing a live INI must not write the profile before a capture"
    );

    // The game edits the live INI; only an explicit read then write records it.
    fs::write(ini.join("Skyrim.ini"), b"game-ini\n").unwrap();
    let captured = match port.read_settings(RootRole::GameIni, "Skyrim.ini").unwrap() {
        SettingsRead::Regular { bytes, .. } => bytes,
        other => panic!("expected a live Skyrim.ini: {other:?}"),
    };
    assert_eq!(captured, b"game-ini\n");
    assert_eq!(
        fs::read(&profile_ini).unwrap(),
        b"seeded-profile\n",
        "reading a live INI must not write the profile by itself"
    );
    let captured_retained = port
        .write_profile_setting(
            ProfileId::new(1),
            RootRole::GameIni,
            "Skyrim.ini",
            Some(&captured),
        )
        .unwrap()
        .expect("the existing profile copy is replaced and retained");
    assert_eq!(
        fs::read(&profile_ini).unwrap(),
        b"game-ini\n",
        "the profile must record the live game bytes"
    );
    assert_eq!(
        fs::read(&captured_retained).unwrap(),
        b"seeded-profile\n",
        "the replaced profile copy must be retained byte-identical"
    );

    // The captured profile bytes do not block restoring the live original.
    let edited_ini = match port.observe(&ini_bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the edited live Skyrim.ini: {other:?}"),
    };
    let ini_restore = port
        .prepare(
            OperationId::try_from_u64(4).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: ini_bound.clone(),
                original: ini_step.spec.original.clone(),
                pre: PreState::Regular(edited_ini.clone()),
                output: StepOutput::Original(ini_step.spec.original.backup.unwrap()),
            },
            None,
        )
        .unwrap();
    let ini_restored = port.replace_existing_retain_displaced(
        &ini_bound,
        &edited_ini,
        ini_restore.staged.as_ref().unwrap().0,
        ini_restore.retain,
    );
    assert!(
        matches!(ini_restored, EffectOutcome::Observed(_)),
        "{ini_restored:?}"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), b"original-ini\n");
    assert_eq!(fs::read(&profile_ini).unwrap(), b"game-ini\n");

    // A deleted live INI records absence: the profile copy is retained by the
    // checked sibling replacement and no profile leaf remains.
    fs::remove_file(ini.join("Skyrim.ini")).unwrap();
    let absent = port.read_settings(RootRole::GameIni, "Skyrim.ini").unwrap();
    assert_eq!(absent, SettingsRead::Absent);
    let retained = port
        .write_profile_setting(ProfileId::new(1), RootRole::GameIni, "Skyrim.ini", None)
        .unwrap()
        .expect("the previous profile copy is retained");
    assert!(
        !profile_ini.exists(),
        "a deleted live INI must record absence into the profile"
    );
    assert_eq!(fs::read(&retained).unwrap(), b"game-ini\n");
    assert!(!ini.join("Skyrim.ini").exists());

    // A refused capture write leaves an existing profile copy and the retained
    // sibling byte-identical; a later read and write recovers.
    fs::write(ini.join("Skyrim.ini"), b"after-fail\n").unwrap();
    fs::write(&profile_ini, b"seeded-profile\n").unwrap();
    let after_fail = match port.read_settings(RootRole::GameIni, "Skyrim.ini").unwrap() {
        SettingsRead::Regular { bytes, .. } => bytes,
        other => panic!("expected a live Skyrim.ini: {other:?}"),
    };
    port.proof().fail_next_capture();
    let refused = port.write_profile_setting(
        ProfileId::new(1),
        RootRole::GameIni,
        "Skyrim.ini",
        Some(&after_fail),
    );
    assert!(
        refused.is_err(),
        "the proof seam must refuse the capture write"
    );
    assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), b"after-fail\n");
    assert_eq!(
        fs::read(&profile_ini).unwrap(),
        b"seeded-profile\n",
        "a refused capture write must not change the profile copy"
    );
    assert_eq!(
        fs::read(&retained).unwrap(),
        b"game-ini\n",
        "a refused capture write must not change the retained sibling"
    );
    let replaced = port
        .write_profile_setting(
            ProfileId::new(1),
            RootRole::GameIni,
            "Skyrim.ini",
            Some(&after_fail),
        )
        .unwrap()
        .expect("the profile copy is replaced and retained");
    assert_eq!(fs::read(&profile_ini).unwrap(), b"after-fail\n");
    assert_eq!(
        fs::read(&replaced).unwrap(),
        b"seeded-profile\n",
        "the replaced profile copy must be retained byte-identical"
    );
}

static RESTORE_EFFECTS: AtomicUsize = AtomicUsize::new(0);

fn panic_restore_effect(cut_at: usize) {
    if RESTORE_EFFECTS.fetch_add(1, Ordering::SeqCst) == cut_at {
        panic!("proof restore cut");
    }
}

fn panic_before_first_restore_effect() {
    panic_restore_effect(0);
}

fn panic_before_third_restore_effect() {
    panic_restore_effect(2);
}

fn settings_file(role: RootRole, leaf: &str, bytes: &[u8]) -> SettingsFile {
    SettingsFile {
        role,
        relative: RelativePath::parse(leaf).unwrap(),
        sha256: Sha256::digest(bytes).into(),
        len: bytes.len() as u64,
        bytes: bytes.to_vec(),
    }
}

/// The two-volume fixture with a committed full settings deployment on the Copy
/// adapter. This is the core route: the client route has no physical Windows
/// mode and this is not one.
struct ComposedFixture {
    _settings_root: tempfile::TempDir,
    app: tempfile::TempDir,
    _game_root: tempfile::TempDir,
    game: PathBuf,
    plugins: PathBuf,
    ini: PathBuf,
    paths: marduk_platform::steam::SettingsPaths,
    installation: RootIdentity,
    data: RootIdentity,
    profile_id: ProfileId,
}

impl ComposedFixture {
    fn deployed() -> Self {
        let settings_root = tempfile::tempdir().expect("writable C: temp");
        let app = tempfile::tempdir().expect("writable C: temp");
        let game_root = tempfile::tempdir_in(r"D:\").expect("a D: volume");
        let settings_path = settings_root.path().to_string_lossy().to_ascii_lowercase();
        let app_path = app.path().to_string_lossy().to_ascii_lowercase();
        let game_path = game_root.path().to_string_lossy().to_ascii_lowercase();
        assert!(
            settings_path.starts_with("c:"),
            "settings on C: ({settings_path})"
        );
        assert!(app_path.starts_with("c:"), "app data on C: ({app_path})");
        assert!(
            game_path.starts_with("d:"),
            "game fixture on D: ({game_path})"
        );

        let game = game_root.path().join("Skyrim Special Edition");
        let plugins = settings_root.path().join("PluginSettings");
        let ini = settings_root.path().join("GameIni");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::create_dir_all(&plugins).unwrap();
        fs::create_dir_all(&ini).unwrap();
        fs::write(plugins.join("plugins.txt"), b"# original list\n*Live.esp\n").unwrap();
        fs::write(ini.join("Skyrim.ini"), b"original-one\n").unwrap();
        fs::write(ini.join("SkyrimPrefs.ini"), b"original-two\n").unwrap();

        let binding = marduk_platform::bind_installation(&game, &LAYOUT).unwrap();
        let installation = binding.identities().0.clone();
        let data = binding.identities().1.clone();
        drop(binding);

        let mut journal = OperationJournal::open(app.path()).unwrap();
        let selected = journal
            .select_verified_game_installation(
                &game,
                "skyrim_se",
                None,
                &installation,
                &data,
                Some("Data"),
            )
            .unwrap();
        let mut catalog = Catalog::open(app.path()).unwrap();
        let view = catalog
            .create_profile(
                selected.id,
                "Default",
                &[
                    ("Skyrim.ini".to_owned(), b"profile-one\n".to_vec()),
                    ("SkyrimPrefs.ini".to_owned(), b"profile-two\n".to_vec()),
                ],
            )
            .unwrap();
        let profile_id = ProfileId::new(view.header.id);
        let profile = catalog.snapshot(profile_id).unwrap();
        let inputs = catalog.deployment_inputs(profile_id).unwrap();
        drop(catalog);

        let paths = marduk_platform::steam::SettingsPaths {
            plugins: plugins.clone(),
            ini: ini.clone(),
        };
        let roots = {
            let settings =
                marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini).unwrap();
            SettingsRoots {
                plugins: settings.identities().0.clone(),
                ini: settings.identities().1.clone(),
            }
        };
        let settings_inputs = SettingsInputs {
            roots,
            files: vec![
                settings_file(RootRole::PluginSettings, "plugins.txt", b"*Managed.esp\n"),
                settings_file(RootRole::GameIni, "Skyrim.ini", b"profile-one\n"),
                settings_file(RootRole::GameIni, "SkyrimPrefs.ini", b"profile-two\n"),
            ],
            seal: Sha256::digest(b"marduk m2 settings windows composed").into(),
        };

        let mut port = NativeEffects::open_with_mode_and_settings(
            app.path(),
            &game,
            LAYOUT,
            DeploymentMode::Copy,
            Some(paths.clone()),
        )
        .unwrap();
        let plan = preview_deployment_with_settings(
            &mut journal,
            &mut port,
            &profile,
            &inputs,
            &installation,
            &data,
            DeploymentMode::Copy,
            DeploymentSettings::Full,
            Some(settings_inputs),
        )
        .unwrap();
        let committed = commit_deployment(&mut journal, &mut port, plan.id, || false).unwrap();
        assert_eq!(committed.phase, Phase::Completed, "{committed:?}");
        assert_eq!(
            fs::read(plugins.join("plugins.txt")).unwrap(),
            b"*Managed.esp\n"
        );
        assert_eq!(fs::read(ini.join("Skyrim.ini")).unwrap(), b"profile-one\n");
        assert_eq!(
            fs::read(ini.join("SkyrimPrefs.ini")).unwrap(),
            b"profile-two\n"
        );
        drop(port);
        drop(journal);

        Self {
            _settings_root: settings_root,
            app,
            _game_root: game_root,
            game,
            plugins,
            ini,
            paths,
            installation,
            data,
            profile_id,
        }
    }

    fn journal(&self) -> OperationJournal {
        OperationJournal::open(self.app.path()).unwrap()
    }

    fn port(&self) -> NativeEffects {
        NativeEffects::open_with_mode_and_settings(
            self.app.path(),
            &self.game,
            LAYOUT,
            DeploymentMode::Copy,
            Some(self.paths.clone()),
        )
        .unwrap()
    }

    fn profile_dir(&self) -> PathBuf {
        self.app
            .path()
            .join("profiles")
            .join(self.profile_id.get().to_string())
    }

    /// The game edits one live INI and deletes the other.
    fn game_edits_live_inis(&self) {
        fs::write(self.ini.join("Skyrim.ini"), b"game-one\n").unwrap();
        fs::remove_file(self.ini.join("SkyrimPrefs.ini")).unwrap();
    }

    /// Run Restore until the proof hook panics at the given effect.
    fn restore_with_cut(&self, hook: fn()) {
        RESTORE_EFFECTS.store(0, Ordering::SeqCst);
        let mut journal = self.journal();
        let mut port = self.port();
        port.proof().before_effect(hook);
        let cut = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            restore(&mut journal, &mut port, &self.installation, &self.data)
        }));
        assert!(cut.is_err(), "the proof cut must interrupt the restore");
    }

    fn recover(&self) -> Phase {
        let mut journal = self.journal();
        let mut port = self.port();
        recover_pending(&mut journal, &mut port, &self.installation, &self.data)
            .unwrap()
            .expect("the cut leaves pending restore work")
            .phase
    }
}

/// The composed plan/generation and the restore save-back ordering on the same
/// two-volume fixture. Restore is cut before its third effect, after the plugin
/// and one INI restore have completed.
#[test]
#[ignore = "requires a Windows host with a D: volume"]
fn settings_windows_composed_capture_restore() {
    let fixture = ComposedFixture::deployed();
    fixture.game_edits_live_inis();
    fixture.restore_with_cut(panic_before_third_restore_effect);

    assert_eq!(
        fs::read(fixture.plugins.join("plugins.txt")).unwrap(),
        b"# original list\n*Live.esp\n",
        "the plugin restore effect completed before the cut"
    );
    let live_ini = fs::read(fixture.ini.join("Skyrim.ini")).unwrap();
    let live_prefs = fs::read(fixture.ini.join("SkyrimPrefs.ini")).ok();
    match (live_ini.as_slice(), live_prefs.as_deref()) {
        (b"original-one\n", None) | (b"game-one\n", Some(b"original-two\n")) => {}
        other => panic!("unexpected live state after the cut: {other:?}"),
    }
    let profile_dir = fixture.profile_dir();
    assert_eq!(
        fs::read(profile_dir.join("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "the live INI was captured before the live restore write"
    );
    assert!(
        !profile_dir.join("SkyrimPrefs.ini").exists(),
        "a deleted live INI is captured as absence"
    );

    // Retry settles the remaining effect. The recorded captures are reused, so
    // the already-restored live INI is never captured over the profile copy.
    assert_eq!(fixture.recover(), Phase::Completed);
    assert_eq!(
        fs::read(fixture.ini.join("Skyrim.ini")).unwrap(),
        b"original-one\n"
    );
    assert_eq!(
        fs::read(fixture.ini.join("SkyrimPrefs.ini")).unwrap(),
        b"original-two\n"
    );
    assert_eq!(
        fs::read(profile_dir.join("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "retry does not recapture a restored original"
    );
    assert!(
        !profile_dir.join("SkyrimPrefs.ini").exists(),
        "absence survives the retry"
    );
}

/// Restore is cut before its first public effect: both live states are already
/// captured into the deployed profile and no live file has been rewritten.
#[test]
#[ignore = "requires a Windows host with a D: volume"]
fn settings_windows_composed_captures_before_first_effect() {
    let fixture = ComposedFixture::deployed();
    fixture.game_edits_live_inis();
    fixture.restore_with_cut(panic_before_first_restore_effect);

    assert_eq!(
        fs::read(fixture.plugins.join("plugins.txt")).unwrap(),
        b"*Managed.esp\n",
        "no live restore write ran before the first effect"
    );
    assert_eq!(
        fs::read(fixture.ini.join("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "the live INI still holds the game edit before the first effect"
    );
    assert!(
        !fixture.ini.join("SkyrimPrefs.ini").exists(),
        "the deleted live INI stays deleted before the first effect"
    );
    let profile_dir = fixture.profile_dir();
    assert_eq!(
        fs::read(profile_dir.join("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "the live INI was captured before the first effect"
    );
    assert!(
        !profile_dir.join("SkyrimPrefs.ini").exists(),
        "the deleted live INI was captured as absence before the first effect"
    );

    assert_eq!(fixture.recover(), Phase::Completed);
    assert_eq!(
        fs::read(fixture.plugins.join("plugins.txt")).unwrap(),
        b"# original list\n*Live.esp\n"
    );
    assert_eq!(
        fs::read(fixture.ini.join("Skyrim.ini")).unwrap(),
        b"original-one\n"
    );
    assert_eq!(
        fs::read(fixture.ini.join("SkyrimPrefs.ini")).unwrap(),
        b"original-two\n"
    );
    assert_eq!(
        fs::read(profile_dir.join("Skyrim.ini")).unwrap(),
        b"game-one\n",
        "retry does not recapture a restored original"
    );
    assert!(
        !profile_dir.join("SkyrimPrefs.ini").exists(),
        "absence survives the retry"
    );
}
