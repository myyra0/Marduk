use marduk_core::targets::RelativePath;
use marduk_games::features::unity_bepinex::*;

fn p(value: &str) -> RelativePath {
    RelativePath::parse(value).unwrap()
}

fn paths(values: &[&str]) -> Vec<RelativePath> {
    values.iter().map(|value| p(value)).collect()
}

const SCOPE: ProfileScope = ProfileScope {
    installation: 7,
    profile: 10,
    revision: 3,
};

fn review(variant: &Variant) -> VariantReview<'_> {
    VariantReview {
        reviewed: variant,
        current: variant,
    }
}

fn valheim(runtime: Runtime) -> Variant {
    Variant {
        game: Game::Valheim,
        app: Some(892970),
        player: p(if runtime == Runtime::NativeLinux {
            "valheim.x86_64"
        } else {
            "valheim.exe"
        }),
        backend: UnityBackend::Mono,
        architecture: Architecture::X64,
        runtime,
        build: [1; 32],
        installation: SCOPE.installation,
    }
}

fn nivalis() -> Variant {
    Variant {
        game: Game::NivalisNights,
        app: Some(1488490),
        player: p("Nivalis Nights.exe"),
        backend: UnityBackend::Il2Cpp,
        ..valheim(Runtime::NativeWindows)
    }
}

fn assert_classified(
    game: Game,
    files: &[RelativePath],
    expected: &[(usize, MemberRole, Option<&str>)],
) {
    let actual = classify_members(game, files);
    assert_eq!(
        actual
            .iter()
            .map(|m| (
                m.member,
                m.role,
                m.destination.as_ref().map(RelativePath::as_str)
            ))
            .collect::<Vec<_>>(),
        expected,
    );
}

#[test]
fn package_roots_keep_explicit_roles_and_nested_companions() {
    let files = paths(&[
        "BepInExPack_Valheim/BEPINEX/PLUGINS/Weather/config/tuning.json",
        "BepInExPack_Valheim/BepInEx/Plugins/Weather/Weather.dll",
        "BepInExPack_Valheim/patchers/Weather/Preload.dll",
        "BepInExPack_Valheim/config/Weather.cfg",
        "BepInExPack_Valheim/BepInEx/core/BepInEx.dll",
        "BepInExPack_Valheim/start_game_bepinex.sh",
        "BepInExPack_Valheim/doorstop_libs/libdoorstop.so",
        "BepInExPack_Valheim/Plain.dll",
        "BepInExPack_Valheim/Old.mm.dll",
        "manifest.json",
        "icon.png",
        "README.md",
        "CHANGELOG.md",
    ]);
    use MemberRole::*;
    assert_classified(
        Game::Valheim,
        &files,
        &[
            (
                0,
                Plugin,
                Some("BepInEx/plugins/Weather/config/tuning.json"),
            ),
            (1, Plugin, Some("BepInEx/plugins/Weather/Weather.dll")),
            (2, Patcher, Some("BepInEx/patchers/Weather/Preload.dll")),
            (3, Config, Some("BepInEx/config/Weather.cfg")),
            (4, Core, Some("BepInEx/core/BepInEx.dll")),
            (5, Bootstrap, Some("start_game_bepinex.sh")),
            (6, Bootstrap, Some("doorstop_libs/libdoorstop.so")),
            (7, Plugin, Some("BepInEx/plugins/Plain.dll")),
            (8, MonoMod, Some("BepInEx/monomod/Old.mm.dll")),
            (9, Metadata, None),
            (10, Metadata, None),
            (11, Metadata, None),
            (12, Metadata, None),
        ],
    );
}

#[test]
fn nested_decoys_and_foreign_wrappers_are_not_active_payload() {
    let files = paths(&[
        "Optional/BepInEx/patchers/Opt.dll",
        "BepInExPack_Valheim/BepInEx/plugins/Pack.dll",
        "Optional/winhttp.dll",
        "QMods/Legacy.dll",
        "BepInEx/plugins/Skin/manifest.json",
    ]);
    use MemberRole::*;
    assert_classified(
        Game::LethalCompany,
        &files,
        &[
            (0, Unrouted, None),
            (1, Unrouted, None),
            (2, Unrouted, None),
            (3, Unrouted, None),
            (4, Plugin, Some("BepInEx/plugins/Skin/manifest.json")),
        ],
    );
}

#[test]
fn loader_version_marker_and_il2cpp_support_are_not_plugin_files() {
    use MemberRole::*;
    assert_classified(
        Game::NivalisNights,
        &paths(&[
            "BepInExPack/.doorstop_version",
            "BepInExPack/dotnet/coreclr.dll",
            "BepInExPack/BepInEx/core/BepInEx.Unity.IL2CPP.dll",
        ]),
        &[
            (0, Bootstrap, Some(".doorstop_version")),
            (1, BackendSupport, Some("dotnet/coreclr.dll")),
            (2, Core, Some("BepInEx/core/BepInEx.Unity.IL2CPP.dll")),
        ],
    );
}

#[test]
fn catalogue_policy_distinguishes_valheim_and_inscryption_native_packs() {
    let valheim = title_policy(Game::Valheim);
    assert_eq!(
        valheim.map(|p| (p.app, p.linux_player, p.extra_wrapper, p.native_wrappers)),
        Some((
            892970,
            Some("valheim.x86_64"),
            Some("BepInExPack_Valheim"),
            &["start_game_bepinex.sh", "run_bepinex.sh"][..]
        ))
    );
    assert_eq!(
        title_policy(Game::Inscryption).map(|p| (p.app, p.linux_player, p.extra_wrapper)),
        Some((
            1092790,
            Some("Inscryption.x86_64"),
            Some("BepInExPack_Inscryption")
        ))
    );
}

#[test]
fn variant_gate_accepts_the_reviewed_native_player_without_switching_depots() {
    let native = valheim(Runtime::NativeLinux);
    assert_eq!(gate_variant(review(&native)), Ok(()));
    let pe = Variant {
        player: p("valheim.exe"),
        ..native.clone()
    };
    assert_eq!(gate_variant(review(&pe)), Err(Refusal::WrongVariant));
}

#[test]
fn variant_gate_refuses_changed_install_build_and_execution_runtime() {
    let old = valheim(Runtime::NativeWindows);
    for current in [
        Variant {
            build: [2; 32],
            ..old.clone()
        },
        Variant {
            installation: 8,
            ..old.clone()
        },
        Variant {
            runtime: Runtime::SteamProton,
            ..old.clone()
        },
    ] {
        assert_eq!(
            gate_variant(VariantReview {
                reviewed: &old,
                current: &current
            }),
            Err(Refusal::StaleVariant)
        );
    }
}

#[test]
fn variant_gate_rejects_a_mono_nivalis_observation_even_if_self_consistent() {
    let mono = Variant {
        backend: UnityBackend::Mono,
        ..nivalis()
    };
    assert_eq!(gate_variant(review(&mono)), Err(Refusal::WrongVariant));
}

#[test]
fn bad_legacy_appid_and_subnautica_sibling_player_are_not_aliases() {
    let keeper = Variant {
        game: Game::GraveyardKeeper2,
        app: Some(4358690),
        player: p("GraveyardKeeper2.exe"),
        ..valheim(Runtime::NativeWindows)
    };
    for bad in [
        Variant {
            app: Some(1092790),
            ..keeper.clone()
        },
        Variant {
            game: Game::SubnauticaBelowZero,
            app: Some(848450),
            player: p("Subnautica.exe"),
            ..keeper.clone()
        },
    ] {
        assert_eq!(gate_variant(review(&bad)), Err(Refusal::WrongVariant));
    }
    assert_eq!(gate_variant(review(&keeper)), Ok(()));
}

struct LoaderFixture {
    release: &'static str,
    variant: Variant,
    distribution: Distribution,
    bootstrap: Bootstrap,
    entrypoint: RelativePath,
    coreclr: Option<RelativePath>,
    members: Vec<RelativePath>,
}

impl LoaderFixture {
    fn for_variant(variant: Variant) -> Self {
        let linux = variant.runtime == Runtime::NativeLinux;
        let il2cpp = variant.backend == UnityBackend::Il2Cpp;
        let (distribution, bootstrap, mut members) = if linux {
            (
                Distribution::Linux,
                Bootstrap::NativeWrapper {
                    wrapper: p("start_game_bepinex.sh"),
                    library: p("doorstop_libs/libdoorstop.so"),
                },
                paths(&["start_game_bepinex.sh", "doorstop_libs/libdoorstop.so"]),
            )
        } else {
            (
                Distribution::Windows,
                Bootstrap::WindowsProxy {
                    proxy: p("winhttp.dll"),
                    config: p("doorstop_config.ini"),
                },
                paths(&["winhttp.dll", "doorstop_config.ini"]),
            )
        };
        let (release, entrypoint, coreclr) = if il2cpp {
            (
                "6.0.0-be.fixture",
                p("BepInEx/core/BepInEx.Unity.IL2CPP.dll"),
                Some(p("dotnet/coreclr.dll")),
            )
        } else {
            ("5.4.fixture", p("BepInEx/core/BepInEx.Preloader.dll"), None)
        };
        members.push(entrypoint.clone());
        if let Some(coreclr) = &coreclr {
            members.push(coreclr.clone());
        }
        Self {
            release,
            variant,
            distribution,
            bootstrap,
            entrypoint,
            coreclr,
            members,
        }
    }

    fn request(&self) -> LoaderRequest<'_> {
        LoaderRequest {
            approved: LoaderRelease {
                name: self.release,
                artifact: [4; 32],
                game: self.variant.game,
                build: self.variant.build,
                backend: self.variant.backend,
                architecture: self.variant.architecture,
                distribution: self.distribution,
                bootstrap: &self.bootstrap,
                entrypoint: &self.entrypoint,
                coreclr: self.coreclr.as_ref(),
                members: &self.members,
            },
            observed: LoaderObservation {
                scope: SCOPE,
                release: self.release,
                artifact: [4; 32],
                members: &self.members,
                enabled: true,
                effective_target: Some(&self.entrypoint),
                effective_coreclr: self.coreclr.as_ref(),
                proton_proxy: if self.variant.runtime == Runtime::SteamProton {
                    Some(p("winhttp.dll"))
                } else {
                    None
                },
            },
        }
    }
}

#[test]
fn native_readiness_names_the_wrapper_and_exact_player() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeLinux));
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, loader.request()),
        Ok(LoaderIntent {
            scope: SCOPE,
            player: p("valheim.x86_64"),
            bootstrap: Bootstrap::NativeWrapper {
                wrapper: p("start_game_bepinex.sh"),
                library: p("doorstop_libs/libdoorstop.so")
            },
            entrypoint: p("BepInEx/core/BepInEx.Preloader.dll"),
        })
    );
}

#[test]
fn proton_requires_forwarding_for_the_reviewed_windows_proxy() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::SteamProton));
    for proxy in [None, Some(p("version.dll"))] {
        let mut request = loader.request();
        request.observed.proton_proxy = proxy;
        assert_eq!(
            loader_readiness(review(&loader.variant), SCOPE, request),
            Err(Refusal::BootstrapNotReady)
        );
    }
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, loader.request()),
        Ok(LoaderIntent {
            scope: SCOPE,
            player: p("valheim.exe"),
            bootstrap: Bootstrap::WindowsProxy {
                proxy: p("winhttp.dll"),
                config: p("doorstop_config.ini")
            },
            entrypoint: p("BepInEx/core/BepInEx.Preloader.dll"),
        })
    );
}

#[test]
fn loader_release_must_match_game_build_backend_architecture_and_distribution() {
    let loader = LoaderFixture::for_variant(nivalis());
    let approved = loader.request().approved;
    for approved in [
        LoaderRelease {
            backend: UnityBackend::Mono,
            ..approved
        },
        LoaderRelease {
            architecture: Architecture::X86,
            ..approved
        },
        LoaderRelease {
            build: [9; 32],
            ..approved
        },
        LoaderRelease {
            distribution: Distribution::Linux,
            ..approved
        },
    ] {
        let request = LoaderRequest {
            approved,
            ..loader.request()
        };
        assert_eq!(
            loader_readiness(review(&loader.variant), SCOPE, request),
            Err(Refusal::LoaderMismatch)
        );
    }
}

#[test]
fn il2cpp_needs_the_approved_coreclr_not_a_path_from_another_scope() {
    let loader = LoaderFixture::for_variant(nivalis());
    let wrong = p("Other/dotnet/coreclr.dll");
    for effective_coreclr in [None, Some(&wrong)] {
        let mut request = loader.request();
        request.observed.effective_coreclr = effective_coreclr;
        assert_eq!(
            loader_readiness(review(&loader.variant), SCOPE, request),
            Err(Refusal::BootstrapNotReady)
        );
    }
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, loader.request()),
        Ok(LoaderIntent {
            scope: SCOPE,
            player: p("Nivalis Nights.exe"),
            bootstrap: Bootstrap::WindowsProxy {
                proxy: p("winhttp.dll"),
                config: p("doorstop_config.ini")
            },
            entrypoint: p("BepInEx/core/BepInEx.Unity.IL2CPP.dll"),
        })
    );
}

#[test]
fn bootstrap_marker_alone_is_not_a_loader() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let marker = paths(&["winhttp.dll"]);
    let mut request = loader.request();
    request.observed.members = &marker;
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::LoaderIncomplete)
    );
    let mut request = loader.request();
    request.observed.members = &marker;
    request.approved.members = &marker;
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::LoaderIncomplete)
    );
}

#[test]
fn duplicate_member_does_not_replace_a_reviewed_loader_component() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let mut files = loader.members.clone();
    files[1] = p("winhttp.dll");
    let mut request = loader.request();
    request.observed.members = &files;
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::LoaderIncomplete)
    );
}

#[test]
fn a_loader_member_set_cannot_contain_an_extra_native_component() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let mut files = loader.members.clone();
    files.push(p("version.dll"));
    let mut request = loader.request();
    request.observed.members = &files;
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::LoaderIncomplete)
    );
}

#[test]
fn disabled_doorstop_and_same_basename_outside_the_bepinex_root_refuse() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let wrong = p("Other/core/BepInEx.Preloader.dll");
    let mut request = loader.request();
    request.observed.enabled = false;
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::BootstrapNotReady)
    );
    let mut request = loader.request();
    request.observed.effective_target = Some(&wrong);
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::BootstrapNotReady)
    );
}

#[test]
fn loader_evidence_is_local_to_the_install_profile_revision_and_artifact() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    for scope in [
        ProfileScope {
            installation: 8,
            ..SCOPE
        },
        ProfileScope {
            profile: 11,
            ..SCOPE
        },
        ProfileScope {
            revision: 4,
            ..SCOPE
        },
    ] {
        let mut request = loader.request();
        request.observed.scope = scope;
        assert_eq!(
            loader_readiness(review(&loader.variant), SCOPE, request),
            Err(Refusal::WrongScope)
        );
    }
    let mut request = loader.request();
    let other_install = ProfileScope {
        installation: 8,
        ..SCOPE
    };
    request.observed.scope = other_install;
    assert_eq!(
        loader_readiness(review(&loader.variant), other_install, request),
        Err(Refusal::WrongScope)
    );
    let mut request = loader.request();
    request.observed.artifact = [5; 32];
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::ArtifactChanged)
    );
    let mut request = loader.request();
    request.observed.release = "5.4.other";
    assert_eq!(
        loader_readiness(review(&loader.variant), SCOPE, request),
        Err(Refusal::LoaderMismatch)
    );
}

fn ror2() -> Variant {
    Variant {
        game: Game::RiskOfRain2,
        app: Some(632360),
        player: p("Risk of Rain 2.exe"),
        ..valheim(Runtime::NativeWindows)
    }
}

const RISK_PACK: PackageId<'_> = PackageId {
    namespace: "RiskofThunder",
    name: "RoR2BepInExPack",
};

#[test]
fn install_plan_namespaces_plugins_not_config_patchers_or_monomod() {
    let files = paths(&[
        "plugins/Newtonsoft.Json.dll",
        "BepInEx/plugins/Addon/resources/lang.json",
        "BepInEx/patchers/Init.dll",
        "config/Weather.cfg",
        "Old.mm.dll",
        "manifest.json",
    ]);
    use PlacementTarget::*;
    assert_eq!(
        plan_install(
            review(&ror2()),
            SCOPE,
            SCOPE,
            PackageKind::Thunderstore(RISK_PACK),
            &files,
        ),
        Ok(InstallPlan {
            scope: SCOPE,
            files: vec![
                place(
                    0,
                    ProfileView,
                    "BepInEx/plugins/RiskofThunder-RoR2BepInExPack/Newtonsoft.Json.dll"
                ),
                place(
                    1,
                    ProfileView,
                    "BepInEx/plugins/RiskofThunder-RoR2BepInExPack/Addon/resources/lang.json"
                ),
                place(2, ProfileView, "BepInEx/patchers/Init.dll"),
                place(3, PrivateConfigSeed, "BepInEx/config/Weather.cfg"),
                place(4, ProfileView, "BepInEx/monomod/Old.mm.dll"),
            ]
        })
    );
}

fn place(member: usize, target: PlacementTarget, destination: &str) -> Placement {
    Placement {
        member,
        target,
        destination: p(destination),
    }
}

#[test]
fn stale_profile_and_install_do_not_receive_a_sibling_config_seed() {
    let files = paths(&["config/Weather.cfg"]);
    let variant = valheim(Runtime::NativeLinux);
    for current in [
        ProfileScope {
            profile: 11,
            ..SCOPE
        },
        ProfileScope {
            revision: 4,
            ..SCOPE
        },
        ProfileScope {
            installation: 8,
            ..SCOPE
        },
    ] {
        assert_eq!(
            plan_install(
                review(&variant),
                SCOPE,
                current,
                PackageKind::LocalMod,
                &files
            ),
            Err(Refusal::WrongScope)
        );
    }
    let other_install = ProfileScope {
        installation: 8,
        ..SCOPE
    };
    assert_eq!(
        plan_install(
            review(&variant),
            other_install,
            other_install,
            PackageKind::LocalMod,
            &files,
        ),
        Err(Refusal::WrongScope)
    );
}

#[test]
fn ordinary_mod_cannot_publish_bootstrap_core_or_backend_payload() {
    let variant = valheim(Runtime::NativeWindows);
    for file in [
        "BepInEx/core/Core.dll",
        "winhttp.dll",
        "doorstop_config.ini",
        "dotnet/coreclr.dll",
    ] {
        assert_eq!(
            plan_install(
                review(&variant),
                SCOPE,
                SCOPE,
                PackageKind::Thunderstore(RISK_PACK),
                &paths(&[file]),
            ),
            Err(Refusal::ProtectedMember)
        );
    }
}

#[test]
fn loader_install_uses_only_the_reviewed_payload_in_the_selected_profile() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let mut files = paths(&[
        "BepInExPack_Valheim/winhttp.dll",
        "BepInExPack_Valheim/doorstop_config.ini",
        "BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll",
        "manifest.json",
    ]);
    let plan = |files: &[RelativePath]| {
        plan_install(
            review(&loader.variant),
            SCOPE,
            SCOPE,
            PackageKind::Loader {
                approved: loader.request().approved,
                artifact: [4; 32],
            },
            files,
        )
    };
    use PlacementTarget::ProfileView;
    assert_eq!(
        plan(&files),
        Ok(InstallPlan {
            scope: SCOPE,
            files: vec![
                place(0, ProfileView, "winhttp.dll"),
                place(1, ProfileView, "doorstop_config.ini"),
                place(2, ProfileView, "BepInEx/core/BepInEx.Preloader.dll"),
            ]
        })
    );
    assert_eq!(plan(&files[..2]), Err(Refusal::LoaderIncomplete));
    files.push(p("BepInExPack_Valheim/BepInEx/core/NotReviewed.dll"));
    assert_eq!(plan(&files), Err(Refusal::ProtectedMember));
    assert_eq!(
        plan_install(
            review(&loader.variant),
            SCOPE,
            SCOPE,
            PackageKind::Loader {
                approved: loader.request().approved,
                artifact: [5; 32]
            },
            &files[..4],
        ),
        Err(Refusal::ArtifactChanged)
    );
}

#[test]
fn loader_install_refuses_a_release_reviewed_for_another_variant() {
    let loader = LoaderFixture::for_variant(valheim(Runtime::NativeWindows));
    let files = paths(&[
        "BepInExPack_Valheim/winhttp.dll",
        "BepInExPack_Valheim/doorstop_config.ini",
        "BepInExPack_Valheim/BepInEx/core/BepInEx.Preloader.dll",
    ]);
    let approved = loader.request().approved;
    for approved in [
        LoaderRelease {
            backend: UnityBackend::Il2Cpp,
            ..approved
        },
        LoaderRelease {
            build: [9; 32],
            ..approved
        },
        LoaderRelease {
            distribution: Distribution::Linux,
            ..approved
        },
    ] {
        assert_eq!(
            plan_install(
                review(&loader.variant),
                SCOPE,
                SCOPE,
                PackageKind::Loader {
                    approved,
                    artifact: approved.artifact,
                },
                &files,
            ),
            Err(Refusal::LoaderMismatch)
        );
    }
}

#[test]
fn plan_refuses_portable_aliases_and_file_ancestor_collisions_in_one_package() {
    let variant = valheim(Runtime::NativeWindows);
    for files in [
        paths(&["BepInEx/plugins/Addon.dll", "plugins/addon.DLL"]),
        paths(&["BepInEx/plugins/Folder", "plugins/folder/Addon.dll"]),
    ] {
        assert_eq!(
            plan_install(
                review(&variant),
                SCOPE,
                SCOPE,
                PackageKind::LocalMod,
                &files
            ),
            Err(Refusal::PathCollision)
        );
    }
}

#[test]
fn local_config_only_archive_targets_the_private_view_without_a_loader_install() {
    let variant = valheim(Runtime::NativeLinux);
    assert_eq!(
        plan_install(
            review(&variant),
            SCOPE,
            SCOPE,
            PackageKind::LocalMod,
            &paths(&["config/Mod/Defaults.cfg"]),
        ),
        Ok(InstallPlan {
            scope: SCOPE,
            files: vec![place(
                0,
                PlacementTarget::PrivateConfigSeed,
                "BepInEx/config/Mod/Defaults.cfg"
            )],
        })
    );
}

#[test]
fn unclassified_companions_and_unsafe_namespaces_do_not_gain_placement() {
    let variant = ror2();
    assert_eq!(
        plan_install(
            review(&variant),
            SCOPE,
            SCOPE,
            PackageKind::LocalMod,
            &paths(&["Plugin.dll", "Optional/Other.dll"]),
        ),
        Err(Refusal::UnroutedMember)
    );
    for invalid in ["../Spoof", "Team-Nested", "Team:ads"] {
        assert_eq!(
            plan_install(
                review(&variant),
                SCOPE,
                SCOPE,
                PackageKind::Thunderstore(PackageId {
                    namespace: invalid,
                    name: RISK_PACK.name
                }),
                &paths(&["Plugin.dll"]),
            ),
            Err(Refusal::InvalidPackageId)
        );
    }
}

const REQUIRED: PackagePin<'_> = PackagePin {
    id: RISK_PACK,
    version: "1.50.1",
};

fn selected(package: PackagePin<'_>, enabled: bool) -> SelectedPackage<'_> {
    SelectedPackage { package, enabled }
}

#[test]
fn dependencies_are_exact_enabled_local_package_pins_not_runtime_guids() {
    let different = PackagePin {
        version: "1.51.0",
        ..REQUIRED
    };
    let unrelated = PackagePin {
        id: PackageId {
            namespace: "Other",
            ..RISK_PACK
        },
        ..REQUIRED
    };
    assert_eq!(
        check_local_dependencies(
            SCOPE,
            SCOPE,
            &[REQUIRED],
            &[selected(REQUIRED, false), selected(unrelated, true)]
        ),
        Ok(vec![DependencyIssue::Missing(REQUIRED)])
    );
    assert_eq!(
        check_local_dependencies(SCOPE, SCOPE, &[REQUIRED], &[selected(different, true)]),
        Ok(vec![DependencyIssue::VersionMismatch {
            required: REQUIRED,
            selected: "1.51.0"
        }])
    );
    assert_eq!(
        check_local_dependencies(SCOPE, SCOPE, &[REQUIRED], &[selected(REQUIRED, true)]),
        Ok(vec![])
    );
}

#[test]
fn dependency_check_refuses_foreign_profile_and_does_not_choose_a_conflicting_pin() {
    let other_version = PackagePin {
        version: "1.51.0",
        ..REQUIRED
    };
    let sibling = ProfileScope {
        profile: 11,
        ..SCOPE
    };
    assert_eq!(
        check_local_dependencies(SCOPE, sibling, &[REQUIRED], &[selected(REQUIRED, true)]),
        Err(Refusal::WrongScope)
    );
    assert_eq!(
        check_local_dependencies(
            SCOPE,
            SCOPE,
            &[REQUIRED],
            &[selected(REQUIRED, true), selected(other_version, true)],
        ),
        Ok(vec![DependencyIssue::Conflict(RISK_PACK)])
    );
    assert_eq!(
        check_local_dependencies(
            SCOPE,
            SCOPE,
            &[REQUIRED, other_version],
            &[selected(REQUIRED, true)],
        ),
        Ok(vec![DependencyIssue::Conflict(RISK_PACK)])
    );
}

fn root(anchor: UserAnchor, relative: &str) -> UserRootCandidate {
    UserRootCandidate {
        anchor,
        relative: p(relative),
    }
}

#[test]
fn valheim_native_proton_and_steam_account_roots_are_not_interchangeable() {
    let native = valheim(Runtime::NativeLinux);
    let proton = valheim(Runtime::SteamProton);
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&native))),
        Ok(vec![
            root(UserAnchor::NativeXdgConfig, "unity3d/IronGate/Valheim"),
            root(UserAnchor::SteamAccount, "892970"),
        ])
    );
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&proton))),
        Ok(vec![
            root(UserAnchor::ProtonLocalLow(892970), "IronGate/Valheim"),
            root(UserAnchor::SteamAccount, "892970"),
        ])
    );
}

#[test]
fn risk_of_rain_uses_account_userdata_and_lethal_company_uses_local_low() {
    let ror2 = ror2();
    let lethal = Variant {
        game: Game::LethalCompany,
        app: Some(1966720),
        player: p("Lethal Company.exe"),
        ..ror2.clone()
    };
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&ror2))),
        Ok(vec![root(
            UserAnchor::SteamAccount,
            "632360/remote/UserProfiles"
        )])
    );
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&lethal))),
        Ok(vec![root(
            UserAnchor::WindowsLocalLow,
            "ZeekerssRBLX/Lethal Company"
        )])
    );
    let manual = Variant { app: None, ..ror2 };
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&manual))),
        Ok(vec![])
    );
}

#[test]
fn subnautica_steam_save_root_is_install_relative_not_a_bepinex_config() {
    let below_zero = Variant {
        game: Game::SubnauticaBelowZero,
        app: Some(848450),
        player: p("SubnauticaZero.exe"),
        ..valheim(Runtime::SteamProton)
    };
    assert_eq!(
        user_root_candidates(UserRootContext::BepInEx(review(&below_zero))),
        Ok(vec![root(UserAnchor::Install, "SNAppData/SavedGames")])
    );
}

#[test]
fn daggerfall_unity_portable_saves_use_the_player_root_without_a_loader() {
    use UserRootContext::DaggerfallUnity;
    assert_eq!(
        user_root_candidates(DaggerfallUnity {
            runtime: Runtime::NativeLinux,
            portable: true
        }),
        Ok(vec![root(UserAnchor::Install, "PortableAppdata/Saves")])
    );
    assert_eq!(
        user_root_candidates(DaggerfallUnity {
            runtime: Runtime::NativeLinux,
            portable: false
        }),
        Ok(vec![root(
            UserAnchor::NativeXdgConfig,
            "unity3d/Daggerfall Workshop/Daggerfall Unity/Saves"
        )])
    );
    assert_eq!(
        user_root_candidates(DaggerfallUnity {
            runtime: Runtime::NativeWindows,
            portable: false
        }),
        Ok(vec![root(
            UserAnchor::WindowsLocalLow,
            "Daggerfall Workshop/Daggerfall Unity/Saves"
        )])
    );
}

#[test]
fn config_capture_proposes_owned_additions_not_preexisting_input_or_runtime_noise() {
    let run = RunScope {
        profile: SCOPE,
        run: 19,
    };
    let before = paths(&["BepInEx/config/existing.cfg", "BepInEx/config/gone.cfg"]);
    let after = paths(&[
        "BepInEx/config/Existing.cfg",
        "BepInEx/config/BrandNew.cfg",
        "BepInEx/config-backup/NotConfig.cfg",
        "BepInEx/plugins/Addon/generated.cfg",
        "BepInEx/cache/cache.bin",
        "BepInEx/interop/generated.dll",
        "BepInEx/LogOutput.log",
        "saves/save.dat",
    ]);
    let inventory = |members| RunInventory {
        run,
        owned: true,
        members,
    };
    assert_eq!(
        plan_config_capture(run, inventory(&before), inventory(&after)),
        Ok(paths(&["BepInEx/config/BrandNew.cfg"]))
    );
}

#[test]
fn config_capture_refuses_unowned_and_cross_run_inventory() {
    let run = RunScope {
        profile: SCOPE,
        run: 19,
    };
    let other = RunScope { run: 20, ..run };
    let files = paths(&["BepInEx/config/BrandNew.cfg"]);
    let before = RunInventory {
        run,
        owned: true,
        members: &[],
    };
    for (after, expected) in [
        (
            RunInventory {
                run: other,
                owned: true,
                members: &files,
            },
            Refusal::WrongScope,
        ),
        (
            RunInventory {
                run,
                owned: false,
                members: &files,
            },
            Refusal::UnownedOutput,
        ),
    ] {
        assert_eq!(plan_config_capture(run, before, after), Err(expected));
    }
}

#[test]
fn bepinex_plug_ignores_metadata_and_strips_game_and_generic_wrappers() {
    use marduk_games::behaviour::{SocketMeta, lookup_behaviour};
    use marduk_games::features::layout::LayoutMapping;
    use marduk_games::titles::title;

    let plug = lookup_behaviour("bepinex").unwrap();

    let valheim_socket = title("Valheim").unwrap().socket_meta();
    let entries = paths(&[
        "BepInExPack_Valheim/BepInEx/core/BepInEx.dll",
        "BepInExPack_Valheim/start_game_bepinex.sh",
        "BepInExPack_Valheim/winhttp.dll",
        "README.md",
        "CHANGELOG.MD",
        "icon.png",
        "manifest.json",
        "LocalizationExample.zip",
        "HOW_TO_READ.TXT",
        "changelog_v1.txt",
        "steam_appid.txt",
        "LICENSE",
        "license-mit.txt",
    ]);
    let out = plug.plan_import(&valheim_socket, &entries, None).unwrap();
    assert_eq!(out.mapping, LayoutMapping::Wrapper);
    assert_eq!(out.ignored, (3..13).collect::<Vec<_>>());
    assert_eq!(
        out.files
            .iter()
            .map(|f| (f.source, f.target.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (0, "BepInEx/core/BepInEx.dll"),
            (1, "start_game_bepinex.sh"),
            (2, "winhttp.dll"),
        ]
    );

    for (id, wrapper) in [
        ("inscryption", "BepInExPack_Inscryption"),
        ("v_rising", "BepInExPack_V_Rising"),
        ("peak", "BepInExPack_Peak"),
    ] {
        let socket = title(id).unwrap().socket_meta();
        let entries = paths(&[
            &format!("{wrapper}/BepInEx/plugins/Mod.dll"),
            &format!("{wrapper}/winhttp.dll"),
        ]);
        let out = plug.plan_import(&socket, &entries, None).unwrap();
        assert_eq!(out.mapping, LayoutMapping::Wrapper, "{id}");
        assert_eq!(
            out.files
                .iter()
                .map(|f| f.target.as_str())
                .collect::<Vec<_>>(),
            vec!["BepInEx/plugins/Mod.dll", "winhttp.dll"],
            "{id}"
        );
    }

    // Foreign pack wrapper without BepInEx/ inside is not stripped for another title.
    let lethal = title("Lethal_Company").unwrap().socket_meta();
    let foreign = paths(&["BepInExPack_Valheim/Plain.dll"]);
    let foreign_out = plug.plan_import(&lethal, &foreign, None).unwrap();
    assert_eq!(foreign_out.mapping, LayoutMapping::None);
    assert_eq!(
        foreign_out.files[0].target.as_str(),
        "BepInExPack_Valheim/Plain.dll"
    );

    // Generic BepInExPack + plugins/ retargeting + auto-strip outer folder around BepInEx/.
    let packed_plugins = paths(&["BepInExPack/plugins/AuthorMod/Mod.dll", "manifest.json"]);
    let packed_out = plug.plan_import(&lethal, &packed_plugins, None).unwrap();
    assert_eq!(packed_out.mapping, LayoutMapping::FamilyLayout);
    assert_eq!(packed_out.ignored, vec![1]);
    assert_eq!(
        packed_out.files[0].target.as_str(),
        "BepInEx/plugins/AuthorMod/Mod.dll"
    );

    let outer = SocketMeta {
        id: "Valheim",
        ..valheim_socket
    };
    let auto = paths(&["SomeAuthor-Mod-1.0/BepInEx/patchers/Pre.dll"]);
    let auto_out = plug.plan_import(&outer, &auto, None).unwrap();
    assert_eq!(auto_out.mapping, LayoutMapping::Wrapper);
    assert_eq!(
        auto_out.files[0].target.as_str(),
        "BepInEx/patchers/Pre.dll"
    );
}

#[test]
fn bepinex_plug_plan_deploy_routes_loaders_lanes_tobey_and_thunderstore_namespaces() {
    use marduk_core::targets::RootRole;
    use marduk_games::behaviour::{DeployContext, DeployInputFile, lookup_behaviour};
    use marduk_games::titles::title;

    let plug = lookup_behaviour("bepinex").unwrap();
    let socket = title("Valheim").unwrap().socket_meta();

    let paths_in = paths(&[
        "winhttp.dll",
        "run_bepinex.sh",
        "start_game_bepinex.sh",
        "doorstop_config.ini",
        ".doorstop_version",
        "qmods/SubMod/mod.json",
        "doorstop_libs/libdoorstop.so",
        "dotnet/coreclr.dll",
        "core/BepInEx.dll",
        "config/Mod.cfg",
        "patchers/Preload.dll",
        "monomod/Hook.mm.dll",
        "Legacy.mm.dll",
        "Tobey/BepInEx/Helper.dll",
        "CoolMod.dll",
        "Nested/Companion.json",
        "BepInEx/plugins/Author-Existing/Already.dll",
        "UnsafeMod.dll",
        "SlashMod.dll",
    ]);

    let placed = vec![
        DeployInputFile::new("pack", &paths_in[0], &paths_in[0], None),
        DeployInputFile::new("pack", &paths_in[1], &paths_in[1], None),
        DeployInputFile::new("pack", &paths_in[2], &paths_in[2], None),
        DeployInputFile::new("pack", &paths_in[3], &paths_in[3], None),
        DeployInputFile::new("pack", &paths_in[4], &paths_in[4], None),
        DeployInputFile::new("qmod", &paths_in[5], &paths_in[5], None),
        DeployInputFile::new("pack", &paths_in[6], &paths_in[6], None),
        DeployInputFile::new("pack", &paths_in[7], &paths_in[7], None),
        DeployInputFile::new("core", &paths_in[8], &paths_in[8], None),
        DeployInputFile::new("cfg", &paths_in[9], &paths_in[9], None),
        DeployInputFile::new("pat", &paths_in[10], &paths_in[10], None),
        DeployInputFile::new("mm1", &paths_in[11], &paths_in[11], None),
        DeployInputFile::new("mm2", &paths_in[12], &paths_in[12], None),
        DeployInputFile::new("tobey", &paths_in[13], &paths_in[13], None),
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("ts1", &paths_in[14], &paths_in[14], None)
        },
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("ts1", &paths_in[15], &paths_in[15], None)
        },
        DeployInputFile {
            package_id: Some("Author-Existing"),
            ..DeployInputFile::new("ts2", &paths_in[16], &paths_in[16], None)
        },
        DeployInputFile {
            package_id: Some("../evil"),
            ..DeployInputFile::new("bad1", &paths_in[17], &paths_in[17], None)
        },
        DeployInputFile {
            package_id: Some("a/b"),
            ..DeployInputFile::new("bad2", &paths_in[18], &paths_in[18], None)
        },
    ];

    let ctx = DeployContext {
        socket,
        appmanifest_acf: None,
        loadorder_txt: None,
        placed_files: &placed,
        pak_archives: &[],
        target_is_linux: false,
        mod_library: None,
        mod_order: &[],
    };
    let plan = plug.plan_deploy(&ctx).unwrap();

    let actual_routes: Vec<(&str, RootRole, &str)> = plan
        .route_overrides
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), *role, dest.as_str()))
        .collect();

    assert_eq!(
        actual_routes,
        vec![
            ("winhttp.dll", RootRole::GameRoot, "winhttp.dll"),
            ("run_bepinex.sh", RootRole::GameRoot, "run_bepinex.sh"),
            (
                "start_game_bepinex.sh",
                RootRole::GameRoot,
                "start_game_bepinex.sh"
            ),
            (
                "doorstop_config.ini",
                RootRole::GameRoot,
                "doorstop_config.ini"
            ),
            (".doorstop_version", RootRole::GameRoot, ".doorstop_version"),
            (
                "qmods/SubMod/mod.json",
                RootRole::GameRoot,
                "qmods/SubMod/mod.json"
            ),
            (
                "doorstop_libs/libdoorstop.so",
                RootRole::GameRoot,
                "doorstop_libs/libdoorstop.so"
            ),
            (
                "dotnet/coreclr.dll",
                RootRole::GameRoot,
                "dotnet/coreclr.dll"
            ),
            (
                "core/BepInEx.dll",
                RootRole::Data,
                "BepInEx/core/BepInEx.dll"
            ),
            ("config/Mod.cfg", RootRole::Data, "BepInEx/config/Mod.cfg"),
            (
                "patchers/Preload.dll",
                RootRole::Data,
                "BepInEx/patchers/Preload.dll"
            ),
            (
                "monomod/Hook.mm.dll",
                RootRole::Data,
                "BepInEx/monomod/Hook.mm.dll"
            ),
            (
                "Legacy.mm.dll",
                RootRole::Data,
                "BepInEx/monomod/Legacy.mm.dll"
            ),
            (
                "Tobey/BepInEx/Helper.dll",
                RootRole::Data,
                "BepInEx/plugins/Tobey/BepInEx/Helper.dll"
            ),
            (
                "CoolMod.dll",
                RootRole::Data,
                "BepInEx/plugins/Author-Mod/CoolMod.dll"
            ),
            (
                "Nested/Companion.json",
                RootRole::Data,
                "BepInEx/plugins/Author-Mod/Nested/Companion.json"
            ),
            // Author-Existing already prefixes Already.dll -> no double-nesting, no route change needed.
            // Unsafe package IDs fall back to un-namespaced BepInEx/plugins/<file>.
            (
                "UnsafeMod.dll",
                RootRole::Data,
                "BepInEx/plugins/UnsafeMod.dll"
            ),
            (
                "SlashMod.dll",
                RootRole::Data,
                "BepInEx/plugins/SlashMod.dll"
            ),
        ]
    );
    assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
    assert!(plan.warnings.iter().any(|w| w.contains("../evil")));
    assert!(plan.warnings.iter().any(|w| w.contains("a/b")));

    // Additional edge cases: BepInEx/plugins/<file> namespacing, core/Tobey immunity to package_id,
    // non-lane BepInEx/Translation passthrough, case canonicalization, and empty vs unsafe IDs.
    let edge_paths = paths(&[
        "BepInEx/plugins/Simple.dll",
        "BepInEx/CORE/BepInEx.dll",
        "BepInEx/plugins/Tobey/Sub.dll",
        "BepInEx/Translation/en/text.txt",
        "QMods/MyQMod/mod.json",
        "WINHTTP.DLL",
        "EmptyPkg.dll",
        "SpacePkg.dll",
        "BackslashPkg.dll",
        "DotDotPkg.dll",
    ]);
    let edge_placed = vec![
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("p1", &edge_paths[0], &edge_paths[0], None)
        },
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("p2", &edge_paths[1], &edge_paths[1], None)
        },
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("p3", &edge_paths[2], &edge_paths[2], None)
        },
        DeployInputFile {
            package_id: Some("Author-Mod"),
            ..DeployInputFile::new("p4", &edge_paths[3], &edge_paths[3], None)
        },
        DeployInputFile::new("q1", &edge_paths[4], &edge_paths[4], None),
        DeployInputFile::new("w1", &edge_paths[5], &edge_paths[5], None),
        DeployInputFile {
            package_id: Some("   "),
            ..DeployInputFile::new("e1", &edge_paths[6], &edge_paths[6], None)
        },
        DeployInputFile {
            package_id: Some("bad id"),
            ..DeployInputFile::new("s1", &edge_paths[7], &edge_paths[7], None)
        },
        DeployInputFile {
            package_id: Some("a\\b"),
            ..DeployInputFile::new("b1", &edge_paths[8], &edge_paths[8], None)
        },
        DeployInputFile {
            package_id: Some(".."),
            ..DeployInputFile::new("d1", &edge_paths[9], &edge_paths[9], None)
        },
    ];
    let edge_plan = plug
        .plan_deploy(&DeployContext {
            socket,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &edge_placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();
    let edge_routes: Vec<(&str, RootRole, &str)> = edge_plan
        .route_overrides
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), *role, dest.as_str()))
        .collect();
    assert_eq!(
        edge_routes,
        vec![
            (
                "BepInEx/plugins/Simple.dll",
                RootRole::Data,
                "BepInEx/plugins/Author-Mod/Simple.dll"
            ),
            (
                "BepInEx/CORE/BepInEx.dll",
                RootRole::Data,
                "BepInEx/core/BepInEx.dll"
            ),
            (
                "QMods/MyQMod/mod.json",
                RootRole::GameRoot,
                "qmods/MyQMod/mod.json"
            ),
            ("WINHTTP.DLL", RootRole::GameRoot, "WINHTTP.DLL"),
            (
                "EmptyPkg.dll",
                RootRole::Data,
                "BepInEx/plugins/EmptyPkg.dll"
            ),
            (
                "SpacePkg.dll",
                RootRole::Data,
                "BepInEx/plugins/SpacePkg.dll"
            ),
            (
                "BackslashPkg.dll",
                RootRole::Data,
                "BepInEx/plugins/BackslashPkg.dll"
            ),
            (
                "DotDotPkg.dll",
                RootRole::Data,
                "BepInEx/plugins/DotDotPkg.dll"
            ),
        ]
    );
    assert_eq!(edge_plan.warnings.len(), 3, "{:?}", edge_plan.warnings);
}

#[test]
fn bepinex_capabilities_expose_dll_overrides_and_native_launch_wrappers() {
    use marduk_games::behaviour::lookup_behaviour;
    use marduk_games::titles::title;

    let plug = lookup_behaviour("bepinex").unwrap();
    let valheim = title("Valheim").unwrap().socket_meta();
    let lethal = title("Lethal_Company").unwrap().socket_meta();

    let valheim_caps =
        plug.capabilities(&valheim, &mut |s| Box::leak(s.to_owned().into_boxed_str()));
    let lethal_caps = plug.capabilities(&lethal, &mut |s| Box::leak(s.to_owned().into_boxed_str()));

    assert_eq!(
        valheim_caps.wine_dll_overrides,
        &[("winhttp", "native,builtin"), ("version", "native,builtin")]
    );
    assert_eq!(
        lethal_caps.wine_dll_overrides,
        &[("winhttp", "native,builtin"), ("version", "native,builtin")]
    );
    assert_eq!(
        valheim_caps.native_launch_wrappers,
        &["start_game_bepinex.sh", "run_bepinex.sh"]
    );
    assert_eq!(
        lethal_caps.native_launch_wrappers,
        &["run_bepinex.sh", "start_game_bepinex.sh"]
    );
}
