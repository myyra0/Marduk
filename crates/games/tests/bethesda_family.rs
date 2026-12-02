use marduk_core::targets::RelativePath;
use marduk_games::features::bethesda::{
    ArchiveFormat, CccSource, DummyBsa, InvalidationEdit, InvalidationRule, LiveEntry, LivePlugins,
    LoadOrderEntry, ManagedPlugin, OrderSource, PluginFacts, PluginHeader, PluginText,
    PluginVariant, archive_source, flag_variant, implicit_plugins, ini_files, live_text_lane,
    plan_invalidation, read_ccc,
};
use marduk_games::{InstallerKind, SaveCapability, titles};

fn row(name: &str, enabled: bool) -> LoadOrderEntry {
    LoadOrderEntry {
        name: name.to_owned(),
        enabled,
    }
}

fn live(name: &str, enabled: bool) -> LiveEntry {
    LiveEntry {
        name: name.to_owned(),
        enabled,
    }
}

#[test]
fn classic_live_text_lists_only_active_plugins_without_stars() {
    let text = PluginText::ActiveOnly;
    let read = text.read(b"# installed\r\nCaf\xe9.esp\r\nBase.esm\r\n");
    assert_eq!(
        read,
        Ok(LivePlugins {
            entries: vec![live("Café.esp", true), live("Base.esm", true)],
            ignored: vec!["# installed".to_owned()],
        })
    );
}

#[test]
fn classic_live_writer_omits_disabled_rows_and_keeps_cp1252_names() {
    assert_eq!(
        PluginText::ActiveOnly
            .generate(
                &[
                    row("Base.esm", true),
                    row("Café.esp", true),
                    row("Off.esp", false)
                ],
                &[("Base.esm", true), ("Café.esp", false), ("Off.esp", false),].map(
                    |(name, master)| ManagedPlugin {
                        name: name.to_owned(),
                        facts: PluginFacts {
                            master,
                            esl: false,
                            masters: vec![]
                        },
                    }
                ),
                &LivePlugins {
                    entries: vec![],
                    ignored: vec![]
                },
                &[],
            )
            .map(|result| result.bytes),
        Ok(b"Base.esm\nCaf\xe9.esp\n".to_vec())
    );
}

#[test]
fn timestamp_order_is_independent_of_active_list_and_inventory_order() {
    let active = [live("Later.esp", true), live("FIRST.esp", true)];
    let installed = [("Later.esp", 30), ("Off.esp", 20), ("First.esp", 10)];
    assert_eq!(
        OrderSource::Timestamps.resolve(&active, &installed, None),
        Ok(vec![
            row("First.esp", true),
            row("Off.esp", false),
            row("Later.esp", true)
        ])
    );
}

#[test]
fn plain_text_order_does_not_consult_timestamps() {
    let active = [live("Later.esp", true), live("First.esp", true)];
    let installed = [("First.esp", 10), ("Later.esp", 30)];
    assert_eq!(
        OrderSource::Text.resolve(&active, &installed, None),
        Ok(vec![row("Later.esp", true), row("First.esp", true)])
    );
}

#[test]
fn supported_ini_override_uses_timestamps_and_ignores_live_activation() {
    let active = [live("List.esp", true)];
    let installed = [("Ini.esp", 30), ("List.esp", 10), ("Second.esp", 20)];
    let ini = b"[Archive]\r\nsTestFile3=List.esp\r\n[general]\r\nSTestFile2=Second.esp\r\nsTestFile1=ini.esp\r\n";
    assert_eq!(
        OrderSource::TextUnlessTestFiles.resolve(&active, &installed, Some(ini)),
        Ok(vec![
            row("List.esp", false),
            row("Second.esp", true),
            row("Ini.esp", true)
        ])
    );
    assert_eq!(
        OrderSource::TextUnlessTestFiles.resolve(
            &active,
            &[("List.esp", 10)],
            Some(b"[Archive]\nsTestFile1=Ini.esp\n[General]\nsTestFile11=Ini.esp\n"),
        ),
        Ok(vec![row("List.esp", true)])
    );
}

#[test]
fn classic_tes4_header_reads_master_flag_without_assuming_modern_header_size() {
    let mut bytes = *b"TES4\x11\0\0\0\x01\0\0\0\0\0\0\0\0\0\0\0MAST\x0b\0Legacy.esm\0";
    assert_eq!(
        PluginHeader::ClassicTes4.read(&bytes),
        Ok(PluginFacts {
            master: true,
            esl: false,
            masters: vec!["Legacy.esm".to_owned()]
        })
    );
    bytes[4] += 1;
    assert!(PluginHeader::ClassicTes4.read(&bytes).is_err());
}

#[test]
fn documents_ccc_shadows_rather_than_merges_with_install_ccc() {
    let documents = b"UserCreation.esl\r\n".as_slice();
    let install = b"InstallCreation.esl\r\n".as_slice();
    assert_eq!(
        CccSource::DocumentsThenInstall.select(Some(documents), Some(install)),
        Some(documents)
    );
    assert_eq!(
        CccSource::DocumentsThenInstall.select(None, Some(install)),
        Some(install)
    );
    assert_eq!(CccSource::Install.select(Some(documents), None), None);
    assert_eq!(
        CccSource::DocumentsThenInstall.select(Some(b""), Some(install)),
        Some(b"".as_slice())
    );
}

#[test]
fn ccc_manifest_has_no_implicit_skyrim_masters() {
    assert_eq!(
        read_ccc(
            b"\xef\xbb\xbf# official content\r\nCreation.esl\r\ncreation.esl\r\nOther.esm\r\n"
        ),
        Ok(vec!["Creation.esl".to_owned(), "Other.esm".to_owned()])
    );
    assert!(read_ccc(b"../Creation.esl\n").is_err());
}

#[test]
fn native_archive_candidates_use_declared_container_not_package_suffixes() {
    let bsa = RelativePath::parse("Example.BSA").unwrap();
    let ba2 = RelativePath::parse("Example - Main.BA2").unwrap();
    let zip = RelativePath::parse("Example.ba2.zip").unwrap();
    assert_eq!(
        archive_source(&[ArchiveFormat::Bsa], &bsa),
        Some(ArchiveFormat::Bsa)
    );
    assert_eq!(archive_source(&[ArchiveFormat::Bsa], &ba2), None);
    assert_eq!(
        archive_source(&[ArchiveFormat::Ba2], &ba2),
        Some(ArchiveFormat::Ba2)
    );
    assert_eq!(archive_source(&[ArchiveFormat::Ba2], &bsa), None);
    assert_eq!(
        archive_source(&[ArchiveFormat::Ba2, ArchiveFormat::Bsa], &zip),
        None
    );
}

#[test]
fn classic_invalidation_plans_dummy_and_preserves_unrelated_ini_bytes() {
    let dummy = DummyBsa {
        name: "Oblivion - Invalidation.bsa",
        version: 0x67,
        backdate: true,
    };
    let existing = b"; l\xe9ger\r\n[Archive]\r\nbInvalidateOlderFiles=0\r\nsArchiveList=Vanilla.bsa\r\n[Display]\r\nOther=1\r\n";
    assert_eq!(
        plan_invalidation(InvalidationRule::RedirectBsa { key: "sArchiveList", dummy }, existing),
        Ok(InvalidationEdit {
            ini: b"; l\xe9ger\r\n[Archive]\r\nbInvalidateOlderFiles=1\r\nsArchiveList=Oblivion - Invalidation.bsa, Vanilla.bsa\r\n[Display]\r\nOther=1\r\n".to_vec(),
            dummy: Some(dummy),
        })
    );
}

#[test]
fn modern_loose_file_invalidation_needs_no_dummy_or_backdating() {
    let existing = b"[Archive]\r\nbInvalidateOlderFiles=0\r\nsResourceDataDirsFinal=STRINGS\\\r\n";
    assert_eq!(
        plan_invalidation(InvalidationRule::LooseFiles, existing),
        Ok(InvalidationEdit {
            ini: b"[Archive]\r\nbInvalidateOlderFiles=1\r\nsResourceDataDirsFinal=\r\n".to_vec(),
            dummy: None,
        })
    );
}

#[test]
fn ini_bound_ba2_list_replaces_only_previously_owned_entries() {
    let existing = b"[Archive]\r\nsResourceArchive2List=Vanilla.ba2, Older.BA2, User.ba2\r\n";
    assert_eq!(
        plan_invalidation(
            InvalidationRule::SyncArchiveList {
                key: "sResourceArchive2List",
                previously_managed: &["older.ba2"],
                selected: &["USER.BA2", "Next.ba2"],
            },
            existing,
        ),
        Ok(InvalidationEdit {
            ini: b"[Archive]\r\nsResourceArchive2List=Vanilla.ba2, User.ba2, Next.ba2\r\n".to_vec(),
            dummy: None,
        })
    );
}

#[test]
fn skyrim_se_family_adapters_keep_live_text_ccc_and_capability_boundaries() {
    let title = titles::title("skyrim_se").unwrap();
    assert_eq!(
        ini_files(title.settings()),
        Some(["Skyrim.ini", "SkyrimPrefs.ini", "SkyrimCustom.ini"].as_slice())
    );
    let SaveCapability::Documents(roots) = title.saves() else {
        panic!("expected document-relative save roots");
    };
    assert_eq!(
        roots.iter().map(|root| root.relative).collect::<Vec<_>>(),
        [
            "My Games/Skyrim Special Edition/Saves",
            "My Games/Skyrim Special Edition GOG/Saves"
        ]
    );
    assert!(roots.iter().all(|root| root.extensions == ["ess", "skse"]));
    assert_eq!(
        title.installers(),
        &[InstallerKind::Fomod, InstallerKind::Bain]
    );
    assert_eq!(flag_variant(title), Some(PluginVariant::SkyrimSe));
    assert!(live_text_lane(title));
    assert_eq!(
        flag_variant(titles::title("morrowind_openmw").unwrap()),
        None
    );
    let oblivion = titles::title("oblivion").unwrap();
    assert_eq!(flag_variant(oblivion), None);
    assert!(
        live_text_lane(oblivion),
        "every reviewed PluginsTxt Bethesda title has a live writer"
    );
    assert!(!live_text_lane(titles::title("morrowind").unwrap()));
    let implicit = implicit_plugins(b"\xef\xbb\xbfCreation.esl\nCREATION.esl\n").unwrap();
    assert_eq!(implicit.last().map(String::as_str), Some("Creation.esl"));
    let live_text = PluginText::Starred
        .read(b"*Caf\xe9.esp\r\nOff.esp\r\n*Creation.esl\r\n")
        .unwrap();
    assert_eq!(
        live_text.entries,
        [
            live("Café.esp", true),
            live("Off.esp", false),
            live("Creation.esl", true)
        ]
    );
    assert_eq!(
        PluginText::Starred
            .generate(&[], &[], &live_text, &implicit)
            .map(|result| result.bytes),
        Ok(b"*Caf\xe9.esp\nOff.esp\n".to_vec())
    );
}
