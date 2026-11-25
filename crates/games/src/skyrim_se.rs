//! Skyrim Special Edition layout.
//!
//! The marker witness is only an inert regular-file check; it does not open or
//! validate a game binary and grants no write authority.

use marduk_core::root_identity::GameLayout;
use marduk_core::targets::RelativePath;

mod plugins;
pub use plugins::*;

pub const LAYOUT: GameLayout = GameLayout {
    data: "Data",
    markers: &["SkyrimSELauncher.exe", "SkyrimSE.exe"],
};

const KNOWN_DATA_DIRECTORIES: &[&str] = &[
    "textures",
    "meshes",
    "scripts",
    "sound",
    "music",
    "interface",
    "skse",
    "strings",
    "seq",
    "video",
    "shadersfx",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutMapping {
    None,
    Data,
    Wrapper,
    WrapperData,
}

impl LayoutMapping {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Data => "data",
            Self::Wrapper => "wrapper",
            Self::WrapperData => "wrapper_data",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedFile {
    pub source: usize,
    pub target: RelativePath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappedLayout {
    pub mapping: LayoutMapping,
    pub files: Vec<MappedFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    InvalidPath,
    UnsupportedInstaller,
}

/// Select one Data-relative layout for an admitted archive.
///
/// The returned files preserve the admitted source index; mapping never
/// reorders or drops a file.
pub fn map_layout(entries: &[RelativePath]) -> Result<MappedLayout, LayoutError> {
    if entries.iter().any(|entry| {
        entry
            .as_str()
            .eq_ignore_ascii_case("fomod/ModuleConfig.xml")
    }) {
        return Err(LayoutError::UnsupportedInstaller);
    }

    let mut mapping = LayoutMapping::None;
    let mut current: Vec<String> = entries
        .iter()
        .map(|entry| entry.as_str().to_owned())
        .collect();

    match data_state(&current) {
        DataState::All => {
            current = strip_data(&current);
            mapping = LayoutMapping::Data;
        }
        DataState::Mixed => return Err(LayoutError::InvalidPath),
        DataState::None => {
            if let Some(stripped) = wrapper_candidate(&current) {
                if installs_fomod(&stripped) {
                    return Err(LayoutError::UnsupportedInstaller);
                }
                if looks_like_data(&stripped) {
                    current = stripped;
                    mapping = LayoutMapping::Wrapper;
                    match data_state(&current) {
                        DataState::All => {
                            current = strip_data(&current);
                            mapping = LayoutMapping::WrapperData;
                        }
                        DataState::Mixed => return Err(LayoutError::InvalidPath),
                        DataState::None => {}
                    }
                }
            }
        }
    }

    if installs_fomod(&current) {
        return Err(LayoutError::UnsupportedInstaller);
    }
    validate_targets(&current)?;

    let files = current
        .into_iter()
        .enumerate()
        .map(|(source, spelling)| {
            RelativePath::parse(&spelling)
                .map(|target| MappedFile { source, target })
                .map_err(|_| LayoutError::InvalidPath)
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(MappedLayout { mapping, files })
}

enum DataState {
    All,
    Mixed,
    None,
}

fn data_state(entries: &[String]) -> DataState {
    if entries.is_empty() {
        return DataState::None;
    }
    let mut all = true;
    let mut none = true;
    for entry in entries {
        if leading(entry).is_some_and(|component| component.eq_ignore_ascii_case("Data")) {
            none = false;
        } else {
            all = false;
        }
    }
    if all {
        DataState::All
    } else if none {
        DataState::None
    } else {
        DataState::Mixed
    }
}

fn strip_data(entries: &[String]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| {
            entry
                .split_once('/')
                .map_or_else(String::new, |(_, rest)| rest.to_owned())
        })
        .collect()
}

/// One outer directory, shared by every file, that is not itself a known Data
/// directory.
fn wrapper_candidate(entries: &[String]) -> Option<Vec<String>> {
    let first = leading(entries.first()?)?;
    if KNOWN_DATA_DIRECTORIES
        .iter()
        .any(|known| first.eq_ignore_ascii_case(known))
    {
        return None;
    }
    let mut stripped = Vec::with_capacity(entries.len());
    for entry in entries {
        let (component, rest) = entry.split_once('/')?;
        if !component.eq_ignore_ascii_case(first) {
            return None;
        }
        stripped.push(rest.to_owned());
    }
    Some(stripped)
}

fn looks_like_data(entries: &[String]) -> bool {
    entries.iter().any(|entry| {
        let component = leading(entry).unwrap_or(entry.as_str());
        component.eq_ignore_ascii_case("Data")
            || KNOWN_DATA_DIRECTORIES
                .iter()
                .any(|known| component.eq_ignore_ascii_case(known))
            || (entry.split('/').count() == 1 && plugin_extension(component))
    })
}

fn plugin_extension(component: &str) -> bool {
    let extension = component.rsplit_once('.').map(|(_, extension)| extension);
    extension.is_some_and(|extension| {
        extension.eq_ignore_ascii_case("esp")
            || extension.eq_ignore_ascii_case("esm")
            || extension.eq_ignore_ascii_case("esl")
    })
}

fn leading(entry: &str) -> Option<&str> {
    entry.split_once('/').map(|(component, _)| component)
}

fn installs_fomod(entries: &[String]) -> bool {
    entries
        .iter()
        .any(|entry| entry.eq_ignore_ascii_case("fomod/ModuleConfig.xml"))
}

/// The archive contract already rejects these shapes; mapping validates the
/// stripped tree again because stripping can create a new collision.
fn validate_targets(entries: &[String]) -> Result<(), LayoutError> {
    let mut exact = std::collections::HashSet::with_capacity(entries.len());
    let mut folded = std::collections::HashSet::with_capacity(entries.len());
    for entry in entries {
        if entry.is_empty() || !exact.insert(entry.as_str()) {
            return Err(LayoutError::InvalidPath);
        }
        if !folded.insert(entry.to_ascii_lowercase()) {
            return Err(LayoutError::InvalidPath);
        }
    }
    for entry in entries {
        let components = entry.split('/').collect::<Vec<_>>();
        for end in 1..components.len() {
            if exact.contains(components[..end].join("/").as_str()) {
                return Err(LayoutError::InvalidPath);
            }
        }
    }
    Ok(())
}
