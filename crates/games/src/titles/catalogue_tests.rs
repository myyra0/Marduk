use std::fs;

use marduk_core::root_identity::{DataRoot, MarkerGroup};
use marduk_core::targets::RelativePath;
use serde_json::{Value, json};

use super::{
    CATALOGUE_SOURCES, TitleSource, load_catalogue, load_user_catalogue, registered_titles,
};
use crate::features::bethesda::{OrderSource, PluginText};
use crate::features::layout::LayoutError;
use crate::title::{
    ArchiveCapability as Archive, BethesdaPlugin, DeployCapability as Deploy, LaunchCapability,
    PluginCapability as Plugin, SaveCapability, SettingsCapability as Settings,
};

fn hex(bytes: [u8; 32]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn bundled_re_engine_definition_pins_stay_stable() {
    let mut mismatches = Vec::new();
    for (key, expected) in [
        (
            "monster_hunter_rise",
            "274192619be90bf62223e627ddc5cfc594c8cad6e448a3b4f2fb8b1f9d3f446c",
        ),
        (
            "monster_hunter_wilds",
            "eef6e31b9a8a8975e515a217aa2dcc015e8c2bc2c40c4ba92ff1e0b6b96f6ce2",
        ),
        (
            "pragmata",
            "2772383f349241ff7394d154f130a8b72a789defd6b88ee5bc8131827ffe38bd",
        ),
        (
            "resident_evil_requiem",
            "9248a6b7590583225cac3914c0d756c14b25fc928ee40c781236d9e299aa3084",
        ),
        (
            "devil_may_cry_5",
            "04a278fa57d539867879dce346c7d33e81d67d8baf9a872cd343c727167ea7a2",
        ),
        (
            "dragons_dogma_2",
            "a4f2212891cc7ffaea5f99be354b32e8cea04eda91a375a9224a55fc1e7ba06c",
        ),
        (
            "resident_evil_2",
            "e5804e0b8095a7e7c17d0beb490448ca6967fb862b5a5119bad5d82ba97cddc1",
        ),
        (
            "resident_evil_3",
            "4f95ab1ab225c4c2591bc1442b7f4e94f96252d41f4fc0f69919b5966a6e1944",
        ),
        (
            "resident_evil_4",
            "a40fc6fecb7708b9e5739050355b9dd22a0b45666d93bbcf747417eb7f8f1a7d",
        ),
        (
            "resident_evil_7",
            "66c27598a277cfb2f44dd98126e912ef2842b6c49006251c77f51dbff825593c",
        ),
        (
            "resident_evil_village",
            "c7654d233a39e893ce7e2c0262d3ab201d690a19e9f446ed2cd0ee0bebaf52ff",
        ),
        (
            "street_fighter_6",
            "20405fceabfa68dd783b327d58c6268e97e5814bd92951f465b8263e97776911",
        ),
    ] {
        let digest = crate::bundled_definition_digest(key)
            .unwrap_or_else(|| panic!("{key}: no bundled definition"));
        let actual = hex(digest);
        if actual != expected {
            mismatches.push((key, actual));
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

fn fixture(behaviour: &str) -> Value {
    json!({
        "name": "Daffy", "id": "daffy", "behaviour": behaviour, "folder": "Daffy",
        "exe": "bin/daffy.exe"
    })
}

fn accepted(document: &Value) -> crate::Title {
    let filename = format!("{}.json", document["id"].as_str().unwrap());
    load_catalogue(&[(&filename, &document.to_string())]).unwrap()[0]
}

#[test]
fn behaviours_expand_to_the_frozen_capability_matrix() {
    let cases = [
        (
            "bethesda_classic",
            "files",
            "in_root",
            Plugin::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Timestamps,
            )),
            false,
            Archive::Bsa,
            DataRoot::Child("Data"),
        ),
        (
            "bethesda_modern",
            "files",
            "in_root",
            Plugin::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text)),
            false,
            Archive::Bsa,
            DataRoot::Child("Data"),
        ),
        (
            "openmw",
            "config",
            "external",
            Plugin::ContentList(crate::ContentListSpec {
                content_key: "content",
                groundcover_key: "groundcover",
            }),
            true,
            Archive::Bsa,
            DataRoot::Child("Data Files"),
        ),
        (
            "re_engine_invalidation",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "re_engine_loose",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "fromsoftware_me3",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "fromsoftware_loose",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "bepinex",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "ue5",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "oblivion_remastered",
            "files",
            "in_root",
            Plugin::PluginsTxt(BethesdaPlugin::new(
                PluginText::ActiveOnly,
                OrderSource::Text,
            )),
            false,
            Archive::None,
            DataRoot::Child("OblivionRemastered"),
        ),
        (
            "marvel_rivals",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Child("MarvelGame/Marvel"),
        ),
        (
            "voices_of_the_void",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Child("WindowsNoEditor/VotV"),
        ),
        (
            "larian_bg3",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "plain_files",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "data_only",
            "none",
            "none",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
    ];
    for (behaviour, deploy, launch, plugin, config_settings, archive, data) in cases {
        let title = accepted(&fixture(behaviour));
        assert_eq!(title.behaviour().tag(), behaviour);
        match (deploy, title.deploy()) {
            ("files", Deploy::Files) | ("none", Deploy::None) => {}
            ("config", Deploy::Config(spec)) => {
                assert_eq!(spec.file().filename(), "openmw.cfg");
                assert_eq!(spec.format(), crate::ConfigFormat::OpenMw);
            }
            mismatch => panic!("{behaviour}: {mismatch:?}"),
        }
        match (launch, title.launch()) {
            ("in_root", LaunchCapability::InRoot("bin/daffy.exe"))
            | ("none", LaunchCapability::None) => {}
            ("external", LaunchCapability::ExternalProgram(spec)) => {
                assert_eq!(spec.config_arguments(), ["--replace", "config", "--config"]);
            }
            mismatch => panic!("{behaviour}: {mismatch:?}"),
        }
        match (config_settings, title.settings()) {
            (false, Settings::None) => {}
            (true, Settings::ConfigFile(spec)) => assert_eq!(spec.filename(), "openmw.cfg"),
            mismatch => panic!("{behaviour}: {mismatch:?}"),
        }
        assert_eq!(title.plugins(), plugin, "{behaviour}");
        assert_eq!(title.archives(), archive, "{behaviour}");
        assert_eq!(title.saves(), SaveCapability::None, "{behaviour}");
        assert_eq!(title.layout().data, data, "{behaviour}");
        assert_eq!(
            title.layout().markers,
            &[MarkerGroup::install(&["bin/daffy.exe"])]
        );
    }
}

#[test]
fn schema_rejects_unknown_fields_versions_and_unsafe_spellings() {
    for (field, value, expected) in [
        ("behaviour", json!("does_not_exist"), "behaviour"),
        ("behaviour", json!("plain-files@1"), "behaviour"),
        ("preset", json!("plain-files@1"), "preset"),
        ("deploy", json!({"kind": "files"}), "deploy"),
        ("source", json!("builtin"), "source"),
        ("launch", json!({"kind": "none"}), "launch"),
        ("plugins", json!({"kind": "none"}), "plugins"),
        ("settings", json!({"kind": "none"}), "settings"),
        ("archives", json!("bsa"), "archives"),
        (
            "import_layout",
            json!({"transform": "bepinex_plugins"}),
            "import_layout",
        ),
        ("steam", Value::Null, "steam"),
        ("steam", json!(0), "steam"),
        ("steam", json!([489830]), "steam"),
        ("steam", json!(4294967296_u64), "steam"),
        ("alt_steam_ids", Value::Null, "alt_steam_ids"),
        ("alt_steam_ids", json!([]), "alt_steam_ids"),
        ("alt_steam_ids", json!([0]), "alt_steam_ids"),
        ("alt_steam_ids", json!([123, 123]), "alt_steam_ids"),
        ("alt_exes", Value::Null, "invalid type: null"),
        ("alt_exes", json!([]), "alt_exes"),
        ("alt_exes", json!(["../bad.exe"]), "alt_exes"),
        ("stores", Value::Null, "invalid type: null"),
        ("stores", json!([]), "stores"),
        ("stores", json!(["manual", "manual"]), "stores"),
        ("stores", json!(["steam"]), "stores"),
        ("stores", json!(["unknown_store"]), "variant"),
        ("exe", Value::Null, "invalid type: null"),
        ("data", Value::Null, "invalid type: null"),
        ("markers", Value::Null, "invalid type: null"),
        ("saves", Value::Null, "invalid type: null"),
        ("name", json!(" \t"), "name"),
        ("id", json!("AUX"), "id"),
        ("folder", json!("../Daffy"), "folder"),
        ("data", json!("C:/Data"), "data"),
        ("exe", json!("NUL.exe"), "exe"),
        (
            "markers",
            json!([{"root":"install","any_of":["bin/../daffy.exe"]}]),
            "marker",
        ),
        ("markers", json!([{"root":"data","any_of":[]}]), "marker"),
        (
            "saves",
            json!({"kind":"documents","roots":[{"relative":"My Games/./Saves","extensions":["sav"]}]}),
            "saves",
        ),
    ] {
        let mut document = fixture("plain_files");
        document[field] = value;
        assert_refused("daffy.json", &document, expected);
    }
    let mut document = fixture("plain_files");
    document.as_object_mut().unwrap().remove("exe");
    assert_refused("daffy.json", &document, "markers");
    assert_refused("wrong.json", &fixture("plain_files"), "filename");
    assert_raw_refused("daffy.json", "[]", "JSON object");

    let mut dup_steam = fixture("plain_files");
    dup_steam["steam"] = json!(100);
    dup_steam["alt_steam_ids"] = json!([100]);
    assert_refused("daffy.json", &dup_steam, "alt_steam_ids");

    let mut alt_without_steam = fixture("plain_files");
    alt_without_steam["alt_steam_ids"] = json!([100]);
    assert_refused("daffy.json", &alt_without_steam, "alt_steam_ids");

    let dup_key = r#"{
        "name": "Daffy",
        "id": "daffy",
        "behaviour": "plain_files",
        "behaviour": "plain_files",
        "folder": "Daffy",
        "exe": "bin/daffy.exe"
    }"#;
    assert_raw_refused("daffy.json", dup_key, "duplicate");
}

#[test]
fn bundled_ids_are_unique_even_when_case_differs() {
    let lower = fixture("plain_files");
    let mut upper = lower.clone();
    upper["id"] = json!("DAFFY");
    let result = load_catalogue(&[
        ("daffy.json", &lower.to_string()),
        ("DAFFY.json", &upper.to_string()),
    ]);
    assert!(
        matches!(result, Err(error) if error.contains("DAFFY.json") && error.contains("duplicate"))
    );
}

#[test]
fn bundled_documents_save_roots_must_match_reviewed_rows() {
    let (filename, json) = CATALOGUE_SOURCES
        .iter()
        .copied()
        .find(|(filename, _)| *filename == "skyrim_se.json")
        .unwrap();
    let mut document: Value = serde_json::from_str(json).unwrap();
    document["saves"]["roots"].as_array_mut().unwrap().reverse();
    assert_refused(filename, &document, "reviewed");
    document.as_object_mut().unwrap().remove("saves");
    assert_refused(filename, &document, "reviewed");
    document["id"] = json!("daffy");
    document["saves"] = json!({
        "kind":"documents", "roots": [{"relative":"My Games/Daffy/Saves","extensions":["sav"]}]
    });
    assert_refused("daffy.json", &document, "reviewed");
}

fn assert_refused(filename: &str, document: &Value, expected: &str) {
    assert_raw_refused(filename, &document.to_string(), expected);
}

fn assert_raw_refused(filename: &str, document: &str, expected: &str) {
    let result = load_catalogue(&[(filename, document)]);
    assert!(
        matches!(&result, Err(error) if error.contains(filename) && error.contains(expected)),
        "expected {filename}: {expected}, got {result:?}"
    );
}

#[test]
fn executable_can_be_omitted_when_markers_identify_the_installation() {
    let mut document = fixture("ue5");
    document.as_object_mut().unwrap().remove("exe");
    document["data"] = json!("Daffy/Content/Paks");
    document["markers"] = json!([{"root":"data","any_of":["base.pak"]}]);
    let title = accepted(&document);
    assert_eq!(title.launch(), LaunchCapability::None);
    assert_eq!(title.layout().data, DataRoot::Child("Daffy/Content/Paks"));
    assert_eq!(
        title.layout().markers[0].root,
        marduk_core::root_identity::MarkerRoot::Data
    );
    assert_eq!(title.layout().markers[0].any_of, &["base.pak"]);
}

#[test]
fn user_directory_reports_bad_files_keeps_good_ones_and_reuses_interned_data() {
    let app_data = tempfile::tempdir().unwrap();
    let dir = app_data.path().join("games");
    assert!(load_user_catalogue(app_data.path()).issues().is_empty());
    fs::create_dir(&dir).unwrap();
    let mut example = fixture("plain_files");
    example["saves"] = json!({
        "kind":"documents", "roots": [{"relative":"My Games/Daffy/Saves","extensions":["sav"]}]
    });
    fs::write(dir.join("daffy.json"), example.to_string()).unwrap();
    // Case-insensitive filesystems cannot contain this pair.
    let distinct_case = !dir.join("DAFFY.json").exists();
    if distinct_case {
        example["id"] = json!("DAFFY");
        fs::write(dir.join("DAFFY.json"), example.to_string()).unwrap();
    }
    example["id"] = json!("SKYRIM_SE");
    fs::write(dir.join("SKYRIM_SE.json"), example.to_string()).unwrap();
    fs::write(dir.join("invalid.json"), "{ invalid").unwrap();
    fs::write(dir.join("wrong.json"), example.to_string()).unwrap();
    fs::write(dir.join("notes.txt"), "ignored").unwrap();
    let first = load_user_catalogue(app_data.path());
    assert_eq!(first.titles().len(), 1);
    let loaded = first.titles()[0];
    assert_eq!(loaded.key(), if distinct_case { "DAFFY" } else { "daffy" });
    assert_eq!(loaded.source(), TitleSource::User);
    assert_eq!(loaded.folder(), Some("Daffy"));
    assert!(
        matches!(loaded.saves(), SaveCapability::Documents(roots) if roots[0].relative == "My Games/Daffy/Saves")
    );
    let expected = [
        ("SKYRIM_SE.json", "bundled"),
        ("invalid.json", "invalid.json"),
        ("wrong.json", "filename"),
    ];
    for (file, reason) in expected
        .into_iter()
        .chain(distinct_case.then_some(("daffy.json", "duplicate")))
    {
        assert!(
            first
                .issues()
                .iter()
                .any(|issue| issue.contains(file) && issue.contains(reason)),
            "{file}: {:?}",
            first.issues()
        );
    }
    assert_eq!(
        first.issues().len(),
        expected.len() + usize::from(distinct_case)
    );
    let second = load_user_catalogue(app_data.path());
    assert!(std::ptr::eq(loaded, second.titles()[0]));
    assert!(
        registered_titles()
            .iter()
            .all(|title| title.source() == TitleSource::Builtin)
    );
}

fn re_import_document() -> Value {
    let mut document = fixture("re_engine_invalidation");
    document["id"] = json!("daffy_re");
    document["exe"] = json!("ReFixture.exe");
    document
}

fn routed(title: &crate::Title, entries: &[&str]) -> (String, Vec<String>) {
    let entries: Vec<RelativePath> = entries
        .iter()
        .map(|entry| RelativePath::parse(entry).unwrap())
        .collect();
    let mapped = title.map_import_layout(&entries, None).unwrap();
    (
        mapped.mapping.as_str().to_owned(),
        mapped
            .files
            .into_iter()
            .map(|file| file.target.as_str().to_owned())
            .collect(),
    )
}

#[test]
fn re_engine_behaviours_route_root_lua_scripts() {
    for tag in ["re_engine_invalidation", "re_engine_loose"] {
        let mut doc = re_import_document();
        doc["behaviour"] = json!(tag);
        let title = accepted(&doc);
        assert_eq!(
            routed(&title, &["Start.LuA", "README.txt"]),
            (
                "reframework_lua".to_owned(),
                vec!["reframework/autorun/Start.lua".to_owned()]
            ),
            "{tag}"
        );
    }
}

#[test]
fn plain_files_stays_generic() {
    let mut document = re_import_document();
    document["behaviour"] = json!("plain_files");
    assert_eq!(
        routed(&accepted(&document), &["start.LUA", "README.txt"]),
        (
            "none".to_owned(),
            vec!["start.LUA".to_owned(), "README.txt".to_owned()]
        )
    );
}

#[test]
fn lua_routing_does_not_infer_a_package_root() {
    let title = accepted(&re_import_document());
    assert_eq!(
        routed(&title, &["Download/start.lua"]),
        ("none".to_owned(), vec!["Download/start.lua".to_owned()])
    );
    assert_eq!(
        routed(&title, &["Data/start.lua"]),
        ("none".to_owned(), vec!["Data/start.lua".to_owned()])
    );
    assert_eq!(
        routed(&title, &["reframework/autorun/start.lua"]),
        (
            "none".to_owned(),
            vec!["reframework/autorun/start.lua".to_owned()]
        )
    );
    for decoy in ["natives/foo.dll", "Root.PAK", "quest.json", "dinput8.dll"] {
        assert_eq!(
            routed(&title, &[decoy]),
            ("none".to_owned(), vec![decoy.to_owned()]),
            "{decoy}"
        );
    }
}

#[test]
fn lua_routing_refuses_conflicting_claims() {
    let title = accepted(&re_import_document());
    for entries in [
        ["start.LUA", "reframework/autorun/START.lua"],
        ["start.LUA", "reframework/autorun/START.lua/note"],
        ["start.LUA", "reframework/autorun"],
        ["start.LUA", "reframework"],
        ["start.LUA", "reframework/Autorun/other.lua"],
        ["start.LUA", "REFramework/plugins/keep.dll"],
        ["start.LUA", "reframework/autorun/start.LUA"],
        ["start.LUA", "reframework/autorun/start.lua"],
    ] {
        let entries: Vec<RelativePath> = entries
            .iter()
            .map(|entry| RelativePath::parse(entry).unwrap())
            .collect();
        assert_eq!(
            title.map_import_layout(&entries, None),
            Err(LayoutError::InvalidPath),
            "{entries:?}"
        );
    }

    assert_eq!(
        routed(&title, &["start.LUA", "reframework/plugins/keep.dll"]),
        (
            "reframework_lua".to_owned(),
            vec![
                "reframework/autorun/start.lua".to_owned(),
                "reframework/plugins/keep.dll".to_owned()
            ]
        )
    );
}

#[test]
fn bundled_unity_rows_carry_bepinex_behaviour() {
    let mut rows = 0;
    for (filename, json) in CATALOGUE_SOURCES {
        let document: Value = serde_json::from_str(json).unwrap();
        let id = document["id"].as_str().unwrap();
        if !matches!(id, "riskofrain2" | "Lethal_Company") {
            continue;
        }
        rows += 1;
        assert_eq!(document["behaviour"], json!("bepinex"), "{filename}");
        let title = crate::titles::title(id).unwrap();
        assert_eq!(
            routed(
                title,
                &[
                    "plugins/Fixture/Example.dll",
                    "BepInEx/plugins/Fixture/Other.dll",
                    "README.md"
                ]
            ),
            (
                "family_layout".to_owned(),
                vec![
                    "BepInEx/plugins/Fixture/Example.dll".to_owned(),
                    "BepInEx/plugins/Fixture/Other.dll".to_owned(),
                ]
            ),
            "{id}"
        );
    }
    assert_eq!(rows, 2);

    assert_eq!(
        routed(
            crate::titles::title("peak").unwrap(),
            &["plugins/Fixture/Example.dll"]
        ),
        (
            "family_layout".to_owned(),
            vec!["BepInEx/plugins/Fixture/Example.dll".to_owned()]
        ),
        "peak"
    );

    let plain = crate::titles::title("dungeonsiege1").unwrap();
    assert_eq!(
        routed(plain, &["plugins/Fixture/Example.dll"]),
        (
            "none".to_owned(),
            vec!["plugins/Fixture/Example.dll".to_owned()]
        ),
        "dungeonsiege1"
    );
}

#[test]
fn bundled_unity_definition_pins_stay_stable() {
    for (key, expected) in [
        (
            "riskofrain2",
            "ec6f9bc985ddb8af5f088efef246bfecb567bea3396c777dd19988066e9cf7c7",
        ),
        (
            "Lethal_Company",
            "050cd9b2b1ffeffce230cee81f8c856e4e0abaa3f21d93eb572ee8c26fda47f6",
        ),
    ] {
        let digest = crate::bundled_definition_digest(key)
            .unwrap_or_else(|| panic!("{key}: no bundled definition"));
        assert_eq!(hex(digest), expected, "{key}");
    }
}

#[test]
fn every_bundled_re_engine_row_uses_re_engine_behaviour_and_routes_lua() {
    let mut invalidation = 0;
    let mut loose = 0;
    for (filename, json) in CATALOGUE_SOURCES {
        let document: Value = serde_json::from_str(json).unwrap();
        let tag = document["behaviour"].as_str().unwrap();
        match tag {
            "re_engine_invalidation" => invalidation += 1,
            "re_engine_loose" => loose += 1,
            _ => continue,
        }
        assert!(document.get("import_layout").is_none(), "{filename}");
        let key = document["id"].as_str().unwrap();
        let title = crate::titles::title(key).unwrap();
        assert_eq!(
            routed(title, &["Start.LuA"]),
            (
                "reframework_lua".to_owned(),
                vec!["reframework/autorun/Start.lua".to_owned()]
            ),
            "{key}"
        );
    }
    assert_eq!(invalidation, 8);
    assert_eq!(loose, 4);
}
