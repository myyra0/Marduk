use marduk_core::targets::RelativePath;
use marduk_games::features::re_engine::bundle::{
    BundleGroup, BundleLayout, BundleOption, ModInfo, default_selected_dirs, detect_bundle,
    parse_modinfo, resolve_bundle_selection,
};

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("valid test RelativePath")
}

#[test]
fn parse_modinfo_handles_sectionless_ini_bom_and_trailing_whitespace() {
    let raw = b"\xEF\xBB\xBF# Fluffy header\r\n; another comment\r\n\r\nNAME = Drivetech Manon \t \r\nVersion=1.4.2\t\r\nCategory = Outfit  \r\nDummymod=True\t \r\nAddonFor=Root  \r\n";
    let parsed = parse_modinfo(raw).expect("valid modinfo.ini");
    assert_eq!(
        parsed,
        ModInfo {
            name: "Drivetech Manon".to_owned(),
            version: Some("1.4.2".to_owned()),
            category: Some("Outfit".to_owned()),
            name_as_bundle: None,
            addon_for: Some("Root".to_owned()),
            dummy_mod: true,
        }
    );

    let yes_case = parse_modinfo(b"name=Opt\nnameasbundle = Main Menu \t\ndummymod=YES\n").unwrap();
    assert!(yes_case.dummy_mod);
    assert_eq!(yes_case.name_as_bundle.as_deref(), Some("Main Menu"));

    let one_case = parse_modinfo(b"name=Opt\ndummymod=1\naddonfor=\t\n").unwrap();
    assert!(one_case.dummy_mod);
    assert_eq!(one_case.addon_for, None);

    let false_case = parse_modinfo(b"name=Opt\ndummymod=false\n").unwrap();
    assert!(!false_case.dummy_mod);

    // Non-UTF-8 bytes are decoded lossily without failing.
    let non_utf8 = b"name=Caf\xE9 Mod\n";
    let lossy = parse_modinfo(non_utf8).expect("lossy UTF-8 should still parse");
    assert!(lossy.name.starts_with("Caf"));

    assert_eq!(parse_modinfo(b""), None);
    assert_eq!(parse_modinfo(b"# only comments\n\n"), None);
}

#[test]
fn detect_bundle_nameasbundle_flat_exclusive_and_shared_wrapper() {
    let modinfos: Vec<(&str, &[u8])> = vec![
        (
            "Menu_Night",
            b"name=Texture Option 2\nnameasbundle=Main Menu Selector\n",
        ),
        (
            "Menu_Day",
            b"name=Texture Option 1\nnameasbundle=Main Menu Selector\n",
        ),
        (
            "Divider",
            b"name=---Variants---\nnameasbundle=Main Menu Selector\ndummymod=true\n",
        ),
    ];

    let layout = detect_bundle(&modinfos).expect("flat nameasbundle should detect");
    assert_eq!(layout.name, "Main Menu Selector");
    assert_eq!(layout.groups.len(), 1);
    let grp = &layout.groups[0];
    assert_eq!(grp.name, "Main Menu Selector");
    assert!(grp.exclusive);
    // Label numbers sort Option 1 before Option 2; unnumbered Divider sorts first.
    let names: Vec<&str> = grp.options.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["---Variants---", "Texture Option 1", "Texture Option 2"]
    );
    // Default skips dummy divider and picks the first real option.
    assert_eq!(default_selected_dirs(&layout), vec!["Menu_Day"]);

    // Shared wrapper directory ("Wrapper/VariantA", "Wrapper/VariantB").
    let wrapped: Vec<(&str, &[u8])> = vec![
        ("MainMenu/Day", b"name=Day\nnameasbundle=Main Menu\n"),
        ("MainMenu/Night", b"name=Night\nnameasbundle=Main Menu\n"),
    ];
    let wrapped_layout = detect_bundle(&wrapped).expect("single wrapper bundle should detect");
    assert_eq!(wrapped_layout.name, "Main Menu");
    assert_eq!(
        wrapped_layout.groups[0]
            .options
            .iter()
            .map(|o| o.dir.as_str())
            .collect::<Vec<_>>(),
        vec!["MainMenu/Day", "MainMenu/Night"]
    );
    assert_eq!(default_selected_dirs(&wrapped_layout), vec!["MainMenu/Day"]);

    // Plain non-bundle folders (no nameasbundle, no AddonFor) and single-entry inputs return None.
    assert_eq!(
        detect_bundle(&[("A", b"name=Mod A\n"), ("B", b"name=Mod B\n")]),
        None
    );
    assert_eq!(
        detect_bundle(&[("A", b"name=Only\nnameasbundle=Solo\n")]),
        None
    );
}

#[test]
fn detect_bundle_addonfor_nested_groups_and_standalones() {
    let modinfos: Vec<(&str, &[u8])> = vec![
        ("00_Root", b"name=Drivetech Manon\nDummymod=True\t \n"),
        (
            "01_BodyGroup",
            b"name=Body Type\nDummymod=True\nAddonFor=Drivetech Manon\n",
        ),
        ("02_BodyA", b"name=Type A\nAddonFor=Body Type\n"),
        ("03_BodyB", b"name=Type B\nAddonFor=Body Type\n"),
        (
            "04_EmptyGroup",
            b"name=Unused Header\nDummymod=True\nAddonFor=Drivetech Manon\n",
        ),
        ("05_Visor", b"name=Visor On\nAddonFor=Drivetech Manon\n"),
        ("06_Gloves", b"name=No Gloves\nAddonFor=Drivetech Manon\n"),
    ];

    let layout = detect_bundle(&modinfos).expect("AddonFor tree should detect");
    assert_eq!(layout.name, "Drivetech Manon");
    assert_eq!(
        layout,
        BundleLayout {
            name: "Drivetech Manon".to_owned(),
            groups: vec![
                BundleGroup {
                    name: "Body Type".to_owned(),
                    exclusive: true,
                    options: vec![
                        BundleOption {
                            name: "Type A".to_owned(),
                            dir: "02_BodyA".to_owned(),
                            dummy_mod: false,
                        },
                        BundleOption {
                            name: "Type B".to_owned(),
                            dir: "03_BodyB".to_owned(),
                            dummy_mod: false,
                        },
                    ],
                },
                BundleGroup {
                    name: "Drivetech Manon".to_owned(),
                    exclusive: false,
                    options: vec![
                        BundleOption {
                            name: "Visor On".to_owned(),
                            dir: "05_Visor".to_owned(),
                            dummy_mod: false,
                        },
                        BundleOption {
                            name: "No Gloves".to_owned(),
                            dir: "06_Gloves".to_owned(),
                            dummy_mod: false,
                        },
                    ],
                },
            ],
        }
    );

    assert_eq!(
        default_selected_dirs(&layout),
        vec!["02_BodyA", "05_Visor", "06_Gloves"]
    );
}

#[test]
fn resolve_bundle_selection_strips_prefixes_skips_unselected_and_orders_optionals_last() {
    let modinfos: Vec<(&str, &[u8])> = vec![
        ("Pack/00_Root", b"name=BundleRoot\nDummymod=True\n"),
        (
            "Pack/01_Color",
            b"name=Color\nDummymod=True\nAddonFor=BundleRoot\n",
        ),
        ("Pack/02_Red", b"name=Red\nAddonFor=Color\n"),
        ("Pack/03_Blue", b"name=Blue\nAddonFor=Color\n"),
        (
            "Pack/04_Optional",
            b"name=Optional Decal\nAddonFor=BundleRoot\n",
        ),
    ];

    let layout = detect_bundle(&modinfos).expect("wrapped AddonFor bundle");
    let entries = vec![
        rel("Pack/00_Root/modinfo.ini"),
        rel("Pack/00_Root/natives/stm/ignored_dummy.mesh"),
        rel("Pack/02_Red/modinfo.ini"),
        rel("Pack/02_Red/screenshot.PNG"),
        rel("Pack/02_Red/natives/stm/body.mesh"),
        rel("Pack/02_Red/natives/stm/preview.png"),
        rel("Pack/03_Blue/natives/stm/body.mesh"),
        rel("Pack/03_Blue/natives/stm/blue_only.mesh"),
        rel("Pack/04_Optional/modinfo.ini"),
        rel("Pack/04_Optional/natives/stm/BODY.MESH"),
        rel("Pack/04_Optional/reframework/autorun/decal.lua"),
    ];

    // Even if caller passes Dummymod header dir, it must be skipped.
    // Blue is unselected; Optional overrides Red's body.mesh case-insensitively and appears after Red.
    let resolved = resolve_bundle_selection(
        &layout,
        &["Pack/00_Root", "Pack/02_Red", "Pack/04_Optional"],
        &entries,
    );

    assert_eq!(
        resolved,
        vec![
            (5, rel("natives/stm/preview.png")),
            (9, rel("natives/stm/BODY.MESH")),
            (10, rel("reframework/autorun/decal.lua")),
        ]
    );
}

#[test]
fn detect_bundle_handles_multibyte_utf8_crossing_byte_six_in_option_label() {
    let modinfos: Vec<(&str, &[u8])> = vec![
        (
            "OptA",
            "name=Body pants—1\nnameasbundle=Outfit\n".as_bytes(),
        ),
        ("OptB", "name=Mesh aaaaaé\nnameasbundle=Outfit\n".as_bytes()),
    ];

    let layout = detect_bundle(&modinfos).expect("UTF-8 option labels should detect");
    let names: Vec<&str> = layout.groups[0]
        .options
        .iter()
        .map(|o| o.name.as_str())
        .collect();
    assert_eq!(names, vec!["Body pants—1", "Mesh aaaaaé"]);
}
