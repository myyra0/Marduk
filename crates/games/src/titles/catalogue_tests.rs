use std::fs;

use marduk_core::root_identity::{DataRoot, MarkerGroup};
use serde_json::{Value, json};

use super::{
    CATALOGUE_SOURCES, TitleSource, load_catalogue, load_user_catalogue, registered_titles,
};
use crate::features::bethesda::{OrderSource, PluginText};
use crate::title::{
    ArchiveCapability as Archive, BethesdaPlugin, DeployCapability as Deploy, LaunchCapability,
    PluginCapability as Plugin, SaveCapability, SettingsCapability as Settings,
};

fn fixture(preset: &str) -> Value {
    json!({
        "name": "Daffy", "id": "daffy", "preset": preset, "folder": "Daffy",
        "exe": "bin/daffy.exe"
    })
}

fn accepted(document: &Value) -> crate::Title {
    load_catalogue(&[("daffy.json", &document.to_string())]).unwrap()[0]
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
    let result = load_catalogue(&[(filename, &document.to_string())]);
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
