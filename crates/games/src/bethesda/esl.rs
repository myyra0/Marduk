//! Pure TES4 content-flag rule for the supported Bethesda variants.
//!
//! Only the ESL bit (`0x200`) of the TES4 header word is an editable content
//! flag. The rule returns the complete replacement bytes so the caller can
//! publish them through the checked file-edit journal; every byte outside the
//! flag word is preserved.

/// The ESL / light-master bit in the TES4 header flag word.
pub const ESL_FLAG: u32 = 0x200;

/// Local FormIDs at or above this bound are not in the supported light range.
const LIGHT_FORM_ID_LIMIT: u32 = 0x1000;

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
        match key {
            "skyrim_se" | "skyrimvr" | "fallout4" | "fallout4vr" | "enderalse" => {
                Some(Self::SkyrimSe)
            }
            _ => None,
        }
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
    /// The plugin's records or local FormIDs cannot be positively checked as
    /// light-compatible. Full compacted-FormID validation beyond the supported
    /// record parse is not available, so an unproven plugin is never edited.
    EligibilityUnavailable,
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
pub fn edit_flag(
    variant: PluginVariant,
    name: &str,
    bytes: &[u8],
    flag: u32,
    enabled: bool,
) -> FlagEdit {
    let PluginVariant::SkyrimSe = variant;
    if flag != ESL_FLAG {
        return FlagEdit::Skip(FlagSkip::UnsupportedFlag);
    }
    match extension(name).as_str() {
        "esl" => return FlagEdit::Skip(FlagSkip::AlreadyLight),
        "esp" | "esm" => {}
        _ => return FlagEdit::Skip(FlagSkip::NotPlugin),
    }
    let Ok(facts) = crate::skyrim_se::read_plugin_facts(bytes) else {
        return FlagEdit::Skip(FlagSkip::UnreadableHeader);
    };
    if facts.esl == enabled {
        return FlagEdit::Skip(if enabled {
            FlagSkip::AlreadyLight
        } else {
            FlagSkip::AlreadyRegular
        });
    }
    // Clearing only removes the header bit; a light plugin may carry master
    // overrides whose FormIDs are not in the light range.
    if enabled {
        let master_count = facts.masters.len();
        let Ok(form_ids) = crate::skyrim_se::read_local_form_ids(bytes) else {
            return FlagEdit::Skip(FlagSkip::EligibilityUnavailable);
        };
        if !form_ids
            .iter()
            .all(|form_id| local_form_id_in_light_range(*form_id, master_count))
        {
            return FlagEdit::Skip(FlagSkip::EligibilityUnavailable);
        }
    }
    let mut replacement = bytes.to_vec();
    let mut word = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if enabled {
        word |= ESL_FLAG;
    } else {
        word &= !ESL_FLAG;
    }
    replacement[8..12].copy_from_slice(&word.to_le_bytes());
    FlagEdit::Edit { bytes: replacement }
}

/// A record's FormID is a candidate only when it belongs to this plugin.
/// Master overrides index a master below `master_count`; a local object ID must
/// sit in the light range. Anything else cannot be proven eligible.
fn local_form_id_in_light_range(form_id: u32, master_count: usize) -> bool {
    let master_index = (form_id >> 24) as usize;
    if master_index < master_count {
        return true;
    }
    if master_index != master_count {
        return false;
    }
    (0x800..LIGHT_FORM_ID_LIMIT).contains(&(form_id & 0x00FF_FFFF))
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}
