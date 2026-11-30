//! P20 source-derived metadata and synthetic marker fixtures, not runtime evidence.

use std::{fs, path::Path};

use marduk_core::root_identity::{
    GameLayout, MarkerGroup, MarkerRoot, RootError, UnsupportedReason,
};
use marduk_games::{
    ArchiveCapability,
    DeployCapability::{self, Files},
    GameTarget,
    LaunchCapability::{self, InRoot},
    PluginCapability, SaveCapability, SettingsCapability,
    StoreSpec::{self, Manual, Steam},
    features::bethesda::{
        ArchiveFormat::{self, Ba2, Bsa},
        OrderSource, PluginText,
    },
    saves::SaveRoot,
    titles::bethesda::{
        PluginOrder::{self, IniGameFiles},
        catalogue,
    },
};
use marduk_platform::bind_installation;

const CLASSIC: Option<PluginOrder> = Some(PluginOrder::PluginsTxt {
    text: PluginText::ActiveOnly,
    order: OrderSource::Timestamps,
});
const PLAIN: Option<PluginOrder> = Some(PluginOrder::PluginsTxt {
    text: PluginText::ActiveOnly,
    order: OrderSource::Text,
});
const STARRED: Option<PluginOrder> = Some(PluginOrder::PluginsTxt {
    text: PluginText::Starred,
    order: OrderSource::Text,
});
const TEST_FILES: Option<PluginOrder> = Some(PluginOrder::PluginsTxt {
    text: PluginText::Starred,
    order: OrderSource::TextUnlessTestFiles,
});

struct Case {
    key: &'static str,
    name: &'static str,
    stores: &'static [StoreSpec],
    data: &'static str,
    markers: &'static [MarkerGroup],
    deploy: DeployCapability,
    launch: LaunchCapability,
    ini: &'static [&'static str],
    settings_dir: &'static str,
    plugins: Option<PluginOrder>,
    saves: SaveCapability,
    archive: ArchiveFormat,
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
const OBLIVION_INIS: &[&str] = &["Oblivion.ini", "OblivionPrefs.ini"];
const ENDERAL_INIS: &[&str] = &["Enderal.ini", "EnderalPrefs.ini"];
const ENDERAL_MASTER: &str = "Enderal - Forgotten Stories.esm";
const ESS: &[&str] = &["ess"];
const FOS: &[&str] = &["fos"];

macro_rules! row {
    ($key:literal, $name:literal, $stores:expr, $dir:literal, $markers:expr,
     $deploy:expr, $launch:expr, $settings:literal, $ini:expr, $plugins:expr, $saves:expr,
     $archive:expr, $decoy:expr) => {
        Case {
            key: $key,
            name: $name,
            stores: $stores,
            data: $dir,
            markers: $markers,
            deploy: $deploy,
            launch: $launch,
            ini: $ini,
            settings_dir: $settings,
            plugins: $plugins,
            saves: $saves,
            archive: $archive,
            decoy: $decoy,
        }
    };
}

use SaveCapability::{Documents, GameRelative};

const CASES: &[Case] = &[
    row!(
        "morrowind",
        "Morrowind",
        &[Steam(22320), Manual],
        "Data Files",
        &[Mark::install(&["Morrowind.exe"]), data(&["Morrowind.esm"])],
        Files,
        InRoot("Morrowind.exe"),
        "",
        &["Morrowind.ini"],
        Some(IniGameFiles),
        GameRelative(&[save("Saves", ESS)]),
        Bsa,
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
        "Oblivion",
        OBLIVION_INIS,
        CLASSIC,
        Documents(&[save("My Games/Oblivion/Saves", ESS)]),
        Bsa,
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
        InRoot("NehrimLauncher.exe"),
        "Nehrim",
        OBLIVION_INIS,
        CLASSIC,
        Documents(&[save("My Games/Nehrim/Saves", ESS)]),
        Bsa,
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
        "Skyrim",
        SKYRIM_LE_INIS,
        PLAIN,
        Documents(&[save("My Games/Skyrim/Saves", ESS)]),
        Bsa,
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
        "Enderal",
        ENDERAL_INIS,
        PLAIN,
        Documents(&[save("My Games/Enderal/Saves", ESS)]),
        Bsa,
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
        "Enderal Special Edition",
        ENDERAL_INIS,
        STARRED,
        Documents(&[
            save("My Games/Enderal Special Edition/Saves", ESS),
            save("My Games/Enderal Special Edition GOG/Saves", ESS)
        ]),
        Bsa,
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
        "Skyrim Special Edition",
        SKYRIM_SE_INIS,
        STARRED,
        Documents(&[
            save("My Games/Skyrim Special Edition/Saves", &["ess", "skse"]),
            save(
                "My Games/Skyrim Special Edition GOG/Saves",
                &["ess", "skse"]
            )
        ]),
        Bsa,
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
        "Skyrim VR",
        &["SkyrimVR.ini", "SkyrimPrefs.ini"],
        STARRED,
        Documents(&[save("My Games/Skyrim VR/Saves", ESS)]),
        Bsa,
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
        "Fallout3",
        FO_INIS,
        CLASSIC,
        Documents(&[save("My Games/Fallout3/Saves", FOS)]),
        Bsa,
        &[
            "Fallout3ng.exe",
            "Fallout3Launcher.exe",
            "Data/Fallout3.esm"
        ]
    ),
    row!(
        "fallout3goty",
        "Fallout 3 GOTY",
        &[Steam(22370), Manual],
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
        "Fallout3",
        FO_INIS,
        CLASSIC,
        Documents(&[
            save("My Games/Fallout3/Saves", FOS),
            save("My Games/Fallout3 GOG/Saves", FOS)
        ]),
        Bsa,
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
        "FalloutNV",
        FO_INIS,
        CLASSIC,
        Documents(&[
            save("My Games/FalloutNV/Saves", FOS),
            save("My Games/FalloutNV GOG/Saves", FOS),
            save("My Games/FalloutNV_Epic/Saves", FOS)
        ]),
        Bsa,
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
        InRoot("FalloutNV.exe"),
        "FalloutNV GOG",
        FO_INIS,
        CLASSIC,
        Documents(&[save("My Games/FalloutNV GOG/Saves", FOS)]),
        Bsa,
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
        InRoot("FalloutNV.exe"),
        "FalloutNV",
        FO_INIS,
        CLASSIC,
        Documents(&[
            save("My Games/FalloutNV/Saves", FOS),
            save("My Games/FalloutNV GOG/Saves", FOS),
            save("My Games/FalloutNV_Epic/Saves", FOS)
        ]),
        Bsa,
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
        "Fallout4",
        FO4_INIS,
        TEST_FILES,
        Documents(&[
            save("My Games/Fallout4/Saves", FOS),
            save("My Games/Fallout4 GOG/Saves", FOS)
        ]),
        Ba2,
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
        "Fallout4VR",
        FO4_INIS,
        TEST_FILES,
        Documents(&[save("My Games/Fallout4VR/Saves", FOS)]),
        Ba2,
        &["Fallout4.exe", "Fallout4Launcher.exe", "Data/Fallout4.esm"]
    ),
    row!(
        "fallout76",
        "Fallout 76",
        &[Steam(1151340), Manual],
        "Data",
        &[Mark::install(&["Fallout76.exe"]), data(&["SeventySix.esm"])],
        DeployCapability::None,
        LaunchCapability::None,
        "Fallout 76",
        &["Fallout76.ini", "Fallout76Prefs.ini", "Fallout76Custom.ini"],
        None,
        SaveCapability::None,
        Ba2,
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
        "Starfield",
        &["Starfield.ini", "StarfieldPrefs.ini", "StarfieldCustom.ini"],
        STARRED,
        Documents(&[save("My Games/Starfield/Saves", &["sfs"])]),
        Ba2,
        &[
            "Starfield.exe",
            "Documents/My Games/Starfield/Data/Starfield.esm"
        ]
    ),
];

#[test]
fn catalogue_descriptor_matrix_matches_sources() {
    let actual = catalogue();
    assert_eq!(
        actual.iter().map(|row| row.title.key()).collect::<Vec<_>>(),
        CASES.iter().map(|case| case.key).collect::<Vec<_>>()
    );

    let mut mismatches = Vec::new();
    for (row, case) in actual.iter().zip(CASES) {
        let title = &row.title;
        let layout = GameLayout::nested(case.data, case.markers);
        let plugins = match case.plugins {
            None | Some(IniGameFiles) => PluginCapability::None,
            Some(PluginOrder::PluginsTxt { .. }) => PluginCapability::PluginsTxt,
        };
        macro_rules! check {
            ($name:literal, $actual:expr, $want:expr) => {
                if $actual != $want {
                    mismatches.push(format!(
                        "{} {}: actual {:?}, expected {:?}",
                        case.key, $name, $actual, $want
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
        check!("plugin capability", title.plugins(), plugins);
        check!("plugin order", row.plugin_order, case.plugins);
        check!(
            "settings",
            title.settings(),
            SettingsCapability::Ini(case.ini)
        );
        check!(
            "settings directory",
            title.settings_directory(),
            case.settings_dir
        );
        check!("saves", title.saves(), case.saves);
        check!("archive formats", row.archive_formats, &[case.archive]);
        if case.archive == Bsa {
            check!("BSA capability", title.archives(), ArchiveCapability::Bsa);
        }
    }
    assert!(mismatches.is_empty(), "\n{}", mismatches.join("\n"));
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
        let row = catalogue()
            .iter()
            .find(|row| row.title.key() == case.key)
            .unwrap_or_else(|| panic!("missing descriptor: {}", case.key));
        let layout = row.title.layout();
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
