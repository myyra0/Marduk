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
    for (key, expected) in [
        (
            "monster_hunter_rise",
            "c18d9f9638141bdf52b150596c81b9cbd2c3973bf3c1f80b7d8845264a9f335b",
        ),
        (
            "monster_hunter_wilds",
            "fc15b25e6731ce798f6cb0fdb9e97064a6d5f86249d5a4e8aafb4e3b2c7f5171",
        ),
        (
            "pragmata",
            "086eb87a0792e925ee831b855946b61be0db7580ddef70705ebfea89760cd140",
        ),
        (
            "resident_evil_requiem",
            "7436227345df74b6ffbac22109b8d01089929349121325f8d67481b47a6da13e",
        ),
        (
            "devil_may_cry_5",
            "0a5060dd52a82f792a34b82fbea0f4b7f86cf719569036db7635b596f21ec6f9",
        ),
        (
            "dragons_dogma_2",
            "3e4a9cf66f0c5a8921b0e853afa4cca36c5bcb30e68061fef03eb0a284c3b8eb",
        ),
        (
            "resident_evil_2",
            "2b443a88014c6a3779755703e6b956a367256742dd415da8da942bfb0f9f1a3c",
        ),
        (
            "resident_evil_3",
            "f38e0e2f67809736b8f995427e209c4538c2ce4738aa1695561642fe961dd56a",
        ),
        (
            "resident_evil_4",
            "2048c2b802f154e26319e843c6dce13c85ec2c646ebd96c878676d8742a0d031",
        ),
        (
            "resident_evil_7",
            "5356e83961b0fabafabe54cad5cb7ed125cf7e6902e6fd05d4447f67a5cc4bcc",
        ),
        (
            "resident_evil_village",
            "af9098f2acd3db0ab72aca29525d8e089ffac994fef3cd4281dfb10b6d1535fb",
        ),
        (
            "street_fighter_6",
            "d7b0dc5841b48703b84407acab79801c7b3e6ace4f9902f23ed5fc3f17a9023d",
        ),
    ] {
        let digest = crate::bundled_definition_digest(key)
            .unwrap_or_else(|| panic!("{key}: no bundled definition"));
        assert_eq!(hex(digest), expected, "{key}");
    }
}

fn fixture(preset: &str) -> Value {
    json!({
        "name": "Daffy", "id": "daffy", "preset": preset, "folder": "Daffy",
        "exe": "bin/daffy.exe"
    })
}

fn accepted(document: &Value) -> crate::Title {
    let filename = format!("{}.json", document["id"].as_str().unwrap());
    load_catalogue(&[(&filename, &document.to_string())]).unwrap()[0]
}

#[test]
fn presets_expand_to_the_frozen_capability_matrix() {
    let cases = [
        (
            "bethesda-classic@1",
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
            "bethesda-modern@1",
            "files",
            "in_root",
            Plugin::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text)),
            false,
            Archive::Bsa,
            DataRoot::Child("Data"),
        ),
        (
            "openmw@1",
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
            "re-engine@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "fromsoftware@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "unity-bepinex@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "unreal@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "larian@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "plain-files@1",
            "files",
            "in_root",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
        (
            "data-only@1",
            "none",
            "none",
            Plugin::None,
            false,
            Archive::None,
            DataRoot::Install,
        ),
    ];
    for (preset, deploy, launch, plugin, config_settings, archive, data) in cases {
        let title = accepted(&fixture(preset));
        match (deploy, title.deploy()) {
            ("files", Deploy::Files) | ("none", Deploy::None) => {}
            ("config", Deploy::Config(spec)) => {
                assert_eq!(spec.file().filename(), "openmw.cfg");
                assert_eq!(spec.format(), crate::ConfigFormat::OpenMw);
            }
            mismatch => panic!("{preset}: {mismatch:?}"),
        }
        match (launch, title.launch()) {
            ("in_root", LaunchCapability::InRoot("bin/daffy.exe"))
            | ("none", LaunchCapability::None) => {}
            ("external", LaunchCapability::ExternalProgram(spec)) => {
                assert_eq!(spec.config_arguments(), ["--replace", "config", "--config"]);
            }
            mismatch => panic!("{preset}: {mismatch:?}"),
        }
        match (config_settings, title.settings()) {
            (false, Settings::None) => {}
            (true, Settings::ConfigFile(spec)) => assert_eq!(spec.filename(), "openmw.cfg"),
            mismatch => panic!("{preset}: {mismatch:?}"),
        }
        assert_eq!(title.plugins(), plugin, "{preset}");
        assert_eq!(title.archives(), archive, "{preset}");
        assert_eq!(title.saves(), SaveCapability::None, "{preset}");
        assert_eq!(title.layout().data, data, "{preset}");
        assert_eq!(
            title.layout().markers,
            &[MarkerGroup::install(&["bin/daffy.exe"])]
        );
    }
}

#[test]
fn schema_rejects_unknown_fields_versions_and_unsafe_spellings() {
    for (field, value, expected) in [
        ("preset", json!("plain-files"), "variant"),
        ("preset", json!("plain-files@2"), "variant"),
        ("preset", json!("not-a-preset@1"), "variant"),
        ("deploy", json!({"kind":"files"}), "deploy"),
        ("source", json!("builtin"), "source"),
        ("steam", Value::Null, "steam"),
        ("steam", json!(0), "steam"),
        ("steam", json!([489830]), "steam"),
        ("steam", json!(4294967296_u64), "steam"),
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
            "launch",
            json!({"kind":"none","program":"bin/daffy.exe"}),
            "field",
        ),
        (
            "launch",
            json!({"kind":"in_root","program":"bin\\daffy.exe"}),
            "program",
        ),
        ("launch", json!({"kind":"external_program"}), "launch"),
        (
            "plugins",
            json!({"kind":"content_list","content_key":"content","groundcover_key":"groundcover"}),
            "plugins",
        ),
        (
            "settings",
            json!({"kind":"ini","names":["a.ini"],"directory":"../Daffy"}),
            "settings",
        ),
        (
            "settings",
            json!({"kind":"in_root","names":["dir/a.ini"]}),
            "settings",
        ),
        (
            "saves",
            json!({"kind":"documents","roots":[{"relative":"My Games/./Saves","extensions":["sav"]}]}),
            "saves",
        ),
        ("archives", json!("pak"), "variant"),
    ] {
        let mut document = fixture("plain-files@1");
        document[field] = value;
        assert_refused("daffy.json", &document, expected);
    }
    let mut document = fixture("plain-files@1");
    document.as_object_mut().unwrap().remove("exe");
    assert_refused("daffy.json", &document, "markers");
    assert_refused("wrong.json", &fixture("plain-files@1"), "filename");
    let mut document = fixture("openmw@1");
    document["settings"] = json!({"kind":"config_file","filename":"other.cfg"});
    assert_refused("daffy.json", &document, "settings");
}

#[test]
fn bundled_ids_are_unique_even_when_case_differs() {
    let lower = fixture("plain-files@1");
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
    let mut document = fixture("unreal@1");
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
    let mut example = fixture("plain-files@1");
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
    let mut document = fixture("re-engine@1");
    document["id"] = json!("daffy_re");
    document["exe"] = json!("ReFixture.exe");
    document["import_layout"] = json!({
        "rule": "root_suffix",
        "suffix": ".lua",
        "directory": "reframework/autorun",
        "lowercase": true,
        "label": "reframework_lua"
    });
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
fn import_layout_resolves_re_from_bundled_json() {
    let title = accepted(&re_import_document());
    assert_eq!(
        routed(&title, &["Start.LuA", "README.txt"]),
        (
            "reframework_lua".to_owned(),
            vec![
                "reframework/autorun/Start.lua".to_owned(),
                "README.txt".to_owned()
            ]
        )
    );
}

#[test]
fn root_suffix_reads_its_values_from_the_document() {
    let mut document = fixture("plain-files@1");
    document["id"] = json!("daffy_rule");
    document["import_layout"] = json!({
        "rule": "root_suffix",
        "suffix": ".cfg",
        "directory": "config",
        "lowercase": false,
        "label": "family_layout"
    });
    let title = accepted(&document);
    let entries = [RelativePath::parse("Settings.CFG").unwrap()];
    let mapped = title.map_import_layout(&entries, None).unwrap();
    let targets: Vec<&str> = mapped
        .files
        .iter()
        .map(|file| file.target.as_str())
        .collect();
    assert_eq!(targets, ["config/Settings.CFG"]);
    assert_eq!(mapped.mapping.as_str(), "family_layout");
}

#[test]
fn omitted_import_layout_stays_generic() {
    for preset in ["re-engine@1", "plain-files@1"] {
        let mut document = re_import_document();
        document["preset"] = json!(preset);
        document.as_object_mut().unwrap().remove("import_layout");
        assert_eq!(
            routed(&accepted(&document), &["start.LUA", "README.txt"]),
            (
                "none".to_owned(),
                vec!["start.LUA".to_owned(), "README.txt".to_owned()]
            ),
            "{preset}"
        );
    }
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
        ("data".to_owned(), vec!["start.lua".to_owned()])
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
fn import_layout_refuses_bad_declarations() {
    for value in [
        Value::Null,
        json!(true),
        json!(false),
        json!(1),
        json!("reframework_lua"),
        json!([]),
        json!({"kind":"reframework_lua"}),
        json!({}),
        json!({
            "rule": "unknown_rule", "suffix": ".lua",
            "directory": "reframework/autorun", "lowercase": true,
            "label": "family_layout"
        }),
        json!({"transform": "unknown_transform"}),
        json!({
            "rule": "root_suffix", "suffix": ".lua",
            "directory": "reframework/autorun", "lowercase": true,
            "label": "family_layout", "transform": "bepinex_plugins"
        }),
        json!({
            "rule": "root_suffix", "suffix": ".lua",
            "directory": "reframework/autorun", "lowercase": true,
            "label": "family_layout", "extra": true
        }),
        json!({"rule": "root_suffix", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": true}),
        json!({"rule": "root_suffix", "suffix": "", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": "lua", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".luä", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua.", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": "..", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".a/b", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua ", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua\u{7}", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua\\x", "directory": "reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "/reframework/autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "../reframework", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/../autorun", "lowercase": true, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": "true", "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": 1, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": null, "label": "family_layout"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": true, "label": "unknown_label"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": true, "label": 1}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": true, "label": null}),
        json!({"rule": "root_suffix", "suffix": ".cfg", "directory": "config", "lowercase": true, "label": "reframework_lua"}),
        json!({"rule": "root_suffix", "suffix": ".lua", "directory": "reframework/autorun", "lowercase": false, "label": "reframework_lua"}),
    ] {
        let mut document = re_import_document();
        document["import_layout"] = value;
        assert_refused("daffy_re.json", &document, "import_layout");
    }

    let mut document = re_import_document();
    document["data"] = json!("Assets");
    assert_refused("daffy_re.json", &document, "import_layout");
}

#[test]
fn import_layout_refuses_duplicate_json_keys() {
    let json = r#"{
        "name": "Daffy",
        "id": "daffy_re",
        "preset": "re-engine@1",
        "folder": "Daffy",
        "exe": "ReFixture.exe",
        "import_layout": {
            "rule": "root_suffix",
            "suffix": ".lua",
            "suffix": ".lua",
            "directory": "reframework/autorun",
            "lowercase": true,
            "label": "reframework_lua"
        }
    }"#;
    assert_raw_refused("daffy_re.json", json, "import_layout");

    let json = r#"{
        "name": "Daffy",
        "id": "daffy_re",
        "preset": "re-engine@1",
        "folder": "Daffy",
        "exe": "ReFixture.exe",
        "import_layout": {
            "rule": "root_suffix",
            "suffix": ".lua",
            "directory": "reframework/autorun",
            "lowercase": true,
            "label": "reframework_lua"
        },
        "import_layout": {
            "rule": "root_suffix",
            "suffix": ".lua",
            "directory": "reframework/autorun",
            "lowercase": true,
            "label": "reframework_lua"
        }
    }"#;
    assert_raw_refused("daffy_re.json", json, "import_layout");
}

#[test]
fn import_layout_refuses_array_and_mixed_null_raw_forms() {
    let json = r#"{
        "name": "Daffy",
        "id": "daffy_re",
        "preset": "re-engine@1",
        "folder": "Daffy",
        "exe": "ReFixture.exe",
        "import_layout": [
            "root_suffix", null, ".lua", "reframework/autorun", true, "reframework_lua"
        ]
    }"#;
    assert_raw_refused("daffy_re.json", json, "import_layout");

    let json = r#"{
        "name": "Daffy",
        "id": "daffy_re",
        "preset": "re-engine@1",
        "folder": "Daffy",
        "exe": "ReFixture.exe",
        "import_layout": {
            "rule": "root_suffix",
            "suffix": ".lua",
            "directory": "reframework/autorun",
            "lowercase": true,
            "label": "reframework_lua",
            "transform": null
        }
    }"#;
    assert_raw_refused("daffy_re.json", json, "import_layout");
}

#[test]
fn named_transform_resolves_from_bundled_json() {
    let mut document = fixture("unity-bepinex@1");
    document["id"] = json!("daffy_unity");
    document["exe"] = json!("UnityFixture.exe");
    document["import_layout"] = json!({"transform": "bepinex_plugins"});
    let title = accepted(&document);
    assert_eq!(
        routed(&title, &["Plugins/Fixture/Example.dll"]),
        (
            "family_layout".to_owned(),
            vec!["BepInEx/plugins/Fixture/Example.dll".to_owned()]
        )
    );
}

#[test]
fn bundled_unity_rows_carry_the_registered_transform() {
    let mut rows = 0;
    for (filename, json) in CATALOGUE_SOURCES {
        let document: Value = serde_json::from_str(json).unwrap();
        let id = document["id"].as_str().unwrap();
        if !matches!(id, "riskofrain2" | "Lethal_Company") {
            continue;
        }
        rows += 1;
        assert_eq!(document["preset"], json!("unity-bepinex@1"), "{filename}");
        assert_eq!(
            document["import_layout"],
            json!({ "transform": "bepinex_plugins" }),
            "{filename}"
        );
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
                    "README.md".to_owned()
                ]
            ),
            "{id}"
        );
    }
    assert_eq!(rows, 2);

    for id in ["peak", "dungeonsiege1"] {
        let title = crate::titles::title(id).unwrap();
        assert_eq!(
            routed(title, &["plugins/Fixture/Example.dll"]),
            (
                "none".to_owned(),
                vec!["plugins/Fixture/Example.dll".to_owned()]
            ),
            "{id}"
        );
    }
}

#[test]
fn bundled_unity_definition_pins_stay_stable() {
    for (key, expected) in [
        (
            "riskofrain2",
            "2da48d7263f24e889583742ac0c912032f2c2be177795f7de966c059ba7447ce",
        ),
        (
            "Lethal_Company",
            "9113af6dffcc5f47953ab6d8faa6399d0d01146106517a91950cddfd4c0a676e",
        ),
    ] {
        let digest = crate::bundled_definition_digest(key)
            .unwrap_or_else(|| panic!("{key}: no bundled definition"));
        assert_eq!(hex(digest), expected, "{key}");
    }
}

#[test]
fn every_bundled_re_engine_row_carries_a_data_rule() {
    let mut rows = 0;
    for (filename, json) in CATALOGUE_SOURCES {
        let document: Value = serde_json::from_str(json).unwrap();
        if document["preset"] != json!("re-engine@1") {
            continue;
        }
        rows += 1;
        let layout = &document["import_layout"];
        assert_eq!(layout["rule"], json!("root_suffix"), "{filename}");
        assert_eq!(layout["suffix"], json!(".lua"), "{filename}");
        assert_eq!(
            layout["directory"],
            json!("reframework/autorun"),
            "{filename}"
        );
        assert_eq!(layout["lowercase"], json!(true), "{filename}");
        assert_eq!(layout["label"], json!("reframework_lua"), "{filename}");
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
    assert_eq!(rows, 12);
}

#[test]
fn import_layout_is_bundled_only() {
    let app_data = tempfile::tempdir().unwrap();
    let dir = app_data.path().join("games");
    fs::create_dir(&dir).unwrap();
    let mut user = re_import_document();
    user["id"] = json!("daffy_user");
    fs::write(dir.join("daffy_user.json"), user.to_string()).unwrap();
    let catalogue = load_user_catalogue(app_data.path());
    assert!(catalogue.titles().is_empty());
    assert!(
        matches!(catalogue.issues(), [issue]
            if issue.contains("daffy_user.json")
                && issue.contains("import_layout")
                && issue.contains("bundled")),
        "{:?}",
        catalogue.issues()
    );

    user.as_object_mut().unwrap().remove("import_layout");
    fs::write(dir.join("daffy_user.json"), user.to_string()).unwrap();
    let catalogue = load_user_catalogue(app_data.path());
    assert_eq!(catalogue.titles().len(), 1);
    assert_eq!(catalogue.titles()[0].key(), "daffy_user");
    assert!(catalogue.issues().is_empty(), "{:?}", catalogue.issues());
}
