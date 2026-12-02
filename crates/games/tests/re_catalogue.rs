//! P22 descriptor and marker oracle; nothing here launches a game or loader.

use std::{fs, path::Path};

use marduk_core::root_identity::{DataRoot, MarkerGroup, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title, ToolKind, titles::title,
};
use marduk_platform::bind_installation;

struct Case {
    key: &'static str,
    name: &'static str,
    steam: u32,
    exe: &'static str,
    ini: &'static str,
}

const fn row(
    key: &'static str,
    name: &'static str,
    steam: u32,
    exe: &'static str,
    ini: &'static str,
) -> Case {
    Case {
        key,
        name,
        steam,
        exe,
        ini,
    }
}

const CASES: &[Case] = &[
    row(
        "devil_may_cry_5",
        "Devil May Cry 5",
        601150,
        "DevilMayCry5.exe",
        "dmc5config.ini",
    ),
    row(
        "dragons_dogma_2",
        "Dragon's Dogma 2",
        2054970,
        "DD2.exe",
        "config.ini",
    ),
    row(
        "resident_evil_2",
        "Resident Evil 2",
        883710,
        "re2.exe",
        "re2_config.ini",
    ),
    row(
        "resident_evil_3",
        "Resident Evil 3",
        952060,
        "re3.exe",
        "re3_config.ini",
    ),
    row(
        "resident_evil_4",
        "Resident Evil 4",
        2050650,
        "re4.exe",
        "local_config.ini",
    ),
    row(
        "resident_evil_7",
        "Resident Evil 7: Biohazard",
        418370,
        "re7.exe",
        "re7_config.ini",
    ),
    row(
        "resident_evil_village",
        "Resident Evil Village",
        1196590,
        "re8.exe",
        "config.ini",
    ),
    row(
        "street_fighter_6",
        "Street Fighter 6",
        1364780,
        "StreetFighter6.exe",
        "config.ini",
    ),
    row(
        "monster_hunter_rise",
        "Monster Hunter Rise",
        1446780,
        "MonsterHunterRise.exe",
        "config.ini",
    ),
    row(
        "monster_hunter_wilds",
        "Monster Hunter Wilds",
        2246340,
        "MonsterHunterWilds.exe",
        "config.ini",
    ),
    row(
        "pragmata",
        "Pragmata",
        3357650,
        "PRAGMATA.exe",
        "config.ini",
    ),
    row(
        "resident_evil_requiem",
        "Resident Evil Requiem",
        3764200,
        "re9.exe",
        "config.ini",
    ),
];

fn registered_cases() -> impl Iterator<Item = (&'static Case, &'static Title)> {
    let missing: Vec<_> = CASES
        .iter()
        .filter(|case| title(case.key).is_err())
        .map(|case| case.key)
        .collect();
    assert!(missing.is_empty(), "missing P22 descriptors: {missing:?}");
    CASES.iter().map(|case| (case, title(case.key).unwrap()))
}

#[test]
fn re_descriptors_pin_steam_identity_and_generic_routes() {
    for (case, game) in registered_cases() {
        let key = case.key;
        assert_eq!(game.display_name(), case.name, "{key}: name");
        assert_eq!(
            game.stores(),
            &[StoreSpec::Steam(case.steam)],
            "{key}: stores"
        );
        assert_eq!(game.steam_app_id(), Some(case.steam), "{key}: Steam app");
        assert!(!game.admits_manual_selection(), "{key}: retail Steam only");
        assert_eq!(game.installation_target(), GameTarget::Windows, "{key}");
        assert_eq!(game.layout().data, DataRoot::Install, "{key}: data");
        assert_eq!(
            game.layout().markers,
            &[MarkerGroup::install(std::slice::from_ref(&case.exe))],
            "{key}: executable marker"
        );
        assert_eq!(game.deploy(), DeployCapability::Files, "{key}: Deploy");
        assert_eq!(
            game.launch(),
            LaunchCapability::InRoot(case.exe),
            "{key}: Play"
        );
        assert_eq!(game.plugins(), PluginCapability::None, "{key}: plugins");
        assert_eq!(game.settings(), SettingsCapability::None, "{key}: settings");
        assert_eq!(game.settings_directory(), "", "{key}: not Documents INI");
        assert_eq!(game.saves(), SaveCapability::None, "{key}: saves");
        assert_eq!(game.archives(), ArchiveCapability::None, "{key}: archives");
        if game.behaviour().tag() == "re_engine_invalidation" {
            assert_eq!(game.tools(), &[ToolKind::RePakRestore], "{key}: tools");
        } else {
            assert!(game.tools().is_empty(), "{key}: tools");
        }
        assert!(game.installers().is_empty(), "{key}: installers");
    }
}

fn put(root: &Path, name: &str) {
    fs::write(root.join(name), b"synthetic basename marker").unwrap();
}

#[test]
fn re_layouts_bind_only_the_selected_title_executable_at_install_root() {
    let fixture = tempfile::tempdir().unwrap();
    let refusal = RootError::UnsupportedTarget(UnsupportedReason::Configuration);
    for (case, game) in registered_cases() {
        let root = fixture.path().join(case.key);
        let nested = root.join("Data");
        let layout = game.layout();
        fs::create_dir_all(&nested).unwrap();
        put(&root, case.ini);
        put(&root, "dinput8.dll");
        put(&root, "re_chunk_000.pak");
        let lookalike = CASES.iter().find(|other| other.key != case.key).unwrap();
        put(&root, lookalike.exe);
        put(&nested, case.exe);
        assert_eq!(
            bind_installation(&root, layout).err(),
            Some(refusal),
            "{}: sibling title, common RE files and a nested exe are decoys",
            case.key
        );
        fs::create_dir(root.join(case.exe)).unwrap();
        assert_eq!(
            bind_installation(&root, layout).err(),
            Some(refusal),
            "{}: a directory is not an executable marker",
            case.key
        );
        fs::remove_dir(root.join(case.exe)).unwrap();
        put(&root, case.exe);
        let bound = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{}: positive fixture refused: {error:?}", case.key));
        let (install, data) = bound.identities();
        assert_eq!(install, data, "{}: root-relative data", case.key);
        assert!(bound.data_path().ends_with(case.key), "{}: root", case.key);
    }
}
