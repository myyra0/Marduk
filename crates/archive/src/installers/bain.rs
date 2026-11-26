use std::collections::BTreeMap;

use marduk_core::{
    installer::{
        FileMapping, GroupCardinality, InstallerDefinition, InstallerError, InstallerFormat,
        InstallerGroup, InstallerOption, InstallerStep, MappingPaths, OptionState, OptionStateRule,
    },
    targets::RelativePath,
};

use super::detect_fomod_marker;

const DATA_DIRS: &[&str] = &[
    "meshes",
    "textures",
    "sound",
    "music",
    "video",
    "ini",
    "scripts",
    "interface",
    "strings",
    "shaders",
    "materials",
    "sdf",
    "trees",
    "facegen",
    "distantlod",
    "lodsettings",
    "menus",
    "fonts",
    "dialogueviews",
    "grass",
    "seq",
    "asi",
    "calientetools",
    "skse",
    "obse",
    "f4se",
    "nvse",
    "mwse",
    "source",
    "tools",
    "docs",
];

const DATA_EXTENSIONS: &[&str] = &[
    ".esp",
    ".esm",
    ".esu",
    ".esl",
    ".bsa",
    ".ba2",
    ".bsl",
    ".ckm",
    ".csv",
    ".ini",
    ".modgroups",
    ".toml",
    ".omwaddon",
    ".omwscripts",
    ".omwgame",
];

const MIN_NUMBERED_SUBPACKAGES: usize = 2;

const ROOT_ANCILLARY: &[&str] = &["docs", "images", "screenshots"];

const DOC_EXTENSIONS: &[&str] = &[
    ".txt", ".rtf", ".htm", ".html", ".doc", ".docx", ".odt", ".mht", ".pdf", ".css", ".xls",
    ".xlsx", ".ods", ".odp", ".ppt", ".pptx", ".md", ".rst", ".url",
];

struct Package<'a> {
    folder: &'a str,
    label: &'a str,
    priority: i32,
    declaration: u32,
}

pub fn detect_bain(names: &[RelativePath]) -> Result<Option<InstallerDefinition>, InstallerError> {
    if detect_fomod_marker(names)?.is_some() {
        return Ok(None);
    }

    let mut directories: BTreeMap<&str, Vec<&RelativePath>> = BTreeMap::new();
    for name in names {
        let mut components = name.as_str().split('/');
        let first = components.next().unwrap_or_default();
        if components.next().is_none() {
            let extension = extension(first);
            if DATA_EXTENSIONS.contains(&extension.as_str()) {
                return Ok(None);
            }
            continue;
        }
        let first_lower = first.to_ascii_lowercase();
        if ROOT_ANCILLARY.contains(&first_lower.as_str()) {
            continue;
        }
        if DATA_DIRS.contains(&first_lower.as_str()) {
            return Ok(None);
        }
        directories.entry(first).or_default().push(name);
    }

    let mut packages = Vec::new();
    for (folder, entries) in directories {
        let Some((priority, label)) = numbered_prefix(folder) else {
            return Ok(None);
        };
        if !looks_like_subpackage(&entries) {
            return Ok(None);
        }
        packages.push(Package {
            folder,
            label,
            priority,
            declaration: 0,
        });
    }

    packages.sort_by(|left, right| {
        left.priority.cmp(&right.priority).then_with(|| {
            left.folder
                .to_ascii_lowercase()
                .cmp(&right.folder.to_ascii_lowercase())
        })
    });
    if packages.len() < MIN_NUMBERED_SUBPACKAGES {
        return Ok(None);
    }

    let mut options = Vec::with_capacity(packages.len());
    for (index, package) in packages.iter_mut().enumerate() {
        package.declaration = index as u32;
        options.push(InstallerOption {
            label: package.label.to_owned(),
            display_order: index as u16,
            state: OptionStateRule::Static(OptionState::Optional),
            files: vec![FileMapping {
                paths: MappingPaths::Folder {
                    source: Some(
                        RelativePath::parse(package.folder)
                            .map_err(|_| InstallerError::UnsupportedInstaller)?,
                    ),
                    destination: None,
                },
                priority: package.priority,
                declaration: package.declaration,
                condition: None,
                always_install: false,
                install_if_usable: false,
            }],
            flags: BTreeMap::new(),
        });
    }

    Ok(Some(InstallerDefinition {
        format: InstallerFormat::Bain,
        dependency: None,
        required_files: Vec::new(),
        steps: vec![InstallerStep {
            label: "Packages".to_owned(),
            display_order: 0,
            visible_if: None,
            groups: vec![InstallerGroup {
                label: "Packages".to_owned(),
                display_order: 0,
                cardinality: GroupCardinality::AtLeastOne,
                options,
            }],
        }],
    }))
}

fn numbered_prefix(folder: &str) -> Option<(i32, &str)> {
    let digits = folder.bytes().take_while(u8::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let mut separator = digits;
    while folder
        .as_bytes()
        .get(separator)
        .is_some_and(u8::is_ascii_alphabetic)
    {
        separator += 1;
    }
    let boundary = folder.as_bytes().get(separator)?;
    if !matches!(*boundary, b' ' | b'_' | b'.' | b'-') {
        return None;
    }
    let label = folder[separator + 1..].trim();
    if label.is_empty() {
        return None;
    }
    let value = folder[..digits].parse::<i32>().ok()?;
    Some((value, label))
}

fn looks_like_subpackage(entries: &[&RelativePath]) -> bool {
    entries.iter().any(|name| {
        let remainder = name.as_str().split_once('/').map(|(_, rest)| rest);
        let Some(remainder) = remainder else {
            return false;
        };
        if let Some((first, _)) = remainder.split_once('/') {
            return DATA_DIRS.contains(&first.to_ascii_lowercase().as_str());
        }
        let extension = extension(remainder);
        DATA_EXTENSIONS.contains(&extension.as_str())
            || DOC_EXTENSIONS.contains(&extension.as_str())
    })
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, extension)| format!(".{}", extension.to_ascii_lowercase()))
        .unwrap_or_default()
}
