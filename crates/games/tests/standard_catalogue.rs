//! P28: frozen v2 inputs and static capabilities, not game availability.

use std::{collections::BTreeMap, fs, path::Path};

use marduk_core::root_identity::{DataRoot, MarkerRoot, RootError, UnsupportedReason};
use marduk_games::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec,
    titles::{TitleSource, title},
};
use marduk_platform::bind_installation;
use serde_json::Value;

/// The 57 documents were frozen as drafts before registration, and the
/// catalogue mixes them with earlier batches; the batch is named here.
const P28_KEYS: [&str; 57] = [
    "ac",
    "Blade_and_Sorcery",
    "Bloons_TD6",
    "BOTG",
    "BW2",
    "control",
    "darkestdungeon",
    "darkmessiahofmightandmagic",
    "dragonage2",
    "dragonsdogma",
    "dungeonsiege1",
    "dungeonsiegeii",
    "F1_23",
    "FF_XII__The_Zodiac_Age",
    "Green_Hell",
    "Grim_Dawn",
    "Infection_Free_Zone",
    "kerbalspaceprogram",
    "Knights_of_the_Old_Republic_II",
    "KOTOR",
    "masterduel",
    "MechWarrior_5__Mercenaries",
    "metalgearsolid2mc",
    "metalgearsolid3mc",
    "mirrorsedge",
    "Monster_Hunter_World",
    "msfs2020",
    "My_Summer_Car",
    "nfshs",
    "NieR__Automata",
    "Payday_2",
    "Planet_Zoo",
    "railworks",
    "Schedule_1",
    "Slime_Rancher",
    "stalkeranomaly",
    "starsector",
    "starwarsempireatwar_base",
    "starwarsempireatwar_foc",
    "Star_Wars__Outlaws",
    "Tainted_Grail_The_Fall_of_Avalon",
    "tdu",
    "tdu2",
    "thebindingofisaacrebirth",
    "The_Witcher",
    "thps3",
    "thps4",
    "thug",
    "thug2",
    "tmuf",
    "Ultrakill",
    "vampirebloodlines",
    "vc1",
    "witcher2",
    "X4__Foundations",
    "xp11",
    "zeusandposeidon",
];

fn cases() -> BTreeMap<String, Value> {
    let mut rows = BTreeMap::new();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    for key in P28_KEYS {
        let path = directory.join(format!("{key}.json"));
        let row: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let id = row["id"].as_str().unwrap().to_owned();
        assert_eq!(path.file_stem().unwrap().to_str(), Some(id.as_str()));
        assert_eq!(path.extension().unwrap(), "json");
        assert!(rows.insert(id, row).is_none());
    }
    assert_eq!(rows.len(), 57);
    rows
}

#[test]
fn p28_documents_and_descriptors_match_each_frozen_row() {
    let cases = cases();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    let missing: Vec<_> = cases
        .keys()
        .filter(|key| !directory.join(format!("{key}.json")).is_file())
        .collect();
    assert!(
        missing.is_empty(),
        "missing P28 catalogue documents: {missing:?}"
    );

    for (id, row) in &cases {
        let actual: Value =
            serde_json::from_slice(&fs::read(directory.join(format!("{id}.json"))).unwrap())
                .unwrap();
        assert_eq!(&actual, row, "{id}: v2 document");
        assert!(
            actual.get("deploy").is_none(),
            "{id}: deploy must come from preset"
        );

        let game = title(id).unwrap_or_else(|_| panic!("{id}: not registered"));
        let exe = row["exe"].as_str().unwrap();
        let data = row["data"].as_str().unwrap();
        let steam = row["steam"].as_u64().map(|id| u32::try_from(id).unwrap());
        let (deploy, launch) = match row["preset"].as_str().unwrap() {
            "plain-files@1" => (
                DeployCapability::Files,
                match row["launch"]["kind"].as_str() {
                    None => Some(exe),
                    Some("none") => None,
                    kind => panic!("{id}: unexpected launch kind {kind:?}"),
                },
            ),
            "data-only@1" => (DeployCapability::None, None),
            preset => panic!("{id}: unexpected preset {preset}"),
        };
        assert_eq!(game.source(), TitleSource::Builtin, "{id}: source");
        assert_eq!(
            game.display_name(),
            row["name"].as_str().unwrap(),
            "{id}: name"
        );
        assert_eq!(game.folder(), row["folder"].as_str(), "{id}: folder");
        assert_eq!(game.steam_identity(), steam, "{id}: Steam identity");
        assert_eq!(game.steam_app_id(), steam, "{id}: Steam admission");
        assert_eq!(
            game.stores(),
            &[steam.map_or(StoreSpec::Manual, StoreSpec::Steam)],
            "{id}: stores"
        );
        assert_eq!(game.installation_target(), GameTarget::Windows, "{id}");
        match game.layout().data {
            DataRoot::Install => assert_eq!(data, "install", "{id}: data root"),
            DataRoot::Child(path) => assert_eq!(path, data, "{id}: data root"),
            other => panic!("{id}: unexpected data root {other:?}"),
        }
        let [marker] = game.layout().markers else {
            panic!("{id}: expected one executable marker");
        };
        assert_eq!(marker.root, MarkerRoot::Install, "{id}: marker root");
        assert_eq!(marker.any_of, &[exe], "{id}: executable marker");
        assert_eq!(game.deploy(), deploy, "{id}: deploy");
        match game.launch() {
            LaunchCapability::InRoot(program) => assert_eq!(Some(program), launch, "{id}: Play"),
            LaunchCapability::None => assert_eq!(None, launch, "{id}: Play"),
            other => panic!("{id}: unexpected launch {other:?}"),
        }
        match (game.saves(), row.get("saves")) {
            (SaveCapability::None, None) => {}
            (SaveCapability::GameRelative([root]), Some(saves)) => {
                assert_eq!(saves["kind"], "game_relative", "{id}: save kind");
                assert_eq!(
                    saves["roots"],
                    serde_json::json!([{
                        "relative": root.relative, "extensions": root.extensions,
                    }]),
                    "{id}: save roots"
                );
            }
            (actual, expected) => panic!("{id}: saves {actual:?}, expected {expected:?}"),
        }
        assert_eq!(game.plugins(), PluginCapability::None, "{id}: plugins");
        assert_eq!(game.settings(), SettingsCapability::None, "{id}: settings");
        assert_eq!(game.archives(), ArchiveCapability::None, "{id}: archives");
        assert!(game.tools().is_empty(), "{id}: tools");
        assert!(game.installers().is_empty(), "{id}: installers");
    }
}

#[test]
fn standard_layouts_need_the_exact_exe_and_declared_data_root() {
    let cases = cases();
    let missing: Vec<_> = cases.keys().filter(|key| title(key).is_err()).collect();
    assert!(missing.is_empty(), "missing P28 descriptors: {missing:?}");
    let fixture = tempfile::tempdir().unwrap();
    let refusal = Some(RootError::UnsupportedTarget(
        UnsupportedReason::Configuration,
    ));
    for (id, row) in cases {
        let root = fixture.path().join(&id);
        let exe = root.join(row["exe"].as_str().unwrap());
        let data = row["data"].as_str().unwrap();
        let layout = title(&id).unwrap().layout();
        fs::create_dir_all(&exe).unwrap();
        if data != "install" {
            fs::create_dir_all(root.join(data)).unwrap();
        }
        fs::write(root.join("OtherEdition.exe"), []).unwrap();
        if exe.parent().unwrap() != root {
            fs::write(root.join(exe.file_name().unwrap()), []).unwrap();
        }
        assert_eq!(
            bind_installation(&root, layout).err(),
            refusal,
            "{id}: exe is a directory"
        );
        fs::remove_dir(&exe).unwrap();
        assert_eq!(
            bind_installation(&root, layout).err(),
            refusal,
            "{id}: exe is missing"
        );
        fs::write(&exe, []).unwrap();
        if data != "install" {
            let data_dir = root.join(data);
            fs::remove_dir(&data_dir).unwrap();
            assert!(
                bind_installation(&root, layout).is_err(),
                "{id}: data root missing"
            );
            fs::create_dir(&data_dir).unwrap();
        }
        let binding = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{id}: exact layout refused: {error:?}"));
        let (installation, content) = binding.identities();
        assert_eq!(installation == content, data == "install", "{id}");
    }
}
