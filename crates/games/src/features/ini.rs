//! INI settings inputs declared by a title.

use crate::SettingsCapability;

pub fn files(capability: SettingsCapability) -> Option<&'static [&'static str]> {
    match capability {
        SettingsCapability::Ini(files) | SettingsCapability::InRoot(files) => Some(files),
        SettingsCapability::ConfigFile(_) | SettingsCapability::None => None,
    }
}
