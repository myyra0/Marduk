//! P24 title and layout oracle. Executable markers do not prove loader readiness.

use std::fs;

use marduk_core::root_identity::{DataRoot, MarkerGroup, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title, titles::title,
};
use marduk_platform::bind_installation;

struct Case {
    key: &'static str,
    name: &'static str,
    store: StoreSpec,
    target: GameTarget,
    marker: &'static str,
    decoy: &'static str,
    deploy: DeployCapability,
    launch: LaunchCapability,
}

const fn steam(
    key: &'static str,
    name: &'static str,
    app: u32,
    marker: &'static str,
    decoy: &'static str,
    launch: LaunchCapability,
) -> Case {
    Case {
        key,
        name,
        store: StoreSpec::Steam(app),
        target: GameTarget::Windows,
        marker,
        decoy,
        deploy: DeployCapability::Files,
        launch,
    }
}

use LaunchCapability::{InRoot, None as NoPlay};

const CASES: &[Case] = &[
    Case {
        key: "daggerfall_unity",
        name: "Daggerfall Unity",
        store: StoreSpec::Manual,
        target: GameTarget::Native,
        marker: "DaggerfallUnity.x86_64",
        decoy: "DaggerfallUnity.exe",
        deploy: DeployCapability::None,
        launch: NoPlay,
    },
    steam(
        "Hollow_Knight_Silksong",
        "Hollow Knight: Silksong",
        1030300,
        "Hollow Knight Silksong.exe",
        "Hollow Knight Silksong",
        InRoot("Hollow Knight Silksong.exe"),
    ),
    steam(
        "inscryption",
        "Inscryption",
        1092790,
        "Inscryption.exe",
        "Inscryption.x86_64",
        InRoot("Inscryption.exe"),
    ),
    steam(
        "Subnautica",
        "Subnautica",
        264710,
        "Subnautica.exe",
        "SubnauticaZero.exe",
        NoPlay,
    ),
    steam(
        "Subnautica_Below_Zero",
        "Subnautica: Below Zero",
        848450,
        "SubnauticaZero.exe",
        "Subnautica.exe",
        NoPlay,
    ),
    steam(
        "Valheim",
        "Valheim",
        892970,
        "valheim.exe",
        "valheim.x86_64",
        NoPlay,
    ),
    steam(
        "dysonsphereprogram",
        "Dyson Sphere Program",
        1366540,
        "DSPGAME.exe",
        "Risk of Rain 2.exe",
        InRoot("DSPGAME.exe"),
    ),
    Case {
        key: "graveyard_keeper_2",
        name: "Graveyard Keeper 2",
        store: StoreSpec::Manual,
        target: GameTarget::Windows,
        marker: "GraveyardKeeper2.exe",
        decoy: "Inscryption.exe",
        deploy: DeployCapability::Files,
        launch: InRoot("GraveyardKeeper2.exe"),
    },
    steam(
        "Lethal_Company",
        "Lethal Company",
        1966720,
        "Lethal Company.exe",
        "REPO.exe",
        InRoot("Lethal Company.exe"),
    ),
    steam(
        "nivalis_nights",
        "Nivalis Nights",
        1488490,
        "Nivalis Nights.exe",
        "Nivalis Nights",
        InRoot("Nivalis Nights.exe"),
    ),
    steam(
        "peak",
        "PEAK",
        3527290,
        "PEAK.exe",
        "REPO.exe",
        InRoot("PEAK.exe"),
    ),
    steam(
        "repo",
        "R.E.P.O.",
        3241660,
        "REPO.exe",
        "PEAK.exe",
        InRoot("REPO.exe"),
    ),
    steam(
        "riskofrain2",
        "Risk of Rain 2",
        632360,
        "Risk of Rain 2.exe",
        "Lethal Company.exe",
        InRoot("Risk of Rain 2.exe"),
    ),
    steam(
        "Supermarket_Simulator",
        "Supermarket Simulator",
        2670630,
        "Supermarket Simulator.exe",
        "Card Shop Simulator.exe",
        InRoot("Supermarket Simulator.exe"),
    ),
    steam(
        "TCG_Card_Shop_Simulator",
        "TCG Card Shop Simulator",
        3070070,
        "Card Shop Simulator.exe",
        "TCG Card Shop Simulator.exe",
        InRoot("Card Shop Simulator.exe"),
    ),
    steam(
        "v_rising",
        "V Rising",
        1604030,
        "VRising.exe",
        "VRisingServer.exe",
        InRoot("VRising.exe"),
    ),
];

fn registered_cases() -> impl Iterator<Item = (&'static Case, &'static Title)> {
    let missing: Vec<_> = CASES
        .iter()
        .filter(|case| title(case.key).is_err())
        .map(|case| case.key)
        .collect();
    assert!(missing.is_empty(), "missing P24 descriptors: {missing:?}");
    CASES.iter().map(|case| (case, title(case.key).unwrap()))
}

#[test]
fn unity_descriptors_pin_identity_and_only_declared_routes() {
    for (case, game) in registered_cases() {
        let key = case.key;
        assert_eq!(game.display_name(), case.name, "{key}: name");
        assert_eq!(game.stores(), &[case.store], "{key}: stores");
        assert_eq!(
            game.admits_manual_selection(),
            case.store == StoreSpec::Manual,
            "{key}: manual selection"
        );
        assert_eq!(game.installation_target(), case.target, "{key}: runtime");
        assert_eq!(game.layout().data, DataRoot::Install, "{key}: data root");
        assert_eq!(
            game.layout().markers,
            &[MarkerGroup::install(std::slice::from_ref(&case.marker))],
            "{key}: exact install-relative executable"
        );
        assert_eq!(game.deploy(), case.deploy, "{key}: Deploy");
        assert_eq!(game.launch(), case.launch, "{key}: Play");
        assert_eq!(game.plugins(), PluginCapability::None, "{key}: plugins");
        assert_eq!(game.settings(), SettingsCapability::None, "{key}: settings");
        assert_eq!(game.settings_directory(), "", "{key}: settings directory");
        assert_eq!(game.saves(), SaveCapability::None, "{key}: saves");
        assert_eq!(game.archives(), ArchiveCapability::None, "{key}: archives");
        assert!(game.tools().is_empty(), "{key}: tools");
        assert!(game.installers().is_empty(), "{key}: installers");
    }
}

#[test]
fn unity_layouts_refuse_wrong_targets_and_loader_only_roots() {
    let fixture = tempfile::tempdir().unwrap();
    let refusal = Some(RootError::UnsupportedTarget(
        UnsupportedReason::Configuration,
    ));
    for (case, game) in registered_cases() {
        let root = fixture.path().join(case.key);
        fs::create_dir_all(root.join("BepInEx/core")).unwrap();
        fs::write(root.join("BepInEx/core/BepInEx.dll"), []).unwrap();
        fs::write(root.join("start_game_bepinex.sh"), []).unwrap();
        fs::write(root.join(case.decoy), []).unwrap();
        fs::write(root.join("BepInEx").join(case.marker), []).unwrap();
        assert_eq!(
            bind_installation(&root, game.layout()).err(),
            refusal,
            "{}",
            case.key
        );

        let marker = root.join(case.marker);
        fs::create_dir(&marker).unwrap();
        assert_eq!(
            bind_installation(&root, game.layout()).err(),
            refusal,
            "{}",
            case.key
        );
        fs::remove_dir(&marker).unwrap();
        fs::write(&marker, []).unwrap();
        let bound = bind_installation(&root, game.layout())
            .unwrap_or_else(|error| panic!("{}: exact marker refused: {error:?}", case.key));
        let (install, data) = bound.identities();
        assert_eq!(install, data, "{}: install-as-data", case.key);
    }
}
