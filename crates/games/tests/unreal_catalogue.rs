//! P25: literal catalogue rows and exact executable admission, not runtime qualification.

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

/// The P25 batch, which now lives in the compiled catalogue beside the
/// earlier slices.
const P25_KEYS: &[&str] = &[
    "Abiotic_Factor",
    "Clair_Obscur__Expedition_33",
    "Crash_Bandicoot_4",
    "DragonSword__Awakening",
    "Dynasty_Warriors_3__Complete_Edition_Remastered",
    "Final_Fantasy_VII_Rebirth",
    "Final_Fantasy_VII_Remake_Intergrade",
    "Final_Fantasy__Resonance",
    "Gothic_1_Remake",
    "Grounded",
    "Grounded_2",
    "Halo__Campaign_Evolved",
    "Hogwarts_Legacy",
    "ICARUS",
    "Kingdom_Hearts_3",
    "Pacific_Drive",
    "Palworld",
    "Pseudoregalia",
    "Ready_or_Not",
    "RuneScape__Dragonwilds",
    "SW__Jedi_Fallen_Order",
    "Spyro_Reignited_Trilogy",
    "Stalker_2",
    "StarRupture",
    "Star_Wars__Zero_Company",
    "Stellar_Blade",
    "Subnautica_2",
    "The_Blood_of_Dawnwalker",
    "The_First_Berserker_Khazan",
    "The_Last_Caretaker",
    "Voices_Of_The_Void",
    "Windrose",
    "grandtheftautothetrilogy_gta3",
    "grandtheftautothetrilogy_sanandreas",
    "grandtheftautothetrilogy_vicecity",
    "marvel_rivals",
    "oblivion_remastered",
];

/// SHA-256 of each P25 catalogue document, lowercase hex.
const P25_SHA256: [(&str, &str); 37] = [
    (
        "Abiotic_Factor.json",
        "5e833561d50045be32bdb4ce0f0b5bc9eac8ce221f4aa8e5a2d4cea96542b293",
    ),
    (
        "Clair_Obscur__Expedition_33.json",
        "be38e8eb65d2ef06bb35d3352f6ae6f6d507296f5b0c063ffd278a118b190953",
    ),
    (
        "Crash_Bandicoot_4.json",
        "ac9e4d08f42a230ab41c071bc91b830a4ade5820fa4366c02373b6e6c33a6b90",
    ),
    (
        "DragonSword__Awakening.json",
        "0bd3ebb5f9d2a0401f7e26cc79f521818d34d40003941a2f30ea4c2cc662cb39",
    ),
    (
        "Dynasty_Warriors_3__Complete_Edition_Remastered.json",
        "84bc8527556890fdc864b7660fd41a7ad8602d4a56cfb78f4f78a6f7444a1b18",
    ),
    (
        "Final_Fantasy_VII_Rebirth.json",
        "497ada81209cdaf7f37f121146926309221c8d473b75e3473ea558a70486e49b",
    ),
    (
        "Final_Fantasy_VII_Remake_Intergrade.json",
        "616a4cb3c38042000179db593bf70243fe956dc21d34af4b5cc139b1a12932d5",
    ),
    (
        "Final_Fantasy__Resonance.json",
        "db79155b4d24b68bc208eb2eac3e463686e013ebc2d03abb1a3862c0b19e8c1d",
    ),
    (
        "Gothic_1_Remake.json",
        "4137278641484edbaa07bf0e0ec10793cf265063e8df9efbf1c1b5487180e9b0",
    ),
    (
        "Grounded.json",
        "d382195b24dfd5461ac73499be89989a197d5beba528b08ecb6196bc6a8c6e69",
    ),
    (
        "Grounded_2.json",
        "3182bd5e7ed304eab15a554b17757d8859507667c5e5bf736f7169707436d54c",
    ),
    (
        "Halo__Campaign_Evolved.json",
        "5e60ef6da15569ba26a2059d9a632131e771b1b6c3b1d9c998480a9fdf4ceffd",
    ),
    (
        "Hogwarts_Legacy.json",
        "5dd856005aec51004792478e4e84c9d6e6194ccf0ff37e88518cfa698a12211a",
    ),
    (
        "ICARUS.json",
        "e63edb4ee32ed6ea6eef701498800bf3be1acb1aefaf4433e2186802c7afa7b3",
    ),
    (
        "Kingdom_Hearts_3.json",
        "f68a8997dff0f1e0c8e4aa7e1c3b743af01d6f6523bced3131516f293e6806d2",
    ),
    (
        "Pacific_Drive.json",
        "8d2ad9df41d451ffc429432f8fda31807ba1d1bd3ff8383f336a8efa9efb6c1a",
    ),
    (
        "Palworld.json",
        "1050b513d0ab557fb07134ecc0ce22e83d288e436120ec1136e93498869229d2",
    ),
    (
        "Pseudoregalia.json",
        "5e2da050bee95852b65b2f6c1b330e86135220f79e92eff5bfbb40f599dcad5c",
    ),
    (
        "Ready_or_Not.json",
        "d08b3160dbd136e5cf1e317b587d5d858eb1b66fb432ec4d118e503ca1b7511c",
    ),
    (
        "RuneScape__Dragonwilds.json",
        "1408592b04da0613bed670982939f3a57b40a179f23de5ba54c08756e282ed9c",
    ),
    (
        "SW__Jedi_Fallen_Order.json",
        "abdd3ef687edfedda69cb2fd17874731a772f06f1438816ff0d2575e29ce9fed",
    ),
    (
        "Spyro_Reignited_Trilogy.json",
        "8bbe7f95030556fc7123acaafef213d53356f8a3f48ee4b9484c8de52cf8f48e",
    ),
    (
        "Stalker_2.json",
        "1d014964438b5e0107f25844d8bfb5228cd93e10a085e1a5c8238d7b7e23f0cd",
    ),
    (
        "StarRupture.json",
        "6d9c820ab26c53c79bd59ba11808c130d8c406046a564dc7032f503851bf0f78",
    ),
    (
        "Star_Wars__Zero_Company.json",
        "f8b8a65752f0584d6da42357134558b83eaf020efacb5188038cf30ee4b8a4d2",
    ),
    (
        "Stellar_Blade.json",
        "1a2d0c328696b7e311e4f00c8f08190240b712c49c647d521b6e7ceced1e4bc6",
    ),
    (
        "Subnautica_2.json",
        "f27725d5bcea8c76c35232ace6a1c6e202ad728b1659457d49379e486febfcd3",
    ),
    (
        "The_Blood_of_Dawnwalker.json",
        "da27ee845a68f331a2e7d5acc072fc0a0afa88103f2c98fd1a6e0fed595fb896",
    ),
    (
        "The_First_Berserker_Khazan.json",
        "519bee79217b898256aea0fd7431f88e23e914d055cd30c4a2936986d0c16c69",
    ),
    (
        "The_Last_Caretaker.json",
        "69c07ded207e7d39ab3fea4d727af1c953b03efa0412a8864e53ab87061d8cd2",
    ),
    (
        "Voices_Of_The_Void.json",
        "5a8135a26ffa9e636a7be7eb1263994fb935a1d3702005f6d10164cb2b01b2fd",
    ),
    (
        "Windrose.json",
        "9e172e9e443a4d8c46ce9accdbc0c2bee6b2cdd0e4b7ad850731cf83af7b8660",
    ),
    (
        "grandtheftautothetrilogy_gta3.json",
        "55d07b071448e49372a8842c6acafc0bdf50a52690714b8ed889a06a91a1d47d",
    ),
    (
        "grandtheftautothetrilogy_sanandreas.json",
        "7559812e78a1c50cc20aa3edf3fbd4c34f67d00d89fa18d99493025fd1151e96",
    ),
    (
        "grandtheftautothetrilogy_vicecity.json",
        "d263d9243c4d233ff5fef6f5d1a0b5fb179bfce49395c4fe9fbeeb5c641b2c53",
    ),
    (
        "marvel_rivals.json",
        "dd28c672028eb7f33d77908286d69067100abda773ec9ed88159744e224d4a86",
    ),
    (
        "oblivion_remastered.json",
        "ed3b9074a1fbf1413f6ea46c624dd8237a3af4b59ab3267a21520925d116b375",
    ),
];

fn digest(path: &Path) -> String {
    let digest: [u8; 32] = Sha256::digest(fs::read(path).unwrap()).into();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn cases() -> BTreeMap<String, Value> {
    let mut cases = BTreeMap::new();
    for entry in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let row: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let id = row["id"].as_str().unwrap().to_owned();
        if !P25_KEYS.contains(&id.as_str()) {
            continue;
        }
        assert_eq!(path.file_stem().unwrap().to_str(), Some(id.as_str()));
        assert!(cases.insert(id, row).is_none());
    }
    assert_eq!(cases.len(), 37);
    cases
}

#[test]
fn p25_documents_and_descriptors_match_each_frozen_row() {
    let cases = cases();
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    for (file, frozen) in P25_SHA256 {
        assert_eq!(digest(&directory.join(file)), frozen, "{file}: digest");
    }

    for (id, row) in &cases {
        assert!(!row.as_object().unwrap().contains_key("deploy"), "{id}");

        let game = title(id).unwrap_or_else(|_| panic!("{id}: not registered"));
        let steam = row["steam"].as_u64().map(|app| u32::try_from(app).unwrap());
        let store = steam.map_or(StoreSpec::Manual, StoreSpec::Steam);
        let exe = row["exe"].as_str().unwrap();
        let data = row["data"].as_str().unwrap();
        let (deploy, launch) = match row["preset"].as_str().unwrap() {
            "unreal@1" => (
                DeployCapability::Files,
                match row["launch"]["kind"].as_str() {
                    None => Some(exe),
                    Some("none") => None,
                    other => panic!("{id}: unexpected launch {other:?}"),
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
        assert_eq!(game.stores(), &[store], "{id}: stores");
        assert_eq!(
            game.installation_target(),
            GameTarget::Windows,
            "{id}: target"
        );
        match game.layout().data {
            DataRoot::Install => assert_eq!(data, "install", "{id}: data root"),
            DataRoot::Child(path) => assert_eq!(path, data, "{id}: data root"),
            other => panic!("{id}: unexpected data root {other:?}"),
        }
        let [marker] = game.layout().markers else {
            panic!("{id}: expected a single executable marker")
        };
        assert_eq!(marker.root, MarkerRoot::Install, "{id}: marker root");
        assert_eq!(marker.any_of, &[exe], "{id}: install-relative executable");
        assert_eq!(game.deploy(), deploy, "{id}: Deploy");
        match game.launch() {
            LaunchCapability::InRoot(program) => assert_eq!(Some(program), launch, "{id}: Play"),
            LaunchCapability::None => assert_eq!(None, launch, "{id}: Play"),
            other => panic!("{id}: unexpected launch {other:?}"),
        }
        assert_eq!(game.plugins(), PluginCapability::None, "{id}: plugins");
        assert_eq!(game.settings(), SettingsCapability::None, "{id}: settings");
        assert_eq!(game.settings_directory(), "", "{id}: settings directory");
        assert_eq!(game.saves(), SaveCapability::None, "{id}: saves");
        assert_eq!(game.archives(), ArchiveCapability::None, "{id}: archives");
        assert!(game.tools().is_empty(), "{id}: tools");
        assert!(game.installers().is_empty(), "{id}: installers");
    }
}

#[test]
fn unreal_layouts_require_the_declared_executable_in_the_outer_install() {
    let cases = cases();
    let missing: Vec<_> = cases.keys().filter(|id| title(id).is_err()).collect();
    assert!(missing.is_empty(), "missing P25 descriptors: {missing:?}");
    let fixture = tempfile::tempdir().unwrap();
    let refusal = Some(RootError::UnsupportedTarget(
        UnsupportedReason::Configuration,
    ));
    for (id, row) in &cases {
        let root = fixture.path().join(id);
        let exe = root.join(row["exe"].as_str().unwrap());
        let data = row["data"].as_str().unwrap();
        if data != "install" {
            fs::create_dir_all(root.join(data)).unwrap();
        }
        fs::create_dir_all(&exe).unwrap();
        fs::write(exe.parent().unwrap().join("UE4SS.dll"), []).unwrap();
        fs::write(root.join("OtherEdition.exe"), []).unwrap();
        if exe.parent().unwrap() != root {
            fs::write(root.join(exe.file_name().unwrap()), []).unwrap();
        }
        let layout = title(id).unwrap().layout();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::remove_dir(&exe).unwrap();
        assert_eq!(bind_installation(&root, layout).err(), refusal, "{id}");
        fs::write(&exe, []).unwrap();
        let binding = bind_installation(&root, layout)
            .unwrap_or_else(|error| panic!("{id}: exact layout refused: {error:?}"));
        let (installation, data_root) = binding.identities();
        assert_eq!(installation == data_root, data == "install", "{id}");
    }
}
