//! I02.2b format oracle. All bytes and admitted names are synthetic.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    collections::BTreeMap,
    fmt::Write,
    sync::Arc,
};

use marduk_archive::installers::{detect_bain, detect_fomod_marker, parse_fomod};
use marduk_core::{
    import::SelectiveMapping,
    installer::{
        Condition, DependencyState, FileMapping, GroupCardinality, InstallerDefinition,
        InstallerError, InstallerFormat, InstallerGroup, InstallerInputs, InstallerOption,
        InstallerStep, MappingPaths, OptionId, OptionState, OptionStateRule, evaluate_installer,
    },
    targets::RelativePath,
};

struct AllocationRecorder;

#[global_allocator]
static ALLOCATOR: AllocationRecorder = AllocationRecorder;

thread_local! {
    static LARGEST_REQUEST: Cell<Option<usize>> = const { Cell::new(None) };
}

fn record_request(size: usize) {
    let _ = LARGEST_REQUEST.try_with(|largest| {
        if let Some(previous) = largest.get() {
            largest.set(Some(previous.max(size)));
        }
    });
}

// SAFETY: Every request is forwarded to System with its original arguments.
unsafe impl GlobalAlloc for AllocationRecorder {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_request(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record_request(size);
        unsafe { System.realloc(ptr, layout, size) }
    }
}

fn path(name: &str) -> RelativePath {
    RelativePath::parse(name).expect("valid fixture path")
}

fn names(entries: &[&str]) -> Vec<RelativePath> {
    entries.iter().map(|entry| path(entry)).collect()
}

fn id(step: u16, group: u16, option: u16) -> OptionId {
    OptionId {
        step,
        group,
        option,
    }
}

fn file(source: &str, destination: &str, priority: i32, declaration: u32) -> FileMapping {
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

fn folder(source: &str, destination: Option<&str>, priority: i32, declaration: u32) -> FileMapping {
    FileMapping {
        paths: MappingPaths::Folder {
            source: Some(path(source)),
            destination: destination.map(path),
        },
        priority,
        declaration,
        condition: None,
        always_install: false,
        install_if_usable: false,
    }
}

fn option(
    label: &str,
    display_order: u16,
    state: OptionState,
    files: Vec<FileMapping>,
) -> InstallerOption {
    InstallerOption {
        label: label.into(),
        display_order,
        state: OptionStateRule::Static(state),
        files,
        flags: BTreeMap::new(),
    }
}

fn mapping(label: &str, entries: &[&[&str]]) -> Option<SelectiveMapping> {
    Some(SelectiveMapping {
        label: label.into(),
        targets_by_entry: entries.iter().map(|targets| names(targets)).collect(),
    })
}

fn config(before_files: &str) -> String {
    format!(
        r#"<config><moduleName>Fixture</moduleName>{before_files}<requiredInstallFiles><file source="a.dds" destination="textures/a.dds"/></requiredInstallFiles></config>"#
    )
}

fn config_names() -> Vec<RelativePath> {
    names(&["fomod/ModuleConfig.xml", "a.dds"])
}

fn assert_simple_fomod(xml: &[u8], admitted: &[RelativePath], case: &str) {
    assert_eq!(
        parse_fomod(xml, admitted),
        Ok(InstallerDefinition {
            format: InstallerFormat::Fomod,
            dependency: None,
            required_files: vec![file("a.dds", "textures/a.dds", 0, 0)],
            steps: vec![],
        }),
        "{case}"
    );
}

#[test]
fn fomod_parses_nested_groups_with_document_ordinal_ids() {
    let xml = br#"<config>
  <moduleName>Fixture</moduleName>
  <requiredInstallFiles><file source="base.dds" destination="textures/base.dds"/></requiredInstallFiles>
  <installSteps order="Ascending">
    <installStep name="Zulu">
      <optionalFileGroups order="Ascending">
        <group name="Main" type="SelectExactlyOne">
          <plugins order="Ascending">
            <plugin name="Zulu rule">
              <image path="absent-preview.png"/>
              <files><folder source="choice" destination="textures" priority="6"/></files>
              <conditionFlags><flag name="chosen">a&amp;&#x62;</flag></conditionFlags>
              <typeDescriptor><type name="Optional"/></typeDescriptor>
            </plugin>
            <plugin name="Alpha rule">
              <files><file source="alternate.dds" destination="textures/chosen.dds" priority="2"/></files>
              <typeDescriptor><type name="Recommended"/></typeDescriptor>
            </plugin>
          </plugins>
        </group>
        <group name="Bonus" type="SelectAny">
          <plugins order="Explicit"><plugin name="Extra"><typeDescriptor><type name="Optional"/></typeDescriptor></plugin></plugins>
        </group>
      </optionalFileGroups>
    </installStep>
    <installStep name="Alpha">
      <optionalFileGroups>
        <group name="Setup" type="SelectAll">
          <plugins><plugin name="Always"><typeDescriptor><type name="Required"/></typeDescriptor></plugin></plugins>
        </group>
      </optionalFileGroups>
    </installStep>
  </installSteps>
</config>"#;
    let inputs = InstallerInputs {
        admitted_names: names(&[
            "alternate.dds",
            "fomod/ModuleConfig.xml",
            "choice/chosen.dds",
            "base.dds",
        ]),
        ..InstallerInputs::default()
    };
    let parsed = parse_fomod(xml, &inputs.admitted_names);
    assert_eq!(
        parsed,
        Ok(InstallerDefinition {
            format: InstallerFormat::Fomod,
            dependency: None,
            required_files: vec![file("base.dds", "textures/base.dds", 0, 0)],
            steps: vec![
                InstallerStep {
                    label: "Zulu".into(),
                    display_order: 1,
                    visible_if: None,
                    groups: vec![
                        InstallerGroup {
                            label: "Main".into(),
                            display_order: 1,
                            cardinality: GroupCardinality::ExactlyOne,
                            options: vec![
                                InstallerOption {
                                    flags: BTreeMap::from([("chosen".into(), "a&b".into())]),
                                    ..option(
                                        "Zulu rule",
                                        1,
                                        OptionState::Optional,
                                        vec![folder("choice", Some("textures"), 6, 1)]
                                    )
                                },
                                option(
                                    "Alpha rule",
                                    0,
                                    OptionState::Recommended,
                                    vec![file("alternate.dds", "textures/chosen.dds", 2, 2)]
                                ),
                            ],
                        },
                        InstallerGroup {
                            label: "Bonus".into(),
                            display_order: 0,
                            cardinality: GroupCardinality::Any,
                            options: vec![option("Extra", 0, OptionState::Optional, vec![])],
                        },
                    ],
                },
                InstallerStep {
                    label: "Alpha".into(),
                    display_order: 0,
                    visible_if: None,
                    groups: vec![InstallerGroup {
                        label: "Setup".into(),
                        display_order: 0,
                        cardinality: GroupCardinality::All,
                        options: vec![option("Always", 0, OptionState::Required, vec![])],
                    }],
                },
            ],
        })
    );

    let desired = BTreeMap::from([(id(0, 0, 0), true), (id(0, 0, 1), false)]);
    let view = evaluate_installer(&parsed.unwrap(), &inputs, &desired).unwrap();
    assert_eq!(
        view.visible,
        [id(1, 0, 0), id(0, 1, 0), id(0, 0, 1), id(0, 0, 0)]
    );
    assert_eq!(
        view.selected,
        BTreeMap::from([
            (id(1, 0, 0), true),
            (id(0, 1, 0), false),
            (id(0, 0, 1), false),
            (id(0, 0, 0), true),
        ])
    );
    assert!(view.violations.is_empty());
    assert_eq!(
        view.mapping,
        mapping(
            "fomod",
            &[&[], &[], &["textures/chosen.dds"], &["textures/base.dds"]]
        )
    );
}

#[test]
fn fomod_marker_allows_one_enclosing_directory() {
    let wrapped = names(&["Mod/a.dds", "Mod/fomod/ModuleConfig.xml"]);
    assert_eq!(detect_fomod_marker(&wrapped), Ok(Some(1)));
    assert_eq!(
        parse_fomod(config("").as_bytes(), &wrapped).map(|definition| definition.required_files),
        Ok(vec![file("Mod/a.dds", "textures/a.dds", 0, 0)])
    );
    assert_eq!(detect_fomod_marker(&config_names()), Ok(Some(0)));
    assert_eq!(
        detect_fomod_marker(&names(&["Mod/FOMOD/moduleconfig.XML"])),
        Ok(Some(0))
    );
    for markers in [
        ["A/fomod/ModuleConfig.xml", "B/fomod/ModuleConfig.xml"],
        ["fomod/ModuleConfig.xml", "B/fomod/ModuleConfig.xml"],
    ] {
        assert_eq!(
            detect_fomod_marker(&names(&markers)),
            Err(InstallerError::UnsupportedInstaller)
        );
    }
    assert_eq!(
        detect_fomod_marker(&names(&["A/B/fomod/ModuleConfig.xml"])),
        Ok(None)
    );
    assert_eq!(
        detect_fomod_marker(&names(&["fomod/info.xml", "textures/a.dds"])),
        Ok(None)
    );
}

#[test]
fn fomod_accepts_windows_separators() {
    let admitted = names(&[
        "Mod/fomod/ModuleConfig.xml",
        "Mod/payload/a.dds",
        "Mod/payload/b.dds",
    ]);
    let xml = r#"<config>
  <moduleDependencies><fileDependency file="plugins\base.esp" state="Active"/></moduleDependencies>
  <requiredInstallFiles>
    <file source="payload\a.dds" destination="textures\a.dds"/>
    <file source="payload\b.dds" destination=""/>
  </requiredInstallFiles>
</config>"#;
    let slash_xml = xml.replace('\\', "/");
    assert!(parse_fomod(slash_xml.as_bytes(), &admitted).is_ok());
    for relative in ["payload/a.dds", "textures/a.dds", "plugins/base.esp"] {
        for invalid in [
            r"..\escape.dds",
            r"\absolute.dds",
            r"C:\absolute.dds",
            r"\\server\share\absolute.dds",
        ] {
            let invalid_xml = slash_xml.replace(relative, invalid);
            assert!(
                parse_fomod(invalid_xml.as_bytes(), &admitted).is_err(),
                "{relative} accepted {invalid}"
            );
        }
    }

    assert_eq!(
        parse_fomod(xml.as_bytes(), &admitted),
        Ok(InstallerDefinition {
            format: InstallerFormat::Fomod,
            dependency: Some(Condition::And(vec![Condition::File {
                path: path("plugins/base.esp"),
                state: DependencyState::Active,
            }])),
            required_files: vec![
                file("Mod/payload/a.dds", "textures/a.dds", 0, 0),
                file("Mod/payload/b.dds", "b.dds", 0, 1),
            ],
            steps: vec![],
        }),
    );
}

#[test]
fn fomod_empty_folder_source_uses_the_wrapper() {
    let xml = br#"<config><requiredInstallFiles>
  <folder source="" destination="extras"/>
</requiredInstallFiles></config>"#;
    let inputs = InstallerInputs {
        admitted_names: names(&[
            "Mod/textures/a.dds",
            "outside.dds",
            "Mod/fomod/ModuleConfig.xml",
        ]),
        ..InstallerInputs::default()
    };
    let definition = parse_fomod(xml, &inputs.admitted_names).unwrap();
    let view = evaluate_installer(&definition, &inputs, &BTreeMap::new()).unwrap();
    assert!(view.violations.is_empty());
    let outputs = view.mapping.unwrap().targets_by_entry;
    assert_eq!(
        outputs[..2],
        [names(&["extras/textures/a.dds"]), vec![]],
        "strip the wrapper from the target and exclude entries outside it",
    );
}

#[test]
fn fomod_rejects_ambiguous_structures() {
    let admitted = config_names();
    let dependency =
        r#"<moduleDependencies><fileDependency file="a.dds" state="Active"/></moduleDependencies>"#;
    let steps = r#"<installSteps order="Explicit"><installStep name="Step"><optionalFileGroups><group name="Group" type="SelectAny"><plugins><plugin name="Option"><typeDescriptor><type name="Optional"/></typeDescriptor></plugin></plugins></group></optionalFileGroups></installStep></installSteps>"#;
    let conditional = r#"<conditionalFileInstalls><patterns><pattern><dependencies><fileDependency file="a.dds" state="Active"/></dependencies><files><file source="a.dds" destination="conditional.dds"/></files></pattern></patterns></conditionalFileInstalls>"#;
    let visible = r#"<visible><dependencies><fileDependency file="a.dds" state="Active"/></dependencies><fileDependency file="b.dds" state="Missing"/></visible>"#;
    let cases = [
        (
            "duplicate module dependencies",
            config(&dependency.repeat(2)),
        ),
        (
            "duplicate required files",
            config(
                r#"<requiredInstallFiles><file source="a.dds" destination="other.dds"/></requiredInstallFiles>"#,
            ),
        ),
        ("duplicate install steps", config(&steps.repeat(2))),
        (
            "duplicate conditional installs",
            config(&conditional.repeat(2)),
        ),
        (
            "nested visibility dependencies with a sibling predicate",
            config(&steps.replace(
                "<optionalFileGroups>",
                &format!("{visible}<optionalFileGroups>"),
            )),
        ),
        (
            "conditional pattern without dependencies",
            config(&conditional.replace(
                r#"<dependencies><fileDependency file="a.dds" state="Active"/></dependencies>"#,
                "",
            )),
        ),
        (
            "unknown order",
            config(&steps.replace(r#"order="Explicit""#, r#"order="Shuffled""#)),
        ),
    ];
    let failures: Vec<_> = cases
        .into_iter()
        .filter_map(|(case, xml)| {
            let result = parse_fomod(xml.as_bytes(), &admitted);
            (result != Err(InstallerError::UnsupportedInstaller)).then_some(case)
        })
        .collect();
    assert!(
        failures.is_empty(),
        "not UnsupportedInstaller: {failures:?}"
    );
}

#[test]
fn fomod_rejects_repeated_visibility_and_descriptor_singletons() {
    let admitted = config_names();
    let steps = |visible: &str, descriptor: &str| {
        config(&format!(
            r#"<installSteps><installStep name="Step">{visible}<optionalFileGroups><group name="Group" type="SelectAny"><plugins><plugin name="Option"><typeDescriptor>{descriptor}</typeDescriptor></plugin></plugins></group></optionalFileGroups></installStep></installSteps>"#
        ))
    };
    let active = r#"<dependencies><fileDependency file="a.dds" state="Active"/></dependencies>"#;
    let missing = r#"<dependencies><fileDependency file="a.dds" state="Missing"/></dependencies>"#;
    let optional = r#"<type name="Optional"/>"#;
    let required = r#"<type name="Required"/>"#;
    let default = r#"<defaultType name="Optional"/>"#;
    let other_default = r#"<defaultType name="Recommended"/>"#;
    let pattern = |children: &str| format!("<patterns><pattern>{children}</pattern></patterns>");
    let patterns = pattern(&format!("{active}{required}"));
    let other_patterns = pattern(&format!("{missing}{optional}"));
    let dependency_type = |children: &str| format!("<dependencyType>{children}</dependencyType>");
    let conditional = dependency_type(&format!("{default}{patterns}"));
    let other_conditional = dependency_type(&format!("{other_default}{other_patterns}"));
    let visible = format!("<visible>{active}</visible>");
    for descriptor in [optional, conditional.as_str()] {
        assert!(parse_fomod(steps(&visible, descriptor).as_bytes(), &admitted).is_ok());
    }

    let cases = [
        (
            "visibility dependencies",
            steps(&format!("<visible>{active}{missing}</visible>"), optional),
        ),
        (
            "descriptor type",
            steps("", &format!("{optional}{required}")),
        ),
        (
            "descriptor dependencyType",
            steps("", &format!("{conditional}{other_conditional}")),
        ),
        (
            "static then conditional descriptor",
            steps("", &format!("{optional}{conditional}")),
        ),
        (
            "conditional then static descriptor",
            steps("", &format!("{conditional}{optional}")),
        ),
        (
            "dependencyType defaultType",
            steps(
                "",
                &dependency_type(&format!("{default}{other_default}{patterns}")),
            ),
        ),
        (
            "dependencyType patterns",
            steps(
                "",
                &dependency_type(&format!("{default}{patterns}{other_patterns}")),
            ),
        ),
        (
            "type pattern dependencies",
            steps(
                "",
                &dependency_type(&format!(
                    "{default}{}",
                    pattern(&format!("{active}{missing}{required}"))
                )),
            ),
        ),
        (
            "type pattern type",
            steps(
                "",
                &dependency_type(&format!(
                    "{default}{}",
                    pattern(&format!("{active}{optional}{required}"))
                )),
            ),
        ),
    ];
    let failures: Vec<_> = cases
        .into_iter()
        .filter_map(|(case, xml)| {
            (parse_fomod(xml.as_bytes(), &admitted) != Err(InstallerError::UnsupportedInstaller))
                .then_some(case)
        })
        .collect();
    assert!(
        failures.is_empty(),
        "not UnsupportedInstaller: {failures:?}"
    );
}

#[test]
fn fomod_validates_skipped_and_declaration_syntax() {
    let admitted = config_names();
    let xml = config("");
    let failures: Vec<_> = [
        (
            "unquoted attribute on ignored module image",
            config("<moduleImage path=preview.png/>"),
        ),
        (
            "declaration after a comment",
            format!(r#"<!-- before --><?xml version="1.0"?>{xml}"#),
        ),
        (
            "namespace declaration in place of source",
            xml.replace(r#"source="a.dds""#, r#"xmlns:source="a.dds""#),
        ),
    ]
    .into_iter()
    .filter_map(|(case, xml)| {
        parse_fomod(xml.as_bytes(), &admitted)
            .is_ok()
            .then_some(case)
    })
    .collect();
    assert!(failures.is_empty(), "accepted invalid XML: {failures:?}");
}

#[test]
fn fomod_checks_declaration_grammar_and_ignored_attribute_values() {
    let admitted = config_names();
    let valid = config(r#"<moduleImage path="preview&amp;&#x62;.png"/>"#);
    assert_simple_fomod(
        format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{valid}"#).as_bytes(),
        &admitted,
        "valid declaration and attribute references",
    );
    let failures: Vec<_> = [
        ("missing version", format!("<?xml?>{valid}")),
        (
            "version after encoding",
            format!(r#"<?xml encoding="UTF-8" version="1.0"?>{valid}"#),
        ),
        (
            "invalid standalone",
            format!(r#"<?xml version="1.0" standalone="maybe"?>{valid}"#),
        ),
        (
            "unknown declaration attribute",
            format!(r#"<?xml version="1.0" other="yes"?>{valid}"#),
        ),
        (
            "undeclared entity in ignored attribute",
            valid.replace("&amp;", "&undeclared;"),
        ),
    ]
    .into_iter()
    .filter_map(|(case, xml)| {
        (parse_fomod(xml.as_bytes(), &admitted) != Err(InstallerError::UnsupportedInstaller))
            .then_some(case)
    })
    .collect();
    assert!(
        failures.is_empty(),
        "not UnsupportedInstaller: {failures:?}"
    );
}

#[test]
fn fomod_shares_one_condition_across_a_conditional_pattern() {
    let admitted = names(&["fomod/ModuleConfig.xml", "a.dds", "b.dds", "c.dds"]);
    let xml = br#"<config><conditionalFileInstalls><patterns><pattern>
  <dependencies><fileDependency file="base.esp" state="Active"/></dependencies>
  <files>
    <file source="a.dds" destination="textures/a.dds"/>
    <file source="b.dds" destination="textures/b.dds"/>
    <file source="c.dds" destination="textures/c.dds"/>
  </files>
</pattern></patterns></conditionalFileInstalls></config>"#;
    let definition = parse_fomod(xml, &admitted).unwrap();
    assert_eq!(definition.required_files.len(), 3);
    let Some(Condition::Shared(first)) = &definition.required_files[0].condition else {
        panic!("first conditional file must use a shared condition");
    };
    assert_eq!(
        first.as_ref(),
        &Condition::And(vec![Condition::File {
            path: path("base.esp"),
            state: DependencyState::Active,
        }])
    );
    for (mapping, source, destination, ordinal) in [
        (&definition.required_files[0], "a.dds", "textures/a.dds", 0),
        (&definition.required_files[1], "b.dds", "textures/b.dds", 1),
        (&definition.required_files[2], "c.dds", "textures/c.dds", 2),
    ] {
        let Some(Condition::Shared(condition)) = &mapping.condition else {
            panic!("{source} must use a shared condition");
        };
        assert!(
            Arc::ptr_eq(first, condition),
            "{source} copied the condition"
        );
        assert_eq!(
            mapping,
            &FileMapping {
                condition: Some(Condition::Shared(Arc::clone(first))),
                ..file(source, destination, 0, ordinal)
            }
        );
    }
}

#[test]
fn fomod_rejects_dtd_and_external_entities() {
    let admitted = names(&["fomod/ModuleConfig.xml", "a&b.dds"]);
    let xml = config("").replace("a.dds", "a&amp;&#x62;.dds");
    assert_eq!(
        parse_fomod(xml.as_bytes(), &admitted).map(|definition| definition.required_files),
        Ok(vec![file("a&b.dds", "textures/a&b.dds", 0, 0)])
    );
    for (case, xml) in [
        ("bare doctype", format!("<!DOCTYPE config>{xml}")),
        (
            "internal entity",
            format!(r#"<!DOCTYPE config [<!ENTITY test "content">]>{xml}"#),
        ),
        (
            "external entity",
            format!(
                r#"<!DOCTYPE config [<!ENTITY external SYSTEM "urn:fixture:unavailable">]>{}"#,
                xml.replace("&amp;", "&external;")
            ),
        ),
        ("undeclared reference", xml.replace("&amp;", "&unknown;")),
    ] {
        assert_eq!(
            parse_fomod(xml.as_bytes(), &admitted),
            Err(InstallerError::UnsupportedInstaller),
            "{case}"
        );
    }
}

#[test]
fn fomod_rejects_scripted_and_post_root_content() {
    assert_eq!(detect_fomod_marker(&config_names()), Ok(Some(0)));
    for entries in [
        ["fomod/script.cs", "textures/a.dds"],
        ["Mod/fomod/script.dll", "Mod/textures/a.dds"],
    ] {
        assert_eq!(
            detect_fomod_marker(&names(&entries)),
            Err(InstallerError::UnsupportedInstaller)
        );
    }
    let admitted = config_names();
    let xml = config("");
    assert_simple_fomod(
        format!("{xml}\n \t").as_bytes(),
        &admitted,
        "trailing whitespace",
    );
    for (case, xml) in [
        ("second root", format!("{xml}<config/>")),
        ("trailing text", format!("{xml}junk")),
        ("malformed root", xml.replace("</config>", "</other>")),
    ] {
        assert_eq!(
            parse_fomod(xml.as_bytes(), &admitted),
            Err(InstallerError::UnsupportedInstaller),
            "{case}"
        );
    }
}

fn utf16(xml: &str, little_endian: bool) -> Vec<u8> {
    std::iter::once(0xfeff)
        .chain(xml.encode_utf16())
        .flat_map(|unit| {
            if little_endian {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            }
        })
        .collect()
}

#[test]
fn fomod_reads_utf16_bom_and_refuses_wrong_encoding() {
    let admitted = config_names();
    let xml = config("<!-- café -->");
    let le = utf16(
        &format!(r#"<?xml version="1.0" encoding="UTF-16"?>{xml}"#),
        true,
    );
    let be = utf16(
        &format!(r#"<?xml version="1.0" encoding="UTF-16BE"?>{xml}"#),
        false,
    );
    assert_simple_fomod(&le, &admitted, "UTF-16LE BOM");
    assert_simple_fomod(&be, &admitted, "UTF-16BE BOM");
    assert_simple_fomod(format!("\u{feff}{xml}").as_bytes(), &admitted, "UTF-8 BOM");

    let (head, tail) = xml.split_once("café").unwrap();
    let ill_formed_utf16 = [
        utf16(head, true),
        0xd800u16.to_le_bytes().to_vec(),
        utf16(tail, true)[2..].to_vec(),
    ]
    .concat();
    for (case, bytes) in [
        ("missing LE BOM", le[2..].to_vec()),
        ("missing BE BOM", be[2..].to_vec()),
        ("odd UTF-16 length", le[..le.len() - 1].to_vec()),
        ("unpaired surrogate inside comment", ill_formed_utf16),
        (
            "invalid UTF-8 inside comment",
            [head.as_bytes(), b"caf\xe9", tail.as_bytes()].concat(),
        ),
        (
            "declared UTF-8 with UTF-16LE BOM",
            utf16(
                &format!(r#"<?xml version="1.0" encoding="UTF-8"?>{xml}"#),
                true,
            ),
        ),
        (
            "declared LE with BE BOM",
            utf16(
                &format!(r#"<?xml version="1.0" encoding="UTF-16LE"?>{xml}"#),
                false,
            ),
        ),
        (
            "unsupported declaration",
            format!(r#"<?xml version="1.0" encoding="windows-1252"?>{xml}"#).into_bytes(),
        ),
    ] {
        assert_eq!(
            parse_fomod(&bytes, &admitted),
            Err(InstallerError::UnsupportedInstaller),
            "{case}"
        );
    }
}

#[test]
fn fomod_bounds_raw_and_decoded_utf16_sizes() {
    const MAX_BYTES: usize = 4 * 1024 * 1024;
    let admitted = config_names();
    let pad = |character: &str, count| config(&format!("<!--{}-->", character.repeat(count)));
    let overhead = pad("", 0).len();
    let raw_padding = MAX_BYTES / 2 - overhead - 1; // One UTF-16 unit for the BOM.
    let decoded_padding = (MAX_BYTES - overhead) / 3;
    for (character, count, boundary) in [
        ("x", raw_padding, "raw"),
        ("\u{800}", decoded_padding, "decoded"),
    ] {
        let bytes = utf16(&pad(character, count), true);
        assert_simple_fomod(&bytes, &admitted, boundary);
    }

    let raw_over = pad("x", raw_padding + 1);
    let raw_bytes = utf16(&raw_over, true);
    assert!(raw_bytes.len() > MAX_BYTES && raw_over.len() <= MAX_BYTES);
    let decoded_over = pad("\u{800}", decoded_padding + 1);
    let decoded_bytes = utf16(&decoded_over, true);
    assert!(decoded_bytes.len() <= MAX_BYTES && decoded_over.len() > MAX_BYTES);
    let failures: Vec<_> = [("raw", raw_bytes), ("decoded", decoded_bytes)]
        .into_iter()
        .filter_map(|(boundary, bytes)| {
            (parse_fomod(&bytes, &admitted) != Err(InstallerError::UnsupportedInstaller))
                .then_some(boundary)
        })
        .collect();
    assert!(failures.is_empty(), "did not refuse over cap: {failures:?}");
}

#[test]
fn fomod_checks_utf16_character_width_before_growing_the_decode_buffer() {
    const CAP: usize = 4 * 1024 * 1024;
    let admitted = config_names();
    let prefix = format!("{}<!--", config(""));
    let suffix = "-->\n";
    // Leave two decoded bytes before a three-byte scalar, with a BOM and the
    // complete comment still fitting in the raw byte budget.
    let prefix_units = CAP / 2 - suffix.len() - 2;
    let wide = (CAP - 2 - prefix_units) / 2;
    let ascii = prefix_units - prefix.len() - wide;
    let before_crossing = format!("{prefix}{}{}", "x".repeat(ascii), "\u{800}".repeat(wide));
    assert_eq!(before_crossing.len(), CAP - 2);
    let raw = utf16(&format!("{before_crossing}\u{800}{suffix}"), true);
    assert_eq!(raw.len(), CAP);

    LARGEST_REQUEST.set(Some(0));
    let result = parse_fomod(&raw, &admitted);
    let largest = LARGEST_REQUEST.replace(None).unwrap();
    assert_eq!(result, Err(InstallerError::UnsupportedInstaller));
    assert!(largest <= CAP, "UTF-16 decoding requested {largest} bytes");
}

#[test]
fn fomod_respects_node_depth_and_size_limits() {
    const MAX_BYTES: usize = 4 * 1024 * 1024;
    let admitted = config_names();
    let depth = |nested| {
        config(&format!(
            "<moduleDependencies>{}<fileDependency file=\"test.esp\" state=\"Missing\"/>{}</moduleDependencies>",
            "<dependencies>".repeat(nested),
            "</dependencies>".repeat(nested),
        ))
    };
    let nodes = |count| {
        config(&format!(
            "<moduleDependencies>{}</moduleDependencies>",
            r#"<fileDependency file="test.esp" state="Missing"/>"#.repeat(count)
        ))
    };
    let options = |count| {
        let mut plugins = String::new();
        for index in 0..count {
            write!(
                plugins,
                r#"<plugin name="Option {index}"><typeDescriptor><type name="Optional"/></typeDescriptor></plugin>"#
            ).unwrap();
        }
        format!(
            r#"<config><moduleName>Fixture</moduleName><installSteps><installStep name="Step"><optionalFileGroups><group name="Options" type="SelectAny"><plugins>{plugins}</plugins></group></optionalFileGroups></installStep></installSteps></config>"#
        )
    };
    let pad = |character: &str, count| config(&format!("<!--{}-->", character.repeat(count)));
    let comment_overhead = pad("", 0).len();
    let accepted = [
        ("depth 32", depth(29).into_bytes()),
        ("under 65,536 nodes", nodes(65_500).into_bytes()),
        ("4,096 options", options(4_096).into_bytes()),
        (
            "4 MiB source",
            pad("x", MAX_BYTES - comment_overhead).into_bytes(),
        ),
    ];
    let rejected = [
        ("depth 33", depth(30).into_bytes()),
        ("over 65,536 nodes", nodes(65_537).into_bytes()),
        ("4,097 options", options(4_097).into_bytes()),
        (
            "4 MiB source plus one byte",
            pad("x", MAX_BYTES - comment_overhead + 1).into_bytes(),
        ),
    ];
    for ((accepted_case, accepted), (rejected_case, rejected)) in accepted.into_iter().zip(rejected)
    {
        assert_eq!(
            parse_fomod(&accepted, &admitted).map(|definition| definition.format),
            Ok(InstallerFormat::Fomod),
            "{accepted_case}"
        );
        assert_eq!(
            parse_fomod(&rejected, &admitted),
            Err(InstallerError::UnsupportedInstaller),
            "{rejected_case}"
        );
    }
}

#[test]
fn fomod_rejects_unknown_predicate_attribute() {
    let admitted = config_names();
    let xml = config(
        r#"<moduleDependencies operator="And"><fileDependency file="a.dds" state="Active"/></moduleDependencies>"#,
    );
    assert_eq!(
        parse_fomod(xml.as_bytes(), &admitted).map(|definition| definition.dependency),
        Ok(Some(Condition::And(vec![Condition::File {
            path: path("a.dds"),
            state: DependencyState::Active,
        }])))
    );
    assert_eq!(
        parse_fomod(
            xml.replace(r#"state="Active""#, r#"state="Active" negate="true""#)
                .as_bytes(),
            &admitted
        ),
        Err(InstallerError::UnsupportedInstaller)
    );
}

#[test]
fn bain_two_package_archive_is_detected() {
    let inputs = InstallerInputs {
        admitted_names: names(&[
            "01 Optional/textures/bonus.dds",
            "00 Base/textures/base.dds",
        ]),
        ..InstallerInputs::default()
    };
    let detected = detect_bain(&inputs.admitted_names).unwrap();
    let definition = detected.expect("two numbered data packages qualify as BAIN");
    assert_eq!(definition.format, InstallerFormat::Bain);
    for (desired, expected) in [
        (BTreeMap::from([(id(0, 0, 0), true)]), &[][..]),
        (
            BTreeMap::from([(id(0, 0, 0), true), (id(0, 0, 1), true)]),
            &["textures/bonus.dds"],
        ),
    ] {
        let view = evaluate_installer(&definition, &inputs, &desired).unwrap();
        assert!(view.violations.is_empty());
        assert_eq!(
            view.mapping,
            mapping("bain", &[expected, &["textures/base.dds"]]),
        );
    }
}

#[test]
fn bain_ignores_root_ancillary_directories() {
    let inputs = InstallerInputs {
        admitted_names: names(&[
            "docs/readme.txt",
            "00 Base/textures/base.dds",
            "images/preview.png",
            "01 Optional/textures/bonus.dds",
            "screenshots/menu.png",
        ]),
        ..InstallerInputs::default()
    };
    let detected = detect_bain(&inputs.admitted_names).unwrap();
    let definition = detected.expect("root ancillary files do not suppress BAIN detection");
    let desired = BTreeMap::from([(id(0, 0, 0), true), (id(0, 0, 1), true)]);
    let view = evaluate_installer(&definition, &inputs, &desired).unwrap();
    assert_eq!(view.visible, [id(0, 0, 0), id(0, 0, 1)]);
    assert!(view.violations.is_empty());
    assert_eq!(
        view.mapping,
        mapping(
            "bain",
            &[
                &[],
                &["textures/base.dds"],
                &[],
                &["textures/bonus.dds"],
                &[]
            ],
        ),
    );
}

#[test]
fn bain_numbered_subpackages_are_ordered_numerically() {
    for (middle, middle_entry) in [
        ("02 Later", "02 Later/textures/shared.dds"),
        // Same layout with an unpadded ordinal: a lexicographic sort puts 10 before 2.
        ("2 Later", "2 Later/textures/shared.dds"),
    ] {
        let inputs = InstallerInputs {
            admitted_names: names(&[
                "10 Last/textures/shared.dds",
                "00 Base/textures/base.dds",
                middle_entry,
                "00 Base/textures/shared.dds",
            ]),
            ..InstallerInputs::default()
        };
        let detected = detect_bain(&inputs.admitted_names);
        assert!(
            matches!(detected, Ok(Some(_))),
            "numbered BAIN: {detected:?}"
        );
        let definition = detected.unwrap().unwrap();
        assert_eq!(definition.format, InstallerFormat::Bain);
        assert_eq!(definition.dependency, None);
        assert!(definition.required_files.is_empty());
        let [step] = definition.steps.as_slice() else {
            panic!("expected one BAIN step");
        };
        assert_eq!(step.visible_if, None);
        let [group] = step.groups.as_slice() else {
            panic!("expected one BAIN group");
        };
        assert_eq!(
            group.options,
            [
                option(
                    "Base",
                    0,
                    OptionState::Optional,
                    vec![folder("00 Base", None, 0, 0)]
                ),
                option(
                    "Later",
                    1,
                    OptionState::Optional,
                    vec![folder(middle, None, 2, 1)]
                ),
                option(
                    "Last",
                    2,
                    OptionState::Optional,
                    vec![folder("10 Last", None, 10, 2)]
                ),
            ]
        );

        let before = evaluate_installer(&definition, &inputs, &BTreeMap::new()).unwrap();
        assert_eq!(
            before.selected,
            BTreeMap::from([
                (id(0, 0, 0), false),
                (id(0, 0, 1), false),
                (id(0, 0, 2), false)
            ])
        );
        assert_eq!(before.mapping, None);
        assert!(!before.violations.is_empty());
        let evaluate = |desired| evaluate_installer(&definition, &inputs, &desired).unwrap();
        let base = evaluate(BTreeMap::from([(id(0, 0, 0), true)]));
        assert!(base.violations.is_empty());
        assert_eq!(
            base.mapping,
            mapping(
                "bain",
                &[&[], &["textures/base.dds"], &[], &["textures/shared.dds"]]
            )
        );
        let both = evaluate(BTreeMap::from([(id(0, 0, 0), true), (id(0, 0, 1), true)]));
        assert_eq!(
            both.mapping,
            mapping(
                "bain",
                &[&[], &["textures/base.dds"], &["textures/shared.dds"], &[]]
            )
        );
        let all = evaluate(BTreeMap::from([
            (id(0, 0, 0), true),
            (id(0, 0, 1), true),
            (id(0, 0, 2), true),
        ]));
        assert_eq!(
            all.mapping,
            mapping(
                "bain",
                &[&["textures/shared.dds"], &["textures/base.dds"], &[], &[]]
            )
        );
    }
    for layout in [
        &["textures/a.dds", "meshes/a.nif"][..],
        &["Base/textures/a.dds", "Bonus/textures/b.dds"],
        &["00 Base/notes/a.odd", "01 Bonus/notes/b.odd"],
        &[
            "00 Base/textures/a.dds",
            "01 Bonus/textures/b.dds",
            "textures/plain.dds",
        ],
        &[
            "00 Base/textures/a.dds",
            "01 Bonus/textures/b.dds",
            "fomod/ModuleConfig.xml",
        ],
    ] {
        assert_eq!(detect_bain(&names(layout)), Ok(None), "{layout:?}");
    }
}
