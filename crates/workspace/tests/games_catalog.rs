mod support;

use marduk_workspace::GameCapabilities;
use serde_json::{Value, json};
use support::{Fixture, expect_code, expect_ok};

#[test]
fn games_returns_the_builtin_capability_catalog_without_an_installation() {
    let mut fixture = Fixture::new();
    let result = expect_ok(fixture.send("games", json!({})));
    assert_eq!(
        result
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["key"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "skyrim_se",
            "morrowind_openmw",
            "morrowind",
            "oblivion",
            "nehrim",
            "skyrim",
            "enderal",
            "enderalse",
            "skyrimvr",
            "fallout3",
            "fallout3goty",
            "falloutnv",
            "falloutnc",
            "ttw",
            "fallout4",
            "fallout4vr",
            "fallout76",
            "starfield",
        ]
    );
    let typed: Vec<GameCapabilities> = serde_json::from_value(result.clone()).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), result);
}

#[test]
fn games_response_matches_the_onboarding_fixture() {
    let mut fixture = Fixture::new();
    let response = fixture.send("games", json!({}));
    let golden: Value = serde_json::from_str(include_str!(
        "../../../app/src/transport/fixtures/games.json"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(response).unwrap(), golden);
}

#[test]
fn games_rejects_arguments_instead_of_selecting_or_filtering() {
    let mut fixture = Fixture::new();
    let error = support::expect_error(fixture.send("games", json!({"gameKey": "skyrim_se"})));
    expect_code(&error, "InvalidRequest");
}
