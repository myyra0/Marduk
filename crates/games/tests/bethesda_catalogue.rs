//! P20 source-derived metadata and synthetic marker fixtures, not runtime evidence.

use std::{fs, path::Path};

use marduk_core::root_identity::{
    GameLayout, MarkerGroup, MarkerRoot, RootError, UnsupportedReason,
};
use marduk_games::{
    ArchiveCapability, BethesdaPlugin,
    DeployCapability::{self, Files},
    GameTarget, InstallerKind,
    LaunchCapability::{self, InRoot},
    PluginCapability, SaveCapability, SettingsCapability,
    StoreSpec::{self, Manual, Steam},
    ToolKind,
    features::bethesda::{
        ArchiveFormat::{self, Ba2, Bsa},
        OrderSource, PluginText,
    },
    saves::{BUNDLED_SAVE_PATH_DATA, SaveRoot},
    titles::{registered_titles, title},
};
use marduk_platform::bind_installation;

const CLASSIC: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::ActiveOnly,
    OrderSource::Timestamps,
));
const PLAIN: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::ActiveOnly,
    OrderSource::Text,
));
const STARRED: PluginCapability =
    PluginCapability::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text));
const TEST_FILES: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::Starred,
    OrderSource::TextUnlessTestFiles,
));

struct Case {
    key: &'static str,
    name: &'static str,
    stores: &'static [StoreSpec],
    data: &'static str,
    markers: &'static [MarkerGroup],
    deploy: DeployCapability,
    launch: LaunchCapability,
    settings: SettingsCapability,
    settings_dir: &'static str,
    plugins: PluginCapability,
    saves: SaveCapability,
    formats: &'static [ArchiveFormat],
    packed: ArchiveCapability,
    decoy: &'static [&'static str],
}

const fn data(any_of: &'static [&'static str]) -> MarkerGroup {
    MarkerGroup {
        root: MarkerRoot::Data,
        any_of,
    }
}

use MarkerGroup as Mark;

const fn save(relative: &'static str, extensions: &'static [&'static str]) -> SaveRoot {
    match SaveRoot::new(relative, extensions) {
        Ok(value) => value,
        Err(_) => panic!("invalid oracle save root"),
    }
}

const FO_INIS: &[&str] = &["Fallout.ini", "FalloutPrefs.ini", "FalloutCustom.ini"];
const FO4_INIS: &[&str] = &["Fallout4.ini", "Fallout4Prefs.ini", "Fallout4Custom.ini"];
const SKYRIM_LE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini"];
const SKYRIM_SE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"];
const SKYRIM_VR_INIS: &[&str] = &["SkyrimVR.ini", "SkyrimPrefs.ini"];
const OBLIVION_INIS: &[&str] = &["Oblivion.ini", "OblivionPrefs.ini"];
const MORROWIND_INIS: &[&str] = &["Morrowind.ini"];
const STARFIELD_INIS: &[&str] = &["Starfield.ini", "StarfieldPrefs.ini", "StarfieldCustom.ini"];
const FO76_INIS: &[&str] = &["Fallout76.ini", "Fallout76Prefs.ini", "Fallout76Custom.ini"];
const ENDERAL_INIS: &[&str] = &["Enderal.ini", "EnderalPrefs.ini"];
const ENDERAL_SE_INIS: &[&str] = &[
    "Enderal.ini",
    "EnderalCustom.ini",
    "Skyrim.ini",
    "SkyrimCustom.ini",
];
const ENDERAL_MASTER: &str = "Enderal - Forgotten Stories.esm";
const ESS: &[&str] = &["ess"];
const FOS: &[&str] = &["fos"];
const SFS: &[&str] = &["sfs"];

macro_rules! row {
    ($key:literal, $name:literal, $stores:expr, $dir:literal, $markers:expr,
     $deploy:expr, $launch:expr, $settings:expr, $settings_dir:literal, $plugins:expr,
     $saves:expr, $formats:expr, $packed:expr, $decoy:expr) => {
        Case {
            key: $key,
            name: $name,
            stores: $stores,
            data: $dir,
            markers: $markers,
            deploy: $deploy,
            launch: $launch,
            settings: $settings,
            settings_dir: $settings_dir,
            plugins: $plugins,
            saves: $saves,
            formats: $formats,
            packed: $packed,
            decoy: $decoy,
        }
    };
}

use ArchiveCapability::{Ba2Only as Ba2Read, Bsa as BsaRead, None as NoPackedRead};
use LaunchCapability::None as NoPlay;
use SaveCapability::{Documents, GameRelative, None as NoSaves};

const CASES: &[Case] = &[
    row!(
        "morrowind",
        "Morrowind",
        &[Steam(22320), Manual],
        "Data Files",
        &[Mark::install(&["Morrowind.exe"]), data(&["Morrowind.esm"])],
        Files,
        NoPlay,
        SettingsCapability::InRoot(MORROWIND_INIS),
        "",
        PluginCapability::None,
        GameRelative(&[save("Saves", ESS)]),
        &[Bsa],
        NoPackedRead,
        &["openmw.exe", "openmw.cfg", "Data Files/Morrowind.esm"]
    ),
    row!(
        "oblivion",
        "Oblivion",
        &[Steam(22330), Manual],
        "Data",
        &[Mark::install(&["Oblivion.exe"]), data(&["Oblivion.esm"])],
        Files,
        InRoot("Oblivion.exe"),
        SettingsCapability::Ini(OBLIVION_INIS),
        "Oblivion",
        CLASSIC,
        Documents(&[
            save("My Games/Oblivion/Saves", ESS),
            save("My Games/Oblivion GOG/Saves", ESS)
        ]),
        &[Bsa],
        NoPackedRead,
        &[
            "OblivionRemastered.exe",
            "OblivionRemastered/Content/Dev/ObvData/Data/Oblivion.esm"
        ]
    ),
    row!(
        "nehrim",
        "Nehrim: At Fate's Edge",
        &[Manual],
        "Data",
        &[
            Mark::install(&["Oblivion.exe"]),
            Mark::install(&["NehrimLauncher.exe"]),
            data(&["Nehrim.esm"])
        ],
        Files,
        NoPlay,
        SettingsCapability::Ini(OBLIVION_INIS),
        "Nehrim",
        CLASSIC,
        Documents(&[save("My Games/Nehrim/Saves", ESS)]),
        &[Bsa],
        NoPackedRead,
        &["Oblivion.exe", "OblivionLauncher.exe", "Data/Oblivion.esm"]
    ),
    row!(
        "skyrim",
        "Skyrim",
        &[Steam(72850), Manual],
        "Data",
        &[Mark::install(&["TESV.exe"]), data(&["Skyrim.esm"])],
        Files,
        InRoot("TESV.exe"),
        SettingsCapability::Ini(SKYRIM_LE_INIS),
        "Skyrim",
        PLAIN,
        Documents(&[
            save("My Games/Skyrim/Saves", ESS),
            save("My Games/Skyrim GOG/Saves", ESS)
        ]),
        &[Bsa],
        BsaRead,
        &["SkyrimSE.exe", "SkyrimSELauncher.exe", "Data/Skyrim.esm"]
    ),
    row!(
        "enderal",
        "Enderal",
        &[Steam(933480), Manual],
        "Data",
        &[
            Mark::install(&["Enderal Launcher.exe"]),
            Mark::install(&["skse_loader.exe"]),
            data(&[ENDERAL_MASTER])
        ],
        Files,
        InRoot("Enderal Launcher.exe"),
        SettingsCapability::Ini(ENDERAL_INIS),
        "Enderal",
        PLAIN,
        Documents(&[
            save("My Games/Enderal/Saves", ESS),
            save("My Games/Enderal GOG/Saves", ESS)
        ]),
        &[Bsa],
        BsaRead,
        &[
            "Enderal Launcher.exe",
            "skse64_loader.exe",
            "Data/Enderal - Forgotten Stories.esm"
        ]
    ),
    row!(
        "enderalse",
        "Enderal Special Edition",
        &[Steam(976620), Manual],
        "Data",
        &[
            Mark::install(&["Enderal Launcher.exe"]),
            Mark::install(&["skse64_loader.exe"]),
            data(&[ENDERAL_MASTER])
        ],
        Files,
        InRoot("Enderal Launcher.exe"),
        SettingsCapability::Ini(ENDERAL_SE_INIS),
        "Enderal Special Edition",
        STARRED,
        Documents(&[
            save("My Games/Enderal Special Edition/Saves", ESS),
            save("My Games/Enderal Special Edition GOG/Saves", ESS)
        ]),
        &[Bsa],
        BsaRead,
        &[
            "Enderal Launcher.exe",
            "skse_loader.exe",
            "Data/Enderal - Forgotten Stories.esm"
        ]
    ),
    row!(
        "skyrim_se",
        "Skyrim Special Edition",
        &[Steam(489830), Manual],
        "Data",
        &[Mark::install(&["SkyrimSELauncher.exe", "SkyrimSE.exe"])],
        Files,
        InRoot("SkyrimSE.exe"),
        SettingsCapability::Ini(SKYRIM_SE_INIS),
        "Skyrim Special Edition",
        STARRED,
        Documents(&[
            save("My Games/Skyrim Special Edition/Saves", &["ess", "skse"]),
            save(
                "My Games/Skyrim Special Edition GOG/Saves",
                &["ess", "skse"]
            )
        ]),
        &[Bsa],
        BsaRead,
        &["SkyrimVR.exe", "Data/Skyrim.esm", "Data/SkyrimVR.esm"]
    ),
    row!(
        "skyrimvr",
        "Skyrim VR",
        &[Steam(611670), Manual],
        "Data",
        &[Mark::install(&["SkyrimVR.exe"]), data(&["SkyrimVR.esm"])],
        Files,
        InRoot("SkyrimVR.exe"),
        SettingsCapability::Ini(SKYRIM_VR_INIS),
        "Skyrim VR",
        STARRED,
        Documents(&[save("My Games/Skyrim VR/Saves", ESS)]),
        &[Bsa],
        BsaRead,
        &["SkyrimSE.exe", "SkyrimSELauncher.exe", "Data/Skyrim.esm"]
    ),
    row!(
        "fallout3",
        "Fallout 3",
        &[Steam(22300)],
        "Data",
        &[
            Mark::install(&["Fallout3.exe"]),
            Mark::install(&["Fallout3Launcher.exe"]),
            data(&["Fallout3.esm"])
        ],
        Files,
        InRoot("Fallout3Launcher.exe"),
        SettingsCapability::Ini(FO_INIS),
        "Fallout3",
        CLASSIC,
        Documents(&[
            save("My Games/Fallout3/Saves", FOS),
            save("My Games/Fallout3 GOG/Saves", FOS)
        ]),
        &[Bsa],
        BsaRead,
        &[
            "Fallout3ng.exe",
            "Fallout3Launcher.exe",
            "Data/Fallout3.esm"
        ]
    ),
    row!(
        "fallout3goty",
        "Fallout 3 GOTY",
        &[Steam(22370)],
        "Data",
        &[
            Mark::install(&["Fallout3.exe"]),
            Mark::install(&[
                "Fallout3Launcher.exe",
                "FalloutLauncher.exe",
                "FalloutLauncherEpic.exe",
            ]),
            data(&["Fallout3.esm"]),
            data(&["Anchorage.esm"]),
            data(&["ThePitt.esm"]),
            data(&["BrokenSteel.esm"]),
            data(&["PointLookout.esm"]),
            data(&["Zeta.esm"])
        ],
        Files,
        InRoot("Fallout3.exe"),
        SettingsCapability::Ini(FO_INIS),
        "Fallout3",
        CLASSIC,
        Documents(&[
            save("My Games/Fallout3/Saves", FOS),
            save("My Games/Fallout3 GOG/Saves", FOS)
        ]),
        &[Bsa],
        BsaRead,
        &[
            "Fallout3.exe",
            "Fallout3Launcher.exe",
            "Data/Fallout3.esm",
            "Data/Anchorage.esm"
        ]
    ),
    row!(
        "falloutnv",
        "Fallout: New Vegas",
        &[Steam(22380), Steam(22490), Manual],
        "Data",
        &[Mark::install(&["FalloutNV.exe"]), data(&["FalloutNV.esm"])],
        Files,
        InRoot("FalloutNV.exe"),
        SettingsCapability::Ini(FO_INIS),
        "FalloutNV",
        CLASSIC,
        Documents(&[
            save("My Games/FalloutNV/Saves", FOS),
            save("My Games/FalloutNV GOG/Saves", FOS)
        ]),
        &[Bsa],
        BsaRead,
        &["Fallout3.exe", "Data/Fallout3.esm"]
    ),
    row!(
        "falloutnc",
        "Fallout: New California",
        &[Manual],
        "Data",
        &[
            Mark::install(&["FalloutNV.exe"]),
            data(&["FalloutNV.esm"]),
            data(&["NewCalifornia.esm"])
        ],
        Files,
        NoPlay,
        SettingsCapability::None,
        "",
        CLASSIC,
        Documents(&[save("My Games/FalloutNV GOG/Saves", FOS)]),
        &[Bsa],
        BsaRead,
        &[
            "FalloutNV.exe",
            "Data/FalloutNV.esm",
            "Data/TaleOfTwoWastelands.esm",
            "Data/Fallout3.esm"
        ]
    ),
    row!(
        "ttw",
        "Tale of Two Wastelands",
        &[Manual],
        "Data",
        &[
            Mark::install(&["FalloutNV.exe"]),
            data(&["FalloutNV.esm"]),
            data(&["TaleOfTwoWastelands.esm"]),
            data(&["Fallout3.esm"])
        ],
        Files,
        NoPlay,
        SettingsCapability::None,
        "",
        CLASSIC,
        Documents(&[
            save("My Games/FalloutNV/Saves", FOS),
            save("My Games/FalloutNV GOG/Saves", FOS)
        ]),
        &[Bsa],
        BsaRead,
        &[
            "FalloutNV.exe",
            "Data/FalloutNV.esm",
            "Data/NewCalifornia.esm"
        ]
    ),
    row!(
        "fallout4",
        "Fallout 4",
        &[Steam(377160), Manual],
        "Data",
        &[Mark::install(&["Fallout4.exe"]), data(&["Fallout4.esm"])],
        Files,
        InRoot("Fallout4.exe"),
        SettingsCapability::Ini(FO4_INIS),
        "Fallout4",
        TEST_FILES,
        Documents(&[
            save("My Games/Fallout4/Saves", FOS),
            save("My Games/Fallout4 GOG/Saves", FOS)
        ]),
        &[Ba2],
        Ba2Read,
        &[
            "Fallout4VR.exe",
            "Data/Fallout4.esm",
            "Data/Fallout4_VR.esm"
        ]
    ),
    row!(
        "fallout4vr",
        "Fallout 4 VR",
        &[Steam(611660), Manual],
        "Data",
        &[
            Mark::install(&["Fallout4VR.exe"]),
            data(&["Fallout4.esm"]),
            data(&["Fallout4_VR.esm"])
        ],
        Files,
        InRoot("Fallout4VR.exe"),
        SettingsCapability::Ini(FO4_INIS),
        "Fallout4VR",
        TEST_FILES,
        Documents(&[save("My Games/Fallout4VR/Saves", FOS)]),
        &[Ba2],
        Ba2Read,
        &["Fallout4.exe", "Fallout4Launcher.exe", "Data/Fallout4.esm"]
    ),
    row!(
        "fallout76",
        "Fallout 76",
        &[Steam(1151340), Manual],
        "Data",
        &[Mark::install(&["Fallout76.exe"]), data(&["SeventySix.esm"])],
        Files,
        InRoot("Fallout76.exe"),
        SettingsCapability::Ini(FO76_INIS),
        "Fallout 76",
        PluginCapability::None,
        NoSaves,
        &[Ba2],
        Ba2Read,
        &["Fallout76.exe", "Data/Fallout4.esm"]
    ),
    row!(
        "starfield",
        "Starfield",
        &[Steam(1716740), Manual],
        "Data",
        &[Mark::install(&["Starfield.exe"]), data(&["Starfield.esm"])],
        Files,
        InRoot("Starfield.exe"),
        SettingsCapability::Ini(STARFIELD_INIS),
        "Starfield",
        STARRED,
        Documents(&[save("My Games/Starfield/Saves", SFS)]),
        &[Ba2],
        Ba2Read,
        &[
            "Starfield.exe",
            "Documents/My Games/Starfield/Data/Starfield.esm"
        ]
    ),
];

/// Expected plugin capability for each P20 title.
fn expected_plugins(key: &str) -> PluginCapability {
    match key {
        "skyrim_se" => STARRED,
        "morrowind" => PluginCapability::None,
        "oblivion" | "nehrim" | "fallout3" | "fallout3goty" | "falloutnv" | "falloutnc" | "ttw" => {
            CLASSIC
        }
        "skyrim" | "enderal" => PLAIN,
        "enderalse" | "skyrimvr" | "starfield" => STARRED,
        "fallout4" | "fallout4vr" => TEST_FILES,
        "fallout76" => PluginCapability::None,
        other => panic!("no plugin expectation for {other}"),
    }
}

fn expected_settings(key: &str) -> SettingsCapability {
    match key {
        "skyrim_se" => SettingsCapability::Ini(SKYRIM_SE_INIS),
        "morrowind" => SettingsCapability::InRoot(MORROWIND_INIS),
        "oblivion" => SettingsCapability::Ini(OBLIVION_INIS),
        "nehrim" => SettingsCapability::Ini(OBLIVION_INIS),
        "skyrim" => SettingsCapability::Ini(SKYRIM_LE_INIS),
        "enderal" => SettingsCapability::Ini(ENDERAL_INIS),
        "enderalse" => SettingsCapability::Ini(ENDERAL_SE_INIS),
        "skyrimvr" => SettingsCapability::Ini(SKYRIM_VR_INIS),
        "fallout3" | "fallout3goty" | "falloutnv" => SettingsCapability::Ini(FO_INIS),
        "falloutnc" | "ttw" => SettingsCapability::None,
        "fallout76" => SettingsCapability::Ini(FO76_INIS),
        "fallout4" | "fallout4vr" => SettingsCapability::Ini(FO4_INIS),
        "starfield" => SettingsCapability::Ini(STARFIELD_INIS),
        other => panic!("no settings expectation for {other}"),
    }
}

#[test]
fn p20_capability_matrix_covers_all_p20_titles() {
    let mut mismatches = Vec::new();
    for case in CASES {
        let key = case.key;
        let registered = title(key).unwrap();
        macro_rules! check {
            ($name:literal, $actual:expr, $want:expr) => {
                if $actual != $want {
                    mismatches.push(format!(
                        "{key} {}: actual {:?}, expected {:?}",
                        $name, $actual, $want
                    ));
                }
            };
        }
        check!(
            "plugin capability",
            registered.plugins(),
            expected_plugins(key)
        );
        check!("settings", registered.settings(), expected_settings(key));
        match registered.saves() {
            SaveCapability::Documents(_) => {
                for root in declared_roots(registered) {
                    check!(
                        "save root has reviewed data",
                        BUNDLED_SAVE_PATH_DATA
                            .iter()
                            .any(|record| record.game_key == key
                                && record.root.relative == root.relative),
                        true
                    );
                }
                for record in BUNDLED_SAVE_PATH_DATA
                    .iter()
                    .filter(|row| row.game_key == key)
                {
                    check!(
                        "reviewed save row is declared",
                        declared_roots(registered)
                            .iter()
                            .any(|root| root.relative == record.root.relative),
                        true
                    );
                }
            }
            SaveCapability::GameRelative(_) => {
                // Install-relative roots have no Documents record; a bundled
                // row would resolve them under Documents instead.
                check!(
                    "no Documents row for an install-relative root",
                    BUNDLED_SAVE_PATH_DATA.iter().any(|row| row.game_key == key),
                    false
                );
            }
            SaveCapability::None => {
                check!(
                    "no unreviewed save rows",
                    BUNDLED_SAVE_PATH_DATA.iter().any(|row| row.game_key == key),
                    false
                );
            }
        }
        if key == "skyrim_se" {
            check!("deploy", registered.deploy(), DeployCapability::Files);
            check!("launch", registered.launch(), InRoot("SkyrimSE.exe"));
            check!("archives", registered.archives(), ArchiveCapability::Bsa);
            check!(
                "settings directory",
                registered.settings_directory(),
                "Skyrim Special Edition"
            );
            continue;
        }
        check!("tools", registered.tools(), &[] as &[ToolKind]);
        check!(
            "installers",
            registered.installers(),
            &[] as &[InstallerKind]
        );
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

fn declared_roots(title: &marduk_games::Title) -> Vec<SaveRoot> {
    match title.saves() {
        SaveCapability::Documents(roots) | SaveCapability::GameRelative(roots) => roots.to_vec(),
        SaveCapability::None => Vec::new(),
    }
}

#[test]
fn catalogue_descriptors_match_the_frozen_matrix() {
    let actual: Vec<_> = registered_titles()
        .iter()
        .filter(|title| CASES.iter().any(|case| case.key == title.key()))
        .map(|title| title.key())
        .collect();
    // The default title is first; every other per-game file sorts by id.
    assert_eq!(
        actual,
        [
            "skyrim_se",
            "enderal",
            "enderalse",
            "fallout3",
            "fallout3goty",
            "fallout4",
            "fallout4vr",
            "fallout76",
            "falloutnc",
            "falloutnv",
            "morrowind",
            "nehrim",
            "oblivion",
            "skyrim",
            "skyrimvr",
            "starfield",
            "ttw",
        ]
    );

    let mut mismatches = Vec::new();
    for case in CASES {
        let key = case.key;
        let Ok(title) = title(key) else {
            mismatches.push(format!("{key}: not registered"));
            continue;
        };
        let layout = GameLayout::nested(case.data, case.markers);
        macro_rules! check {
            ($name:literal, $actual:expr, $want:expr) => {
                if $actual != $want {
                    mismatches.push(format!(
                        "{key} {}: actual {:?}, expected {:?}",
                        $name, $actual, $want
                    ));
                }
            };
        }
        check!("display", title.display_name(), case.name);
        check!("stores", title.stores(), case.stores);
        check!("layout", title.layout(), &layout);
        check!("target", title.installation_target(), GameTarget::Windows);
        check!("deploy", title.deploy(), case.deploy);
        check!("launch", title.launch(), case.launch);
        check!("plugin capability", title.plugins(), case.plugins);
        check!("settings", title.settings(), case.settings);
        check!(
            "settings directory",
            title.settings_directory(),
            case.settings_dir
        );
        check!("saves", title.saves(), case.saves);
        check!("packed reads", title.archives(), case.packed);
        if key != "skyrim_se" {
            check!("tools", title.tools(), &[] as &[ToolKind]);
            check!("installers", title.installers(), &[] as &[InstallerKind]);
        }
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}

#[test]
fn source_formats_do_not_claim_live_routes() {
    for case in CASES {
        let actual = title(case.key).unwrap().archives();
        let live: &[ArchiveFormat] = match actual {
            ArchiveCapability::None => &[],
            ArchiveCapability::Bsa => &[Bsa],
            ArchiveCapability::Ba2Only => &[Ba2],
            ArchiveCapability::BsaBa2 => &[Bsa, Ba2],
        };
        assert!(
            live.iter().all(|format| case.formats.contains(format)),
            "{} declares a live reader outside its source formats",
            case.key,
        );
        assert_eq!(actual, case.packed, "{}", case.key);
    }
}

fn put(root: &Path, relative: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"synthetic marker, not a game file").unwrap();
}

#[test]
fn catalogue_layouts_bind_scoped_markers_and_refuse_lookalikes() {
    let mut mismatches = Vec::new();
    let refusal = RootError::UnsupportedTarget(UnsupportedReason::Configuration);
    for case in CASES {
        let game = title(case.key).unwrap_or_else(|_| panic!("missing descriptor: {}", case.key));
        let layout = game.layout();
        let fixture = tempfile::tempdir().unwrap();

        let positive = fixture.path().join("positive");
        let data_path = positive.join(case.data);
        fs::create_dir_all(&data_path).unwrap();
        for group in case.markers {
            let scope = match group.root {
                MarkerRoot::Install => &positive,
                MarkerRoot::Data => &data_path,
            };
            put(scope, group.any_of[0]);
        }
        match bind_installation(&positive, layout) {
            Ok(bound) if bound.data_path().ends_with(case.data) => {}
            Ok(_) => mismatches.push(format!("{}: bound wrong Data directory", case.key)),
            Err(error) => mismatches.push(format!("{}: positive refused: {error:?}", case.key)),
        }

        // Each required group matters; each alternative works in the same scope
        // and not when moved to the opposite scope.
        for group in case.markers {
            let (scope, wrong_scope) = match group.root {
                MarkerRoot::Install => (&positive, &data_path),
                MarkerRoot::Data => (&data_path, &positive),
            };
            fs::remove_file(scope.join(group.any_of[0])).unwrap();
            for alternative in group.any_of {
                put(wrong_scope, alternative);
                if bind_installation(&positive, layout).err() != Some(refusal) {
                    mismatches.push(format!("{}: accepted out-of-scope {alternative}", case.key));
                }
                fs::remove_file(wrong_scope.join(alternative)).unwrap();
                if *alternative != group.any_of[0] {
                    put(scope, alternative);
                    if bind_installation(&positive, layout).is_err() {
                        mismatches
                            .push(format!("{}: rejected alternative {alternative}", case.key));
                    }
                    fs::remove_file(scope.join(alternative)).unwrap();
                }
            }
            put(scope, group.any_of[0]);
        }

        let decoy = fixture.path().join("decoy");
        fs::create_dir_all(decoy.join(case.data)).unwrap();
        for relative in case.decoy {
            put(&decoy, relative);
        }
        if bind_installation(&decoy, layout).err() != Some(refusal) {
            mismatches.push(format!("{}: failed to refuse its lookalike", case.key));
        }
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
}
