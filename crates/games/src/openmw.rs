//! Pure OpenMW groundcover rules.
//!
//! Groundcover is a profile classification of eligible plugin names, not a
//! TES4 edit. The profile document stores the selection; the generated config
//! keeps `groundcover=` entries separate from ordinary `content=` entries.
//! Nothing here reads or writes a game install, and no name is activated.

/// Plugin extensions OpenMW admits as groundcover. `.omwscripts` is content,
/// not groundcover, and is never classified.
pub const GROUNDCOVER_EXTENSIONS: [&str; 3] = ["esp", "esm", "omwaddon"];

/// OpenMW's base masters. They always load as ordinary content and are never
/// emitted as groundcover.
pub const VANILLA_MASTERS: [&str; 3] = ["Morrowind.esm", "Tribunal.esm", "Bloodmoon.esm"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroundcoverError {
    /// The name is not a `.esp`, `.esm` or `.omwaddon` plugin.
    IneligibleName,
    /// The profile document is not UTF-8 or carries an unusable name.
    InvalidDocument,
}

/// Whether one name may be classified as groundcover.
pub fn is_eligible(name: &str) -> bool {
    let _ = name;
    false
}

/// Add (`classified`) or remove names from the current selection.
///
/// The result keeps the current order, is case-insensitively deduplicated and
/// refuses an ineligible name instead of dropping it. An empty result is an
/// explicit empty selection; it is not the inherited state.
///
/// Y05 freeze only: the body is not implemented; this signature and
/// `m3_content_edits` are the contract the implementation fills.
pub fn classify(
    current: &[String],
    names: &[String],
    classified: bool,
) -> Result<Vec<String>, GroundcoverError> {
    let _ = (current, names, classified);
    Err(GroundcoverError::IneligibleName)
}

/// A profile selection: an explicit document (including an explicit empty one)
/// or the inherited state where the config's existing entries apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroundcoverSelection {
    Inherited(Vec<String>),
    Explicit(Vec<String>),
}

/// The managed `content=` and `groundcover=` lines of one generated config.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GeneratedConfig {
    pub content: Vec<String>,
    pub groundcover: Vec<String>,
    /// The exact managed lines: every `content=` line first, then every
    /// `groundcover=` line, LF endings and one trailing newline per line.
    pub bytes: Vec<u8>,
}

/// Generate the managed content/groundcover block. `enabled` is the reviewed
/// enabled plugin order. An explicit selection contributes only enabled,
/// eligible, non-vanilla names; inherited entries keep their spelling and order
/// but are still never duplicated into `content=`.
///
/// `data=` and `fallback-archive=` belong to the scoped game-config writer, not
/// this rule.
///
/// Y05 freeze only: the body is not implemented; this signature and
/// `m3_content_edits` are the contract the implementation fills.
pub fn generate_config(enabled: &[String], selection: &GroundcoverSelection) -> GeneratedConfig {
    let _ = (enabled, selection);
    GeneratedConfig::default()
}

/// Parse a profile groundcover document. One eligible name per line; an empty
/// document is an explicit empty selection, while an absent document is the
/// caller's inherited state.
///
/// Y05 freeze only: the body is not implemented; this signature and
/// `m3_content_edits` are the contract the implementation fills.
pub fn parse_selection(bytes: &[u8]) -> Result<Vec<String>, GroundcoverError> {
    let _ = bytes;
    Err(GroundcoverError::InvalidDocument)
}

/// Render a profile groundcover document: one name per line, LF endings and one
/// trailing newline per line. An explicit empty selection renders no bytes.
///
/// Y05 freeze only: the body is not implemented; this signature and
/// `m3_content_edits` are the contract the implementation fills.
pub fn render_selection(names: &[String]) -> Vec<u8> {
    let _ = names;
    Vec::new()
}
