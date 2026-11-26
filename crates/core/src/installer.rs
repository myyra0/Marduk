//! Data model for the [installer session contract](../../../docs/contracts/m3-installer-sessions.md).

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use crate::{import::SelectiveMapping, targets::RelativePath};

/// Bound distinct expanded destinations to the M1 archive-entry budget
/// (`M1_ZIP_LIMITS.max_entries`). Refuse before retaining another winner or
/// allocating the flattened mapping; a replacement does not consume a slot.
pub const MAX_INSTALLER_OUTPUTS: usize = 10_000;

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
    Shared(Arc<Condition>),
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
    OutputLimitExceeded,
}

/// Evaluate one parsed installer against a bound profile snapshot and the
/// user's desired choices, without touching the filesystem.
///
/// Steps, groups and options are presented in display order; their document
/// ordinals are the stable [`OptionId`]s. Flags apply only from selected
/// options of visible steps, layered over the profile's own flags, so a hidden
/// branch cannot leak a selection into the choices that follow it.
pub fn evaluate_installer(
    definition: &InstallerDefinition,
    inputs: &InstallerInputs,
    choices: &BTreeMap<OptionId, bool>,
) -> Result<InstallerView, InstallerError> {
    if !definition_is_supported(definition) {
        return Err(InstallerError::UnsupportedInstaller);
    }

    let profile = &inputs.profile;
    // Option flags join the profile flags as visible steps are evaluated.
    let mut flags = profile.flags.clone();
    let mut violations = Vec::new();

    // The module gate is decided before any choice, against the bound
    // profile alone.
    let dependency_failed = definition
        .dependency
        .as_ref()
        .is_some_and(|dependency| !condition_holds(dependency, &flags, profile));
    if dependency_failed {
        violations.push(InstallerViolation::ModuleDependencyUnsatisfied);
    }

    let mut step_order: Vec<usize> = (0..definition.steps.len()).collect();
    step_order.sort_by_key(|&index| (definition.steps[index].display_order, index));

    let mut visible = Vec::new();
    let mut enabled = BTreeSet::new();
    let mut required = BTreeSet::new();
    let mut selected = BTreeMap::new();
    let mut evaluated: Vec<(&InstallerOption, OptionState, bool)> = Vec::new();

    for step_index in step_order {
        let step = &definition.steps[step_index];
        if step
            .visible_if
            .as_ref()
            .is_some_and(|condition| !condition_holds(condition, &flags, profile))
        {
            continue;
        }

        // States resolve against the flags visible before this step; this
        // step's own selections only unlock later steps.
        let step_flags = flags.clone();
        let mut step_flags_update = Vec::new();

        let mut group_order: Vec<usize> = (0..step.groups.len()).collect();
        group_order.sort_by_key(|&index| (step.groups[index].display_order, index));

        for group_index in group_order {
            let group = &step.groups[group_index];
            let locked_group = group.cardinality == GroupCardinality::All;
            let rule = effective_cardinality(group);
            let single_select = matches!(
                rule,
                GroupCardinality::ExactlyOne | GroupCardinality::AtMostOne
            );
            let mut group_selected = 0;

            let mut option_order: Vec<usize> = (0..group.options.len()).collect();
            option_order.sort_by_key(|&index| (group.options[index].display_order, index));
            let states: Vec<OptionState> = group
                .options
                .iter()
                .map(|option| resolve_state(&option.state, &step_flags, profile))
                .collect();
            let has_explicit = group.options.iter().enumerate().any(|(option_index, _)| {
                choices.contains_key(&OptionId {
                    step: step_index as u16,
                    group: group_index as u16,
                    option: option_index as u16,
                })
            });
            // A single-select group opens with one group-level default: the
            // first recommended option in display order, or, when the group
            // requires one, the first selectable option. A locked required
            // option or any explicit user choice replaces that default.
            let default_pick = if single_select && !has_explicit {
                let required_exists = states.contains(&OptionState::Required);
                if required_exists {
                    None
                } else {
                    option_order
                        .iter()
                        .copied()
                        .find(|&option_index| states[option_index] == OptionState::Recommended)
                        .or_else(|| {
                            (rule == GroupCardinality::ExactlyOne)
                                .then(|| {
                                    option_order.iter().copied().find(|&option_index| {
                                        states[option_index] != OptionState::NotUsable
                                    })
                                })
                                .flatten()
                        })
                }
            } else {
                None
            };

            for option_index in option_order {
                let option = &group.options[option_index];
                let id = OptionId {
                    step: step_index as u16,
                    group: group_index as u16,
                    option: option_index as u16,
                };
                let state = states[option_index];
                let is_selected = if locked_group {
                    true
                } else if state == OptionState::Required {
                    true
                } else if state == OptionState::NotUsable {
                    if choices.get(&id).copied().unwrap_or(false) {
                        violations.push(InstallerViolation::OptionUnavailable { option: id });
                    }
                    false
                } else if single_select {
                    if has_explicit {
                        choices.get(&id).copied().unwrap_or(false)
                    } else {
                        default_pick == Some(option_index)
                    }
                } else {
                    choices
                        .get(&id)
                        .copied()
                        .unwrap_or(state == OptionState::Recommended)
                };

                if locked_group || state == OptionState::Required {
                    required.insert(id);
                }
                if !locked_group
                    && matches!(
                        state,
                        OptionState::Recommended
                            | OptionState::Optional
                            | OptionState::CouldBeUsable
                    )
                {
                    enabled.insert(id);
                }

                visible.push(id);
                selected.insert(id, is_selected);
                evaluated.push((option, state, is_selected));
                if is_selected {
                    group_selected += 1;
                    step_flags_update.extend(
                        option
                            .flags
                            .iter()
                            .map(|(name, value)| (name.clone(), value.clone())),
                    );
                }
            }

            // NotUsable options are not choices, so they do not count toward
            // an ordinary group's availability. `All` still locks every row.
            let available = if locked_group {
                group.options.len()
            } else {
                states
                    .iter()
                    .filter(|state| **state != OptionState::NotUsable)
                    .count()
            };
            if !cardinality_holds(rule, group_selected, available) {
                violations.push(InstallerViolation::Cardinality {
                    step: step_index as u16,
                    group: group_index as u16,
                    rule,
                    selected: group_selected,
                    available,
                });
            }
        }

        flags.extend(step_flags_update);
    }

    // A failed module dependency withholds the plan without expanding it, so
    // an output conflict in a refused installer is not reported instead.
    if dependency_failed {
        return Ok(InstallerView {
            visible,
            enabled,
            required,
            selected,
            violations,
            mapping: None,
        });
    }

    let mut candidates: Vec<&FileMapping> = definition
        .required_files
        .iter()
        .filter(|file| file_condition_holds(file, &flags, profile))
        .collect();
    for (option, state, is_selected) in &evaluated {
        for file in &option.files {
            let installs = *is_selected
                || file.always_install
                || (file.install_if_usable && *state != OptionState::NotUsable);
            if installs && file_condition_holds(file, &flags, profile) {
                candidates.push(file);
            }
        }
    }

    // Highest priority wins an intentional same-target collision; the later
    // declaration wins a tie. Targets are visited one at a time so a folder
    // cannot materialise its list after the destination budget is spent;
    // replacing a winner consumes no slot.
    let mut winners: BTreeMap<String, (i32, u32, usize, RelativePath)> = BTreeMap::new();
    for mapping in candidates {
        visit_expanded_mapping(mapping, inputs, |source, target| {
            let key = target.as_str().to_owned();
            if let Some(current) = winners.get(&key) {
                if (mapping.priority, mapping.declaration) >= (current.0, current.1) {
                    winners.insert(key, (mapping.priority, mapping.declaration, source, target));
                }
            } else if winners.len() >= MAX_INSTALLER_OUTPUTS {
                return Err(InstallerError::OutputLimitExceeded);
            } else {
                winners.insert(key, (mapping.priority, mapping.declaration, source, target));
            }
            Ok(())
        })?;
    }

    let mut targets_by_entry: Vec<Vec<(u32, i32, RelativePath)>> =
        vec![Vec::new(); inputs.admitted_names.len()];
    for (priority, declaration, source, target) in winners.into_values() {
        targets_by_entry[source].push((declaration, priority, target));
    }
    let targets_by_entry: Vec<Vec<RelativePath>> = targets_by_entry
        .into_iter()
        .map(|mut targets| {
            targets.sort_by(|left, right| {
                (left.0, left.1, left.2.as_str()).cmp(&(right.0, right.1, right.2.as_str()))
            });
            targets.into_iter().map(|(_, _, target)| target).collect()
        })
        .collect();

    let has_outputs = targets_by_entry.iter().any(|targets| !targets.is_empty());
    let mapping = SelectiveMapping {
        label: match definition.format {
            InstallerFormat::Fomod => "fomod".to_owned(),
            InstallerFormat::Bain => "bain".to_owned(),
        },
        targets_by_entry,
    };
    if has_outputs {
        // Lengths and extent caps are the stage's concern; this call only
        // reuses the canonical-spelling and file/directory shape checks.
        let lengths = vec![0u64; mapping.targets_by_entry.len()];
        mapping
            .resolve_outputs(&lengths, u64::MAX, u64::MAX)
            .map_err(|_| InstallerError::InvalidPath)?;
    }

    let mapping = if !violations.is_empty() {
        None
    } else if has_outputs {
        Some(mapping)
    } else {
        violations.push(InstallerViolation::NoOutputs);
        None
    };

    Ok(InstallerView {
        visible,
        enabled,
        required,
        selected,
        violations,
        mapping,
    })
}

fn definition_is_supported(definition: &InstallerDefinition) -> bool {
    let file_ok = |file: &FileMapping| {
        file.condition
            .as_ref()
            .is_none_or(|condition| !contains_unsupported(condition))
    };

    definition
        .dependency
        .as_ref()
        .is_none_or(|condition| !contains_unsupported(condition))
        && definition.required_files.iter().all(file_ok)
        && definition.steps.iter().all(|step| {
            step.visible_if
                .as_ref()
                .is_none_or(|condition| !contains_unsupported(condition))
                && step.groups.iter().all(|group| {
                    group.options.iter().all(|option| {
                        let state_ok = match &option.state {
                            OptionStateRule::Static(_) => true,
                            OptionStateRule::Conditional { patterns, .. } => patterns
                                .iter()
                                .all(|(condition, _)| !contains_unsupported(condition)),
                        };
                        state_ok && option.files.iter().all(file_ok)
                    })
                })
        })
}

/// An unevaluable rule is refused instead of being treated as a predicate.
fn contains_unsupported(condition: &Condition) -> bool {
    match condition {
        Condition::Unsupported => true,
        Condition::And(parts) | Condition::Or(parts) => parts.iter().any(contains_unsupported),
        Condition::Shared(inner) => contains_unsupported(inner),
        Condition::Mod { .. } | Condition::File { .. } | Condition::Flag { .. } => false,
    }
}

fn resolve_state(
    rule: &OptionStateRule,
    flags: &BTreeMap<String, String>,
    profile: &InstallerProfile,
) -> OptionState {
    match rule {
        OptionStateRule::Static(state) => *state,
        OptionStateRule::Conditional { default, patterns } => patterns
            .iter()
            .find(|(condition, _)| condition_holds(condition, flags, profile))
            .map_or(*default, |(_, state)| *state),
    }
}

fn condition_holds(
    condition: &Condition,
    flags: &BTreeMap<String, String>,
    profile: &InstallerProfile,
) -> bool {
    match condition {
        Condition::And(parts) => parts
            .iter()
            .all(|part| condition_holds(part, flags, profile)),
        // An empty composite carries no restriction, as in the FOMOD source.
        Condition::Or(parts) => {
            parts.is_empty()
                || parts
                    .iter()
                    .any(|part| condition_holds(part, flags, profile))
        }
        Condition::Shared(inner) => condition_holds(inner, flags, profile),
        Condition::Mod { name, state } => match state {
            DependencyState::Active => profile.mods.get(name) == Some(&true),
            DependencyState::Inactive => profile.mods.get(name) == Some(&false),
            DependencyState::Missing => !profile.mods.contains_key(name),
        },
        Condition::File { path, state } => {
            // FOMOD file predicates were authored for case-insensitive hosts.
            let present = profile
                .files
                .iter()
                .find(|(candidate, _)| candidate.as_str().eq_ignore_ascii_case(path.as_str()));
            match state {
                DependencyState::Active => present.is_some_and(|(_, active)| *active),
                DependencyState::Inactive => present.is_some_and(|(_, active)| !*active),
                DependencyState::Missing => present.is_none(),
            }
        }
        Condition::Flag { name, value } => flags.get(name).map_or("", String::as_str) == value,
        Condition::Unsupported => false,
    }
}

/// A group with two or more statically required options cannot satisfy its
/// declared bound; the source compatibility behaviour relaxes it. Conditional
/// required outcomes do not count.
fn effective_cardinality(group: &InstallerGroup) -> GroupCardinality {
    let static_required = group
        .options
        .iter()
        .filter(|option| option.state == OptionStateRule::Static(OptionState::Required))
        .count();
    if static_required < 2 {
        return group.cardinality;
    }
    match group.cardinality {
        GroupCardinality::ExactlyOne => GroupCardinality::AtLeastOne,
        GroupCardinality::AtMostOne => GroupCardinality::Any,
        other => other,
    }
}

fn cardinality_holds(rule: GroupCardinality, selected: usize, available: usize) -> bool {
    match rule {
        GroupCardinality::Any => true,
        GroupCardinality::All => selected == available,
        GroupCardinality::ExactlyOne => selected == 1,
        GroupCardinality::AtMostOne => selected <= 1,
        GroupCardinality::AtLeastOne => selected >= 1,
    }
}

fn file_condition_holds(
    file: &FileMapping,
    flags: &BTreeMap<String, String>,
    profile: &InstallerProfile,
) -> bool {
    file.condition
        .as_ref()
        .is_none_or(|condition| condition_holds(condition, flags, profile))
}

fn visit_expanded_mapping(
    mapping: &FileMapping,
    inputs: &InstallerInputs,
    mut visit: impl FnMut(usize, RelativePath) -> Result<(), InstallerError>,
) -> Result<(), InstallerError> {
    match &mapping.paths {
        MappingPaths::File {
            source,
            destination,
        } => {
            // FOMOD sources were authored for case-insensitive hosts; the
            // admitted spelling and index are preserved.
            if let Some(index) = inputs
                .admitted_names
                .iter()
                .position(|name| name.as_str().eq_ignore_ascii_case(source.as_str()))
            {
                visit(index, destination.clone())?;
            }
        }
        MappingPaths::Folder {
            source,
            destination,
        } => {
            for (index, name) in inputs.admitted_names.iter().enumerate() {
                let remainder = match source {
                    None => name.as_str(),
                    Some(folder) => match strip_source_prefix(name.as_str(), folder.as_str()) {
                        Some(remainder) => remainder,
                        None => continue,
                    },
                };
                let target = match destination {
                    None => remainder.to_owned(),
                    Some(destination) => {
                        format!("{}/{}", destination.as_str(), remainder)
                    }
                };
                let target =
                    RelativePath::parse(&target).map_err(|_| InstallerError::InvalidPath)?;
                visit(index, target)?;
            }
        }
    }
    Ok(())
}

/// Match a folder source against an admitted name component-wise and
/// case-insensitively, returning the remainder below that folder. Paths are
/// printable ASCII, so the folder length is a valid slice boundary.
fn strip_source_prefix<'a>(name: &'a str, folder: &str) -> Option<&'a str> {
    let prefix = name.get(..folder.len())?;
    if !prefix.eq_ignore_ascii_case(folder) {
        return None;
    }
    name[folder.len()..].strip_prefix('/')
}
