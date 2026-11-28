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

/// Whether one name may be classified as groundcover. A selection is one
/// plugin name, never a path: separators and control characters are ineligible.
pub fn is_eligible(name: &str) -> bool {
    if name
        .chars()
        .any(|character| character.is_control() || character == '/' || character == '\\')
    {
        return false;
    }
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty()
        && GROUNDCOVER_EXTENSIONS
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
}

fn is_vanilla(name: &str) -> bool {
    VANILLA_MASTERS
        .iter()
        .any(|master| master.eq_ignore_ascii_case(name))
}

/// Add (`classified`) or remove names from the current selection.
///
/// The result keeps the current order, is case-insensitively deduplicated and
/// refuses an ineligible name instead of dropping it. An empty result is an
/// explicit empty selection; it is not the inherited state.
pub fn classify(
    current: &[String],
    names: &[String],
    classified: bool,
) -> Result<Vec<String>, GroundcoverError> {
    if !names.iter().all(|name| is_eligible(name)) {
        return Err(GroundcoverError::IneligibleName);
    }
    let mut result: Vec<String> = Vec::with_capacity(current.len() + names.len());
    for name in current {
        if !result
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            result.push(name.clone());
        }
    }
    if classified {
        for name in names {
            if !result
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(name))
            {
                result.push(name.clone());
            }
        }
    } else {
        result.retain(|existing| !names.iter().any(|name| name.eq_ignore_ascii_case(existing)));
    }
    Ok(result)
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
pub fn generate_config(enabled: &[String], selection: &GroundcoverSelection) -> GeneratedConfig {
    let mut groundcover = Vec::new();
    let candidates = match selection {
        GroundcoverSelection::Explicit(names) => names
            .iter()
            .filter(|name| enabled.iter().any(|on| on.eq_ignore_ascii_case(name)))
            .collect::<Vec<_>>(),
        GroundcoverSelection::Inherited(names) => names.iter().collect(),
    };
    for name in candidates {
        if is_eligible(name)
            && !is_vanilla(name)
            && !groundcover
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(name))
        {
            groundcover.push(name.clone());
        }
    }
    let content = enabled
        .iter()
        .filter(|name| {
            !groundcover
                .iter()
                .any(|entry| entry.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect::<Vec<_>>();
    let mut managed = Vec::new();
    for name in &content {
        managed.extend_from_slice(b"content=");
        managed.extend_from_slice(name.as_bytes());
        managed.push(b'\n');
    }
    for name in &groundcover {
        managed.extend_from_slice(b"groundcover=");
        managed.extend_from_slice(name.as_bytes());
        managed.push(b'\n');
    }
    GeneratedConfig {
        content,
        groundcover,
        bytes: managed,
    }
}

/// Parse a profile groundcover document. One eligible name per line; an empty
/// document is an explicit empty selection, while an absent document is the
/// caller's inherited state.
pub fn parse_selection(bytes: &[u8]) -> Result<Vec<String>, GroundcoverError> {
    let text = std::str::from_utf8(bytes).map_err(|_| GroundcoverError::InvalidDocument)?;
    let mut names: Vec<String> = Vec::new();
    for line in text.lines() {
        let name = line.trim();
        if name.is_empty() {
            continue;
        }
        if !is_eligible(name) {
            return Err(GroundcoverError::InvalidDocument);
        }
        if !names
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(name))
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// Render a profile groundcover document: one name per line, LF endings and one
/// trailing newline per line. An explicit empty selection renders no bytes.
pub fn render_selection(names: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for name in names {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(b'\n');
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::is_eligible;

    #[test]
    fn eligible_names_are_one_plugin_name_without_separators() {
        for name in ["Grass.esp", "Trees.esm", "Rocks.omwaddon", "grass.ESP"] {
            assert!(is_eligible(name), "{name} is an eligible plugin name");
        }
        for name in [
            "Scripts.omwscripts",
            "Grass.esp/Other.esp",
            "Grass\\Other.esp",
            "C:\\Grass.esp",
            "Grass:Stream.esp",
            "Grass\n.esp",
            "Grass\t.esp",
            "Grass\u{7f}.esp",
            ".esp",
        ] {
            assert!(!is_eligible(name), "{name:?} must not be eligible");
        }
    }
}
