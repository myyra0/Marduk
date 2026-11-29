mod support;

use marduk_workspace::GameCapabilities;
use serde_json::json;
use support::{Fixture, expect_code, expect_ok};

#[test]
fn games_returns_the_builtin_capability_catalog_without_an_installation() {
    let mut fixture = Fixture::new();
    let result = expect_ok(fixture.send("games", json!({})));
    assert_eq!(
        result,
        json!([
            {
                "key": "skyrim_se",
                "displayName": "Skyrim Special Edition",
                "deploy": "files",
                "launch": "in_root",
                "plugin": "plugins_txt",
                "settings": "ini",
                "save": "documents",
                "archive": "bsa",
                "availability": "not_evaluated"
            },
            {
                "key": "morrowind_openmw",
                "displayName": "Morrowind (OpenMW)",
                "deploy": "config",
                "launch": "external_program",
                "plugin": "content_list",
                "settings": "config_file",
                "save": "none",
                "archive": "bsa",
                "availability": "not_evaluated"
            }
        ])
    );
    let typed: Vec<GameCapabilities> = serde_json::from_value(result.clone()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), result);
}

#[test]
fn games_rejects_arguments_instead_of_selecting_or_filtering() {
    let mut fixture = Fixture::new();
    let error = support::expect_error(fixture.send("games", json!({"gameKey": "skyrim_se"})));
    expect_code(&error, "InvalidRequest");
}
