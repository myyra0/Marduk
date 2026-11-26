use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use marduk_core::{
    import::SelectiveMapping,
    installer::{
        Condition, DependencyState, FileMapping, GroupCardinality, InstallerDefinition,
        InstallerError, InstallerFormat, InstallerGroup, InstallerInputs, InstallerOption,
        InstallerStep, InstallerViolation, MappingPaths, OptionId, OptionState, OptionStateRule,
        evaluate_installer,
    },
    targets::RelativePath,
};

const fn id(step: u16, group: u16, option: u16) -> OptionId {
    OptionId {
        step,
        group,
        option,
    }
}

fn path(name: &str) -> RelativePath {
    RelativePath::parse(name).expect("valid fixture path")
}

fn inputs(names: &[&str]) -> InstallerInputs {
    InstallerInputs {
        admitted_names: names.iter().map(|name| path(name)).collect(),
        ..InstallerInputs::default()
    }
}

fn option(display_order: u16, state: OptionState) -> InstallerOption {
    InstallerOption {
        label: format!("Option {display_order}"),
        display_order,
        state: OptionStateRule::Static(state),
        files: vec![],
        flags: BTreeMap::new(),
    }
}

fn group(
    display_order: u16,
    cardinality: GroupCardinality,
    options: Vec<InstallerOption>,
) -> InstallerGroup {
    InstallerGroup {
        label: format!("Group {display_order}"),
        display_order,
        cardinality,
        options,
    }
}

fn step(display_order: u16, groups: Vec<InstallerGroup>) -> InstallerStep {
    InstallerStep {
        label: format!("Step {display_order}"),
        display_order,
        visible_if: None,
        groups,
    }
}

fn fomod(required_files: Vec<FileMapping>, steps: Vec<InstallerStep>) -> InstallerDefinition {
    InstallerDefinition {
        format: InstallerFormat::Fomod,
        dependency: None,
        required_files,
        steps,
    }
}

fn file(declaration: u32, priority: i32, source: &str, destination: &str) -> FileMapping {
    FileMapping {
        paths: MappingPaths::File {
            source: path(source),
            destination: path(destination),
        },
        priority,
        declaration,
        condition: None,
        always_install: false,
        install_if_usable: false,
    }
}

fn mapping(entries: &[&[&str]]) -> Option<SelectiveMapping> {
    Some(SelectiveMapping {
        label: "fomod".into(),
        targets_by_entry: entries
            .iter()
            .map(|targets| targets.iter().map(|target| path(target)).collect())
            .collect(),
    })
}

fn flag(name: &str, value: &str) -> Condition {
    Condition::Flag {
        name: name.into(),
        value: value.into(),
    }
}

fn assert_violations(actual: &[InstallerViolation], expected: &[InstallerViolation]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?} != {expected:?}");
    for reason in expected {
        assert!(actual.contains(reason), "missing {reason:?} in {actual:?}");
    }
}

#[test]
fn fomod_required_compatibility_and_later_priority_are_explicit() {
    use GroupCardinality::{AtMostOne, ExactlyOne};
    use OptionState::{Optional, Required};

    let mut first = option(1, Required);
    first.files = vec![file(1, 20, "first.dds", "textures/choice.dds")];
    let mut later = option(0, Required);
    later.files = vec![file(2, 20, "later.dds", "textures/choice.dds")];
    let definition = fomod(
        vec![
            file(0, 0, "base.dds", "textures/base.dds"),
            file(3, 5, "low.dds", "textures/choice.dds"),
        ],
        vec![step(
            0,
            vec![
                group(1, ExactlyOne, vec![first, later, option(2, Optional)]),
                group(
                    0,
                    AtMostOne,
                    vec![
                        option(0, Required),
                        option(1, Required),
                        option(2, Optional),
                    ],
                ),
            ],
        )],
    );
    let first = id(0, 0, 0);
    let later = id(0, 0, 1);
    let extra = id(0, 0, 2);
    let left = id(0, 1, 0);
    let right = id(0, 1, 1);
    let other_extra = id(0, 1, 2);
    let inputs = inputs(&["later.dds", "low.dds", "first.dds", "base.dds"]);
    let desired = BTreeMap::from([
        (first, false),
        (left, false),
        (extra, true),
        (other_extra, true),
    ]);
    let view = evaluate_installer(&definition, &inputs, &desired).expect("compatible groups");

    assert_eq!(
        view.visible,
        [left, right, other_extra, later, first, extra]
    );
    assert_eq!(view.enabled, BTreeSet::from([extra, other_extra]));
    assert_eq!(view.required, BTreeSet::from([first, later, left, right]));
    assert_eq!(
        view.selected,
        BTreeMap::from([
            (first, true),
            (later, true),
            (extra, true),
            (left, true),
            (right, true),
            (other_extra, true),
        ])
    );
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&["textures/choice.dds"], &[], &[], &["textures/base.dds"]])
    );

    let mut conditional = definition;
    conditional.steps[0].groups[0].options[1].state = OptionStateRule::Conditional {
        default: Optional,
        patterns: vec![(flag("unset", ""), Required)],
    };
    let view = evaluate_installer(&conditional, &inputs, &desired).expect("explain invalid group");
    assert_eq!(
        view.violations,
        [InstallerViolation::Cardinality {
            step: 0,
            group: 0,
            rule: ExactlyOne,
            selected: 3,
            available: 3,
        }]
    );
    assert_eq!(view.mapping, None);
}

#[test]
fn fomod_hidden_branch_loses_its_flags() {
    use GroupCardinality::Any;
    use OptionState::Optional;

    let mut toggle = option(0, Optional);
    toggle.flags.insert("show-branch".into(), "yes".into());
    let mut producer = option(0, Optional);
    producer.flags.insert("branch-picked".into(), "yes".into());
    producer.files = vec![file(1, 0, "branch.dds", "textures/choice.dds")];
    let mut branch = step(1, vec![group(0, Any, vec![producer])]);
    branch.visible_if = Some(flag("show-branch", "yes"));
    let mut fallback_option = option(0, Optional);
    fallback_option.files = vec![file(2, 0, "fallback.dds", "textures/choice.dds")];
    let mut fallback = step(2, vec![group(0, Any, vec![fallback_option])]);
    fallback.visible_if = Some(flag("branch-picked", ""));
    let definition = fomod(
        vec![file(0, 0, "base.dds", "textures/base.dds")],
        vec![branch, step(0, vec![group(0, Any, vec![toggle])]), fallback],
    );
    let inputs = inputs(&["base.dds", "branch.dds", "fallback.dds"]);
    let producer = id(0, 0, 0);
    let toggle = id(1, 0, 0);
    let fallback = id(2, 0, 0);
    let mut desired = BTreeMap::from([(toggle, true), (producer, true), (fallback, true)]);

    let view = evaluate_installer(&definition, &inputs, &desired).expect("visible branch");
    assert_eq!(view.visible, [toggle, producer]);
    assert_eq!(
        view.selected,
        BTreeMap::from([(toggle, true), (producer, true)])
    );
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&["textures/base.dds"], &["textures/choice.dds"], &[]])
    );

    desired.insert(toggle, false);
    let view = evaluate_installer(&definition, &inputs, &desired).expect("visible fallback");
    assert_eq!(view.visible, [toggle, fallback]);
    assert_eq!(
        view.selected,
        BTreeMap::from([(toggle, false), (fallback, true)])
    );
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&["textures/base.dds"], &[], &["textures/choice.dds"]])
    );
}

#[test]
fn fomod_cardinality_and_state_rules_are_explained() {
    use GroupCardinality::{All, Any, AtLeastOne, AtMostOne, ExactlyOne};
    use OptionState::{CouldBeUsable, NotUsable, Optional, Recommended};

    let pair = || vec![option(0, Optional), option(1, Optional)];
    let mut forced = option(1, NotUsable);
    forced.files = vec![file(1, 0, "forced.dds", "forced.dds")];
    let definition = fomod(
        vec![file(0, 0, "base.dds", "base.dds")],
        vec![step(
            0,
            vec![
                group(
                    0,
                    Any,
                    vec![
                        option(0, Recommended),
                        option(1, Optional),
                        option(2, NotUsable),
                        option(3, CouldBeUsable),
                    ],
                ),
                group(1, All, vec![option(0, Optional), forced]),
                group(2, ExactlyOne, pair()),
                group(3, AtMostOne, pair()),
                group(4, AtLeastOne, pair()),
            ],
        )],
    );
    let recommended = id(0, 0, 0);
    let optional = id(0, 0, 1);
    let unavailable = id(0, 0, 2);
    let could = id(0, 0, 3);
    let all = [id(0, 1, 0), id(0, 1, 1)];
    let exactly = [id(0, 2, 0), id(0, 2, 1)];
    let at_most = [id(0, 3, 0), id(0, 3, 1)];
    let at_least = [id(0, 4, 0), id(0, 4, 1)];
    let inputs = inputs(&["base.dds", "forced.dds"]);
    let desired = BTreeMap::from([
        (unavailable, true),
        (could, true),
        (all[1], false),
        (exactly[0], false),
        (exactly[1], false),
        (at_most[0], true),
        (at_most[1], true),
        (at_least[0], false),
        (at_least[1], false),
    ]);
    let view = evaluate_installer(&definition, &inputs, &desired).expect("explain invalid choices");
    let visible = [
        recommended,
        optional,
        unavailable,
        could,
        all[0],
        all[1],
        exactly[0],
        exactly[1],
        at_most[0],
        at_most[1],
        at_least[0],
        at_least[1],
    ];
    assert_eq!(view.visible, visible);
    assert_eq!(
        view.enabled,
        BTreeSet::from([
            recommended,
            optional,
            could,
            exactly[0],
            exactly[1],
            at_most[0],
            at_most[1],
            at_least[0],
            at_least[1]
        ])
    );
    assert_eq!(view.required, BTreeSet::from(all));
    assert_eq!(view.selected.get(&recommended), Some(&true));
    assert_eq!(view.selected.get(&optional), Some(&false));
    assert_eq!(view.selected.get(&unavailable), Some(&false));
    assert_eq!(view.selected.get(&could), Some(&true));
    assert_eq!(view.selected.get(&all[0]), Some(&true));
    assert_eq!(view.selected.get(&all[1]), Some(&true));
    assert_violations(
        &view.violations,
        &[
            InstallerViolation::OptionUnavailable {
                option: unavailable,
            },
            InstallerViolation::Cardinality {
                step: 0,
                group: 2,
                rule: ExactlyOne,
                selected: 0,
                available: 2,
            },
            InstallerViolation::Cardinality {
                step: 0,
                group: 3,
                rule: AtMostOne,
                selected: 2,
                available: 2,
            },
            InstallerViolation::Cardinality {
                step: 0,
                group: 4,
                rule: AtLeastOne,
                selected: 0,
                available: 2,
            },
        ],
    );
    assert_eq!(view.mapping, None);

    let mut desired = BTreeMap::from([
        (recommended, false),
        (optional, false),
        (unavailable, false),
        (could, false),
        (all[1], false),
        (exactly[0], false),
        (exactly[1], true),
        (at_most[0], false),
        (at_most[1], false),
        (at_least[0], true),
        (at_least[1], true),
    ]);
    let view = evaluate_installer(&definition, &inputs, &desired).expect("valid cardinalities");
    desired.extend(all.map(|id| (id, true)));
    assert_eq!(view.selected, desired);
    assert_eq!(view.violations, []);
    assert_eq!(view.mapping, mapping(&[&["base.dds"], &["forced.dds"]]));
}

#[test]
fn fomod_single_select_defaults_use_display_order_and_state_precedence() {
    use GroupCardinality::{AtMostOne, ExactlyOne};
    use OptionState::{CouldBeUsable, NotUsable, Optional, Recommended, Required};

    let inputs = inputs(&["base.dds"]);
    let ids = [id(0, 0, 0), id(0, 0, 1), id(0, 0, 2)];
    for (rule, states, expected) in [
        (
            ExactlyOne,
            [Recommended, Optional, Recommended],
            [false, false, true],
        ),
        (
            ExactlyOne,
            [Optional, NotUsable, CouldBeUsable],
            [false, false, true],
        ),
        (
            ExactlyOne,
            [Required, Recommended, Optional],
            [true, false, false],
        ),
        (
            AtMostOne,
            [Recommended, Optional, Recommended],
            [false, false, true],
        ),
        (
            AtMostOne,
            [Optional, NotUsable, CouldBeUsable],
            [false, false, false],
        ),
    ] {
        let definition = fomod(
            vec![file(0, 0, "base.dds", "base.dds")],
            vec![step(
                0,
                vec![group(
                    0,
                    rule,
                    vec![
                        option(2, states[0]),
                        option(0, states[1]),
                        option(1, states[2]),
                    ],
                )],
            )],
        );
        let view =
            evaluate_installer(&definition, &inputs, &BTreeMap::new()).expect("single-select view");
        assert_eq!(view.visible, [ids[1], ids[2], ids[0]]);
        assert_eq!(
            view.selected,
            BTreeMap::from_iter(ids.into_iter().zip(expected)),
            "{rule:?}: {states:?}"
        );
        assert_eq!(view.violations, [], "{rule:?}: {states:?}");
        assert_eq!(view.mapping, mapping(&[&["base.dds"]]));

        if states == [Recommended, Optional, Recommended] {
            let view = evaluate_installer(&definition, &inputs, &BTreeMap::from([(ids[1], true)]))
                .expect("explicit choice replaces single-select default");
            assert_eq!(
                view.selected,
                BTreeMap::from([(ids[0], false), (ids[1], true), (ids[2], false)])
            );
            assert_eq!(view.violations, []);

            let view = evaluate_installer(
                &definition,
                &inputs,
                &BTreeMap::from([(ids[0], true), (ids[2], true)]),
            )
            .expect("report conflicting explicit choices");
            assert_eq!(
                view.violations,
                [InstallerViolation::Cardinality {
                    step: 0,
                    group: 0,
                    rule,
                    selected: 2,
                    available: 3,
                }]
            );
            assert_eq!(view.mapping, None);
        }
    }
}

#[test]
fn fomod_cardinality_counts_only_eligible_options() {
    let definition = fomod(
        vec![file(0, 0, "base.dds", "base.dds")],
        vec![step(
            0,
            vec![group(
                0,
                GroupCardinality::ExactlyOne,
                vec![
                    option(0, OptionState::NotUsable),
                    option(1, OptionState::Optional),
                ],
            )],
        )],
    );
    let unavailable = id(0, 0, 0);
    let eligible = id(0, 0, 1);
    let view = evaluate_installer(
        &definition,
        &inputs(&["base.dds"]),
        &BTreeMap::from([(unavailable, true), (eligible, false)]),
    )
    .expect("explain ineligible choice and unmet cardinality");
    assert_eq!(view.visible, [unavailable, eligible]);
    assert_eq!(view.enabled, BTreeSet::from([eligible]));
    assert_eq!(
        view.selected,
        BTreeMap::from([(unavailable, false), (eligible, false)])
    );
    assert_violations(
        &view.violations,
        &[
            InstallerViolation::OptionUnavailable {
                option: unavailable,
            },
            InstallerViolation::Cardinality {
                step: 0,
                group: 0,
                rule: GroupCardinality::ExactlyOne,
                selected: 0,
                available: 1,
            },
        ],
    );
    assert_eq!(view.mapping, None);
}

#[test]
fn fomod_compound_conditions_use_the_bound_profile() {
    use DependencyState::{Active, Inactive, Missing};
    use OptionState::{NotUsable, Required};

    let condition = Condition::And(vec![
        Condition::Mod {
            name: "base".into(),
            state: Active,
        },
        Condition::File {
            path: path("disabled.esp"),
            state: Inactive,
        },
        Condition::Or(vec![
            Condition::Mod {
                name: "incompatible".into(),
                state: Missing,
            },
            flag("override", "yes"),
        ]),
        flag("block", ""),
    ]);
    let mut patch = option(0, Required);
    patch.state = OptionStateRule::Conditional {
        default: NotUsable,
        patterns: vec![(condition.clone(), Required)],
    };
    patch.files = vec![file(2, 0, "patch.dds", "textures/patch.dds")];
    let mut dependent = file(1, 0, "extra.dds", "textures/extra.dds");
    dependent.condition = Some(condition);
    let definition = fomod(
        vec![file(0, 0, "base.dds", "textures/base.dds"), dependent],
        vec![step(0, vec![group(0, GroupCardinality::Any, vec![patch])])],
    );
    let mut inputs = inputs(&["base.dds", "extra.dds", "patch.dds"]);
    inputs.profile.mods.insert("base".into(), true);
    inputs.profile.files.push((path("disabled.esp"), false));

    let mut incompatible = inputs.clone();
    incompatible
        .profile
        .mods
        .insert("incompatible".into(), false);
    let mut override_flag = incompatible.clone();
    override_flag
        .profile
        .flags
        .insert("override".into(), "yes".into());
    let mut blocked = override_flag.clone();
    blocked.profile.flags.insert("block".into(), "yes".into());
    let mut missing_file = inputs.clone();
    missing_file.profile.files.clear();
    let mut inactive_base = inputs.clone();
    inactive_base.profile.mods.insert("base".into(), false);
    let patch = id(0, 0, 0);
    for (inputs, allowed) in [
        (inputs, true),
        (incompatible, false),
        (override_flag, true),
        (blocked, false),
        (missing_file, false),
        (inactive_base, false),
    ] {
        let view = evaluate_installer(&definition, &inputs, &BTreeMap::new())
            .expect("evaluate against the bound snapshot");
        assert_eq!(view.visible, [patch]);
        assert_eq!(view.enabled, BTreeSet::new());
        assert_eq!(view.selected, BTreeMap::from([(patch, allowed)]));
        assert_eq!(view.violations, []);
        if allowed {
            assert_eq!(view.required, BTreeSet::from([patch]));
            assert_eq!(
                view.mapping,
                mapping(&[
                    &["textures/base.dds"],
                    &["textures/extra.dds"],
                    &["textures/patch.dds"]
                ])
            );
        } else {
            assert_eq!(view.required, BTreeSet::new());
            assert_eq!(view.mapping, mapping(&[&["textures/base.dds"], &[], &[]]));
        }
    }
}

#[test]
fn fomod_empty_flag_matches_absent_or_empty_value() {
    let mut gated = file(1, 0, "gated.dds", "gated.dds");
    gated.condition = Some(flag("mode", ""));
    let definition = fomod(vec![file(0, 0, "base.dds", "base.dds"), gated], vec![]);

    for (value, targets) in [
        (None, ["gated.dds"].as_slice()),
        (Some(""), ["gated.dds"].as_slice()),
        (Some("on"), [].as_slice()),
    ] {
        let mut inputs = inputs(&["base.dds", "gated.dds"]);
        if let Some(value) = value {
            inputs.profile.flags.insert("mode".into(), value.into());
        }
        let view = evaluate_installer(&definition, &inputs, &BTreeMap::new())
            .expect("evaluate empty flag predicate");
        assert_eq!(view.violations, [], "profile flag: {value:?}");
        assert_eq!(
            view.mapping,
            mapping(&[&["base.dds"], targets]),
            "profile flag: {value:?}"
        );
    }
}

#[test]
fn fomod_failed_module_dependency_withholds_required_files() {
    let mut definition = fomod(vec![file(0, 0, "base.dds", "base.dds")], vec![]);
    definition.dependency = Some(Condition::Mod {
        name: "prerequisite".into(),
        state: DependencyState::Active,
    });
    let mut inputs = inputs(&["base.dds"]);
    let choices = BTreeMap::new();
    let view = evaluate_installer(&definition, &inputs, &choices).expect("explain dependency");
    assert_eq!(
        view.violations,
        [InstallerViolation::ModuleDependencyUnsatisfied]
    );
    assert_eq!(view.mapping, None);

    inputs.profile.mods.insert("prerequisite".into(), true);
    let view = evaluate_installer(&definition, &inputs, &choices).expect("met dependency");
    assert_eq!(view.violations, []);
    assert_eq!(view.mapping, mapping(&[&["base.dds"]]));
}

#[test]
fn fomod_failed_module_dependency_precedes_output_conflicts() {
    let mut definition = fomod(
        vec![
            file(0, 0, "a.dds", "textures/Base.dds"),
            file(1, 99, "b.dds", "textures/base.dds"),
        ],
        vec![],
    );
    definition.dependency = Some(Condition::Mod {
        name: "prerequisite".into(),
        state: DependencyState::Active,
    });
    let mut inputs = inputs(&["a.dds", "b.dds"]);
    let choices = BTreeMap::new();
    let view = evaluate_installer(&definition, &inputs, &choices)
        .expect("failed module dependency must take precedence over output conflict");
    assert_eq!(
        view.violations,
        [InstallerViolation::ModuleDependencyUnsatisfied]
    );
    assert_eq!(view.mapping, None);

    inputs.profile.mods.insert("prerequisite".into(), true);
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices),
        Err(InstallerError::InvalidPath)
    );
}

#[test]
fn fomod_valid_choices_without_files_withhold_mapping() {
    let mut optional = option(0, OptionState::Optional);
    optional.files = vec![file(0, 0, "extra.dds", "extra.dds")];
    let definition = fomod(
        vec![],
        vec![step(
            0,
            vec![group(0, GroupCardinality::Any, vec![optional])],
        )],
    );
    let inputs = inputs(&["extra.dds"]);
    let optional = id(0, 0, 0);
    let view = evaluate_installer(&definition, &inputs, &BTreeMap::from([(optional, false)]))
        .expect("explain empty output");
    assert_eq!(view.selected, BTreeMap::from([(optional, false)]));
    assert_eq!(view.violations, [InstallerViolation::NoOutputs]);
    assert_eq!(view.mapping, None);

    let view = evaluate_installer(&definition, &inputs, &BTreeMap::from([(optional, true)]))
        .expect("selected file");
    assert_eq!(view.violations, []);
    assert_eq!(view.mapping, mapping(&[&["extra.dds"]]));
}

#[test]
fn fomod_file_attributes_use_visible_option_usability_not_selection() {
    let mut optional = option(0, OptionState::Optional);
    optional.state = OptionStateRule::Conditional {
        default: OptionState::NotUsable,
        patterns: vec![(flag("usable", "yes"), OptionState::CouldBeUsable)],
    };
    optional.files = vec![
        file(1, 0, "selected.dds", "selected.dds"),
        FileMapping {
            always_install: true,
            ..file(2, 0, "always.dds", "always.dds")
        },
        FileMapping {
            install_if_usable: true,
            ..file(3, 0, "usable.dds", "usable.dds")
        },
    ];
    let mut step = step(0, vec![group(0, GroupCardinality::Any, vec![optional])]);
    step.visible_if = Some(flag("show", "yes"));
    let definition = fomod(vec![file(0, 0, "base.dds", "base.dds")], vec![step]);
    let optional = id(0, 0, 0);
    let mut inputs = inputs(&["base.dds", "selected.dds", "always.dds", "usable.dds"]);
    inputs.profile.flags.insert("show".into(), "yes".into());
    let unselected = BTreeMap::from([(optional, false)]);

    let view = evaluate_installer(&definition, &inputs, &unselected).expect("unusable option");
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&["base.dds"], &[], &["always.dds"], &[]])
    );

    inputs.profile.flags.insert("usable".into(), "yes".into());
    let view = evaluate_installer(&definition, &inputs, &unselected).expect("usable option");
    assert_eq!(view.selected, unselected);
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&["base.dds"], &[], &["always.dds"], &["usable.dds"]])
    );

    let view = evaluate_installer(&definition, &inputs, &BTreeMap::from([(optional, true)]))
        .expect("selected usable option");
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[
            &["base.dds"],
            &["selected.dds"],
            &["always.dds"],
            &["usable.dds"]
        ])
    );

    inputs.profile.flags.remove("show");
    let view = evaluate_installer(&definition, &inputs, &unselected).expect("hidden option");
    assert_eq!(view.visible, []);
    assert_eq!(view.mapping, mapping(&[&["base.dds"], &[], &[], &[]]));
}

#[test]
fn fomod_case_ambiguity_is_an_error() {
    let inputs = inputs(&[
        "pack/sub/bonus.dds",
        "package/ignored.dds",
        "pack/base.dds",
        "other",
    ]);
    let mut definition = fomod(
        vec![
            file(0, 0, "pack/base.dds", "docs/base.dds"),
            FileMapping {
                paths: MappingPaths::Folder {
                    source: Some(path("pack")),
                    destination: Some(path("textures")),
                },
                priority: 0,
                declaration: 1,
                condition: None,
                always_install: false,
                install_if_usable: false,
            },
        ],
        vec![],
    );
    let choices = BTreeMap::new();
    for target in ["textures/Base.dds", "Textures/other.dds", "textures/sub"] {
        definition.required_files.push(file(2, 99, "other", target));
        assert_eq!(
            evaluate_installer(&definition, &inputs, &choices),
            Err(InstallerError::InvalidPath),
            "ambiguous target: {target}",
        );
        definition.required_files.pop();
    }
    let view = evaluate_installer(&definition, &inputs, &choices).expect("portable destinations");
    assert_eq!(view.visible, []);
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[
            &["textures/sub/bonus.dds"],
            &[],
            &["docs/base.dds", "textures/base.dds"],
            &[],
        ])
    );
}

#[test]
fn fomod_file_and_folder_sources_match_admitted_names_case_insensitively() {
    let inputs = inputs(&[
        "Pack/Submarine/ignored.dds",
        "Pack/Sub/Nested/Bonus.DDS",
        "Files/Single.txt",
    ]);
    let definition = fomod(
        vec![
            file(0, 0, "fIlEs/SInGle.TxT", "Docs/Readme.txt"),
            FileMapping {
                paths: MappingPaths::Folder {
                    source: Some(path("pAcK/sUb")),
                    destination: Some(path("Textures")),
                },
                priority: 0,
                declaration: 1,
                condition: None,
                always_install: false,
                install_if_usable: false,
            },
        ],
        vec![],
    );
    let view =
        evaluate_installer(&definition, &inputs, &BTreeMap::new()).expect("mixed-case sources");
    assert_eq!(view.violations, []);
    assert_eq!(
        view.mapping,
        mapping(&[&[], &["Textures/Nested/Bonus.DDS"], &["Docs/Readme.txt"]])
    );
}

#[test]
fn fomod_folder_fan_out_is_bounded_by_distinct_winning_destinations() {
    let folder = |declaration, destination| FileMapping {
        paths: MappingPaths::Folder {
            source: None,
            destination: Some(path(destination)),
        },
        priority: 0,
        declaration,
        condition: None,
        always_install: false,
        install_if_usable: false,
    };
    let inputs = InstallerInputs {
        admitted_names: (0..5_000)
            .map(|index| path(&format!("{index}.dds")))
            .collect(),
        ..InstallerInputs::default()
    };
    let mut definition = fomod(vec![folder(0, "a"), folder(1, "b"), folder(2, "a")], vec![]);
    let choices = BTreeMap::new();
    let view = evaluate_installer(&definition, &inputs, &choices).expect("at output limit");
    assert_eq!(view.violations, []);
    let mapping = view.mapping.expect("boundary mapping");
    assert_eq!(mapping.targets_by_entry.len(), 5_000);
    assert!(
        mapping
            .targets_by_entry
            .iter()
            .all(|targets| targets.len() == 2)
    );

    definition
        .required_files
        .push(file(3, 0, "0.dds", "c/0.dds"));
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices).map(|_| ()),
        Err(InstallerError::OutputLimitExceeded)
    );
}

#[test]
fn unsupported_rule_refuses_the_installer() {
    let mut definition = fomod(vec![file(0, 0, "base.dds", "base.dds")], vec![]);
    let inputs = inputs(&["base.dds"]);
    let choices = BTreeMap::new();
    let known = flag("absent", "");
    definition.required_files[0].condition = Some(known.clone());
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices).map(|view| view.mapping),
        Ok(mapping(&[&["base.dds"]]))
    );

    definition.required_files[0].condition =
        Some(Condition::Or(vec![known, Condition::Unsupported]));
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices),
        Err(InstallerError::UnsupportedInstaller)
    );
}

#[test]
fn shared_conditions_evaluate_and_validate_like_their_inner_rule() {
    let mut definition = fomod(
        vec![
            file(0, 0, "base.dds", "base.dds"),
            file(1, 0, "bonus.dds", "bonus.dds"),
        ],
        vec![],
    );
    let mut inputs = inputs(&["base.dds", "bonus.dds"]);
    let choices = BTreeMap::new();
    let condition = Arc::new(Condition::And(vec![flag("bonus", "yes")]));
    definition.required_files[1].condition = Some(Condition::Shared(condition));

    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices).map(|view| view.mapping),
        Ok(mapping(&[&["base.dds"], &[]]))
    );
    inputs.profile.flags.insert("bonus".into(), "yes".into());
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices).map(|view| view.mapping),
        Ok(mapping(&[&["base.dds"], &["bonus.dds"]]))
    );

    definition.required_files[1].condition =
        Some(Condition::Shared(Arc::new(Condition::Or(vec![
            flag("bonus", "yes"),
            Condition::Unsupported,
        ]))));
    assert_eq!(
        evaluate_installer(&definition, &inputs, &choices),
        Err(InstallerError::UnsupportedInstaller)
    );
}
