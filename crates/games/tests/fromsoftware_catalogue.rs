//! P23 title, executable and capability oracle; no game or loader runs.

use std::{fs, path::Path};

use marduk_core::root_identity::{DataRoot, MarkerGroup, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title, titles::title,
};
use marduk_platform::bind_installation;

struct Case {
    key: &'static str,
    name: &'static str,
    steam: u32,
    marker: &'static str,
    wrong_marker: &'static str,
    launch: LaunchCapability,
}

const CASES: &[Case] = &[
    Case {
        key: "darksouls",
        name: "Dark Souls: Prepare to Die Edition",
        steam: 211420,
        marker: "DATA/DARKSOULS.exe",
        wrong_marker: "DarkSoulsRemastered.exe",
        launch: LaunchCapability::InRoot("DATA/DARKSOULS.exe"),
    },
    Case {
        key: "sekiro",
        name: "Sekiro: Shadows Die Twice",
        steam: 814380,
        marker: "sekiro.exe",
        wrong_marker: "Game/armoredcore6.exe",
        launch: LaunchCapability::InRoot("sekiro.exe"),
    },
    Case {
        key: "elden_ring",
        name: "Elden Ring",
        steam: 1245620,
        marker: "Game/eldenring.exe",
        wrong_marker: "Game/nightreign.exe",
        launch: LaunchCapability::InRoot("Game/eldenring.exe"),
    },
    Case {
        key: "nightreign",
        name: "Elden Ring Nightreign",
        steam: 2622380,
        marker: "Game/nightreign.exe",
        wrong_marker: "Game/eldenring.exe",
        launch: LaunchCapability::InRoot("Game/nightreign.exe"),
    },
];

fn registered_cases() -> impl Iterator<Item = (&'static Case, &'static Title)> {
    let missing: Vec<_> = CASES
        .iter()
        .filter(|case| title(case.key).is_err())
        .map(|case| case.key)
        .collect();
    assert!(missing.is_empty(), "missing P23 descriptors: {missing:?}");
    CASES.iter().map(|case| (case, title(case.key).unwrap()))
}

#[test]
fn fromsoftware_descriptors_pin_steam_identity_and_generic_routes() {
    for (case, game) in registered_cases() {
        let key = case.key;
        assert_eq!(game.display_name(), case.name, "{key}: name");
        assert_eq!(game.stores(), &[StoreSpec::Steam(case.steam)], "{key}");
        assert_eq!(game.steam_app_id(), Some(case.steam), "{key}: Steam app");
        assert!(!game.admits_manual_selection(), "{key}: retail Steam only");
        assert_eq!(game.installation_target(), GameTarget::Windows, "{key}");
        assert_eq!(game.layout().data, DataRoot::Install, "{key}: data");
        assert_eq!(
            game.layout().markers,
            &[MarkerGroup::install(std::slice::from_ref(&case.marker))],
            "{key}: install-relative executable marker"
        );
        assert_eq!(game.deploy(), DeployCapability::Files, "{key}: Deploy");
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

fn put(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"synthetic executable marker").unwrap();
}

#[test]
fn fromsoftware_layouts_refuse_siblings_stubs_and_misplaced_executables() {
    let fixture = tempfile::tempdir().unwrap();
    let refusal = RootError::UnsupportedTarget(UnsupportedReason::Configuration);
    for (case, game) in registered_cases() {
        let root = fixture.path().join(case.key);
        let layout = game.layout();
        let misplaced = match case.marker.rsplit_once('/') {
            Some((_, leaf)) => root.join(leaf),
            None => root.join("Game").join(case.marker),
        };
        put(&misplaced);
        put(&root.join(case.wrong_marker));
        put(&root.join("Game/start_protected_game.exe"));
        assert_eq!(
            bind_installation(&root, layout).err(),
            Some(refusal),
            "{}: no sibling, flattened/nested alias, or stub fallback",
            case.key
        );

        let expected = root.join(case.marker);
        fs::create_dir_all(&expected).unwrap();
        assert_eq!(
            bind_installation(&root, layout).err(),
            Some(refusal),
            "{}: a directory is not an executable",
            case.key
        );
        fs::remove_dir(&expected).unwrap();
        put(&expected);
        let bound = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{}: positive fixture refused: {error:?}", case.key));
        let (install, data) = bound.identities();
        assert_eq!(install, data, "{}: install-as-data", case.key);
        assert!(bound.data_path().ends_with(case.key), "{}: root", case.key);
    }
}
