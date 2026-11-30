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
        "a9d9007fe5ee1b1275a9f1bb118f8cfecfd5bcf02f9bf904447a0b352461c9c7",
    ),
    (
        "Blade_and_Sorcery.json",
        "e11cf7e7e082f995a5b74e6783a72ba03ab527697d952313e520787db06537c4",
    ),
    (
        "Bloons_TD6.json",
        "8802ad386b05547a2c7d55306db90cb3b356ac26ee3ee4784e3eb5b7e8d9c020",
    ),
    (
        "BOTG.json",
        "5536f457ffc2df0054e40eee80b7095ad1c2b2cfcd02888a48399f7e689b3026",
    ),
    (
        "BW2.json",
        "1f7d34758143282509c18dc1c78621c82bf8e4f449f5d748962ac24c4e34c5ec",
    ),
    (
        "control.json",
        "222f9e3f50d6a59dacf4b615c6fd045af277ca49ec275a8483af652d8fcd0e7c",
    ),
    (
        "darkestdungeon.json",
        "99da2c6fabb115284ccccda8dfd4e8004b5a6f014590d8a82f8126f8f2b30beb",
    ),
    (
        "darkmessiahofmightandmagic.json",
        "5bfa5165c71c5fe631e5992367ce7fb496aca3efea6f10d8a46c0735be5ada30",
    ),
    (
        "dragonage2.json",
        "d36353d4fe23e929543140befde4ce0e8675278b386d93d91b63bfdc064549a4",
    ),
    (
        "dragonsdogma.json",
        "0f9cfb5af3746b9c858be42126f8757702929c6267ac52ec7d1acf9fb3f41637",
    ),
    (
        "dungeonsiege1.json",
        "580e8ceca52d60ac1cfde628fe075044e8e6931f8078c6ed8e5312eafd12fe78",
    ),
    (
        "dungeonsiegeii.json",
        "46305c28518de9e69282c680e1e6dd4cdcd18962bdd54b51a6dd419744ebc33f",
    ),
    (
        "F1_23.json",
        "576c6620be39adf16b6ed347ff1c63c398f6e67ff27ca041467c3b228d56650a",
    ),
    (
        "FF_XII__The_Zodiac_Age.json",
        "b1fbabfb31d8cad1d3ede30d8a358603680a3493d20df3c2722023d533afe68b",
    ),
    (
        "Green_Hell.json",
        "9d5cf8de29c97f862d8540bdfca683ea8d4280818d12c83c108b611b159573d5",
    ),
    (
        "Grim_Dawn.json",
        "52c3048ec2a0eba47644e486f9d6e8b09372c07122194fae406ea4e014d82851",
    ),
    (
        "Infection_Free_Zone.json",
        "2bd109e09775c87f3029993133e5974b6a76042f381d7a322e185b1d86f34e84",
    ),
    (
        "kerbalspaceprogram.json",
        "db4d90783a91161622ab1e3c62da38d18748068cc1c90944cf2141c9a2520863",
    ),
    (
        "Knights_of_the_Old_Republic_II.json",
        "79efa9c9467b8a80b361901566dbd666113804bbb032a3d65a5339eb24fde626",
    ),
    (
        "KOTOR.json",
        "6e6364c29d9ea44586e2201ceaef8a76b2be197bb4951b8fe10376cd23e8d7b4",
    ),
    (
        "masterduel.json",
        "1b3d6024257cb064febe08eadc352aec385bc156d2c2a087d9955b09557cef45",
    ),
    (
        "MechWarrior_5__Mercenaries.json",
        "8f5122c6295001ae9b9ad09251ebcb0b0006cba48b007a63bc151a33c3c5df66",
    ),
    (
        "metalgearsolid2mc.json",
        "167ca4d752da7cb4d35c54cb7bd6662892fe7484da35e70352f2397c00756edf",
    ),
    (
        "metalgearsolid3mc.json",
        "5ef2ee79b1346810badee15a7b04fc057957618b297a0915c1602f5c03c22797",
    ),
    (
        "mirrorsedge.json",
        "5b3c17676e1e33031ef590ff61c506125adecdac23bf3e5206f6e35e3e5ae659",
    ),
    (
        "Monster_Hunter_World.json",
        "57fd5fdcbee554c3ceeb6b8c27c7135a1d808ca579358d90860eeb148e199647",
    ),
    (
        "msfs2020.json",
        "4f945e6f16cae98091fe1d15fc66277ccb6d1938d262984f0c08f472acfebc1d",
    ),
    (
        "My_Summer_Car.json",
        "fcaba56b0c7180ff097fa004181cfbe2d038dd5f9a166995302589ce20158753",
    ),
    (
        "nfshs.json",
        "134416c36ad1af94ecef5e3a8915a1035bae7a0bc9d3d0f7fc72a28dcaf106f0",
    ),
    (
        "NieR__Automata.json",
        "e6afa810761302a2a06fc028995619db58c2fd46ee26fac6d09caf676de28a35",
    ),
    (
        "Payday_2.json",
        "d1edbd3c7f47441504ed90e886cce424c1758d7f236faf721c92b4937387307d",
    ),
    (
        "Planet_Zoo.json",
        "447e50fd789ef350cba39b314b4de17cc17435790cc2053ea6eca7adb57b87c4",
    ),
    (
        "railworks.json",
        "286bf4c07cc9f8bb61e850e09bed6c646d61f78a217cbed2ba412ce8d8363ead",
    ),
    (
        "Schedule_1.json",
        "001dfd26caed56fe9f54a43554cc1564d1bf588e135c95f8d6e4d9376a2fc193",
    ),
    (
        "Slime_Rancher.json",
        "0574ab85f33a13d1a547217513a1e73f9115c8a17cbce84e46b98c099a71ecd6",
    ),
    (
        "stalkeranomaly.json",
        "ad8912ad4d2d6d358683e60d943d6ddba159948251bfc9507c73292ec8f30ad0",
    ),
    (
        "starsector.json",
        "018ee427ffa5aa81ba734f33e59756a7ade1920f35005ccacce9097d20fed6be",
    ),
    (
        "starwarsempireatwar_base.json",
        "b909cd9377b3941c33f0196b8eaede13215a1f4636c462dbed8872a02606f114",
    ),
    (
        "starwarsempireatwar_foc.json",
        "2b2e0600cae5bda966a87e5da97c6b602b16d71c225120783a0d5c921c30d60a",
    ),
    (
        "Star_Wars__Outlaws.json",
        "4081f1777a14d31f0b5e62fa857c87d41c115787bb120a713d15f6ace4f5cf70",
    ),
    (
        "Tainted_Grail_The_Fall_of_Avalon.json",
        "c99d249932e0ea16e26577950e0ac42f09ee6aff1350b3165206e36f03957833",
    ),
    (
        "tdu.json",
        "1f46836b8067171bef954dc8cfdad6d82b82edaa9961366b240a78bb098aaa36",
    ),
    (
        "tdu2.json",
        "9a89455625428e12a241f0429e88c36425cb46084d37073e35184e88ca79da3b",
    ),
    (
        "thebindingofisaacrebirth.json",
        "04d549abb4b155276aab3efda5c7f3fc23ec862685f28bc9072c5da96ec66e4b",
    ),
    (
        "The_Witcher.json",
        "cd4788763814a130934e5d6f9ae94e6f3408df65c010bbc41b9fd4b9784ef02a",
    ),
    (
        "thps3.json",
        "206c7025a378a5fcac7727031f000edf0b915b94a0ea7a205362029c7b31d2f8",
    ),
    (
        "thps4.json",
        "d78124347fa4bd666bec9378e0c9cf68e7c680d11ebbe7f913f78b83fcbe56b3",
    ),
    (
        "thug.json",
        "ab67183ac02908c1c2934dfdbfe5ad02aa8a472fad827dbbdfce2ea1e0118c52",
    ),
    (
        "thug2.json",
        "426aba057c01a2839e3e45fbc56e08b819297f01139902e0c43edf7258623290",
    ),
    (
        "tmuf.json",
        "222b5759b036f5a3937e6e7c73f74f82456f7cd6f1ca31027de702a282981174",
    ),
    (
        "Ultrakill.json",
        "2e45516b1bbc654d3a01f8ebfc76c820c8341a311445728e5834e952c701566b",
    ),
    (
        "vampirebloodlines.json",
        "be0c2a9e8b3d954c6be54cebe267d22f919360925a68814ae039f45554a0a004",
    ),
    (
        "vc1.json",
        "acc5c0dc2b6ed663b0ae0e52622c63d14fdd22f1d455d75c4d2ce0901b70cf00",
    ),
    (
        "witcher2.json",
        "eaf5d8d2305c7c3c6ba202f5368f1cd6683a54b7e68c0286877d1a0dfab1d2ef",
    ),
    (
        "X4__Foundations.json",
        "82fab44b871d1e2b5f157ef5e27368570535f55f68636c5e5f87b55e84c98939",
    ),
    (
        "xp11.json",
        "b2a1ff3180cd5d2b13ed1b02dea9d687b76082863c245aef441f2be553a843cb",
    ),
    (
        "zeusandposeidon.json",
        "2d7222c0ee1a93fcf85269145bb6357a86cb63828c53a74dbc57810e10f4baf3",
    ),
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
        assert!(
            row.get("deploy").is_none(),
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
