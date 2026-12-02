//! Pure Fluffy Mod Manager `modinfo.ini` bundle parser, detector, and selection resolver.

use std::collections::{HashMap, HashSet};

use marduk_core::targets::RelativePath;

const OPTION_METADATA_EXTENSIONS: &[&str] = &[".jpg", ".jpeg", ".png", ".gif", ".bmp", ".webp"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModInfo {
    pub name: String,
    pub version: Option<String>,
    pub category: Option<String>,
    pub name_as_bundle: Option<String>,
    pub addon_for: Option<String>,
    pub dummy_mod: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleOption {
    pub name: String,
    pub dir: String,
    pub dummy_mod: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleGroup {
    pub name: String,
    pub exclusive: bool,
    pub options: Vec<BundleOption>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleLayout {
    pub name: String,
    pub groups: Vec<BundleGroup>,
}

/// Parse a sectionless Fluffy `modinfo.ini` buffer into [`ModInfo`].
///
/// Strips an optional UTF-8 BOM, ignores blank/comment/section lines, trims
/// leading/trailing spaces and tabs on keys and values, and returns `None` if
/// no `key=value` entries were present.
pub fn parse_modinfo(bytes: &[u8]) -> Option<ModInfo> {
    let decoded = String::from_utf8_lossy(bytes);
    let text = decoded.strip_prefix('\u{FEFF}').unwrap_or(&decoded);

    let mut name = String::new();
    let mut version = None;
    let mut category = None;
    let mut name_as_bundle = None;
    let mut addon_for = None;
    let mut dummy_mod = false;
    let mut found_kv = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with(';')
            || (line.starts_with('[') && line.ends_with(']'))
        {
            continue;
        }
        let Some((raw_key, raw_val)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        found_kv = true;
        let val = raw_val.trim();
        let non_empty = (!val.is_empty()).then(|| val.to_owned());

        match key.as_str() {
            "name" => name = val.to_owned(),
            "version" => version = non_empty,
            "category" => category = non_empty,
            "nameasbundle" => name_as_bundle = non_empty,
            "addonfor" => addon_for = non_empty,
            "dummymod" => {
                dummy_mod = matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
            }
            _ => {}
        }
    }

    found_kv.then_some(ModInfo {
        name,
        version,
        category,
        name_as_bundle,
        addon_for,
        dummy_mod,
    })
}

struct ParsedEntry<'a> {
    dir: &'a str,
    folder: &'a str,
    info: ModInfo,
}

impl<'a> ParsedEntry<'a> {
    fn display_name(&self) -> &str {
        if self.info.name.is_empty() {
            self.folder
        } else {
            &self.info.name
        }
    }

    fn key_name(&self) -> String {
        self.display_name().trim().to_ascii_lowercase()
    }

    fn to_option(&self) -> BundleOption {
        BundleOption {
            name: self.display_name().to_owned(),
            dir: self.dir.to_owned(),
            dummy_mod: self.info.dummy_mod,
        }
    }
}

/// Detect a Fluffy `nameasbundle` or `AddonFor` bundle from `(dir, modinfo.ini)` pairs.
///
/// Accepts either root-level sibling directories (`VariantA`) or one shared
/// wrapper directory (`Wrapper/VariantA`), preserving the full relative `dir`
/// in [`BundleOption::dir`] so [`resolve_bundle_selection`] can match archive
/// entries directly.
pub fn detect_bundle(modinfos: &[(&str, &[u8])]) -> Option<BundleLayout> {
    if modinfos.len() < 2 {
        return None;
    }

    let mut normalized_dirs = Vec::with_capacity(modinfos.len());
    for (raw_dir, _) in modinfos {
        let dir = raw_dir.trim_matches('/');
        if dir.is_empty() {
            return None;
        }
        normalized_dirs.push(dir);
    }

    let first_has_slash = normalized_dirs[0].contains('/');
    let mut folders = Vec::with_capacity(modinfos.len());
    if !first_has_slash {
        for &dir in &normalized_dirs {
            if dir.contains('/') {
                return None;
            }
            folders.push(dir);
        }
    } else {
        let (wrapper, _) = normalized_dirs[0].split_once('/')?;
        for &dir in &normalized_dirs {
            let (head, tail) = dir.split_once('/')?;
            if tail.is_empty() || tail.contains('/') || !head.eq_ignore_ascii_case(wrapper) {
                return None;
            }
            folders.push(tail);
        }
    }

    let mut parsed = Vec::with_capacity(modinfos.len());
    for ((&dir, &folder), (_, bytes)) in normalized_dirs.iter().zip(&folders).zip(modinfos) {
        let info = parse_modinfo(bytes)?;
        parsed.push(ParsedEntry { dir, folder, info });
    }

    if parsed.iter().any(|entry| entry.info.addon_for.is_some()) {
        return build_addonfor_layout(&parsed);
    }
    if parsed
        .iter()
        .any(|entry| entry.info.name_as_bundle.is_some())
    {
        return build_nameasbundle_layout(&parsed);
    }

    None
}

fn build_addonfor_layout(entries: &[ParsedEntry<'_>]) -> Option<BundleLayout> {
    let root_names: HashSet<String> = entries
        .iter()
        .filter(|e| e.info.dummy_mod && e.info.addon_for.is_none())
        .map(ParsedEntry::key_name)
        .collect();

    let pointed_at: HashSet<String> = entries
        .iter()
        .filter(|e| !e.info.dummy_mod)
        .filter_map(|e| e.info.addon_for.as_deref())
        .map(|s| s.trim().to_ascii_lowercase())
        .collect();

    let header_names: HashSet<String> = entries
        .iter()
        .filter(|e| e.info.dummy_mod)
        .map(ParsedEntry::key_name)
        .filter(|key| !root_names.contains(key) && pointed_at.contains(key))
        .collect();

    let mut children: HashMap<String, Vec<BundleOption>> = HashMap::new();
    let mut headers: Vec<&ParsedEntry<'_>> = Vec::new();
    let mut standalones: Vec<BundleOption> = Vec::new();

    for entry in entries {
        let key = entry.key_name();
        if root_names.contains(&key) {
            continue;
        }
        if entry.info.dummy_mod {
            headers.push(entry);
            continue;
        }
        let parent = entry
            .info
            .addon_for
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase());
        match parent {
            Some(ref p) if header_names.contains(p) => {
                children
                    .entry(p.clone())
                    .or_default()
                    .push(entry.to_option());
            }
            _ => standalones.push(entry.to_option()),
        }
    }

    let bundle_name = entries
        .iter()
        .find(|e| e.info.dummy_mod && e.info.addon_for.is_none())
        .map(|e| e.display_name().to_owned())
        .or_else(|| {
            entries
                .iter()
                .find_map(|e| e.info.addon_for.clone())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| "Bundle".to_owned());

    let mut groups = Vec::new();
    for header in headers {
        let h_key = header.key_name();
        let Some(opts) = children.remove(&h_key) else {
            continue;
        };
        if opts.is_empty() {
            continue;
        }
        groups.push(BundleGroup {
            name: header.display_name().to_owned(),
            exclusive: true,
            options: sort_options(opts),
        });
    }

    if !standalones.is_empty() {
        groups.push(BundleGroup {
            name: bundle_name.clone(),
            exclusive: false,
            options: sort_options(standalones),
        });
    }

    if !groups
        .iter()
        .any(|g| g.options.iter().any(|o| !o.dummy_mod))
    {
        return None;
    }

    Some(BundleLayout {
        name: bundle_name,
        groups,
    })
}

fn build_nameasbundle_layout(entries: &[ParsedEntry<'_>]) -> Option<BundleLayout> {
    let mut group_order: Vec<String> = Vec::new();
    let mut display_names: HashMap<String, String> = HashMap::new();
    let mut grouped: HashMap<String, Vec<BundleOption>> = HashMap::new();
    let mut standalones: Vec<BundleOption> = Vec::new();

    for entry in entries {
        let Some(bundle) = entry.info.name_as_bundle.as_deref() else {
            standalones.push(entry.to_option());
            continue;
        };
        let key = bundle.to_ascii_lowercase();
        if !display_names.contains_key(&key) {
            display_names.insert(key.clone(), bundle.to_owned());
            group_order.push(key.clone());
        }
        grouped.entry(key).or_default().push(entry.to_option());
    }

    let primary_name = group_order
        .iter()
        .max_by_key(|k| grouped.get(*k).map_or(0, Vec::len))
        .and_then(|k| display_names.get(k))
        .cloned()
        .unwrap_or_else(|| "Bundle".to_owned());

    let mut groups: Vec<BundleGroup> = group_order
        .into_iter()
        .filter_map(|key| {
            let opts = grouped.remove(&key)?;
            let name = display_names.remove(&key)?;
            Some(BundleGroup {
                name,
                exclusive: true,
                options: sort_options(opts),
            })
        })
        .collect();

    if !standalones.is_empty() {
        let name = if primary_name.is_empty() {
            "Other".to_owned()
        } else {
            format!("{primary_name} - Other")
        };
        groups.push(BundleGroup {
            name,
            exclusive: false,
            options: sort_options(standalones),
        });
    }

    if !groups
        .iter()
        .any(|g| g.options.iter().any(|o| !o.dummy_mod))
    {
        return None;
    }

    Some(BundleLayout {
        name: primary_name,
        groups,
    })
}

fn label_sort_key(index: usize, name: &str) -> (u8, String, u32, usize) {
    let trimmed = name.trim_start();
    let word_len = trimmed
        .bytes()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    if word_len == 0 {
        return (0, String::new(), 0, index);
    }
    let word = &trimmed[..word_len];
    let after_word = &trimmed[word_len..];
    let ws1 = after_word
        .bytes()
        .take_while(|b| b.is_ascii_whitespace())
        .count();
    if ws1 == 0 {
        return (0, String::new(), 0, index);
    }
    let mut rest = &after_word[ws1..];
    if rest
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("option"))
    {
        let after_opt = &rest[6..];
        let ws2 = after_opt
            .bytes()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        if ws2 > 0 {
            rest = &after_opt[ws2..];
        }
    }
    let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 {
        return (0, String::new(), 0, index);
    }
    if rest[digit_len..]
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return (0, String::new(), 0, index);
    }
    let Ok(num) = rest[..digit_len].parse::<u32>() else {
        return (0, String::new(), 0, index);
    };
    (1, word.to_ascii_lowercase(), num, index)
}

fn sort_options(options: Vec<BundleOption>) -> Vec<BundleOption> {
    let mut keyed: Vec<_> = options
        .into_iter()
        .enumerate()
        .map(|(idx, opt)| (label_sort_key(idx, &opt.name), opt))
        .collect();
    keyed.sort_by(|(a, _), (b, _)| a.cmp(b));
    keyed.into_iter().map(|(_, opt)| opt).collect()
}

/// Return the default selected option directories for `layout`:
/// the first non-dummy option in each exclusive group plus all non-dummy
/// standalone optional directories.
pub fn default_selected_dirs(layout: &BundleLayout) -> Vec<&str> {
    let mut selected = Vec::new();
    for group in &layout.groups {
        if group.exclusive {
            if let Some(first) = group.options.iter().find(|opt| !opt.dummy_mod) {
                selected.push(first.dir.as_str());
            }
        } else {
            for opt in &group.options {
                if !opt.dummy_mod {
                    selected.push(opt.dir.as_str());
                }
            }
        }
    }
    selected
}

fn is_option_metadata(rel_tail: &str) -> bool {
    if rel_tail.contains('/') {
        return false;
    }
    if rel_tail.eq_ignore_ascii_case("modinfo.ini") {
        return true;
    }
    let lower = rel_tail.to_ascii_lowercase();
    OPTION_METADATA_EXTENSIONS
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn strip_dir_prefix<'a>(dir: &str, entry: &'a str) -> Option<&'a str> {
    let prefix = dir.trim_matches('/');
    if prefix.is_empty() {
        return None;
    }
    let head = entry.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    entry[prefix.len()..]
        .strip_prefix('/')
        .filter(|tail| !tail.is_empty())
}

/// Resolve archive `entries` for `selected_dirs` within `layout`.
///
/// Skips `Dummymod=True` options, unselected options, and per-option Fluffy
/// bookkeeping (`modinfo.ini` and option-root images), strips each selected
/// option's directory prefix, and orders exclusive base/group options before
/// standalone optionals so later optionals override earlier files on conflict.
pub fn resolve_bundle_selection(
    layout: &BundleLayout,
    selected_dirs: &[&str],
    entries: &[RelativePath],
) -> Vec<(usize, RelativePath)> {
    let selected_set: Vec<&str> = selected_dirs
        .iter()
        .map(|dir| dir.trim_matches('/'))
        .filter(|dir| !dir.is_empty())
        .collect();
    let is_selected = |dir: &str| -> bool {
        let normalized = dir.trim_matches('/');
        selected_set
            .iter()
            .any(|cand| cand.eq_ignore_ascii_case(normalized))
    };

    let ordered_dirs: Vec<&str> = layout
        .groups
        .iter()
        .filter(|g| g.exclusive)
        .chain(layout.groups.iter().filter(|g| !g.exclusive))
        .flat_map(|g| g.options.iter())
        .filter(|opt| !opt.dummy_mod && is_selected(&opt.dir))
        .map(|opt| opt.dir.as_str())
        .collect();

    let mut slots: Vec<Option<(usize, RelativePath)>> = Vec::new();
    let mut seen_slot: HashMap<String, usize> = HashMap::new();

    for dir in ordered_dirs {
        for (idx, entry) in entries.iter().enumerate() {
            let Some(tail) = strip_dir_prefix(dir, entry.as_str()) else {
                continue;
            };
            if is_option_metadata(tail) {
                continue;
            }
            let Ok(target) = RelativePath::parse(tail) else {
                continue;
            };
            let key = target.as_str().to_ascii_lowercase();
            if let Some(prev_slot) = seen_slot.get(&key).copied() {
                slots[prev_slot] = None;
            }
            let slot = slots.len();
            seen_slot.insert(key, slot);
            slots.push(Some((idx, target)));
        }
    }

    slots.into_iter().flatten().collect()
}
