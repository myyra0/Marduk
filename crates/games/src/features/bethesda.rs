//! Games-owned Bethesda policy; scoped reads and checked publication are caller responsibilities.

use std::collections::BTreeSet;
use std::io::Read;

use marduk_core::targets::{RelativePath, RootRole};

use super::plugins_txt::{self, validate_plugin_name};
use crate::behaviour::{
    BehaviourBlocker, BehaviourDeployPlan, DeployContext, FileWrite, ImportOutcome, SocketMeta,
    TransformedPayload,
};
use crate::features::layout::{self, LayoutError};

pub use super::ini::files as ini_files;
pub use super::plugins_txt::bethesda::{ESL_FLAG, FlagEdit, FlagSkip, PluginVariant, edit_flag};
pub use super::plugins_txt::{
    Generated, LiveEntry, LivePlugins, LoadOrderEntry, ManagedPlugin, PluginError, PluginFacts,
    flag_variant, implicit_plugins, live_text_lane,
};
pub use crate::saves::{SaveLocationRequest, save_entries, save_locations};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginText {
    ActiveOnly,
    Starred,
}

impl PluginText {
    pub fn read(self, bytes: &[u8]) -> Result<LivePlugins, PluginError> {
        match self {
            Self::ActiveOnly => plugins_txt::parse_active_plugins_txt(bytes),
            Self::Starred => plugins_txt::parse_plugins_txt(bytes),
        }
    }

    pub fn generate(
        self,
        order: &[LoadOrderEntry],
        managed: &[ManagedPlugin],
        live: &LivePlugins,
        implicit: &[String],
    ) -> Result<Generated, PluginError> {
        match self {
            Self::ActiveOnly => {
                plugins_txt::generate_active_plugins_txt(order, managed, live, implicit)
            }
            Self::Starred => plugins_txt::generate_plugins_txt(order, managed, live, implicit),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderSource {
    Text,
    Timestamps,
    TextUnlessTestFiles,
}

impl OrderSource {
    /// Resolve one order block from live activation, installed names/mtimes and the scoped INI.
    /// The caller supplies mtimes in a common unit. No filesystem or loose-priority input.
    ///
    /// The `enabled` bits describe only this supplied block: an explicit
    /// `sTestFile*` override replaces live activation, while profile activation
    /// for classic text remains `loadorder.txt`.
    pub fn resolve(
        self,
        live: &[LiveEntry],
        installed: &[(&str, u64)],
        ini: Option<&[u8]>,
    ) -> Result<Vec<LoadOrderEntry>, PluginError> {
        match self {
            Self::Text => Ok(text_order(live)),
            Self::Timestamps => Ok(timestamp_order(live, installed, None)),
            Self::TextUnlessTestFiles => {
                let overrides = ini
                    .map(test_file_overrides)
                    .transpose()?
                    .unwrap_or_default();
                if overrides.is_empty() {
                    Ok(text_order(live))
                } else {
                    Ok(timestamp_order(live, installed, Some(&overrides)))
                }
            }
        }
    }
}

fn text_order(live: &[LiveEntry]) -> Vec<LoadOrderEntry> {
    live.iter()
        .map(|entry| LoadOrderEntry {
            name: entry.name.clone(),
            enabled: entry.enabled,
        })
        .collect()
}

/// Sort installed rows by timestamp. A tie keeps the caller's inventory order.
/// Without an override, activation comes from the live list; with one, only the
/// override names are active and the live list is not consulted. An override
/// name with no installed row is dropped: only installed rows carry a bit.
fn timestamp_order(
    live: &[LiveEntry],
    installed: &[(&str, u64)],
    overrides: Option<&[String]>,
) -> Vec<LoadOrderEntry> {
    let active: BTreeSet<String> = match overrides {
        Some(names) => names.iter().map(|name| name.to_ascii_lowercase()).collect(),
        None => live
            .iter()
            .filter(|entry| entry.enabled)
            .map(|entry| entry.name.to_ascii_lowercase())
            .collect(),
    };
    let mut rows: Vec<(&str, u64)> = installed.to_vec();
    rows.sort_by_key(|(_, mtime)| *mtime);
    rows.into_iter()
        .map(|(name, _)| LoadOrderEntry {
            name: name.to_owned(),
            enabled: active.contains(&name.to_ascii_lowercase()),
        })
        .collect()
}

/// `sTestFile1`…`sTestFile10` under `[General]`, case-insensitive. The same
/// keys in any other section are not an activation source.
fn test_file_overrides(ini: &[u8]) -> Result<Vec<String>, PluginError> {
    let text = String::from_utf8_lossy(ini);
    let mut section = String::new();
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            section = rest
                .split_once(']')
                .map(|(name, _)| name.trim().to_ascii_lowercase())
                .unwrap_or_default();
            continue;
        }
        if section != "general" {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let Some(index) = key.strip_prefix("stestfile") else {
            continue;
        };
        let Ok(index) = index.parse::<u32>() else {
            continue;
        };
        if !(1..=10).contains(&index) {
            continue;
        }
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        validate_plugin_name(value)?;
        if seen.insert(value.to_ascii_lowercase()) {
            names.push(value.to_owned());
        }
    }
    Ok(names)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginHeader {
    ClassicTes4,
    ModernTes4,
}

impl PluginHeader {
    pub const fn header_size(self) -> usize {
        match self {
            Self::ClassicTes4 => 20,
            Self::ModernTes4 => 24,
        }
    }

    pub fn read_from_reader<R: Read>(self, reader: R) -> Result<Vec<u8>, ()> {
        plugins_txt::read_plugin_header_with_size(reader, self.header_size())
    }

    pub fn read(self, bytes: &[u8]) -> Result<PluginFacts, PluginError> {
        match self {
            Self::ClassicTes4 => plugins_txt::read_classic_plugin_facts(bytes),
            Self::ModernTes4 => plugins_txt::read_plugin_facts(bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CccSource {
    Install,
    DocumentsThenInstall,
}

impl CccSource {
    /// Select from already scoped files. `None` means absent, not unreadable.
    pub fn select<'a>(
        self,
        documents: Option<&'a [u8]>,
        install: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        match self {
            Self::Install => install,
            // Presence, including an empty file, shadows the install copy.
            Self::DocumentsThenInstall => documents.or(install),
        }
    }
}

/// Parse manifest entries without extending them with a title's base masters.
pub fn read_ccc(bytes: &[u8]) -> Result<Vec<String>, PluginError> {
    plugins_txt::parse_ccc_manifest(bytes)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Bsa,
    Ba2,
}

/// Classify an admitted path as a candidate, without inspecting its payload or predicting load order.
pub fn archive_source(allowed: &[ArchiveFormat], path: &RelativePath) -> Option<ArchiveFormat> {
    let file = path.as_str().rsplit('/').next()?;
    let (_, extension) = file.rsplit_once('.')?;
    let format = match extension.to_ascii_lowercase().as_str() {
        "bsa" => ArchiveFormat::Bsa,
        "ba2" => ArchiveFormat::Ba2,
        _ => return None,
    };
    allowed.contains(&format).then_some(format)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DummyBsa {
    pub name: &'static str,
    pub version: u32,
    pub backdate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidationRule<'a> {
    RedirectBsa {
        key: &'static str,
        dummy: DummyBsa,
    },
    LooseFiles,
    /// Rewrites only the supplied list key. That key must live in `[Archive]`,
    /// because `[Archive]` is the section this rule always edits.
    SyncArchiveList {
        key: &'static str,
        previously_managed: &'a [&'a str],
        selected: &'a [&'a str],
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidationEdit {
    pub ini: Vec<u8>,
    pub dummy: Option<DummyBsa>,
}

/// Plan the INI byte replacement and any dummy archive requirement without publishing either.
pub fn plan_invalidation(
    rule: InvalidationRule<'_>,
    ini: &[u8],
) -> Result<InvalidationEdit, PluginError> {
    let (key, value, dummy) = match rule {
        InvalidationRule::RedirectBsa { key, dummy } => {
            let existing = existing_value(ini, key).unwrap_or_default();
            let mut tokens = split_list(&existing);
            tokens.retain(|token| !token.eq_ignore_ascii_case(dummy.name.as_bytes()));
            let mut value = dummy.name.as_bytes().to_vec();
            for token in tokens {
                value.extend_from_slice(b", ");
                value.extend_from_slice(&token);
            }
            (key, value, Some(dummy))
        }
        InvalidationRule::LooseFiles => ("sResourceDataDirsFinal", Vec::new(), None),
        InvalidationRule::SyncArchiveList {
            key,
            previously_managed,
            selected,
        } => {
            let existing = existing_value(ini, key).unwrap_or_default();
            let mut tokens = split_list(&existing);
            tokens.retain(|token| {
                !previously_managed
                    .iter()
                    .any(|owned| token.eq_ignore_ascii_case(owned.as_bytes()))
            });
            for name in selected {
                if !tokens
                    .iter()
                    .any(|token| token.eq_ignore_ascii_case(name.as_bytes()))
                {
                    tokens.push(name.as_bytes().to_vec());
                }
            }
            (key, join_list(&tokens), None)
        }
    };

    let mut updates: Vec<(&str, Vec<u8>)> = Vec::new();
    if matches!(
        rule,
        InvalidationRule::RedirectBsa { .. } | InvalidationRule::LooseFiles
    ) {
        updates.push(("bInvalidateOlderFiles", b"1".to_vec()));
    }
    updates.push((key, value));
    Ok(InvalidationEdit {
        ini: apply_updates(ini, &updates),
        dummy,
    })
}

fn apply_updates(ini: &[u8], updates: &[(&str, Vec<u8>)]) -> Vec<u8> {
    apply_section_updates(ini, "Archive", updates)
}

fn apply_section_updates(ini: &[u8], section_name: &str, updates: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let lines = split_lines(ini);
    let eol = if ini.windows(2).any(|window| window == b"\r\n") {
        b"\r\n".as_slice()
    } else {
        b"\n".as_slice()
    };
    let Some((start, end)) = section_span(&lines, section_name) else {
        let mut output = ini.to_vec();
        if !output.is_empty() && !output.ends_with(b"\n") {
            output.extend_from_slice(eol);
        }
        output.push(b'[');
        output.extend_from_slice(section_name.as_bytes());
        output.push(b']');
        output.extend_from_slice(eol);
        for (key, value) in updates {
            output.extend_from_slice(key.as_bytes());
            output.push(b'=');
            output.extend_from_slice(value);
            output.extend_from_slice(eol);
        }
        return output;
    };

    let mut handled = vec![false; updates.len()];
    let mut output = Vec::with_capacity(ini.len() + 64);
    for (index, line) in lines.iter().enumerate() {
        if index == end {
            append_missing(&mut output, updates, &mut handled, eol);
        }
        if index > start && index < end {
            if let Some(update) = line_update(line, updates) {
                handled[update] = true;
                output.extend_from_slice(updates[update].0.as_bytes());
                output.push(b'=');
                output.extend_from_slice(&updates[update].1);
                let (_, line_eol) = content_and_eol(line);
                output.extend_from_slice(line_eol);
                continue;
            }
        }
        output.extend_from_slice(line);
    }
    append_missing(&mut output, updates, &mut handled, eol);
    output
}

fn append_missing(
    output: &mut Vec<u8>,
    updates: &[(&str, Vec<u8>)],
    handled: &mut [bool],
    eol: &[u8],
) {
    for (index, (key, value)) in updates.iter().enumerate() {
        if handled[index] {
            continue;
        }
        if !output.is_empty() && !output.ends_with(b"\n") {
            output.extend_from_slice(eol);
        }
        output.extend_from_slice(key.as_bytes());
        output.push(b'=');
        output.extend_from_slice(value);
        output.extend_from_slice(eol);
        handled[index] = true;
    }
}

fn line_update(line: &[u8], updates: &[(&str, Vec<u8>)]) -> Option<usize> {
    let (content, _) = content_and_eol(line);
    let content = trim_ascii(content);
    let equals = content.iter().position(|byte| *byte == b'=')?;
    let key = trim_ascii(&content[..equals]);
    updates
        .iter()
        .position(|(update, _)| key.eq_ignore_ascii_case(update.as_bytes()))
}

fn existing_value(ini: &[u8], key: &str) -> Option<Vec<u8>> {
    existing_section_value(ini, "Archive", key)
}

fn existing_section_value(ini: &[u8], section_name: &str, key: &str) -> Option<Vec<u8>> {
    let lines = split_lines(ini);
    let (start, end) = section_span(&lines, section_name)?;
    for line in &lines[start + 1..end] {
        let (content, _) = content_and_eol(line);
        let content = trim_ascii(content);
        if content.starts_with(b";") || content.starts_with(b"#") {
            continue;
        }
        let Some(equals) = content.iter().position(|byte| *byte == b'=') else {
            continue;
        };
        if trim_ascii(&content[..equals]).eq_ignore_ascii_case(key.as_bytes()) {
            return Some(trim_ascii(&content[equals + 1..]).to_vec());
        }
    }
    None
}

/// The `[section_name]` header index and the index of the next section header of
/// any name, or the line count when it is the last section.
fn section_span(lines: &[Vec<u8>], section_name: &str) -> Option<(usize, usize)> {
    let mut start = None;
    for (index, line) in lines.iter().enumerate() {
        let (content, _) = content_and_eol(line);
        let content = trim_ascii(content);
        let Some(name) = content
            .strip_prefix(b"[")
            .and_then(|content| content.strip_suffix(b"]"))
        else {
            continue;
        };
        match start {
            None => {
                if name.eq_ignore_ascii_case(section_name.as_bytes()) {
                    start = Some(index);
                }
            }
            Some(start) => return Some((start, index)),
        }
    }
    start.map(|start| (start, lines.len()))
}

fn split_lines(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            lines.push(bytes[start..=index].to_vec());
            start = index + 1;
        }
    }
    if start < bytes.len() {
        lines.push(bytes[start..].to_vec());
    }
    lines
}

fn content_and_eol(line: &[u8]) -> (&[u8], &[u8]) {
    let mut end = line.len();
    if end > 0 && line[end - 1] == b'\n' {
        end -= 1;
        if end > 0 && line[end - 1] == b'\r' {
            end -= 1;
        }
    }
    (&line[..end], &line[end..])
}

fn split_list(value: &[u8]) -> Vec<Vec<u8>> {
    value
        .split(|byte| *byte == b',')
        .map(trim_ascii)
        .filter(|token| !token.is_empty())
        .map(<[u8]>::to_vec)
        .collect()
}

fn join_list(tokens: &[Vec<u8>]) -> Vec<u8> {
    let mut output = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            output.extend_from_slice(b", ");
        }
        output.extend_from_slice(token);
    }
    output
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |index| index + 1);
    &bytes[start..end]
}

// ---------------------------------------------------------------------------
// Per-title Bethesda policy, DummyBSA bytes, Blueprint stripping & INI rules.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidationKind {
    None,
    LooseFiles,
    RedirectBsa {
        key: &'static str,
        dummy: DummyBsa,
        sync_mod_bsas: bool,
        custom_ini_fix: Option<(&'static str, &'static [&'static str])>,
    },
    Fallout76,
    Fallout4 {
        bethesda_net_override: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BethesdaTitlePolicy {
    pub plugins_txt_filename: &'static str,
    pub lock_plugins_txt: bool,
    pub strip_blueprints: bool,
    pub header: PluginHeader,
    pub implicit_base: &'static [&'static str],
    pub ccc: Option<(&'static str, CccSource)>,
    pub dummy_bsa: Option<DummyBsa>,
    pub invalidation_ini: Option<&'static str>,
    pub invalidation_kind: InvalidationKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BethesdaIniEdit {
    pub primary: Vec<u8>,
    pub custom_ini: Option<(&'static str, Vec<u8>)>,
}

impl BethesdaTitlePolicy {
    /// Archive file extension to sync from enabled mods (`".ba2"` or `".bsa"`).
    pub fn archive_sync_extension(&self) -> Option<&'static str> {
        match self.invalidation_kind {
            InvalidationKind::Fallout76 => Some(".ba2"),
            InvalidationKind::RedirectBsa {
                sync_mod_bsas: true,
                ..
            } => Some(".bsa"),
            _ => None,
        }
    }

    /// DLL filenames in `Data` or mod packages that indicate a custom-INI long
    /// archive list fix is installed.
    pub fn custom_ini_fix_dlls(&self) -> Option<&'static [&'static str]> {
        match self.invalidation_kind {
            InvalidationKind::RedirectBsa {
                custom_ini_fix: Some((_, dlls)),
                ..
            } => Some(dlls),
            _ => None,
        }
    }

    pub fn custom_ini_fix_name(&self) -> Option<&'static str> {
        match self.invalidation_kind {
            InvalidationKind::RedirectBsa {
                custom_ini_fix: Some((name, _)),
                ..
            } => Some(name),
            _ => None,
        }
    }
}

const OBLIVION_DUMMY: DummyBsa = DummyBsa {
    name: "Oblivion - Invalidation.bsa",
    version: 0x67,
    backdate: true,
};
const FALLOUT_DUMMY: DummyBsa = DummyBsa {
    name: "Fallout - Invalidation.bsa",
    version: 0x68,
    backdate: false,
};
const SKYRIM_DUMMY: DummyBsa = DummyBsa {
    name: "Skyrim - Invalidation.bsa",
    version: 0x68,
    backdate: false,
};
const ENDERAL_DUMMY: DummyBsa = DummyBsa {
    name: "Enderal - Invalidation.bsa",
    version: 0x68,
    backdate: false,
};

const FO3_FIX_PATHS: &[&str] = &["FOSE/Plugins/CommandExtender.dll"];
const FNV_FIX_PATHS: &[&str] = &["NVSE/Plugins/jip_nvse.dll"];

const SKYRIM_VR_MASTERS: &[&str] = &[
    "Skyrim.esm",
    "Update.esm",
    "Dawnguard.esm",
    "HearthFires.esm",
    "Dragonborn.esm",
    "SkyrimVR.esm",
];
const ENDERAL_SE_MASTERS: &[&str] = &[
    "Skyrim.esm",
    "Update.esm",
    "Dawnguard.esm",
    "HearthFires.esm",
    "Dragonborn.esm",
    "Enderal - Forgotten Stories.esm",
];
const FALLOUT4_MASTERS: &[&str] = &[
    "Fallout4.esm",
    "DLCRobot.esm",
    "DLCworkshop01.esm",
    "DLCCoast.esm",
    "DLCworkshop02.esm",
    "DLCworkshop03.esm",
    "DLCNukaWorld.esm",
    "DLCUltraHighResolution.esm",
];
const FALLOUT4_VR_MASTERS: &[&str] = &["Fallout4.esm", "Fallout4_VR.esm"];
const STARFIELD_MASTERS: &[&str] = &[
    "Starfield.esm",
    "Constellation.esm",
    "ShatteredSpace.esm",
    "OldMars.esm",
    "SFBGS003.esm",
    "SFBGS004.esm",
    "SFBGS006.esm",
    "SFBGS007.esm",
    "SFBGS008.esm",
    "BlueprintShips-Starfield.esm",
    "SFBGS00D.esm",
    "SFBGS047.esm",
    "SFBGS050.esm",
    "BlueprintShips-SFBGS050.esm",
];

pub fn title_policy(title: &crate::Title) -> Option<BethesdaTitlePolicy> {
    if !matches!(
        title.behaviour().tag(),
        "bethesda_classic" | "bethesda_modern"
    ) {
        return None;
    }
    Some(match title.key() {
        "skyrim_se" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: &plugins_txt::BASE_MASTERS,
            ccc: Some(("Skyrim.ccc", CccSource::Install)),
            dummy_bsa: None,
            invalidation_ini: None,
            invalidation_kind: InvalidationKind::None,
        },
        "skyrimvr" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: SKYRIM_VR_MASTERS,
            ccc: None,
            dummy_bsa: None,
            invalidation_ini: None,
            invalidation_kind: InvalidationKind::None,
        },
        "enderalse" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: ENDERAL_SE_MASTERS,
            ccc: None,
            dummy_bsa: None,
            invalidation_ini: None,
            invalidation_kind: InvalidationKind::None,
        },
        "fallout4" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: true,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: FALLOUT4_MASTERS,
            ccc: Some(("Fallout4.ccc", CccSource::Install)),
            dummy_bsa: None,
            invalidation_ini: Some("Fallout4.ini"),
            invalidation_kind: InvalidationKind::Fallout4 {
                bethesda_net_override: true,
            },
        },
        "fallout4vr" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: FALLOUT4_VR_MASTERS,
            ccc: None,
            dummy_bsa: None,
            invalidation_ini: Some("Fallout4.ini"),
            invalidation_kind: InvalidationKind::Fallout4 {
                bethesda_net_override: false,
            },
        },
        "starfield" => BethesdaTitlePolicy {
            plugins_txt_filename: "Plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: true,
            header: PluginHeader::ModernTes4,
            implicit_base: STARFIELD_MASTERS,
            ccc: Some(("Starfield.ccc", CccSource::DocumentsThenInstall)),
            dummy_bsa: None,
            invalidation_ini: Some("StarfieldCustom.ini"),
            invalidation_kind: InvalidationKind::LooseFiles,
        },
        "fallout76" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: None,
            invalidation_ini: Some("Fallout76Custom.ini"),
            invalidation_kind: InvalidationKind::Fallout76,
        },
        "oblivion" => BethesdaTitlePolicy {
            plugins_txt_filename: "Plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ClassicTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(OBLIVION_DUMMY),
            invalidation_ini: Some("Oblivion.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "sArchiveList",
                dummy: OBLIVION_DUMMY,
                sync_mod_bsas: false,
                custom_ini_fix: None,
            },
        },
        "nehrim" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ClassicTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(OBLIVION_DUMMY),
            invalidation_ini: Some("Oblivion.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "sArchiveList",
                dummy: OBLIVION_DUMMY,
                sync_mod_bsas: false,
                custom_ini_fix: None,
            },
        },
        "fallout3" | "fallout3goty" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ClassicTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(FALLOUT_DUMMY),
            invalidation_ini: Some("Fallout.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "SArchiveList",
                dummy: FALLOUT_DUMMY,
                sync_mod_bsas: true,
                custom_ini_fix: Some(("FalloutCustom.ini", FO3_FIX_PATHS)),
            },
        },
        "falloutnv" | "falloutnc" | "ttw" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ClassicTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(FALLOUT_DUMMY),
            invalidation_ini: Some("Fallout.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "SArchiveList",
                dummy: FALLOUT_DUMMY,
                sync_mod_bsas: true,
                custom_ini_fix: Some(("FalloutCustom.ini", FNV_FIX_PATHS)),
            },
        },
        "skyrim" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(SKYRIM_DUMMY),
            invalidation_ini: Some("Skyrim.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "sArchiveList",
                dummy: SKYRIM_DUMMY,
                sync_mod_bsas: false,
                custom_ini_fix: None,
            },
        },
        "enderal" => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: Some(ENDERAL_DUMMY),
            invalidation_ini: Some("Enderal.ini"),
            invalidation_kind: InvalidationKind::RedirectBsa {
                key: "sArchiveList",
                dummy: ENDERAL_DUMMY,
                sync_mod_bsas: false,
                custom_ini_fix: None,
            },
        },
        _ => BethesdaTitlePolicy {
            plugins_txt_filename: "plugins.txt",
            lock_plugins_txt: false,
            strip_blueprints: false,
            header: PluginHeader::ModernTes4,
            implicit_base: &[],
            ccc: None,
            dummy_bsa: None,
            invalidation_ini: None,
            invalidation_kind: InvalidationKind::None,
        },
    })
}

pub fn plugins_txt_filename(title: &crate::Title) -> &'static str {
    title_policy(title).map_or(plugins_txt::FILE, |policy| policy.plugins_txt_filename)
}

pub fn implicit_plugins_for(title: &crate::Title, ccc: &[u8]) -> Result<Vec<String>, PluginError> {
    let Some(policy) = title_policy(title) else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for &name in policy.implicit_base {
        if seen.insert(name.to_ascii_lowercase()) {
            names.push(name.to_owned());
        }
    }
    if policy.ccc.is_some() {
        for name in plugins_txt::parse_ccc_manifest(ccc)? {
            if seen.insert(name.to_ascii_lowercase()) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

pub fn filter_blueprint_lines(
    mut generated: Generated,
    blueprint_flagged: &BTreeSet<String>,
) -> Generated {
    let mut kept = Vec::with_capacity(generated.entries.len());
    for entry in generated.entries {
        let lower = entry.name.to_ascii_lowercase();
        if lower.starts_with("blueprintships-") || blueprint_flagged.contains(&lower) {
            generated.ignored_live.push(entry.name);
        } else {
            kept.push(entry);
        }
    }
    let mut bytes = Vec::new();
    for entry in &kept {
        if entry.enabled {
            bytes.push(b'*');
        }
        if let Ok(encoded) = plugins_txt::encode_cp1252(&entry.name) {
            bytes.extend_from_slice(&encoded);
        } else {
            bytes.extend_from_slice(entry.name.as_bytes());
        }
        bytes.push(b'\n');
    }
    generated.bytes = bytes;
    generated.entries = kept;
    generated
}

/// Recognize the exact plugin stem and its ` - Main`/` - Textures` form.
pub fn archive_matches_plugin(archive: &str, plugin: &str) -> bool {
    let Some((archive, _)) = archive.rsplit_once('.') else {
        return false;
    };
    let Some((plugin, _)) = plugin.rsplit_once('.') else {
        return false;
    };
    archive
        .get(..plugin.len())
        .is_some_and(|stem| stem.eq_ignore_ascii_case(plugin))
        && (archive.len() == plugin.len() || archive[plugin.len()..].starts_with(" - "))
}

pub fn patch_enblocal_linux_version(bytes: &[u8]) -> Option<Vec<u8>> {
    if let Some(current) = existing_section_value(bytes, "GLOBAL", "LinuxVersion")
        && trim_ascii(&current).eq_ignore_ascii_case(b"true")
    {
        return None;
    }
    Some(apply_section_updates(
        bytes,
        "GLOBAL",
        &[("LinuxVersion", b"true".to_vec())],
    ))
}

pub fn plan_bethesda_settings_ini(
    policy: &BethesdaTitlePolicy,
    ini_name: &str,
    current_bytes: &[u8],
    mod_archives: &[&str],
    previously_managed: &[&str],
    fix_installed: bool,
) -> Result<Option<BethesdaIniEdit>, PluginError> {
    plan_bethesda_settings_ini_with_custom(
        policy,
        ini_name,
        current_bytes,
        mod_archives,
        previously_managed,
        fix_installed,
        &[],
    )
}

pub fn plan_bethesda_settings_ini_with_custom(
    policy: &BethesdaTitlePolicy,
    ini_name: &str,
    current_bytes: &[u8],
    mod_archives: &[&str],
    previously_managed: &[&str],
    fix_installed: bool,
    current_custom: &[u8],
) -> Result<Option<BethesdaIniEdit>, PluginError> {
    let Some(target_ini) = policy.invalidation_ini else {
        return Ok(None);
    };
    if !ini_name.eq_ignore_ascii_case(target_ini) {
        return Ok(None);
    }
    match policy.invalidation_kind {
        InvalidationKind::None => Ok(None),
        InvalidationKind::LooseFiles => {
            let edit = plan_invalidation(InvalidationRule::LooseFiles, current_bytes)?;
            Ok(Some(BethesdaIniEdit {
                primary: edit.ini,
                custom_ini: None,
            }))
        }
        InvalidationKind::Fallout4 {
            bethesda_net_override,
        } => {
            let mut bytes = plan_invalidation(InvalidationRule::LooseFiles, current_bytes)?.ini;
            if bethesda_net_override {
                bytes = apply_section_updates(
                    &bytes,
                    "Bethesda.net",
                    &[("bEnablePlatform", b"0".to_vec())],
                );
            }
            Ok(Some(BethesdaIniEdit {
                primary: bytes,
                custom_ini: None,
            }))
        }
        InvalidationKind::Fallout76 => {
            let mut bytes = current_bytes.to_vec();
            let mut missing_defaults = Vec::new();
            if existing_value(&bytes, "sResourceDataDirsFinal").is_none() {
                missing_defaults.push(("sResourceDataDirsFinal", b"STRINGS\\".to_vec()));
            }
            if existing_value(&bytes, "bInvalidateOlderFiles").is_none() {
                missing_defaults.push(("bInvalidateOlderFiles", b"1".to_vec()));
            }
            if !missing_defaults.is_empty() {
                bytes = apply_section_updates(&bytes, "Archive", &missing_defaults);
            }
            let synced = plan_invalidation(
                InvalidationRule::SyncArchiveList {
                    key: "sResourceArchive2List",
                    previously_managed,
                    selected: mod_archives,
                },
                &bytes,
            )?;
            Ok(Some(BethesdaIniEdit {
                primary: synced.ini,
                custom_ini: None,
            }))
        }
        InvalidationKind::RedirectBsa {
            key,
            dummy,
            sync_mod_bsas,
            custom_ini_fix,
        } => {
            let mut bytes =
                plan_invalidation(InvalidationRule::RedirectBsa { key, dummy }, current_bytes)?.ini;
            if sync_mod_bsas {
                bytes = plan_invalidation(
                    InvalidationRule::SyncArchiveList {
                        key,
                        previously_managed,
                        selected: mod_archives,
                    },
                    &bytes,
                )?
                .ini;
            }
            let custom_ini = if let (true, Some((custom_name, _))) = (fix_installed, custom_ini_fix)
                && let Some(list_val) = existing_value(&bytes, key)
                && list_val.len() > 255
            {
                Some((
                    custom_name,
                    apply_section_updates(current_custom, "Archive", &[(key, list_val)]),
                ))
            } else {
                None
            };
            Ok(Some(BethesdaIniEdit {
                primary: bytes,
                custom_ini,
            }))
        }
    }
}

/// Generate an empty, structurally valid MO2-compatible dummy BSA (version `0x67`
/// for Oblivion/Nehrim, `0x68` for FO3/FNV/Skyrim LE/Enderal).
pub fn dummy_bsa_bytes(version: u32) -> Vec<u8> {
    const HEADER_SIZE: u32 = 36;
    const ARCHIVE_FLAGS: u32 = 0x01 | 0x02;
    const FILE_FLAGS: u32 = 0x02;
    const FILE_NAME: &[u8] = b"dummy.dds\0";
    let total_file_name_length = FILE_NAME.len() as u32;

    let mut buf = Vec::with_capacity(83);
    buf.extend_from_slice(b"BSA\0");
    buf.extend_from_slice(&version.to_le_bytes());
    buf.extend_from_slice(&HEADER_SIZE.to_le_bytes());
    buf.extend_from_slice(&ARCHIVE_FLAGS.to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes()); // folder count
    buf.extend_from_slice(&1u32.to_le_bytes()); // file count
    buf.extend_from_slice(&1u32.to_le_bytes()); // total folder name length
    buf.extend_from_slice(&total_file_name_length.to_le_bytes());
    buf.extend_from_slice(&FILE_FLAGS.to_le_bytes());

    // Folder record (16 bytes)
    buf.extend_from_slice(&bsa_name_hash("").to_le_bytes());
    buf.extend_from_slice(&1u32.to_le_bytes());
    buf.extend_from_slice(&(0x34u32 + total_file_name_length).to_le_bytes());

    // Folder block: NUL-terminated empty folder name
    buf.push(0);

    // File record (16 bytes)
    buf.extend_from_slice(&bsa_name_hash("dummy.dds").to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(0x44u32 + total_file_name_length + 4).to_le_bytes());

    // File-name table + zero-byte file size sentinel
    buf.extend_from_slice(FILE_NAME);
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf
}

fn bsa_hash_poly(bytes: &[u8]) -> u64 {
    let mut h = 0u64;
    for &b in bytes {
        h = h.wrapping_mul(0x1003F).wrapping_add(u64::from(b));
    }
    h
}

fn bsa_name_hash(file_name: &str) -> u64 {
    let lowered: Vec<u8> = file_name
        .bytes()
        .map(|b| match b {
            b'\\' => b'/',
            b'A'..=b'Z' => b + 32,
            0x80..=0xff => b'?',
            _ => b,
        })
        .collect();
    let dot = lowered.iter().rposition(|&b| b == b'.');
    let (stem, ext) = match dot {
        Some(pos) => (&lowered[..pos], &lowered[pos..]),
        None => (&lowered[..], &[][..]),
    };
    let len = stem.len();
    let mut hash_val = 0u64;
    if len > 0 {
        let last = u64::from(stem[len - 1]);
        let second_last = if len > 2 { u64::from(stem[len - 2]) } else { 0 };
        let first = u64::from(lowered[0]);
        hash_val = last | (second_last << 8) | ((len as u64) << 16) | (first << 24);
    }
    if let Some(dot_pos) = dot {
        let ext_str = &ext[1..];
        match ext_str {
            b"kf" => hash_val |= 0x80,
            b"nif" => hash_val |= 0x8000,
            b"dds" => hash_val |= 0x8080,
            b"wav" => hash_val |= 0x8000_0000,
            _ => {}
        }
        let middle_end = dot_pos.saturating_sub(2).max(1);
        let middle = if middle_end > 1 && lowered.len() > 1 {
            &lowered[1..middle_end.min(lowered.len())]
        } else {
            &[][..]
        };
        let temp = bsa_hash_poly(middle).wrapping_add(bsa_hash_poly(ext));
        hash_val |= (temp & 0xFFFF_FFFF) << 32;
    }
    hash_val
}

fn is_conflict_ignored(socket_id: &str, path: &RelativePath) -> bool {
    let filename = path.as_str().rsplit('/').next().unwrap_or("");
    let lower = filename.to_ascii_lowercase();
    if lower == "info.xml"
        || (lower.contains("read") && lower.ends_with(".txt"))
        || lower.ends_with(".md")
        || lower.ends_with(".url")
        || lower.ends_with(".zip")
    {
        return true;
    }
    socket_id == "fallout76" && lower == "fallout76custom.ini"
}

pub(crate) fn plan_import_bethesda(
    socket: &SocketMeta<'_>,
    entries: &[RelativePath],
    data_root_override: Option<&str>,
) -> Result<ImportOutcome, LayoutError> {
    if entries.iter().any(|entry| {
        entry
            .as_str()
            .eq_ignore_ascii_case("fomod/ModuleConfig.xml")
    }) {
        return Err(LayoutError::UnsupportedInstaller);
    }
    let effective = data_root_override.or(socket.data);
    let mapped = match effective {
        Some("install") => layout::map_layout(entries)?,
        Some(root) => layout::map_layout_named(entries, root)?,
        None => layout::map_layout(entries)?,
    };
    Ok(ImportOutcome {
        mapping: mapped.mapping,
        files: mapped.files,
        ignored: Vec::new(),
    })
}

fn in_plugins_subdir(rel_lower: &str) -> bool {
    rel_lower.contains("/plugins/")
        && (rel_lower.starts_with("skse/")
            || rel_lower.starts_with("sfse/")
            || rel_lower.starts_with("f4se/")
            || rel_lower.starts_with("nvse/")
            || rel_lower.starts_with("fose/")
            || rel_lower.starts_with("obse/"))
}

fn route_to_game_root(socket_id: &str, rel_lower: &str, filename_lower: &str) -> bool {
    if in_plugins_subdir(rel_lower) {
        return false;
    }
    match socket_id {
        "starfield" => {
            filename_lower == "sfse_loader.exe"
                || (filename_lower.starts_with("sfse") && filename_lower.ends_with(".dll"))
        }
        "fallout76" => filename_lower == "dxgi.dll",
        "oblivion" | "nehrim" => {
            filename_lower == "obse_loader.exe"
                || (filename_lower.starts_with("obse") && filename_lower.ends_with(".dll"))
        }
        "fallout3" | "fallout3goty" => {
            filename_lower == "fose_loader.exe"
                || (filename_lower.starts_with("fose") && filename_lower.ends_with(".dll"))
        }
        "falloutnv" | "falloutnc" | "ttw" => {
            filename_lower == "nvse_loader.exe"
                || filename_lower == "fnvpatch.exe"
                || (filename_lower.starts_with("nvse")
                    && (filename_lower.ends_with(".dll") || filename_lower.ends_with(".pdb")))
        }
        "fallout4" => {
            filename_lower == "f4se_loader.exe"
                || filename_lower == "customcontrolmap.txt"
                || (filename_lower.starts_with("f4se") && filename_lower.ends_with(".dll"))
        }
        "fallout4vr" => {
            filename_lower == "f4sevr_steam_loader.dll"
                || filename_lower == "f4sevr_loader.exe"
                || (filename_lower.starts_with("f4sevr") && filename_lower.ends_with(".dll"))
        }
        "skyrim" | "enderal" => {
            filename_lower == "skse_loader.exe"
                || (filename_lower.starts_with("skse") && filename_lower.ends_with(".dll"))
        }
        "skyrim_se" => {
            filename_lower == "skse64_loader.exe"
                || filename_lower == "d3dx9_42.dll"
                || filename_lower == "d3dcompiler_47.dll"
                || (filename_lower.starts_with("skse64_1") && filename_lower.ends_with(".dll"))
        }
        "enderalse" => {
            filename_lower == "skse64_loader.exe"
                || (filename_lower.starts_with("skse64") && filename_lower.ends_with(".dll"))
        }
        "skyrimvr" => {
            filename_lower == "sksevr_loader.exe"
                || (filename_lower.starts_with("sksevr") && filename_lower.ends_with(".dll"))
        }
        _ => false,
    }
}

pub(crate) fn plan_deploy_bethesda(
    ctx: &DeployContext<'_>,
) -> Result<BehaviourDeployPlan, BehaviourBlocker> {
    let mut plan = BehaviourDeployPlan::default();
    let dummy = match ctx.socket.id {
        "oblivion" | "nehrim" => Some(OBLIVION_DUMMY),
        "fallout3" | "fallout3goty" | "falloutnv" | "falloutnc" | "ttw" => Some(FALLOUT_DUMMY),
        "skyrim" => Some(SKYRIM_DUMMY),
        "enderal" => Some(ENDERAL_DUMMY),
        _ => None,
    };
    if let Some(dummy) = dummy
        && let Ok(path) = RelativePath::parse(dummy.name)
    {
        plan.file_writes.push(FileWrite {
            root: RootRole::Data,
            path,
            bytes: dummy_bsa_bytes(dummy.version),
        });
    }

    for file in ctx.placed_files {
        if is_conflict_ignored(ctx.socket.id, &file.target_path) {
            plan.skipped_targets.push(file.target_path.clone());
            continue;
        }
        let rel = file.target_path.as_str();
        let rel_lower = rel.to_ascii_lowercase();
        let filename = rel.rsplit('/').next().unwrap_or(rel);
        let filename_lower = filename.to_ascii_lowercase();

        let mut final_root = RootRole::Data;
        let mut final_path = file.target_path.clone();

        if route_to_game_root(ctx.socket.id, &rel_lower, &filename_lower) {
            if let Ok(target) = RelativePath::parse(filename) {
                final_root = RootRole::GameRoot;
                final_path = target.clone();
                plan.route_overrides
                    .push((file.target_path.clone(), RootRole::GameRoot, target));
            }
        } else if ctx.socket.id == "skyrim_se"
            && filename_lower.ends_with(".jslot")
            && !rel_lower.starts_with("skse/plugins/chargen/presets/")
        {
            if let Ok(target) =
                RelativePath::parse(&format!("SKSE/Plugins/CharGen/Presets/{filename}"))
            {
                final_path = target.clone();
                plan.route_overrides
                    .push((file.target_path.clone(), RootRole::Data, target));
            }
        }

        if ctx.target_is_linux
            && filename_lower == "enblocal.ini"
            && let Some(bytes) = file.bytes
            && let Some(updated) = patch_enblocal_linux_version(bytes)
        {
            plan.transforms.push(TransformedPayload {
                target_root: final_root,
                target_path: final_path,
                source_package: file.source_package.to_owned(),
                source_relative: file.source_relative.clone(),
                source_sha256: <sha2::Sha256 as sha2::Digest>::digest(bytes).into(),
                bytes: updated,
            });
        }
    }

    Ok(plan)
}
