use std::{collections::BTreeSet, fs, path::Path};

use marduk_games::titles::{load_user_catalogue, registered_titles};
use serde_json::{Value, json};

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
        let object = document.as_object().unwrap();
        assert!(
            object.get("behaviour").and_then(Value::as_str).is_some(),
            "{name}: missing string `behaviour`"
        );
        for forbidden in [
            "deploy",
            "preset",
            "import_layout",
            "plugins",
            "settings",
            "archives",
            "launch",
        ] {
            assert!(
                !object.contains_key(forbidden),
                "{name}: forbidden legacy key `{forbidden}`"
            );
        }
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
fn user_catalogue_refuses_unknown_behaviour_null_fields_and_bundled_collisions() {
    let app_data = tempfile::tempdir().unwrap();
    let games = app_data.path().join("games");
    fs::create_dir(&games).unwrap();

    fs::write(
        games.join("valid_socket.json"),
        json!({
            "id": "valid_socket",
            "name": "Valid Socket Game",
            "behaviour": "plain_files",
            "folder": "ValidSocket",
            "exe": "Valid.exe"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        games.join("bad_behaviour.json"),
        json!({
            "id": "bad_behaviour",
            "name": "Bad Behaviour",
            "behaviour": "does_not_exist",
            "folder": "BadBehaviour",
            "exe": "Bad.exe"
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        games.join("unknown_field.json"),
        json!({
            "id": "unknown_field",
            "name": "Unknown Field",
            "behaviour": "plain_files",
            "folder": "UnknownField",
            "exe": "Unknown.exe",
            "extra": true
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        games.join("null_steam.json"),
        json!({
            "id": "null_steam",
            "name": "Null Steam",
            "behaviour": "plain_files",
            "folder": "NullSteam",
            "exe": "NullSteam.exe",
            "steam": null
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        games.join("null_data.json"),
        json!({
            "id": "null_data",
            "name": "Null Data",
            "behaviour": "plain_files",
            "folder": "NullData",
            "exe": "NullData.exe",
            "data": null
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        games.join("SKYRIM_SE.json"),
        json!({
            "id": "SKYRIM_SE",
            "name": "Skyrim Collision",
            "behaviour": "plain_files",
            "folder": "SkyrimCollision",
            "exe": "SkyrimSE.exe"
        })
        .to_string(),
    )
    .unwrap();

    let catalogue = load_user_catalogue(app_data.path());
    assert_eq!(catalogue.titles().len(), 1);
    assert_eq!(catalogue.titles()[0].key(), "valid_socket");
    for (file, needle) in [
        ("bad_behaviour.json", "does_not_exist"),
        ("unknown_field.json", "extra"),
        ("null_steam.json", "null"),
        ("null_data.json", "null"),
        ("SKYRIM_SE.json", "bundled"),
    ] {
        assert!(
            catalogue
                .issues()
                .iter()
                .any(|issue| issue.contains(file) && issue.contains(needle)),
            "expected issue for {file} ({needle}), got {:?}",
            catalogue.issues()
        );
    }
    assert_eq!(catalogue.issues().len(), 5, "{:?}", catalogue.issues());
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
