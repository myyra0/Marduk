//! Built-in title registry. Local definition documents have a separate registry.

pub mod bethesda;
pub(crate) mod morrowind_openmw;
pub(crate) mod skyrim_se;

#[cfg(test)]
mod catalogue_tests;

#[cfg(test)]
const CATALOGUE_SOURCES: &[(&str, &str)] = &[
    (
        "00-skyrim-se.json",
        include_str!("../../catalogue/00-skyrim-se.json"),
    ),
    (
        "01-openmw.json",
        include_str!("../../catalogue/01-openmw.json"),
    ),
    (
        "02-bethesda.json",
        include_str!("../../catalogue/02-bethesda.json"),
    ),
];

use marduk_core::root_identity::{DataRoot, MarkerRoot};
use sha2::{Digest, Sha256};

use crate::title::{
    DeployCapability, GameTarget, LaunchCapability, PluginCapability, SaveCapability,
    SettingsCapability, Title,
};

static TITLES: [Title; 18] = [
    skyrim_se::TITLE,
    morrowind_openmw::TITLE,
    bethesda::MORROWIND,
    bethesda::OBLIVION,
    bethesda::NEHRIM,
    bethesda::SKYRIM,
    bethesda::ENDERAL,
    bethesda::ENDERALSE,
    bethesda::SKYRIMVR,
    bethesda::FALLOUT3,
    bethesda::FALLOUT3GOTY,
    bethesda::FALLOUTNV,
    bethesda::FALLOUTNC,
    bethesda::TTW,
    bethesda::FALLOUT4,
    bethesda::FALLOUT4VR,
    bethesda::FALLOUT76,
    bethesda::STARFIELD,
];

pub(crate) const DEFAULT_GAME_KEY: &str = skyrim_se::TITLE.key();

/// The reviewed OpenMW route the desktop scope names.
pub const MORROWIND_OPENMW_KEY: &str = morrowind_openmw::TITLE.key();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownTitle;

pub fn registered_titles() -> &'static [Title] {
    &TITLES
}

pub fn title(key: &str) -> Result<&'static Title, UnknownTitle> {
    registered_titles()
        .iter()
        .find(|title| title.key() == key)
        .ok_or(UnknownTitle)
}

#[cfg(test)]
fn load_catalogue(_sources: &[(&str, &str)]) -> Result<Box<[Title]>, String> {
    Err("built-in JSON catalogue loader is not implemented".into())
}

/// The stable identity digest of one compiled definition.
///
/// It covers the declared identity and every capability a data-only document
/// could otherwise claim, so two bundled titles never share a pin and a changed
/// descriptor is detected as a different definition. The exact bytes are an
/// implementation detail of this build; clients compare them, never interpret
/// them.
pub fn bundled_definition_digest(key: &str) -> Option<[u8; 32]> {
    let title = title(key).ok()?;
    let mut hasher = Sha256::new();
    hasher.update(b"marduk.bundled-definition.v1\0");
    field(&mut hasher, title.key());
    field(&mut hasher, title.display_name());
    match title.layout().data {
        DataRoot::Install => field(&mut hasher, "data:install"),
        DataRoot::Child(name) => field(&mut hasher, &format!("data:child:{name}")),
        DataRoot::Alternatives(names) => {
            for name in names {
                field(&mut hasher, &format!("data:any:{name}"));
            }
        }
    }
    for group in title.layout().markers {
        field(
            &mut hasher,
            match group.root {
                MarkerRoot::Install => "marker:install",
                MarkerRoot::Data => "marker:data",
            },
        );
        for name in group.any_of {
            field(&mut hasher, name);
        }
    }
    field(
        &mut hasher,
        match title.installation_target() {
            GameTarget::Native => "target:native",
            GameTarget::Windows => "target:windows",
        },
    );
    field(
        &mut hasher,
        match title.deploy() {
            DeployCapability::Files => "deploy:files",
            DeployCapability::Config(_) => "deploy:config",
            DeployCapability::None => "deploy:none",
        },
    );
    match title.launch() {
        LaunchCapability::InRoot(program) => field(&mut hasher, &format!("launch:root:{program}")),
        LaunchCapability::ExternalProgram(spec) => {
            for argument in spec.config_arguments() {
                field(&mut hasher, &format!("launch:external:{argument}"));
            }
        }
        LaunchCapability::None => field(&mut hasher, "launch:none"),
    }
    match title.plugins() {
        PluginCapability::PluginsTxt(lane) => {
            field(&mut hasher, "plugins:txt");
            field(
                &mut hasher,
                match lane.text {
                    crate::features::bethesda::PluginText::ActiveOnly => "plugins:active",
                    crate::features::bethesda::PluginText::Starred => "plugins:starred",
                },
            );
            field(
                &mut hasher,
                match lane.order {
                    crate::features::bethesda::OrderSource::Text => "order:text",
                    crate::features::bethesda::OrderSource::Timestamps => "order:timestamps",
                    crate::features::bethesda::OrderSource::TextUnlessTestFiles => {
                        "order:text-unless-test-files"
                    }
                },
            );
        }
        PluginCapability::ContentList(spec) => {
            field(&mut hasher, "plugins:content");
            field(&mut hasher, spec.content_key());
            field(&mut hasher, spec.groundcover_key());
        }
        PluginCapability::None => field(&mut hasher, "plugins:none"),
    }
    match title.settings() {
        SettingsCapability::Ini(names) => {
            field(&mut hasher, "settings:ini");
            for name in names {
                field(&mut hasher, name);
            }
        }
        SettingsCapability::InRoot(names) => {
            field(&mut hasher, "settings:in-root");
            for name in names {
                field(&mut hasher, name);
            }
        }
        SettingsCapability::ConfigFile(spec) => {
            field(&mut hasher, &format!("settings:file:{}", spec.filename()));
        }
        SettingsCapability::None => field(&mut hasher, "settings:none"),
    }
    field(&mut hasher, title.settings_directory());
    match title.saves() {
        SaveCapability::Documents(roots) | SaveCapability::GameRelative(roots) => {
            field(&mut hasher, "saves");
            for root in roots {
                field(&mut hasher, &format!("{root:?}"));
            }
        }
        SaveCapability::None => field(&mut hasher, "saves:none"),
    }
    field(&mut hasher, &format!("archives:{:?}", title.archives()));
    for tool in title.tools() {
        field(&mut hasher, &format!("tool:{tool:?}"));
    }
    for installer in title.installers() {
        field(&mut hasher, &format!("installer:{installer:?}"));
    }
    Some(hasher.finalize().into())
}

fn field(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_le_bytes());
    hasher.update(value.as_bytes());
}
