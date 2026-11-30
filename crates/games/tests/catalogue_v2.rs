use std::{collections::BTreeSet, fs, path::Path};

use marduk_games::titles::registered_titles;
use serde_json::Value;

#[test]
fn bundled_catalogue_has_exactly_one_document_per_registered_id() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    let mut files = BTreeSet::new();
    for file in fs::read_dir(directory).unwrap() {
        let path = file.unwrap().path();
        if path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }
        let document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let name = path.file_name().unwrap().to_str().unwrap();
        let id = document["id"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: missing per-game id"));
        assert_eq!(name, format!("{id}.json"));
        assert!(!document.as_object().unwrap().contains_key("deploy"));
        assert!(files.insert(id.to_owned()));
    }
    assert_eq!(files.len(), 144);
    assert_eq!(
        files,
        registered_titles()
            .iter()
            .map(|title| title.key().to_owned())
            .collect()
    );
}

#[test]
fn steam_identity_is_retained_without_admitting_held_steam_releases() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("catalogue");
    let without_steam = [
        "BOTG",
        "BW2",
        "Voices_Of_The_Void",
        "daggerfall_unity",
        "falloutnc",
        "grandtheftautothetrilogy_gta3",
        "grandtheftautothetrilogy_sanandreas",
        "grandtheftautothetrilogy_vicecity",
        "nfshs",
        "stalkeranomaly",
        "starsector",
        "tdu",
        "thps3",
        "thps4",
        "thug",
        "thug2",
        "ttw",
        "xp11",
    ];
    for title in registered_titles() {
        let id = title.key();
        let document: Value =
            serde_json::from_slice(&fs::read(directory.join(format!("{id}.json"))).unwrap())
                .unwrap();
        let steam = document["steam"]
            .as_u64()
            .map(|id| u32::try_from(id).unwrap());
        assert_eq!(title.steam_identity(), steam, "{id}");
        match id {
            "nehrim" => {
                assert_eq!(steam, Some(1014940));
                assert_eq!(title.steam_app_id(), None);
                assert!(title.admits_manual_selection());
            }
            "graveyard_keeper_2" => {
                assert_eq!(steam, Some(4358690));
                assert_eq!(title.steam_app_id(), None);
                assert!(title.admits_manual_selection());
            }
            _ if without_steam.contains(&id) => {
                assert!(!document.as_object().unwrap().contains_key("steam"));
                assert_eq!(title.steam_app_id(), None);
            }
            _ => {
                assert!(steam.is_some(), "{id}: missing Steam identity");
                assert_eq!(steam, title.steam_app_id(), "{id}");
            }
        }
    }
}
