use std::collections::BTreeSet;

use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::behaviour::{DeployContext, DeployInputFile};
use marduk_games::features::bethesda::{
    CccSource, DummyBsa, InvalidationRule, LiveEntry, LivePlugins, OrderSource, PluginHeader,
    PluginText, dummy_bsa_bytes, filter_blueprint_lines, implicit_plugins_for, ini_files,
    live_text_lane, patch_enblocal_linux_version, plan_invalidation, plugins_txt_filename,
    title_policy,
};
use marduk_games::features::layout::LayoutMapping;
use marduk_games::features::plugins_txt::{
    is_blueprint_flagged, parse_plugins_txt, read_plugin_header_with_size,
};
use marduk_games::{
    ArchiveCapability, BethesdaPlugin, DeployCapability, LaunchCapability, PluginCapability,
    SaveCapability, SettingsCapability, titles::title,
};

fn rels(paths: &[&str]) -> Vec<RelativePath> {
    paths
        .iter()
        .map(|p| RelativePath::parse(p).unwrap())
        .collect()
}

fn tes4(version_24: bool, flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut body = Vec::new();
    for master in masters {
        body.extend_from_slice(b"MAST");
        body.extend_from_slice(&((master.len() + 1) as u16).to_le_bytes());
        body.extend_from_slice(master.as_bytes());
        body.push(0);
    }
    let mut out = b"TES4".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    if version_24 {
        out.extend_from_slice(&[0u8; 12]);
    } else {
        out.extend_from_slice(&[0u8; 8]);
    }
    out.extend_from_slice(&body);
    out
}

#[test]
fn starfield_capabilities_and_policy_match_parity() {
    let sf = title("starfield").unwrap();
    assert_eq!(sf.behaviour().tag(), "bethesda_modern");
    assert_eq!(sf.deploy(), DeployCapability::Files);
    assert_eq!(sf.launch(), LaunchCapability::InRoot("Starfield.exe"));
    assert_eq!(
        sf.plugins(),
        PluginCapability::PluginsTxt(BethesdaPlugin::new(PluginText::Starred, OrderSource::Text,))
    );
    assert_eq!(sf.archives(), ArchiveCapability::Ba2Only);
    assert_eq!(
        ini_files(sf.settings()),
        Some(["Starfield.ini", "StarfieldPrefs.ini", "StarfieldCustom.ini",].as_slice())
    );
    assert_eq!(sf.settings_directory(), "Starfield");
    assert!(live_text_lane(sf));
    assert_eq!(plugins_txt_filename(sf), "Plugins.txt");

    let policy = title_policy(sf).expect("starfield policy");
    assert_eq!(
        policy.ccc,
        Some(("Starfield.ccc", CccSource::DocumentsThenInstall))
    );
    assert!(policy.strip_blueprints);
    assert_eq!(policy.invalidation_ini, Some("StarfieldCustom.ini"));

    let implicit = implicit_plugins_for(sf, b"CreationA.esm\n").unwrap();
    assert!(implicit.iter().any(|p| p == "Starfield.esm"));
    assert!(implicit.iter().any(|p| p == "CreationA.esm"));

    // Blueprint-flag and BlueprintShips-* stripping from Plugins.txt
    let bp_header = tes4(true, 0x0800, &[]);
    assert!(is_blueprint_flagged(&bp_header));
    let live = LivePlugins {
        entries: vec![
            LiveEntry {
                name: "MyMod.esm".into(),
                enabled: true,
            },
            LiveEntry {
                name: "BlueprintShips-MyShip.esm".into(),
                enabled: true,
            },
            LiveEntry {
                name: "CustomFlagged.esm".into(),
                enabled: true,
            },
        ],
        ignored: vec![],
    };
    let generated = PluginText::Starred
        .generate(&[], &[], &live, &implicit)
        .unwrap();
    let flagged: BTreeSet<String> = ["customflagged.esm".to_owned()].into_iter().collect();
    let filtered = filter_blueprint_lines(generated, &flagged);
    let parsed = parse_plugins_txt(&filtered.bytes).unwrap();
    assert_eq!(
        parsed
            .entries
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["MyMod.esm"]
    );

    // StarfieldCustom.ini [Archive]
    let inv = plan_invalidation(InvalidationRule::LooseFiles, b"").unwrap();
    let ini_text = String::from_utf8(inv.ini).unwrap();
    assert!(ini_text.contains("[Archive]"));
    assert!(ini_text.contains("bInvalidateOlderFiles=1"));
    assert!(ini_text.contains("sResourceDataDirsFinal="));

    // SFSE routing -> GameRoot
    let loader = RelativePath::parse("sfse_loader.exe").unwrap();
    let dll = RelativePath::parse("sfse_1_14_70.dll").unwrap();
    let files = [
        DeployInputFile::new("1", &loader, &loader, None),
        DeployInputFile::new("1", &dll, &dll, None),
    ];
    let ctx = DeployContext {
        placed_files: &files,
        ..DeployContext::new(sf.socket_meta())
    };
    let plan = sf.behaviour().plan_deploy(&ctx).unwrap();
    assert_eq!(
        plan.route_overrides,
        vec![
            (
                loader.clone(),
                RootRole::GameRoot,
                RelativePath::parse("sfse_loader.exe").unwrap(),
            ),
            (
                dll.clone(),
                RootRole::GameRoot,
                RelativePath::parse("sfse_1_14_70.dll").unwrap(),
            ),
        ]
    );
}

#[test]
fn fallout76_capabilities_invalidation_and_routing_match_parity() {
    let fo76 = title("fallout76").unwrap();
    assert_eq!(fo76.behaviour().tag(), "bethesda_modern");
    assert_eq!(fo76.deploy(), DeployCapability::Files);
    assert_eq!(fo76.launch(), LaunchCapability::InRoot("Fallout76.exe"));
    assert_eq!(fo76.plugins(), PluginCapability::None);
    assert_eq!(fo76.archives(), ArchiveCapability::Ba2Only);
    assert_eq!(fo76.saves(), SaveCapability::None);
    assert_eq!(
        ini_files(fo76.settings()),
        Some(["Fallout76.ini", "Fallout76Prefs.ini", "Fallout76Custom.ini",].as_slice())
    );
    assert_eq!(fo76.settings_directory(), "Fallout 76");
    assert!(!live_text_lane(fo76));

    // Fallout76Custom.ini sync
    let policy = title_policy(fo76).expect("fallout76 policy");
    assert_eq!(policy.invalidation_ini, Some("Fallout76Custom.ini"));
    let edit = marduk_games::features::bethesda::plan_bethesda_settings_ini(
        &policy,
        "Fallout76Custom.ini",
        b"[Archive]\nsResourceArchive2List=SeventySix - Textures01.ba2, OldMod.ba2\n",
        &["LowPrio.ba2", "HighPrio.ba2"],
        &["oldmod.ba2"],
        false,
    )
    .unwrap()
    .expect("should update Fallout76Custom.ini");
    let text = String::from_utf8(edit.primary).unwrap();
    assert!(text.contains("sResourceDataDirsFinal=STRINGS\\"));
    assert!(text.contains("bInvalidateOlderFiles=1"));
    assert!(
        text.contains(
            "sResourceArchive2List=SeventySix - Textures01.ba2, LowPrio.ba2, HighPrio.ba2"
        )
    );

    // dxgi.dll -> GameRoot
    let dxgi = RelativePath::parse("dxgi.dll").unwrap();
    let files = [DeployInputFile::new("1", &dxgi, &dxgi, None)];
    let ctx = DeployContext {
        placed_files: &files,
        ..DeployContext::new(fo76.socket_meta())
    };
    let plan = fo76.behaviour().plan_deploy(&ctx).unwrap();
    assert_eq!(
        plan.route_overrides,
        vec![(dxgi.clone(), RootRole::GameRoot, dxgi)]
    );
}

#[test]
fn enderal_and_enderalse_settings_match_parity() {
    let enderal = title("enderal").unwrap();
    assert_eq!(
        enderal.settings(),
        SettingsCapability::Ini(&["Enderal.ini", "EnderalPrefs.ini"])
    );
    assert_eq!(enderal.settings_directory(), "Enderal");
    assert!(live_text_lane(enderal));

    let enderalse = title("enderalse").unwrap();
    assert_eq!(
        enderalse.settings(),
        SettingsCapability::Ini(&[
            "Enderal.ini",
            "EnderalCustom.ini",
            "Skyrim.ini",
            "SkyrimCustom.ini",
        ])
    );
    assert_eq!(enderalse.settings_directory(), "Enderal Special Edition");
    assert!(live_text_lane(enderalse));
}

#[test]
fn classic_oblivion_fallout3_falloutnv_and_script_extender_routing_match_parity() {
    let oblivion = title("oblivion").unwrap();
    assert_eq!(
        oblivion.plugins(),
        PluginCapability::PluginsTxt(BethesdaPlugin::new(
            PluginText::ActiveOnly,
            OrderSource::Timestamps,
        ))
    );
    assert!(live_text_lane(oblivion));
    assert_eq!(plugins_txt_filename(oblivion), "Plugins.txt");
    let ob_policy = title_policy(oblivion).unwrap();
    assert_eq!(ob_policy.header, PluginHeader::ClassicTes4);
    assert_eq!(
        ob_policy.dummy_bsa,
        Some(DummyBsa {
            name: "Oblivion - Invalidation.bsa",
            version: 0x67,
            backdate: true,
        })
    );
    // ClassicTes4 20-byte header with empty subrecords must read cleanly.
    let classic_hdr = tes4(false, 0x01, &["Oblivion.esm"]);
    let read_hdr =
        read_plugin_header_with_size(&classic_hdr[..], ob_policy.header.header_size()).unwrap();
    assert_eq!(
        ob_policy.header.read(&read_hdr).unwrap().masters,
        ["Oblivion.esm"]
    );

    // Oblivion DummyBsa FileWrite
    let ob_plan = oblivion
        .behaviour()
        .plan_deploy(&DeployContext::new(oblivion.socket_meta()))
        .unwrap();
    assert_eq!(ob_plan.file_writes.len(), 1);
    assert_eq!(ob_plan.file_writes[0].root, RootRole::Data);
    assert_eq!(
        ob_plan.file_writes[0].path.as_str(),
        "Oblivion - Invalidation.bsa"
    );
    assert_eq!(ob_plan.file_writes[0].bytes, dummy_bsa_bytes(0x67));
    assert_eq!(&ob_plan.file_writes[0].bytes[0..8], b"BSA\x00\x67\0\0\0");

    // Fallout 3 & New Vegas DummyBsa + SArchiveList + FalloutCustom.ini (>255 chars)
    for key in ["fallout3", "falloutnv"] {
        let game = title(key).unwrap();
        assert!(live_text_lane(game));
        assert_eq!(plugins_txt_filename(game), "plugins.txt");
        let pol = title_policy(game).unwrap();
        assert_eq!(pol.header, PluginHeader::ClassicTes4);
        assert_eq!(
            pol.dummy_bsa,
            Some(DummyBsa {
                name: "Fallout - Invalidation.bsa",
                version: 0x68,
                backdate: false,
            })
        );
        let plan = game
            .behaviour()
            .plan_deploy(&DeployContext::new(game.socket_meta()))
            .unwrap();
        assert_eq!(
            plan.file_writes[0].path.as_str(),
            "Fallout - Invalidation.bsa"
        );
        assert_eq!(&plan.file_writes[0].bytes[0..8], b"BSA\x00\x68\0\0\0");

        let long_bsas: Vec<String> = (0..15)
            .map(|i| format!("VeryLongArchiveNameForTestingLimit_{i:02}.bsa"))
            .collect();
        let long_refs: Vec<&str> = long_bsas.iter().map(String::as_str).collect();
        let edited = marduk_games::features::bethesda::plan_bethesda_settings_ini(
            &pol,
            "Fallout.ini",
            b"[Archive]\nSArchiveList=Vanilla.bsa\n",
            &long_refs,
            &[],
            true,
        )
        .unwrap()
        .expect("FO3/FNV SArchiveList edit");
        let custom = edited
            .custom_ini
            .expect("over-255 SArchiveList with fix installed writes FalloutCustom.ini");
        assert_eq!(custom.0, "FalloutCustom.ini");
        assert!(
            String::from_utf8(custom.1)
                .unwrap()
                .contains("SArchiveList=Fallout - Invalidation.bsa")
        );
    }

    // Script extender routing across titles + CharGen/Presets/*.jslot + enblocal.ini
    let cases = [
        ("skyrim_se", "skse64_loader.exe", "skse64_loader.exe"),
        ("skyrim_se", "d3dx9_42.dll", "d3dx9_42.dll"),
        ("skyrim_se", "d3dcompiler_47.dll", "d3dcompiler_47.dll"),
        ("fallout4", "f4se_loader.exe", "f4se_loader.exe"),
        ("falloutnv", "nvse_loader.exe", "nvse_loader.exe"),
        ("falloutnv", "FNVpatch.exe", "FNVpatch.exe"),
        ("fallout3", "fose_loader.exe", "fose_loader.exe"),
        ("oblivion", "obse_loader.exe", "obse_loader.exe"),
    ];
    for (key, src, dst) in cases {
        let game = title(key).unwrap();
        let p = RelativePath::parse(src).unwrap();
        let files = [DeployInputFile::new("1", &p, &p, None)];
        let plan = game
            .behaviour()
            .plan_deploy(&DeployContext {
                placed_files: &files,
                ..DeployContext::new(game.socket_meta())
            })
            .unwrap();
        assert_eq!(
            plan.route_overrides,
            vec![(p, RootRole::GameRoot, RelativePath::parse(dst).unwrap())],
            "{key} {src}"
        );
    }

    // Skyrim SE CharGen/Presets/*.jslot -> Data/SKSE/Plugins/CharGen/Presets/*.jslot
    // and enblocal.ini LinuxVersion=true when target_is_linux = true
    let sse = title("skyrim_se").unwrap();
    let jslot = RelativePath::parse("CharGen/Presets/Hero.jslot").unwrap();
    let enb = RelativePath::parse("enblocal.ini").unwrap();
    let enb_bytes = b"[GLOBAL]\r\nUsePatchSpeedhackWithoutGraphics=false\r\n";
    let sse_files = [
        DeployInputFile::new("1", &jslot, &jslot, None),
        DeployInputFile::new("2", &enb, &enb, Some(enb_bytes)),
    ];
    let sse_plan = sse
        .behaviour()
        .plan_deploy(&DeployContext {
            placed_files: &sse_files,
            target_is_linux: true,
            mod_library: None,
            mod_order: &[],
            ..DeployContext::new(sse.socket_meta())
        })
        .unwrap();
    assert_eq!(
        sse_plan.route_overrides,
        vec![(
            jslot,
            RootRole::Data,
            RelativePath::parse("SKSE/Plugins/CharGen/Presets/Hero.jslot").unwrap(),
        )]
    );
    assert_eq!(sse_plan.transforms.len(), 1);
    assert_eq!(
        String::from_utf8(sse_plan.transforms[0].bytes.clone()).unwrap(),
        "[GLOBAL]\r\nUsePatchSpeedhackWithoutGraphics=false\r\nLinuxVersion=true\r\n"
    );
    assert!(
        patch_enblocal_linux_version(b"[global]\nlinuxversion=true\n").is_none(),
        "already-true LinuxVersion should not rewrite"
    );
}

#[test]
fn layout_recognizes_expanded_known_data_dirs_and_ignores_conflict_clutter() {
    let sse = title("skyrim_se").unwrap();
    for dir in [
        "skse",
        "sfse",
        "f4se",
        "nvse",
        "fose",
        "obse",
        "mcm",
        "materials",
        "shadercache",
        "calientetools",
        "nemesis_engine",
        "dyndolod",
        "planetdata",
        "bindings",
        "src",
    ] {
        let entries = rels(&[&format!("ModWrapper/{dir}/file.bin")]);
        let outcome = sse
            .behaviour()
            .plan_import(&sse.socket_meta(), &entries, None)
            .unwrap();
        assert_eq!(outcome.mapping, LayoutMapping::Wrapper, "{dir}");
        assert_eq!(
            outcome.files[0].target.as_str(),
            format!("{dir}/file.bin"),
            "{dir}"
        );
    }

    let cluttered = rels(&[
        "textures/wall.dds",
        "info.xml",
        "Docs/README_FIRST.txt",
        "CHANGELOG.md",
        "nexus.url",
        "backup.zip",
        "Fallout76Custom.ini",
    ]);
    let sse_out = sse
        .behaviour()
        .plan_import(&sse.socket_meta(), &cluttered, None)
        .unwrap();
    assert!(sse_out.ignored.is_empty());
    assert_eq!(sse_out.files.len(), cluttered.len());

    let placed: Vec<marduk_games::behaviour::DeployInputFile<'_>> = cluttered
        .iter()
        .map(|p| marduk_games::behaviour::DeployInputFile::new("m", p, p, None))
        .collect();
    let sse_plan = sse
        .behaviour()
        .plan_deploy(&DeployContext {
            socket: sse.socket_meta(),
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    // Fallout76Custom.ini is NOT skipped for Skyrim SE, only the 5 shared clutter patterns.
    let skipped_sse: Vec<&str> = sse_plan
        .skipped_targets
        .iter()
        .map(|p| p.as_str())
        .collect();
    assert_eq!(
        skipped_sse,
        vec![
            "info.xml",
            "Docs/README_FIRST.txt",
            "CHANGELOG.md",
            "nexus.url",
            "backup.zip"
        ]
    );

    let fo76 = title("fallout76").unwrap();
    let fo76_plan = fo76
        .behaviour()
        .plan_deploy(&DeployContext {
            socket: fo76.socket_meta(),
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    let skipped_fo76: Vec<&str> = fo76_plan
        .skipped_targets
        .iter()
        .map(|p| p.as_str())
        .collect();
    assert_eq!(
        skipped_fo76,
        vec![
            "info.xml",
            "Docs/README_FIRST.txt",
            "CHANGELOG.md",
            "nexus.url",
            "backup.zip",
            "Fallout76Custom.ini"
        ]
    );
}
