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

/// Variant candidates, not a registration or an automatic selection.
pub fn variant_candidates(_evidence: VariantEvidence) -> Vec<Variant> {
    Vec::new()
}

/// Candidate data roots in an admitted file tree. `None` denotes the tree root.
pub fn data_directory_candidates(_files: &[RelativePath]) -> Vec<Option<RelativePath>> {
    Vec::new()
}

/// Data evidence for subpackages already identified by archive review.
pub fn accepts_bain(_files: &[RelativePath], _subpackages: &[RelativePath]) -> bool {
    false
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
pub fn user_data_roots(_source: UserDataSource<'_>) -> Option<UserDataRoots> {
    None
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
    _preference: LaunchPreference,
    _engine: Option<&'a Path>,
    _launcher: Option<&'a Path>,
) -> Option<LaunchProgram<'a>> {
    None
}
