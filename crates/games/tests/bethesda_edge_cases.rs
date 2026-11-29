use marduk_games::features::bethesda::{
    InvalidationRule, LivePlugins, LoadOrderEntry, ManagedPlugin, PluginFacts, PluginHeader,
    PluginText, plan_invalidation,
};

fn row(name: &str, enabled: bool) -> LoadOrderEntry {
    LoadOrderEntry {
        name: name.to_owned(),
        enabled,
    }
}

fn plugin(name: &str) -> ManagedPlugin {
    ManagedPlugin {
        name: name.to_owned(),
        facts: PluginFacts {
            master: false,
            esl: false,
            masters: vec![],
        },
    }
}

#[test]
fn active_only_writer_falls_back_to_utf8_for_every_line() {
    let order = [
        row("Café.esp", true),
        row("Ł.esp", true),
        row("Off.esp", false),
    ];
    let managed = [plugin("Café.esp"), plugin("Ł.esp"), plugin("Off.esp")];
    let generated = PluginText::ActiveOnly
        .generate(
            &order,
            &managed,
            &LivePlugins {
                entries: vec![],
                ignored: vec![],
            },
            &[],
        )
        .expect("active-only generation");

    // Ł does not fit CP1252, so the whole list is UTF-8: Café's line must not
    // keep its CP1252 0xe9 byte while the other line is UTF-8.
    assert_eq!(generated.bytes, "Café.esp\nŁ.esp\n".as_bytes().to_vec());
    assert!(std::str::from_utf8(&generated.bytes).is_ok());
    assert!(
        !generated
            .bytes
            .windows(4)
            .any(|window| window == b"Caf\xe9")
    );
}

#[test]
fn archive_list_plan_appends_to_an_existing_empty_archive_section() {
    let existing = b"[Archive]\r\nOther=1\r\n";
    let edit = plan_invalidation(
        InvalidationRule::SyncArchiveList {
            key: "sResourceArchive2List",
            previously_managed: &[],
            selected: &["New.ba2"],
        },
        existing,
    )
    .expect("archive list plan");

    assert_eq!(
        edit.ini,
        b"[Archive]\r\nOther=1\r\nsResourceArchive2List=New.ba2\r\n".to_vec()
    );
    assert_eq!(edit.dummy, None);
}

#[test]
fn archive_list_plan_creates_the_section_without_touching_existing_bytes() {
    let existing = b"[Display]\r\nOther=1\r\n";
    let edit = plan_invalidation(
        InvalidationRule::SyncArchiveList {
            key: "sResourceArchive2List",
            previously_managed: &[],
            selected: &["New.ba2"],
        },
        existing,
    )
    .expect("archive list plan");

    assert_eq!(
        edit.ini,
        b"[Display]\r\nOther=1\r\n[Archive]\r\nsResourceArchive2List=New.ba2\r\n".to_vec()
    );
    assert_eq!(edit.dummy, None);
}

#[test]
fn archive_list_plan_creates_the_section_in_an_empty_ini() {
    let edit = plan_invalidation(
        InvalidationRule::SyncArchiveList {
            key: "sResourceArchive2List",
            previously_managed: &[],
            selected: &["New.ba2"],
        },
        b"",
    )
    .expect("archive list plan");

    assert_eq!(
        edit.ini,
        b"[Archive]\nsResourceArchive2List=New.ba2\n".to_vec()
    );
    assert_eq!(edit.dummy, None);
}

#[test]
fn archive_list_plan_stops_at_a_duplicate_archive_header() {
    let existing = b"[Archive]\r\nsResourceArchive2List=Owned.ba2\r\n[Archive]\r\nsResourceArchive2List=User.ba2\r\n[Display]\r\nOther=1\r\n";
    let edit = plan_invalidation(
        InvalidationRule::SyncArchiveList {
            key: "sResourceArchive2List",
            previously_managed: &["owned.ba2"],
            selected: &["New.ba2"],
        },
        existing,
    )
    .expect("archive list plan");

    // The second [Archive] block was not read, so it is preserved verbatim.
    assert_eq!(
        edit.ini,
        b"[Archive]\r\nsResourceArchive2List=New.ba2\r\n[Archive]\r\nsResourceArchive2List=User.ba2\r\n[Display]\r\nOther=1\r\n".to_vec()
    );
    assert_eq!(edit.dummy, None);
}

#[test]
fn classic_header_never_reports_the_modern_light_flag() {
    let mut classic = *b"TES4\x11\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0MAST\x0b\0Legacy.esm\0";
    classic[8] = 0x01;
    classic[9] = 0x02;
    assert_eq!(
        PluginHeader::ClassicTes4.read(&classic),
        Ok(PluginFacts {
            master: true,
            esl: false,
            masters: vec!["Legacy.esm".to_owned()],
        })
    );

    let mut modern = [0u8; 24];
    modern[..4].copy_from_slice(b"TES4");
    modern[8] = 0x01;
    modern[9] = 0x02;
    assert_eq!(
        PluginHeader::ModernTes4.read(&modern),
        Ok(PluginFacts {
            master: true,
            esl: true,
            masters: vec![],
        })
    );
}
