//! Bethesda plugin inventory and ordering for the selected Skyrim SE settings.

mod esl;
mod order;

use marduk_core::ids::MemberId;

use super::{read_plugin_facts, PluginError, PluginFacts};
pub use esl::{edit_flag, FlagEdit, FlagSkip, PluginVariant, ESL_FLAG};
pub use order::{propose_order, validate_order, OrderError, OrderRule};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginSource {
    Vanilla,
    Dlc,
    /// The reviewed loose Data winner, identified by its profile member.
    EligibleMod(MemberId),
    CapturedOutput,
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
                PluginSource::Vanilla
                | PluginSource::Dlc
                | PluginSource::EligibleMod(_)
                | PluginSource::CapturedOutput => Some(read_plugin_facts(input.header)?),
            };
            Ok(InspectedPlugin {
                name: input.name.to_owned(),
                source: input.source,
                facts,
            })
        })
        .collect()
}
