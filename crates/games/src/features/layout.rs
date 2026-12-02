//! Adapter-neutral Data layout mapping for an admitted archive.
//!
//! The rules describe the Bethesda `Data` tree shape only. No title key,
//! install marker or platform state is consulted.

use marduk_core::targets::RelativePath;

const KNOWN_DATA_DIRECTORIES: &[&str] = &[
    "textures",
    "meshes",
    "scripts",
    "sound",
    "music",
    "interface",
    "skse",
    "sfse",
    "f4se",
    "nvse",
    "fose",
    "obse",
    "mcm",
    "materials",
    "shadercache",
    "calientetools",
    "nemesis_engine",
    "dyndolod",
    "planetdata",
    "bindings",
    "src",
    "strings",
    "seq",
    "video",
    "shadersfx",
    "shaders",
    "grass",
    "distantlod",
    "fonts",
    "facegen",
    "lodsettings",
    "lsdata",
    "trees",
    "asi",
    "geometries",
    "bashtags",
    "dialogueviews",
    "terrain",
    "vis",
    "programs",
    "misc",
    "particles",
    "netscriptframework",
    "skyproc patchers",
    "tools",
    "config",
    "menus",
    "source",
    "lightplacer",
    "mapmarkers",
    "reshade-shaders",
    "enbseries",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutMapping {
    None,
    Data,
    Wrapper,
    WrapperData,
    /// An archive-root Lua script retargeted by a declared family policy.
    ReframeworkLua,
    /// A layout retargeted by a registered code-backed transform.
    FamilyLayout,
}

impl LayoutMapping {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Data => "data",
            Self::Wrapper => "wrapper",
            Self::WrapperData => "wrapper_data",
            Self::ReframeworkLua => "reframework_lua",
            Self::FamilyLayout => "family_layout",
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
    map_layout_named(entries, "Data")
}

/// Select one layout relative to a declared data root name.
///
/// A data-only definition declares its own data root. `Data` inside such an
/// archive is an ordinary literal directory, not a wrapper to strip.
pub fn map_layout_named(
    entries: &[RelativePath],
    data_root: &str,
) -> Result<MappedLayout, LayoutError> {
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

    match data_state(&current, data_root) {
        DataState::All => {
            current = strip_data(&current, data_root);
            mapping = LayoutMapping::Data;
        }
        DataState::Mixed => return Err(LayoutError::InvalidPath),
        DataState::None => {
            if let Some(stripped) = wrapper_candidate(&current) {
                if installs_fomod(&stripped) {
                    return Err(LayoutError::UnsupportedInstaller);
                }
                if recognized_wrapper(&stripped, data_root) {
                    current = stripped;
                    mapping = LayoutMapping::Wrapper;
                    match data_state(&current, data_root) {
                        DataState::All => {
                            current = strip_data(&current, data_root);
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

fn data_state(entries: &[String], data_root: &str) -> DataState {
    let root = root_components(data_root);
    if entries.is_empty() || root.is_empty() {
        return DataState::None;
    }
    let mut all = true;
    let mut none = true;
    for entry in entries {
        if has_root_prefix(entry, &root) {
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

fn root_components(data_root: &str) -> Vec<&str> {
    data_root
        .split('/')
        .filter(|component| !component.is_empty())
        .collect()
}

fn has_root_prefix(entry: &str, root: &[&str]) -> bool {
    let mut components = entry.split('/');
    !root.is_empty()
        && root.iter().all(|root| {
            components
                .next()
                .is_some_and(|part| part.eq_ignore_ascii_case(root))
        })
}

fn strip_data(entries: &[String], data_root: &str) -> Vec<String> {
    let depth = root_components(data_root).len();
    entries
        .iter()
        .map(|entry| entry.split('/').skip(depth).collect::<Vec<_>>().join("/"))
        .collect()
}

/// A wrapper is recognized only when stripping it exposes the selected
/// definition's declared root. The compiled `Data` root keeps the broader data
/// directory heuristics; another declared root never treats a literal `Data`
/// directory as a wrapper.
fn recognized_wrapper(entries: &[String], data_root: &str) -> bool {
    if data_root.eq_ignore_ascii_case("Data") {
        looks_like_data(entries, data_root)
    } else {
        matches!(data_state(entries, data_root), DataState::All)
    }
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

fn looks_like_data(entries: &[String], data_root: &str) -> bool {
    entries.iter().any(|entry| {
        let component = leading(entry).unwrap_or(entry.as_str());
        component.eq_ignore_ascii_case(data_root)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(entries: &[&str], root: &str) -> Vec<String> {
        let entries = entries
            .iter()
            .map(|entry| RelativePath::parse(entry).unwrap())
            .collect::<Vec<_>>();
        map_layout_named(&entries, root)
            .unwrap()
            .files
            .into_iter()
            .map(|file| file.target.as_str().to_owned())
            .collect()
    }

    #[test]
    fn a_literal_data_directory_stays_when_another_root_is_declared() {
        assert_eq!(
            mapped(&["Data/textures/a.dds"], "Assets"),
            ["Data/textures/a.dds"]
        );
    }

    #[test]
    fn a_wrapper_around_the_declared_root_is_stripped() {
        assert_eq!(
            mapped(&["Wrapper/Assets/textures/b.dds"], "Assets"),
            ["textures/b.dds"]
        );
    }

    #[test]
    fn a_nested_declared_root_is_stripped_component_wise() {
        assert_eq!(
            mapped(&["Assets/Content/textures/c.dds"], "Assets/Content"),
            ["textures/c.dds"]
        );
    }
}
