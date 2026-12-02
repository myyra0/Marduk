use std::fs;
use std::path::{Path, PathBuf};

use marduk_games::saves::SaveRoot;
use marduk_games::titles::registered_titles;
use marduk_games::{
    ArchiveCapability, BethesdaPlugin, InstallerKind, PluginCapability, SaveCapability,
    SettingsCapability, ToolKind,
    features::bethesda::{OrderSource, PluginText},
};
use marduk_workspace::{Code, WireError, optional_actions};
use serde_json::json;

const TEXT_LANE: PluginCapability =
    PluginCapability::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text));

mod support;
#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

fn code<T>(result: Result<T, WireError>) -> Result<T, Code> {
    result.map_err(|error| error.code)
}

#[test]
fn plugin_and_ini_sockets_do_not_require_each_other_or_file_deploy() {
    let config_title = registered_titles()
        .iter()
        .find(|title| matches!(title.plugins(), PluginCapability::ContentList(_)))
        .unwrap();
    let ini = SettingsCapability::Ini(&["Fixture.ini"]);
    let plugins = [
        (TEXT_LANE, Ok("plugins.txt")),
        (PluginCapability::None, Err(Code::UnsupportedTarget)),
        (config_title.plugins(), Err(Code::UnsupportedTarget)),
    ];
    let settings = [
        (ini, Some(&["Fixture.ini"][..])),
        (SettingsCapability::None, None),
        (config_title.settings(), None),
    ];
    for (plugin, expected_plugin) in plugins {
        for (setting, expected_ini) in settings {
            assert_eq!(code(optional_actions::plugins(plugin)), expected_plugin);
            assert_eq!(marduk_games::features::ini::files(setting), expected_ini);
        }
    }
}

#[test]
fn saves_require_a_supported_save_root_kind() {
    const ROOTS: &[SaveRoot] = &[SaveRoot {
        relative: "Fixture/Saves",
        extensions: &["fixture"],
    }];
    for (capability, expected) in [
        (SaveCapability::Documents(ROOTS), Ok(())),
        (SaveCapability::None, Err(Code::UnsupportedTarget)),
        (
            SaveCapability::GameRelative(ROOTS),
            Err(Code::UnsupportedTarget),
        ),
    ] {
        assert_eq!(code(optional_actions::saves(capability)), expected);
    }
}

#[test]
fn packed_reads_require_an_archive_capability() {
    for (capability, expected) in [
        (ArchiveCapability::Bsa, Ok(())),
        (ArchiveCapability::BsaBa2, Ok(())),
        (ArchiveCapability::Ba2Only, Ok(())),
        (ArchiveCapability::None, Err(Code::UnsupportedTarget)),
    ] {
        assert_eq!(code(optional_actions::archives(capability)), expected);
    }
}

#[test]
fn blocked_p20_routes_refuse_and_family_routes_are_declared() {
    let expected: &[(&str, &[&str], bool, bool, bool, bool, bool)] = &[
        // key, markers, launch, deploy, plugins, saves, archives
        (
            "morrowind",
            &["Morrowind.exe", "Data Files/Morrowind.esm"],
            false,
            true,
            false,
            false,
            false,
        ),
        (
            "nehrim",
            &["Oblivion.exe", "NehrimLauncher.exe", "Data/Nehrim.esm"],
            false,
            true,
            true,
            true,
            false,
        ),
        (
            "skyrimvr",
            &["SkyrimVR.exe", "Data/SkyrimVR.esm"],
            true,
            true,
            true,
            true,
            true,
        ),
        (
            "enderal",
            &[
                "Enderal Launcher.exe",
                "skse_loader.exe",
                "Data/Enderal - Forgotten Stories.esm",
            ],
            true,
            true,
            true,
            true,
            true,
        ),
        (
            "enderalse",
            &[
                "Enderal Launcher.exe",
                "skse64_loader.exe",
                "Data/Enderal - Forgotten Stories.esm",
            ],
            true,
            true,
            true,
            true,
            true,
        ),
        (
            "fallout76",
            &["Fallout76.exe", "Data/SeventySix.esm"],
            true,
            true,
            false,
            false,
            true,
        ),
        (
            "starfield",
            &["Starfield.exe", "Data/Starfield.esm"],
            true,
            true,
            true,
            true,
            true,
        ),
        (
            "falloutnc",
            &[
                "FalloutNV.exe",
                "Data/FalloutNV.esm",
                "Data/NewCalifornia.esm",
            ],
            false,
            true,
            true,
            true,
            true,
        ),
        (
            "ttw",
            &[
                "FalloutNV.exe",
                "Data/FalloutNV.esm",
                "Data/TaleOfTwoWastelands.esm",
                "Data/Fallout3.esm",
            ],
            false,
            true,
            true,
            true,
            true,
        ),
    ];
    let mut mismatches = Vec::new();
    for &(key, markers, launch, deploy, plugins, saves, archives) in expected {
        let title = marduk_games::titles::title(key).unwrap();
        for (name, actual, want) in [
            (
                "plugins",
                code(optional_actions::plugins(title.plugins())).is_ok(),
                plugins,
            ),
            (
                "saves",
                code(optional_actions::saves(title.saves())).is_ok(),
                saves,
            ),
            (
                "archives",
                code(optional_actions::archives(title.archives())).is_ok(),
                archives,
            ),
        ] {
            if actual != want {
                mismatches.push(format!("{key} {name}: {actual}, expected {want}"));
            }
        }

        let mut fixture = support::Fixture::new();
        let root = fixture.temp.path().join(key);
        fs::create_dir_all(root.join("Data")).unwrap();
        fs::create_dir_all(root.join("Data Files")).unwrap();
        for marker in markers {
            fs::write(root.join(marker), []).unwrap();
        }
        let setup = fixture.send("setup", json!({ "gameKey": key, "gameDir": root }));
        if let Some(error) = wire_code(setup.clone()) {
            mismatches.push(format!("{key}: registration returned {error:?}"));
            continue;
        }
        let (installation, profile, revision) = selected_profile(&mut fixture, setup);
        let actual_launch = wire_code(fixture.send(
            "launch_preview",
            json!({
                "installationId": installation, "atRevision": revision, "executable": { "kind": "game" },
            }),
        ));
        if launch {
            // A declared lane may still lack its environment; a lane that
            // declares nothing must refuse before inputs, not after.
            if actual_launch == Some(Code::MissingPrerequisite) {
                mismatches.push(format!("{key} launch: declared lane refused as absent"));
            }
        } else if actual_launch != Some(Code::MissingPrerequisite) {
            mismatches.push(format!(
                "{key} launch: {actual_launch:?}, expected MissingPrerequisite"
            ));
        }

        // ADR 0013: only Linux offers a physical mode. Where none exists, every
        // row must refuse the mode instead of planning.
        let physical = marduk_workspace::physical_mode();
        let physical_available = physical.is_ok();
        let mode = physical.unwrap_or("linux_hardlink");
        let actual_deploy = wire_code(fixture.send(
            "deploy_preview",
            json!({
                "atRevision": revision, "mode": mode, "settings": "assets_only",
            }),
        ));
        if !physical_available {
            if actual_deploy != Some(Code::UnsupportedTarget) {
                mismatches.push(format!(
                    "{key} deploy: {actual_deploy:?}, expected UnsupportedTarget"
                ));
            }
        } else if deploy {
            if actual_deploy == Some(Code::UnsupportedTarget) {
                mismatches.push(format!("{key} deploy: declared route was refused"));
            }
        } else if actual_deploy != Some(Code::UnsupportedTarget) {
            mismatches.push(format!(
                "{key} deploy: {actual_deploy:?}, expected UnsupportedTarget"
            ));
        }

        if !plugins {
            let actual = wire_code(fixture.send(
                "plugin_view",
                json!({ "installationId": installation, "profileId": profile }),
            ));
            if actual != Some(Code::UnsupportedTarget) {
                mismatches.push(format!("{key} plugin_view: {actual:?}"));
            }
        }
        if !saves {
            let actual = wire_code(fixture.send(
                "save_locations",
                json!({ "installationId": installation, "profileId": profile, "store": "steam" }),
            ));
            if actual != Some(Code::UnsupportedTarget) {
                mismatches.push(format!("{key} save_locations: {actual:?}"));
            }
        }
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

#[test]
fn a_non_live_plugin_lane_refuses_before_the_profile_write() {
    let mut fixture = support::Fixture::new();
    let root = fixture.temp.path().join("morrowind");
    fs::create_dir_all(root.join("Data Files")).unwrap();
    fs::write(root.join("Morrowind.exe"), []).unwrap();
    fs::write(root.join("Data Files/Morrowind.esm"), []).unwrap();
    let setup = fixture.send("setup", json!({ "gameKey": "morrowind", "gameDir": root }));
    let (installation, profile, _) = selected_profile(&mut fixture, setup);
    let loadorder = fixture
        .app
        .join("profiles")
        .join(&profile)
        .join("loadorder.txt");
    let before = fs::read(&loadorder).unwrap();
    let response = fixture.send(
        "plugin_edit",
        json!({
            "installationId": installation,
            "profileId": profile,
            "at": support::sha256_hex(&before),
            "entries": [],
        }),
    );
    assert_eq!(wire_code(response), Some(Code::UnsupportedTarget));
    assert_eq!(
        fs::read(&loadorder).unwrap(),
        before,
        "the refused edit must not rewrite the profile loadorder"
    );
}

#[test]
fn a_non_se_text_lane_does_not_open_the_se_flag_edit() {
    let mut fixture = support::Fixture::new();
    let root = fixture.temp.path().join("oblivion");
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("Oblivion.exe"), []).unwrap();
    fs::write(root.join("Data/Oblivion.esm"), []).unwrap();
    let setup = fixture.send("setup", json!({ "gameKey": "oblivion", "gameDir": root }));
    let (installation, profile, _) = selected_profile(&mut fixture, setup);
    let index = support::expect_ok(fixture.send(
        "file_index",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let error = fixture
        .workspace
        .content_edit_preview(marduk_workspace::ContentEditPreviewRequest {
            scope: serde_json::from_value(index["scope"].clone()).unwrap(),
            edits: vec![],
        })
        .unwrap_err();
    assert_eq!(error.code, Code::UnsupportedTarget);
}

#[test]
fn skyrim_vr_resolves_only_its_reviewed_store_save_root() {
    let mut fixture = support::Fixture::new();
    let root = fixture.temp.path().join("vr");
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("SkyrimVR.exe"), []).unwrap();
    fs::write(root.join("Data/SkyrimVR.esm"), []).unwrap();
    let setup = fixture.send("setup", json!({ "gameKey": "skyrimvr", "gameDir": root }));
    assert_eq!(wire_code(setup.clone()), None, "Skyrim VR registration");
    let (installation, profile, _) = selected_profile(&mut fixture, setup);
    let documents = fixture.temp.path().join("Documents");
    let path = documents.join("My Games/Skyrim VR/Saves");
    fs::create_dir_all(&path).unwrap();
    for (store, expected) in [("steam", Some(&path)), ("gog", None)] {
        let locations = support::expect_ok(fixture.send(
            "save_locations",
            json!({ "installationId": installation, "profileId": profile, "store": store,
                    "nativeDocuments": documents }),
        ));
        assert_eq!(
            locations["locations"]
                .as_array()
                .unwrap()
                .iter()
                .find(|location| location["kind"] == "native")
                .map(|location| location["path"].as_str().unwrap()),
            expected.map(|path| path.to_str().unwrap()),
            "{store}"
        );
    }
}

#[test]
fn fallout_3_editions_refuse_a_manual_pick_without_store_evidence() {
    let mut fixture = support::Fixture::new();
    let root = fixture.temp.path().join("all-dlc");
    fs::create_dir_all(root.join("Data")).unwrap();
    for marker in [
        "Fallout3.exe",
        "Fallout3Launcher.exe",
        "Data/Fallout3.esm",
        "Data/Anchorage.esm",
        "Data/ThePitt.esm",
        "Data/BrokenSteel.esm",
        "Data/PointLookout.esm",
        "Data/Zeta.esm",
    ] {
        fs::write(root.join(marker), []).unwrap();
    }
    for key in ["fallout3", "fallout3goty"] {
        assert!(
            marduk_games::titles::title(key).is_ok(),
            "{key} must be registered"
        );
        assert_eq!(
            code(fixture.workspace.remember_selection_for(
                marduk_workspace::Purpose::Installation,
                Some(key),
                root.clone(),
            )),
            Err(Code::TargetUnavailable),
            "{key} picker"
        );
        assert_eq!(
            wire_code(fixture.send("setup", json!({ "gameKey": key, "gameDir": root }))),
            Some(Code::TargetUnavailable),
            "{key} setup"
        );
    }
}

#[test]
fn recognized_installers_do_not_fall_back_to_plain_import() {
    use zip_fixture::{ClassicZip, Record};
    let mut fixture = support::Fixture::new();
    let setup = fixture.send("setup", json!({ "gameDir": fixture.game }));
    let (_, profile, revision) = selected_profile(&mut fixture, setup);
    let archives = [
        (
            "fomod.zip",
            ClassicZip::new(&[
                Record::file(b"fomod/ModuleConfig.xml", b"<config/>"),
                Record::file(b"textures/base.dds", b"base"),
            ]),
        ),
        (
            "bain.zip",
            ClassicZip::new(&[
                Record::file(b"00 Base/textures/base.dds", b"base"),
                Record::file(b"01 Optional/textures/bonus.dds", b"bonus"),
            ]),
        ),
        (
            // BAIN ignores the marker and the shared wrapper defeats the layout
            // mapper, so only the marker check itself can refuse this archive.
            "wrapped-fomod.zip",
            ClassicZip::new(&[
                Record::file(b"Wrapper/fomod/ModuleConfig.xml", b"<config/>"),
                Record::file(b"README.txt", b"readme"),
            ]),
        ),
    ];
    let mut observed = Vec::new();
    for (name, zip) in archives {
        let archive = fixture.temp.path().join(name);
        fs::write(&archive, zip.bytes).unwrap();
        let result = fixture.send(
            "import_preview",
            json!({
                "archive": archive,
                "profileId": profile,
                "at": revision,
                "target": { "kind": "append", "name": "Should not stage" },
            }),
        );
        observed.push((name, wire_code(result)));
    }
    let afterward = support::expect_ok(fixture.send("status", json!({})));
    assert_eq!(afterward["profile"]["revision"], revision);
    assert_eq!(
        observed,
        [
            ("fomod.zip", Some(Code::UnsupportedInstaller)),
            ("bain.zip", Some(Code::UnsupportedInstaller)),
            ("wrapped-fomod.zip", Some(Code::UnsupportedInstaller)),
        ]
    );
}

fn wire_code(response: marduk_workspace::Envelope<serde_json::Value>) -> Option<Code> {
    match response {
        marduk_workspace::Envelope::Ok { .. } => None,
        marduk_workspace::Envelope::Error { error } => Some(error.code),
    }
}

#[test]
fn content_list_neither_enters_plugin_settings_nor_grants_a_save_socket() {
    let mut fixture = support::Fixture::new();
    let (installation, profile, _) = config_profile(&mut fixture);
    let loadorder = fixture
        .app
        .join("profiles")
        .join(&profile)
        .join("loadorder.txt");
    let before = fs::read(&loadorder).unwrap();
    for (op, args) in [
        (
            "plugin_view",
            json!({ "installationId": installation, "profileId": profile }),
        ),
        (
            "plugin_edit",
            json!({
                "installationId": installation,
                "profileId": profile,
                "at": support::sha256_hex(&before),
                "entries": [],
            }),
        ),
    ] {
        assert_eq!(
            wire_code(fixture.send(op, args)),
            Some(Code::UnsupportedTarget)
        );
    }
    assert_eq!(
        code(fixture.workspace.plugin_sort_proposal(
            installation.parse().unwrap(),
            profile.parse().unwrap(),
            &[],
        ))
        .err(),
        Some(Code::UnsupportedTarget)
    );

    let index = support::expect_ok(fixture.send(
        "file_index",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let error = fixture
        .workspace
        .content_edit_preview(marduk_workspace::ContentEditPreviewRequest {
            scope: serde_json::from_value(index["scope"].clone()).unwrap(),
            edits: vec![],
        })
        .unwrap_err();
    assert_eq!(error.code, Code::UnsupportedTarget);
    assert_eq!(fs::read(loadorder).unwrap(), before);

    let manual = fixture.temp.path().join("save-decoy");
    fs::create_dir(&manual).unwrap();
    fs::write(manual.join("profile.ess"), b"unreviewed").unwrap();
    let response = fixture.send(
        "save_locations",
        json!({
            "installationId": installation,
            "profileId": profile,
            "store": "steam",
            "manual": manual,
        }),
    );
    assert_eq!(wire_code(response), Some(Code::UnsupportedTarget));
    assert_eq!(fs::read(manual.join("profile.ess")).unwrap(), b"unreviewed");
}

#[cfg(target_os = "linux")]
#[test]
fn tools_without_a_declared_kind_refuse_before_missing_inputs() {
    use marduk_workspace::{OutputConflictChoice, Request};

    let mut fixture = support::Fixture::new();
    let (installation, _, revision) = config_profile(&mut fixture);
    let missing = fixture.temp.path().join("not-installed");
    let requests = [
        Request::tool_preview(
            &installation,
            &revision,
            missing.to_str().unwrap(),
            "interactive",
            "Fixture.esp",
            "Fixture output",
            OutputConflictChoice::Refuse,
        ),
        Request::local_wizard_preview(
            &installation,
            &revision,
            "skse64",
            missing.to_str().unwrap(),
            "2.2.6",
            "steam",
        ),
    ];
    let observed = requests.map(|request| wire_code(fixture.workspace.dispatch(request)));
    assert_eq!(observed, [Some(Code::UnsupportedTarget); 2]);
    assert!(!missing.exists());
}

fn config_profile(fixture: &mut support::Fixture) -> (String, String, String) {
    let root = fixture.temp.path().join("config-title");
    fs::create_dir_all(root.join("Data Files")).unwrap();
    fs::write(root.join("Morrowind.exe"), []).unwrap();
    let title = registered_titles()
        .iter()
        .find(|title| matches!(title.plugins(), PluginCapability::ContentList(_)))
        .unwrap();
    let setup = fixture.send("setup", json!({ "gameKey": title.key(), "gameDir": root }));
    selected_profile(fixture, setup)
}

fn selected_profile(
    fixture: &mut support::Fixture,
    setup: marduk_workspace::Envelope<serde_json::Value>,
) -> (String, String, String) {
    let setup = support::expect_ok(setup);
    let installation = setup["installation"]["id"].as_str().unwrap();
    let created = support::expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Optional routing" }),
    ));
    let profile = created["profile"]["id"].as_str().unwrap();
    support::expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let status = support::expect_ok(fixture.send("status", json!({})));
    (
        installation.to_owned(),
        profile.to_owned(),
        status["profile"]["revision"].as_str().unwrap().to_owned(),
    )
}

#[test]
fn plugin_format_and_title_key_policy_stay_out_of_workspace_callers() {
    let settings = include_str!("../src/settings.rs");
    let content = include_str!("../src/content_edits.rs");
    let wizards = include_str!("../src/wizards.rs");
    let offenders: Vec<_> = [
        ("settings", settings, "\"Skyrim.ccc\""),
        ("settings", settings, "\"plugins.txt\""),
        ("settings", settings, "b\"TES4\""),
        (
            "content flag eligibility",
            content,
            "PluginVariant::for_game_key",
        ),
        ("wizard admission", wizards, "skse64::GAME"),
    ]
    .into_iter()
    .filter_map(|(route, source, rule)| source.contains(rule).then_some((route, rule)))
    .collect();
    assert!(offenders.is_empty(), "{offenders:?}");
}

#[test]
fn tool_wizard_and_tool_run_do_not_authorize_each_other() {
    use ToolKind::{Skse64, XEdit};
    for tools in [&[][..], &[Skse64], &[XEdit], &[Skse64, XEdit]] {
        for tool in [Skse64, XEdit] {
            let expected = if tools.contains(&tool) {
                Ok(())
            } else {
                Err(Code::UnsupportedTarget)
            };
            assert_eq!(code(optional_actions::tool(tools, tool)), expected);
        }
    }
}

#[test]
fn installer_admission_checks_the_detected_format_not_an_unrelated_capability() {
    use InstallerKind::{Bain, Fomod};
    for installers in [&[][..], &[Fomod], &[Bain], &[Fomod, Bain]] {
        for detected in [Fomod, Bain] {
            let expected = if installers.contains(&detected) {
                Ok(())
            } else {
                Err(Code::UnsupportedInstaller)
            };
            assert_eq!(
                code(optional_actions::installer(installers, detected)),
                expected
            );
        }
    }
}

#[test]
fn production_does_not_name_builtin_titles_or_import_title_policy() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let golden: serde_json::Value = serde_json::from_str(include_str!(
        "../../../app/src/transport/fixtures/games.json"
    ))
    .unwrap();
    let keys: Vec<_> = golden["result"]
        .as_array()
        .unwrap()
        .iter()
        .map(|title| title["key"].as_str().unwrap())
        .collect();
    let mut offences = Vec::new();
    for root in [
        "crates/workspace/src",
        "crates/core/src",
        "crates/platform/src",
        "crates/storage/src",
        "crates/cli/src",
        "crates/archive/src",
        "app/src",
        "app/src-tauri",
    ] {
        let mut files = Vec::new();
        collect(&repo.join(root), root == "app/src-tauri", &mut files);
        assert!(!files.is_empty(), "nothing scanned under {root}");
        files.sort();
        for file in files {
            // `read_dir` yields native separators; every guarded path is a
            // slash identity, as in the P7 guard.
            let name = file
                .strip_prefix(&repo)
                .unwrap()
                .to_str()
                .unwrap()
                .replace('\\', "/");
            offences.extend(scan(&name, &fs::read_to_string(&file).unwrap(), &keys));
        }
    }
    assert!(
        offences.is_empty(),
        "per-title production dispatch or policy import:\n{}",
        offences.join("\n")
    );
}

#[test]
fn guard_detects_literals_constants_and_direct_policy_imports() {
    let keys: Vec<_> = registered_titles()
        .iter()
        .map(|title| title.key())
        .collect();
    let key = keys[0];
    let named_constant = format!("{}_KEY", key.to_ascii_uppercase());
    let rust = format!(
        r###"// use marduk_games::{key};
/* "a comment without authority: {key}" */
#[cfg(all(unix, test))]
mod tests {{ const EXAMPLE: &str = "{key}"; }}
use marduk_games::{{features::{{
    openmw as hidden_policy,
}}}};
use marduk_games::{key}::bethesda::edit_flag;
fn dispatch(key: &str) -> bool {{
    key == r#"{key}"# || key == {named_constant} || key == DEFAULT_GAME_KEY
}}
fn fallback(key: Option<&str>) -> bool {{ key.unwrap_or(DEFAULT_GAME_KEY) == DEFAULT_GAME_KEY }}
fn canonical() {{ marduk_games::titles::registered_titles(); }}
"###
    );
    let found = scan("app/src-tauri/src/commands.rs", &rust, &keys);
    assert_eq!(found.len(), 7, "{found:?}");
    for (line, text) in [
        (6, "openmw"),
        (8, key),
        (10, key),
        (10, named_constant.as_str()),
        (10, "DEFAULT_GAME_KEY"),
        (12, "DEFAULT_GAME_KEY"),
    ] {
        assert!(
            found
                .iter()
                .any(|error| error.contains(&format!(":{line}:")) && error.ends_with(text)),
            "missing {line}: {text} in {found:?}"
        );
    }
    assert_eq!(
        found
            .iter()
            .filter(|error| error.contains(":12: DEFAULT_GAME_KEY"))
            .count(),
        2,
        "both default-key tokens in the comparison must be reported: {found:?}"
    );

    let frontend = format!(
        "import {{ check }} from '../policy/{key}';\n\
         if (titleKey === '{key}') check();\n\
         if (titleKey === `{key}`) check();"
    );
    let frontend = format!("{frontend}\nexport {{ project }} from '../policy/openmw';");
    assert_eq!(scan("app/src/dispatch.ts", &frontend, &keys).len(), 4);
    let frontend = "import { check } from '../policy/skyrim';\n\
                    if (titleKey === 'skyrim') check();\n\
                    const label = 'Skyrim Special Edition';\n\
                    const plugin = 'skyrim.esm';";
    assert_eq!(scan("app/src/dispatch.ts", frontend, &["skyrim"]).len(), 2);
    assert!(
        !scan(
            "app/src/data/demoApi.ts",
            &format!("if (titleKey === '{key}') route();"),
            &keys
        )
        .is_empty(),
        "an identity exception must not exempt the whole file"
    );
    assert_eq!(
        scan(
            "crates/platform/src/windows.rs",
            "const METADATA_ACCESS: u32 = FILE_READ_ATTRIBUTES | FILE_READ_EA | READ_CONTROL;\n\
             let mut control = 0u16;\n\
             if game_key == \"control\" { route(); }",
            &["control"],
        ),
        ["crates/platform/src/windows.rs:3: control"],
        "ACL identifier exceptions must not exempt title dispatch"
    );
}

fn collect(directory: &Path, tauri_root: bool, paths: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name = name.to_str().unwrap();
        if entry.file_type().unwrap().is_dir() {
            if !matches!(name, "tests" | "__tests__" | "node_modules")
                && !(tauri_root && matches!(name, "gen" | "target"))
            {
                collect(&entry.path(), false, paths);
            }
        } else if !name.ends_with("_tests.rs")
            && !name.contains(".test.")
            && !name.contains(".spec.")
            && matches!(
                entry.path().extension().and_then(|ext| ext.to_str()),
                Some("rs" | "ts" | "tsx" | "js" | "jsx" | "mts" | "cts" | "mjs" | "cjs" | "json")
            )
        {
            paths.push(entry.path());
        }
    }
}

#[derive(Clone, Copy)]
struct Token<'a> {
    text: &'a str,
    line: usize,
    literal: bool,
}

fn word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn lex(source: &str, rust: bool) -> Vec<Token<'_>> {
    let bytes = source.as_bytes();
    let mut result = Vec::new();
    let (mut i, mut line) = (0, 1);
    while i < bytes.len() {
        let start = i;
        let mut literal = false;
        let mut skip = false;
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            skip = true;
        } else if bytes[i..].starts_with(b"//") {
            i = source[i..].find('\n').map_or(bytes.len(), |end| i + end);
            skip = true;
        } else if bytes[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1;
            while i < bytes.len() && depth != 0 {
                if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else if rust && bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            skip = true;
        } else if let Some((open, close)) = rust.then(|| raw_string(&source[i..])).flatten() {
            i += source[i + open..]
                .find(&close)
                .map_or(bytes.len() - i, |end| open + end + close.len());
            literal = true;
        } else if bytes[i] == b'"' || (!rust && matches!(bytes[i], b'\'' | b'`')) {
            let quote = bytes[i];
            i += 1;
            while let Some(&byte) = bytes.get(i) {
                i += 1;
                if byte == quote {
                    break;
                }
                if byte == b'\\' && i < bytes.len() {
                    i += 1;
                }
            }
            literal = true;
        } else if rust && bytes[i] == b'\'' {
            // A Rust lifetime is not a quote. Skip only complete char literals.
            let mut end = i + 1;
            if let Some(ch) = source[end..].chars().next() {
                end += ch.len_utf8();
                if ch == '\\' {
                    if let Some(escaped) = source[end..].chars().next() {
                        end += escaped.len_utf8();
                    }
                }
            }
            i = if bytes.get(end) == Some(&b'\'') {
                end + 1
            } else {
                i + 1
            };
            literal = i == end + 1;
        } else if word(bytes[i]) {
            i += bytes[i..].iter().take_while(|&&byte| word(byte)).count();
        } else if bytes[i..].starts_with(b"::") {
            i += 2;
        } else {
            i += source[i..].chars().next().unwrap().len_utf8();
        }
        let text = &source[start..i];
        if !skip {
            result.push(Token {
                text,
                line,
                literal,
            });
        }
        line += text.bytes().filter(|&byte| byte == b'\n').count();
    }
    result
}

fn raw_string(source: &str) -> Option<(usize, String)> {
    let prefix = ["r", "br", "cr"]
        .into_iter()
        .find(|prefix| source.starts_with(prefix))?;
    let rest = &source[prefix.len()..];
    let hashes = rest.bytes().take_while(|&byte| byte == b'#').count();
    (rest.as_bytes().get(hashes) == Some(&b'"'))
        .then(|| (prefix.len() + hashes + 1, format!("\"{}", &rest[..hashes])))
}

fn production_rust(tokens: Vec<Token<'_>>) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let mut item = index;
        let mut test_only = false;
        while tokens.get(item).is_some_and(|token| token.text == "#")
            && tokens.get(item + 1).is_some_and(|token| token.text == "[")
        {
            let attr_end = delimited(&tokens, item + 1, "[", "]");
            let attr = &tokens[item + 2..attr_end - 1];
            if let [cfg, open, predicate @ .., close] = attr {
                if (cfg.text, open.text, close.text) == ("cfg", "(", ")") {
                    test_only |= requires_test(predicate);
                }
            }
            item = attr_end;
        }
        if !test_only {
            out.extend_from_slice(&tokens[index..item]);
            if let Some(token) = tokens.get(item) {
                out.push(*token);
            }
            index = item + 1;
            continue;
        }

        while let Some(token) = tokens.get(item) {
            item = match token.text {
                "(" => delimited(&tokens, item, "(", ")"),
                "[" => delimited(&tokens, item, "[", "]"),
                "{" => {
                    let end = delimited(&tokens, item, "{", "}");
                    // A brace inside a `use` tree does not end its item.
                    if tokens[index..item].iter().any(|token| token.text == "use") {
                        end
                    } else {
                        item = end;
                        break;
                    }
                }
                ";" => {
                    item += 1;
                    break;
                }
                _ => item + 1,
            };
        }
        index = item;
    }
    out
}

fn requires_test(tokens: &[Token<'_>]) -> bool {
    match tokens {
        [test] => test.text == "test",
        [head, open, args @ .., close]
            if (head.text, open.text, close.text) == ("all", "(", ")") =>
        {
            let mut depth = 0;
            let mut start = 0;
            for (i, token) in args.iter().enumerate() {
                match token.text {
                    "(" => depth += 1,
                    ")" => depth -= 1,
                    "," if depth == 0 => {
                        if requires_test(&args[start..i]) {
                            return true;
                        }
                        start = i + 1;
                    }
                    _ => {}
                }
            }
            requires_test(&args[start..])
        }
        _ => false,
    }
}

fn delimited(tokens: &[Token<'_>], index: usize, open: &str, close: &str) -> usize {
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(index) {
        if token.text == open {
            depth += 1;
        } else if token.text == close {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        }
    }
    panic!("unclosed {open} at line {}", tokens[index].line);
}

fn builtin_word(word: &str, keys: &[&str]) -> bool {
    let lower = word.to_ascii_lowercase();
    keys.iter().any(|key| {
        let compact = key.replace('_', "");
        lower == *key
            || lower.match_indices(key).any(|(i, _)| {
                (i == 0 || lower.as_bytes()[i - 1] == b'_')
                    && matches!(lower.as_bytes().get(i + key.len()), None | Some(b'_'))
            })
            || lower.replace('_', "") == format!("{compact}key")
            || lower.replace('_', "") == format!("key{compact}")
    })
}

fn scan(path: &str, source: &str, keys: &[&str]) -> Vec<String> {
    let rust = path.ends_with(".rs");
    let lines: Vec<_> = source.lines().collect();
    let tokens = lex(source, rust);
    let tokens = if rust {
        production_rust(tokens)
    } else {
        tokens
    };
    let mut in_use = false;
    let mut offences = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        let text = token.text;
        let previous = i.checked_sub(1).map(|i| tokens[i].text);
        let next = tokens.get(i + 1).map(|token| token.text);
        let policy_path = rust
            && text == "openmw"
            && (in_use || matches!(previous, Some("::" | "mod")) || next == Some("::"));
        if rust && text == "use" {
            in_use = true;
        } else if text == ";" {
            in_use = false;
        }
        let offending = if token.literal {
            let value = raw_string(text).map_or_else(
                || text.trim_matches(['\'', '"', '`']),
                |(open, close)| &text[open..text.len() - close.len()],
            );
            let module_specifier = matches!(previous, Some("from" | "import"))
                || (previous == Some("(")
                    && i.checked_sub(2)
                        .is_some_and(|i| matches!(tokens[i].text, "require" | "import")));
            text.split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                .find(|name| {
                    builtin_word(name, keys)
                        && (name.contains('_')
                            || keys.contains(&value)
                            || (!rust && module_specifier))
                })
                .or_else(|| {
                    (!rust
                        && module_specifier
                        && text
                            .trim_matches(['\'', '"', '`'])
                            .split('/')
                            .any(|segment| matches!(segment.split('.').next(), Some("openmw"))))
                    .then_some("openmw")
                })
        } else if policy_path || builtin_word(text, keys) || text == "DEFAULT_GAME_KEY" {
            Some(text)
        } else {
            None
        };
        if let Some(offending) = offending {
            if !allowed_identity(path, lines[token.line - 1].trim(), text) {
                offences.push(format!("{path}:{}: {offending}", token.line));
            }
        }
    }
    offences
}

/// Exact call-site allowlist. Every `DEFAULT_GAME_KEY` token must name a
/// compatibility-default call by its precise path and trimmed line; the same
/// name anywhere else, including a comparison on an otherwise allowed line, is
/// title dispatch.
fn allowed_identity(path: &str, line: &str, token: &str) -> bool {
    if path == "app/src/transport/fixtures/games.json" {
        return line == format!("\"key\": {token},");
    }
    match (path, line, token) {
        // The catalogue key `control` collides with unrelated ACL and char
        // identifiers. Exempt these call sites, not the words or files.
        (
            "crates/platform/src/windows.rs",
            "GetVolumeNameForVolumeMountPointW, OPEN_EXISTING, READ_CONTROL, ReOpenFile, SYNCHRONIZE,"
            | "const METADATA_ACCESS: u32 = FILE_READ_ATTRIBUTES | FILE_READ_EA | READ_CONTROL;"
            | "DIRECTORY_ACCESS | FILE_TRAVERSE | GENERIC_WRITE | READ_CONTROL | SYNCHRONIZE;"
            | "let source = open_shared_path(source_text, READ_CONTROL | FILE_READ_ATTRIBUTES)"
            | "READ_CONTROL | WRITE_DAC | FILE_READ_ATTRIBUTES,"
            | "} | READ_CONTROL;"
            | "open_shared_path(text, DIRECTORY_ACCESS | READ_CONTROL)",
            "READ_CONTROL",
        )
        | (
            "crates/platform/src/windows.rs",
            "let mut control = 0u16;"
            | "if unsafe { GetSecurityDescriptorControl(base, &mut control, &mut revision) } == 0"
            | "|| control & SE_DACL_PROTECTED == 0",
            "control",
        )
        | (
            "crates/platform/src/windows.rs",
            "let mut full_control = false;" | "full_control = true;" | "Ok(full_control)",
            "full_control",
        )
        | (
            "crates/storage/src/library.rs",
            "|| name.chars().any(char::is_control)",
            "is_control",
        )
        | (
            "crates/storage/src/library.rs" | "crates/storage/src/profile_files.rs",
            "if trimmed.is_empty() || trimmed.len() > 120 || trimmed.chars().any(char::is_control) {",
            "is_control",
        ) => true,
        (
            "crates/workspace/src/lib.rs",
            "use marduk_games::{DEFAULT_GAME_KEY, DeployCapability, GameTarget, LaunchCapability, Title};",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/workspace/src/lib.rs",
            "self.remember_installation(game_key.unwrap_or(DEFAULT_GAME_KEY), purpose, path)",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/workspace/src/lib.rs",
            "let game_key = args.game_key.as_deref().unwrap_or(DEFAULT_GAME_KEY);",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/workspace/src/installations.rs",
            "use marduk_games::{DEFAULT_GAME_KEY, DeployCapability, Title, titles};",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/workspace/src/installations.rs",
            "|| game_key.unwrap_or(DEFAULT_GAME_KEY).to_owned(),",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/workspace/src/installations.rs",
            "self.scan_installations_for(DEFAULT_GAME_KEY, client_roots)",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/storage/src/operation_journal.rs",
            "const DEFAULT_GAME_KEY: &str = \"skyrim_se\";",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/storage/src/operation_journal.rs",
            "self.store_verified_installation(locator, DEFAULT_GAME_KEY, None, None, installation, data)",
            "DEFAULT_GAME_KEY",
        )
        | (
            "crates/storage/src/operation_journal.rs",
            "params![empty_locator(), installation, data, DEFAULT_GAME_KEY],",
            "DEFAULT_GAME_KEY",
        )
        | ("app/src/data/demoApi.ts", "key: 'skyrim_se',", "'skyrim_se'")
        | ("app/src/data/demoApi.ts", "key: 'morrowind_openmw',", "'morrowind_openmw'")
        | ("app/src/data/demo.ts", "gameKey: 'skyrim_se',", "'skyrim_se'")
        | (
            "app/src/desktop/screens/BrowseScreen.tsx",
            "<p className=\"caption\">Nexus Mods, Skyrim Special Edition</p>",
            "Skyrim",
        )
        | (
            "app/src/transport/fixtures/installations.json"
            | "app/src/transport/fixtures/installation-scan.json",
            "\"gameKey\": \"skyrim_se\",",
            "\"skyrim_se\"",
        )
        | (
            "crates/storage/src/operation_journal.rs",
            "const DEFAULT_GAME_KEY: &str = \"skyrim_se\";",
            "\"skyrim_se\"",
        ) => true,
        ("crates/storage/src/library.rs", "\"INSERT OR IGNORE INTO installations \\", token) => {
            token.lines().map(str::trim).collect::<Vec<_>>()
                == [
                    "\"INSERT OR IGNORE INTO installations \\",
                    "(id, selected, location, installation, data, game_key) \\",
                    "VALUES (1, 1, x'00', x'00', x'00', 'skyrim_se')\"",
                ]
        }
        _ => false,
    }
}
