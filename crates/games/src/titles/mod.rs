//! Built-in title registry. Local definition documents have a separate registry.

pub(crate) mod morrowind_openmw;
pub(crate) mod skyrim_se;

use std::sync::LazyLock;

use crate::{GameDefinition, title::Title};

static TITLES: [Title; 2] = [skyrim_se::TITLE, morrowind_openmw::TITLE];

pub(crate) const DEFAULT_GAME_KEY: &str = skyrim_se::TITLE.key();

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

pub(crate) fn registered_definitions() -> &'static [GameDefinition] {
    static COMPATIBILITY: LazyLock<[GameDefinition; TITLES.len()]> =
        LazyLock::new(|| TITLES.map(|title| GameDefinition::from_title(&title)));
    &*COMPATIBILITY
}
