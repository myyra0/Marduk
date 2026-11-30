//! Games-owned Bethesda policy; scoped reads and checked publication are caller responsibilities.

use std::collections::BTreeSet;

use marduk_core::targets::RelativePath;

use super::plugins_txt::{self, validate_plugin_name};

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
    let lines = split_lines(ini);
    let eol = if ini.windows(2).any(|window| window == b"\r\n") {
        b"\r\n".as_slice()
    } else {
        b"\n".as_slice()
    };
    let Some((start, end)) = archive_span(&lines) else {
        let mut output = ini.to_vec();
        if !output.is_empty() && !output.ends_with(b"\n") {
            output.extend_from_slice(eol);
        }
        output.extend_from_slice(b"[Archive]");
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
    let lines = split_lines(ini);
    let (start, end) = archive_span(&lines)?;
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

/// The `[Archive]` header index and the index of the next section header of
/// any name, or the line count when it is the last section. A duplicate
/// `[Archive]` also ends the span, so lines this rule did not read are never
/// rewritten.
fn archive_span(lines: &[Vec<u8>]) -> Option<(usize, usize)> {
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
                if name.eq_ignore_ascii_case(b"archive") {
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
