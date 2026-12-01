use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;
use marduk_games::features::re_engine::*;

const RETAIL: &[Edition] = &[Edition::Retail];
const STANDARD: &[BuildFlavor] = &[BuildFlavor::Standard];
const RT_SPLIT: &[BuildFlavor] = &[BuildFlavor::RayTracing, BuildFlavor::NonRayTracing];
const BOTH_MODES: &[LoadingMode] = &[LoadingMode::Hybrid, LoadingMode::FrameworkLoose];
const LOOSE_ONLY: &[LoadingMode] = &[LoadingMode::FrameworkLoose];

// Representative policy inputs, not catalogue rows or fingerprints of games.
const VILLAGE: TitlePolicy = TitlePolicy {
    editions: RETAIL,
    flavors: STANDARD,
    rt_remap: false,
    loose_modes: BOTH_MODES,
    pak_mode: PakMode::Unsupported,
    loose_lua: false,
    loose_quest_json: false,
    steam_app: 1196590,
    steam_save: SteamSave::Win64,
    microsoft_save: None,
    game_config: Some("config.ini"),
};
const RE2: TitlePolicy = TitlePolicy {
    flavors: RT_SPLIT,
    rt_remap: true,
    steam_app: 883710,
    steam_save: SteamSave::Remote,
    game_config: None,
    ..VILLAGE
};
const RISE: TitlePolicy = TitlePolicy {
    loose_modes: LOOSE_ONLY,
    pak_mode: PakMode::NativePatch,
    loose_lua: true,
    loose_quest_json: true,
    steam_app: 1446780,
    steam_save: SteamSave::Remote,
    microsoft_save: Some(MicrosoftSave {
        package: "F024294D.50755C2F12831_8fty0by30jkny",
        account_subdir: true,
    }),
    ..VILLAGE
};
const WILDS: TitlePolicy = TitlePolicy {
    pak_mode: PakMode::FrameworkDirectory,
    loose_quest_json: false,
    steam_app: 2246340,
    steam_save: SteamSave::Win64,
    microsoft_save: None,
    ..RISE
};

const BUILD: Build = Build {
    flavor: BuildFlavor::Standard,
    edition: Edition::Retail,
    fingerprint: [1; 32],
};
const RETAIL_REQUIRED: VariantRequirement = VariantRequirement {
    edition: Edition::Retail,
    flavor: None,
    dlc: None,
};

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("portable fixture path")
}

/// An absolute root for the host running the test, since the same tests run on Windows.
fn native(unix: &str, windows: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { windows } else { unix })
}

fn placement(source: &str, path: &str, role: MemberRole) -> Placement {
    Placement {
        source: rel(source),
        path: rel(path),
        role,
    }
}

#[test]
fn classifies_roles_below_the_selected_package_root() {
    use MemberRole::*;
    let cases = [
        (
            "Natives/STM/body.mesh.1",
            Some(("Natives/STM/body.mesh.1", Native)),
        ),
        (
            "reframework/data/settings.json",
            Some(("reframework/data/settings.json", Framework)),
        ),
        (
            "reframework/autorun/sub/init.lua",
            Some(("reframework/autorun/sub/init.lua", Framework)),
        ),
        (
            "reframework/plugins/local.dll",
            Some(("reframework/plugins/local.dll", Framework)),
        ),
        (
            "Start.LuA",
            Some(("reframework/autorun/Start.lua", Framework)),
        ),
        ("DINPUT8.dll", Some(("dinput8.dll", Proxy))),
        ("Body.PAK", Some(("pak_mods/Body.pak", FrameworkPak))),
        (
            "pak_mods/Body.patch_metadata.json",
            Some(("pak_mods/Body.patch_metadata.json", PakMetadata)),
        ),
        ("modinfo.ini", None),
        ("README.txt", None),
        ("run.exe", None),
        ("dxgi.dll", None),
        ("other/payload.lua", None),
        ("other/natives/STM/chara.mesh", None),
    ];
    let prefix = rel("Download/Chosen");
    for (source, want) in cases {
        let full = format!("Download/Chosen/{source}");
        assert_eq!(
            classify_member(&WILDS, Some(&prefix), &rel(&full)),
            want.map(|(path, role)| placement(&full, path, role)),
            "{source}"
        );
    }
    assert_eq!(
        classify_member(
            &WILDS,
            Some(&prefix),
            &rel("Download/Alternative/start.lua")
        ),
        None
    );
}

#[test]
fn pak_and_quest_routes_are_title_policy_not_global_fallbacks() {
    for (policy, source, want) in [
        (
            &RISE,
            "quest.json",
            Some(("reframework/quests/quest.json", MemberRole::Framework)),
        ),
        (
            &RISE,
            "quests/quest.json",
            Some(("reframework/quests/quest.json", MemberRole::Framework)),
        ),
        (&WILDS, "quest.json", None),
        (&VILLAGE, "quest.json", None),
        (&VILLAGE, "start.lua", None),
        (
            &RISE,
            "re_chunk_000.pak.patch_000.pak",
            Some(("re_chunk_000.pak.patch_000.pak", MemberRole::NativePatchPak)),
        ),
        (&VILLAGE, "armour.pak", None),
    ] {
        assert_eq!(
            classify_member(policy, None, &rel(source)),
            want.map(|(path, role)| placement(source, path, role)),
            "{source}"
        );
    }
}

#[test]
fn edition_and_required_dlc_need_independent_evidence() {
    let requirement = VariantRequirement {
        dlc: Some(1880360),
        ..RETAIL_REQUIRED
    };
    let demo = Build {
        edition: Edition::Demo,
        ..BUILD
    };
    assert_eq!(
        gate_variant(&RISE, requirement, Some(BUILD), &[1880360]),
        Ok(())
    );
    assert_eq!(
        gate_variant(&RISE, requirement, Some(BUILD), &[1748411]),
        Err(Refusal::MissingDlc)
    );
    assert_eq!(
        gate_variant(&RISE, requirement, Some(demo), &[1880360]),
        Err(Refusal::WrongVariant)
    );
    assert_eq!(
        gate_variant(&RISE, RETAIL_REQUIRED, None, &[]),
        Err(Refusal::UnreviewedBuild)
    );
    assert_eq!(
        gate_variant(&RISE, RETAIL_REQUIRED, Some(BUILD), &[]),
        Ok(())
    );
}

#[test]
fn applies_only_the_reviewed_rt_remap_and_requests_real_tex_conversion() {
    for (policy, flavor, source, path, convert_tex) in [
        (
            &RE2,
            BuildFlavor::RayTracing,
            "NaTiVeS/X64/chara/body.tex.10",
            "natives/STM/chara/body.tex.34",
            true,
        ),
        (
            &RE2,
            BuildFlavor::NonRayTracing,
            "natives/x64/chara/body.tex.10",
            "natives/x64/chara/body.tex.10",
            false,
        ),
        (
            &RE2,
            BuildFlavor::RayTracing,
            "natives/STM/chara/body.tex.34",
            "natives/STM/chara/body.tex.34",
            false,
        ),
        (
            &RE2,
            BuildFlavor::RayTracing,
            "natives/x64/chara/body.mesh.1",
            "natives/STM/chara/body.mesh.1",
            false,
        ),
        (
            &VILLAGE,
            BuildFlavor::Standard,
            "natives/x64/chara/body.tex.10",
            "natives/x64/chara/body.tex.10",
            false,
        ),
    ] {
        let build = Build { flavor, ..BUILD };
        assert_eq!(
            remap_native(policy, Some(build), &rel(source)),
            Ok(NativeAsset {
                path: rel(path),
                convert_tex
            }),
            "{flavor:?}: {source}"
        );
    }
    assert_eq!(
        gate_variant(
            &RE2,
            VariantRequirement {
                flavor: Some(BuildFlavor::RayTracing),
                ..RETAIL_REQUIRED
            },
            Some(Build {
                flavor: BuildFlavor::NonRayTracing,
                ..BUILD
            }),
            &[]
        ),
        Err(Refusal::WrongVariant)
    );
    assert_eq!(
        remap_native(&RE2, None, &rel("natives/x64/body.tex.10")),
        Err(Refusal::UnreviewedBuild)
    );
}

#[test]
fn separates_loose_winners_from_ordered_paks_in_profile_priority() {
    let low = [
        placement("a.mesh", "natives/STM/body.mesh", MemberRole::Native),
        placement("Z.pak", "pak_mods/Z.pak", MemberRole::FrameworkPak),
    ];
    let high = [
        placement("choice.mesh", "natives/stm/BODY.mesh", MemberRole::Native),
        placement("A.pak", "pak_mods/A.pak", MemberRole::FrameworkPak),
    ];
    assert_eq!(
        order_inputs(&[&low, &high]),
        Ok(OrderInputs {
            files: vec![OrderedMember {
                package: 1,
                placement: high[0].clone()
            }],
            paks: vec![
                OrderedMember {
                    package: 0,
                    placement: low[1].clone()
                },
                OrderedMember {
                    package: 1,
                    placement: high[1].clone()
                },
            ],
        })
    );
    let alias = placement("copy.pak", "pak_mods/z.PAK", MemberRole::FrameworkPak);
    assert_eq!(
        order_inputs(&[&low, &[alias]]),
        Err(Refusal::AmbiguousDestination)
    );
    assert_eq!(
        order_inputs(&[&[low[0].clone(), high[0].clone()]]),
        Err(Refusal::AmbiguousDestination)
    );
}

fn pak<'a>(path: &str, kind: PakKind, byte: u8, entries: &'a [PakEntry]) -> OriginalPak<'a> {
    OriginalPak {
        path: rel(path),
        kind,
        revision: [byte; 32],
        layout: PakLayout::V4,
        entries,
    }
}

fn inventory<'a>(archives: &'a [OriginalPak<'a>]) -> InstallEvidence<'a> {
    InstallEvidence {
        build: Some(BUILD),
        complete: true,
        archives,
    }
}

#[test]
fn hybrid_plans_private_files_and_each_matching_reviewed_original() {
    let placed = "natives/STM/chara/body.tex.34";
    let entries = [
        PakEntry {
            asset: rel("NATIVES/stm/CHARA/body.tex.34"),
            hash_offset: 16,
        },
        PakEntry {
            asset: rel(placed),
            hash_offset: 64,
        },
        PakEntry {
            asset: rel("natives/stm/other.tex.34"),
            hash_offset: 112,
        },
    ];
    let archives = [
        pak("dlc/re_dlc_stm_123.pak", PakKind::Dlc, 7, &entries[..1]),
        pak("re_chunk_000.pak", PakKind::Base, 3, &entries[..1]),
        pak(
            "re_chunk_000.pak.patch_002.pak",
            PakKind::Patch(2),
            5,
            &entries[..1],
        ),
        pak(
            "re_chunk_000.pak.patch_010.pak",
            PakKind::Patch(10),
            9,
            &entries,
        ),
        pak(
            "re_chunk_000.pak.patch_003.pak",
            PakKind::Patch(3),
            2,
            &entries[2..],
        ),
    ];
    let current: Vec<_> = archives.iter().rev().cloned().collect();
    let files = [
        placement("natives/x64/chara/body.tex.10", placed, MemberRole::Native),
        placement(
            "reframework/autorun/code.lua",
            "reframework/autorun/code.lua",
            MemberRole::Framework,
        ),
        placement("dinput8.dll", "dinput8.dll", MemberRole::Proxy),
        placement("pack.pak", "pak_mods/pack.pak", MemberRole::FrameworkPak),
    ];
    let build = Some(Build {
        flavor: BuildFlavor::RayTracing,
        ..BUILD
    });
    assert_eq!(
        plan_invalidation(
            &RE2,
            LoadingMode::Hybrid,
            InstallEvidence {
                build,
                ..inventory(&archives)
            },
            InstallEvidence {
                build,
                ..inventory(&current)
            },
            &files,
            None
        ),
        Ok(InvalidationPlan {
            private_natives: vec![rel(placed)],
            physical_archives: vec![
                ArchiveEffect {
                    path: rel("re_chunk_000.pak.patch_010.pak"),
                    expected_revision: [9; 32],
                    hash_offsets: vec![16, 64]
                },
                ArchiveEffect {
                    path: rel("re_chunk_000.pak.patch_002.pak"),
                    expected_revision: [5; 32],
                    hash_offsets: vec![16]
                },
                ArchiveEffect {
                    path: rel("re_chunk_000.pak"),
                    expected_revision: [3; 32],
                    hash_offsets: vec![16]
                },
                ArchiveEffect {
                    path: rel("dlc/re_dlc_stm_123.pak"),
                    expected_revision: [7; 32],
                    hash_offsets: vec![16]
                },
            ],
        })
    );
}

#[test]
fn v2_candidate_hands_off_the_reviewed_hash_offset_not_a_v4_guess() {
    let path = "natives/x64/body.mesh";
    let entries = [PakEntry {
        asset: rel(path),
        hash_offset: 32,
    }];
    let archives = [OriginalPak {
        layout: PakLayout::V2,
        ..pak("re_chunk_000.pak", PakKind::Base, 2, &entries)
    }];
    let evidence = InstallEvidence {
        build: Some(Build {
            flavor: BuildFlavor::NonRayTracing,
            ..BUILD
        }),
        ..inventory(&archives)
    };
    assert_eq!(
        plan_invalidation(
            &RE2,
            LoadingMode::Hybrid,
            evidence,
            evidence,
            &[placement(path, path, MemberRole::Native)],
            None,
        ),
        Ok(InvalidationPlan {
            private_natives: vec![rel(path)],
            physical_archives: vec![ArchiveEffect {
                path: rel("re_chunk_000.pak"),
                expected_revision: [2; 32],
                hash_offsets: vec![32],
            }],
        })
    );
}

#[test]
fn refuses_patch_inventory_or_build_drift_before_producing_effects() {
    let files = [placement(
        "natives/a.bin",
        "natives/a.bin",
        MemberRole::Native,
    )];
    let base = pak("re_chunk_000.pak", PakKind::Base, 2, &[]);
    let reviewed = [base.clone()];
    let changed = [OriginalPak {
        revision: [3; 32],
        ..base.clone()
    }];
    let unsupported = [OriginalPak {
        layout: PakLayout::Unsupported,
        ..base.clone()
    }];
    let added = [
        base.clone(),
        pak("re_chunk_000.pak.patch_001.pak", PakKind::Patch(1), 4, &[]),
    ];
    let duplicate = [
        base.clone(),
        OriginalPak {
            path: rel("RE_CHUNK_000.PAK"),
            ..base
        },
    ];
    let good = inventory(&reviewed);
    let plan =
        |before, now| plan_invalidation(&VILLAGE, LoadingMode::Hybrid, before, now, &files, None);
    assert_eq!(
        plan(
            good,
            InstallEvidence {
                build: Some(Build {
                    fingerprint: [2; 32],
                    ..BUILD
                }),
                ..good
            }
        ),
        Err(Refusal::BuildDrift)
    );
    assert_eq!(plan(good, inventory(&changed)), Err(Refusal::ArchiveDrift));
    assert_eq!(plan(good, inventory(&added)), Err(Refusal::ArchiveDrift));
    assert_eq!(plan(good, inventory(&[])), Err(Refusal::ArchiveDrift));
    let unscanned = InstallEvidence {
        complete: false,
        ..good
    };
    assert_eq!(plan(unscanned, unscanned), Err(Refusal::IncompleteArchives));
    assert_eq!(
        plan(inventory(&[]), inventory(&[])),
        Err(Refusal::IncompleteArchives)
    );
    assert_eq!(
        plan(inventory(&unsupported), inventory(&unsupported)),
        Err(Refusal::UnsupportedArchive)
    );
    assert_eq!(
        plan(inventory(&duplicate), inventory(&duplicate)),
        Err(Refusal::AmbiguousArchive)
    );
    assert_eq!(
        plan(good, good),
        Ok(InvalidationPlan {
            private_natives: vec![rel("natives/a.bin")],
            physical_archives: vec![]
        })
    );
}

#[test]
fn framework_loose_needs_enabled_matching_loader_without_fallback() {
    let files = [
        placement("natives/a.bin", "natives/a.bin", MemberRole::Native),
        placement("dinput8.dll", "dinput8.dll", MemberRole::Proxy),
    ];
    let evidence = InstallEvidence {
        complete: false,
        ..inventory(&[])
    };
    let loader = LoaderEvidence {
        build: BUILD,
        loose_files_enabled: true,
    };
    let plan = |loader| {
        plan_invalidation(
            &WILDS,
            LoadingMode::FrameworkLoose,
            evidence,
            evidence,
            &files,
            loader,
        )
    };
    assert_eq!(
        plan(Some(loader)),
        Ok(InvalidationPlan {
            private_natives: vec![rel("natives/a.bin")],
            physical_archives: vec![]
        })
    );
    assert_eq!(plan(None), Err(Refusal::LoaderNotReady));
    assert_eq!(
        plan(Some(LoaderEvidence {
            loose_files_enabled: false,
            ..loader
        })),
        Err(Refusal::LoaderNotReady)
    );
    assert_eq!(
        plan(Some(LoaderEvidence {
            build: Build {
                fingerprint: [2; 32],
                ..BUILD
            },
            ..loader
        })),
        Err(Refusal::LoaderNotReady)
    );
    assert_eq!(
        plan_invalidation(
            &WILDS,
            LoadingMode::Hybrid,
            evidence,
            evidence,
            &files,
            Some(loader)
        ),
        Err(Refusal::UnsupportedMode)
    );
}

#[test]
fn non_natives_never_request_invalidation() {
    let files = [
        placement(
            "start.lua",
            "reframework/autorun/start.lua",
            MemberRole::Framework,
        ),
        placement("dinput8.dll", "dinput8.dll", MemberRole::Proxy),
        placement(
            "armour.pak",
            "pak_mods/armour.pak",
            MemberRole::FrameworkPak,
        ),
        placement(
            "armour.patch_metadata.json",
            "pak_mods/armour.patch_metadata.json",
            MemberRole::PakMetadata,
        ),
    ];
    let evidence = InstallEvidence {
        complete: false,
        ..inventory(&[])
    };
    assert_eq!(
        plan_invalidation(
            &VILLAGE,
            LoadingMode::Hybrid,
            evidence,
            evidence,
            &files,
            None
        ),
        Ok(InvalidationPlan {
            private_natives: vec![],
            physical_archives: vec![]
        })
    );
}

#[test]
fn save_and_config_candidates_keep_install_account_and_framework_roots_separate() {
    let install = native("/library/game", r"C:\library\game");
    let framework = native("/userdata/framework", r"C:\userdata\framework");
    let userdata = native("/steam-client/userdata", r"C:\steam-client\userdata");
    let inputs = UserRootInputs {
        install: Some(&install),
        framework_persistent: Some(&framework),
        saves: Some(SaveSource::Steam {
            userdata: &userdata,
            account: 42,
        }),
    };
    for (title, config, save) in [
        (&RISE, "config.ini", "42/1446780/remote"),
        (&WILDS, "config.ini", "42/2246340/remote/win64_save"),
        (
            &TitlePolicy {
                game_config: Some("local_config.ini"),
                steam_app: 2050650,
                ..VILLAGE
            },
            "local_config.ini",
            "42/2050650/remote/win64_save",
        ),
    ] {
        assert_eq!(
            user_root_candidates(title, inputs),
            UserRootCandidates {
                game_config: Some(install.join(config)),
                framework_config: Some(framework.join("re2_fw_config.txt")),
                saves: Some(SaveCandidate {
                    directory: userdata.join(save),
                    extension: None
                }),
            }
        );
    }
    let dmc5 = TitlePolicy {
        steam_app: 601150,
        steam_save: SteamSave::Win64Bin,
        game_config: Some("dmc5config.ini"),
        ..VILLAGE
    };
    let actual = user_root_candidates(&dmc5, inputs);
    assert_eq!(
        actual.saves,
        Some(SaveCandidate {
            directory: userdata.join("42/601150/remote/win64_save"),
            extension: Some("bin"),
        })
    );
    let local = native("/prefix/LocalAppData", r"C:\prefix\LocalAppData");
    let account = rel("account-42");
    let microsoft = UserRootInputs {
        install: Some(Path::new("relative")),
        framework_persistent: None,
        saves: Some(SaveSource::Microsoft {
            local_app_data: &local,
            account: Some(&account),
        }),
    };
    assert_eq!(
        user_root_candidates(&RISE, microsoft),
        UserRootCandidates {
            game_config: None,
            framework_config: None,
            saves: Some(SaveCandidate {
                directory: local.join(
                    "Packages/F024294D.50755C2F12831_8fty0by30jkny/SystemAppData/wgs/account-42"
                ),
                extension: None,
            }),
        }
    );
    assert_eq!(user_root_candidates(&WILDS, microsoft).saves, None);
    let nested_account = rel("other/account");
    assert_eq!(
        user_root_candidates(
            &RISE,
            UserRootInputs {
                saves: Some(SaveSource::Microsoft {
                    local_app_data: &local,
                    account: Some(&nested_account)
                }),
                ..microsoft
            }
        )
        .saves,
        None
    );
}

#[test]
fn root_pak_metadata_follows_the_pak_route_not_the_quest_route() {
    let source = "Body.patch_metadata.json";
    assert_eq!(
        classify_member(&WILDS, None, &rel(source)),
        Some(placement(
            source,
            "pak_mods/Body.patch_metadata.json",
            MemberRole::PakMetadata
        ))
    );
    assert_eq!(classify_member(&RISE, None, &rel(source)), None);
    assert_eq!(classify_member(&VILLAGE, None, &rel(source)), None);
}

#[test]
fn nested_pak_destination_takes_the_route_suffix_spelling() {
    let got =
        classify_member(&WILDS, None, &rel("pak_mods/Foo.PAK")).expect("nested PAK is placed");
    assert_eq!(got.role, MemberRole::FrameworkPak);
    assert_eq!(got.path.as_str(), "pak_mods/Foo.pak");
}
