//! P20 descriptor candidates, separate from the live installation catalogue.

use marduk_core::root_identity::GameLayout;

use crate::{
    ArchiveCapability, DeployCapability, GameTarget, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, Title,
    features::bethesda::{ArchiveFormat, OrderSource, PluginText},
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

const fn stub(key: &'static str) -> CatalogueEntry {
    CatalogueEntry {
        title: Title {
            key,
            display_name: key,
            stores: &[],
            layout: GameLayout::nested("Data", &[]),
            installation_target: GameTarget::Windows,
            deploy: DeployCapability::None,
            launch: LaunchCapability::None,
            plugins: PluginCapability::None,
            settings: SettingsCapability::None,
            settings_directory: "",
            saves: SaveCapability::None,
            archives: ArchiveCapability::None,
            tools: &[],
            installers: &[],
        },
        plugin_order: None,
        archive_formats: &[],
    }
}

static CATALOGUE: [CatalogueEntry; 17] = [
    stub("morrowind"),
    stub("oblivion"),
    stub("nehrim"),
    stub("skyrim"),
    stub("enderal"),
    stub("enderalse"),
    CatalogueEntry {
        title: super::skyrim_se::TITLE,
        plugin_order: Some(PluginOrder::PluginsTxt {
            text: PluginText::Starred,
            order: OrderSource::Text,
        }),
        archive_formats: &[ArchiveFormat::Bsa],
    },
    stub("skyrimvr"),
    stub("fallout3"),
    stub("fallout3goty"),
    stub("falloutnv"),
    stub("falloutnc"),
    stub("ttw"),
    stub("fallout4"),
    stub("fallout4vr"),
    stub("fallout76"),
    stub("starfield"),
];

pub fn catalogue() -> &'static [CatalogueEntry] {
    &CATALOGUE
}
