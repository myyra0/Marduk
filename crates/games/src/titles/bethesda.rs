//! P20 descriptor candidates, separate from the live installation catalogue.

use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

use crate::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, StoreSpec, Title,
    features::bethesda::{ArchiveFormat, OrderSource, PluginText},
    saves::SaveRoot,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginOrder {
    IniGameFiles,
    PluginsTxt {
        text: PluginText,
        order: OrderSource,
    },
}

pub struct CatalogueEntry {
    pub title: Title,
    pub plugin_order: Option<PluginOrder>,
    pub archive_formats: &'static [ArchiveFormat],
}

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
const INI_GAME_FILES: Option<PluginOrder> = Some(PluginOrder::IniGameFiles);

const ESS: &[&str] = &["ess"];
const FOS: &[&str] = &["fos"];
const SFS: &[&str] = &["sfs"];

const FO_INIS: &[&str] = &["Fallout.ini", "FalloutPrefs.ini", "FalloutCustom.ini"];
const FO4_INIS: &[&str] = &["Fallout4.ini", "Fallout4Prefs.ini", "Fallout4Custom.ini"];
const SKYRIM_LE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini"];
const OBLIVION_INIS: &[&str] = &["Oblivion.ini", "OblivionPrefs.ini"];
const ENDERAL_INIS: &[&str] = &["Enderal.ini", "EnderalPrefs.ini"];
const ENDERAL_MASTER: &str = "Enderal - Forgotten Stories.esm";

const fn data(any_of: &'static [&'static str]) -> MarkerGroup {
    MarkerGroup {
        root: MarkerRoot::Data,
        any_of,
    }
}

const fn save(relative: &'static str, extensions: &'static [&'static str]) -> SaveRoot {
    match SaveRoot::new(relative, extensions) {
        Ok(value) => value,
        Err(_) => panic!("invalid catalogue save root"),
    }
}

const fn title(
    key: &'static str,
    display_name: &'static str,
    stores: &'static [StoreSpec],
    layout: GameLayout,
    deploy: DeployCapability,
    launch: LaunchCapability,
    plugins: PluginCapability,
    settings: SettingsCapability,
    settings_directory: &'static str,
    saves: SaveCapability,
    archives: ArchiveCapability,
) -> Title {
    Title {
        key,
        display_name,
        stores,
        layout,
        installation_target: GameTarget::Windows,
        deploy,
        launch,
        plugins,
        settings,
        settings_directory,
        saves,
        archives,
        tools: &[],
        installers: &[],
    }
}

const MORROWIND: Title = title(
    "morrowind",
    "Morrowind",
    &[StoreSpec::Steam(22320), StoreSpec::Manual],
    GameLayout::nested(
        "Data Files",
        &[
            MarkerGroup::install(&["Morrowind.exe"]),
            data(&["Morrowind.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Morrowind.exe"),
    PluginCapability::None,
    SettingsCapability::Ini(&["Morrowind.ini"]),
    "",
    SaveCapability::GameRelative(&[save("Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const OBLIVION: Title = title(
    "oblivion",
    "Oblivion",
    &[StoreSpec::Steam(22330), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Oblivion.exe"]),
            data(&["Oblivion.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Oblivion.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(OBLIVION_INIS),
    "Oblivion",
    SaveCapability::Documents(&[save("My Games/Oblivion/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const NEHRIM: Title = title(
    "nehrim",
    "Nehrim: At Fate's Edge",
    &[StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Oblivion.exe"]),
            MarkerGroup::install(&["NehrimLauncher.exe"]),
            data(&["Nehrim.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("NehrimLauncher.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(OBLIVION_INIS),
    "Nehrim",
    SaveCapability::Documents(&[save("My Games/Nehrim/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const SKYRIM: Title = title(
    "skyrim",
    "Skyrim",
    &[StoreSpec::Steam(72850), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[MarkerGroup::install(&["TESV.exe"]), data(&["Skyrim.esm"])],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("TESV.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(SKYRIM_LE_INIS),
    "Skyrim",
    SaveCapability::Documents(&[save("My Games/Skyrim/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const ENDERAL: Title = title(
    "enderal",
    "Enderal",
    &[StoreSpec::Steam(933480), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Enderal Launcher.exe"]),
            MarkerGroup::install(&["skse_loader.exe"]),
            data(&[ENDERAL_MASTER]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Enderal Launcher.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(ENDERAL_INIS),
    "Enderal",
    SaveCapability::Documents(&[save("My Games/Enderal/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const ENDERALSE: Title = title(
    "enderalse",
    "Enderal Special Edition",
    &[StoreSpec::Steam(976620), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Enderal Launcher.exe"]),
            MarkerGroup::install(&["skse64_loader.exe"]),
            data(&[ENDERAL_MASTER]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Enderal Launcher.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(ENDERAL_INIS),
    "Enderal Special Edition",
    SaveCapability::Documents(&[
        save("My Games/Enderal Special Edition/Saves", ESS),
        save("My Games/Enderal Special Edition GOG/Saves", ESS),
    ]),
    ArchiveCapability::Bsa,
);

const SKYRIMVR: Title = title(
    "skyrimvr",
    "Skyrim VR",
    &[StoreSpec::Steam(611670), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["SkyrimVR.exe"]),
            data(&["SkyrimVR.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("SkyrimVR.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(&["SkyrimVR.ini", "SkyrimPrefs.ini"]),
    "Skyrim VR",
    SaveCapability::Documents(&[save("My Games/Skyrim VR/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

const FALLOUT3: Title = title(
    "fallout3",
    "Fallout 3",
    &[StoreSpec::Steam(22300)],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Fallout3.exe"]),
            MarkerGroup::install(&["Fallout3Launcher.exe"]),
            data(&["Fallout3.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Fallout3Launcher.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO_INIS),
    "Fallout3",
    SaveCapability::Documents(&[save("My Games/Fallout3/Saves", FOS)]),
    ArchiveCapability::Bsa,
);

const FALLOUT3GOTY: Title = title(
    "fallout3goty",
    "Fallout 3 GOTY",
    &[StoreSpec::Steam(22370), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Fallout3.exe"]),
            MarkerGroup::install(&[
                "Fallout3Launcher.exe",
                "FalloutLauncher.exe",
                "FalloutLauncherEpic.exe",
            ]),
            data(&["Fallout3.esm"]),
            data(&["Anchorage.esm"]),
            data(&["ThePitt.esm"]),
            data(&["BrokenSteel.esm"]),
            data(&["PointLookout.esm"]),
            data(&["Zeta.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Fallout3.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO_INIS),
    "Fallout3",
    SaveCapability::Documents(&[
        save("My Games/Fallout3/Saves", FOS),
        save("My Games/Fallout3 GOG/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

const FALLOUTNV: Title = title(
    "falloutnv",
    "Fallout: New Vegas",
    &[
        StoreSpec::Steam(22380),
        StoreSpec::Steam(22490),
        StoreSpec::Manual,
    ],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["FalloutNV.exe"]),
            data(&["FalloutNV.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("FalloutNV.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO_INIS),
    "FalloutNV",
    SaveCapability::Documents(&[
        save("My Games/FalloutNV/Saves", FOS),
        save("My Games/FalloutNV GOG/Saves", FOS),
        save("My Games/FalloutNV_Epic/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

const FALLOUTNC: Title = title(
    "falloutnc",
    "Fallout: New California",
    &[StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["FalloutNV.exe"]),
            data(&["FalloutNV.esm"]),
            data(&["NewCalifornia.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("FalloutNV.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO_INIS),
    "FalloutNV GOG",
    SaveCapability::Documents(&[save("My Games/FalloutNV GOG/Saves", FOS)]),
    ArchiveCapability::Bsa,
);

const TTW: Title = title(
    "ttw",
    "Tale of Two Wastelands",
    &[StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["FalloutNV.exe"]),
            data(&["FalloutNV.esm"]),
            data(&["TaleOfTwoWastelands.esm"]),
            data(&["Fallout3.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("FalloutNV.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO_INIS),
    "FalloutNV",
    SaveCapability::Documents(&[
        save("My Games/FalloutNV/Saves", FOS),
        save("My Games/FalloutNV GOG/Saves", FOS),
        save("My Games/FalloutNV_Epic/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

const FALLOUT4: Title = title(
    "fallout4",
    "Fallout 4",
    &[StoreSpec::Steam(377160), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Fallout4.exe"]),
            data(&["Fallout4.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Fallout4.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO4_INIS),
    "Fallout4",
    SaveCapability::Documents(&[
        save("My Games/Fallout4/Saves", FOS),
        save("My Games/Fallout4 GOG/Saves", FOS),
    ]),
    ArchiveCapability::BsaBa2,
);

const FALLOUT4VR: Title = title(
    "fallout4vr",
    "Fallout 4 VR",
    &[StoreSpec::Steam(611660), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Fallout4VR.exe"]),
            data(&["Fallout4.esm"]),
            data(&["Fallout4_VR.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Fallout4VR.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(FO4_INIS),
    "Fallout4VR",
    SaveCapability::Documents(&[save("My Games/Fallout4VR/Saves", FOS)]),
    ArchiveCapability::BsaBa2,
);

const FALLOUT76: Title = title(
    "fallout76",
    "Fallout 76",
    &[StoreSpec::Steam(1151340), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Fallout76.exe"]),
            data(&["SeventySix.esm"]),
        ],
    ),
    DeployCapability::None,
    LaunchCapability::None,
    PluginCapability::None,
    SettingsCapability::Ini(&["Fallout76.ini", "Fallout76Prefs.ini", "Fallout76Custom.ini"]),
    "Fallout 76",
    SaveCapability::None,
    ArchiveCapability::BsaBa2,
);

const STARFIELD: Title = title(
    "starfield",
    "Starfield",
    &[StoreSpec::Steam(1716740), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[
            MarkerGroup::install(&["Starfield.exe"]),
            data(&["Starfield.esm"]),
        ],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("Starfield.exe"),
    PluginCapability::PluginsTxt,
    SettingsCapability::Ini(&["Starfield.ini", "StarfieldPrefs.ini", "StarfieldCustom.ini"]),
    "Starfield",
    SaveCapability::Documents(&[save("My Games/Starfield/Saves", SFS)]),
    ArchiveCapability::BsaBa2,
);

static CATALOGUE: [CatalogueEntry; 17] = [
    CatalogueEntry {
        title: MORROWIND,
        plugin_order: INI_GAME_FILES,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: OBLIVION,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: NEHRIM,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: SKYRIM,
        plugin_order: PLAIN,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: ENDERAL,
        plugin_order: PLAIN,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: ENDERALSE,
        plugin_order: STARRED,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: super::skyrim_se::TITLE,
        plugin_order: STARRED,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: SKYRIMVR,
        plugin_order: STARRED,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT3,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT3GOTY,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUTNV,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUTNC,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: TTW,
        plugin_order: CLASSIC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT4,
        plugin_order: TEST_FILES,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: FALLOUT4VR,
        plugin_order: TEST_FILES,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: FALLOUT76,
        plugin_order: None,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: STARFIELD,
        plugin_order: STARRED,
        archive_formats: &[ArchiveFormat::Ba2],
    },
];

pub fn catalogue() -> &'static [CatalogueEntry] {
    &CATALOGUE
}
