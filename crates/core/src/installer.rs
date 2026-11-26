//! Data model for the [installer session contract](../../../docs/contracts/m3-installer-sessions.md).

use std::collections::{BTreeMap, BTreeSet};

use crate::{import::SelectiveMapping, targets::RelativePath};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallerFormat {
    Fomod,
    Bain,
}

/// Zero-based document ordinals, independent of display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OptionId {
    pub step: u16,
    pub group: u16,
    pub option: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerDefinition {
    pub format: InstallerFormat,
    pub dependency: Option<Condition>,
    /// Files independent of selecting an option, including conditional file installs.
    pub required_files: Vec<FileMapping>,
    pub steps: Vec<InstallerStep>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerStep {
    pub label: String,
    /// Presentation rank among siblings. Definitions keep their document order.
    pub display_order: u16,
    pub visible_if: Option<Condition>,
    pub groups: Vec<InstallerGroup>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerGroup {
    pub label: String,
    pub display_order: u16,
    pub cardinality: GroupCardinality,
    pub options: Vec<InstallerOption>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupCardinality {
    Any,
    All,
    ExactlyOne,
    AtMostOne,
    AtLeastOne,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerOption {
    pub label: String,
    pub display_order: u16,
    pub state: OptionStateRule,
    pub files: Vec<FileMapping>,
    pub flags: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionStateRule {
    Static(OptionState),
    Conditional {
        default: OptionState,
        /// The first satisfied pattern supplies the state.
        patterns: Vec<(Condition, OptionState)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionState {
    Required,
    Recommended,
    Optional,
    NotUsable,
    CouldBeUsable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    And(Vec<Condition>),
    Or(Vec<Condition>),
    Mod {
        name: String,
        state: DependencyState,
    },
    File {
        path: RelativePath,
        state: DependencyState,
    },
    Flag {
        name: String,
        /// Compare against the current flag value, or `""` when absent.
        value: String,
    },
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DependencyState {
    Active,
    Inactive,
    Missing,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMapping {
    pub paths: MappingPaths,
    pub priority: i32,
    /// Definition-wide document ordinal, independent of display order.
    pub declaration: u32,
    pub condition: Option<Condition>,
    /// FOMOD `alwaysInstall` for files of a visible option.
    pub always_install: bool,
    /// FOMOD `installIfUsable` for files of a visible option.
    pub install_if_usable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingPaths {
    File {
        source: RelativePath,
        destination: RelativePath,
    },
    Folder {
        /// `None` is the admitted root.
        source: Option<RelativePath>,
        /// `None` is the Data root.
        destination: Option<RelativePath>,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallerInputs {
    /// In admitted source-index order.
    pub admitted_names: Vec<RelativePath>,
    pub profile: InstallerProfile,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallerProfile {
    /// Presence means installed; the value is the active bit.
    pub mods: BTreeMap<String, bool>,
    /// Present paths paired with their active bit.
    pub files: Vec<(RelativePath, bool)>,
    pub flags: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerView {
    /// Visible options in display order.
    pub visible: Vec<OptionId>,
    /// Visible options the user can change.
    pub enabled: BTreeSet<OptionId>,
    pub required: BTreeSet<OptionId>,
    /// Effective selections for visible options, not the saved desired choices.
    pub selected: BTreeMap<OptionId, bool>,
    pub violations: Vec<InstallerViolation>,
    pub mapping: Option<SelectiveMapping>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerViolation {
    ModuleDependencyUnsatisfied,
    OptionUnavailable {
        option: OptionId,
    },
    Cardinality {
        step: u16,
        group: u16,
        rule: GroupCardinality,
        selected: usize,
        available: usize,
    },
    NoOutputs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerError {
    InvalidPath,
    UnsupportedInstaller,
}

pub fn evaluate_installer(
    _definition: &InstallerDefinition,
    _inputs: &InstallerInputs,
    _choices: &BTreeMap<OptionId, bool>,
) -> Result<InstallerView, InstallerError> {
    Err(InstallerError::UnsupportedInstaller)
}
