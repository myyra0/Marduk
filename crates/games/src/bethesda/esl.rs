//! Pure TES4 content-flag rule for the supported Bethesda variants.
//!
//! Only the ESL bit (`0x200`) of the TES4 header word is an editable content
//! flag. The rule returns the complete replacement bytes so the caller can
//! publish them through the checked file-edit journal; every byte outside the
//! flag word is preserved.

/// The ESL / light-master bit in the TES4 header flag word.
pub const ESL_FLAG: u32 = 0x200;

/// A title whose TES4 headers this rule understands. A lookalike game key has
/// no variant and never reaches the edit rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginVariant {
    SkyrimSe,
}

impl PluginVariant {
    /// The exact variant a game key binds. Adjacent spellings and unknown keys
    /// are not aliases.
    pub fn for_game_key(key: &str) -> Option<Self> {
        let _ = key;
        None
    }
}

/// Why one batch entry was not edited. A skip is reported, never repaired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlagSkip {
    /// Only [`ESL_FLAG`] is editable; any other requested bit is refused.
    UnsupportedFlag,
    /// The name is not a `.esp` or `.esm` plugin.
    NotPlugin,
    /// The plugin is light already: either `.esl` by extension or `0x200` set.
    AlreadyLight,
    /// The plugin is regular already and no light bit would be cleared.
    AlreadyRegular,
    /// The bytes are not one readable TES4 record.
    UnreadableHeader,
}

/// The result of reviewing one plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlagEdit {
    /// The exact complete replacement bytes.
    Edit {
        bytes: Vec<u8>,
    },
    Skip(FlagSkip),
}

/// Review one flag change. `bytes` is the complete reviewed plugin, not a
/// header fragment; the returned [`FlagEdit::Edit`] carries complete
/// replacement bytes with only the flag word changed.
///
/// Y05 freeze only: the body is not implemented; this signature and the
/// `bethesda_content` cases are the contract the implementation fills.
pub fn edit_flag(
    variant: PluginVariant,
    name: &str,
    bytes: &[u8],
    flag: u32,
    enabled: bool,
) -> FlagEdit {
    let _ = (variant, name, bytes, flag, enabled);
    FlagEdit::Skip(FlagSkip::NotPlugin)
}
