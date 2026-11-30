use marduk_core::targets::RelativePath;
use marduk_games::features::local::{
    self, Baseline, Context, Effect, LoaderReview, Member, Package, Plan, Refusal, Reverse, Root,
    Runtime, Scope, Target, Variant, dao, darktide, hades, ja3, kcd, lml, nms, redmod, rimworld,
    seven_days, shimloader, sims, smapi, ue_consumers, witcher3, zomboid,
};

fn path(s: &str) -> RelativePath {
    RelativePath::parse(s).unwrap()
}

fn variant(app: Option<u32>, executable: &str) -> Variant {
    Variant {
        app,
        executable: path(executable),
        runtime: Runtime::Proton,
        revision: [7; 32],
        scope: scope(),
    }
}

fn steam(app: u32, executable: &str) -> Variant {
    variant(Some(app), executable)
}

fn scope() -> Scope {
    Scope {
        installation: 11,
        profile: 5,
        view: 23,
    }
}

fn target(root: Root, spelling: &str) -> Target {
    Target {
        root,
        path: path(spelling),
    }
}

fn baseline<'a>(root: Root, path: &str, bytes: Option<&'a [u8]>) -> Baseline<'a> {
    Baseline {
        scope: scope(),
        target: target(root, path),
        bytes,
    }
}

fn context<'a>(v: &'a Variant, baselines: &'a [Baseline<'a>]) -> Context<'a> {
    Context {
        reviewed: v,
        current: v,
        baselines,
    }
}

fn loader<T>(v: &Variant, selected: T) -> LoaderReview<T> {
    LoaderReview {
        scope: v.scope,
        revision: v.revision,
        selected,
    }
}

fn member(spelling: &str, metadata: Option<&'static [u8]>) -> Member<'static> {
    Member {
        path: path(spelling),
        metadata,
    }
}

fn enabled<'a>(id: &'a str, members: &'a [Member<'a>]) -> Package<'a> {
    Package {
        id,
        enabled: true,
        members,
    }
}

fn targets<I>(result: Result<Plan<I>, Refusal>) -> Result<Vec<Target>, Refusal> {
    result.map(|plan| plan.files.into_iter().map(|file| file.target).collect())
}

fn assert_paths<I>(result: Result<Plan<I>, Refusal>, expected: &[(Root, &str)]) {
    assert_eq!(
        targets(result),
        Ok(expected.iter().map(|&(r, p)| target(r, p)).collect())
    );
}

fn generated<I>(
    result: Result<Plan<I>, Refusal>,
    root: Root,
    spelling: &str,
) -> Result<Option<Vec<u8>>, Refusal> {
    let wanted = target(root, spelling);
    result.map(|plan| {
        plan.effects
            .into_iter()
            .find(|row| row.target == wanted)
            .map(|row| row.written)
    })
}

const CYBERPUNK: &str = "bin/x64/Cyberpunk2077.exe";
const REDMOD_TOOL: &str = "tools/redmod/bin/redMod.exe";

#[test]
fn redmod_keeps_red_packages_and_archive_companions_in_separate_lanes() {
    let v = steam(1091500, CYBERPUNK);
    let files = [
        member(
            "mods/Glass/info.json",
            Some(br#"{"name":"Glass","version":"1.0"}"#),
        ),
        member("mods/Glass/archives/glass.archive", None),
        member("archive/pc/patch/loose.archive", None),
        member("archive/pc/patch/loose.archive.xl", None),
    ];
    assert_paths(
        redmod::plan(
            context(&v, &[]),
            &[enabled("Glass", &files)],
            false,
            Some(&loader(&v, path(REDMOD_TOOL))),
        ),
        &[
            (Root::Install, "mods/Glass/info.json"),
            (Root::Install, "mods/Glass/archives/glass.archive"),
            (Root::Install, "archive/pc/mod/loose.archive"),
            (Root::Install, "archive/pc/mod/loose.archive.xl"),
        ],
    );
}

#[test]
fn redmod_first_wins_for_both_independent_consumers() {
    let v = steam(1091500, CYBERPUNK);
    let low = [
        member(
            "mods/Low/info.json",
            Some(br#"{"name":"Low","version":"1"}"#),
        ),
        member("mods/Low/scripts/base.script", None),
        member("archive/pc/mod/aaa.archive", None),
    ];
    let high = [
        member(
            "mods/High/info.json",
            Some(br#"{"name":"High","version":"1"}"#),
        ),
        member("mods/High/scripts/base.script", None),
        member("archive/pc/mod/zzz.archive", None),
    ];
    let disabled = [member("archive/pc/mod/disabled.archive", None)];
    let units = [
        enabled("profile-low", &low),
        Package {
            enabled: false,
            ..enabled("disabled", &disabled)
        },
        enabled("profile-high", &high),
    ];
    let order = baseline(Root::Install, "archive/pc/mod/modlist.txt", None);
    let result = redmod::plan(
        context(&v, &[order]),
        &units,
        true,
        Some(&loader(&v, path(REDMOD_TOOL))),
    );
    assert_eq!(
        result.as_ref().map(|p| p.intent.as_ref()),
        Ok(Some(&redmod::Intent {
            tool: path(REDMOD_TOOL),
            deploy_ids: vec!["High".into(), "Low".into()],
            launch_arg: "-modded",
        }))
    );
    assert_eq!(
        generated(result, Root::Install, "archive/pc/mod/modlist.txt"),
        Ok(Some(b"zzz.archive\naaa.archive\n".to_vec()))
    );
}

#[test]
fn redmod_does_not_replace_authored_archive_order() {
    let v = steam(1091500, CYBERPUNK);
    let order = baseline(
        Root::Install,
        "archive/pc/mod/modlist.txt",
        Some(b"# user\r\nold.archive\r\n"),
    );
    let files = [member("archive/pc/mod/new.archive", None)];
    assert_eq!(
        generated(
            redmod::plan(context(&v, &[order]), &[enabled("new", &files)], true, None),
            Root::Install,
            "archive/pc/mod/modlist.txt"
        ),
        Ok(None)
    );
}

#[test]
fn redmod_refuses_changed_build_or_missing_selected_tool() {
    let v = steam(1091500, CYBERPUNK);
    let mut changed = v.clone();
    changed.revision = [9; 32];
    let files = [
        member(
            "mods/Glass/info.json",
            Some(br#"{"name":"Glass","version":"1"}"#),
        ),
        member("mods/Glass/archives/glass.archive", None),
    ];
    let units = [enabled("Glass", &files)];
    assert_eq!(
        redmod::plan(
            Context {
                current: &changed,
                ..context(&v, &[])
            },
            &units,
            false,
            Some(&loader(&v, path(REDMOD_TOOL)))
        ),
        Err(Refusal::StaleVariant)
    );
    assert_eq!(
        redmod::plan(context(&v, &[]), &units, false, None),
        Err(Refusal::MissingLoader)
    );
}

const KCD1: &str = "bin/win64/KingdomCome.exe";
const KCD2: &str = "bin/Win64MasterMasterSteamPGO/KingdomCome.exe";

#[test]
fn kcd_uses_folder_for_original_and_manifest_id_for_sequel() {
    let files = [
        member(
            "Bundle/CombatA/mod.manifest",
            Some(
                b"<kcd_mod><info><name>Combat A</name><modid>combat_alpha</modid></info></kcd_mod>",
            ),
        ),
        member("Bundle/CombatA/Data/Fix.pak", None),
        member("Bundle/CombatA/Localization/English.pak", None),
    ];
    let order = [baseline(Root::Install, "Mods/mod_order.txt", None)];
    let units = [enabled("download-label", &files)];
    for (app, exe, expected) in [
        (379430, KCD1, "CombatA\n"),
        (1771300, KCD2, "combat_alpha\n"),
    ] {
        let v = steam(app, exe);
        let result = kcd::plan(context(&v, &order), &units, &[]);
        assert_paths(
            result.clone(),
            &[
                (Root::Install, "Mods/CombatA/mod.manifest"),
                (Root::Install, "Mods/CombatA/Data/Fix.pak"),
                (Root::Install, "Mods/CombatA/Localization/English.pak"),
            ],
        );
        assert_eq!(
            generated(result, Root::Install, "Mods/mod_order.txt"),
            Ok(Some(expected.as_bytes().to_vec()))
        );
    }
}

#[test]
fn kcd_deploys_root_level_package_under_its_own_folder() {
    let files = [
        member(
            "mod.manifest",
            Some(b"<kcd_mod><info><modid>root_mod</modid></info></kcd_mod>"),
        ),
        member("Data/root.pak", None),
    ];
    let order = [baseline(Root::Install, "Mods/mod_order.txt", None)];
    let units = [enabled("root-pack", &files)];
    for (app, exe, id) in [(379430, KCD1, "root-pack"), (1771300, KCD2, "root_mod")] {
        let v = steam(app, exe);
        let result = kcd::plan(context(&v, &order), &units, &[]);
        assert_paths(
            result.clone(),
            &[
                (Root::Install, "Mods/root-pack/mod.manifest"),
                (Root::Install, "Mods/root-pack/Data/root.pak"),
            ],
        );
        assert_eq!(
            generated(result, Root::Install, "Mods/mod_order.txt"),
            Ok(Some(format!("{id}\n").into_bytes()))
        );
    }
}

#[test]
fn kcd_preserves_manual_allowlist_and_drops_disabled_managed_id() {
    let v = steam(1771300, KCD2);
    let on = [
        member(
            "On/mod.manifest",
            Some(b"<kcd_mod><info><modid>enabled_mod</modid></info></kcd_mod>"),
        ),
        member("On/Data/On.pak", None),
    ];
    let off = [
        member(
            "Off/mod.manifest",
            Some(b"<kcd_mod><info><modid>disabled_mod</modid></info></kcd_mod>"),
        ),
        member("Off/Data/Off.pak", None),
    ];
    for (original, expected) in [
        (
            Some(&b"# Manual\r\nworkshop_b\r\ndisabled_mod\r\n"[..]),
            &b"workshop_b\nenabled_mod\n"[..],
        ),
        (Some(&b""[..]), &b"enabled_mod\n"[..]),
        (None, &b"workshop_a\nworkshop_b\nenabled_mod\n"[..]),
    ] {
        let order = [baseline(Root::Install, "Mods/mod_order.txt", original)];
        let units = [
            enabled("On", &on),
            Package {
                enabled: false,
                ..enabled("Off", &off)
            },
        ];
        assert_eq!(
            generated(
                kcd::plan(context(&v, &order), &units, &["workshop_a", "workshop_b"]),
                Root::Install,
                "Mods/mod_order.txt"
            ),
            Ok(Some(expected.to_vec()))
        );
    }
}

#[test]
fn kcd_rejects_original_binary_as_sequel() {
    let v = steam(1771300, KCD1);
    assert_eq!(
        kcd::plan(context(&v, &[]), &[], &[]),
        Err(Refusal::WrongVariant)
    );
}

#[test]
fn darktide_order_uses_mod_marker_excludes_framework_and_respects_explicit_dependency() {
    let v = steam(1361210, "binaries/Darktide.exe");
    let app = [
        member("skin/skin.mod", None),
        member("skin/scripts/skin.lua", None),
    ];
    let dep = [member("support/support.mod", None)];
    let framework = [member("dmf/dmf.mod", None), member("base/base.mod", None)];
    let off = [member("off/off.mod", None)];
    let units = [
        enabled("skin-download", &app),
        enabled("framework", &framework),
        Package {
            enabled: false,
            ..enabled("disabled", &off)
        },
        enabled("support-download", &dep),
    ];
    let base = [baseline(Root::Install, "mods/mod_load_order.txt", None)];
    let result = darktide::plan(context(&v, &base), &units, &[("skin", "support")]);
    assert_eq!(
        generated(result, Root::Install, "mods/mod_load_order.txt"),
        Ok(Some(b"support\nskin\n".to_vec()))
    );
}

#[test]
fn darktide_never_treats_loader_patcher_as_an_ordinary_payload() {
    let v = steam(1361210, "binaries/Darktide.exe");
    let pack = [
        member("tools/dtkit-patch.exe", None),
        member("toggle_darktide_mods.bat", None),
    ];
    assert_eq!(
        darktide::plan(context(&v, &[]), &[enabled("loader", &pack)], &[]),
        Err(Refusal::ProtectedMember)
    );
}

const DAO_EXE: &str = "bin_ship/DAOrigins.exe";
const DAO_ADDINS: &str = "BioWare/Dragon Age/Settings/AddIns.xml";

#[test]
fn dao_routes_dazip_uid_and_loose_overrides_to_documents() {
    let v = steam(47810, DAO_EXE);
    let zip = [
        member(
            "Manifest.xml",
            Some(br#"<Manifest Type="AddIn"><AddInsList><AddInItem UID="mod.alpha"/></AddInsList></Manifest>"#),
        ),
        member("Contents/AddIns/mod.alpha/core/data/story.erf", None),
    ];
    let loose = [member("packages/core/override/Hair/hair.msh", None)];
    let base = [baseline(
        Root::Documents,
        DAO_ADDINS,
        Some(b"<AddInsList/>"),
    )];
    assert_paths(
        dao::plan(
            context(&v, &base),
            &[
                (dao::Format::Dazip, enabled("da-zip", &zip)),
                (dao::Format::Loose, enabled("hair", &loose)),
            ],
        ),
        &[
            (
                Root::Documents,
                "BioWare/Dragon Age/AddIns/mod.alpha/Manifest.xml",
            ),
            (
                Root::Documents,
                "BioWare/Dragon Age/AddIns/mod.alpha/core/data/story.erf",
            ),
            (
                Root::Documents,
                "BioWare/Dragon Age/packages/core/override/Hair/hair.msh",
            ),
        ],
    );
}

#[test]
fn dao_registry_merges_addins_without_replacing_stock_record() {
    let v = steam(47810, DAO_EXE);
    let original = br#"<AddInsList><AddInItem UID="stock.dlc" Enabled="1"/></AddInsList>"#;
    let installed = [
        member(
            "Manifest.xml",
            Some(br#"<Manifest Type="AddIn"><AddInsList><AddInItem UID="mod.alpha"/></AddInsList></Manifest>"#),
        ),
        member("Contents/AddIns/mod.alpha/core/data/story.erf", None),
    ];
    let off = [
        member(
            "Manifest.xml",
            Some(br#"<Manifest Type="AddIn"><AddInsList><AddInItem UID="mod.off"/></AddInsList></Manifest>"#),
        ),
        member("Contents/AddIns/mod.off/core/data/story.erf", None),
    ];
    let base = [baseline(Root::Documents, DAO_ADDINS, Some(original))];
    let plan = dao::plan(
        context(&v, &base),
        &[
            (dao::Format::Dazip, enabled("on", &installed)),
            (
                dao::Format::Dazip,
                Package {
                    enabled: false,
                    ..enabled("off", &off)
                },
            ),
        ],
    );
    let evidence = plan.map(|p| {
        let row = p
            .effects
            .iter()
            .find(|e| e.target == target(Root::Documents, DAO_ADDINS));
        row.map(|e| {
            let xml = String::from_utf8_lossy(&e.written);
            (
                e.original.clone(),
                xml.contains("stock.dlc"),
                xml.contains("mod.alpha"),
                xml.contains("mod.off"),
            )
        })
    });
    assert_eq!(
        evidence,
        Ok(Some((Some(original.to_vec()), true, true, false)))
    );
}

#[test]
fn dao_rejects_dazip_with_content_under_another_uid() {
    let v = steam(47810, DAO_EXE);
    let zip = [
        member(
            "Manifest.xml",
            Some(br#"<Manifest Type="AddIn"><AddInsList><AddInItem UID="mod.alpha"/></AddInsList></Manifest>"#),
        ),
        member("Contents/AddIns/stock.dlc/core/data/story.erf", None),
    ];
    assert_eq!(
        dao::plan(
            context(&v, &[]),
            &[(dao::Format::Dazip, enabled("bad", &zip))]
        ),
        Err(Refusal::InvalidPackage)
    );
}

#[test]
fn hades_places_import_unit_without_installing_bundled_importer() {
    let v = steam(1145360, "x64Vk/Hades.exe");
    let files = [
        member("wrapper/Sparks/modfile.txt", Some(b"")),
        member("wrapper/Sparks/spark.lua", None),
        member("wrapper/modimporter.py", None),
    ];
    assert_paths(
        hades::plan(
            context(&v, &[]),
            &[(hades::Format::Importer, enabled("Sparks", &files))],
            None,
        ),
        &[
            (Root::Install, "Content/Mods/Sparks/modfile.txt"),
            (Root::Install, "Content/Mods/Sparks/spark.lua"),
        ],
    );
}

#[test]
fn hades_import_generates_only_from_reviewed_target_bytes() {
    let v = steam(1145360, "x64/Hades.exe");
    let mods = [
        member(
            "Spark/modfile.txt",
            Some(b"To \"Scripts/RoomManager.lua\"\nTop Import \"spark.lua\"\n"),
        ),
        member("Spark/spark.lua", None),
    ];
    let base = [baseline(
        Root::Install,
        "Content/Scripts/RoomManager.lua",
        Some(b"-- stock\n"),
    )];
    let result = hades::plan(
        context(&v, &base),
        &[(hades::Format::Importer, enabled("spark", &mods))],
        None,
    );
    assert_eq!(
        generated(result, Root::Install, "Content/Scripts/RoomManager.lua"),
        Ok(Some(
            b"Import \"../Mods/Spark/spark.lua\"\n-- stock\n".to_vec()
        ))
    );
}

#[test]
fn hades_ii_returnofmodding_scopes_three_lanes_by_provider_identity() {
    let v = steam(1145350, "Ship/Hades2.exe");
    let files = [
        member(
            "manifest.json",
            Some(br#"{"name":"Flare","version_number":"1.0.0"}"#),
        ),
        member("plugins/main.lua", None),
        member("plugins_data/assets.json", None),
        member("config/options.cfg", None),
    ];
    assert_paths(
        hades::plan(
            context(&v, &[]),
            &[(
                hades::Format::ReturnOfModding,
                enabled("Author-Flare", &files),
            )],
            Some(&loader(&v, path("Ship/d3d12.dll"))),
        ),
        &[
            (
                Root::Install,
                "Ship/ReturnOfModding/plugins/Author-Flare/main.lua",
            ),
            (
                Root::Install,
                "Ship/ReturnOfModding/plugins_data/Author-Flare/assets.json",
            ),
            (
                Root::Install,
                "Ship/ReturnOfModding/config/Author-Flare/options.cfg",
            ),
        ],
    );
}

#[test]
fn hades_ii_ship_loader_cannot_authorize_release_executable() {
    let v = steam(1145350, "Release/Hades2.exe");
    let files = [member("plugins/main.lua", None)];
    assert_eq!(
        hades::plan(
            context(&v, &[]),
            &[(
                hades::Format::ReturnOfModding,
                enabled("Author-Flare", &files)
            )],
            Some(&loader(&v, path("Ship/d3d12.dll")))
        ),
        Err(Refusal::WrongVariant)
    );
}

#[test]
fn sims_3_routes_packages_overrides_and_saved_sims_separately() {
    let v = steam(47890, "Game/Bin/TS3W.exe");
    let files = [
        member("Mods/Packages/chair.package", None),
        member("Mods/Overrides/skin.package", None),
        member("SavedSims/Sim.sim", None),
    ];
    let cfg = [baseline(
        Root::Documents,
        "Electronic Arts/The Sims 3/Mods/Resource.cfg",
        Some(b"# user's framework"),
    )];
    let result = sims::plan(context(&v, &cfg), &[enabled("mixed", &files)]);
    assert_paths(
        result.clone(),
        &[
            (
                Root::Documents,
                "Electronic Arts/The Sims 3/Mods/Packages/chair.package",
            ),
            (
                Root::Documents,
                "Electronic Arts/The Sims 3/Mods/Overrides/skin.package",
            ),
            (
                Root::Documents,
                "Electronic Arts/The Sims 3/SavedSims/Sim.sim",
            ),
        ],
    );
    assert_eq!(
        generated(
            result,
            Root::Documents,
            "Electronic Arts/The Sims 3/Mods/Resource.cfg"
        ),
        Ok(None)
    );
}

#[test]
fn sims_3_sims3pack_requires_a_separate_launcher_import() {
    let v = steam(47890, "Game/Bin/TS3W.exe");
    let files = [member("Town.Sims3Pack", None)];
    assert_eq!(
        sims::plan(context(&v, &[]), &[enabled("town", &files)]),
        Err(Refusal::ExternalImport)
    );
}

#[test]
fn sims_4_keeps_tray_companions_out_of_mods() {
    let v = steam(1222670, "Game/Bin/TS4_x64.exe");
    let files = [
        member("Mods/Weather/storm.ts4script", None),
        member("Mods/Weather/storm.package", None),
        member("Lot/family.trayitem", None),
        member("Lot/family.householdbinary", None),
    ];
    assert_paths(
        sims::plan(context(&v, &[]), &[enabled("weather and lot", &files)]),
        &[
            (
                Root::Documents,
                "Electronic Arts/The Sims 4/Mods/Weather/storm.ts4script",
            ),
            (
                Root::Documents,
                "Electronic Arts/The Sims 4/Mods/Weather/storm.package",
            ),
            (
                Root::Documents,
                "Electronic Arts/The Sims 4/Tray/family.trayitem",
            ),
            (
                Root::Documents,
                "Electronic Arts/The Sims 4/Tray/family.householdbinary",
            ),
        ],
    );
}

#[test]
fn sims_4_rejects_deep_script_and_flattened_tray_collision() {
    let v = steam(1222670, "Game/Bin/TS4_x64.exe");
    let deep = [member("Mods/a/b/storm.ts4script", None)];
    assert_eq!(
        sims::plan(context(&v, &[]), &[enabled("deep", &deep)]),
        Err(Refusal::InvalidPackage)
    );
    let colliding = [
        member("Lot/a.trayitem", None),
        member("Other/A.TrayItem", None),
    ];
    assert_eq!(
        sims::plan(context(&v, &[]), &[enabled("two lots", &colliding)]),
        Err(Refusal::Collision)
    );
}

const W3_SETTINGS: &str = "The Witcher 3/mods.settings";

#[test]
fn witcher_mod_settings_ranks_merges_then_priority_and_preserves_external_section() {
    let v = steam(292030, "bin/x64_dx12/witcher3.exe");
    let low = [member("wrapper/mods/modLow/content/scripts/low.ws", None)];
    let high = [
        member("mods/modHigh/content/scripts/high.ws", None),
        member("dlc/dlcHigh/content/data.bin", None),
    ];
    let merged = [member(
        "mods/mod0000_MergedFiles/content/scripts/merged.ws",
        None,
    )];
    let base = [baseline(
        Root::Documents,
        W3_SETTINGS,
        Some(b"; original\r\n[modExternal]\r\nEnabled=0\r\nPriority=44\r\n"),
    )];
    let result = witcher3::plan(
        context(&v, &base),
        &[
            enabled("low", &low),
            enabled("high", &high),
            enabled("merge", &merged),
        ],
        witcher3::Edition::NextGen,
        witcher3::Order::Profile,
        &[],
    );
    let evidence = generated(result, Root::Documents, W3_SETTINGS).map(|b| {
        b.map(|b| {
            let text = String::from_utf8_lossy(&b);
            (
                text.contains("; original\r\n[modExternal]\r\nEnabled=0\r\nPriority=44\r\n"),
                text.contains("[mod0000_MergedFiles]\r\nEnabled=1\r\nPriority=0\r\n"),
                text.contains("[modHigh]\r\nEnabled=1\r\nPriority=1\r\n"),
                text.contains("[modLow]\r\nEnabled=1\r\nPriority=2\r\n"),
                text.contains("[dlcHigh]"),
            )
        })
    });
    assert_eq!(evidence, Ok(Some((true, true, true, true, false))));
}

#[test]
fn witcher_next_gen_filelists_split_renderer_entries_and_keep_menu_xml_in_install() {
    const DIR: &str = "bin/config/r4game/user_config_matrix/pc";
    const DX11: &str = "bin/config/r4game/user_config_matrix/pc/dx11filelist.txt";
    const DX12: &str = "bin/config/r4game/user_config_matrix/pc/dx12filelist.txt";
    let v = steam(499450, "bin/x64/witcher3.exe");
    let files = [member(
        "bin/config/r4game/user_config_matrix/pc/modMenu.xml",
        None,
    )];
    let base = [
        baseline(Root::Install, DX11, Some(b"graphicsdx11.xml;\n")),
        baseline(Root::Install, DX12, Some(b"graphics.xml;\n")),
    ];
    let units = [enabled("menu", &files)];
    let result = witcher3::plan(
        context(&v, &base),
        &units,
        witcher3::Edition::NextGen,
        witcher3::Order::Preserve,
        &["graphicsdx11.xml", "graphics.xml", "~old.xml"],
    );
    assert_paths(
        result.clone(),
        &[(Root::Install, &format!("{DIR}/modMenu.xml"))],
    );
    assert_eq!(
        generated(result.clone(), Root::Install, DX11),
        Ok(Some(b"graphicsdx11.xml;\nmodMenu.xml;\n".to_vec()))
    );
    assert_eq!(
        generated(result, Root::Install, DX12),
        Ok(Some(b"graphics.xml;\nmodMenu.xml;\n".to_vec()))
    );
}

#[test]
fn lml_keeps_legacy_stream_assets_out_of_named_unit_order() {
    let v = steam(1174180, "RDR2.exe");
    let files = [
        member(
            "lml/Alpha/install.xml",
            Some(b"<EasyInstall><Name>Alpha</Name></EasyInstall>"),
        ),
        member("lml/Alpha/data/model.ytd", None),
        member("lml/stream/shared.ytd", None),
    ];
    let base = [baseline(
        Root::Install,
        "lml/mods.xml",
        Some(b"<ModsManager><Mods/><LoadOrder><Mod>External</Mod></LoadOrder></ModsManager>"),
    )];
    let result = lml::plan(context(&v, &base), &[enabled("title", &files)], true);
    assert_paths(
        result.clone(),
        &[
            (Root::Install, "lml/Alpha/install.xml"),
            (Root::Install, "lml/Alpha/data/model.ytd"),
            (Root::Install, "lml/stream/shared.ytd"),
        ],
    );
    let order = generated(result, Root::Install, "lml/mods.xml").map(|b| {
        b.map(|b| {
            let s = String::from_utf8_lossy(&b);
            let (before, sep, after) = s
                .split_once("<LoadOrder>")
                .map(|(before, after)| (before, true, after))
                .unwrap_or(("", false, ""));
            (
                sep,
                before.contains("folder=\"Alpha\""),
                after.contains("<Mod>External</Mod>"),
                after.contains("<Mod>Alpha</Mod>"),
                after.contains("<Mod>stream</Mod>"),
            )
        })
    });
    assert_eq!(order, Ok(Some((true, true, true, true, false))));
}

#[test]
fn rimworld_retains_external_ids_and_removes_previously_managed_disabled_ids() {
    const SETTINGS: &str = "Ludeon Studios/RimWorld by Ludeon Studios/Config/ModsConfig.xml";
    let v = steam(294100, "RimWorldWin64.exe");
    let base = [baseline(Root::LocalLow, SETTINGS, Some(b"<ModsConfigData><version>1.6</version><activeMods><li>ludeon.rimworld</li><li>Author.Old</li><li>external.mod</li></activeMods></ModsConfigData>"))];
    let files = [
        member(
            "Pack/About/About.xml",
            Some(b"<ModMetaData><packageId>author.new</packageId></ModMetaData>"),
        ),
        member("Pack/Defs/Thing.xml", None),
    ];
    let result = rimworld::plan(
        context(&v, &base),
        &[enabled("download", &files)],
        &["author.old"],
    );
    let order = generated(result, Root::LocalLow, SETTINGS).map(|b| {
        b.map(|b| {
            let s = String::from_utf8_lossy(&b);
            (
                s.find("<li>ludeon.rimworld</li>")
                    .zip(s.find("<li>external.mod</li>"))
                    .is_some_and(|(core, external)| core < external),
                s.find("<li>external.mod</li>")
                    .zip(s.find("<li>author.new</li>"))
                    .is_some_and(|(external, managed)| external < managed),
                s.contains("Author.Old"),
            )
        })
    });
    assert_eq!(order, Ok(Some((true, true, false))));
}

#[test]
fn seven_days_keeps_whole_marker_unit_and_routes_only_explicit_data_overlay() {
    let v = steam(251570, "7DaysToDie.exe");
    let modlet = [
        member(
            "Pack/Tools/ModInfo.xml",
            Some(b"<xml><Name value=\"Tools\"/></xml>"),
        ),
        member("Pack/Tools/Config/recipes.xml", None),
    ];
    let data = [member("Data/Config/blocks.xml", None)];
    assert_paths(
        seven_days::plan(
            context(&v, &[]),
            &[enabled("tools", &modlet), enabled("data", &data)],
            true,
        ),
        &[
            (Root::Install, "Mods/10001_Tools/ModInfo.xml"),
            (Root::Install, "Mods/10001_Tools/Config/recipes.xml"),
            (Root::Install, "Data/Config/blocks.xml"),
        ],
    );
}

#[test]
fn zomboid_preserves_version_bundle_in_selected_user_cache() {
    let v = steam(108600, "ProjectZomboid64.exe");
    let files = [
        member("8844/mods/Fix/common/media/common.txt", None),
        member("8844/mods/Fix/42/mod.info", Some(b"name=Fix\nid=Fix")),
        member("8844/mods/Fix/42.2/mod.info", Some(b"name=Fix\nid=Fix")),
        member("8844/workshop.txt", None),
    ];
    let result = zomboid::plan(
        context(&v, &[]),
        &[enabled("fix", &files)],
        zomboid::Build::B42,
    );
    assert_paths(
        result.clone(),
        &[
            (Root::UserCache, "mods/Fix/common/media/common.txt"),
            (Root::UserCache, "mods/Fix/42/mod.info"),
            (Root::UserCache, "mods/Fix/42.2/mod.info"),
        ],
    );
    assert_eq!(result.map(|p| p.effects), Ok(vec![]));
}

#[test]
fn zomboid_does_not_install_b42_children_as_b41_units() {
    let v = steam(108600, "ProjectZomboid64.exe");
    let files = [
        member("Fix/common/media/common.txt", None),
        member("Fix/42/mod.info", Some(b"name=Fix\nid=Fix")),
    ];
    assert_eq!(
        zomboid::plan(
            context(&v, &[]),
            &[enabled("fix", &files)],
            zomboid::Build::B41
        ),
        Err(Refusal::WrongVariant)
    );
}

#[test]
fn palworld_separates_palschema_and_swapjson_consumer_paths() {
    let v = steam(1623730, "Pal/Binaries/Win64/Palworld-Win64-Shipping.exe");
    let schema = [member("PalSchema/mods/Balance/pals/Stats.jsonc", None)];
    let swaps = [member("SwapJSON/cat.json", None)];
    assert_paths(
        ue_consumers::plan(
            context(&v, &[]),
            &[
                (
                    ue_consumers::Consumer::PalSchema,
                    enabled("schema", &schema),
                ),
                (ue_consumers::Consumer::SwapJson, enabled("swap", &swaps)),
            ],
            &[
                loader(&v, ue_consumers::Consumer::PalSchema),
                loader(&v, ue_consumers::Consumer::SwapJson),
            ],
        ),
        &[
            (
                Root::Install,
                "Pal/Binaries/Win64/ue4ss/Mods/PalSchema/mods/Balance/pals/Stats.jsonc",
            ),
            (Root::Install, "Pal/Content/Paks/~mods/SwapJSON/cat.json"),
        ],
    );
}

#[test]
fn reunion_keeps_uplugin_and_internal_content_together_not_in_asset_pak_lane() {
    let v = steam(2909400, "End/Binaries/Win64/ff7rebirth_.exe");
    let files = [
        member(
            "wrapper/Camera/Camera.uplugin",
            Some(br#"{"FileVersion":3}"#),
        ),
        member("wrapper/Camera/Content/Paks/Camera.pak", None),
    ];
    let units = [(ue_consumers::Consumer::Reunion, enabled("camera", &files))];
    assert_paths(
        ue_consumers::plan(
            context(&v, &[]),
            &units,
            &[loader(&v, ue_consumers::Consumer::Reunion)],
        ),
        &[
            (Root::Install, "End/Mods/Camera/Camera.uplugin"),
            (Root::Install, "End/Mods/Camera/Content/Paks/Camera.pak"),
        ],
    );
    assert_eq!(
        ue_consumers::plan(context(&v, &[]), &units, &[]),
        Err(Refusal::MissingLoader)
    );
}

#[test]
fn palworld_server_does_not_use_steam_client_consumer_routes() {
    let v = steam(1623730, "PalServer.exe");
    let files = [member("PalSchema/mods/Balance/pals/Stats.jsonc", None)];
    assert_eq!(
        ue_consumers::plan(
            context(&v, &[]),
            &[(ue_consumers::Consumer::PalSchema, enabled("schema", &files))],
            &[loader(&v, ue_consumers::Consumer::PalSchema)]
        ),
        Err(Refusal::WrongVariant)
    );
}

#[test]
fn shimloader_projects_enabled_payloads_with_a_separate_manifest_and_directory_inputs() {
    let v = variant(
        None,
        "WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe",
    );
    let files = [
        member("mod/Example/Scripts/main.lua", None),
        member("pak/Example.pak", None),
        member("cfg/settings.cfg", None),
        member("overlay/wrapper.dll", None),
    ];
    let off = [member("pak/off.pak", None)];
    let root = path("profile");
    let base = [baseline(Root::Private, "profile/mods.yml", None)];
    let plan = shimloader::plan(
        context(&v, &base),
        &[
            shimloader::Entry {
                package: enabled("Me-Example", &files),
                version: [1, 2, 3],
            },
            shimloader::Entry {
                package: Package {
                    enabled: false,
                    ..enabled("Them-Disabled", &off)
                },
                version: [0, 1, 0],
            },
        ],
        &root,
    );
    assert_paths(
        plan.clone(),
        &[
            (
                Root::Private,
                "profile/shimloader/mod/Me-Example/Example/Scripts/main.lua",
            ),
            (
                Root::Private,
                "profile/shimloader/pak/Me-Example/Example.pak",
            ),
            (Root::Private, "profile/shimloader/cfg/settings.cfg"),
            (
                Root::Private,
                "profile/shimloader/overlay/Me-Example/wrapper.dll",
            ),
        ],
    );
    assert_eq!(
        plan.as_ref().map(|p| &p.intent),
        Ok(&vec![
            ("--mod-dir", path("profile/shimloader/mod")),
            ("--pak-dir", path("profile/shimloader/pak")),
            ("--cfg-dir", path("profile/shimloader/cfg")),
            ("--overlay-dir", path("profile/shimloader/overlay")),
        ])
    );
    assert_eq!(
        generated(plan, Root::Private, "profile/mods.yml").map(|y| y.map(|y| {
            let s = String::from_utf8_lossy(&y);
            let parts = s.split_once("Them-Disabled");
            parts.is_some_and(|(on, off)| {
                on.contains("Me-Example")
                    && on.contains("enabled: true")
                    && off.contains("enabled: false")
            })
        })),
        Ok(Some(true))
    );
}

#[test]
fn reverse_restores_exact_baseline_or_removes_only_originally_absent_target() {
    let target = target(Root::Documents, W3_SETTINGS);
    let mut owned = Effect {
        scope: scope(),
        target: target.clone(),
        original: Some(b"\xef\xbb\xbf\r\nuser".to_vec()),
        written: b"generated\n".to_vec(),
    };
    assert_eq!(
        local::reverse(&owned, scope(), &target, Some(b"generated\n")),
        Ok(Reverse::Restore(b"\xef\xbb\xbf\r\nuser".to_vec()))
    );
    owned.original = Some(Vec::new());
    assert_eq!(
        local::reverse(&owned, scope(), &target, Some(b"generated\n")),
        Ok(Reverse::Restore(Vec::new()))
    );
    owned.original = None;
    assert_eq!(
        local::reverse(&owned, scope(), &target, Some(b"generated\n")),
        Ok(Reverse::Remove)
    );
}

#[test]
fn reverse_refuses_other_scope_other_root_or_post_write_edits() {
    let user = target(Root::Documents, W3_SETTINGS);
    let owned = Effect {
        scope: scope(),
        target: user.clone(),
        original: Some(b"stock".to_vec()),
        written: b"generated".to_vec(),
    };
    for other in [
        Scope {
            installation: 12,
            ..scope()
        },
        Scope {
            profile: 6,
            ..scope()
        },
        Scope {
            view: 24,
            ..scope()
        },
    ] {
        assert_eq!(
            local::reverse(&owned, other, &user, Some(b"generated")),
            Err(Refusal::WrongScope)
        );
    }
    assert_eq!(
        local::reverse(
            &owned,
            scope(),
            &target(Root::Install, W3_SETTINGS),
            Some(b"generated")
        ),
        Err(Refusal::WrongScope)
    );
    assert_eq!(
        local::reverse(&owned, scope(), &user, Some(b"user edit")),
        Err(Refusal::OutputChanged)
    );
}

#[test]
fn kcd_duplicate_runtime_id_across_distinct_units_is_not_deduplicated() {
    let v = steam(1771300, KCD2);
    let metadata = Some(&b"<kcd_mod><info><modid>same</modid></info></kcd_mod>"[..]);
    let first = [
        member("First/mod.manifest", metadata),
        member("First/Data/one.pak", None),
    ];
    let second = [
        member("Second/mod.manifest", metadata),
        member("Second/Data/two.pak", None),
    ];
    let base = [baseline(Root::Install, "Mods/mod_order.txt", None)];
    assert_eq!(
        kcd::plan(
            context(&v, &base),
            &[enabled("first", &first), enabled("second", &second)],
            &[]
        ),
        Err(Refusal::Collision)
    );
}

#[test]
fn kcd_distinct_ids_in_one_folder_are_refused_across_root_and_wrapped_units() {
    let v = steam(1771300, KCD2);
    let root_manifest = &b"<kcd_mod><info><modid>combat_alpha</modid></info></kcd_mod>"[..];
    let wrapped_manifest = &b"<kcd_mod><info><modid>combat_beta</modid></info></kcd_mod>"[..];
    let base = [baseline(Root::Install, "Mods/mod_order.txt", None)];
    for root_folder in ["Combat", "combat"] {
        let root = [
            member("mod.manifest", Some(root_manifest)),
            member("Data/root.pak", None),
        ];
        let wrapped = [
            member("Combat/mod.manifest", Some(wrapped_manifest)),
            member("Combat/Data/wrapped.pak", None),
        ];
        assert_eq!(
            kcd::plan(
                context(&v, &base),
                &[
                    enabled(root_folder, &root),
                    enabled("download-label", &wrapped)
                ],
                &[]
            ),
            Err(Refusal::Collision)
        );
    }
}

#[test]
fn generated_order_refuses_a_baseline_from_another_view() {
    let v = steam(1771300, KCD2);
    let files = [
        member(
            "Combat/mod.manifest",
            Some(b"<kcd_mod><info><modid>combat</modid></info></kcd_mod>"),
        ),
        member("Combat/Data/fix.pak", None),
    ];
    let base = [Baseline {
        scope: Scope {
            view: 42,
            ..scope()
        },
        ..baseline(Root::Install, "Mods/mod_order.txt", Some(b"external\n"))
    }];
    assert_eq!(
        kcd::plan(context(&v, &base), &[enabled("combat", &files)], &[]),
        Err(Refusal::WrongScope)
    );
}

#[test]
fn hades_import_refuses_to_generate_without_a_reviewed_baseline() {
    let v = steam(1145360, "x64/Hades.exe");
    let files = [
        member(
            "Spark/modfile.txt",
            Some(b"To \"Scripts/RoomManager.lua\"\nTop Import \"spark.lua\"\n"),
        ),
        member("Spark/spark.lua", None),
    ];
    assert_eq!(
        hades::plan(
            context(&v, &[]),
            &[(hades::Format::Importer, enabled("spark", &files))],
            None
        ),
        Err(Refusal::MissingBaseline)
    );
}

#[test]
fn ja3_keeps_modcontent_with_its_user_unit_and_matches_a_loose_replacement_to_a_stock_pack() {
    let v = steam(1084160, "JA3.exe");
    let files = [
        member("Medic/metadata.lua", None),
        member("Medic/ModContent.hpk", None),
        member("Map/Harbor.hpk", None),
    ];
    assert_paths(
        ja3::plan(
            context(&v, &[]),
            &[enabled("Medic and map", &files)],
            &[path("Packs/Maps/Harbor.hpk")],
        ),
        &[
            (Root::Roaming, "Jagged Alliance 3/Mods/Medic/metadata.lua"),
            (Root::Roaming, "Jagged Alliance 3/Mods/Medic/ModContent.hpk"),
            (Root::Install, "Packs/Maps/Harbor.hpk"),
        ],
    );
}

#[test]
fn ja3_refuses_a_basename_that_matches_two_stock_paths() {
    let v = steam(1084160, "JA3.exe");
    let files = [member("Harbor.hpk", None)];
    let stock = [
        path("Packs/Maps/Harbor.hpk"),
        path("Packs/Extra/Harbor.hpk"),
    ];
    assert_eq!(
        ja3::plan(context(&v, &[]), &[enabled("map", &files)], &stock),
        Err(Refusal::Collision)
    );
}

#[test]
fn smapi_applies_alternative_textures_spelling_only_to_the_named_content_pack() {
    let v = steam(413150, "Stardew Valley.exe");
    let files = [
        member("Bundle/AT/manifest.json", Some(br#"{"UniqueID":"A.At","ContentPackFor":{"UniqueID":"PeacefulEnd.AlternativeTextures"}}"#)),
        member("Bundle/AT/textures/Chair/Texture.PNG", None),
        member("Bundle/CP/manifest.json", Some(br#"{"UniqueID":"A.Cp","ContentPackFor":{"UniqueID":"Pathoschild.ContentPatcher"}}"#)),
        member("Bundle/CP/textures/Chair/Texture.PNG", None),
    ];
    assert_paths(
        smapi::plan(
            context(&v, &[]),
            &[enabled("bundle", &files)],
            &loader(&v, path("StardewModdingAPI.exe")),
        ),
        &[
            (Root::Install, "Mods/AT/manifest.json"),
            (Root::Install, "Mods/AT/Textures/Chair/texture.png"),
            (Root::Install, "Mods/CP/manifest.json"),
            (Root::Install, "Mods/CP/textures/Chair/Texture.PNG"),
        ],
    );
}

#[test]
fn nms_settings_keep_global_toggle_and_rank_high_priority_first() {
    const SETTINGS: &str = "Binaries/SETTINGS/GCMODSETTINGS.MXML";
    let v = steam(275850, "Binaries/NMS.exe");
    let low = [member("GAMEDATA/MODS/Low/metadata.mxml", None)];
    let high = [member("GAMEDATA/MODS/High/metadata.mxml", None)];
    let base = [baseline(Root::Install, SETTINGS, Some(b"<Data template=\"GcModSettings\"><Property name=\"DisableAllMods\" value=\"true\"/><Property name=\"Data\"/></Data>"))];
    let result = nms::plan(
        context(&v, &base),
        &[enabled("low", &low), enabled("high", &high)],
        None,
    );
    let evidence = generated(result, Root::Install, SETTINGS).map(|b| {
        b.map(|b| {
            let s = String::from_utf8_lossy(&b);
            let hi = s.find("name=\"Name\" value=\"HIGH\"");
            let lo = s.find("name=\"Name\" value=\"LOW\"");
            (
                s.contains("name=\"DisableAllMods\" value=\"true\""),
                hi.zip(lo).is_some_and(|(hi, lo)| {
                    hi < lo
                        && s[hi..lo].contains("name=\"ModPriority\" value=\"0\"")
                        && s[lo..].contains("name=\"ModPriority\" value=\"1\"")
                }),
            )
        })
    });
    assert_eq!(evidence, Ok(Some((true, true))));
}

#[test]
fn sims_3_initial_framework_ranks_overrides_above_regular_packages() {
    const CFG: &str = "Electronic Arts/The Sims 3/Mods/Resource.cfg";
    let v = steam(47890, "Game/Bin/TS3W.exe");
    let files = [member("Mods/Packages/chair.package", None)];
    let base = [baseline(Root::Documents, CFG, None)];
    let result = sims::plan(context(&v, &base), &[enabled("chair", &files)]);
    let evidence = generated(result, Root::Documents, CFG).map(|b| {
        b.map(|b| {
            let s = String::from_utf8_lossy(&b);
            let (packages, overrides) = s.split_once("Priority 1000\n").unwrap_or(("", ""));
            (
                packages.starts_with("Priority 500\n"),
                packages.contains("PackedFile Packages/*.package\n"),
                overrides.contains("PackedFile Overrides/*.package\n"),
            )
        })
    });
    assert_eq!(evidence, Ok(Some((true, true, true))));
}

#[test]
fn redmod_rejects_tool_review_for_a_different_installation() {
    let v = steam(1091500, CYBERPUNK);
    let files = [
        member(
            "mods/Glass/info.json",
            Some(br#"{"name":"Glass","version":"1"}"#),
        ),
        member("mods/Glass/archives/glass.archive", None),
    ];
    let tool = LoaderReview {
        scope: Scope {
            installation: 42,
            ..v.scope
        },
        ..loader(&v, path(REDMOD_TOOL))
    };
    assert_eq!(
        redmod::plan(
            context(&v, &[]),
            &[enabled("glass", &files)],
            false,
            Some(&tool)
        ),
        Err(Refusal::WrongScope)
    );
}

#[test]
fn dao_offer_manifest_does_not_enter_the_addins_registry() {
    const OFFERS: &str = "BioWare/Dragon Age/Settings/Offers.xml";
    let v = steam(47810, DAO_EXE);
    let files = [
        member("Manifest.xml", Some(br#"<Manifest Type="Offer"><OfferList><OfferItem UID="offer.alpha"/></OfferList></Manifest>"#)),
        member("Contents/Offers/offer.alpha/core/data/story.erf", None),
    ];
    let base = [
        baseline(Root::Documents, DAO_ADDINS, Some(b"<AddInsList/>")),
        baseline(Root::Documents, OFFERS, Some(b"<OfferList/>")),
    ];
    let plan = dao::plan(
        context(&v, &base),
        &[(dao::Format::Dazip, enabled("offer", &files))],
    );
    assert_paths(
        plan.clone(),
        &[
            (
                Root::Documents,
                "BioWare/Dragon Age/Offers/offer.alpha/Manifest.xml",
            ),
            (
                Root::Documents,
                "BioWare/Dragon Age/Offers/offer.alpha/core/data/story.erf",
            ),
        ],
    );
    assert_eq!(
        generated(plan.clone(), Root::Documents, DAO_ADDINS),
        Ok(None)
    );
    assert_eq!(generated(plan, Root::Documents, OFFERS).map(|b| b.is_some_and(|b| String::from_utf8_lossy(&b).contains("UID=\"offer.alpha\""))), Ok(true));
}

#[test]
fn dao_chargen_unions_active_fragments_instead_of_a_file_overlay() {
    const CFG: &str = "BioWare/Dragon Age/packages/core/override/chargenmorphcfg.xml";
    let v = steam(47810, DAO_EXE);
    let low = [
        member("packages/core/override/HairLo/chargenmorphcfg.xml", Some(br#"<morph_config><hairs><human_male><resource name="hair_low"/></human_male></hairs></morph_config>"#)),
        member("packages/core/override/HairLo/hair_low.mmh", None),
    ];
    let high = [
        member("packages/core/override/HairHi/chargenmorphcfg.xml", Some(br#"<morph_config><hairs><human_male><resource name="hair_high"/></human_male></hairs></morph_config>"#)),
        member("packages/core/override/HairHi/hair_high.mmh", None),
    ];
    let bytes = br#"<morph_config><hairs><human_male><resource name="hair_original"/></human_male></hairs></morph_config>"#;
    let base = [baseline(Root::Documents, CFG, Some(bytes))];
    let plan = dao::plan(
        context(&v, &base),
        &[
            (dao::Format::Loose, enabled("low", &low)),
            (dao::Format::Loose, enabled("high", &high)),
        ],
    );
    assert_eq!(
        generated(plan, Root::Documents, CFG).map(|b| b.map(|b| {
            let text = String::from_utf8_lossy(&b);
            (
                text.contains("hair_original"),
                text.contains("hair_low"),
                text.contains("hair_high"),
            )
        })),
        Ok(Some((true, true, true)))
    );
}

#[test]
fn witcher_classic_preserves_authored_priority_and_does_not_create_menu_indexes() {
    let v = steam(292030, "bin/x64/witcher3.exe");
    let files = [member("mods/modManual/content/scripts/Fix.ws", None)];
    let base = [baseline(
        Root::Documents,
        W3_SETTINGS,
        Some(b"[modManual]\nEnabled=0\nPriority=73\n"),
    )];
    let plan = witcher3::plan(
        context(&v, &base),
        &[enabled("manual", &files)],
        witcher3::Edition::Classic,
        witcher3::Order::Preserve,
        &[],
    );
    assert_eq!(
        generated(plan.clone(), Root::Documents, W3_SETTINGS),
        Ok(Some(b"[modManual]\nEnabled=1\nPriority=73\n".to_vec()))
    );
    assert_eq!(
        plan.map(|p| p.effects.iter().all(|e| e.target.root == Root::Documents)),
        Ok(true)
    );
}

#[test]
fn seven_days_can_preserve_authored_numeric_name_when_numbering_is_off() {
    let v = steam(251570, "7DaysToDie.exe");
    let files = [
        member(
            "00_Tools/ModInfo.xml",
            Some(b"<xml><Name value=\"Tools\"/></xml>"),
        ),
        member("00_Tools/Config/recipes.xml", None),
    ];
    assert_paths(
        seven_days::plan(context(&v, &[]), &[enabled("tools", &files)], false),
        &[
            (Root::Install, "Mods/00_Tools/ModInfo.xml"),
            (Root::Install, "Mods/00_Tools/Config/recipes.xml"),
        ],
    );
}

#[test]
fn hades_composes_multiple_top_imports_into_one_reversible_effect() {
    let v = steam(1145360, "x64/Hades.exe");
    let low = [
        member(
            "Low/modfile.txt",
            Some(b"To \"Scripts/RoomManager.lua\"\nTop Import \"low.lua\"\n"),
        ),
        member("Low/low.lua", None),
    ];
    let high = [
        member(
            "High/modfile.txt",
            Some(b"To \"Scripts/RoomManager.lua\"\nTop Import \"high.lua\"\n"),
        ),
        member("High/high.lua", None),
    ];
    let base = [baseline(
        Root::Install,
        "Content/Scripts/RoomManager.lua",
        Some(b"-- stock\n"),
    )];
    let plan = hades::plan(
        context(&v, &base),
        &[
            (hades::Format::Importer, enabled("low", &low)),
            (hades::Format::Importer, enabled("high", &high)),
        ],
        None,
    )
    .expect("two imports compose into one destination effect");
    assert_eq!(plan.effects.len(), 1);
    let effect = &plan.effects[0];
    assert_eq!(effect.original, Some(b"-- stock\n".to_vec()));
    let text = String::from_utf8(effect.written.clone()).expect("import text is UTF-8");
    let low = text
        .find("../Mods/Low/low.lua")
        .expect("low import is present");
    let high = text
        .find("../Mods/High/high.lua")
        .expect("high import is present");
    assert!(low < high, "imports keep low-to-high order: {text}");
    assert!(text.ends_with("-- stock\n"));
}

#[test]
fn nms_adds_exactly_one_bom_when_the_baseline_already_has_one() {
    const SETTINGS: &str = "Binaries/SETTINGS/GCMODSETTINGS.MXML";
    let v = steam(275850, "Binaries/NMS.exe");
    let original = "\u{feff}<Data template=\"GcModSettings\"><Property name=\"Data\"/></Data>";
    let base = [baseline(Root::Install, SETTINGS, Some(original.as_bytes()))];
    let files = [member("GAMEDATA/MODS/Low/metadata.mxml", None)];
    let output = generated(
        nms::plan(context(&v, &base), &[enabled("low", &files)], None),
        Root::Install,
        SETTINGS,
    )
    .expect("the settings baseline is valid")
    .expect("the settings effect is generated");
    let text = String::from_utf8(output).expect("settings output is UTF-8");
    assert!(text.starts_with('\u{feff}'));
    assert_eq!(text.matches('\u{feff}').count(), 1, "only one BOM remains");
}

#[test]
fn rimworld_names_a_root_level_about_unit_after_the_package() {
    const SETTINGS: &str = "Ludeon Studios/RimWorld by Ludeon Studios/Config/ModsConfig.xml";
    let v = steam(294100, "RimWorldWin64.exe");
    let files = [
        member(
            "About/About.xml",
            Some(b"<ModMetaData><packageId>author.root</packageId></ModMetaData>"),
        ),
        member("Defs/Thing.xml", None),
    ];
    let base = [baseline(
        Root::LocalLow,
        SETTINGS,
        Some(b"<ModsConfigData><activeMods></activeMods></ModsConfigData>"),
    )];
    let result = rimworld::plan(context(&v, &base), &[enabled("download", &files)], &[]);
    assert_paths(
        result.clone(),
        &[
            (Root::Install, "Mods/download/About/About.xml"),
            (Root::Install, "Mods/download/Defs/Thing.xml"),
        ],
    );
    assert_eq!(
        generated(result, Root::LocalLow, SETTINGS).map(|bytes| {
            bytes.is_some_and(|bytes| {
                String::from_utf8_lossy(&bytes).contains("<li>author.root</li>")
            })
        }),
        Ok(true)
    );
}

#[test]
fn hades_rejects_a_target_that_escapes_content() {
    let v = steam(1145360, "x64/Hades.exe");
    let files = [
        member(
            "Bad/modfile.txt",
            Some(b"To \"../Scripts/RoomManager.lua\"\nTop Import \"bad.lua\"\n"),
        ),
        member("Bad/bad.lua", None),
    ];
    assert_eq!(
        hades::plan(
            context(&v, &[]),
            &[(hades::Format::Importer, enabled("bad", &files))],
            None
        ),
        Err(Refusal::InvalidPackage)
    );
}

#[test]
fn missing_baseline_rows_are_refused_for_redmod_and_shimloader() {
    let cyberpunk = steam(1091500, CYBERPUNK);
    let archive = [member("archive/pc/mod/new.archive", None)];
    assert_eq!(
        redmod::plan(
            context(&cyberpunk, &[]),
            &[enabled("new", &archive)],
            true,
            None
        ),
        Err(Refusal::MissingBaseline)
    );

    let votv = variant(
        None,
        "WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe",
    );
    let files = [member("mod/Example/Scripts/main.lua", None)];
    assert_eq!(
        shimloader::plan(
            context(&votv, &[]),
            &[shimloader::Entry {
                package: enabled("Me-Example", &files),
                version: [1, 0, 0],
            }],
            &path("profile"),
        ),
        Err(Refusal::MissingBaseline)
    );
}

#[test]
fn multi_unit_order_follows_member_order_deterministically() {
    let v = steam(1361210, "binaries/Darktide.exe");
    let files = [
        member("zeta/zeta.mod", None),
        member("alpha/alpha.mod", None),
    ];
    let units = [enabled("many", &files)];
    let base = [baseline(Root::Install, "mods/mod_load_order.txt", None)];
    for _ in 0..2 {
        let written = generated(
            darktide::plan(context(&v, &base), &units, &[]),
            Root::Install,
            "mods/mod_load_order.txt",
        );
        assert_eq!(written, Ok(Some(b"zeta\nalpha\n".to_vec())));
    }

    let cyberpunk = steam(1091500, CYBERPUNK);
    let red = [
        member(
            "mods/Zeta/info.json",
            Some(br#"{"name":"Zeta","version":"1"}"#),
        ),
        member(
            "mods/Alpha/info.json",
            Some(br#"{"name":"Alpha","version":"1"}"#),
        ),
    ];
    let units = [enabled("red", &red)];
    for _ in 0..2 {
        let plan = redmod::plan(
            context(&cyberpunk, &[]),
            &units,
            false,
            Some(&loader(&cyberpunk, path(REDMOD_TOOL))),
        )
        .expect("two REDmod units plan deterministically");
        assert_eq!(
            plan.intent.map(|intent| intent.deploy_ids),
            Some(vec!["Alpha".to_owned(), "Zeta".to_owned()])
        );
    }
}

#[test]
fn sims_3_bare_package_enables_the_framework_bootstrap() {
    const CFG: &str = "Electronic Arts/The Sims 3/Mods/Resource.cfg";
    let v = steam(47890, "Game/Bin/TS3W.exe");
    let files = [member("Chair.package", None)];
    let base = [baseline(Root::Documents, CFG, None)];
    let result = sims::plan(context(&v, &base), &[enabled("chair", &files)]);
    assert_paths(
        result.clone(),
        &[(
            Root::Documents,
            "Electronic Arts/The Sims 3/Mods/Packages/Chair.package",
        )],
    );
    assert_eq!(
        generated(result, Root::Documents, CFG).map(|bytes| {
            bytes.is_some_and(|bytes| {
                String::from_utf8_lossy(&bytes).contains("PackedFile Packages/*.package")
            })
        }),
        Ok(true)
    );
}

#[test]
fn dao_registry_merge_is_idempotent_and_requires_a_container() {
    let v = steam(47810, DAO_EXE);
    let original = br#"<AddInsList><AddInItem UID="mod.alpha"/></AddInsList>"#;
    let zip = [
        member(
            "Manifest.xml",
            Some(br#"<Manifest Type="AddIn"><AddInsList><AddInItem UID="mod.alpha"/></AddInsList></Manifest>"#),
        ),
        member("Contents/AddIns/mod.alpha/core/data/story.erf", None),
    ];
    let base = [baseline(Root::Documents, DAO_ADDINS, Some(original))];
    let written = generated(
        dao::plan(
            context(&v, &base),
            &[(dao::Format::Dazip, enabled("again", &zip))],
        ),
        Root::Documents,
        DAO_ADDINS,
    )
    .expect("the registry baseline is valid")
    .expect("a registry effect is still recorded");
    let text = String::from_utf8(written).expect("registry output is UTF-8");
    assert_eq!(text.matches("UID=\"mod.alpha\"").count(), 1);

    let no_container = [baseline(
        Root::Documents,
        DAO_ADDINS,
        Some(br#"<Registry><AddInItem UID="stock"/></Registry>"#),
    )];
    assert_eq!(
        dao::plan(
            context(&v, &no_container),
            &[(dao::Format::Dazip, enabled("again", &zip))],
        ),
        Err(Refusal::InvalidPackage)
    );
}

#[test]
fn dao_chargen_refuses_without_a_marker_and_falls_back_to_the_second() {
    const CFG: &str = "BioWare/Dragon Age/packages/core/override/chargenmorphcfg.xml";
    let v = steam(47810, DAO_EXE);
    let files = [
        member(
            "packages/core/override/Hair/chargenmorphcfg.xml",
            Some(br#"<human_male><resource name="hair"/></human_male>"#),
        ),
        member("packages/core/override/Hair/hair.mmh", None),
    ];
    let units = [(dao::Format::Loose, enabled("hair", &files))];

    let no_marker = [baseline(
        Root::Documents,
        CFG,
        Some(b"<morph_config><hairs/>"),
    )];
    assert_eq!(
        dao::plan(context(&v, &no_marker), &units),
        Err(Refusal::InvalidPackage)
    );

    let fallback = [baseline(
        Root::Documents,
        CFG,
        Some(b"<morph_config><hairs/></morph_config>"),
    )];
    let written = generated(
        dao::plan(context(&v, &fallback), &units),
        Root::Documents,
        CFG,
    )
    .expect("the fallback baseline is valid")
    .expect("the chargen effect is generated");
    let text = String::from_utf8(written).expect("chargen output is UTF-8");
    assert!(text.contains("name=\"hair\""));
    assert!(text.ends_with("</morph_config>"));
}

#[test]
fn lml_allows_only_the_lane_and_reviewed_companions() {
    let v = steam(1174180, "RDR2.exe");
    let outside = [member("plugin.dll", None)];
    assert_eq!(
        lml::plan(context(&v, &[]), &[enabled("outside", &outside)], false),
        Err(Refusal::InvalidPackage)
    );

    let companion = [member("dinput8.dll", None)];
    assert_paths(
        lml::plan(context(&v, &[]), &[enabled("loader", &companion)], false),
        &[(Root::Install, "dinput8.dll")],
    );
}

#[test]
fn lml_replaces_managed_entries_instead_of_duplicating_them() {
    let v = steam(1174180, "RDR2.exe");
    let files = [
        member(
            "lml/Alpha/install.xml",
            Some(b"<EasyInstall><Name>Alpha</Name></EasyInstall>"),
        ),
        member("lml/Alpha/data/model.ytd", None),
    ];
    let original = b"<ModsManager><Mods><Mod folder=\"Alpha\"/></Mods><LoadOrder><Mod>Alpha</Mod></LoadOrder></ModsManager>";
    let base = [baseline(Root::Install, "lml/mods.xml", Some(original))];
    let written = generated(
        lml::plan(context(&v, &base), &[enabled("title", &files)], true),
        Root::Install,
        "lml/mods.xml",
    )
    .expect("the manifest baseline is valid")
    .expect("the manifest effect is generated");
    let text = String::from_utf8(written).expect("manifest output is UTF-8");
    assert_eq!(text.matches("folder=\"Alpha\"").count(), 1);
    assert_eq!(text.matches("<Mod>Alpha</Mod>").count(), 1);
}

#[test]
fn nms_refuses_members_outside_the_mods_lane() {
    let v = steam(275850, "Binaries/NMS.exe");
    let files = [member("Binaries/evil.txt", None)];
    assert_eq!(
        nms::plan(context(&v, &[]), &[enabled("outside", &files)], None),
        Err(Refusal::InvalidPackage)
    );
}

#[test]
fn smapi_refuses_two_packages_that_share_a_unit_folder() {
    let v = steam(413150, "Stardew Valley.exe");
    let first = [member(
        "Shared/manifest.json",
        Some(br#"{"UniqueID":"A.One"}"#),
    )];
    let second = [member(
        "Shared/manifest.json",
        Some(br#"{"UniqueID":"A.Two"}"#),
    )];
    assert_eq!(
        smapi::plan(
            context(&v, &[]),
            &[enabled("one", &first), enabled("two", &second)],
            &loader(&v, path("StardewModdingAPI.exe")),
        ),
        Err(Refusal::Collision)
    );
}

#[test]
fn kcd_validates_the_name_fallback_id() {
    let v = steam(1771300, KCD2);
    let base = [baseline(Root::Install, "Mods/mod_order.txt", None)];
    for metadata in [
        &b"<kcd_mod><info><name>Combat A</name></info></kcd_mod>"[..],
        &b"<kcd_mod><info><name>CombatA</name></info></kcd_mod>"[..],
    ] {
        let files = [member("Mod/mod.manifest", Some(metadata))];
        assert_eq!(
            kcd::plan(context(&v, &base), &[enabled("mod", &files)], &[]),
            Err(Refusal::InvalidPackage)
        );
    }
    let files = [member(
        "Mod/mod.manifest",
        Some(b"<kcd_mod><info><name>combat_a</name></info></kcd_mod>"),
    )];
    assert_eq!(
        generated(
            kcd::plan(context(&v, &base), &[enabled("mod", &files)], &[]),
            Root::Install,
            "Mods/mod_order.txt"
        ),
        Ok(Some(b"combat_a\n".to_vec()))
    );
}

#[test]
fn witcher_external_menu_xmls_are_not_re_added_as_new_entries() {
    const DIR: &str = "bin/config/r4game/user_config_matrix/pc";
    const DX11: &str = "bin/config/r4game/user_config_matrix/pc/dx11filelist.txt";
    const DX12: &str = "bin/config/r4game/user_config_matrix/pc/dx12filelist.txt";
    let v = steam(499450, "bin/x64/witcher3.exe");
    let files = [
        member(&format!("{DIR}/stock.xml"), None),
        member(&format!("{DIR}/modMenu.xml"), None),
    ];
    let base = [
        baseline(Root::Install, DX11, Some(b"graphicsdx11.xml;\n")),
        baseline(Root::Install, DX12, Some(b"graphics.xml;\n")),
    ];
    let result = witcher3::plan(
        context(&v, &base),
        &[enabled("menu", &files)],
        witcher3::Edition::NextGen,
        witcher3::Order::Preserve,
        &["stock.xml", "graphicsdx11.xml", "graphics.xml"],
    );
    for list in [DX11, DX12] {
        let written = generated(result.clone(), Root::Install, list)
            .expect("the filelist baseline is valid")
            .expect("the filelist effect is generated");
        let text = String::from_utf8(written).expect("filelist output is UTF-8");
        assert!(text.contains("modMenu.xml;"));
        assert!(!text.contains("stock.xml;"));
    }
}

#[test]
fn text_baselines_with_invalid_utf8_are_refused() {
    const SETTINGS: &str = "Binaries/SETTINGS/GCMODSETTINGS.MXML";
    let v = steam(275850, "Binaries/NMS.exe");
    let base = [baseline(Root::Install, SETTINGS, Some(b"\xff\xfe<Data/>"))];
    let files = [member("GAMEDATA/MODS/Low/metadata.mxml", None)];
    assert_eq!(
        nms::plan(context(&v, &base), &[enabled("low", &files)], None),
        Err(Refusal::InvalidPackage)
    );
}

#[test]
fn degenerate_lane_member_names_refuse_instead_of_panicking() {
    let cyberpunk = steam(1091500, CYBERPUNK);
    let files = [member("mods", None)];
    assert_eq!(
        redmod::plan(
            context(&cyberpunk, &[]),
            &[enabled("bad", &files)],
            false,
            None
        ),
        Err(Refusal::InvalidPackage)
    );

    let witcher = steam(292030, "bin/x64/witcher3.exe");
    let files = [member("wrapper", None)];
    assert_eq!(
        witcher3::plan(
            context(&witcher, &[]),
            &[enabled("bad", &files)],
            witcher3::Edition::Classic,
            witcher3::Order::Preserve,
            &[],
        ),
        Err(Refusal::InvalidPackage)
    );

    let rebirth = steam(2909400, "End/Binaries/Win64/ff7rebirth_.exe");
    let files = [member("wrapper", None)];
    assert_eq!(
        ue_consumers::plan(
            context(&rebirth, &[]),
            &[(ue_consumers::Consumer::Reunion, enabled("bad", &files))],
            &[loader(&rebirth, ue_consumers::Consumer::Reunion)],
        ),
        Err(Refusal::InvalidPackage)
    );
}
