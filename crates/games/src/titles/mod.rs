//! Built-in title registry. Local definition documents have a separate registry.

pub(crate) mod morrowind_openmw;
pub(crate) mod skyrim_se;

use crate::title::Title;

static TITLES: [Title; 2] = [skyrim_se::TITLE, morrowind_openmw::TITLE];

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
