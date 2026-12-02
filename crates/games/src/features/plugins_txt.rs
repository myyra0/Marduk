//! `plugins.txt` adapter: `loadorder.txt`, `plugins.txt`, implicit
//! masters and TES4 header facts.
//!
//! No filesystem or process state is read here. The workspace supplies the
//! reviewed bytes and the caller's inventory order; these functions only apply
//! the frozen grammar, grouping and legality rules.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;

use crate::PluginCapability;

#[path = "../bethesda/mod.rs"]
pub mod bethesda;

pub const FILE: &str = "plugins.txt";

/// The implicit-plugin document the plugin adapter reads before generation.
pub const IMPLICIT_FILE: &str = "Skyrim.ccc";

/// Upper bound on the TES4 record body read from a managed plugin.
pub const MAX_PLUGIN_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// The content-flag variant a title's plugin lane binds.
///
/// The variant comes from the exact game key; a text lane is the only family
/// that can name one, and a content-list title has no content-flag rule.
pub fn flag_variant(title: &crate::title::Title) -> Option<bethesda::PluginVariant> {
    match title.plugins() {
        PluginCapability::PluginsTxt(_) => bethesda::PluginVariant::for_game_key(title.key()),
        PluginCapability::ContentList(_) | PluginCapability::None => None,
    }
}

/// Whether the proven live text adapter may write this title's game-facing list.
pub fn live_text_lane(title: &crate::title::Title) -> bool {
    matches!(title.plugins(), PluginCapability::PluginsTxt(_))
        && matches!(
            title.behaviour().tag(),
            "bethesda_classic" | "bethesda_modern"
        )
}

/// Read the TES4 header and its declared record body, nothing after it.
pub fn read_plugin_header<R: Read>(reader: R) -> Result<Vec<u8>, ()> {
    read_plugin_header_with_size(reader, 24)
}

/// Read a TES4 header of `header_size` (20 for classic TES4, 24 for modern TES4)
/// and its declared record body, nothing after it.
pub fn read_plugin_header_with_size<R: Read>(
    mut reader: R,
    header_size: usize,
) -> Result<Vec<u8>, ()> {
    if header_size < 20 || header_size > 24 {
        return Err(());
    }
    let mut header = [0u8; 24];
    reader
        .read_exact(&mut header[..header_size])
        .map_err(|_| ())?;
    if &header[..4] != b"TES4" {
        return Err(());
    }
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as u64;
    if size > MAX_PLUGIN_RECORD_BYTES {
        return Err(());
    }
    let mut bytes = Vec::with_capacity(header_size + size as usize);
    bytes.extend_from_slice(&header[..header_size]);
    reader.take(size).read_to_end(&mut bytes).map_err(|_| ())?;
    if bytes.len() as u64 != header_size as u64 + size {
        return Err(());
    }
    Ok(bytes)
}

/// Whether a modern TES4 header has the Starfield Blueprint flag (`0x0800`) set.
pub fn is_blueprint_flagged(bytes: &[u8]) -> bool {
    if bytes.len() < 24 || &bytes[..4] != b"TES4" {
        return false;
    }
    let flags = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    flags & 0x0800 != 0
}

/// The five base masters every Skyrim SE install loads implicitly.
pub const BASE_MASTERS: [&str; 5] = [
    "Skyrim.esm",
    "Update.esm",
    "Dawnguard.esm",
    "HearthFires.esm",
    "Dragonborn.esm",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginError {
    /// Duplicate or conflicting load-order entries, a cycle, a late master, or
    /// an invalid plugin name.
    InvalidOrder,
    /// An enabled plugin needs an absent or explicitly disabled master.
    MissingPrerequisite,
    /// An unreadable header, an unrepresentable CP1252 name, or invalid ccc.
    UnsupportedTarget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadOrderEntry {
    pub name: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveEntry {
    pub name: String,
    pub enabled: bool,
}

/// One parsed live list. Comments and blank lines are reported as ignored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LivePlugins {
    pub entries: Vec<LiveEntry>,
    pub ignored: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginFacts {
    pub master: bool,
    pub esl: bool,
    pub masters: Vec<String>,
}

pub(crate) fn is_master_plugin(name: &str, facts: &PluginFacts) -> bool {
    facts.master || has_master_extension(name)
}

pub(crate) fn has_master_extension(name: &str) -> bool {
    matches!(extension(name).as_str(), "esm" | "esl")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedPlugin {
    pub name: String,
    pub facts: PluginFacts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EffectivePlugin {
    pub name: String,
    pub enabled: bool,
    pub implicit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Generated {
    pub bytes: Vec<u8>,
    /// Effective non-implicit order after grouping: masters then non-masters.
    pub entries: Vec<EffectivePlugin>,
    /// Live comments and implicit lines that were dropped.
    pub ignored_live: Vec<String>,
}

/// Parse `loadorder.txt`: one plugin per line, `*Name` explicitly on and bare
/// `Name` explicitly off. Blank and `#` lines are ignored. UTF-8 is required;
/// duplicates are `InvalidOrder`.
pub fn parse_loadorder(bytes: &[u8]) -> Result<Vec<LoadOrderEntry>, PluginError> {
    let text = std::str::from_utf8(bytes).map_err(|_| PluginError::UnsupportedTarget)?;
    let mut seen = BTreeSet::new();
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (enabled, name) = match line.strip_prefix('*') {
            Some(name) => (true, name.trim()),
            None => (false, line),
        };
        validate_plugin_name(name)?;
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(PluginError::InvalidOrder);
        }
        entries.push(LoadOrderEntry {
            name: name.to_owned(),
            enabled,
        });
    }
    Ok(entries)
}

/// Render a complete `loadorder.txt`: every entry, LF line endings and one
/// trailing newline.
pub fn render_loadorder(entries: &[LoadOrderEntry]) -> Vec<u8> {
    let mut output = String::new();
    for entry in entries {
        if entry.enabled {
            output.push('*');
        }
        output.push_str(&entry.name);
        output.push('\n');
    }
    output.into_bytes()
}

/// Parse a live `plugins.txt` as CP1252.
pub fn parse_plugins_txt(bytes: &[u8]) -> Result<LivePlugins, PluginError> {
    let text = decode_cp1252(bytes)?;
    let mut entries = Vec::new();
    let mut ignored = Vec::new();
    for line in text.lines() {
        let raw = line.trim();
        if raw.is_empty() || raw.starts_with('#') {
            if !raw.is_empty() {
                ignored.push(raw.to_owned());
            }
            continue;
        }
        let (enabled, name) = match raw.strip_prefix('*') {
            Some(name) => (true, name.trim()),
            None => (false, raw),
        };
        validate_plugin_name(name)?;
        entries.push(LiveEntry {
            name: name.to_owned(),
            enabled,
        });
    }
    Ok(LivePlugins { entries, ignored })
}

/// Parse a classic active-only `plugins.txt`. UTF-8 is tried first, then
/// CP1252; every non-comment line is active and a leading `*` is not syntax.
pub fn parse_active_plugins_txt(bytes: &[u8]) -> Result<LivePlugins, PluginError> {
    let bytes = bytes
        .strip_prefix(b"\xef\xbb\xbf".as_slice())
        .unwrap_or(bytes);
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => decode_cp1252(bytes)?,
    };
    let mut entries = Vec::new();
    let mut ignored = Vec::new();
    for line in text.lines() {
        let raw = line.trim();
        if raw.is_empty() {
            continue;
        }
        if raw.starts_with('#') {
            ignored.push(raw.to_owned());
            continue;
        }
        validate_plugin_name(raw)?;
        entries.push(LiveEntry {
            name: raw.to_owned(),
            enabled: true,
        });
    }
    Ok(LivePlugins { entries, ignored })
}

/// Parse a CCC manifest: one name per line, comments and blanks ignored,
/// case-insensitively deduplicated with the first spelling kept. No title base
/// masters are implied.
pub fn parse_ccc_manifest(bytes: &[u8]) -> Result<Vec<String>, PluginError> {
    let bytes = bytes
        .strip_prefix(b"\xef\xbb\xbf".as_slice())
        .unwrap_or(bytes);
    let text = std::str::from_utf8(bytes).map_err(|_| PluginError::UnsupportedTarget)?;
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        validate_plugin_name(line)?;
        if seen.insert(line.to_ascii_lowercase()) {
            names.push(line.to_owned());
        }
    }
    Ok(names)
}

/// The implicit set: the five base masters plus every non-empty `Skyrim.ccc`
/// line, case-insensitively deduplicated with the first spelling kept.
pub fn implicit_plugins(ccc: &[u8]) -> Result<Vec<String>, PluginError> {
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for name in BASE_MASTERS {
        if seen.insert(name.to_ascii_lowercase()) {
            names.push(name.to_owned());
        }
    }
    for name in parse_ccc_manifest(ccc)? {
        if seen.insert(name.to_ascii_lowercase()) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Read the TES4 header flag word and `MAST` subrecords.
pub fn read_plugin_facts(bytes: &[u8]) -> Result<PluginFacts, PluginError> {
    read_tes4_facts(bytes, 24)
}

/// Read a classic TES4 record header, whose form-version word is absent, and
/// its `MAST` subrecords.
pub fn read_classic_plugin_facts(bytes: &[u8]) -> Result<PluginFacts, PluginError> {
    read_tes4_facts(bytes, 20)
}

fn read_tes4_facts(bytes: &[u8], header: usize) -> Result<PluginFacts, PluginError> {
    if bytes.len() < header || &bytes[0..4] != b"TES4" {
        return Err(PluginError::UnsupportedTarget);
    }
    let flags = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let end = header
        .checked_add(size)
        .filter(|end| *end <= bytes.len())
        .ok_or(PluginError::UnsupportedTarget)?;
    let mut masters = Vec::new();
    let mut offset = header;
    while offset < end {
        if offset + 6 > end {
            return Err(PluginError::UnsupportedTarget);
        }
        let kind = &bytes[offset..offset + 4];
        let len = u16::from_le_bytes([bytes[offset + 4], bytes[offset + 5]]) as usize;
        offset += 6;
        let data_end = offset
            .checked_add(len)
            .filter(|data_end| *data_end <= end)
            .ok_or(PluginError::UnsupportedTarget)?;
        if kind == b"MAST" {
            let raw = &bytes[offset..data_end];
            let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
            let name = std::str::from_utf8(raw).map_err(|_| PluginError::UnsupportedTarget)?;
            validate_plugin_name(name)?;
            masters.push(name.to_owned());
        }
        offset = data_end;
    }
    Ok(PluginFacts {
        master: flags & 0x1 != 0,
        // Only the modern 24-byte header defines the light flag word bit.
        esl: header == 24 && flags & 0x200 != 0,
        masters,
    })
}

/// Collect the local FormID of every record after the TES4 header record,
/// including records nested in `GRUP` blocks.
///
/// The supported parse covers the top-level record and group grammar; a shape
/// this parser cannot walk is `UnsupportedTarget`. The flag rule reports that
/// as an unavailable eligibility check rather than assuming the plugin is
/// light-compatible.
pub fn read_local_form_ids(bytes: &[u8]) -> Result<Vec<u32>, PluginError> {
    if bytes.len() < 24 || &bytes[0..4] != b"TES4" {
        return Err(PluginError::UnsupportedTarget);
    }
    let size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let start = 24usize
        .checked_add(size)
        .filter(|start| *start <= bytes.len())
        .ok_or(PluginError::UnsupportedTarget)?;
    let mut ids = Vec::new();
    read_record_region(bytes, start, bytes.len(), &mut ids, 0)?;
    Ok(ids)
}

fn read_record_region(
    bytes: &[u8],
    mut offset: usize,
    end: usize,
    ids: &mut Vec<u32>,
    depth: usize,
) -> Result<(), PluginError> {
    if depth > 32 {
        return Err(PluginError::UnsupportedTarget);
    }
    while offset < end {
        let header_end = offset
            .checked_add(24)
            .filter(|header_end| *header_end <= end)
            .ok_or(PluginError::UnsupportedTarget)?;
        let size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]) as usize;
        if &bytes[offset..offset + 4] == b"GRUP" {
            if size < 24 {
                return Err(PluginError::UnsupportedTarget);
            }
            let group_end = offset
                .checked_add(size)
                .filter(|group_end| *group_end <= end)
                .ok_or(PluginError::UnsupportedTarget)?;
            read_record_region(bytes, header_end, group_end, ids, depth + 1)?;
            offset = group_end;
        } else {
            let data_end = header_end
                .checked_add(size)
                .filter(|data_end| *data_end <= end)
                .ok_or(PluginError::UnsupportedTarget)?;
            ids.push(u32::from_le_bytes([
                bytes[offset + 12],
                bytes[offset + 13],
                bytes[offset + 14],
                bytes[offset + 15],
            ]));
            offset = data_end;
        }
    }
    Ok(())
}

/// Generate `plugins.txt` from the reviewed authority inputs.
///
/// `managed` is the reviewed enabled inventory in stable order; `live` is the
/// pre-image whose unrelated entries are preserved.
pub fn generate_plugins_txt(
    load_order: &[LoadOrderEntry],
    managed: &[ManagedPlugin],
    live: &LivePlugins,
    implicit: &[String],
) -> Result<Generated, PluginError> {
    let (entries, ignored_live) = resolve_entries(load_order, managed, live, implicit)?;
    let mut output = Vec::new();
    for entry in &entries {
        if entry.enabled {
            output.push(b'*');
        }
        output.extend_from_slice(&encode_cp1252(&entry.name)?);
        output.push(b'\n');
    }
    Ok(Generated {
        bytes: output,
        entries,
        ignored_live,
    })
}

/// Generate an unstarred, active-only list. CP1252 is preferred; when a name
/// does not fit it, the whole list is written as UTF-8 for the class reader.
pub fn generate_active_plugins_txt(
    load_order: &[LoadOrderEntry],
    managed: &[ManagedPlugin],
    live: &LivePlugins,
    implicit: &[String],
) -> Result<Generated, PluginError> {
    let (entries, ignored_live) = resolve_entries(load_order, managed, live, implicit)?;
    let active: Vec<&EffectivePlugin> = entries.iter().filter(|entry| entry.enabled).collect();
    let encoded = match active
        .iter()
        .map(|entry| encode_cp1252(&entry.name))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(lines) => lines,
        Err(_) => active
            .iter()
            .map(|entry| entry.name.as_bytes().to_vec())
            .collect(),
    };
    let mut output = Vec::new();
    for line in encoded {
        output.extend_from_slice(&line);
        output.push(b'\n');
    }
    Ok(Generated {
        bytes: output,
        entries,
        ignored_live,
    })
}

fn resolve_entries(
    load_order: &[LoadOrderEntry],
    managed: &[ManagedPlugin],
    live: &LivePlugins,
    implicit: &[String],
) -> Result<(Vec<EffectivePlugin>, Vec<String>), PluginError> {
    let implicit_keys: BTreeSet<String> = implicit
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let managed_by_key: BTreeMap<String, &ManagedPlugin> = managed
        .iter()
        .map(|plugin| (plugin.name.to_ascii_lowercase(), plugin))
        .collect();
    if managed_by_key.len() != managed.len() {
        return Err(PluginError::InvalidOrder);
    }
    let load_by_key: BTreeMap<String, &LoadOrderEntry> = load_order
        .iter()
        .map(|entry| (entry.name.to_ascii_lowercase(), entry))
        .collect();
    if load_by_key.len() != load_order.len() {
        return Err(PluginError::InvalidOrder);
    }

    let enabled = |plugin: &ManagedPlugin| {
        load_by_key
            .get(&plugin.name.to_ascii_lowercase())
            .map_or(true, |entry| entry.enabled)
    };
    let is_master = |plugin: &ManagedPlugin| is_master_plugin(&plugin.name, &plugin.facts);

    // A reviewed order that puts a listed dependent above its listed master is
    // refused; grouping is not permission to hoist an authored order.
    let load_position: BTreeMap<String, usize> = load_order
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.name.to_ascii_lowercase(), index))
        .collect();
    for entry in load_order {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) {
            continue;
        }
        let Some(plugin) = managed_by_key.get(&key) else {
            continue;
        };
        if !enabled(plugin) {
            continue;
        }
        for required in &plugin.facts.masters {
            let master_key = required.to_ascii_lowercase();
            if implicit_keys.contains(&master_key) {
                continue;
            }
            let Some(master) = managed_by_key.get(&master_key) else {
                continue;
            };
            let (Some(&master_at), Some(&dependent_at)) =
                (load_position.get(&master_key), load_position.get(&key))
            else {
                continue;
            };
            if master_at >= dependent_at {
                return Err(PluginError::InvalidOrder);
            }
            if is_master(plugin) && !is_master(master) {
                return Err(PluginError::InvalidOrder);
            }
        }
    }

    // Existing load-order entries first, in their declared order.
    let mut masters = Vec::new();
    let mut non_masters = Vec::new();
    let mut placed = BTreeSet::new();
    for entry in load_order {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) {
            continue;
        }
        let Some(plugin) = managed_by_key.get(&key) else {
            continue;
        };
        if !placed.insert(key) {
            continue;
        }
        if is_master(plugin) {
            masters.push((*plugin).clone());
        } else {
            non_masters.push((*plugin).clone());
        }
    }
    // New managed names are appended at the end of their group in stable
    // topological order; ties keep the reviewed inventory order.
    let new: Vec<&ManagedPlugin> = managed
        .iter()
        .filter(|plugin| {
            let key = plugin.name.to_ascii_lowercase();
            !implicit_keys.contains(&key) && !placed.contains(&key)
        })
        .collect();
    let new_masters: Vec<&ManagedPlugin> = new
        .iter()
        .copied()
        .filter(|plugin| is_master(plugin))
        .collect();
    let new_non_masters: Vec<&ManagedPlugin> = new
        .iter()
        .copied()
        .filter(|plugin| !is_master(plugin))
        .collect();
    masters.extend(topological(&new_masters)?);
    non_masters.extend(topological(&new_non_masters)?);

    // Unrelated live entries keep their order, spelling and bit.
    let mut live_masters = Vec::new();
    let mut live_non_masters = Vec::new();
    let mut ignored_live = live.ignored.clone();
    for entry in &live.entries {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) {
            ignored_live.push(entry.name.clone());
            continue;
        }
        if managed_by_key.contains_key(&key) {
            continue;
        }
        // A name the profile still records is profile-controlled even when no
        // enabled mod supplies it now: an explicitly disabled or removed plugin
        // must not survive from the live file.
        if load_by_key.contains_key(&key) {
            continue;
        }
        if has_master_extension(&entry.name) {
            live_masters.push(entry.clone());
        } else {
            live_non_masters.push(entry.clone());
        }
    }

    let mut ordered: Vec<(String, bool)> = Vec::new();
    for entry in &live_masters {
        ordered.push((entry.name.clone(), entry.enabled));
    }
    for plugin in &masters {
        ordered.push((plugin.name.clone(), enabled(plugin)));
    }
    for entry in &live_non_masters {
        ordered.push((entry.name.clone(), entry.enabled));
    }
    for plugin in &non_masters {
        ordered.push((plugin.name.clone(), enabled(plugin)));
    }

    // Legality over enabled managed entries.
    let position: BTreeMap<String, usize> = ordered
        .iter()
        .enumerate()
        .map(|(index, (name, _))| (name.to_ascii_lowercase(), index))
        .collect();
    for plugin in masters.iter().chain(non_masters.iter()) {
        if !enabled(plugin) {
            continue;
        }
        for required in &plugin.facts.masters {
            let key = required.to_ascii_lowercase();
            if implicit_keys.contains(&key) {
                continue;
            }
            let Some(master) = managed_by_key.get(&key) else {
                return Err(PluginError::MissingPrerequisite);
            };
            if !enabled(master) {
                return Err(PluginError::MissingPrerequisite);
            }
            let Some(master_at) = position.get(&key) else {
                return Err(PluginError::InvalidOrder);
            };
            let Some(dependent_at) = position.get(&plugin.name.to_ascii_lowercase()) else {
                return Err(PluginError::InvalidOrder);
            };
            if master_at >= dependent_at {
                return Err(PluginError::InvalidOrder);
            }
        }
    }

    let mut entries = Vec::with_capacity(ordered.len());
    for (name, on) in ordered {
        entries.push(EffectivePlugin {
            name,
            enabled: on,
            implicit: false,
        });
    }
    Ok((entries, ignored_live))
}

/// The effective non-implicit order a `plugin_view` reports: implicit entries
/// first, then managed inventory in effective order, then loadorder-only stale
/// names.
///
/// This is the lenient view order: it applies the same grouping as
/// [`generate_plugins_txt`] but not its missing-master, late-master or cycle
/// enforcement, so a profile with a broken load order can still be viewed and
/// edited. Enforcement stays in generation (Preview/Deploy).
pub fn effective_plugins(
    load_order: &[LoadOrderEntry],
    managed: &[ManagedPlugin],
    implicit: &[String],
) -> Vec<EffectivePlugin> {
    let implicit_keys: BTreeSet<String> = implicit
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let managed_by_key: BTreeMap<String, &ManagedPlugin> = managed
        .iter()
        .map(|plugin| (plugin.name.to_ascii_lowercase(), plugin))
        .collect();
    let load_by_key: BTreeMap<String, &LoadOrderEntry> = load_order
        .iter()
        .map(|entry| (entry.name.to_ascii_lowercase(), entry))
        .collect();
    let enabled = |plugin: &ManagedPlugin| {
        load_by_key
            .get(&plugin.name.to_ascii_lowercase())
            .map_or(true, |entry| entry.enabled)
    };
    let is_master = |plugin: &ManagedPlugin| is_master_plugin(&plugin.name, &plugin.facts);

    let mut rows: Vec<EffectivePlugin> = implicit
        .iter()
        .map(|name| EffectivePlugin {
            name: name.clone(),
            enabled: true,
            implicit: true,
        })
        .collect();
    let mut placed = BTreeSet::new();
    let mut masters = Vec::new();
    let mut non_masters = Vec::new();
    for entry in load_order {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) {
            continue;
        }
        let Some(plugin) = managed_by_key.get(&key) else {
            continue;
        };
        if !placed.insert(key) {
            continue;
        }
        if is_master(plugin) {
            masters.push((*plugin).clone());
        } else {
            non_masters.push((*plugin).clone());
        }
    }
    // Unlisted managed plugins are shown in the same dependency order the
    // generator uses, so saving a view unchanged cannot freeze an inventory
    // order that Preview would then refuse.
    let mut new_masters = Vec::new();
    let mut new_non_masters = Vec::new();
    for plugin in managed {
        let key = plugin.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) || !placed.insert(key) {
            continue;
        }
        if is_master(plugin) {
            new_masters.push(plugin);
        } else {
            new_non_masters.push(plugin);
        }
    }
    let new_masters = topological(&new_masters)
        .unwrap_or_else(|_| new_masters.iter().map(|plugin| (*plugin).clone()).collect());
    let new_non_masters = topological(&new_non_masters).unwrap_or_else(|_| {
        new_non_masters
            .iter()
            .map(|plugin| (*plugin).clone())
            .collect()
    });
    masters.extend(new_masters);
    non_masters.extend(new_non_masters);
    for plugin in masters.into_iter().chain(non_masters) {
        rows.push(EffectivePlugin {
            name: plugin.name.clone(),
            enabled: enabled(&plugin),
            implicit: false,
        });
    }

    let present: BTreeSet<String> = rows
        .iter()
        .map(|row| row.name.to_ascii_lowercase())
        .collect();
    for entry in load_order {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) || present.contains(&key) {
            continue;
        }
        rows.push(EffectivePlugin {
            name: entry.name.clone(),
            enabled: entry.enabled,
            implicit: false,
        });
    }
    rows
}

fn topological(plugins: &[&ManagedPlugin]) -> Result<Vec<ManagedPlugin>, PluginError> {
    let keys: BTreeSet<String> = plugins
        .iter()
        .map(|plugin| plugin.name.to_ascii_lowercase())
        .collect();
    let mut remaining: Vec<&ManagedPlugin> = plugins.to_vec();
    let mut placed = BTreeSet::new();
    let mut ordered = Vec::with_capacity(plugins.len());
    while !remaining.is_empty() {
        let mut progressed = false;
        let mut index = 0;
        while index < remaining.len() {
            let plugin = remaining[index];
            let ready = plugin.facts.masters.iter().all(|master| {
                let key = master.to_ascii_lowercase();
                !keys.contains(&key) || placed.contains(&key)
            });
            if ready {
                placed.insert(plugin.name.to_ascii_lowercase());
                ordered.push((*plugin).clone());
                remaining.remove(index);
                progressed = true;
            } else {
                index += 1;
            }
        }
        if !progressed {
            return Err(PluginError::InvalidOrder);
        }
    }
    Ok(ordered)
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

pub(crate) fn validate_plugin_name(name: &str) -> Result<(), PluginError> {
    if name.is_empty()
        || name.len() > 260
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(PluginError::UnsupportedTarget);
    }
    Ok(())
}

/// Strict CP1252 decoding. The five undefined bytes are invalid.
pub fn decode_cp1252(bytes: &[u8]) -> Result<String, PluginError> {
    let mut output = String::with_capacity(bytes.len());
    for byte in bytes {
        output.push(cp1252_char(*byte)?);
    }
    Ok(output)
}

/// Encode text as CP1252. A character outside the repertoire is
/// `UnsupportedTarget`.
pub fn encode_cp1252(text: &str) -> Result<Vec<u8>, PluginError> {
    let mut output = Vec::with_capacity(text.len());
    for character in text.chars() {
        output.push(cp1252_byte(character)?);
    }
    Ok(output)
}

const CP1252_HIGH: [(u8, char); 27] = [
    (0x80, '\u{20ac}'),
    (0x82, '\u{201a}'),
    (0x83, '\u{0192}'),
    (0x84, '\u{201e}'),
    (0x85, '\u{2026}'),
    (0x86, '\u{2020}'),
    (0x87, '\u{2021}'),
    (0x88, '\u{02c6}'),
    (0x89, '\u{2030}'),
    (0x8a, '\u{0160}'),
    (0x8b, '\u{2039}'),
    (0x8c, '\u{0152}'),
    (0x8e, '\u{017d}'),
    (0x91, '\u{2018}'),
    (0x92, '\u{2019}'),
    (0x93, '\u{201c}'),
    (0x94, '\u{201d}'),
    (0x95, '\u{2022}'),
    (0x96, '\u{2013}'),
    (0x97, '\u{2014}'),
    (0x98, '\u{02dc}'),
    (0x99, '\u{2122}'),
    (0x9a, '\u{0161}'),
    (0x9b, '\u{203a}'),
    (0x9c, '\u{0153}'),
    (0x9e, '\u{017e}'),
    (0x9f, '\u{0178}'),
];

fn cp1252_char(byte: u8) -> Result<char, PluginError> {
    if let Some((_, character)) = CP1252_HIGH.iter().find(|(value, _)| *value == byte) {
        return Ok(*character);
    }
    match byte {
        0x81 | 0x8d | 0x8f | 0x90 | 0x9d => Err(PluginError::UnsupportedTarget),
        _ => Ok(char::from(byte)),
    }
}

fn cp1252_byte(character: char) -> Result<u8, PluginError> {
    if let Some((byte, _)) = CP1252_HIGH.iter().find(|(_, value)| *value == character) {
        return Ok(*byte);
    }
    if (character as u32) < 0x100 {
        let byte = character as u8;
        if !matches!(byte, 0x81 | 0x8d | 0x8f | 0x90 | 0x9d) {
            return Ok(byte);
        }
    }
    Err(PluginError::UnsupportedTarget)
}
