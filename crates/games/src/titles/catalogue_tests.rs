use serde_json::{Value, json};

use super::{CATALOGUE_SOURCES, load_catalogue, registered_titles};
use crate::{
    DEFAULT_GAME_KEY, DeployCapability, SaveCapability, Title,
    saves::BUNDLED_SAVE_PATH_DATA,
    titles::{MORROWIND_OPENMW_KEY, title},
};

fn skyrim() -> Value {
    serde_json::from_str(CATALOGUE_SOURCES[0].1).unwrap()
}

fn assert_same_descriptor(actual: &Title, expected: &Title) {
    let key = expected.key();
    macro_rules! field {
        ($($accessor:ident),+ $(,)?) => {$(
            assert_eq!(actual.$accessor(), expected.$accessor(), "{key}: {}", stringify!($accessor));
        )+};
    }
    field!(
        key,
        display_name,
        stores,
        layout,
        installation_target,
        deploy,
        launch,
        plugins,
        settings,
        settings_directory,
        saves,
        archives,
        tools,
        installers,
    );
}

#[test]
fn catalogue_document_decodes_a_complete_title() {
    let mut document = skyrim();
    document["titles"][0]["key"] = json!("catalogue_fixture");
    document["titles"][0]["display_name"] = json!("Catalogue \"Fixture\"");
    let result = load_catalogue(&[("fixture.json", &document.to_string())]);
    assert!(
        result.is_ok(),
        "valid catalogue document refused: {result:?}"
    );
    let loaded = result.unwrap();
    assert_eq!(loaded.len(), 1);
    let expected = Title {
        key: "catalogue_fixture",
        display_name: "Catalogue \"Fixture\"",
        ..*title(DEFAULT_GAME_KEY).unwrap()
    };
    assert_same_descriptor(&loaded[0], &expected);
}

#[test]
fn catalogue_rejects_unknown_schema_and_fields() {
    let mut wrong_schema = skyrim();
    wrong_schema["schema"] = json!(2);
    let mut extra_document_field = skyrim();
    extra_document_field["unexpected"] = json!(true);
    let mut extra_title_field = skyrim();
    extra_title_field["titles"][0]["unexpected"] = json!(true);
    let mut extra_capability_field = skyrim();
    extra_capability_field["titles"][0]["deploy"]["unexpected"] = json!(true);
    let mut unknown_kind = skyrim();
    unknown_kind["titles"][0]["deploy"]["kind"] = json!("unknown");
    let mut missing_field = skyrim();
    missing_field["titles"][0]
        .as_object_mut()
        .unwrap()
        .remove("tools");
    for (document, expected) in [
        (wrong_schema, "schema"),
        (extra_document_field, "unexpected"),
        (extra_title_field, "unexpected"),
        (extra_capability_field, "unexpected"),
        (unknown_kind, "unknown"),
        (missing_field, "tools"),
    ] {
        assert_refused(&document, expected);
    }
}

#[test]
fn catalogue_rejects_invalid_title_fields_and_capability_combinations() {
    for (field, value, expected) in [
        ("key", json!("../skyrim"), "key"),
        ("display_name", json!(" \t"), "display_name"),
        ("stores", json!([]), "stores"),
        ("stores", json!([{"kind": "steam", "id": 0}]), "stores"),
        ("stores", json!([{"kind": "manual", "id": 3}]), "id"),
        (
            "stores",
            json!([{"kind": "manual"}, {"kind": "manual"}]),
            "stores",
        ),
        (
            "layout",
            json!({"data": {"kind": "child", "name": "../Data"},
                   "markers": [{"root": "install", "any_of": ["SkyrimSE.exe"]}]}),
            "layout",
        ),
        (
            "layout",
            json!({"data": {"kind": "child", "name": "Data"},
                   "markers": [{"root": "install", "any_of": []}]}),
            "layout",
        ),
        (
            "launch",
            json!({"kind": "external_program", "config_arguments": ["--replace", "config", "--config"]}),
            "launch",
        ),
        (
            "settings",
            json!({"kind": "config_file", "filename": "openmw.cfg"}),
            "settings",
        ),
        (
            "plugins",
            json!({"kind": "content_list", "content_key": "content", "groundcover_key": "groundcover"}),
            "plugins",
        ),
        ("settings_directory", json!(""), "settings_directory"),
        (
            "saves",
            json!({"kind": "documents", "roots": [{"relative": "../Saves", "extensions": ["ess"]}]}),
            "saves",
        ),
    ] {
        let mut document = skyrim();
        document["titles"][0][field] = value;
        assert_refused(&document, expected);
    }

    let mut openmw: Value = serde_json::from_str(CATALOGUE_SOURCES[1].1).unwrap();
    openmw["titles"][0]["settings"]["filename"] = json!("other.cfg");
    assert_refused(&openmw, "settings");
}

#[test]
fn catalogue_requires_reviewed_documents_roots() {
    let mut unreviewed_key = skyrim();
    unreviewed_key["titles"][0]["key"] = json!("unreviewed_documents");
    assert_refused(&unreviewed_key, "reviewed");

    let mut swapped_roots = skyrim();
    let roots = swapped_roots["titles"][0]["saves"]["roots"]
        .as_array_mut()
        .unwrap();
    roots.reverse();
    assert_refused(&swapped_roots, "reviewed");
}

fn assert_refused(document: &Value, expected: &str) {
    let result = load_catalogue(&[("broken.json", &document.to_string())]);
    assert!(
        matches!(&result, Err(error) if error.contains("broken.json") && error.contains(expected)),
        "expected catalogue diagnostic naming broken.json and {expected:?}, got {result:?}"
    );
}

#[test]
fn catalogue_rejects_duplicate_keys_across_files() {
    let skyrim = skyrim().to_string();
    let result = load_catalogue(&[("first.json", &skyrim), ("second.json", &skyrim)]);
    assert!(
        matches!(&result, Err(error) if error.contains("second.json")
            && error.contains("duplicate") && error.contains("skyrim_se")),
        "expected duplicate title diagnostic, got {result:?}"
    );
}

#[test]
fn re_engine_document_validates_against_schema_one() {
    let result = load_catalogue(&[(
        "03-re-engine.json",
        include_str!("../../catalogue/03-re-engine.json"),
    )]);
    assert!(result.is_ok(), "P22 JSON must validate: {result:?}");
}

#[test]
fn fromsoftware_document_admits_nested_install_paths() {
    let result = load_catalogue(&[(
        "04-fromsoftware.json",
        include_str!("../../catalogue/04-fromsoftware.json"),
    )]);
    assert!(result.is_ok(), "P23 JSON must validate: {result:?}");
}

#[test]
fn unity_document_validates_against_schema_one() {
    let loaded = load_catalogue(&[(
        "05-unity.json",
        include_str!("../../catalogue/05-unity.json"),
    )])
    .expect("P24 JSON must validate");
    assert_eq!(loaded.len(), 16);
}

#[test]
fn relative_markers_and_in_root_programs_reject_unsafe_components() {
    for path in [
        "/Game/game.exe",
        "C:/Game/game.exe",
        "Game//game.exe",
        "Game/./game.exe",
        "Game/../game.exe",
        "Game\\game.exe",
    ] {
        let mut marker = skyrim();
        marker["titles"][0]["layout"]["markers"][0]["any_of"] = json!([path]);
        assert_refused(&marker, "marker");

        let mut program = skyrim();
        program["titles"][0]["launch"]["program"] = json!(path);
        assert_refused(&program, "program");
    }
}

#[test]
fn bundled_json_matches_the_registry_and_reviewed_saves() {
    let result = load_catalogue(CATALOGUE_SOURCES);
    assert!(result.is_ok(), "bundled JSON must validate: {result:?}");
    let loaded = result.unwrap();
    let registered = registered_titles();
    assert_eq!(loaded.len(), registered.len());
    for (from_json, registered) in loaded.iter().zip(registered) {
        let key = from_json.key();
        assert_same_descriptor(from_json, registered);
        assert_eq!(
            matches!(from_json.deploy(), DeployCapability::Config(_)),
            key == MORROWIND_OPENMW_KEY,
            "{key}: engine family"
        );
        let reviewed = BUNDLED_SAVE_PATH_DATA
            .iter()
            .filter(|record| record.game_key == key)
            .map(|record| *record.root)
            .collect::<Vec<_>>();
        match from_json.saves() {
            SaveCapability::Documents(roots) => assert_eq!(roots, reviewed, "{key}"),
            SaveCapability::GameRelative(_) | SaveCapability::None => {
                assert!(reviewed.is_empty(), "{key}")
            }
        }
    }
}
