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
use std::path::Path;

use marduk_core::deployment::{
    DeploymentInputs, DeploymentMode, OperationId, PreState, SettingsDigest, SettingsRoots,
};
use marduk_core::recovery::{
    CopyEffects, EffectOutcome, Observation, PreImage, StepDirection, StepOutput, StepSpec,
};
use marduk_core::root_identity::{GameLayout, NativeIdentity, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::native_effects::NativeEffects;
use sha2::{Digest, Sha256};

const LAYOUT: GameLayout = GameLayout {
    data: "Data",
    markers: &["SkyrimSE.exe"],
};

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
}
