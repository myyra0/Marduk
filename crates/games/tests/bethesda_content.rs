use marduk_core::{
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::{ProfileMember, ProfileSnapshot},
    resolve::{ResolvedFiles, ResolvedInputs, resolve_files},
    targets::{RelativePath, RootRole, TargetFile},
};
use marduk_games::skyrim_se::{
    LoadOrderEntry, PluginFacts,
    bethesda::{
        ESL_FLAG, FlagEdit, FlagSkip, InspectedPlugin, OrderError, OrderRule, PluginInput,
        PluginSource, PluginVariant, edit_flag, inspect_plugins, propose_order, validate_order,
    },
    implicit_plugins, parse_loadorder, render_loadorder,
};

fn tes4(flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for master in masters {
        body.extend_from_slice(b"MAST");
        body.extend_from_slice(&(master.len() as u16 + 1).to_le_bytes());
        body.extend_from_slice(master.as_bytes());
        body.push(0);
        body.extend_from_slice(b"DATA\x08\0\0\0\0\0\0\0\0\0");
    }
    let mut bytes = b"TES4".to_vec();
    bytes.extend_from_slice(&(body.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&flags.to_le_bytes());
    bytes.extend_from_slice(&[0; 12]);
    bytes.extend_from_slice(&body);
    bytes
}

fn mod_plugins(specs: &[(&str, u32, &[&str])]) -> Vec<InspectedPlugin> {
    let headers: Vec<_> = specs
        .iter()
        .map(|&(_, flags, masters)| tes4(flags, masters))
        .collect();
    let records: Vec<_> = specs
        .iter()
        .zip(&headers)
        .enumerate()
        .map(|(i, ((name, _, _), header))| PluginInput {
            name,
            source: PluginSource::EligibleMod(MemberId::new(i as u64 + 1)),
            header,
        })
        .collect();
    inspect_plugins(&records).unwrap()
}

fn winner(files: &ResolvedFiles, name: &str) -> MemberId {
    files
        .entries
        .iter()
        .find(|entry| entry.target.relative.as_str() == name)
        .and_then(|entry| entry.winner())
        .expect("fixture has a winning member")
        .member
}

#[test]
fn plugin_order_does_not_change_mod_file_winner() {
    let texture = "textures/shared.dds";
    let snapshot = ProfileSnapshot {
        id: ProfileId::new(1),
        revision: ProfileRevision::from_u64(1),
        members: [11, 22]
            .map(|id| ProfileMember {
                id: MemberId::new(id),
                mod_id: ModId::new(id),
                enabled: true,
            })
            .into(),
    };
    let inputs = ResolvedInputs {
        manifests: [(11, "First.esp"), (22, "Second.esp")]
            .into_iter()
            .map(|(id, plugin)| {
                let files = [plugin, texture]
                    .into_iter()
                    .map(|path| TargetFile {
                        root: RootRole::Data,
                        relative: RelativePath::parse(path).unwrap(),
                    })
                    .collect();
                (ModId::new(id), files)
            })
            .collect(),
        inventory: None,
    };
    let resolved = resolve_files(&snapshot, &inputs).unwrap();
    assert_eq!(winner(&resolved, texture), MemberId::new(22));
    let header = tes4(0, &[]);
    let plugins = inspect_plugins(&["First.esp", "Second.esp"].map(|name| PluginInput {
        name,
        source: PluginSource::EligibleMod(winner(&resolved, name)),
        header: &header,
    }))
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let current = parse_loadorder(b"*First.esp\n*Second.esp\n").unwrap();
    let rules = [OrderRule {
        before: "Second.esp".to_owned(),
        after: "First.esp".to_owned(),
    }];

    let proposed = propose_order(&current, &plugins, &implicit, &rules);
    assert_eq!(
        proposed.as_deref().map(render_loadorder),
        Ok(b"*Second.esp\n*First.esp\n".to_vec())
    );
    assert_eq!(
        winner(&resolve_files(&snapshot, &inputs).unwrap(), texture),
        MemberId::new(22)
    );
}

#[test]
fn same_name_dlc_and_ineligible_source_report_distinctly() {
    let plugins = inspect_plugins(&[
        PluginInput {
            name: "Skyrim.esm",
            source: PluginSource::Vanilla,
            header: &tes4(0x1, &[]),
        },
        PluginInput {
            name: "Pack.esm",
            source: PluginSource::Dlc,
            header: &tes4(0x1, &["Skyrim.esm"]),
        },
        PluginInput {
            name: "PACK.ESM",
            source: PluginSource::IneligibleMod(MemberId::new(5)),
            header: b"not a TES4 header",
        },
        PluginInput {
            name: "Patch.esp",
            source: PluginSource::EligibleMod(MemberId::new(6)),
            header: &tes4(0, &["pack.ESM"]),
        },
    ]);
    assert!(
        matches!(&plugins, Ok(rows) if rows.len() == 4),
        "expected all four source records, got {plugins:?}"
    );
    let plugins = plugins.unwrap();
    assert!(plugins.contains(&InspectedPlugin {
        name: "Skyrim.esm".to_owned(),
        source: PluginSource::Vanilla,
        facts: Some(PluginFacts {
            master: true,
            esl: false,
            masters: vec![],
        }),
    }));
    assert!(plugins.contains(&InspectedPlugin {
        name: "Pack.esm".to_owned(),
        source: PluginSource::Dlc,
        facts: Some(PluginFacts {
            master: true,
            esl: false,
            masters: vec!["Skyrim.esm".to_owned()],
        }),
    }));
    assert!(plugins.contains(&InspectedPlugin {
        name: "PACK.ESM".to_owned(),
        source: PluginSource::IneligibleMod(MemberId::new(5)),
        facts: None,
    }));
    let current = parse_loadorder(b"*Patch.esp\n").unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &[]),
        Ok(current.clone()),
        "the observed DLC satisfies the master without creating an editable mod row"
    );
    assert_eq!(validate_order(&current, &plugins, &implicit), Ok(()));
}

#[test]
fn mounted_name_cannot_be_proposed_or_validated_as_a_mod() {
    let plugins = inspect_plugins(&[
        PluginInput {
            name: "Pack.esm",
            source: PluginSource::Dlc,
            header: &tes4(0x1, &[]),
        },
        PluginInput {
            name: "PACK.ESM",
            source: PluginSource::EligibleMod(MemberId::new(1)),
            header: &tes4(0x1, &[]),
        },
        PluginInput {
            name: "Patch.esp",
            source: PluginSource::EligibleMod(MemberId::new(2)),
            header: &tes4(0, &["pack.ESM"]),
        },
    ])
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let clean = parse_loadorder(b"*Patch.esp\n").unwrap();
    let off = parse_loadorder(b"Pack.esm\n*Patch.esp\n").unwrap();
    let late = parse_loadorder(b"*Patch.esp\n*Pack.esm\n").unwrap();
    assert_eq!(
        [&clean, &off, &late].map(|order| (
            propose_order(order, &plugins, &implicit, &[]),
            validate_order(order, &plugins, &implicit),
        )),
        [
            (Ok(clean.clone()), Ok(())),
            (Ok(clean.clone()), Err(OrderError::InvalidOrder)),
            (Ok(clean), Err(OrderError::InvalidOrder)),
        ]
    );
}

#[test]
fn explicit_off_survives_an_ineligible_mod_change() {
    let header = tes4(0, &[]);
    let plugins = inspect_plugins(
        &[
            ("Z.esp", PluginSource::EligibleMod(MemberId::new(1))),
            ("A.esp", PluginSource::EligibleMod(MemberId::new(2))),
            ("Off.esp", PluginSource::IneligibleMod(MemberId::new(3))),
        ]
        .map(|(name, source)| PluginInput {
            name,
            source,
            header: &header,
        }),
    )
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let current = parse_loadorder(b"*Z.esp\n*Absent.esp\n*A.esp\nOff.esp\n").unwrap();
    let expected = parse_loadorder(b"*Z.esp\n*A.esp\nOff.esp\n").unwrap();
    // Either name would force A before Z if it entered the graph.
    let rules: Vec<_> = ["Off.esp", "Absent.esp"]
        .into_iter()
        .flat_map(|name| {
            [
                OrderRule {
                    before: "A.esp".to_owned(),
                    after: name.to_owned(),
                },
                OrderRule {
                    before: name.to_owned(),
                    after: "Z.esp".to_owned(),
                },
            ]
        })
        .collect();

    let proposed = propose_order(&current, &plugins, &implicit, &rules).unwrap();
    let known_rows: Vec<_> = proposed
        .into_iter()
        .filter(|row| row.name != "Absent.esp")
        .collect();
    assert_eq!(known_rows, expected);
}

#[test]
fn duplicate_ineligible_identity_is_rejected() {
    let header = tes4(0, &[]);
    let plugins = inspect_plugins(&[PluginInput {
        name: "Off.esp",
        source: PluginSource::IneligibleMod(MemberId::new(1)),
        header: &header,
    }])
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    // The parser rejects a repeated name, so the duplicate arrives as a caller
    // sequence.
    let current = [
        LoadOrderEntry {
            name: "Off.esp".to_owned(),
            enabled: false,
        },
        LoadOrderEntry {
            name: "off.ESP".to_owned(),
            enabled: false,
        },
    ];
    assert_eq!(
        validate_order(&current, &plugins, &implicit),
        Err(OrderError::InvalidOrder),
        "a repeated name is rejected even when both rows are ineligible"
    );
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &[]),
        Err(OrderError::InvalidOrder)
    );
}

#[test]
fn absent_name_is_not_retained_in_off_rows() {
    let header = tes4(0, &[]);
    let plugins = inspect_plugins(
        &[
            ("Z.esp", PluginSource::EligibleMod(MemberId::new(1))),
            ("A.esp", PluginSource::EligibleMod(MemberId::new(2))),
            ("Off.esp", PluginSource::IneligibleMod(MemberId::new(3))),
        ]
        .map(|(name, source)| PluginInput {
            name,
            source,
            header: &header,
        }),
    )
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let current = parse_loadorder(b"*Z.esp\n*Absent.esp\n*A.esp\nOff.esp\n").unwrap();
    let proposed = propose_order(&current, &plugins, &implicit, &[]).unwrap();
    assert!(
        proposed.iter().all(|row| row.name != "Absent.esp"),
        "a name with no source record must not survive in the proposal: {proposed:?}"
    );
}

#[test]
fn unlisted_candidates_keep_supplied_tie_order() {
    let plugins = mod_plugins(&[("Z.esp", 0, &[]), ("A.esp", 0, &[])]);
    let implicit = implicit_plugins(b"").unwrap();
    let expected = parse_loadorder(b"*Z.esp\n*A.esp\n").unwrap();
    assert_eq!(propose_order(&[], &plugins, &implicit, &[]), Ok(expected));
}

#[test]
fn unlisted_tie_ignores_ineligible_predecessor() {
    let header = tes4(0, &[]);
    let plugins = inspect_plugins(&[
        PluginInput {
            name: "Z.esp",
            source: PluginSource::IneligibleMod(MemberId::new(1)),
            header: &header,
        },
        PluginInput {
            name: "A.esp",
            source: PluginSource::EligibleMod(MemberId::new(2)),
            header: &header,
        },
        PluginInput {
            name: "Z.esp",
            source: PluginSource::EligibleMod(MemberId::new(3)),
            header: &header,
        },
    ])
    .unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let expected = parse_loadorder(b"*A.esp\n*Z.esp\n").unwrap();
    assert_eq!(
        propose_order(&[], &plugins, &implicit, &[]),
        Ok(expected),
        "an ineligible record must not seed the tie index"
    );
}

#[test]
fn self_cycle_is_reported() {
    let plugins = mod_plugins(&[("Foo.esp", 0, &[])]);
    let implicit = implicit_plugins(b"").unwrap();
    let current = parse_loadorder(b"*Foo.esp\n").unwrap();
    let rules = [OrderRule {
        before: "Foo.esp".to_owned(),
        after: "FOO.ESP".to_owned(),
    }];
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &rules),
        Err(OrderError::Cycle {
            plugins: vec!["Foo.esp".to_owned()],
        })
    );
}

fn assert_cycle<T: std::fmt::Debug>(result: Result<T, OrderError>, expected: [&str; 2]) {
    assert!(
        matches!(&result, Err(OrderError::Cycle { plugins }) if {
            let mut names: Vec<_> = plugins.iter().map(String::as_str).collect();
            names.sort_unstable();
            names == expected
        }),
        "expected a cycle among {expected:?}, got {result:?}"
    );
}

#[test]
fn failed_sort_preserves_order() {
    let plugins = mod_plugins(&[
        ("Core.esp", 0, &[]),
        ("Follower.esp", 0, &["Core.esp"]),
        ("Off.esp", 0, &[]),
    ]);
    let implicit = implicit_plugins(b"").unwrap();
    let original = b"*Core.esp\n*Follower.esp\nOff.esp\n";
    let current = parse_loadorder(original).unwrap();
    let rules = [OrderRule {
        before: "Follower.esp".to_owned(),
        after: "Core.esp".to_owned(),
    }];
    let result = propose_order(&current, &plugins, &implicit, &rules);
    assert_eq!(render_loadorder(&current), original);
    assert_cycle(result, ["Core.esp", "Follower.esp"]);
    assert_eq!(validate_order(&current, &plugins, &implicit), Ok(()));
}

#[test]
fn synthetic_local_rule_respects_header_master_order() {
    let plugins = mod_plugins(&[
        ("Patch.esp", 0, &["bASE.ESP"]),
        ("Base.esp", 0x800, &[]),
        ("Light.esp", 0x200, &[]),
        ("Flagged.esp", 0x1, &[]),
        ("Off.esp", 0, &[]),
    ]);
    let original = b"*Patch.esp\n*Base.esp\n*Light.esp\n*Flagged.esp\nOff.esp\n";
    let current = parse_loadorder(original).unwrap();
    let implicit = implicit_plugins(b"").unwrap();
    let rules = [
        OrderRule {
            before: "light.ESP".to_owned(),
            after: "BASE.esp".to_owned(),
        },
        OrderRule {
            before: "Patch.esp".to_owned(),
            after: "Off.esp".to_owned(),
        },
    ];
    let result = propose_order(&current, &plugins, &implicit, &rules);
    assert_eq!(render_loadorder(&current), original);
    assert_eq!(
        result.as_deref().map(render_loadorder),
        Ok(b"*Flagged.esp\n*Light.esp\n*Base.esp\n*Patch.esp\nOff.esp\n".to_vec())
    );
    let proposed = result.unwrap();
    assert_eq!(validate_order(&proposed, &plugins, &implicit), Ok(()));
    let wrong =
        parse_loadorder(b"*Flagged.esp\n*Light.esp\n*Patch.esp\n*Base.esp\nOff.esp\n").unwrap();
    assert_eq!(
        validate_order(&wrong, &plugins, &implicit),
        Err(OrderError::InvalidOrder),
        "Apply must not reorder an authored sequence"
    );
    assert!(plugins.contains(&InspectedPlugin {
        name: "Base.esp".to_owned(),
        source: PluginSource::EligibleMod(MemberId::new(2)),
        facts: Some(PluginFacts {
            master: false,
            esl: false,
            masters: vec![],
        }),
    }));
    assert!(plugins.contains(&InspectedPlugin {
        name: "Light.esp".to_owned(),
        source: PluginSource::EligibleMod(MemberId::new(3)),
        facts: Some(PluginFacts {
            master: false,
            esl: true,
            masters: vec![],
        }),
    }));
    assert!(plugins.contains(&InspectedPlugin {
        name: "Patch.esp".to_owned(),
        source: PluginSource::EligibleMod(MemberId::new(1)),
        facts: Some(PluginFacts {
            master: false,
            esl: false,
            masters: vec!["bASE.ESP".to_owned()],
        }),
    }));
}

#[test]
fn cross_group_rule_is_clamped_to_master_order() {
    let plugins = mod_plugins(&[("Regular.esp", 0, &[]), ("Master.esm", 0x1, &[])]);
    let implicit = implicit_plugins(b"").unwrap();
    let expected = b"*Master.esm\n*Regular.esp\n";
    let current = parse_loadorder(expected).unwrap();
    let rules = [OrderRule {
        before: "Regular.esp".to_owned(),
        after: "Master.esm".to_owned(),
    }];

    let proposed = propose_order(&current, &plugins, &implicit, &rules);
    assert_eq!(
        proposed.as_deref().map(render_loadorder),
        Ok(expected.to_vec())
    );
}

#[test]
fn esl_flagged_esp_is_regular_in_grouping() {
    let plugins = mod_plugins(&[
        ("Regular.esp", 0, &[]),
        ("FlaggedLight.esp", 0x200, &[]),
        ("Base.esm", 0, &[]),
        ("Native.esl", 0, &[]),
    ]);
    let implicit = implicit_plugins(b"").unwrap();
    let expected =
        parse_loadorder(b"*Base.esm\n*Native.esl\n*Regular.esp\n*FlaggedLight.esp\n").unwrap();

    assert_eq!(propose_order(&[], &plugins, &implicit, &[]), Ok(expected));
}

#[test]
fn esl_before_esm_rule_is_representable() {
    let plugins = mod_plugins(&[("Light.esl", 0, &[]), ("Base.esm", 0, &[])]);
    let implicit = implicit_plugins(b"").unwrap();
    let current = parse_loadorder(b"*Base.esm\n*Light.esl\n").unwrap();
    let expected = parse_loadorder(b"*Light.esl\n*Base.esm\n").unwrap();
    let rules = [OrderRule {
        before: "Light.esl".to_owned(),
        after: "Base.esm".to_owned(),
    }];

    assert_eq!(
        propose_order(&current, &plugins, &implicit, &rules),
        Ok(expected)
    );
}

#[test]
fn selected_variant_implicit_entry_is_not_proposed_as_a_mod() {
    let plugins = mod_plugins(&[("Creation.esl", 0x200, &[])]);
    let current = parse_loadorder(b"Creation.esl\n").unwrap();
    let implicit = implicit_plugins(b"\xef\xbb\xbf# selected install\r\ncReation.ESL\r\n").unwrap();
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &[]),
        Ok(vec![]),
        "the selected installation's CCC excludes the mod claim from its editable order"
    );
    assert_eq!(
        validate_order(&current, &plugins, &implicit),
        Err(OrderError::InvalidOrder)
    );
    let without_ccc = implicit_plugins(b"").unwrap();
    assert_eq!(
        propose_order(&current, &plugins, &without_ccc, &[]),
        Ok(current.clone()),
        "another installation without that CCC entry keeps the disabled mod row"
    );
}

#[test]
fn missing_masters_and_cycles_block_apply() {
    let implicit = implicit_plugins(b"").unwrap();
    let plugins = inspect_plugins(&[
        PluginInput {
            name: "WrongRoot.esm",
            source: PluginSource::IneligibleMod(MemberId::new(1)),
            header: &tes4(0x1, &[]),
        },
        PluginInput {
            name: "Needs.esp",
            source: PluginSource::EligibleMod(MemberId::new(2)),
            header: &tes4(0, &["WrongRoot.esm"]),
        },
    ])
    .unwrap();
    let current = parse_loadorder(b"*Needs.esp\n").unwrap();
    let missing = OrderError::MissingMaster {
        plugin: "Needs.esp".to_owned(),
        master: "WrongRoot.esm".to_owned(),
    };
    assert_eq!(
        validate_order(&current, &plugins, &implicit),
        Err(missing.clone())
    );
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &[]),
        Err(missing)
    );

    let plugins = mod_plugins(&[("Off.esm", 0x1, &[]), ("Needs.esp", 0, &["Off.esm"])]);
    let current = parse_loadorder(b"Off.esm\n*Needs.esp\n").unwrap();
    let disabled = OrderError::MissingMaster {
        plugin: "Needs.esp".to_owned(),
        master: "Off.esm".to_owned(),
    };
    assert_eq!(
        validate_order(&current, &plugins, &implicit),
        Err(disabled.clone())
    );
    assert_eq!(
        propose_order(&current, &plugins, &implicit, &[]),
        Err(disabled),
        "sorting must not turn an explicitly disabled master on"
    );

    let cyclic = mod_plugins(&[
        ("One.esp", 0, &["Two.esp"]),
        ("Two.esp", 0, &["One.esp"]),
        ("Downstream.esp", 0, &["One.esp"]),
    ]);
    let current = parse_loadorder(b"*One.esp\n*Two.esp\n*Downstream.esp\n").unwrap();
    assert_cycle(
        validate_order(&current, &cyclic, &implicit),
        ["One.esp", "Two.esp"],
    );
    assert_cycle(
        propose_order(&current, &cyclic, &implicit, &[]),
        ["One.esp", "Two.esp"],
    );
}

/// A reviewed regular plugin with a readable TES4 header and no records, so its
/// FormID set is empty and positively eligible for the flag change.
fn reviewed_plugin(flags: u32) -> Vec<u8> {
    tes4(flags, &[])
}

/// One minimal record with a local FormID, for eligibility checks.
fn record(form_id: u32, data: &[u8]) -> Vec<u8> {
    let mut bytes = b"WEAP".to_vec();
    bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&form_id.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

fn flag_word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[8..12].try_into().unwrap())
}

#[test]
fn esl_flag_edit_changes_only_the_flag_word() {
    let source = reviewed_plugin(0x801);
    let FlagEdit::Edit { bytes } = edit_flag(
        PluginVariant::SkyrimSe,
        "Eligible.esp",
        &source,
        ESL_FLAG,
        true,
    ) else {
        panic!("expected an edit");
    };
    assert_eq!(bytes.len(), source.len(), "no byte is added or dropped");
    assert_eq!(flag_word(&bytes), 0xa01, "only 0x200 joins the flag word");
    assert_eq!(&bytes[..8], &source[..8]);
    assert_eq!(&bytes[12..], &source[12..], "every other byte is preserved");

    let FlagEdit::Edit { bytes: cleared } = edit_flag(
        PluginVariant::SkyrimSe,
        "Eligible.esp",
        &bytes,
        ESL_FLAG,
        false,
    ) else {
        panic!("expected an edit");
    };
    assert_eq!(flag_word(&cleared), 0x801, "the master bit survives");
    assert_eq!(&cleared[..8], &source[..8]);
    assert_eq!(&cleared[12..], &source[12..]);
}

#[test]
fn esl_flag_edit_skips_ineligible_and_unsupported_flags() {
    let regular = tes4(0, &[]);
    let light = tes4(0x200, &[]);
    let outcome = |name: &str, bytes: &[u8], flag: u32, enabled: bool| {
        edit_flag(PluginVariant::SkyrimSe, name, bytes, flag, enabled)
    };

    assert_eq!(
        outcome("Master.esp", &regular, 0x1, true),
        FlagEdit::Skip(FlagSkip::UnsupportedFlag),
        "the master flag is not a content edit"
    );
    assert_eq!(
        outcome("Light.esl", &regular, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::AlreadyLight),
        ".esl is light by extension and is never rewritten"
    );
    assert_eq!(
        outcome("Light.esp", &light, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::AlreadyLight)
    );
    assert_eq!(
        outcome("Regular.esp", &regular, ESL_FLAG, false),
        FlagEdit::Skip(FlagSkip::AlreadyRegular)
    );
    assert_eq!(
        outcome("Scripts.omwscripts", &regular, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::NotPlugin)
    );
    assert_eq!(
        outcome(
            "Broken.esp",
            b"not a TES4 plugin record at all",
            ESL_FLAG,
            true
        ),
        FlagEdit::Skip(FlagSkip::UnreadableHeader)
    );
    assert_eq!(
        outcome("Truncated.esp", b"TES4", ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::UnreadableHeader)
    );

    // A readable header is not proof of light compatibility: the record set is
    // parsed and every local FormID must sit in the supported light range. A
    // plugin with one master indexes its own records at high byte 1.
    let mut supported = tes4(0, &["Skyrim.esm"]);
    supported.extend(record(0x01000800, b"payload"));
    assert!(matches!(
        outcome("Supported.esp", &supported, ESL_FLAG, true),
        FlagEdit::Edit { .. }
    ));

    let mut masterless_local = tes4(0, &[]);
    masterless_local.extend(record(0x00000400, b""));
    assert_eq!(
        outcome("Masterless.esp", &masterless_local, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::EligibilityUnavailable),
        "a masterless plugin's own record below the light range is not eligible"
    );

    let mut master_override = tes4(0, &["Skyrim.esm"]);
    master_override.extend(record(0x00009000, b""));
    assert!(matches!(
        outcome("Override.esp", &master_override, ESL_FLAG, true),
        FlagEdit::Edit { .. }
    ));

    let mut out_of_range = tes4(0, &["Skyrim.esm"]);
    out_of_range.extend(record(0x01001000, b""));
    assert_eq!(
        outcome("High.esp", &out_of_range, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::EligibilityUnavailable),
        "a local FormID outside the light range is not positively eligible"
    );

    // Clearing the bit does not scan FormIDs: a light plugin with local
    // records above the light range must still be unmarkable.
    let mut clear_overrides = tes4(0x200, &["Skyrim.esm"]);
    clear_overrides.extend(record(0x01009000, b""));
    let FlagEdit::Edit { bytes: cleared } = outcome("Clear.esp", &clear_overrides, ESL_FLAG, false)
    else {
        panic!("clearing must not require an eligibility scan");
    };
    assert_eq!(flag_word(&cleared), 0);
    assert_eq!(&cleared[..8], &clear_overrides[..8]);
    assert_eq!(&cleared[12..], &clear_overrides[12..]);

    let mut unparsed = tes4(0, &["Skyrim.esm"]);
    unparsed.extend_from_slice(b"short");
    assert_eq!(
        outcome("Unparsed.esp", &unparsed, ESL_FLAG, true),
        FlagEdit::Skip(FlagSkip::EligibilityUnavailable),
        "records that cannot be walked are not positively eligible"
    );
}

#[test]
fn esl_flag_edit_admits_only_the_exact_game_variant() {
    assert_eq!(
        PluginVariant::for_game_key("skyrim_se"),
        Some(PluginVariant::SkyrimSe)
    );
    for key in ["skyrim_se_lookalike", "skyrimse", "Skyrim SE", ""] {
        assert_eq!(
            PluginVariant::for_game_key(key),
            None,
            "{key:?} is not the admitted variant"
        );
    }
}
