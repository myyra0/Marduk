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
use sha2::{Digest, Sha256};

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

/// SHA-256 of each P28 catalogue document, lowercase hex.
const P28_SHA256: [(&str, &str); 57] = [
    (
        "ac.json",
        "c537d74f939ae0068c1c7fa13ab10c12672c82de9aa6e5fd44f7d07fdf305261",
    ),
    (
        "Blade_and_Sorcery.json",
        "ebf47af1a7a623155a122fc60965e27c31680d104c08865f947146868a27605d",
    ),
    (
        "Bloons_TD6.json",
        "3f0594f37c9dbeeedcb5b43f699c1f0f79cbb281db21247e0992565f8704e561",
    ),
    (
        "BOTG.json",
        "85b48e942a0725e8a6ea90aad0fa5334f1e69e8e3765bff39d94a1006445abd0",
    ),
    (
        "BW2.json",
        "03facf090e8a49cc87465c76641eafa9fd19b7f9c372ad8d34c1cce724f41adc",
    ),
    (
        "control.json",
        "274e6959af026d4740a7cd1693a681db4074b76d1747b73c4c605667e3d90e68",
    ),
    (
        "darkestdungeon.json",
        "bd5b0de8c46a94f2e7fc34ebfd78adb1f1266ad314d87a0cfa38ded8cf10f733",
    ),
    (
        "darkmessiahofmightandmagic.json",
        "3c6ea4c675e4ae9c9dd2699d3e4e2fc8a855c05ed1ee2e709bd647de8b9cbcb9",
    ),
    (
        "dragonage2.json",
        "3d0e50d3e8a5f9bc17bf8cfe8bb27fa117babc90bd28283cd31e50031f415b41",
    ),
    (
        "dragonsdogma.json",
        "3b982bc9553b99f93b2ced67967e7a7035f1e2ef16ca8fcc1792b330f0e92e0d",
    ),
    (
        "dungeonsiege1.json",
        "03de13ad82f7e5dc2fe4266f952850b002aca88ae5cc03a90be38acc400f1d97",
    ),
    (
        "dungeonsiegeii.json",
        "8ac70b1cc15ee04caa5821a4bc60b4a7a1ef662f3897b7af5725fc28fb22d3df",
    ),
    (
        "F1_23.json",
        "fff9d2c3572570495f4da7cd722247707105ca5333754ab4ac46b9e0f6bcd305",
    ),
    (
        "FF_XII__The_Zodiac_Age.json",
        "f996ce01fd26d2ba9851148c10e2510f7e6e7124ca277ce85a653a5f2c08c048",
    ),
    (
        "Green_Hell.json",
        "ac22d46e10eb232f1c9204e651e00351535d84a0f76113fb810fbcee034f9435",
    ),
    (
        "Grim_Dawn.json",
        "d028eea24948ae2313342ac137e88e34a821871646cd27483ca7ecfa3073ac14",
    ),
    (
        "Infection_Free_Zone.json",
        "b84b6fc49198a19dcebbbfb7c679884a8abc3a838bd73acd9f65e971663667c1",
    ),
    (
        "kerbalspaceprogram.json",
        "0f4324eeefe7d2f290d32a9a81e6c8cb0e7b1a1cae64ec80f46ad04c41f9e2be",
    ),
    (
        "Knights_of_the_Old_Republic_II.json",
        "89f3da504eb3cd5c8aa0d871062f66f71558ebe9325bebf461e1b914a2831858",
    ),
    (
        "KOTOR.json",
        "b321558e89434fdb1f6f7d0ec393f4a4434d43b1c81b014949737ce1976c8b56",
    ),
    (
        "masterduel.json",
        "a5d796452f6d86815820e21db3d0dd125fb5f042626e90fcf45c4e8fd53ea354",
    ),
    (
        "MechWarrior_5__Mercenaries.json",
        "d3b86bd9dff1b04475e06ed2958fb7cd0f730678ab80138d9fa64475b16778c0",
    ),
    (
        "metalgearsolid2mc.json",
        "b3c2a7af61693ec02b87af77c44487fe7023aa39abd50aa76f606e7df24e6ccc",
    ),
    (
        "metalgearsolid3mc.json",
        "9e8f7b5624231b1627e489b98771581b08f3cc741d4fabed15e48c2d4263a04e",
    ),
    (
        "mirrorsedge.json",
        "cbaabdefee846f2cd3c19f375d30b02737a0d45c8062dc8b6b08bf2abe9fdc90",
    ),
    (
        "Monster_Hunter_World.json",
        "d9868e94f3247799ebd3b9bea3c9bdbfba0e742f766734dfb5a9b62a4fcc5931",
    ),
    (
        "msfs2020.json",
        "a2403ffc297750ab4afdfef1efbf25924cb7badbcc58cc38ca8bf0e920d51b05",
    ),
    (
        "My_Summer_Car.json",
        "db0788f85c765933a6ffdc42b8999cac885f309f1f59b0e025352c97bd50c99a",
    ),
    (
        "nfshs.json",
        "a71dc2db8cc86759883d02258e9e02617206430ccecd3f42cebb46a3643264e3",
    ),
    (
        "NieR__Automata.json",
        "3f5f0f6dcf6895bfa59c8fe6a22597fcfe1ee08f12ab82be0695c67f38d9f053",
    ),
    (
        "Payday_2.json",
        "435742daaf474f8c267da9f10c88de875f89cb6778985717c815331f024f4b09",
    ),
    (
        "Planet_Zoo.json",
        "72a32da162f957cf50b1325d2386a518b916cfacf90bdc93e6fcd449eb8eddfd",
    ),
    (
        "railworks.json",
        "7977942d4494b3f66bc99c35bda33a0ab5b4954f8908ab15286e19699ad3b306",
    ),
    (
        "Schedule_1.json",
        "08301a3cb0c3707614c8baeb8b3fb28b4ce510bae9ba8b29b2ca6f055f8da1a7",
    ),
    (
        "Slime_Rancher.json",
        "3503783a53834fb8d6e44ab0d70eed17c6236aae0b53a4edef0bf8461dd962a3",
    ),
    (
        "stalkeranomaly.json",
        "ca60e69f2f9b4330f768b09104ba547c2e7a353e4a304e2a33838bed443c97fb",
    ),
    (
        "starsector.json",
        "67e0c7f9280a08939a7d89add6d828eaf0b46f3133399d577d18790d0fd1590f",
    ),
    (
        "starwarsempireatwar_base.json",
        "621e4e6de3769084384c9efc7ba0eb8c1572af728f068fa5907aaddfe555f571",
    ),
    (
        "starwarsempireatwar_foc.json",
        "6a40f179458b66845ad7b9272afe79fe5e5b0bad70d98ad4289808e1430ffa5c",
    ),
    (
        "Star_Wars__Outlaws.json",
        "8a17372af39f273eec0e0ab710ee5f4e8a0a47d1711f19ce607d818957424c18",
    ),
    (
        "Tainted_Grail_The_Fall_of_Avalon.json",
        "266ed5f2a2ab1c8ba2e5e66bdfed6113de035463c0a588372a9993880ff6f03a",
    ),
    (
        "tdu.json",
        "05df6682724155d6ddd12c2e75c896b5e644a1135a15abd0b559ee958fc79fb8",
    ),
    (
        "tdu2.json",
        "fa333abaeb40549ed5606e46536606893007bf2cc482a98f3987ca46f239629c",
    ),
    (
        "thebindingofisaacrebirth.json",
        "59d0505a9312ddc02ef6f5b20b4e39fe08fe96eac946a0dbc13f11017cf9463f",
    ),
    (
        "The_Witcher.json",
        "7055a94aa66566040f8212f2298ec00dc3f16a213df98d1d3e167015007fa2b4",
    ),
    (
        "thps3.json",
        "c20bf3be6ccd612fb678b5d2c662d9360f5bfb804473fb2e1bc6c6c259994ab5",
    ),
    (
        "thps4.json",
        "94591df40eb9b839a1126d8b2975177fefea054930eabaf7b158d59cbb788816",
    ),
    (
        "thug.json",
        "818597369c40c56b850844bbe94e956f2d3db0c833ebf127bc7c52f0bc7386ba",
    ),
    (
        "thug2.json",
        "d67698e0de80fd0383a10555e0f18c0744bc9842d8b467c61fe17fba4124337a",
    ),
    (
        "tmuf.json",
        "81b3aa9b6d3ba380edb016b62493749da9fb9d10b7ccf84ce0c6c9090d98f6ad",
    ),
    (
        "Ultrakill.json",
        "98d7dd9326491d2971d1804bf2c5fe660241f098341029417364f17a43867f14",
    ),
    (
        "vampirebloodlines.json",
        "76cc6806a25923b71a24d759a0e5654f8b3a983a8bbb910af7c4d7b08fa4641d",
    ),
    (
        "vc1.json",
        "64709e3ad589fc2676b60c643222b5d43a9775c14e4f8d76e52f288f833ff2cd",
    ),
    (
        "witcher2.json",
        "c903227f81ea6fa0af6319864bc5ef0a1e8fa574c4b1178e3617da88eac7bb6e",
    ),
    (
        "X4__Foundations.json",
        "9e4f2ba04d7ac30e75c70fa0cdc6ee8f2ba5cea043788ab27e8d1f4399b581c0",
    ),
    (
        "xp11.json",
        "4880424da7027e37a204d3802929740b248ba7e8e295e8ca7900257441f392fd",
    ),
    (
        "zeusandposeidon.json",
        "55b4117f0afcdd48ea86d7b5468709237e2f44b8ad15dab20c54ed93a1c199d4",
    ),
];

const PLAIN_FILES_NO_LAUNCH: &[&str] = &[
    "Bloons_TD6",
    "Monster_Hunter_World",
    "NieR__Automata",
    "Schedule_1",
    "The_Witcher",
    "ac",
    "darkestdungeon",
    "darkmessiahofmightandmagic",
    "metalgearsolid2mc",
    "metalgearsolid3mc",
    "mirrorsedge",
    "railworks",
    "starwarsempireatwar_base",
    "starwarsempireatwar_foc",
    "tmuf",
    "vc1",
    "witcher2",
];

fn digest(path: &Path) -> String {
    let digest: [u8; 32] = Sha256::digest(fs::read(path).unwrap()).into();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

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
    for (file, frozen) in P28_SHA256 {
        assert_eq!(digest(&directory.join(file)), frozen, "{file}: digest");
    }

    for (id, row) in &cases {
        let obj = row.as_object().unwrap();
        assert!(
            obj.get("deploy").is_none(),
            "{id}: deploy must come from behaviour"
        );
        assert!(obj.get("preset").is_none(), "{id}");
        assert!(obj.get("launch").is_none(), "{id}");

        let game = title(id).unwrap_or_else(|_| panic!("{id}: not registered"));
        let exe = row["exe"].as_str().unwrap();
        let data = row.get("data").and_then(Value::as_str).unwrap_or("install");
        let steam = row["steam"].as_u64().map(|id| u32::try_from(id).unwrap());
        let (deploy, launch) = match row["behaviour"].as_str().unwrap() {
            "plain_files" => (
                DeployCapability::Files,
                if PLAIN_FILES_NO_LAUNCH.contains(&id.as_str()) {
                    None
                } else {
                    Some(exe)
                },
            ),
            "bepinex" => (DeployCapability::Files, Some(exe)),
            "data_only" => (DeployCapability::None, None),
            behaviour => panic!("{id}: unexpected behaviour {behaviour}"),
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
        let data = row.get("data").and_then(Value::as_str).unwrap_or("install");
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
