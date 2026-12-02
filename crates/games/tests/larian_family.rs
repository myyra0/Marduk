use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;
use marduk_games::features::larian::*;
use marduk_games::features::layout::LayoutError;
use marduk_games::title::{ArchiveCapability, DeployCapability, LaunchCapability};
use marduk_games::titles::title;

const A: &str = "20202020-0000-4000-8000-00000000000a";
const B: &str = "20202020-0000-4000-8000-00000000000b";
const C: &str = "20202020-0000-4000-8000-00000000000c";
const BUILTIN: &str = "20202020-0000-4000-8000-00000000000d";
const P6: Variant<'static> = Variant {
    store: Store::Steam,
    runtime: Runtime::Windows,
    patch: Patch::Six,
    build: "fixture-p6",
    executable: "bin/bg3_dx11.exe",
};
const P7: Variant<'static> = Variant {
    patch: Patch::Seven,
    build: "fixture-p7",
    ..P6
};
const P8: Variant<'static> = Variant {
    patch: Patch::Eight,
    build: "fixture-p8",
    ..P6
};
const GOG: Variant<'static> = Variant {
    store: Store::Gog,
    executable: "bin/bg3.exe",
    ..P8
};
const PROTON: Variant<'static> = Variant {
    runtime: Runtime::Proton,
    ..P8
};
const DECK: Variant<'static> = Variant {
    runtime: Runtime::DeckNative,
    executable: "bin/bg3",
    ..P8
};
const POLICY: TitlePolicy = TitlePolicy {
    variants: &[P6, P7, P8, GOG, PROTON, DECK],
    user_dir: "Larian Studios/Baldur's Gate 3",
    mods_dir: "Mods",
    data_dir: "Data",
    profile_dir: "PlayerProfiles/Public",
    save_dir: "Savegames/Story",
    loose_dirs: &["Generated", "Public", "Video", "Mods", "Cursors"],
    pak_versions: &[15, 16, 18],
};

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("valid fixture path")
}

/// An absolute root for the host running the test, since the same tests run on Windows.
fn native_root(unix: &str, windows: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { windows } else { unix })
}

fn module(uuid: &str, folder: &str) -> Module {
    Module {
        uuid: uuid.into(),
        folder: folder.into(),
        name: format!("{folder} & friends"),
        md5: String::new(),
        version64: 36_028_797_018_963_968,
        publish_handle: Some(42),
    }
}

fn content(uuid: &str, name: &str, dependencies: &[&str]) -> PakContent {
    PakContent::Module(PakModule {
        description: module(uuid, name),
        dependencies: dependencies.iter().map(|id| (*id).into()).collect(),
        adventure: false,
        extender_minimum: None,
    })
}

fn pak(version: u32, content: PakContent) -> PakEvidence {
    PakEvidence::Lspk { version, content }
}

fn member(path: &str, pak: Option<PakEvidence>) -> Member {
    Member {
        path: rel(path),
        pak,
    }
}

fn placed(path: &str, content: PakContent, origin: PakOrigin) -> PlacedPak {
    PlacedPak {
        path: rel(path),
        evidence: pak(18, content),
        origin,
    }
}

fn scope(variant: Variant<'static>, root: &str) -> ProfileScope<'static> {
    ProfileScope {
        variant,
        game_root: PathBuf::from("/selected/game"),
        user_root: PathBuf::from(root),
    }
}

fn baseline(variant: Variant<'static>) -> OrderBaseline<'static> {
    let (version, campaign, uuid) = match variant.patch {
        Patch::Six => (
            [4, 0, 10, 100],
            "GustavDev",
            "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8",
        ),
        Patch::Seven => (
            [4, 7, 1, 200],
            "GustavDev",
            "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8",
        ),
        Patch::Eight => (
            [4, 8, 0, 10],
            "GustavX",
            "cb555efe-2d9e-131f-8195-a89329d218ea",
        ),
    };
    OrderBaseline {
        scope: scope(variant, "/selected/user"),
        version,
        campaign: module(uuid, campaign),
        builtins: vec![BUILTIN.into()],
        external_order: vec![],
    }
}

fn order(baseline: &OrderBaseline<'_>, active: &[PlacedPak]) -> Result<ModSettings, Refusal> {
    plan_modsettings(&POLICY, &baseline.scope, baseline, active, None, None)
}

#[test]
fn patch_and_runtime_gate_matches_reviewed_store_binary_and_build() {
    for variant in [P6, P7, P8, GOG, PROTON, DECK] {
        assert_eq!(gate_variant(&POLICY, &variant, Some(&variant)), Ok(()));
    }
}

#[test]
fn variant_gate_refuses_stale_and_unknown_without_defaulting_to_patch_eight() {
    for observed in [
        None,
        Some(P7),
        Some(GOG),
        Some(PROTON),
        Some(Variant {
            build: "future",
            ..P8
        }),
        Some(Variant {
            executable: "launcher.exe",
            ..P8
        }),
    ] {
        assert_eq!(
            gate_variant(&POLICY, &P8, observed.as_ref()),
            Err(Refusal::VariantMismatch)
        );
    }
}

#[test]
fn native_deck_is_not_an_older_patch_or_gog_fallback() {
    for variant in [
        Variant {
            patch: Patch::Seven,
            ..DECK
        },
        Variant {
            store: Store::Gog,
            ..DECK
        },
        Variant {
            store: Store::Gog,
            ..PROTON
        },
    ] {
        assert_eq!(
            gate_variant(&POLICY, &variant, Some(&variant)),
            Err(Refusal::UnsupportedVariant)
        );
    }
}

#[test]
fn windows_gog_and_steam_use_windows_user_data_not_a_store_cloud_root() {
    let anchor = native_root("/users/test/AppData/Local", r"C:\Users\test\AppData\Local");
    let root = anchor.join("Larian Studios").join("Baldur's Gate 3");
    let profile = root.join("PlayerProfiles").join("Public");
    let expected = UserRoots {
        mods: root.join("Mods"),
        modsettings: profile.join("modsettings.lsx"),
        saves: profile.join("Savegames").join("Story"),
        profile,
        root,
    };
    for variant in [GOG, P8] {
        let roots = resolve_user_roots(&POLICY, &variant, UserAnchor::WindowsLocalAppData(&anchor));
        assert_eq!(roots, Ok(expected.clone()));
    }
}

#[test]
fn proton_and_native_never_fall_back_to_each_others_saves() {
    let prefix = native_root(
        "/other/library/compatdata/1086940/pfx",
        r"C:\other\library\compatdata\1086940\pfx",
    );
    let deck_data = native_root("/home/deck/.local/share", r"C:\home\deck\.local\share");
    let user_root = |base: &Path| base.join("Larian Studios").join("Baldur's Gate 3");
    let expected_saves = |base: &Path| {
        user_root(base)
            .join("PlayerProfiles")
            .join("Public")
            .join("Savegames")
            .join("Story")
    };
    let proton_base = prefix
        .join("drive_c")
        .join("users")
        .join("steamuser")
        .join("AppData")
        .join("Local");
    assert_eq!(
        resolve_user_roots(&POLICY, &PROTON, UserAnchor::SteamProtonPrefix(&prefix))
            .map(|r| r.saves),
        Ok(expected_saves(&proton_base))
    );
    assert_eq!(
        resolve_user_roots(&POLICY, &DECK, UserAnchor::DeckData(&deck_data)).map(|r| r.saves),
        Ok(expected_saves(&deck_data))
    );
    assert_eq!(
        resolve_user_roots(&POLICY, &DECK, UserAnchor::SteamProtonPrefix(&prefix)),
        Err(Refusal::WrongUserAnchor)
    );
    assert_eq!(
        resolve_user_roots(&POLICY, &PROTON, UserAnchor::DeckData(&deck_data)),
        Err(Refusal::WrongUserAnchor)
    );
}

#[test]
fn steam_proton_prefix_is_refused_for_a_non_steam_store() {
    let gog_proton = Variant {
        store: Store::Gog,
        ..PROTON
    };
    let prefix = native_root(
        "/other/library/compatdata/1456460669/pfx",
        r"C:\other\library\compatdata\1456460669\pfx",
    );
    assert_eq!(
        resolve_user_roots(&POLICY, &gog_proton, UserAnchor::SteamProtonPrefix(&prefix)),
        Err(Refusal::WrongUserAnchor)
    );
}

#[test]
fn unbound_user_anchor_does_not_yield_relative_write_candidates() {
    assert_eq!(
        resolve_user_roots(
            &POLICY,
            &P8,
            UserAnchor::WindowsLocalAppData(Path::new("relative"))
        ),
        Err(Refusal::WrongUserAnchor)
    );
}

#[test]
fn classification_separates_package_loose_override_config_and_loader() {
    for (path, expected) in [
        ("Wrap/Mods/Example.PAK", MemberRole::Pak),
        ("Wrap/Data/Public/Module/asset.lsf", MemberRole::LooseData),
        (
            "Wrap/Mods/Module/ScriptExtender/Config.json",
            MemberRole::LooseData,
        ),
        (
            "Wrap/PlayerProfiles/Public/modsettings.lsx",
            MemberRole::ModSettings,
        ),
        ("Wrap/bin/dwrite.dll", MemberRole::ExtenderBootstrap),
        (
            "Wrap/bin/ScriptExtenderSettings.json",
            MemberRole::ExtenderConfig,
        ),
        ("Wrap/lib/libbg3le.so", MemberRole::ExtenderBootstrap),
        ("Wrap/bin/NativeMods/example.dll", MemberRole::Unsupported),
        ("Wrap/Mods/Module/meta.lsx", MemberRole::Unsupported),
        ("Wrap/bin/bg3.exe", MemberRole::Unsupported),
        ("Wrap/tools/setup.exe", MemberRole::Unsupported),
        ("Wrap/README.txt", MemberRole::Documentation),
    ] {
        assert_eq!(
            classify_member(&POLICY, Some(&rel("Wrap")), &rel(path)),
            Ok(expected),
            "{path}"
        );
    }
}

#[test]
fn selected_archive_root_uses_components_not_string_prefixes() {
    assert_eq!(
        classify_member(&POLICY, Some(&rel("Wrap")), &rel("Wrapper/Mod.pak")),
        Err(Refusal::OutsideSelection)
    );
}

#[test]
fn lspk_user_paks_are_flattened_and_overrides_stay_distinct() {
    let plan = plan_install(
        &POLICY,
        &P8,
        Some(&rel("Wrap")),
        &[
            member(
                "Wrap/Mods/deep/One.PAK",
                Some(pak(18, content(A, "One", &[]))),
            ),
            member("Wrap/Recolor.pak", Some(pak(15, PakContent::Override))),
            member("Wrap/Another.pak", Some(pak(16, PakContent::Override))),
            member("Wrap/README.txt", None),
        ],
    );
    assert_eq!(
        plan.map(|plan| plan.files),
        Ok(vec![
            PlannedFile {
                source: rel("Wrap/Mods/deep/One.PAK"),
                root: PlanRoot::UserData,
                destination: rel("Mods/One.PAK"),
                role: InstallRole::ListedPak
            },
            PlannedFile {
                source: rel("Wrap/Recolor.pak"),
                root: PlanRoot::UserData,
                destination: rel("Mods/Recolor.pak"),
                role: InstallRole::OverridePak
            },
            PlannedFile {
                source: rel("Wrap/Another.pak"),
                root: PlanRoot::UserData,
                destination: rel("Mods/Another.pak"),
                role: InstallRole::OverridePak
            },
        ])
    );
}

#[test]
fn pak_suffix_does_not_admit_wrong_header_or_an_unreadable_index() {
    for evidence in [
        None,
        Some(PakEvidence::NotLspk),
        Some(PakEvidence::Unreadable),
    ] {
        assert_eq!(
            plan_install(&POLICY, &P8, None, &[member("fake.pak", evidence)]),
            Err(Refusal::UnverifiedPak)
        );
    }
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[member("future.pak", Some(pak(19, PakContent::Override)))]
        ),
        Err(Refusal::UnsupportedPakVersion)
    );
}

#[test]
fn flattened_pak_names_cannot_silently_replace_other_members() {
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[
                member("a/One.pak", Some(pak(18, PakContent::Override))),
                member("b/ONE.PAK", Some(pak(18, PakContent::Override))),
            ]
        ),
        Err(Refusal::AmbiguousDestination)
    );
}

#[test]
fn install_plan_refuses_malformed_or_duplicate_listed_module_ids() {
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[member(
                "a.pak",
                Some(pak(18, content("not-a-uuid", "A", &[])))
            )]
        ),
        Err(Refusal::InvalidUuid)
    );
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[
                member("a.pak", Some(pak(18, content(A, "A", &[])))),
                member(
                    "b.pak",
                    Some(pak(18, content(&A.to_ascii_uppercase(), "B", &[])))
                ),
            ]
        ),
        Err(Refusal::DuplicateUuid)
    );
}

#[test]
fn loose_data_layout_preserves_relative_tree_and_one_data_prefix() {
    let plan = plan_install(
        &POLICY,
        &P8,
        Some(&rel("Bundle")),
        &[
            member("Bundle/Data/Generated/A/tex.dds", None),
            member("Bundle/Public/Test/asset.lsf", None),
        ],
    );
    assert_eq!(
        plan.map(|plan| plan.files),
        Ok(vec![
            PlannedFile {
                source: rel("Bundle/Data/Generated/A/tex.dds"),
                root: PlanRoot::GameInstall,
                destination: rel("Data/Generated/A/tex.dds"),
                role: InstallRole::LooseData
            },
            PlannedFile {
                source: rel("Bundle/Public/Test/asset.lsf"),
                root: PlanRoot::GameInstall,
                destination: rel("Data/Public/Test/asset.lsf"),
                role: InstallRole::LooseData
            },
        ])
    );
}

#[test]
fn unsupported_layout_never_returns_a_partial_install_plan() {
    for unsupported in [
        "bin/bg3.exe",
        "Data/Mods/Loose/meta.lsx",
        "Data/unknown.bin",
        "mods.ini",
    ] {
        assert_eq!(
            plan_install(
                &POLICY,
                &P8,
                None,
                &[
                    member("One.pak", Some(pak(18, content(A, "One", &[])))),
                    member(unsupported, None),
                ]
            ),
            Err(Refusal::UnsupportedLayout),
            "{unsupported}"
        );
    }
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[member(
                "Data/Shared.pak",
                Some(pak(18, PakContent::Override))
            )]
        ),
        Err(Refusal::UnsupportedLayout)
    );
}

#[test]
fn loader_and_raw_profile_settings_are_not_ordinary_package_writes() {
    for (path, want) in [
        (
            "PlayerProfiles/Public/modsettings.lsx",
            Refusal::SharedModSettings,
        ),
        ("bin/DWrite.dll", Refusal::LoaderBoundary),
        ("ScriptExtenderSettings.json", Refusal::LoaderBoundary),
        ("lib/libbg3le.so", Refusal::LoaderBoundary),
    ] {
        assert_eq!(
            plan_install(
                &POLICY,
                &P8,
                None,
                &[
                    member("One.pak", Some(pak(18, content(A, "One", &[])))),
                    member(path, None),
                ]
            ),
            Err(want),
            "{path}"
        );
    }
}

#[test]
fn mixed_user_pak_and_game_data_effects_refuse_in_one_package() {
    assert_eq!(
        plan_install(
            &POLICY,
            &P8,
            None,
            &[
                member("One.pak", Some(pak(18, content(A, "One", &[])))),
                member("Data/Public/Test/asset.lsf", None),
            ]
        ),
        Err(Refusal::MixedRoots)
    );
}

#[test]
fn patch_six_exports_parallel_uuid_order_and_no_publish_handle() {
    let base = baseline(P6);
    let one = placed("Mods/one.pak", content(A, "One", &[]), PakOrigin::Managed);
    let mut expected_mod = module(A, "One");
    expected_mod.publish_handle = None;
    let mut expected_campaign = module("28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8", "GustavDev");
    expected_campaign.publish_handle = None;
    assert_eq!(
        order(&base, &[one]),
        Ok(ModSettings {
            target: "/selected/user/PlayerProfiles/Public/modsettings.lsx".into(),
            version: [4, 0, 10, 100],
            uuid_type: UuidType::FixedString,
            mod_order: Some(vec![
                "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8".into(),
                A.into()
            ]),
            modules: vec![expected_campaign, expected_mod],
        })
    );
}

#[test]
fn patch_seven_and_eight_preserve_reviewed_campaign_stamp_and_mods_order_only() {
    for (variant, version, campaign, uuid) in [
        (
            P7,
            [4, 7, 1, 200],
            "GustavDev",
            "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8",
        ),
        (
            P8,
            [4, 8, 0, 10],
            "GustavX",
            "cb555efe-2d9e-131f-8195-a89329d218ea",
        ),
    ] {
        let mut base = baseline(variant);
        base.campaign.md5 = "e0a78f07cdb34df9bc121231f2e2db08".into();
        let mut campaign = module(uuid, campaign);
        campaign.md5 = "e0a78f07cdb34df9bc121231f2e2db08".into();
        let active = [
            placed(
                "Mods/z.pak",
                content(B, "SecondAlphabetically", &[]),
                PakOrigin::Managed,
            ),
            placed(
                "Mods/a.pak",
                content(A, "FirstAlphabetically", &[]),
                PakOrigin::Managed,
            ),
        ];
        assert_eq!(
            order(&base, &active),
            Ok(ModSettings {
                target: "/selected/user/PlayerProfiles/Public/modsettings.lsx".into(),
                version,
                uuid_type: UuidType::Guid,
                mod_order: None,
                modules: vec![
                    campaign,
                    module(B, "SecondAlphabetically"),
                    module(A, "FirstAlphabetically")
                ],
            })
        );
    }
}

#[test]
fn order_keeps_observed_external_entries_resolves_dependencies_and_omits_overrides() {
    let mut base = baseline(P8);
    base.external_order = vec![C.into()];
    let active = [
        placed(
            "Mods/a.pak",
            content(A, "Dependent", &[&B.to_ascii_uppercase(), BUILTIN]),
            PakOrigin::Managed,
        ),
        placed(
            "Mods/override.pak",
            PakContent::Override,
            PakOrigin::Managed,
        ),
        placed(
            "Mods/b.pak",
            content(B, "Prerequisite", &[]),
            PakOrigin::Managed,
        ),
        placed(
            "Mods/c.pak",
            content(C, "External", &[]),
            PakOrigin::External,
        ),
    ];
    assert_eq!(
        order(&base, &active).map(|plan| plan
            .modules
            .into_iter()
            .map(|m| m.uuid)
            .collect::<Vec<_>>()),
        Ok(vec![
            "cb555efe-2d9e-131f-8195-a89329d218ea".into(),
            C.into(),
            B.into(),
            A.into(),
        ])
    );
}

#[test]
fn curated_pak_order_interleaves_and_unlisted_local_additions_follow() {
    let base = baseline(P8);
    let active = [
        placed("Mods/a.pak", content(A, "PartA", &[]), PakOrigin::Managed),
        placed("Mods/b.pak", content(B, "PartB", &[]), PakOrigin::Managed),
        placed(
            "Mods/c.pak",
            content(C, "FromAnotherArchive", &[]),
            PakOrigin::Managed,
        ),
    ];
    assert_eq!(
        plan_modsettings(
            &POLICY,
            &base.scope,
            &base,
            &active,
            Some(&[rel("Mods/c.pak"), rel("Mods/a.pak")]),
            None
        )
        .map(|plan| plan
            .modules
            .into_iter()
            .skip(1)
            .map(|m| m.uuid)
            .collect::<Vec<_>>()),
        Ok(vec![C.into(), A.into(), B.into()])
    );
}

#[test]
fn order_refuses_invalid_uuid_duplicate_identity_and_builtin_masquerade() {
    let base = baseline(P8);
    assert_eq!(
        order(
            &base,
            &[placed(
                "Mods/a.pak",
                content("bad-uuid", "A", &[]),
                PakOrigin::Managed
            )]
        ),
        Err(Refusal::InvalidUuid)
    );
    for duplicate in [
        A.to_ascii_uppercase(),
        BUILTIN.into(),
        base.campaign.uuid.clone(),
    ] {
        assert_eq!(
            order(
                &base,
                &[
                    placed("Mods/a.pak", content(A, "A", &[]), PakOrigin::Managed),
                    placed(
                        "Mods/b.pak",
                        content(&duplicate, "B", &[]),
                        PakOrigin::Managed
                    ),
                ]
            ),
            Err(Refusal::DuplicateUuid)
        );
    }
}

#[test]
fn missing_or_cyclic_dependencies_never_publish_partial_order() {
    let base = baseline(P8);
    let a = placed("Mods/a.pak", content(A, "A", &[B]), PakOrigin::Managed);
    let b = placed("Mods/b.pak", content(B, "B", &[A]), PakOrigin::Managed);
    assert_eq!(
        order(&base, std::slice::from_ref(&a)),
        Err(Refusal::MissingDependency)
    );
    assert_eq!(order(&base, &[a, b]), Err(Refusal::DependencyCycle));
}

#[test]
fn external_order_needs_the_observed_pak_in_the_flat_user_mods_root() {
    let mut base = baseline(P8);
    base.external_order = vec![C.into()];
    assert_eq!(order(&base, &[]), Err(Refusal::MissingExternalPak));
    for path in ["Mods/sub/c.pak", "Data/c.pak"] {
        let c = placed(path, content(C, "C", &[]), PakOrigin::External);
        assert_eq!(order(&base, &[c]), Err(Refusal::UnsupportedLayout));
    }
}

#[test]
fn stale_baseline_scope_never_retargets_another_install_or_user_root() {
    let base = baseline(P8);
    for scope in [
        scope(P8, "/different/user"),
        scope(GOG, "/selected/user"),
        scope(P7, "/selected/user"),
        ProfileScope {
            game_root: "/different/game".into(),
            ..base.scope.clone()
        },
    ] {
        assert_eq!(
            plan_modsettings(&POLICY, &scope, &base, &[], None, None),
            Err(Refusal::StaleScope)
        );
    }
}

#[test]
fn malformed_campaign_and_unreviewed_curated_path_do_not_fall_back() {
    let base = baseline(P8);
    let managed = placed("Mods/a.pak", content(A, "A", &[]), PakOrigin::Managed);
    assert_eq!(
        plan_modsettings(
            &POLICY,
            &base.scope,
            &base,
            std::slice::from_ref(&managed),
            Some(&[rel("Mods/missing.pak")]),
            None
        ),
        Err(Refusal::InvalidCuratedOrder)
    );
    let invalid = OrderBaseline {
        campaign: module("", "Unreviewed"),
        ..base
    };
    assert_eq!(order(&invalid, &[managed]), Err(Refusal::InvalidUuid));
}

#[test]
fn order_cannot_reintroduce_a_shadowed_flat_pak() {
    let base = baseline(P8);
    assert_eq!(
        order(
            &base,
            &[
                placed("Mods/replace.pak", content(A, "A", &[]), PakOrigin::Managed),
                placed(
                    "Mods/REPLACE.PAK",
                    content(B, "B", &[]),
                    PakOrigin::External
                ),
            ]
        ),
        Err(Refusal::AmbiguousDestination)
    );
}

#[test]
fn one_adventure_replaces_campaign_and_two_refuse() {
    let base = baseline(P8);
    let adventure = |path: &str, id: &str, name: &str| {
        let PakContent::Module(mut metadata) = content(id, name, &[]) else {
            unreachable!()
        };
        metadata.adventure = true;
        placed(path, PakContent::Module(metadata), PakOrigin::Managed)
    };
    let a = adventure("Mods/a.pak", A, "AdventureA");
    let b = adventure("Mods/b.pak", B, "AdventureB");
    assert_eq!(
        order(&base, std::slice::from_ref(&a)).map(|plan| plan.modules),
        Ok(vec![module(A, "AdventureA")])
    );
    assert_eq!(order(&base, &[a, b]), Err(Refusal::MultipleAdventures));
}

fn adventure_pak(path: &str, id: &str, name: &str, origin: PakOrigin) -> PlacedPak {
    let PakContent::Module(mut metadata) = content(id, name, &[]) else {
        unreachable!()
    };
    metadata.adventure = true;
    placed(path, PakContent::Module(metadata), origin)
}

#[test]
fn inactive_external_adventure_neither_replaces_the_campaign_nor_doubles_it() {
    let base = baseline(P8);
    let normal = placed("Mods/a.pak", content(A, "Normal", &[]), PakOrigin::Managed);
    let retained = adventure_pak("Mods/b.pak", B, "Retained", PakOrigin::External);
    assert_eq!(
        order(&base, &[normal, retained.clone()]).map(|plan| plan
            .modules
            .into_iter()
            .map(|m| m.uuid)
            .collect::<Vec<_>>()),
        Ok(vec![base.campaign.uuid.clone(), A.into()])
    );
    let active = adventure_pak("Mods/a.pak", A, "Active", PakOrigin::Managed);
    assert_eq!(
        order(&base, &[active, retained]).map(|plan| plan
            .modules
            .into_iter()
            .map(|m| m.uuid)
            .collect::<Vec<_>>()),
        Ok(vec![A.into()])
    );
}

fn windows_extender(variant: Variant<'_>, override_active: bool) -> ExtenderEvidence<'_> {
    ExtenderEvidence {
        variant,
        api: 29,
        loader: ExtenderLoader::Bg3se {
            bootstrap: rel("bin/DWrite.dll"),
            effective_dwrite_override: override_active,
        },
    }
}

fn deck_extender() -> ExtenderEvidence<'static> {
    let root = native_root("/host/data/bg3le", r"C:\host\data\bg3le");
    ExtenderEvidence {
        variant: DECK,
        api: 33,
        loader: ExtenderLoader::Bg3le {
            library: root.join("lib").join("libbg3le.so"),
            effective_wrapper: Some(root.join("bin").join("bg3le-launch")),
        },
    }
}

#[test]
fn windows_proton_and_native_extenders_have_distinct_effective_launch_requirements() {
    assert_eq!(
        check_extender(&P8, 29, Some(&windows_extender(P8, false))),
        Ok(())
    );
    assert_eq!(
        check_extender(&PROTON, 29, Some(&windows_extender(PROTON, true))),
        Ok(())
    );
    assert_eq!(check_extender(&DECK, 29, Some(&deck_extender())), Ok(()));
}

#[test]
fn extender_path_or_api_alone_cannot_admit_wrong_build_or_launch() {
    let mut other_root = deck_extender();
    if let ExtenderLoader::Bg3le {
        effective_wrapper, ..
    } = &mut other_root.loader
    {
        *effective_wrapper = Some(native_root(
            "/other/data/bg3le/bin/bg3le-launch",
            r"C:\other\data\bg3le\bin\bg3le-launch",
        ));
    }
    let mut bootstrap_decoy = windows_extender(P8, false);
    if let ExtenderLoader::Bg3se { bootstrap, .. } = &mut bootstrap_decoy.loader {
        *bootstrap = rel("backup/bin/DWrite.dll");
    }
    for (variant, api, evidence) in [
        (DECK, 29, Some(windows_extender(DECK, true))),
        (DECK, 29, Some(other_root)),
        (P8, 29, Some(bootstrap_decoy)),
        (PROTON, 29, Some(windows_extender(PROTON, false))),
        (P8, 29, Some(windows_extender(GOG, true))),
        (P8, 29, Some(windows_extender(P7, true))),
        (P8, 30, Some(windows_extender(P8, true))),
        (P8, 29, None),
    ] {
        assert_eq!(
            check_extender(&variant, api, evidence.as_ref()),
            Err(Refusal::ExtenderNotReady)
        );
    }
}

#[test]
fn publishing_a_dependent_module_uses_the_extender_boundary() {
    let base = baseline(P8);
    let PakContent::Module(mut metadata) = content(A, "RequiresScript", &[]) else {
        unreachable!()
    };
    metadata.extender_minimum = Some(29);
    let a = placed(
        "Mods/a.pak",
        PakContent::Module(metadata),
        PakOrigin::Managed,
    );
    assert_eq!(
        order(&base, std::slice::from_ref(&a)),
        Err(Refusal::ExtenderNotReady)
    );
    assert_eq!(
        plan_modsettings(
            &POLICY,
            &base.scope,
            &base,
            &[a],
            None,
            Some(&windows_extender(P8, false))
        )
        .map(|plan| plan.modules.get(1).map(|m| m.uuid.clone())),
        Ok(Some(A.into()))
    );
}

#[test]
fn bg3_catalogue_socket_binds_steam_binary_and_larian_behaviour() {
    let game = title("baldursgate3").expect("BG3 catalogue row");
    assert_eq!(game.steam_app_id(), Some(1_086_940));
    assert_eq!(game.behaviour().tag(), "larian_bg3");
    assert_eq!(game.deploy(), DeployCapability::Files);
    assert_eq!(game.launch(), LaunchCapability::InRoot("bin/bg3.exe"));
    assert_eq!(game.archives(), ArchiveCapability::None);
    let caps = game
        .behaviour()
        .capabilities(&game.socket_meta(), &mut |value| {
            Box::leak(value.to_owned().into_boxed_str())
        });
    assert_eq!(caps.wine_dll_overrides, &[("DWrite", "native,builtin")]);
    assert_eq!(caps.default_data_root, "install");
}

#[test]
fn bg3_import_routes_user_paks_and_loose_data_to_distinct_roots() {
    let game = title("baldursgate3").unwrap();
    let entries = [
        "Wrap/Mods/nested/Cool.PAK",
        "Wrap/Generated/texture.dds",
        "Wrap/Public/Test/asset.lsf",
        "Wrap/Video/intro.bk2",
        "Wrap/Cursors/pointer.dds",
        "Wrap/README.txt",
    ]
    .map(|path| rel(path));
    let outcome = game
        .behaviour()
        .plan_import(&game.socket_meta(), &entries, None)
        .unwrap_or_else(|error| panic!("{error:?}"));
    assert_eq!(outcome.mapping.as_str(), "family_layout");
    assert_eq!(
        outcome
            .files
            .iter()
            .map(|file| file.target.as_str())
            .collect::<Vec<_>>(),
        [
            "Mods/Cool.PAK",
            "Data/Generated/texture.dds",
            "Data/Public/Test/asset.lsf",
            "Data/Video/intro.bk2",
            "Data/Cursors/pointer.dds",
        ]
    );
    assert_eq!(outcome.ignored, vec![5]);
}

#[test]
fn bg3_import_refuses_collisions_unknown_layouts_and_profile_or_loader_bytes() {
    let game = title("baldursgate3").unwrap();
    for entries in [
        &["a/One.pak", "b/ONE.PAK"][..],
        &["Mods/Module/meta.lsx"][..],
        &["PlayerProfiles/Public/modsettings.lsx"][..],
        &["bin/DWrite.dll"][..],
        &["Data/Stock.pak"][..],
        &["Data/unknown.bin"][..],
        &["Wrap/Mods/a.pak", "Mods/a.pak"][..],
    ] {
        let entries: Vec<_> = entries.iter().map(|path| rel(path)).collect();
        assert_eq!(
            game.behaviour()
                .plan_import(&game.socket_meta(), &entries, None),
            Err(LayoutError::InvalidPath),
            "{entries:?}"
        );
    }
}

fn modsettings_xml(settings: &ModSettings) -> String {
    serialize_modsettings(settings)
}

#[test]
fn patch_six_xml_has_a_parallel_uuid_order_fixed_strings_and_no_publish_handle() {
    let plan = order(
        &baseline(P6),
        &[placed(
            "Mods/one.pak",
            content(A, "One & Friends", &[]),
            PakOrigin::Managed,
        )],
    )
    .unwrap();
    let xml = modsettings_xml(&plan);
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<save>\n"));
    assert!(xml.contains("<version major=\"4\" minor=\"0\" revision=\"10\" build=\"100\"/>"));
    assert!(xml.contains("<node id=\"ModOrder\">"));
    assert!(xml.contains("<node id=\"Mods\">"));
    assert!(xml.find("ModOrder").unwrap() < xml.find("<node id=\"Mods\">").unwrap());
    assert_eq!(xml.matches("<node id=\"Module\">").count(), 2);
    assert_eq!(xml.matches("type=\"FixedString\"").count(), 4);
    assert_eq!(
        xml.matches(&format!("value=\"{A}\" type=\"FixedString\""))
            .count(),
        2
    );
    assert!(xml.contains("value=\"One &amp; Friends\" type=\"LSString\""));
    assert!(xml.contains("value=\"36028797018963968\" type=\"int64\""));
    assert!(!xml.contains("PublishHandle"));
    assert!(xml.ends_with("</save>\n"));
}

#[test]
fn patch_seven_and_eight_xml_use_guid_rows_publish_handles_and_no_mod_order() {
    for (variant, major, minor, revision, build, campaign) in [
        (P7, 4, 7, 1, 200, "28ac9ce2-2aba-8cda-b3b5-6e922f71b6b8"),
        (P8, 4, 8, 0, 10, "cb555efe-2d9e-131f-8195-a89329d218ea"),
    ] {
        let plan = order(
            &baseline(variant),
            &[placed(
                "Mods/one.pak",
                content(A, "One", &[]),
                PakOrigin::Managed,
            )],
        )
        .unwrap();
        let xml = modsettings_xml(&plan);
        assert!(xml.contains(&format!(
            "<version major=\"{major}\" minor=\"{minor}\" revision=\"{revision}\" build=\"{build}\"/>"
        )));
        assert!(!xml.contains("ModOrder"));
        assert!(!xml.contains("FixedString"));
        assert_eq!(xml.matches("type=\"guid\"").count(), 2);
        assert!(xml.contains(&format!("id=\"UUID\" type=\"guid\" value=\"{campaign}\"")));
        assert!(xml.contains(&format!("id=\"UUID\" type=\"guid\" value=\"{A}\"")));
        assert_eq!(xml.matches("type=\"uint64\" value=\"42\"").count(), 2);
        assert!(xml.contains("id=\"PublishHandle\""));
    }
}

#[test]
fn bg3_override_classification_keeps_modules_with_their_own_assets_listed() {
    use marduk_games::features::larian::{builtin_ids, is_campaign, is_override};

    let entries = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| (*path).to_owned())
            .collect::<Vec<_>>()
    };
    assert!(is_override("GustavX", &entries(&[])));
    assert!(is_override(
        "MyMod",
        &entries(&["Public/GustavX/asset.lsf", "Mods/MyMod/meta.lsx"])
    ));
    assert!(!is_override(
        "MyMod",
        &entries(&["Public/GustavX/asset.lsf", "Public/MyMod/asset.lsf"])
    ));
    assert!(!is_override("MyMod", &entries(&["Mods/MyMod/meta.lsx"])));
    assert!(!is_override(
        "MyMod",
        &entries(&["Public/Game/gui/assets/icon.dds"])
    ));

    let game = title("baldursgate3").unwrap();
    assert_eq!(game.behaviour().tag(), "larian_bg3");
    let campaign = Module {
        uuid: "cb555efe-2d9e-131f-8195-a89329d218ea".to_owned(),
        folder: "GustavX".to_owned(),
        name: "GustavX".to_owned(),
        md5: String::new(),
        version64: 1,
        publish_handle: None,
    };
    assert!(is_campaign(&campaign));
    assert!(
        !builtin_ids(&campaign)
            .iter()
            .any(|uuid| uuid == &campaign.uuid)
    );
    assert!(builtin_ids(&campaign).len() > 10);
}
