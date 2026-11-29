use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Classic,
    OpenMw,
}

/// Independent observations from scoped asset and runtime review.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VariantEvidence {
    pub morrowind_assets: bool,
    pub classic_runtime: bool,
    pub openmw_engine: bool,
    pub openmw_config: bool,
}

const DATA_EXTENSIONS: [&str; 6] = ["esm", "esp", "omwaddon", "omwgame", "omwscripts", "bsa"];

const RESOURCE_DIRECTORIES: [&str; 13] = [
    "bookart", "fonts", "icons", "l10n", "meshes", "music", "mygui", "scripts", "shaders", "sound",
    "splash", "textures", "video",
];

/// Variant candidates, not a registration or an automatic selection.
pub fn variant_candidates(evidence: VariantEvidence) -> Vec<Variant> {
    if !evidence.morrowind_assets {
        return Vec::new();
    }
    let mut candidates = Vec::with_capacity(2);
    if evidence.classic_runtime {
        candidates.push(Variant::Classic);
    }
    if evidence.openmw_engine && evidence.openmw_config {
        candidates.push(Variant::OpenMw);
    }
    candidates
}

/// Candidate data roots in an admitted file tree. `None` denotes the tree root.
pub fn data_directory_candidates(files: &[RelativePath]) -> Vec<Option<RelativePath>> {
    let mut candidates: Vec<Option<RelativePath>> = Vec::new();
    for file in files {
        let Some(root) = data_root(file.as_str()) else {
            continue;
        };
        let candidate = if root.is_empty() {
            None
        } else {
            match RelativePath::parse(&root) {
                Ok(path) => Some(path),
                Err(_) => continue,
            }
        };
        if !candidates.contains(&candidate) {
            candidates.push(candidate);
        }
    }
    candidates.sort_by(|left, right| match (left, right) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (Some(_), None) => std::cmp::Ordering::Greater,
        (Some(left), Some(right)) => left.as_str().cmp(right.as_str()),
    });
    candidates
}

/// The directory a payload file names as its data root. A recognized resource
/// directory stops the descent: its contents belong to that root, not to a
/// deeper one.
fn data_root(path: &str) -> Option<String> {
    let components: Vec<&str> = path.split('/').collect();
    let filename = *components.last()?;
    if let Some(index) = components[..components.len() - 1]
        .iter()
        .position(|component| is_resource_directory(component))
    {
        return Some(components[..index].join("/"));
    }
    if has_data_extension(filename) {
        return Some(components[..components.len() - 1].join("/"));
    }
    None
}

fn has_data_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, extension)| {
        DATA_EXTENSIONS
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
    })
}

fn is_resource_directory(name: &str) -> bool {
    RESOURCE_DIRECTORIES
        .iter()
        .any(|candidate| candidate.eq_ignore_ascii_case(name))
}

/// Data evidence for subpackages already identified by archive review.
pub fn accepts_bain(files: &[RelativePath], subpackages: &[RelativePath]) -> bool {
    if files.iter().any(|file| is_simple_data_root(file.as_str())) {
        return false;
    }
    let mut distinct: Vec<&str> = Vec::new();
    for subpackage in subpackages {
        if !distinct.contains(&subpackage.as_str()) {
            distinct.push(subpackage.as_str());
        }
    }
    distinct.len() >= 2
        && distinct
            .iter()
            .all(|subpackage| has_immediate_data(files, subpackage))
}

fn is_simple_data_root(path: &str) -> bool {
    let mut components = path.split('/');
    let first = components.next().unwrap_or_default();
    if components.next().is_some() {
        is_resource_directory(first)
    } else {
        has_data_extension(first)
    }
}

fn has_immediate_data(files: &[RelativePath], subpackage: &str) -> bool {
    files.iter().any(|file| {
        let Some(remainder) = file.as_str().strip_prefix(subpackage) else {
            return false;
        };
        let Some(remainder) = remainder.strip_prefix('/') else {
            return false;
        };
        let mut components = remainder.split('/');
        let first = components.next().unwrap_or_default();
        if first.is_empty() {
            return false;
        }
        if components.next().is_some() {
            is_resource_directory(first)
        } else {
            has_data_extension(first)
        }
    })
}

/// Path inputs supplied by the caller, not detected by the family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserDataSource<'a> {
    Linux {
        home: Option<&'a Path>,
        xdg_data_home: Option<&'a Path>,
    },
    Windows {
        documents: &'a Path,
    },
    Flatpak {
        home: &'a Path,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserDataRoots {
    pub saves: PathBuf,
    pub data_local: PathBuf,
}

/// Default root candidates, without config evaluation or filesystem access.
pub fn user_data_roots(source: UserDataSource<'_>) -> Option<UserDataRoots> {
    let base = match source {
        UserDataSource::Linux {
            home,
            xdg_data_home,
        } => match xdg_data_home {
            Some(path) if !path.as_os_str().is_empty() => {
                if !path.is_absolute() {
                    return None;
                }
                path.join("openmw")
            }
            _ => {
                let home = home?;
                if !home.is_absolute() {
                    return None;
                }
                home.join(".local/share/openmw")
            }
        },
        UserDataSource::Windows { documents } => {
            if !documents.is_absolute() {
                return None;
            }
            documents.join("My Games/OpenMW")
        }
        UserDataSource::Flatpak { home } => {
            if !home.is_absolute() {
                return None;
            }
            home.join(".var/app/org.openmw.OpenMW/data/openmw")
        }
    };
    Some(UserDataRoots {
        saves: base.join("saves"),
        data_local: base.join("data"),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchPreference {
    ManagedPlay,
    LauncherPreferred,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchProgram<'a> {
    Engine(&'a Path),
    Launcher(&'a Path),
}

/// Choose between programs reviewed for the named roles, without launching.
pub fn preferred_launch_program<'a>(
    preference: LaunchPreference,
    engine: Option<&'a Path>,
    launcher: Option<&'a Path>,
) -> Option<LaunchProgram<'a>> {
    match preference {
        LaunchPreference::ManagedPlay => engine.map(LaunchProgram::Engine),
        LaunchPreference::LauncherPreferred => launcher
            .map(LaunchProgram::Launcher)
            .or_else(|| engine.map(LaunchProgram::Engine)),
    }
}
