//! Bethesda plugin inventory and ordering for the selected Skyrim SE settings.

mod esl;
mod order;

use marduk_core::ids::MemberId;

use super::{PluginError, PluginFacts, read_plugin_facts};
pub use esl::{ESL_FLAG, FlagEdit, FlagSkip, PluginVariant, edit_flag};
pub use order::{OrderError, OrderRule, propose_order, validate_order};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginSource {
    Vanilla,
    Dlc,
    /// The reviewed loose Data winner, identified by its profile member.
    EligibleMod(MemberId),
    IneligibleMod(MemberId),
}

pub struct PluginInput<'a> {
    pub name: &'a str,
    pub source: PluginSource,
    pub header: &'a [u8],
}

#[derive(Debug, PartialEq, Eq)]
pub struct InspectedPlugin {
    pub name: String,
    pub source: PluginSource,
    pub facts: Option<PluginFacts>,
}

/// Report every supplied source record. Mounted vanilla and DLC rows and
/// eligible mods carry header facts; an ineligible mod is not a candidate and
/// its header is not read.
pub fn inspect_plugins(inputs: &[PluginInput<'_>]) -> Result<Vec<InspectedPlugin>, PluginError> {
    inputs
        .iter()
        .map(|input| {
            let facts = match input.source {
                PluginSource::IneligibleMod(_) => None,
                PluginSource::Vanilla | PluginSource::Dlc | PluginSource::EligibleMod(_) => {
                    Some(read_plugin_facts(input.header)?)
                }
            };
            Ok(InspectedPlugin {
                name: input.name.to_owned(),
                source: input.source,
                facts,
            })
        })
        .collect()
}
