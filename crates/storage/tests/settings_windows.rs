//! Windows two-volume settings witness.
//!
//! Creates disposable settings and game trees on `C:` and `D:`; it never reads
//! or writes a real Skyrim settings directory. Run with `--ignored` on a
//! Windows host that has a `D:` volume. The row stays `not run` until that run
//! is recorded.

#![cfg(windows)]

use std::fs;

use marduk_core::deployment::{
    DeploymentInputs, DeploymentMode, OperationId, PreState, SettingsDigest, SettingsRoots,
};
use marduk_core::recovery::{
    CopyEffects, EffectOutcome, Observation, PreImage, StepDirection, StepOutput, StepSpec,
};
use marduk_core::root_identity::GameLayout;
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use marduk_storage::native_effects::NativeEffects;
use sha2::{Digest, Sha256};

const LAYOUT: GameLayout = GameLayout {
    data: "Data",
    markers: &["SkyrimSE.exe"],
};

#[test]
#[ignore = "requires a Windows host with a D: volume"]
fn settings_windows_two_volumes() {
    // Settings (and the app) stay on C:; the game fixture is on D:. Both are
    // disposable temp trees, never the host's real settings.
    let settings_root = tempfile::tempdir_in(r"C:\").expect("writable C: temp");
    let game_root = tempfile::tempdir_in(r"D:\").expect("a D: volume");
    let settings_path = settings_root.path().to_string_lossy().to_ascii_lowercase();
    let game_path = game_root.path().to_string_lossy().to_ascii_lowercase();
    assert!(
        settings_path.starts_with("c:"),
        "settings must be on C:, got {settings_path}"
    );
    assert!(
        game_path.starts_with("d:"),
        "the game fixture must be on D:, got {game_path}"
    );

    let app = tempfile::tempdir_in(r"C:\").expect("writable C: temp");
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
    let outcome = port.replace_existing_retain_displaced(
        &bound,
        &pre,
        step.staged.as_ref().unwrap().0,
        step.retain,
    );
    assert!(matches!(outcome, EffectOutcome::Observed(_)), "{outcome:?}");
    assert_eq!(fs::read(plugins.join("plugins.txt")).unwrap(), payload);

    // Restore the original bytes across the same volume boundary.
    let observed = match port.observe(&bound) {
        Observation::Regular(fingerprint) => fingerprint,
        other => panic!("expected the published plugins.txt: {other:?}"),
    };
    let restore = port
        .prepare(
            OperationId::try_from_u64(2).unwrap(),
            0,
            StepDirection::Forward,
            &StepSpec {
                target: bound.clone(),
                original: step.spec.original.clone(),
                pre: PreState::Regular(observed.clone()),
                output: StepOutput::Original(step.spec.original.backup.unwrap()),
            },
            None,
        )
        .unwrap();
    let restored = port.replace_existing_retain_displaced(
        &bound,
        &observed,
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
}
