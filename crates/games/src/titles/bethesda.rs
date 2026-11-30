//! P20 descriptor candidates, separate from the live installation catalogue.

use marduk_core::root_identity::{GameLayout, MarkerGroup, MarkerRoot};

use crate::{
    ArchiveCapability, BethesdaPlugin, DeployCapability, GameTarget, LaunchCapability,
    PluginCapability, SaveCapability, SettingsCapability, StoreSpec, Title,
    features::bethesda::{ArchiveFormat, OrderSource, PluginText},
    saves::SaveRoot,
};

pub struct CatalogueEntry {
    pub title: Title,
    pub archive_formats: &'static [ArchiveFormat],
}

const CLASSIC_LANE: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::ActiveOnly,
    OrderSource::Timestamps,
));
const PLAIN_LANE: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::ActiveOnly,
    OrderSource::Text,
));
const STARRED_LANE: PluginCapability =
    PluginCapability::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text));
const TEST_FILES_LANE: PluginCapability = PluginCapability::PluginsTxt(BethesdaPlugin::new(
    PluginText::Starred,
    OrderSource::TextUnlessTestFiles,
));

const ESS: &[&str] = &["ess"];
const FOS: &[&str] = &["fos"];
const SFS: &[&str] = &["sfs"];

const FO_INIS: &[&str] = &["Fallout.ini", "FalloutPrefs.ini", "FalloutCustom.ini"];
const FO4_INIS: &[&str] = &["Fallout4.ini", "Fallout4Prefs.ini", "Fallout4Custom.ini"];
const SKYRIM_LE_INIS: &[&str] = &["Skyrim.ini", "SkyrimPrefs.ini"];
const SKYRIM_VR_INIS: &[&str] = &["SkyrimVR.ini", "SkyrimPrefs.ini"];
const OBLIVION_INIS: &[&str] = &["Oblivion.ini", "OblivionPrefs.ini"];
const MORROWIND_INIS: &[&str] = &["Morrowind.ini"];
const STARFIELD_INIS: &[&str] = &["StarfieldPrefs.ini", "StarfieldCustom.ini"];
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

#[allow(clippy::too_many_arguments)]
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

pub(super) const MORROWIND: Title = title(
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
    LaunchCapability::None,
    // TES3 `[Game Files]` activation is not implemented; the catalogue keeps
    // the source note only.
    PluginCapability::None,
    SettingsCapability::InRoot(MORROWIND_INIS),
    "",
    SaveCapability::GameRelative(&[save("Saves", ESS)]),
    // TES3 BSA is not the admitted v104/v105 reader input; source format only.
    ArchiveCapability::None,
);

pub(super) const OBLIVION: Title = title(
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
    CLASSIC_LANE,
    SettingsCapability::Ini(OBLIVION_INIS),
    "Oblivion",
    SaveCapability::Documents(&[
        save("My Games/Oblivion/Saves", ESS),
        save("My Games/Oblivion GOG/Saves", ESS),
    ]),
    // v103 BSA is outside the admitted reader; source metadata only.
    ArchiveCapability::None,
);

pub(super) const NEHRIM: Title = title(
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
    LaunchCapability::None,
    CLASSIC_LANE,
    SettingsCapability::Ini(OBLIVION_INIS),
    "Nehrim",
    SaveCapability::Documents(&[save("My Games/Nehrim/Saves", ESS)]),
    ArchiveCapability::None,
);

pub(super) const SKYRIM: Title = title(
    "skyrim",
    "Skyrim",
    &[StoreSpec::Steam(72850), StoreSpec::Manual],
    GameLayout::nested(
        "Data",
        &[MarkerGroup::install(&["TESV.exe"]), data(&["Skyrim.esm"])],
    ),
    DeployCapability::Files,
    LaunchCapability::InRoot("TESV.exe"),
    PLAIN_LANE,
    SettingsCapability::Ini(SKYRIM_LE_INIS),
    "Skyrim",
    SaveCapability::Documents(&[
        save("My Games/Skyrim/Saves", ESS),
        save("My Games/Skyrim GOG/Saves", ESS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const ENDERAL: Title = title(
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
    PLAIN_LANE,
    // The live resolver uses one leaf for both roots, but classic Enderal's
    // LocalAppData leaf is `enderal` and its Documents leaf is `Enderal`.
    // Settings stay off until the two leaves are modelled.
    SettingsCapability::None,
    "",
    SaveCapability::Documents(&[
        save("My Games/Enderal/Saves", ESS),
        save("My Games/Enderal GOG/Saves", ESS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const ENDERALSE: Title = title(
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
    STARRED_LANE,
    // Same two-leaf case split as classic Enderal; no live settings route.
    SettingsCapability::None,
    "",
    SaveCapability::Documents(&[
        save("My Games/Enderal Special Edition/Saves", ESS),
        save("My Games/Enderal Special Edition GOG/Saves", ESS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const SKYRIMVR: Title = title(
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
    STARRED_LANE,
    SettingsCapability::Ini(SKYRIM_VR_INIS),
    "Skyrim VR",
    SaveCapability::Documents(&[save("My Games/Skyrim VR/Saves", ESS)]),
    ArchiveCapability::Bsa,
);

pub(super) const FALLOUT3: Title = title(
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
    CLASSIC_LANE,
    SettingsCapability::Ini(FO_INIS),
    "Fallout3",
    SaveCapability::Documents(&[
        save("My Games/Fallout3/Saves", FOS),
        save("My Games/Fallout3 GOG/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const FALLOUT3GOTY: Title = title(
    "fallout3goty",
    "Fallout 3 GOTY",
    &[StoreSpec::Steam(22370)],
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
    CLASSIC_LANE,
    SettingsCapability::Ini(FO_INIS),
    "Fallout3",
    SaveCapability::Documents(&[
        save("My Games/Fallout3/Saves", FOS),
        save("My Games/Fallout3 GOG/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const FALLOUTNV: Title = title(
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
    CLASSIC_LANE,
    SettingsCapability::Ini(FO_INIS),
    "FalloutNV",
    SaveCapability::Documents(&[
        save("My Games/FalloutNV/Saves", FOS),
        save("My Games/FalloutNV GOG/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const FALLOUTNC: Title = title(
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
    LaunchCapability::None,
    CLASSIC_LANE,
    SettingsCapability::None,
    "",
    // GOG-only title: no Steam identity, so no Steam save row.
    SaveCapability::Documents(&[save("My Games/FalloutNV GOG/Saves", FOS)]),
    ArchiveCapability::Bsa,
);

pub(super) const TTW: Title = title(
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
    LaunchCapability::None,
    CLASSIC_LANE,
    SettingsCapability::None,
    "",
    SaveCapability::Documents(&[
        save("My Games/FalloutNV/Saves", FOS),
        save("My Games/FalloutNV GOG/Saves", FOS),
    ]),
    ArchiveCapability::Bsa,
);

pub(super) const FALLOUT4: Title = title(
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
    TEST_FILES_LANE,
    SettingsCapability::Ini(FO4_INIS),
    "Fallout4",
    SaveCapability::Documents(&[
        save("My Games/Fallout4/Saves", FOS),
        save("My Games/Fallout4 GOG/Saves", FOS),
    ]),
    ArchiveCapability::Ba2Only,
);

pub(super) const FALLOUT4VR: Title = title(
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
    TEST_FILES_LANE,
    SettingsCapability::Ini(FO4_INIS),
    "Fallout4VR",
    SaveCapability::Documents(&[save("My Games/Fallout4VR/Saves", FOS)]),
    ArchiveCapability::Ba2Only,
);

pub(super) const FALLOUT76: Title = title(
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
    // The online title has no generic loose deployment or managed Play route.
    DeployCapability::None,
    LaunchCapability::None,
    // Researched special case: 76 reads no game-facing plugin list.
    PluginCapability::None,
    SettingsCapability::None,
    "",
    SaveCapability::None,
    ArchiveCapability::None,
);

pub(super) const STARFIELD: Title = title(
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
    // Routed Documents/install Data deployment is not implemented. Play would
    // need a stock route that does not overlay profile winners into Data, so
    // the managed lane stays off until that route exists.
    DeployCapability::None,
    LaunchCapability::None,
    STARRED_LANE,
    SettingsCapability::Ini(STARFIELD_INIS),
    "Starfield",
    SaveCapability::Documents(&[save("My Games/Starfield/Saves", SFS)]),
    ArchiveCapability::None,
);

static CATALOGUE: [CatalogueEntry; 17] = [
    CatalogueEntry {
        title: MORROWIND,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: OBLIVION,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: NEHRIM,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: SKYRIM,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: ENDERAL,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: ENDERALSE,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: super::skyrim_se::TITLE,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: SKYRIMVR,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT3,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT3GOTY,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUTNV,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUTNC,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: TTW,
        archive_formats: &[ArchiveFormat::Bsa],
    },
    CatalogueEntry {
        title: FALLOUT4,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: FALLOUT4VR,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: FALLOUT76,
        archive_formats: &[ArchiveFormat::Ba2],
    },
    CatalogueEntry {
        title: STARFIELD,
        archive_formats: &[ArchiveFormat::Ba2],
    },
];

pub fn catalogue() -> &'static [CatalogueEntry] {
    &CATALOGUE
}
