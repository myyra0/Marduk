mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use serde_json::json;
use std::fs;
use support::{Fixture, expect_ok};
use zip_fixture::{ClassicZip, Record};

#[test]
fn archive_view_reports_winning_owner_without_reading_members() {
    let mut fixture = Fixture::new();
    fs::write(fixture.game.join("Data/Base.bsa"), b"unparsed").unwrap();
    fs::write(fixture.game.join("Data/Shared.bsa"), b"unparsed").unwrap();
    fs::write(fixture.game.join("Data/Also.zip"), b"unparsed").unwrap();
    let setup = expect_ok(fixture.send("setup", json!({ "gameDir": fixture.game })));
    let installation = &setup["installation"]["id"];
    let created = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Archive winners" }),
    ));
    let profile = &created["profile"]["id"];
    expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let status = expect_ok(fixture.send("status", json!({})));
    if status["availability"]["import"]["available"] == true {
        let archive = fixture.temp.path().join("mod.zip");
        fs::write(
            &archive,
            ClassicZip::new(&[Record::file(
                b"Shared.bsa",
                b"still not a parseable game archive",
            )])
            .bytes,
        )
        .unwrap();
        let review = expect_ok(fixture.send(
            "import_preview",
            json!({
                "archive": archive, "profileId": profile, "at": status["profile"]["revision"],
                "target": { "kind": "append", "name": "Weather" },
            }),
        ));
        expect_ok(fixture.send("import_apply", json!({ "importId": review["id"] })));
    }
    let view = expect_ok(fixture.send(
        "archive_view",
        json!({
            "installationId": installation, "profileId": profile,
        }),
    ));
    let rows = view["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["name"], "Base.bsa");
    assert_eq!(rows[0]["owner"], "Base game");
    assert_eq!(rows[0]["state"], "unknown");
    assert_eq!(rows[1]["name"], "Shared.bsa");
    assert_eq!(
        rows[1]["owner"],
        if status["availability"]["import"]["available"] == true {
            "Weather"
        } else {
            "Base game"
        }
    );
}

#[test]
fn plugin_activation_changes_the_archive_state() {
    let mut fixture = Fixture::new();
    let setup = expect_ok(fixture.send("setup", json!({ "gameDir": fixture.game })));
    let installation = &setup["installation"]["id"];
    let profile = &setup["profile"]["id"];
    let view = expect_ok(fixture.send("profile_view", json!({ "profileId": profile })));
    let edited = expect_ok(fixture.send(
        "edit_modlist",
        json!({
            "profileId": profile, "at": view["modlistAt"],
            "edit": { "kind": "create_empty", "name": "Weather" },
        }),
    ));
    let mod_dir = fixture
        .app
        .join("mods")
        .join(edited["rows"][0]["modId"].as_str().unwrap());
    let mut plugin = [0; 24];
    plugin[..4].copy_from_slice(b"TES4");
    fs::write(mod_dir.join("Weather.esp"), plugin).unwrap();
    fs::write(mod_dir.join("Weather - Textures.bsa"), b"").unwrap();
    let loadorder = fixture
        .app
        .join("profiles")
        .join(profile.as_str().unwrap())
        .join("loadorder.txt");
    for (line, state) in [("*Weather.esp\n", "active"), ("Weather.esp\n", "inactive")] {
        fs::write(&loadorder, line).unwrap();
        let archive = expect_ok(fixture.send(
            "archive_view",
            json!({
                "installationId": installation, "profileId": profile,
            }),
        ));
        assert_eq!(
            archive["rows"],
            json!([{
                "name": "Weather - Textures.bsa", "owner": "Weather",
                "state": state, "reason": "Weather.esp",
            }])
        );
    }
}

#[test]
fn archive_view_uses_projected_fallbacks_for_each_profile() {
    let mut fixture = Fixture::new();
    let root = fixture.temp.path().join("Morrowind");
    let data = root.join("Data Files");
    fs::create_dir_all(&data).unwrap();
    fs::write(root.join("Morrowind.exe"), b"").unwrap();
    fs::write(data.join("Morrowind.bsa"), b"").unwrap();
    fs::write(data.join("LiveOnly.bsa"), b"").unwrap();
    let setup = expect_ok(fixture.send(
        "setup",
        json!({ "gameKey": "morrowind_openmw", "gameDir": root }),
    ));
    let installation = &setup["installation"]["id"];
    let profile = &setup["profile"]["id"];
    let config_dir = fixture.temp.path().join("config");
    fs::create_dir(&config_dir).unwrap();
    let config = config_dir.join("openmw.cfg");
    let live = b"fallback-archive=LiveOnly.bsa\n";
    fs::write(&config, live).unwrap();
    let bind = fixture
        .workspace
        .config_bind_preview(marduk_workspace::ConfigBindRequest {
            installation_id: installation.as_str().unwrap().parse().unwrap(),
            destination: config.clone(),
        })
        .unwrap();
    fixture.workspace.config_bind_apply(bind).unwrap();
    let before = expect_ok(fixture.send("profile_view", json!({ "profileId": profile })));
    let edited = expect_ok(fixture.send(
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": before["modlistAt"],
            "edit": { "kind": "create_empty", "name": "Extra archives" },
        }),
    ));
    let mod_dir = fixture
        .app
        .join("mods")
        .join(edited["rows"][0]["modId"].as_str().unwrap());
    fs::write(mod_dir.join("Extra.bsa"), b"").unwrap();
    let read = |fixture: &mut Fixture, profile: &serde_json::Value| {
        expect_ok(fixture.send(
            "archive_view",
            json!({
                "installationId": installation, "profileId": profile,
            }),
        ))
    };
    let first = read(&mut fixture, profile);
    let status = |view: &serde_json::Value| {
        view["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["name"].clone(), row["state"].clone()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        status(&first),
        [
            (json!("Extra.bsa"), json!("active")),
            (json!("LiveOnly.bsa"), json!("inactive")),
            (json!("Morrowind.bsa"), json!("active")),
        ]
    );

    let second = expect_ok(fixture.send(
        "create_profile",
        json!({
            "installationId": installation, "name": "Base only",
        }),
    ));
    let second = &second["profile"]["id"];
    expect_ok(fixture.send(
        "select_profile",
        json!({
            "installationId": installation, "profileId": second,
        }),
    ));
    assert_eq!(
        status(&read(&mut fixture, second)),
        [
            (json!("LiveOnly.bsa"), json!("inactive")),
            (json!("Morrowind.bsa"), json!("active")),
        ]
    );
    assert_eq!(fs::read(config).unwrap(), live);
}

#[test]
fn light_flag_review_is_invalid_after_switching_away_and_back() {
    let mut fixture = Fixture::new();
    let setup = expect_ok(fixture.send("setup", json!({ "gameDir": fixture.game })));
    let installation = &setup["installation"]["id"];
    let created = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Test edits" }),
    ));
    let profile = &created["profile"]["id"];
    let other_profile = expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Other" }),
    ))["profile"]["id"]
        .clone();
    let select = |fixture: &mut Fixture, profile: &serde_json::Value| {
        expect_ok(fixture.send(
            "select_profile",
            json!({
                "installationId": installation, "profileId": profile,
            }),
        ));
    };
    select(&mut fixture, profile);
    let status = expect_ok(fixture.send("status", json!({})));
    if status["availability"]["import"]["available"] != true {
        return;
    }
    let mut plugin = b"TES4".to_vec();
    plugin.extend_from_slice(&17u32.to_le_bytes());
    plugin.extend_from_slice(&0x200u32.to_le_bytes());
    plugin.extend_from_slice(&[0; 12]);
    plugin.extend_from_slice(b"MAST\x0b\x00Skyrim.esm\0");
    let archive = fixture.temp.path().join("light.zip");
    fs::write(
        &archive,
        ClassicZip::new(&[Record::file(b"Light.esp", &plugin)]).bytes,
    )
    .unwrap();
    let import = expect_ok(fixture.send(
        "import_preview",
        json!({
            "archive": archive, "profileId": profile, "at": status["profile"]["revision"],
            "target": { "kind": "append", "name": "Light" },
        }),
    ));
    let published = expect_ok(fixture.send("import_apply", json!({ "importId": import["id"] })));
    let file = fixture
        .app
        .join("mods")
        .join(published["members"][0]["modId"].as_str().unwrap())
        .join("Light.esp");
    let index = expect_ok(fixture.send(
        "file_index",
        json!({
            "installationId": installation, "profileId": profile,
        }),
    ));
    let review = expect_ok(fixture.send(
        "light_flags_preview",
        json!({
            "scope": index["scope"], "names": ["Light.esp", "Foreign.esp"], "enabled": false,
        }),
    ));
    assert_eq!(review["items"][0]["disposition"]["kind"], "would_edit");
    assert_eq!(review["items"][1]["disposition"]["reason"], "content_owner");
    assert_eq!(fs::read(&file).unwrap(), plugin);
    select(&mut fixture, &other_profile);
    select(&mut fixture, profile);
    let refusal = support::expect_error(fixture.send(
        "light_flags_apply",
        json!({
            "installationId": installation, "planId": review["planId"],
        }),
    ));
    support::expect_code(&refusal, "StalePlan");
    assert_eq!(fs::read(file).unwrap(), plugin);
}
