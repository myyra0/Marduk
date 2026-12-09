use std::path::{Path, PathBuf};

use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::behaviour::{DeployContext, DeployInputFile};
use marduk_games::features::fromsoftware::*;
use marduk_games::titles::title;

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("portable fixture path")
}

fn placement(source: usize, role: MemberRole, path: &str) -> Placement {
    Placement {
        source,
        role,
        path: rel(path),
    }
}

#[test]
fn classifies_only_selected_asset_tree_and_unambiguous_loose_files() {
    use MemberRole::{Asset, Regulation};
    let paths = [
        "mod/REGULATION.BIN",
        "mod/parts/a.partsbnd.dcx",
        "mod/chr/c1.chrbnd.dcx",
        "mod/map/m10/tile.mapbnd.dcx",
        "mod/msg/engus/item.msgbnd.dcx",
        "extra.partsbnd.dcx",
        "c2.anibnd.dcx",
        "bare.msgbnd.dcx",
        "bare.mapbnd.dcx",
        "shared.tpf.dcx",
        "optional/mod/regulation.bin",
        "instructions.exe",
    ]
    .map(rel);
    assert_eq!(
        classify_members(Game::EldenRing, &paths, None),
        Ok(vec![
            placement(0, Regulation, "regulation.bin"),
            placement(1, Asset, "parts/a.partsbnd.dcx"),
            placement(2, Asset, "chr/c1.chrbnd.dcx"),
            placement(3, Asset, "map/m10/tile.mapbnd.dcx"),
            placement(4, Asset, "msg/engus/item.msgbnd.dcx"),
            placement(5, Asset, "parts/extra.partsbnd.dcx"),
            placement(6, Asset, "chr/c2.anibnd.dcx"),
        ])
    );
}

#[test]
fn refuses_portable_destination_aliases_within_a_package() {
    let paths = ["mod/parts/A.partsbnd.dcx", "a.partsbnd.dcx"].map(rel);
    assert_eq!(
        classify_members(Game::Nightreign, &paths, None),
        Err(Refusal::DestinationCollision)
    );
}

#[test]
fn routes_mixed_package_dll_once_and_keeps_only_its_proxy_companions() {
    use MemberRole::{Asset, DllSidecar, NativeDll, ProxyCandidate, ProxyDll, ProxySidecar};
    let paths = [
        "mod/parts/a.partsbnd.dcx",
        "mods/Camera.dll",
        "mods/Camera/config.ini",
        "mods/Other/config.ini",
        "dinput8.dll",
        "mod_loader_config.ini",
        "mods/lua.dll",
        "mods/me3_mod_host.dll",
        "mods/modengine2.dll",
    ]
    .map(rel);
    let select = |route| {
        Some(DllSelection {
            members: &[1],
            route,
        })
    };
    assert_eq!(
        classify_members(Game::EldenRing, &paths, select(DllRoute::Proxy)),
        Ok(vec![
            placement(0, Asset, "parts/a.partsbnd.dcx"),
            placement(1, ProxyDll, "mods/Camera.dll"),
            placement(2, DllSidecar, "mods/Camera/config.ini"),
            placement(4, ProxyCandidate, "dinput8.dll"),
            placement(5, ProxySidecar, "mod_loader_config.ini"),
        ])
    );
    assert_eq!(
        classify_members(Game::EldenRing, &paths, select(DllRoute::Native)),
        Ok(vec![
            placement(0, Asset, "parts/a.partsbnd.dcx"),
            placement(1, NativeDll, "mods/Camera.dll"),
            placement(4, ProxyCandidate, "dinput8.dll"),
            placement(5, ProxySidecar, "mod_loader_config.ini"),
        ])
    );
    assert_eq!(
        classify_members(Game::EldenRing, &paths, None),
        Ok(vec![
            placement(0, Asset, "parts/a.partsbnd.dcx"),
            placement(4, ProxyCandidate, "dinput8.dll"),
            placement(5, ProxySidecar, "mod_loader_config.ini"),
        ])
    );
    for members in [&[1, 1][..], &[0], &[4], &[6], &[999]] {
        assert_eq!(
            classify_members(
                Game::EldenRing,
                &paths,
                Some(DllSelection {
                    members,
                    route: DllRoute::Proxy,
                })
            ),
            Err(Refusal::InvalidDllSelection)
        );
    }
}

const ER_DLC: &[u32] = &[2778580];
const SCOPE: ProfileScope = ProfileScope {
    installation: 1,
    profile: 2,
    revision: 3,
};
const BUILD: Revision = [1; 32];

fn observed(game: Game, app: u32, executable: &str) -> VariantEvidence<'static> {
    VariantEvidence {
        game,
        app: Some(app),
        runtime: Runtime::SteamProton,
        executable: rel(executable),
        architecture: Architecture::X64,
        build: BUILD,
        dlc: &[],
        installation: SCOPE.installation,
    }
}

fn er() -> VariantEvidence<'static> {
    observed(Game::EldenRing, 1245620, "Game/eldenring.exe")
}

#[test]
fn variant_needs_reviewed_identity_and_actual_executable_not_the_launcher_stub() {
    let review = VariantEvidence {
        dlc: ER_DLC,
        ..er()
    };
    assert!(gate_variant(&review, &review, Some(2778580)).is_ok());
    let no_dlc = er();
    assert_eq!(
        gate_variant(&review, &no_dlc, Some(2778580)),
        Err(Refusal::MissingDlc)
    );
    let decoys = [
        (
            VariantEvidence {
                executable: rel("Game/start_protected_game.exe"),
                ..er()
            },
            Refusal::WrongVariant,
        ),
        (
            VariantEvidence {
                executable: rel("Game/nightreign.exe"),
                ..er()
            },
            Refusal::WrongVariant,
        ),
        (
            VariantEvidence {
                build: [9; 32],
                ..er()
            },
            Refusal::StaleVariant,
        ),
        (
            VariantEvidence {
                installation: 999,
                ..er()
            },
            Refusal::StaleVariant,
        ),
    ];
    for (current, want) in decoys {
        assert_eq!(gate_variant(&review, &current, None), Err(want));
    }
    let manual = VariantEvidence {
        app: None,
        runtime: Runtime::NativeWindows,
        executable: rel("eldenring.exe"),
        ..er()
    };
    assert!(gate_variant(&manual, &manual, None).is_ok());
    assert_eq!(
        gate_variant(&manual, &review, None),
        Err(Refusal::StaleVariant)
    );
}

#[test]
fn separates_dark_souls_ii_editions_with_the_same_executable_name() {
    let scholar = observed(Game::DarkSoulsIiScholar, 335300, "Game/DarkSoulsII.exe");
    assert!(gate_variant(&scholar, &scholar, None).is_ok());
    for decoy in [
        VariantEvidence {
            app: Some(236430),
            ..scholar.clone()
        },
        VariantEvidence {
            app: None,
            architecture: Architecture::X86,
            ..scholar.clone()
        },
    ] {
        assert_eq!(
            gate_variant(&decoy, &decoy, None),
            Err(Refusal::WrongVariant)
        );
    }
}

fn launch(
    variant: &VariantEvidence<'_>,
    evidence: LaunchEvidence<'_>,
) -> Result<LaunchIntent, Refusal> {
    let checked = gate_variant(variant, variant, None)?;
    loader_readiness(&checked, SCOPE, evidence)
}

const ME3: &[Component] = &[
    component(ComponentKind::Me3Cli),
    component(ComponentKind::Me3Launcher),
    component(ComponentKind::Me3Host),
];

const fn component(kind: ComponentKind) -> Component<'static> {
    Component {
        kind,
        release: "approved-release",
        architecture: Architecture::X64,
        runtime: Runtime::SteamProton,
    }
}

const PROFILE: ProfileBinding = ProfileBinding {
    scope: SCOPE,
    game: Game::EldenRing,
    route: LoadRoute::Me3,
    runtime: Runtime::SteamProton,
};

const OFFLINE: LaunchEvidence<'static> = LaunchEvidence {
    route: LoadRoute::Me3,
    mode: LaunchMode::ReviewedOffline,
    release: Some("approved-release"),
    components: ME3,
    profile: Some(PROFILE),
    proxy: None,
    host_access: true,
    active_loose: false,
};

#[test]
fn requires_one_approved_release_and_architecture_for_loader_components() {
    assert_eq!(
        launch(&er(), OFFLINE),
        Ok(LaunchIntent {
            scope: SCOPE,
            game: Game::EldenRing,
            executable: rel("Game/eldenring.exe"),
            build: BUILD,
            route: LoadRoute::Me3,
            runtime: Runtime::SteamProton,
            proxy_revision: None,
        })
    );
    assert_eq!(
        launch(
            &er(),
            LaunchEvidence {
                components: &ME3[..1],
                ..OFFLINE
            },
        ),
        Err(Refusal::MissingComponent)
    );
    for decoy in [
        Component {
            release: "other-release",
            ..ME3[2]
        },
        Component {
            architecture: Architecture::X86,
            ..ME3[2]
        },
    ] {
        assert_eq!(
            launch(
                &er(),
                LaunchEvidence {
                    components: &[ME3[0], ME3[1], decoy],
                    ..OFFLINE
                },
            ),
            Err(Refusal::ComponentMismatch)
        );
    }
    assert_eq!(
        launch(
            &er(),
            LaunchEvidence {
                host_access: false,
                ..OFFLINE
            },
        ),
        Err(Refusal::HostAccess)
    );
    let wrong_host = Component {
        runtime: Runtime::NativeWindows,
        ..ME3[0]
    };
    assert_eq!(
        launch(
            &er(),
            LaunchEvidence {
                components: &[wrong_host, ME3[1], ME3[2]],
                ..OFFLINE
            }
        ),
        Err(Refusal::ComponentMismatch)
    );
}

#[test]
fn explicit_proxy_intent_needs_separate_review_and_scope() {
    let proxy = ProxyBinding {
        scope: SCOPE,
        game: Game::EldenRing,
        runtime: Runtime::SteamProton,
        reviewed_revision: [7; 32],
        current_revision: [7; 32],
    };
    assert_eq!(
        launch(
            &er(),
            LaunchEvidence {
                proxy: Some(proxy),
                ..OFFLINE
            }
        )
        .map(|intent| intent.proxy_revision),
        Ok(Some([7; 32]))
    );
    for decoy in [
        ProxyBinding {
            current_revision: [8; 32],
            ..proxy
        },
        ProxyBinding {
            game: Game::Nightreign,
            ..proxy
        },
        ProxyBinding {
            scope: ProfileScope {
                profile: 99,
                ..SCOPE
            },
            ..proxy
        },
    ] {
        assert_eq!(
            launch(
                &er(),
                LaunchEvidence {
                    proxy: Some(decoy),
                    ..OFFLINE
                }
            ),
            Err(Refusal::ProxyMismatch)
        );
    }
}

#[test]
fn rejects_sibling_profile_and_profile_or_install_revision_drift() {
    let nightreign = observed(Game::Nightreign, 2622380, "Game/nightreign.exe");
    assert_eq!(launch(&nightreign, OFFLINE), Err(Refusal::ProfileMismatch));
    for scope in [
        ProfileScope {
            installation: 4,
            ..SCOPE
        },
        ProfileScope {
            profile: 4,
            ..SCOPE
        },
        ProfileScope {
            revision: 4,
            ..SCOPE
        },
    ] {
        assert_eq!(
            launch(
                &er(),
                LaunchEvidence {
                    profile: Some(ProfileBinding { scope, ..PROFILE }),
                    ..OFFLINE
                },
            ),
            Err(Refusal::ProfileMismatch)
        );
    }
}

#[test]
fn refuses_launch_scope_bound_to_a_different_installation() {
    let checked = gate_variant(&er(), &er(), None).expect("reviewed installation A");
    let other = ProfileScope {
        installation: SCOPE.installation + 1,
        ..SCOPE
    };
    assert_eq!(
        loader_readiness(
            &checked,
            other,
            LaunchEvidence {
                profile: Some(ProfileBinding {
                    scope: other,
                    ..PROFILE
                }),
                ..OFFLINE
            },
        ),
        Err(Refusal::ProfileMismatch)
    );
}

#[test]
fn refuses_online_protected_or_unreviewed_modded_launch_intent() {
    for mode in [
        LaunchMode::Online,
        LaunchMode::Protected,
        LaunchMode::Unknown,
    ] {
        assert_eq!(
            launch(&er(), LaunchEvidence { mode, ..OFFLINE }),
            Err(Refusal::OfflineReviewRequired)
        );
    }
}

#[test]
fn unpacked_files_do_not_make_a_loose_route_ready_and_do_not_replace_a_loader() {
    let scholar = observed(Game::DarkSoulsIiScholar, 335300, "Game/DarkSoulsII.exe");
    let loose = LaunchEvidence {
        route: LoadRoute::Loose,
        release: None,
        components: &[],
        profile: None,
        ..OFFLINE
    };
    assert_eq!(launch(&scholar, loose), Err(Refusal::LooseLoadingUnproved));
    assert_eq!(
        launch(
            &scholar,
            LaunchEvidence {
                active_loose: true,
                ..loose
            },
        ),
        Ok(LaunchIntent {
            scope: SCOPE,
            game: Game::DarkSoulsIiScholar,
            executable: rel("Game/DarkSoulsII.exe"),
            build: BUILD,
            route: LoadRoute::Loose,
            runtime: Runtime::SteamProton,
            proxy_revision: None,
        })
    );
    assert_eq!(
        launch(
            &er(),
            LaunchEvidence {
                components: &[],
                active_loose: true,
                ..OFFLINE
            },
        ),
        Err(Refusal::MissingComponent)
    );
}

#[test]
fn distinguishes_me2_titles_and_its_own_component_set() {
    let me2 = LaunchEvidence {
        route: LoadRoute::Me2,
        profile: Some(ProfileBinding {
            route: LoadRoute::Me2,
            ..PROFILE
        }),
        ..OFFLINE
    };
    assert_eq!(launch(&er(), me2), Err(Refusal::MissingComponent));
    let parts = [
        component(ComponentKind::Me2Launcher),
        component(ComponentKind::Me2Runtime),
    ];
    assert!(
        launch(
            &er(),
            LaunchEvidence {
                components: &parts,
                ..me2
            }
        )
        .is_ok()
    );
    for (game, app, exe) in [
        (Game::Sekiro, 814380, "sekiro.exe"),
        (Game::Nightreign, 2622380, "Game/nightreign.exe"),
        (Game::DarkSoulsIiScholar, 335300, "Game/DarkSoulsII.exe"),
    ] {
        let evidence = LaunchEvidence {
            components: &parts,
            profile: Some(ProfileBinding {
                game,
                route: LoadRoute::Me2,
                ..PROFILE
            }),
            ..me2
        };
        assert_eq!(
            launch(&observed(game, app, exe), evidence),
            Err(Refusal::UnsupportedRoute),
        );
    }
}

const BASIS: VanillaBasis = VanillaBasis {
    game: Game::EldenRing,
    param_version: 11601000,
    schema: [2; 32],
    revision: [3; 32],
};
const BELOW: ParamDelta<'static> = ParamDelta {
    table: "EquipParamWeapon",
    row: 100,
    op: ParamOp::SetField("weight", "9"),
};
const ABOVE: ParamDelta<'static> = ParamDelta {
    op: ParamOp::SetField("weight", "8"),
    ..BELOW
};
const EXTRA: ParamDelta<'static> = ParamDelta {
    op: ParamOp::SetField("durability", "30"),
    ..BELOW
};
const ROW: ParamDelta<'static> = ParamDelta {
    row: 200,
    op: ParamOp::SetRow(&[("weight", "6"), ("durability", "5")]),
    ..BELOW
};

const fn contributor(id: u64, edits: &'static [ParamDelta<'static>]) -> RegulationSource<'static> {
    RegulationSource {
        id,
        enabled: true,
        generated: false,
        basis: BASIS,
        edits,
    }
}

#[test]
fn merge_plan_preserves_low_to_high_deltas_and_reports_overlapping_cells_and_rows() {
    let low = contributor(9, &[BELOW, EXTRA, ROW]);
    let high_cell = contributor(2, &[ABOVE]);
    const HIGH_ROW: ParamDelta<'_> = ParamDelta { row: 200, ..ABOVE };
    let high_row = contributor(3, &[HIGH_ROW]);
    let stale_output = RegulationSource {
        generated: true,
        ..contributor(4, &[BELOW])
    };
    let disabled = RegulationSource {
        enabled: false,
        ..contributor(5, &[ABOVE])
    };
    assert_eq!(
        plan_regulation_merge(
            BASIS,
            BASIS,
            &[],
            &[low, high_cell, stale_output, disabled, high_row]
        ),
        Ok(MergePlan {
            basis: BASIS,
            edits: vec![(9, BELOW), (9, EXTRA), (9, ROW), (2, ABOVE), (3, HIGH_ROW)],
            conflicts: vec![
                ParamConflict {
                    table: "EquipParamWeapon",
                    row: 100,
                    field: Some("weight"),
                    prior: 9,
                    winner: 2,
                },
                ParamConflict {
                    table: "EquipParamWeapon",
                    row: 200,
                    field: Some("weight"),
                    prior: 9,
                    winner: 3,
                },
            ],
        })
    );
}

#[test]
fn merge_rejects_unverified_baseline_foreign_title_and_unknown_version() {
    let low = contributor(9, &[BELOW]);
    let high = contributor(2, &[ABOVE]);
    let changed = VanillaBasis {
        revision: [4; 32],
        ..BASIS
    };
    assert_eq!(
        plan_regulation_merge(BASIS, changed, &[], &[low, high]),
        Err(Refusal::BaselineChanged)
    );
    for (basis, reason) in [
        (
            VanillaBasis {
                game: Game::Nightreign,
                ..BASIS
            },
            Refusal::ForeignRegulation,
        ),
        (
            VanillaBasis {
                param_version: 11701000,
                ..BASIS
            },
            Refusal::UnverifiedRegulation,
        ),
        (
            VanillaBasis {
                schema: [8; 32],
                ..BASIS
            },
            Refusal::UnverifiedRegulation,
        ),
        (changed, Refusal::UnverifiedRegulation),
    ] {
        let decoy = RegulationSource { basis, ..high };
        assert_eq!(
            plan_regulation_merge(BASIS, BASIS, &[], &[low, decoy]),
            Err(reason)
        );
    }
    let old = VanillaBasis {
        param_version: 11240023,
        revision: [5; 32],
        ..BASIS
    };
    let from_old = RegulationSource { basis: old, ..low };
    assert_eq!(
        plan_regulation_merge(BASIS, BASIS, &[], &[from_old, high]),
        Err(Refusal::UnverifiedRegulation)
    );
    assert!(plan_regulation_merge(BASIS, BASIS, &[old], &[from_old, high]).is_ok());
}

#[test]
fn nightreign_regulation_is_an_override_not_an_er_merge_and_one_input_is_not_a_merge() {
    assert_eq!(
        classify_members(Game::Nightreign, &[rel("mod/regulation.bin")], None),
        Ok(vec![placement(0, MemberRole::Regulation, "regulation.bin")])
    );
    let night = VanillaBasis {
        game: Game::Nightreign,
        ..BASIS
    };
    assert_eq!(
        plan_regulation_merge(night, night, &[], &[]),
        Err(Refusal::UnsupportedMerge)
    );
    assert_eq!(
        plan_regulation_merge(BASIS, BASIS, &[], &[contributor(9, &[BELOW])]),
        Err(Refusal::TooFewContributors)
    );
}

#[test]
fn merge_treats_row_deletion_as_overlapping_cell_edits() {
    const DELETE: ParamDelta<'_> = ParamDelta {
        op: ParamOp::DeleteRow,
        ..BELOW
    };
    assert_eq!(
        plan_regulation_merge(
            BASIS,
            BASIS,
            &[],
            &[contributor(9, &[BELOW]), contributor(2, &[DELETE]),]
        ),
        Ok(MergePlan {
            basis: BASIS,
            edits: vec![(9, BELOW), (2, DELETE)],
            conflicts: vec![ParamConflict {
                table: "EquipParamWeapon",
                row: 100,
                field: Some("weight"),
                prior: 9,
                winner: 2,
            }],
        })
    );
}

const ACCOUNT: u64 = 76561199030416229;

fn absolute(path: &str) -> PathBuf {
    Path::new(if cfg!(windows) { "C:/" } else { "/" }).join(path)
}

#[test]
fn save_candidates_separate_steam_prefix_and_title_account_spelling() {
    let cases = [
        (
            Game::EldenRing,
            1245620,
            "EldenRing/76561199030416229/ER0000.sl2",
        ),
        (
            Game::Nightreign,
            2622380,
            "Nightreign/76561199030416229/NR0000.sl2",
        ),
        (
            Game::ArmoredCoreVi,
            1888160,
            "ArmoredCore6/76561199030416229/AC60000.sl2",
        ),
        (Game::Sekiro, 814380, "Sekiro/76561199030416229/S0000.sl2"),
        (
            Game::DarkSoulsIii,
            374320,
            "DarkSoulsIII/011000013fc93365/DS30000.sl2",
        ),
        (
            Game::DarkSoulsIi,
            236430,
            "DarkSoulsII/011000013fc93365/DARKSII0000.sl2",
        ),
        (
            Game::DarkSoulsIiScholar,
            335300,
            "DarkSoulsII/011000013fc93365/DS2SOFS0000.sl2",
        ),
    ];
    let roaming = absolute("bound/prefix/roaming");
    let unrelated = absolute("not/this/role");
    for (game, app, expected) in cases {
        let roots = UserRoots {
            runtime: SaveRuntime::SteamProton { app },
            roaming: Some(&roaming),
            documents: Some(&unrelated),
            account: Some(SaveAccount::SteamId64(ACCOUNT)),
        };
        assert_eq!(
            user_root_candidates(game, roots),
            vec![roaming.join(expected)],
            "{game:?}",
        );
        assert!(
            user_root_candidates(
                game,
                UserRoots {
                    runtime: SaveRuntime::SteamProton { app: 123 },
                    ..roots
                }
            )
            .is_empty()
        );
        for account in [None, Some(SaveAccount::SteamId64(1070150501))] {
            assert!(user_root_candidates(game, UserRoots { account, ..roots }).is_empty());
        }
        assert!(
            user_root_candidates(
                game,
                UserRoots {
                    roaming: Some(Path::new("relative")),
                    ..roots
                }
            )
            .is_empty()
        );
    }
}

#[test]
fn dark_souls_documents_candidates_do_not_guess_remastered_account() {
    let roaming = absolute("not/documents");
    let documents = absolute("known/documents");
    let ptde = UserRoots {
        runtime: SaveRuntime::WindowsSteam { app: 211420 },
        roaming: Some(&roaming),
        documents: Some(&documents),
        account: None,
    };
    assert_eq!(
        user_root_candidates(Game::DarkSoulsPtde, ptde),
        vec![documents.join("NBGI/DarkSouls/DRAKS0005.sl2")],
    );
    let remaster = UserRoots {
        runtime: SaveRuntime::WindowsSteam { app: 570940 },
        account: Some(SaveAccount::SteamId64(ACCOUNT)),
        ..ptde
    };
    assert!(user_root_candidates(Game::DarkSoulsRemastered, remaster).is_empty());
    let folder = rel("separately-bound");
    assert_eq!(
        user_root_candidates(
            Game::DarkSoulsRemastered,
            UserRoots {
                account: Some(SaveAccount::BoundDirectory(&folder)),
                ..remaster
            },
        ),
        vec![documents.join("NBGI/DARK SOULS REMASTERED/separately-bound/DRAKS0005.sl2")],
    );
    let nested = rel("sibling/other");
    assert!(
        user_root_candidates(
            Game::DarkSoulsRemastered,
            UserRoots {
                account: Some(SaveAccount::BoundDirectory(&nested)),
                ..remaster
            },
        )
        .is_empty()
    );
}

#[test]
fn title_policy_is_not_inherited_from_elden_ring() {
    for (game, app, short, routes, merge) in [
        (
            Game::EldenRing,
            1245620,
            Some("eldenring"),
            &[LoadRoute::Me3, LoadRoute::Me2][..],
            true,
        ),
        (
            Game::Nightreign,
            2622380,
            Some("nightreign"),
            &[LoadRoute::Me3][..],
            false,
        ),
        (
            Game::ArmoredCoreVi,
            1888160,
            Some("armoredcore6"),
            &[LoadRoute::Me3, LoadRoute::Me2][..],
            false,
        ),
        (
            Game::DarkSoulsIii,
            374320,
            Some("darksouls3"),
            &[LoadRoute::Me3, LoadRoute::Me2][..],
            false,
        ),
        (
            Game::Sekiro,
            814380,
            Some("sekiro"),
            &[LoadRoute::Me3][..],
            false,
        ),
        (
            Game::DarkSoulsIiScholar,
            335300,
            None,
            &[LoadRoute::Loose][..],
            false,
        ),
        (
            Game::DarkSoulsIi,
            236430,
            None,
            &[LoadRoute::Loose][..],
            false,
        ),
        (
            Game::DarkSoulsPtde,
            211420,
            None,
            &[LoadRoute::Loose][..],
            false,
        ),
        (
            Game::DarkSoulsRemastered,
            570940,
            None,
            &[LoadRoute::Loose][..],
            false,
        ),
    ] {
        let policy = title_policy(game);
        assert_eq!(
            (policy.app, policy.me3_game, policy.routes, policy.merge),
            (app, short, routes, merge),
            "{game:?}"
        );
    }
}

#[test]
fn captures_private_run_additions_inside_output_role_only() {
    let root = rel("mods/Camera");
    let scope = RunScope {
        profile: SCOPE,
        run: 5,
    };
    let old = rel("mods/Camera/config.ini");
    let changed_case = rel("mods/camera/CONFIG.ini");
    let new = rel("mods/Camera/new.log");
    let outside = rel("mods/CameraDecoy/new.log");
    let save = rel("EldenRing/ER0000.sl2");
    let before = [old];
    let after = [changed_case, new.clone(), outside, save];
    let from = RunInventory {
        scope,
        members: &before,
    };
    let to = RunInventory {
        scope,
        members: &after,
    };
    assert_eq!(
        plan_runtime_capture(scope, true, &root, from, to),
        Ok(vec![new])
    );
    assert_eq!(
        plan_runtime_capture(scope, false, &root, from, to),
        Err(Refusal::UnownedRun)
    );
    for decoy in [
        RunScope { run: 6, ..scope },
        RunScope {
            profile: ProfileScope {
                installation: 42,
                ..SCOPE
            },
            ..scope
        },
        RunScope {
            profile: ProfileScope {
                profile: 42,
                ..SCOPE
            },
            ..scope
        },
    ] {
        let other = RunInventory { scope: decoy, ..to };
        assert_eq!(
            plan_runtime_capture(scope, true, &root, from, other),
            Err(Refusal::UnownedRun)
        );
    }
}

#[test]
fn every_catalogue_title_uses_its_policy_route_and_identity() {
    for (key, app, behaviour) in [
        ("elden_ring", 1245620, "fromsoftware_me3"),
        ("nightreign", 2622380, "fromsoftware_me3"),
        ("armored_core_6", 1888160, "fromsoftware_me3"),
        ("dark_souls_3", 374320, "fromsoftware_me3"),
        ("sekiro", 814380, "fromsoftware_me3"),
        ("darksouls", 211420, "fromsoftware_loose"),
        ("dark_souls_2", 236430, "fromsoftware_loose"),
        ("dark_souls_2_sotfs", 335300, "fromsoftware_loose"),
        ("dark_souls_remastered", 570940, "fromsoftware_loose"),
    ] {
        let game = title(key).unwrap_or_else(|error| panic!("{key}: {error:?}"));
        assert_eq!(game.steam_app_id(), Some(app), "{key}: Steam app");
        assert_eq!(game.behaviour().tag(), behaviour, "{key}: behaviour");
        assert!(game_for_id(key).is_some(), "{key}: family identity");
    }
}

fn import_targets(key: &str, entries: &[&str]) -> (String, Vec<String>) {
    let game = title(key).unwrap();
    let entries: Vec<_> = entries.iter().map(|entry| rel(entry)).collect();
    let outcome = game
        .behaviour()
        .plan_import(&game.socket_meta(), &entries, None)
        .unwrap_or_else(|error| panic!("{key}: {error:?}"));
    (
        outcome.mapping.as_str().to_owned(),
        outcome
            .files
            .iter()
            .map(|file| file.target.as_str().to_owned())
            .collect(),
    )
}

#[test]
fn import_finds_a_shallow_package_root_routes_flat_binders_and_drops_clutter() {
    let (mapping, targets) = import_targets(
        "elden_ring",
        &[
            "Nexus-1234/MyMod/parts/a.partsbnd.dcx",
            "Nexus-1234/MyMod/chr/c1000.chrbnd.dcx",
            "Nexus-1234/MyMod/regulation.bin",
            "Nexus-1234/MyMod/README.txt",
            "bare.anibnd.dcx",
            "flat.partsbnd.dcx",
            "other.chrbnd.dcx",
        ],
    );
    assert_eq!(mapping, "family_layout");
    assert_eq!(
        targets,
        [
            "parts/a.partsbnd.dcx",
            "chr/c1000.chrbnd.dcx",
            "regulation.bin",
            "chr/bare.anibnd.dcx",
            "parts/flat.partsbnd.dcx",
            "chr/other.chrbnd.dcx",
        ]
    );

    let (mapping, targets) = import_targets("darksouls", &["mod/parts/a.partsbnd.dcx"]);
    assert_eq!(mapping, "family_layout");
    assert_eq!(targets, ["parts/a.partsbnd.dcx"]);
}

struct DeployFixture {
    _library: tempfile::TempDir,
    library: PathBuf,
    plan: marduk_games::behaviour::BehaviourDeployPlan,
}

fn plan_deploy(key: &str, order: &[u64], files: &[(&'static str, &'static str)]) -> DeployFixture {
    let library = tempfile::tempdir().unwrap();
    let library_path = library.path().to_path_buf();
    let rels: Vec<RelativePath> = files.iter().map(|(_, path)| rel(path)).collect();
    let inputs: Vec<DeployInputFile<'_>> = files
        .iter()
        .zip(&rels)
        .map(|((id, _), path)| DeployInputFile::new(id, path, path, None))
        .collect();
    let game = title(key).unwrap();
    let ctx = DeployContext {
        socket: game.socket_meta(),
        appmanifest_acf: None,
        loadorder_txt: None,
        placed_files: &inputs,
        pak_archives: &[],
        target_is_linux: true,
        mod_library: Some(&library_path),
        mod_order: order,
    };
    let plan = game
        .behaviour()
        .plan_deploy(&ctx)
        .unwrap_or_else(|error| panic!("{key}: {error:?}"));
    DeployFixture {
        _library: library,
        library: library_path,
        plan,
    }
}

fn me3_text(fixture: &DeployFixture) -> String {
    let write = fixture
        .plan
        .file_writes
        .iter()
        .find(|write| write.path.as_str() == "Game/marduk.me3")
        .unwrap_or_else(|| panic!("no me3 profile: {:?}", fixture.plan.file_writes));
    assert_eq!(write.root, RootRole::GameRoot);
    String::from_utf8(write.bytes.clone()).unwrap()
}

fn me3_paths(profile: &toml::Table, section: &str) -> Vec<PathBuf> {
    profile[section]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| PathBuf::from(entry["path"].as_str().unwrap()))
        .collect()
}

fn routes(fixture: &DeployFixture) -> Vec<(String, RootRole, String)> {
    fixture
        .plan
        .route_overrides
        .iter()
        .map(|(from, root, to)| (from.as_str().to_owned(), *root, to.as_str().to_owned()))
        .collect()
}

#[test]
fn eml_proxy_takes_dll_mods_while_assets_stay_absolute_me3_packages() {
    let fixture = plan_deploy(
        "elden_ring",
        &[10, 20, 30, 40],
        &[
            ("10", "chr/low.chrbnd.dcx"),
            ("20", "parts/high.partsbnd.dcx"),
            ("20", "mods/Extra.dll"),
            ("20", "mods/modengine2.dll"),
            ("30", "dinput8.dll"),
            ("30", "mod_loader_config.ini"),
            ("40", "mods/Camera.dll"),
            ("40", "mods/Camera/config.ini"),
        ],
    );
    let text = me3_text(&fixture);
    assert!(text.contains("profileVersion = \"v1\""), "{text}");
    assert!(text.contains("start_online = false"), "{text}");
    assert!(text.contains("disable_arxan = true"), "{text}");
    assert!(text.contains("mem_patch = false"), "{text}");
    assert!(
        text.contains("[[supports]]\ngame = \"eldenring\""),
        "{text}"
    );
    let profile = toml::from_str(&text).unwrap();
    assert_eq!(
        me3_paths(&profile, "packages"),
        [fixture.library.join("10"), fixture.library.join("20")],
        "lowest priority package first"
    );
    assert!(
        text.contains("load_after = [{ id = \"10\", optional = false }]"),
        "{text}"
    );
    assert!(!text.contains("[[natives]]"), "{text}");

    assert_eq!(
        routes(&fixture),
        vec![
            (
                "dinput8.dll".to_owned(),
                RootRole::GameRoot,
                "Game/dinput8.dll".to_owned()
            ),
            (
                "mod_loader_config.ini".to_owned(),
                RootRole::GameRoot,
                "Game/mod_loader_config.ini".to_owned()
            ),
            (
                "mods/Camera.dll".to_owned(),
                RootRole::GameRoot,
                "Game/mods/Camera.dll".to_owned()
            ),
            (
                "mods/Camera/config.ini".to_owned(),
                RootRole::GameRoot,
                "Game/mods/Camera/config.ini".to_owned()
            ),
        ]
    );
    let skipped: Vec<_> = fixture
        .plan
        .skipped_targets
        .iter()
        .map(|path| path.as_str())
        .collect();
    assert!(skipped.contains(&"chr/low.chrbnd.dcx"), "{skipped:?}");
    assert!(skipped.contains(&"parts/high.partsbnd.dcx"), "{skipped:?}");
    assert!(skipped.contains(&"mods/Extra.dll"), "{skipped:?}");
    assert!(skipped.contains(&"mods/modengine2.dll"), "{skipped:?}");
    assert!(!skipped.contains(&"dinput8.dll"), "{skipped:?}");
    assert!(!skipped.contains(&"mods/Camera.dll"), "{skipped:?}");
}

#[test]
fn without_a_proxy_native_dlls_are_absolute_me3_natives_in_priority_order() {
    let fixture = plan_deploy(
        "elden_ring",
        &[7, 9],
        &[
            ("7", "chr/low.chrbnd.dcx"),
            ("7", "mods/Low.dll"),
            ("9", "parts/high.partsbnd.dcx"),
            ("9", "mods/High.dll"),
            ("9", "mods/me3_mod_host.dll"),
        ],
    );
    let text = me3_text(&fixture);
    let profile = toml::from_str(&text).unwrap();
    assert_eq!(
        me3_paths(&profile, "natives"),
        [
            fixture.library.join("7").join("mods").join("Low.dll"),
            fixture.library.join("9").join("mods").join("High.dll"),
        ],
        "natives stay in priority order"
    );
    assert!(!text.contains("me3_mod_host.dll"), "{text}");
    assert!(
        text.contains("load_after = [{ id = \"7\", optional = false }]"),
        "{text}"
    );
    assert!(routes(&fixture).is_empty(), "{:?}", routes(&fixture));
    let skipped: Vec<_> = fixture
        .plan
        .skipped_targets
        .iter()
        .map(|path| path.as_str())
        .collect();
    assert!(skipped.contains(&"mods/Low.dll"), "{skipped:?}");
    assert!(skipped.contains(&"mods/High.dll"), "{skipped:?}");
    assert!(skipped.contains(&"mods/me3_mod_host.dll"), "{skipped:?}");
}

#[test]
fn dll_only_mods_without_eml_still_load_as_absolute_me3_natives() {
    let fixture = plan_deploy(
        "elden_ring",
        &[5],
        &[("5", "mods/Plugin.dll"), ("5", "mods/Plugin/config.ini")],
    );
    let text = me3_text(&fixture);
    let profile = toml::from_str(&text).unwrap();
    assert_eq!(
        me3_paths(&profile, "natives"),
        [fixture.library.join("5").join("mods").join("Plugin.dll")]
    );
    assert!(!text.contains("config.ini"), "{text}");
    assert!(routes(&fixture).is_empty(), "{:?}", routes(&fixture));
    let skipped: Vec<_> = fixture
        .plan
        .skipped_targets
        .iter()
        .map(|path| path.as_str())
        .collect();
    assert!(skipped.contains(&"mods/Plugin.dll"), "{skipped:?}");
}

#[test]
fn a_lone_proxy_dll_is_not_treated_as_the_eml_loader() {
    let fixture = plan_deploy(
        "elden_ring",
        &[1, 2],
        &[
            ("1", "dxgi.dll"),
            ("1", "ReShade.ini"),
            ("2", "mods/Plugin.dll"),
        ],
    );
    let text = me3_text(&fixture);
    assert!(!text.contains("dxgi.dll"), "{text}");
    let profile = toml::from_str(&text).unwrap();
    assert_eq!(
        me3_paths(&profile, "natives"),
        [fixture.library.join("2").join("mods").join("Plugin.dll")]
    );
    assert!(routes(&fixture).is_empty(), "{:?}", routes(&fixture));
    let skipped: Vec<_> = fixture
        .plan
        .skipped_targets
        .iter()
        .map(|path| path.as_str())
        .collect();
    assert!(skipped.contains(&"dxgi.dll"), "{skipped:?}");
    assert!(skipped.contains(&"mods/Plugin.dll"), "{skipped:?}");
}

#[test]
fn me3_profile_path_and_game_id_follow_each_title_layout() {
    for (key, path, game) in [
        ("elden_ring", "Game/marduk.me3", "eldenring"),
        ("nightreign", "Game/marduk.me3", "nightreign"),
        ("armored_core_6", "Game/marduk.me3", "armoredcore6"),
        ("dark_souls_3", "Game/marduk.me3", "darksouls3"),
        ("sekiro", "marduk.me3", "sekiro"),
    ] {
        let fixture = plan_deploy(key, &[1], &[("1", "parts/a.partsbnd.dcx")]);
        let write = fixture
            .plan
            .file_writes
            .iter()
            .find(|write| write.path.as_str() == path)
            .unwrap_or_else(|| panic!("{key}: {:?}", fixture.plan.file_writes));
        let text = String::from_utf8(write.bytes.clone()).unwrap();
        assert!(
            text.contains(&format!("game = \"{game}\"")),
            "{key}: {text}"
        );
    }
}

#[test]
fn loose_titles_keep_asset_deployment_and_write_no_profile() {
    for key in [
        "darksouls",
        "dark_souls_2",
        "dark_souls_2_sotfs",
        "dark_souls_remastered",
    ] {
        let fixture = plan_deploy(key, &[1], &[("1", "parts/a.partsbnd.dcx")]);
        assert!(fixture.plan.file_writes.is_empty(), "{key}");
        assert!(fixture.plan.route_overrides.is_empty(), "{key}");
        assert!(
            fixture.plan.skipped_targets.is_empty(),
            "{key}: {:?}",
            fixture.plan.skipped_targets
        );
    }
}
