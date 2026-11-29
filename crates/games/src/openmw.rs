//! Pure OpenMW groundcover and configuration rules.
//!
//! Groundcover is a profile classification of eligible plugin names, not a
//! TES4 edit. The profile document stores the selection; the generated config
//! keeps `groundcover=` entries separate from ordinary `content=` entries.
//! Nothing here reads or writes a game install, and no name is activated.

use std::path::PathBuf;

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
        .any(|character| character.is_control() || matches!(character, '/' | '\\' | ':'))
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigPlan {
    pub data_dirs: Vec<PathBuf>,
    pub enabled_content: Vec<String>,
    pub groundcover: GroundcoverSelection,
    pub fallback_archives: Option<Vec<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigRenderError {
    InvalidRequest,
    InvalidDocument,
    UnsupportedTarget,
}

/// Render the managed-line rewrite described in `docs/contracts/m3-openmw-config.md`.
pub fn render_config(_existing: &[u8], _plan: &ConfigPlan) -> Result<Vec<u8>, ConfigRenderError> {
    Err(ConfigRenderError::UnsupportedTarget)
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
    use super::{ConfigPlan, ConfigRenderError, GroundcoverSelection, is_eligible, render_config};

    fn config_plan() -> ConfigPlan {
        ConfigPlan {
            data_dirs: Vec::new(),
            enabled_content: Vec::new(),
            groundcover: GroundcoverSelection::Explicit(Vec::new()),
            fallback_archives: None,
        }
    }

    #[track_caller]
    fn assert_rendered(existing: &[u8], plan: &ConfigPlan, expected: &[u8]) {
        assert_eq!(render_config(existing, plan).as_deref(), Ok(expected));
    }

    #[test]
    fn openmw_config_preserves_unmanaged_lines_and_replaces_managed_block() {
        let plan = ConfigPlan {
            enabled_content: vec!["bLoOdMoOn.esm".into(), "New.esp".into()],
            fallback_archives: Some(vec![
                "tribunal.BSA".into(),
                "First.bsa".into(),
                "Second.bsa".into(),
                "first.BSA".into(),
            ]),
            ..config_plan()
        };
        assert_rendered(
            b"  # data=\"keep me\"\r\n\
              music = custom = spelling  \r\
              \t \r\n\
              \tDaTa = \"old\"\r\n\
              content-extra=preserve\r\n\
              this is not an assignment\r\n\
              CoNTEnT = Old.esp\r\n\
              GroundCover=OldGrass.esp\r\n\
              FALLBACK-ARCHIVE=Old.bsa\r\n\
              \t \r\n\r\n",
            &plan,
            b"  # data=\"keep me\"\n\
              music = custom = spelling  \n\
              \t \n\
              content-extra=preserve\n\
              this is not an assignment\n\
              \n\
              content=Morrowind.esm\n\
              content=Tribunal.esm\n\
              content=Bloodmoon.esm\n\
              content=New.esp\n\
              fallback-archive=Morrowind.bsa\n\
              fallback-archive=Tribunal.bsa\n\
              fallback-archive=Bloodmoon.bsa\n\
              fallback-archive=First.bsa\n\
              fallback-archive=Second.bsa\n",
        );
    }

    #[test]
    fn openmw_config_orders_data_and_quotes_paths() {
        #[cfg(windows)]
        let (first, second) = (r"C:\Game Files\.\Base", r"D:\Mods\Override");
        #[cfg(not(windows))]
        let (first, second) = ("/game files/./base", "/mods/override");
        let mut plan = ConfigPlan {
            data_dirs: vec![first.into(), second.into()],
            ..config_plan()
        };
        assert_rendered(
            b"",
            &plan,
            format!(
                "\ndata=\"{first}\"\ndata=\"{second}\"\n\
                 content=Morrowind.esm\ncontent=Tribunal.esm\ncontent=Bloodmoon.esm\n"
            )
            .as_bytes(),
        );

        for invalid in [
            "not/absolute".to_owned(),
            format!("{first}\"x"),
            format!("{first}\nx"),
            format!("{first}\rx"),
            format!("{first}\0x"),
        ] {
            plan.data_dirs = vec![invalid.into()];
            assert_eq!(
                render_config(b"", &plan),
                Err(ConfigRenderError::InvalidRequest)
            );
        }
        #[cfg(unix)]
        {
            use std::{ffi::OsString, os::unix::ffi::OsStringExt};

            plan.data_dirs = vec![OsString::from_vec(b"/path/\xff".to_vec()).into()];
            assert_eq!(
                render_config(b"", &plan),
                Err(ConfigRenderError::InvalidRequest)
            );
        }
        assert_eq!(
            render_config(b"# \xff", &config_plan()),
            Err(ConfigRenderError::InvalidDocument)
        );
    }

    #[test]
    fn openmw_config_keeps_groundcover_separate_and_excludes_builtin() {
        let mut plan = ConfigPlan {
            enabled_content: [
                "Quest.esp",
                "BUILTIN.OMWSCRIPTS",
                "grass.esp",
                "quest.ESP",
                "morrowind.ESM",
                "NewGrass.omwaddon",
                "Scripts.omwscripts",
                "After.esm",
            ]
            .map(str::to_owned)
            .into(),
            groundcover: GroundcoverSelection::Explicit(
                [
                    "Grass.esp",
                    "GRASS.ESP",
                    "NewGrass.omwaddon",
                    "Disabled.esp",
                    "Morrowind.esm",
                    "Scripts.omwscripts",
                ]
                .map(str::to_owned)
                .into(),
            ),
            ..config_plan()
        };
        assert_rendered(
            b"groundcover=Quest.esp\n",
            &plan,
            b"\n\
              content=Morrowind.esm\n\
              content=Tribunal.esm\n\
              content=Bloodmoon.esm\n\
              content=Quest.esp\n\
              content=Scripts.omwscripts\n\
              content=After.esm\n\
              groundcover=Grass.esp\n\
              groundcover=NewGrass.omwaddon\n",
        );
        plan.enabled_content
            .push("Bad.esp\ncontent=Other.esp".into());
        assert_eq!(
            render_config(b"", &plan),
            Err(ConfigRenderError::InvalidRequest)
        );
    }

    #[test]
    fn openmw_config_inherits_groundcover_and_fallback_when_unspecified() {
        let mut plan = ConfigPlan {
            enabled_content: vec!["OLD GRASS.esp".into(), "Quest.esp".into()],
            groundcover: GroundcoverSelection::Inherited(vec!["NotFromThisConfig.esp".into()]),
            ..config_plan()
        };
        assert_rendered(
            b"\tFallBack-Archive = \"Old.bsa\"  \r\n\
              GroundCover= \"Old Grass.esp\" \r\n\
              groundcover=AlreadyThere.esp\r\n\
              groundcover=old grass.ESP\r\n\
              fallback-archive=Old.bsa\r\n\
              # keep\r\n",
            &plan,
            b"# keep\n\
              \n\
              content=Morrowind.esm\n\
              content=Tribunal.esm\n\
              content=Bloodmoon.esm\n\
              content=Quest.esp\n\
              groundcover= \"Old Grass.esp\" \n\
              groundcover=AlreadyThere.esp\n\
              groundcover=old grass.ESP\n\
              \tFallBack-Archive = \"Old.bsa\"  \n\
              fallback-archive=Old.bsa\n",
        );
        plan.fallback_archives = Some(vec!["Bad.bsa\rfallback-archive=Other.bsa".into()]);
        assert_eq!(
            render_config(b"", &plan),
            Err(ConfigRenderError::InvalidRequest)
        );
    }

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
