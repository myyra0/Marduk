//! Pure OpenMW family policy.
//!
//! Groundcover is a profile classification of eligible plugin names, not a
//! TES4 edit. The profile document stores the selection; the generated config
//! keeps `groundcover=` entries separate from ordinary `content=` entries.
//! Nothing here reads or writes a game install, and no name is activated.

use std::path::PathBuf;

use crate::title::ConfigFormat;

mod family;
pub use family::{
    LaunchPreference, LaunchProgram, UserDataRoots, UserDataSource, Variant, VariantEvidence,
    accepts_bain, data_directory_candidates, preferred_launch_program, user_data_roots,
    variant_candidates,
};

/// The reviewed config document of this format.
pub const CONFIG_FILE: &str = "openmw.cfg";

/// Arguments placed between the picked native program and the bound config
/// directory.
pub const CONFIG_DIRECTORY_ARGS: &[&str] = &["--replace", "config", "--config"];

pub const CONTENT_KEY: &str = "content";
pub const GROUNDCOVER_KEY: &str = "groundcover";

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

/// The managed entries one rendered document carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManagedCounts {
    pub data: usize,
    pub content: usize,
    pub groundcover: usize,
    pub fallback_archives: usize,
}

/// Count the managed entries of one rendered document.
pub fn managed_counts(bytes: &[u8]) -> ManagedCounts {
    let mut counts = ManagedCounts {
        data: 0,
        content: 0,
        groundcover: 0,
        fallback_archives: 0,
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return counts;
    };
    for line in text.split('\n') {
        let Some((key, _)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.eq_ignore_ascii_case("data") {
            counts.data += 1;
        } else if key.eq_ignore_ascii_case(CONTENT_KEY) {
            counts.content += 1;
        } else if key.eq_ignore_ascii_case(GROUNDCOVER_KEY) {
            counts.groundcover += 1;
        } else if key.eq_ignore_ascii_case("fallback-archive") {
            counts.fallback_archives += 1;
        }
    }
    counts
}

/// The exact emitted values under one managed key, in document order.
pub fn emitted_names(bytes: &[u8], key: &str) -> Vec<String> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    text.split('\n')
        .filter_map(|line| line.strip_prefix(key))
        .filter_map(|rest| rest.strip_prefix('='))
        .map(str::to_owned)
        .collect()
}

/// Format-specific projection policy, selected by the title's `ConfigSpec`.
impl ConfigFormat {
    pub fn render(self, existing: &[u8], plan: &ConfigPlan) -> Result<Vec<u8>, ConfigRenderError> {
        match self {
            Self::OpenMw => render_config(existing, plan),
        }
    }

    pub fn parse_selection(self, bytes: &[u8]) -> Result<Vec<String>, GroundcoverError> {
        match self {
            Self::OpenMw => parse_selection(bytes),
        }
    }

    pub const fn content_key(self) -> &'static str {
        match self {
            Self::OpenMw => CONTENT_KEY,
        }
    }

    pub const fn groundcover_key(self) -> &'static str {
        match self {
            Self::OpenMw => GROUNDCOVER_KEY,
        }
    }

    pub fn counts(self, bytes: &[u8]) -> ManagedCounts {
        match self {
            Self::OpenMw => managed_counts(bytes),
        }
    }

    pub fn emitted_names(self, bytes: &[u8]) -> Vec<String> {
        emitted_names(bytes, self.content_key())
    }

    pub fn fallback_archives(self, bytes: &[u8]) -> Vec<String> {
        match self {
            Self::OpenMw => emitted_names(bytes, "fallback-archive"),
        }
    }
}

const VANILLA_BSAS: [&str; 3] = ["Morrowind.bsa", "Tribunal.bsa", "Bloodmoon.bsa"];
const BUILTIN_SCRIPTS: &str = "builtin.omwscripts";

/// Render the managed-line rewrite described in `docs/contracts/m3-openmw-config.md`.
pub fn render_config(existing: &[u8], plan: &ConfigPlan) -> Result<Vec<u8>, ConfigRenderError> {
    let text = std::str::from_utf8(existing).map_err(|_| ConfigRenderError::InvalidDocument)?;
    validate_plan(plan)?;

    let mut unmanaged: Vec<&str> = Vec::new();
    let mut existing_groundcover: Vec<&str> = Vec::new();
    let mut existing_fallback: Vec<&str> = Vec::new();
    for line in lines(text) {
        match managed_key(line) {
            Some("data") => {}
            Some("content") => {}
            Some("groundcover") => existing_groundcover.push(after_equals(line)),
            Some("fallback-archive") => existing_fallback.push(line),
            _ => unmanaged.push(line),
        }
    }
    while unmanaged.last().is_some_and(|line| line.trim().is_empty()) {
        unmanaged.pop();
    }

    let groundcover = match &plan.groundcover {
        GroundcoverSelection::Explicit(names) => names
            .iter()
            .filter(|name| {
                is_eligible(name)
                    && !is_vanilla(name)
                    && plan
                        .enabled_content
                        .iter()
                        .any(|enabled| enabled.eq_ignore_ascii_case(name))
            })
            .fold(Vec::new(), |mut kept: Vec<&String>, name| {
                if !kept.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
                    kept.push(name);
                }
                kept
            }),
        GroundcoverSelection::Inherited(_) => Vec::new(),
    };
    let inherited_values: Vec<&str> = match &plan.groundcover {
        GroundcoverSelection::Explicit(_) => Vec::new(),
        // Quotes stay literal: OpenMW does not treat them as syntax here, so a
        // `groundcover="Old Grass.esp"` value does not name `Old Grass.esp`.
        GroundcoverSelection::Inherited(_) => existing_groundcover
            .iter()
            .map(|value| value.trim())
            .collect(),
    };

    let mut content: Vec<&str> = VANILLA_MASTERS.to_vec();
    for name in &plan.enabled_content {
        if name.eq_ignore_ascii_case(BUILTIN_SCRIPTS) {
            continue;
        }
        let excluded = groundcover.iter().any(|on| on.eq_ignore_ascii_case(name))
            || inherited_values
                .iter()
                .any(|on| on.eq_ignore_ascii_case(name));
        if !excluded && !content.iter().any(|on| on.eq_ignore_ascii_case(name)) {
            content.push(name);
        }
    }

    let fallback: Vec<&str> = match &plan.fallback_archives {
        None => existing_fallback,
        Some(names) => {
            let mut kept: Vec<&str> = VANILLA_BSAS.to_vec();
            for name in names {
                if !kept.iter().any(|seen| seen.eq_ignore_ascii_case(name)) {
                    kept.push(name);
                }
            }
            kept
        }
    };

    let mut output = Vec::new();
    for line in unmanaged {
        output.extend_from_slice(line.as_bytes());
        output.push(b'\n');
    }
    output.push(b'\n');
    for path in &plan.data_dirs {
        let path = path.to_str().ok_or(ConfigRenderError::InvalidRequest)?;
        output.extend_from_slice(b"data=\"");
        // `&` is OpenMW's escape character, so one literal `&` is written as
        // two. Without this a path containing `&` would be read back escaped.
        for byte in path.bytes() {
            if byte == b'&' {
                output.push(b'&');
            }
            output.push(byte);
        }
        output.extend_from_slice(b"\"\n");
    }
    for name in content {
        write_line(&mut output, "content", name);
    }
    match &plan.groundcover {
        GroundcoverSelection::Explicit(_) => {
            for name in groundcover {
                write_line(&mut output, "groundcover", name);
            }
        }
        GroundcoverSelection::Inherited(_) => {
            for value in existing_groundcover {
                write_line(&mut output, "groundcover", value);
            }
        }
    }
    match &plan.fallback_archives {
        None => {
            for line in fallback {
                output.extend_from_slice(line.as_bytes());
                output.push(b'\n');
            }
        }
        Some(_) => {
            for name in fallback {
                write_line(&mut output, "fallback-archive", name);
            }
        }
    }
    Ok(output)
}

fn validate_plan(plan: &ConfigPlan) -> Result<(), ConfigRenderError> {
    for path in &plan.data_dirs {
        if !path.is_absolute() {
            return Err(ConfigRenderError::InvalidRequest);
        }
        let Some(path) = path.to_str() else {
            return Err(ConfigRenderError::InvalidRequest);
        };
        if path
            .bytes()
            .any(|byte| matches!(byte, b'"' | b'\r' | b'\n' | 0))
        {
            return Err(ConfigRenderError::InvalidRequest);
        }
    }
    // A caller-supplied name is one whole name: empty or edge-whitespace
    // spelling is refused rather than normalized, and it may not add a line.
    let invalid_name = |name: &String| {
        name.is_empty()
            || name.trim() != name
            || name.bytes().any(|byte| matches!(byte, b'\r' | b'\n' | 0))
    };
    let explicit_groundcover = match &plan.groundcover {
        GroundcoverSelection::Explicit(names) => names.as_slice(),
        GroundcoverSelection::Inherited(_) => &[],
    };
    if plan.enabled_content.iter().any(invalid_name)
        || explicit_groundcover.iter().any(invalid_name)
        || plan
            .fallback_archives
            .as_ref()
            .is_some_and(|names| names.iter().any(invalid_name))
    {
        return Err(ConfigRenderError::InvalidRequest);
    }
    Ok(())
}

/// Lines split after CRLF and lone CR are normalized to LF. A trailing
/// terminator does not invent a final line.
fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\n' => {
                lines.push(&text[start..index]);
                index += 1;
                start = index;
            }
            b'\r' => {
                lines.push(&text[start..index]);
                index += if bytes.get(index + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = index;
            }
            _ => index += 1,
        }
    }
    if start < bytes.len() {
        lines.push(&text[start..]);
    }
    lines
}

fn managed_key(line: &str) -> Option<&str> {
    let (key, _) = line.split_once('=')?;
    let key = key.trim();
    ["data", "content", "groundcover", "fallback-archive"]
        .into_iter()
        .find(|managed| key.eq_ignore_ascii_case(managed))
}

fn after_equals(line: &str) -> &str {
    line.split_once('=').map_or("", |(_, value)| value)
}

fn write_line(output: &mut Vec<u8>, key: &str, value: &str) {
    output.extend_from_slice(key.as_bytes());
    output.push(b'=');
    output.extend_from_slice(value.as_bytes());
    output.push(b'\n');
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
    fn openmw_config_escapes_ampersands_in_data_paths() {
        #[cfg(windows)]
        let base = std::path::PathBuf::from(r"C:\mods");
        #[cfg(not(windows))]
        let base = std::path::PathBuf::from("/mods");
        let path = base.join("Mods & Tools");
        let plan = ConfigPlan {
            data_dirs: vec![path.clone()],
            ..config_plan()
        };
        let spelling = path.to_str().unwrap();
        assert_rendered(
            b"",
            &plan,
            format!(
                "\ndata=\"{}\"\n\
                 content=Morrowind.esm\ncontent=Tribunal.esm\ncontent=Bloodmoon.esm\n",
                spelling.replace('&', "&&")
            )
            .as_bytes(),
        );
        // One literal `&` is written as two; the unescaped spelling would be
        // read back as an escape sequence by OpenMW.
        let rendered = String::from_utf8(render_config(b"", &plan).unwrap()).unwrap();
        assert!(rendered.contains(&format!("data=\"{}\"", spelling.replace('&', "&&"))));
        assert_ne!(spelling.replace('&', "&&"), spelling);
        assert!(!rendered.contains(&format!("data=\"{spelling}\"")));
    }

    #[test]
    fn openmw_config_refuses_empty_or_padded_caller_names() {
        let padded = ["", " Padded.esp", "Padded.esp ", "\tPadded.esp"];
        for name in padded {
            let plans = [
                ConfigPlan {
                    enabled_content: vec![name.into()],
                    ..config_plan()
                },
                ConfigPlan {
                    groundcover: GroundcoverSelection::Explicit(vec![name.into()]),
                    ..config_plan()
                },
                ConfigPlan {
                    fallback_archives: Some(vec![name.into()]),
                    ..config_plan()
                },
            ];
            for plan in plans {
                assert_eq!(
                    render_config(b"", &plan),
                    Err(ConfigRenderError::InvalidRequest),
                    "{name:?}"
                );
            }
        }
    }

    #[test]
    fn openmw_config_inherited_groundcover_quotes_stay_literal() {
        let plan = ConfigPlan {
            enabled_content: vec!["Old Grass.esp".into()],
            groundcover: GroundcoverSelection::Inherited(Vec::new()),
            ..config_plan()
        };
        // The quoted inherited value is not the plugin name, so the ordinary
        // content line survives; an unquoted spelling still suppresses it
        // case-insensitively.
        assert_rendered(
            b"groundcover=\"Old Grass.esp\"\n",
            &plan,
            b"\n\
              content=Morrowind.esm\n\
              content=Tribunal.esm\n\
              content=Bloodmoon.esm\n\
              content=Old Grass.esp\n\
              groundcover=\"Old Grass.esp\"\n",
        );
        assert_rendered(
            b"groundcover=old grass.ESP\n",
            &plan,
            b"\n\
              content=Morrowind.esm\n\
              content=Tribunal.esm\n\
              content=Bloodmoon.esm\n\
              groundcover=old grass.ESP\n",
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
