use std::path::PathBuf;

use marduk_core::targets::RelativePath;
use marduk_games::features::unreal::*;

const UE_CONFIG: &[&str] = &["Engine.ini", "Game.ini", "GameUserSettings.ini"];

const REBIRTH_LOADER: LoaderPolicy = LoaderPolicy {
    release: LoaderRelease::V4,
    proxy: ProxyLayout::Nested,
    settings: true,
    mod_root: "Binaries/Win64/ue4ss/Mods",
    controls: true,
    blueprint_subdirs: true,
};
const PALWORLD_LOADER: LoaderPolicy = LoaderPolicy {
    proxy: ProxyLayout::Flat,
    ..REBIRTH_LOADER
};
const OBLIVION_LOADER: LoaderPolicy = LoaderPolicy {
    blueprint_subdirs: false,
    ..REBIRTH_LOADER
};
const HOGWARTS_LOADER: LoaderPolicy = LoaderPolicy {
    release: LoaderRelease::V3,
    mod_root: "Binaries/Win64/Mods",
    blueprint_subdirs: false,
    ..REBIRTH_LOADER
};

const REBIRTH_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "End/Binaries/Win64/ff7rebirth_.exe",
    flavor: Flavor::Ue4,
    store: Store::Steam,
    revision: [1; 32],
};
const PALWORLD_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "Pal/Binaries/Win64/Palworld-Win64-Shipping.exe",
    flavor: Flavor::Ue5,
    store: Store::Steam,
    revision: [2; 32],
};
const OBLIVION_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "OblivionRemastered/Binaries/Win64/OblivionRemastered-Win64-Shipping.exe",
    flavor: Flavor::Ue5,
    store: Store::Steam,
    revision: [3; 32],
};
const HOGWARTS_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "Phoenix/Binaries/Win64/HogwartsLegacy.exe",
    flavor: Flavor::Ue4,
    store: Store::Steam,
    revision: [4; 32],
};
const STALKER_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "Stalker2/Binaries/Win64/Stalker2-Win64-Shipping.exe",
    flavor: Flavor::Ue5,
    store: Store::Steam,
    revision: [5; 32],
};
const VOICES_VARIANT: VariantPolicy = VariantPolicy {
    shipping: "WindowsNoEditor/VotV/Binaries/Win64/VotV-Win64-Shipping.exe",
    flavor: Flavor::Ue5,
    store: Store::Standalone,
    revision: [6; 32],
};

const REBIRTH: TitlePolicy = TitlePolicy {
    project: "End",
    variant: REBIRTH_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: Some("Content/Paks/LogicMods"),
    mods_root: Some("Binaries/Win64/ue4ss/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: Some("My Games/FINAL FANTASY VII REBIRTH/Saved/Config/WindowsNoEditor"),
        local_config: None,
        saves: Some(SaveDepot::Documents(
            "My Games/FINAL FANTASY VII REBIRTH/Steam/<account>",
        )),
    },
    loader: REBIRTH_LOADER,
    loader_marker: "End/Binaries/Win64/ue4ss/UE4SS.dll",
    ordinal_paks: false,
};

const PALWORLD: TitlePolicy = TitlePolicy {
    project: "Pal",
    variant: PALWORLD_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: Some("Content/Paks/LogicMods"),
    mods_root: Some("Binaries/Win64/ue4ss/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: Some("Pal/Saved/Config/Windows"),
        saves: Some(SaveDepot::Local("Pal/Saved/SaveGames/<account>")),
    },
    loader: PALWORLD_LOADER,
    loader_marker: "Pal/Binaries/Win64/dwmapi.dll",
    ordinal_paks: false,
};

const OBLIVION: TitlePolicy = TitlePolicy {
    project: "OblivionRemastered",
    variant: OBLIVION_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: Some("Content/Paks/LogicMods"),
    mods_root: Some("Binaries/Win64/ue4ss/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: Some("My Games/Oblivion Remastered/Saved/Config/WindowsNoEditor"),
        local_config: None,
        saves: Some(SaveDepot::Documents(
            "My Games/Oblivion Remastered/Saved/SaveGames",
        )),
    },
    loader: OBLIVION_LOADER,
    loader_marker: "OblivionRemastered/Binaries/Win64/ue4ss/UE4SS.dll",
    ordinal_paks: false,
};

const HOGWARTS: TitlePolicy = TitlePolicy {
    project: "Phoenix",
    variant: HOGWARTS_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: Some("Content/Paks/LogicMods"),
    mods_root: Some("Binaries/Win64/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: Some("Hogwarts Legacy/Saved/Config/WindowsNoEditor"),
        saves: Some(SaveDepot::Local(
            "Hogwarts Legacy/Saved/SaveGames/<account>",
        )),
    },
    loader: HOGWARTS_LOADER,
    loader_marker: "Phoenix/Binaries/Win64/Mods/mods.txt",
    ordinal_paks: false,
};

const STALKER: TitlePolicy = TitlePolicy {
    project: "Stalker2",
    variant: STALKER_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: None,
    mods_root: Some("Binaries/Win64/ue4ss/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: Some("Stalker2/Saved/Config/WinGDK"),
        saves: None,
    },
    loader: LoaderPolicy {
        proxy: ProxyLayout::None,
        blueprint_subdirs: false,
        ..REBIRTH_LOADER
    },
    loader_marker: "Stalker2/Binaries/Win64/ue4ss/UE4SS.dll",
    ordinal_paks: false,
};

const VOICES: TitlePolicy = TitlePolicy {
    project: "WindowsNoEditor/VotV",
    variant: VOICES_VARIANT,
    pak_root: Some("Content/Paks/~mods"),
    blueprint_root: Some("Content/Paks/LogicMods"),
    mods_root: Some("Binaries/Win64/Mods"),
    config_files: UE_CONFIG,
    user_roots: UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: Some("VotV/Saved/Config/WindowsNoEditor"),
        saves: Some(SaveDepot::Local("VotV/Saved/SaveGames")),
    },
    loader: HOGWARTS_LOADER,
    loader_marker: "WindowsNoEditor/VotV/Binaries/Win64/dwmapi.dll",
    ordinal_paks: false,
};

fn rel(path: &str) -> RelativePath {
    RelativePath::parse(path).expect("portable fixture path")
}

/// An absolute root for the host running the test, since the same tests run on Windows.
fn native(unix: &str, windows: &str) -> PathBuf {
    PathBuf::from(if cfg!(windows) { windows } else { unix })
}

fn library_root() -> PathBuf {
    native("/library/Game", r"C:\library\Game")
}

fn project_root() -> PathBuf {
    library_root().join("GameProject")
}

fn documents_root() -> PathBuf {
    native("/home/player/Documents", r"C:\Users\player\Documents")
}

fn local_app_data_root() -> PathBuf {
    native(
        "/home/player/LocalAppData",
        r"C:\Users\player\AppData\Local",
    )
}

fn saved_games_root() -> PathBuf {
    native("/home/player/Saved Games", r"C:\Users\player\Saved Games")
}

fn member(source: &str, role: MemberRole) -> ClassifiedMember {
    ClassifiedMember {
        source: rel(source),
        role,
    }
}

fn package(policy: &TitlePolicy, entries: &[&str]) -> ClassifiedPackage {
    let paths: Vec<RelativePath> = entries.iter().map(|path| rel(path)).collect();
    classify_package(policy, None, &paths).expect("classifiable fixture")
}

#[test]
fn classifies_payloads_loaders_config_and_key_material_by_role() {
    use MemberRole::*;
    let cases = [
        ("Content/Paks/~mods/Skin.pak", Some(Pak)),
        ("Content/Paks/~mods/Skin.sig", Some(PakSignature)),
        ("Content/Paks/~mods/Skin.utoc", Some(IoStoreIndex)),
        ("Content/Paks/~mods/Skin.ucas", Some(IoStorePayload)),
        (
            "Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak",
            Some(LogicPak),
        ),
        (
            "Content/Paks/LogicMods/HideArmor_P/Content/Paks/HideArmor_P.umap",
            Some(BlueprintAsset),
        ),
        ("MyMod/Scripts/main.lua", Some(Ue4ssScript)),
        ("MyMod/dlls/main.dll", Some(Ue4ssDll)),
        ("Binaries/Win64/dwmapi.dll", Some(LoaderProxy)),
        ("Binaries/Win64/ue4ss/UE4SS.dll", Some(LoaderRuntime)),
        (
            "Binaries/Win64/ue4ss/UE4SS-settings.ini",
            Some(LoaderSettings),
        ),
        ("Binaries/Win64/Mods/mods.txt", Some(ControlList)),
        ("MyMod/enabled.txt", Some(EnabledMarker)),
        ("Content/GameContents/Movie/intro.emov", Some(Movie)),
        ("Mods/Foo/Foo.uplugin", Some(PluginDescriptor)),
        ("Engine.ini", Some(ConfigIni)),
        ("Crypto.json", Some(KeyMaterial)),
        ("Cards/AES.key", Some(KeyMaterial)),
        ("README.md", None),
        ("run.exe", None),
    ];
    for (source, role) in cases {
        assert_eq!(
            classify_member(&PALWORLD, None, &rel(source)),
            role.map(|role| member(source, role)),
            "{source}"
        );
    }
    assert_eq!(
        classify_member(
            &PALWORLD,
            Some(&rel("Download/Chosen")),
            &rel("Download/Other/Skin.pak")
        ),
        None
    );
    assert_eq!(
        classify_member(&PALWORLD, None, &rel("CONTENT/PAKS/~MODS/SKIN.PAK")),
        Some(member("CONTENT/PAKS/~MODS/SKIN.PAK", Pak))
    );
}

#[test]
fn keeps_pak_and_iostore_companions_in_complete_same_stem_units() {
    let got = package(
        &PALWORLD,
        &[
            "Content/Paks/~mods/Skin.pak",
            "Content/Paks/~mods/Skin.sig",
            "Content/Paks/~mods/Pack.utoc",
            "Content/Paks/~mods/Pack.ucas",
        ],
    );
    assert_eq!(got.intent, PackageIntent::Pak);
    assert_eq!(
        got.units,
        vec![
            PackageUnit {
                directory: Some(rel("Content/Paks/~mods")),
                stem: "Skin".to_owned(),
                files: vec![
                    member("Content/Paks/~mods/Skin.pak", MemberRole::Pak),
                    member("Content/Paks/~mods/Skin.sig", MemberRole::PakSignature),
                ],
            },
            PackageUnit {
                directory: Some(rel("Content/Paks/~mods")),
                stem: "Pack".to_owned(),
                files: vec![
                    member("Content/Paks/~mods/Pack.utoc", MemberRole::IoStoreIndex),
                    member("Content/Paks/~mods/Pack.ucas", MemberRole::IoStorePayload),
                ],
            },
        ]
    );

    for (entries, refusal) in [
        (
            vec![
                "Content/Paks/~mods/Skin.pak",
                "Content/Paks/~mods/Skin.utoc",
            ],
            Refusal::MixedUnit,
        ),
        (
            vec!["Content/Paks/~mods/Skin.utoc"],
            Refusal::IncompleteUnit,
        ),
        (
            vec!["Content/Paks/~mods/Skin.ucas"],
            Refusal::IncompleteUnit,
        ),
        (vec!["Content/Paks/~mods/Skin.sig"], Refusal::IncompleteUnit),
        (
            vec!["Content/Paks/~mods/Skin.pak", "Content/Paks/~mods/skin.PAK"],
            Refusal::AmbiguousUnit,
        ),
        (vec![], Refusal::NoPackageUnit),
    ] {
        let paths: Vec<RelativePath> = entries.iter().map(|path| rel(path)).collect();
        assert_eq!(
            classify_package(&PALWORLD, None, &paths),
            Err(refusal),
            "{entries:?}"
        );
    }
}

#[test]
fn separates_loader_bootstrap_ue4ss_blueprint_and_config_packages() {
    let loader = package(
        &PALWORLD,
        &[
            "Binaries/Win64/dwmapi.dll",
            "Binaries/Win64/ue4ss/UE4SS.dll",
            "Binaries/Win64/ue4ss/UE4SS-settings.ini",
            "Binaries/Win64/ue4ss/Mods/mods.txt",
        ],
    );
    assert_eq!(loader.intent, PackageIntent::Loader);
    assert!(loader.units.is_empty());

    let script = package(&PALWORLD, &["MyMod/Scripts/main.lua", "MyMod/enabled.txt"]);
    assert_eq!(script.intent, PackageIntent::Ue4ss);
    assert_eq!(script.members[1].role, MemberRole::EnabledMarker);

    let blueprint = package(
        &PALWORLD,
        &["Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak"],
    );
    assert_eq!(blueprint.intent, PackageIntent::Blueprint);

    let config = package(&PALWORLD, &["Engine.ini"]);
    assert_eq!(config.intent, PackageIntent::Config);

    let key = package(&PALWORLD, &["Crypto.json"]);
    assert_eq!(key.intent, PackageIntent::Key);
    assert_eq!(
        classify_package(
            &PALWORLD,
            None,
            &[rel("Crypto.json"), rel("Content/Paks/~mods/Skin.pak")]
        ),
        Err(Refusal::KeyPackage)
    );

    assert_eq!(
        classify_package(&PALWORLD, None, &[rel("README.md")]),
        Err(Refusal::NoPackageUnit)
    );
}

fn shipping(path: &str, flavor: Flavor, store: Store, revision: [u8; 32]) -> ShippingBinary {
    ShippingBinary {
        relative_exe: rel(path),
        flavor,
        store,
        revision,
    }
}

#[test]
fn variant_gate_binds_exact_shipping_binary_store_flavor_and_revision() {
    let good = shipping(
        "Pal/Binaries/Win64/Palworld-Win64-Shipping.exe",
        Flavor::Ue5,
        Store::Steam,
        [2; 32],
    );
    assert_eq!(gate_variant(&PALWORLD, Some(&good)), Ok(()));
    assert_eq!(
        gate_variant(
            &PALWORLD,
            Some(&ShippingBinary {
                flavor: Flavor::Ue4,
                ..good.clone()
            })
        ),
        Err(Refusal::WrongFlavor)
    );
    assert_eq!(
        gate_variant(
            &PALWORLD,
            Some(&ShippingBinary {
                store: Store::Microsoft,
                ..good.clone()
            })
        ),
        Err(Refusal::WrongStore)
    );
    assert_eq!(
        gate_variant(
            &PALWORLD,
            Some(&ShippingBinary {
                revision: [9; 32],
                ..good.clone()
            })
        ),
        Err(Refusal::WrongRevision)
    );
    assert_eq!(
        gate_variant(
            &PALWORLD,
            Some(&ShippingBinary {
                relative_exe: rel("Pal/Binaries/WinGDK/Palworld-WinGDK-Shipping.exe"),
                ..good.clone()
            })
        ),
        Err(Refusal::WrongShipping)
    );
    assert_eq!(
        gate_variant(&PALWORLD, None),
        Err(Refusal::NoShippingBinary)
    );
}

fn evidence(policy: &TitlePolicy) -> LoaderEvidence {
    let prefix = match policy.project {
        "End" => "End",
        "Pal" => "Pal",
        "OblivionRemastered" => "OblivionRemastered",
        "Phoenix" => "Phoenix",
        "Stalker2" => "Stalker2",
        _ => "WindowsNoEditor/VotV",
    };
    LoaderEvidence {
        release: policy.loader.release,
        binary_revision: policy.variant.revision,
        proxy: Some(rel(&format!("{prefix}/Binaries/Win64/dwmapi.dll"))),
        runtime: Some(rel(&format!("{prefix}/Binaries/Win64/ue4ss/UE4SS.dll"))),
        settings: Some(rel(&format!(
            "{prefix}/Binaries/Win64/ue4ss/UE4SS-settings.ini"
        ))),
        mod_root: Some(rel(&format!("{prefix}/{}", policy.loader.mod_root))),
        controls: Some(rel(&format!(
            "{prefix}/{}/mods.txt",
            policy.loader.mod_root
        ))),
        script: None,
        native: None,
        blueprint: None,
    }
}

#[test]
fn nested_loader_requires_proxy_runtime_settings_and_owned_mod_root() {
    let good = evidence(&REBIRTH);
    let readiness = gate_loader(&REBIRTH, LoaderIntent::Bootstrap, Some(&good))
        .expect("complete nested bootstrap");
    assert_eq!(readiness.runtime, rel("End/Binaries/Win64/ue4ss/UE4SS.dll"));
    assert_eq!(readiness.mod_root, rel("End/Binaries/Win64/ue4ss/Mods"));
    assert!(!readiness.blueprint);

    assert_eq!(
        gate_loader(
            &REBIRTH,
            LoaderIntent::Bootstrap,
            Some(&LoaderEvidence {
                runtime: None,
                ..good.clone()
            })
        ),
        Err(Refusal::MissingRuntime)
    );
    assert_eq!(
        gate_loader(
            &REBIRTH,
            LoaderIntent::Bootstrap,
            Some(&LoaderEvidence {
                settings: None,
                ..good.clone()
            })
        ),
        Err(Refusal::MissingSettings)
    );
    assert_eq!(
        gate_loader(
            &REBIRTH,
            LoaderIntent::Bootstrap,
            Some(&LoaderEvidence {
                proxy: None,
                ..good.clone()
            })
        ),
        Err(Refusal::MissingProxy)
    );
    assert_eq!(
        gate_loader(&REBIRTH, LoaderIntent::Bootstrap, None),
        Err(Refusal::MissingRuntime)
    );
}

#[test]
fn loader_gate_refuses_unknown_release_unexpected_proxy_and_wrong_variant() {
    let good = evidence(&REBIRTH);
    assert_eq!(
        gate_loader(
            &REBIRTH,
            LoaderIntent::Bootstrap,
            Some(&LoaderEvidence {
                release: LoaderRelease::V3,
                ..good.clone()
            })
        ),
        Err(Refusal::UnknownRelease)
    );
    assert_eq!(
        gate_loader(
            &REBIRTH,
            LoaderIntent::Bootstrap,
            Some(&LoaderEvidence {
                binary_revision: [9; 32],
                ..good.clone()
            })
        ),
        Err(Refusal::WrongRevision)
    );
    assert_eq!(
        gate_loader(&STALKER, LoaderIntent::Bootstrap, Some(&evidence(&STALKER))),
        Err(Refusal::UnsupportedProxy)
    );
}

#[test]
fn script_and_native_mods_need_loader_controls_mod_root_and_payload() {
    let mut good = evidence(&PALWORLD);
    good.script = Some(rel("Pal/Binaries/Win64/ue4ss/Mods/MyMod/Scripts/main.lua"));
    assert_eq!(
        gate_loader(&PALWORLD, LoaderIntent::Script, Some(&good)).map(|r| r.controls),
        Ok(Some(rel("Pal/Binaries/Win64/ue4ss/Mods/mods.txt")))
    );
    assert_eq!(
        gate_loader(
            &PALWORLD,
            LoaderIntent::Script,
            Some(&LoaderEvidence {
                script: None,
                ..good.clone()
            })
        ),
        Err(Refusal::MissingScript)
    );
    assert_eq!(
        gate_loader(
            &PALWORLD,
            LoaderIntent::Script,
            Some(&LoaderEvidence {
                mod_root: Some(rel("Pal/Binaries/Win64/Mods")),
                ..good.clone()
            })
        ),
        Err(Refusal::MissingModRoot)
    );
    assert_eq!(
        gate_loader(
            &PALWORLD,
            LoaderIntent::Script,
            Some(&LoaderEvidence {
                controls: None,
                ..good.clone()
            })
        ),
        Err(Refusal::MissingControls)
    );

    let mut native = good.clone();
    native.script = None;
    native.native = Some(rel("Pal/Binaries/Win64/ue4ss/Mods/MyMod/dlls/main.dll"));
    assert!(gate_loader(&PALWORLD, LoaderIntent::Native, Some(&native)).is_ok());
    assert_eq!(
        gate_loader(
            &PALWORLD,
            LoaderIntent::Native,
            Some(&LoaderEvidence {
                native: None,
                ..native
            })
        ),
        Err(Refusal::MissingNative)
    );
}

#[test]
fn blueprint_gate_needs_enabled_matching_actor_and_reviewed_release_layout() {
    let mut good = evidence(&HOGWARTS);
    good.blueprint = Some(BlueprintEvidence {
        enabled: true,
        actor_matches: true,
        nested: false,
    });
    let readiness = gate_loader(&HOGWARTS, LoaderIntent::Blueprint, Some(&good))
        .expect("enabled blueprint loader");
    assert!(readiness.blueprint);
    assert_eq!(
        gate_loader(
            &HOGWARTS,
            LoaderIntent::Blueprint,
            Some(&LoaderEvidence {
                blueprint: Some(BlueprintEvidence {
                    enabled: false,
                    ..good.blueprint.clone().unwrap()
                }),
                ..good.clone()
            })
        ),
        Err(Refusal::BlueprintNotEnabled)
    );
    assert_eq!(
        gate_loader(
            &HOGWARTS,
            LoaderIntent::Blueprint,
            Some(&LoaderEvidence {
                blueprint: Some(BlueprintEvidence {
                    actor_matches: false,
                    ..good.blueprint.clone().unwrap()
                }),
                ..good.clone()
            })
        ),
        Err(Refusal::BlueprintMismatch)
    );
    assert_eq!(
        gate_loader(
            &HOGWARTS,
            LoaderIntent::Blueprint,
            Some(&LoaderEvidence {
                blueprint: Some(BlueprintEvidence {
                    nested: true,
                    ..good.blueprint.clone().unwrap()
                }),
                ..good.clone()
            })
        ),
        Err(Refusal::UnsupportedBlueprintLayout)
    );
    assert_eq!(
        gate_loader(
            &HOGWARTS,
            LoaderIntent::Blueprint,
            Some(&LoaderEvidence {
                release: LoaderRelease::V2,
                ..good.clone()
            })
        ),
        Err(Refusal::UnknownRelease)
    );
    assert_eq!(
        gate_loader(
            &HOGWARTS,
            LoaderIntent::Blueprint,
            Some(&LoaderEvidence {
                blueprint: None,
                ..good
            })
        ),
        Err(Refusal::MissingBlueprint)
    );
}

fn roots() -> InstallRoots {
    InstallRoots {
        install: library_root(),
        project: Some(project_root()),
        documents: Some(documents_root()),
        local_app_data: Some(local_app_data_root()),
        saved_games: Some(saved_games_root()),
        account: Some("42".into()),
    }
}

#[test]
fn user_roots_keep_project_documents_local_and_account_save_depots_apart() {
    let got = user_root_candidates(&REBIRTH.user_roots, &roots()).expect("documents roots");
    assert_eq!(
        got.documents_config,
        Some(
            documents_root()
                .join("My Games/FINAL FANTASY VII REBIRTH/Saved/Config/WindowsNoEditor")
        )
    );
    assert_eq!(
        got.saves,
        Some(documents_root().join("My Games/FINAL FANTASY VII REBIRTH/Steam/42"))
    );
    assert_eq!(got.local_config, None);

    let pal = user_root_candidates(&PALWORLD.user_roots, &roots()).expect("local roots");
    assert_eq!(
        pal.local_config,
        Some(local_app_data_root().join("Pal/Saved/Config/Windows"))
    );
    assert_eq!(
        pal.saves,
        Some(local_app_data_root().join("Pal/Saved/SaveGames/42"))
    );

    let hog = user_root_candidates(&HOGWARTS.user_roots, &roots()).expect("local roots");
    assert_eq!(
        hog.saves,
        Some(local_app_data_root().join("Hogwarts Legacy/Saved/SaveGames/42"))
    );

    let voices = user_root_candidates(&VOICES.user_roots, &roots()).expect("local roots");
    assert_eq!(
        voices.saves,
        Some(local_app_data_root().join("VotV/Saved/SaveGames"))
    );
}

#[test]
fn user_roots_refuse_missing_anchors_and_unaccounted_placeholders() {
    let no_account = InstallRoots {
        account: None,
        ..roots()
    };
    assert_eq!(
        user_root_candidates(&PALWORLD.user_roots, &no_account),
        Err(Refusal::MissingAccount)
    );
    assert_eq!(
        user_root_candidates(
            &REBIRTH.user_roots,
            &InstallRoots {
                documents: None,
                ..roots()
            }
        ),
        Err(Refusal::MissingDocuments)
    );
    let no_local = InstallRoots {
        local_app_data: None,
        ..roots()
    };
    assert_eq!(
        user_root_candidates(&PALWORLD.user_roots, &no_local),
        Err(Refusal::MissingLocalAppData)
    );
    let wgs = UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: None,
        saves: Some(SaveDepot::MicrosoftWgs(
            "BethesdaSoftworks.ProjectAltar_3275kfvn8vcwc",
        )),
    };
    assert_eq!(
        user_root_candidates(&wgs, &roots()).unwrap().saves,
        Some(
            local_app_data_root()
                .join("Packages/BethesdaSoftworks.ProjectAltar_3275kfvn8vcwc/SystemAppData/wgs/42")
        )
    );
    let stalker = user_root_candidates(&STALKER.user_roots, &roots()).unwrap();
    assert_eq!(
        stalker.local_config,
        Some(local_app_data_root().join("Stalker2/Saved/Config/WinGDK"))
    );
    assert_eq!(stalker.saves, None);
}

#[test]
fn plan_preserves_low_to_high_packages_and_authored_pak_names() {
    let low = package(&REBIRTH, &["Content/Paks/~mods/Zeta_P.pak"]);
    let high = package(&REBIRTH, &["Content/Paks/~mods/Alpha_P.pak"]);
    let plan = plan_install(&REBIRTH, &roots(), &[low.clone(), high.clone()], None)
        .expect("distinct pak names");
    assert_eq!(
        plan.files,
        vec![
            PlannedFile {
                package: 0,
                root: PlanRoot::Project,
                destination: project_root().join("Content/Paks/~mods/Zeta_P.pak"),
                source: rel("Content/Paks/~mods/Zeta_P.pak"),
                role: MemberRole::Pak,
            },
            PlannedFile {
                package: 1,
                root: PlanRoot::Project,
                destination: project_root().join("Content/Paks/~mods/Alpha_P.pak"),
                source: rel("Content/Paks/~mods/Alpha_P.pak"),
                role: MemberRole::Pak,
            },
        ]
    );

    let ordinal = TitlePolicy {
        ordinal_paks: true,
        ..REBIRTH
    };
    let plan = plan_install(&ordinal, &roots(), &[low, high], None).expect("opted-in ordering");
    assert_eq!(
        plan.files
            .iter()
            .map(|file| file.destination.clone())
            .collect::<Vec<_>>(),
        vec![
            project_root().join("Content/Paks/~mods/000/Zeta_P.pak"),
            project_root().join("Content/Paks/~mods/001/Alpha_P.pak"),
        ]
    );
}

#[test]
fn duplicate_pak_names_refuse_without_a_ranked_route() {
    let one = package(&REBIRTH, &["Content/Paks/~mods/Skin.pak"]);
    let two = package(&OBLIVION, &["Content/Paks/~mods/Skin.pak"]);
    assert_eq!(
        plan_install(&REBIRTH, &roots(), &[one.clone(), two.clone()], None),
        Err(Refusal::AmbiguousDestination)
    );
    let ordinal = TitlePolicy {
        ordinal_paks: true,
        ..REBIRTH
    };
    let plan = plan_install(&ordinal, &roots(), &[one, two], None).expect("ranked routes");
    assert_ne!(plan.files[0].destination, plan.files[1].destination);
}

#[test]
fn pak_signatures_and_iostore_companions_plan_as_whole_units() {
    let got = package(
        &PALWORLD,
        &[
            "Content/Paks/~mods/Skin_P.pak",
            "Content/Paks/~mods/Skin_P.sig",
            "Content/Paks/~mods/Pack.utoc",
            "Content/Paks/~mods/Pack.ucas",
        ],
    );
    let plan = plan_install(&PALWORLD, &roots(), &[got], None).expect("pak units");
    assert_eq!(
        plan.files
            .iter()
            .map(|file| (file.destination.clone(), file.role))
            .collect::<Vec<_>>(),
        vec![
            (
                project_root().join("Content/Paks/~mods/Skin_P.pak"),
                MemberRole::Pak
            ),
            (
                project_root().join("Content/Paks/~mods/Skin_P.sig"),
                MemberRole::PakSignature
            ),
            (
                project_root().join("Content/Paks/~mods/Pack.utoc"),
                MemberRole::IoStoreIndex
            ),
            (
                project_root().join("Content/Paks/~mods/Pack.ucas"),
                MemberRole::IoStorePayload
            ),
        ]
    );
}

#[test]
fn blueprint_and_ue4ss_packages_take_their_selected_roots_not_tilde_mods_or_binaries() {
    let blueprint = package(
        &HOGWARTS,
        &[
            "Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak",
            "Content/Paks/LogicMods/HideArmor_P/Content/Paks/HideArmor_P.umap",
        ],
    );
    let script = package(&HOGWARTS, &["MyMod/Scripts/main.lua", "MyMod/enabled.txt"]);
    let mut loader = evidence(&HOGWARTS);
    loader.blueprint = Some(BlueprintEvidence {
        enabled: true,
        actor_matches: true,
        nested: false,
    });
    let readiness = gate_loader(&HOGWARTS, LoaderIntent::Blueprint, Some(&loader))
        .expect("ready blueprint loader");
    assert!(readiness.blueprint);
    let plan = plan_install(&HOGWARTS, &roots(), &[blueprint, script], Some(&loader))
        .expect("blueprint and script routes");
    assert_eq!(
        plan.files
            .iter()
            .map(|file| (file.destination.clone(), file.role))
            .collect::<Vec<_>>(),
        vec![
            (
                project_root().join("Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak"),
                MemberRole::LogicPak
            ),
            (
                project_root()
                    .join("Content/Paks/LogicMods/HideArmor_P/Content/Paks/HideArmor_P.umap"),
                MemberRole::BlueprintAsset
            ),
            (
                project_root().join("Binaries/Win64/Mods/MyMod/Scripts/main.lua"),
                MemberRole::Ue4ssScript
            ),
            (
                project_root().join("Binaries/Win64/Mods/MyMod/enabled.txt"),
                MemberRole::EnabledMarker
            ),
        ]
    );
}

#[test]
fn flat_ue4ss_root_is_title_policy_not_a_second_default() {
    let voices = package(&VOICES, &["MyMod/Scripts/main.lua"]);
    let hogwarts = package(&HOGWARTS, &["MyMod/Scripts/main.lua"]);
    for (policy, root) in [
        (&VOICES, "WindowsNoEditor/VotV/Binaries/Win64/Mods"),
        (&HOGWARTS, "Phoenix/Binaries/Win64/Mods"),
    ] {
        let package = if policy.project == "Phoenix" {
            hogwarts.clone()
        } else {
            voices.clone()
        };
        // `roots.project` is the project directory that contains the shipping
        // binary; bind it to `<outer>/Phoenix` rather than a generic root.
        let project_roots = InstallRoots {
            project: Some(project_root().join(policy.project)),
            ..roots()
        };
        let plan = plan_install(policy, &project_roots, &[package], None).expect("flat mod root");
        assert_eq!(
            plan.files[0].destination,
            project_root().join(root).join("MyMod/Scripts/main.lua")
        );
    }
}

#[test]
fn config_packages_use_the_declared_user_root_compiled_or_local() {
    let rebirth = package(&REBIRTH, &["Engine.ini"]);
    let plan = plan_install(&REBIRTH, &roots(), &[rebirth], None).expect("documents config");
    assert_eq!(
        plan.files,
        vec![PlannedFile {
            package: 0,
            root: PlanRoot::Documents,
            destination: documents_root()
                .join("My Games/FINAL FANTASY VII REBIRTH/Saved/Config/WindowsNoEditor/Engine.ini"),
            source: rel("Engine.ini"),
            role: MemberRole::ConfigIni,
        }]
    );

    let pal = package(&PALWORLD, &["GameUserSettings.ini"]);
    let plan = plan_install(&PALWORLD, &roots(), &[pal], None).expect("local config");
    assert_eq!(
        plan.files[0].destination,
        local_app_data_root().join("Pal/Saved/Config/Windows/GameUserSettings.ini")
    );
    assert_eq!(plan.files[0].root, PlanRoot::LocalAppData);
}

#[test]
fn blueprint_without_a_selected_root_refuses_instead_of_guessing_tilde_mods() {
    let blueprint = package(
        &STALKER,
        &["Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak"],
    );
    assert_eq!(
        plan_install(&STALKER, &roots(), &[blueprint], None),
        Err(Refusal::NoBlueprintRoot)
    );
}

#[test]
fn pak_policy_without_a_declared_root_refuses_instead_of_a_universal_tilde_mods() {
    let bare = TitlePolicy {
        pak_root: None,
        ..REBIRTH
    };
    let pak = package(&bare, &["Content/Paks/Anywhere/Foo.pak"]);
    assert_eq!(
        classify_member(&bare, None, &rel("Content/Paks/Anywhere/Foo.pak")),
        Some(member("Content/Paks/Anywhere/Foo.pak", MemberRole::Pak))
    );
    assert_eq!(
        plan_install(&bare, &roots(), &[pak], None),
        Err(Refusal::NoPakRoot)
    );
}

#[test]
fn loader_bootstrap_and_key_material_never_enter_an_install_plan() {
    let loader = package(
        &PALWORLD,
        &[
            "Binaries/Win64/dwmapi.dll",
            "Binaries/Win64/ue4ss/UE4SS.dll",
        ],
    );
    assert_eq!(
        plan_install(&PALWORLD, &roots(), &[loader], None),
        Err(Refusal::LoaderMarkerInPlan)
    );
    assert_eq!(
        classify_package(&PALWORLD, None, &[rel("Cards/AES.key")]),
        Err(Refusal::KeyPackage)
    );
}

fn blueprint_loader(policy: &TitlePolicy) -> LoaderEvidence {
    let mut loader = evidence(policy);
    loader.blueprint = Some(BlueprintEvidence {
        enabled: true,
        actor_matches: true,
        nested: false,
    });
    gate_loader(policy, LoaderIntent::Blueprint, Some(&loader)).expect("ready blueprint loader");
    loader
}

#[test]
fn complete_same_stem_pak_iostore_sets_plan_as_one_unit() {
    let got = package(
        &REBIRTH,
        &[
            "Content/Paks/~mods/Set.pak",
            "Content/Paks/~mods/Set.sig",
            "Content/Paks/~mods/Set.utoc",
            "Content/Paks/~mods/Set.ucas",
        ],
    );
    assert_eq!(got.intent, PackageIntent::Pak);
    assert_eq!(got.units.len(), 1);
    assert_eq!(got.units[0].files.len(), 4);

    let plan = plan_install(&REBIRTH, &roots(), &[got], None).expect("complete pak set");
    assert_eq!(
        plan.files
            .iter()
            .map(|file| (file.destination.clone(), file.role))
            .collect::<Vec<_>>(),
        vec![
            (
                project_root().join("Content/Paks/~mods/Set.pak"),
                MemberRole::Pak
            ),
            (
                project_root().join("Content/Paks/~mods/Set.sig"),
                MemberRole::PakSignature
            ),
            (
                project_root().join("Content/Paks/~mods/Set.utoc"),
                MemberRole::IoStoreIndex
            ),
            (
                project_root().join("Content/Paks/~mods/Set.ucas"),
                MemberRole::IoStorePayload
            ),
        ]
    );
}

#[test]
fn signed_logic_pak_is_a_unit_not_an_orphan_signature() {
    let got = package(
        &HOGWARTS,
        &[
            "Content/Paks/LogicMods/Foo/Foo.pak",
            "Content/Paks/LogicMods/Foo/Foo.sig",
            "Content/Paks/LogicMods/Foo/Content/Paks/Foo.umap",
        ],
    );
    assert_eq!(got.intent, PackageIntent::Blueprint);
    assert_eq!(got.units.len(), 1);
    assert_eq!(
        got.units[0].files,
        vec![
            member("Content/Paks/LogicMods/Foo/Foo.pak", MemberRole::LogicPak),
            member(
                "Content/Paks/LogicMods/Foo/Foo.sig",
                MemberRole::PakSignature
            ),
        ]
    );

    let loader = blueprint_loader(&HOGWARTS);
    let plan = plan_install(&HOGWARTS, &roots(), &[got], Some(&loader)).expect("signed logic pak");
    assert_eq!(
        plan.files
            .iter()
            .map(|file| file.destination.clone())
            .collect::<Vec<_>>(),
        vec![
            project_root().join("Content/Paks/LogicMods/Foo/Foo.pak"),
            project_root().join("Content/Paks/LogicMods/Foo/Foo.sig"),
            project_root().join("Content/Paks/LogicMods/Foo/Content/Paks/Foo.umap"),
        ]
    );
}

#[test]
fn loader_gate_refuses_present_but_misplaced_paths() {
    let good = evidence(&REBIRTH);
    for (evidence, refusal) in [
        (
            LoaderEvidence {
                runtime: Some(rel("End/Binaries/Win64/Mods/UE4SS.dll")),
                ..good.clone()
            },
            Refusal::MissingRuntime,
        ),
        (
            LoaderEvidence {
                settings: Some(rel("End/UE4SS-settings.ini")),
                ..good.clone()
            },
            Refusal::MissingSettings,
        ),
        (
            LoaderEvidence {
                proxy: Some(rel("End/Content/dwmapi.dll")),
                ..good.clone()
            },
            Refusal::MissingProxy,
        ),
        (
            LoaderEvidence {
                mod_root: Some(rel("End/Binaries/Win64/OtherMods")),
                ..good.clone()
            },
            Refusal::MissingModRoot,
        ),
        (
            LoaderEvidence {
                controls: Some(rel("End/Binaries/Win64/ue4ss/Mods/other.txt")),
                ..good.clone()
            },
            Refusal::MissingControls,
        ),
    ] {
        assert_eq!(
            gate_loader(&REBIRTH, LoaderIntent::Bootstrap, Some(&evidence)),
            Err(refusal)
        );
    }

    let mut scripted = evidence(&PALWORLD);
    scripted.script = Some(rel("Pal/Content/Scripts/main.lua"));
    assert_eq!(
        gate_loader(&PALWORLD, LoaderIntent::Script, Some(&scripted)),
        Err(Refusal::MissingScript)
    );
    let mut native = evidence(&PALWORLD);
    native.native = Some(rel("Pal/Content/dlls/main.dll"));
    assert_eq!(
        gate_loader(&PALWORLD, LoaderIntent::Native, Some(&native)),
        Err(Refusal::MissingNative)
    );
}

#[test]
fn blueprint_planning_requires_readiness_and_matching_actor() {
    let blueprint = package(
        &HOGWARTS,
        &[
            "Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak",
            "Content/Paks/LogicMods/HideArmor_P/Content/Paks/HideArmor_P.umap",
        ],
    );
    assert_eq!(
        plan_install(&HOGWARTS, &roots(), &[blueprint.clone()], None),
        Err(Refusal::MissingBlueprint)
    );

    let mismatched = package(
        &HOGWARTS,
        &[
            "Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak",
            "Content/Paks/LogicMods/Other/Other.umap",
        ],
    );
    let loader = blueprint_loader(&HOGWARTS);
    assert_eq!(
        plan_install(&HOGWARTS, &roots(), &[mismatched], Some(&loader)),
        Err(Refusal::BlueprintMismatch)
    );

    plan_install(&HOGWARTS, &roots(), &[blueprint], Some(&loader))
        .expect("ready blueprint package");
}

#[test]
fn rebirth_loader_evidence_does_not_authorize_a_hogwarts_blueprint_plan() {
    let blueprint = package(
        &HOGWARTS,
        &[
            "Content/Paks/LogicMods/HideArmor_P/HideArmor_P.pak",
            "Content/Paks/LogicMods/HideArmor_P/Content/Paks/HideArmor_P.umap",
        ],
    );
    assert_eq!(blueprint.intent, PackageIntent::Blueprint);

    let mut rebirth = blueprint_loader(&REBIRTH);
    assert_eq!(
        plan_install(&HOGWARTS, &roots(), &[blueprint.clone()], Some(&rebirth)),
        Err(Refusal::UnknownRelease)
    );

    // Same loader release as the title, but the binary revision of another
    // variant, is still foreign evidence.
    rebirth.release = HOGWARTS_LOADER.release;
    assert_eq!(
        plan_install(&HOGWARTS, &roots(), &[blueprint], Some(&rebirth)),
        Err(Refusal::WrongRevision)
    );
}

#[test]
fn wrapped_packages_route_without_the_archive_prefix() {
    let wrapper = rel("Download/Chosen");
    let pak = classify_package(
        &PALWORLD,
        Some(&wrapper),
        &[rel("Download/Chosen/Content/Paks/~mods/Skin.pak")],
    )
    .expect("wrapped pak");
    assert_eq!(pak.intent, PackageIntent::Pak);
    assert_eq!(pak.root, Some(wrapper.clone()));
    assert_eq!(pak.units[0].directory, Some(rel("Content/Paks/~mods")));

    let plan = plan_install(&PALWORLD, &roots(), &[pak], None).expect("wrapped pak route");
    assert_eq!(
        plan.files,
        vec![PlannedFile {
            package: 0,
            root: PlanRoot::Project,
            destination: project_root().join("Content/Paks/~mods/Skin.pak"),
            source: rel("Download/Chosen/Content/Paks/~mods/Skin.pak"),
            role: MemberRole::Pak,
        }]
    );

    assert_eq!(
        classify_package(
            &PALWORLD,
            Some(&wrapper),
            &[
                rel("Download/Chosen/Content/Paks/~mods/Skin.pak"),
                rel("Download/Chosen/MyMod/Scripts/main.lua"),
            ],
        ),
        Err(Refusal::MixedLanes)
    );
}

#[test]
fn arbitrary_lua_and_dll_need_the_declared_payload_layout() {
    for source in [
        "MyMod/main.lua",
        "MyMod/foo.dll",
        "Binaries/Win64/unknown.dll",
        "Binaries/Win64/dwmapi.dll.bak",
    ] {
        assert_eq!(
            classify_member(&PALWORLD, None, &rel(source)),
            None,
            "{source}"
        );
    }
    assert_eq!(
        classify_member(&PALWORLD, None, &rel("MyMod/Scripts/main.lua")),
        Some(member("MyMod/Scripts/main.lua", MemberRole::Ue4ssScript))
    );
    assert_eq!(
        classify_member(&PALWORLD, None, &rel("MyMod/dlls/main.dll")),
        Some(member("MyMod/dlls/main.dll", MemberRole::Ue4ssDll))
    );
}

#[test]
fn planning_refuses_shared_controls_and_the_loader_marker() {
    let controlled = package(
        &PALWORLD,
        &[
            "MyMod/Scripts/main.lua",
            "Binaries/Win64/ue4ss/Mods/mods.txt",
        ],
    );
    assert_eq!(
        plan_install(&PALWORLD, &roots(), &[controlled], None),
        Err(Refusal::SharedControl)
    );

    let marker = package(&HOGWARTS, &["Binaries/Win64/Mods/mods.txt"]);
    let loader = blueprint_loader(&HOGWARTS);
    assert_eq!(
        plan_install(&HOGWARTS, &roots(), &[marker], Some(&loader)),
        Err(Refusal::SharedControl)
    );

    // A literal loader-marker destination is refused even when the member is
    // otherwise an installable loose file.
    let redefined = TitlePolicy {
        loader_marker: "Pal/Binaries/Win64/ue4ss/Mods/MyMod/Scripts/main.lua",
        ..PALWORLD
    };
    let script = package(&PALWORLD, &["MyMod/Scripts/main.lua"]);
    assert_eq!(
        plan_install(&redefined, &roots(), &[script], None),
        Err(Refusal::LoaderMarkerInPlan)
    );
}

#[test]
fn later_loose_claims_win_and_pak_collisions_refuse() {
    let low = classify_package(
        &PALWORLD,
        Some(&rel("PackLow")),
        &[rel("PackLow/Shared/Scripts/main.lua")],
    )
    .expect("low package");
    let high = classify_package(
        &PALWORLD,
        Some(&rel("PackHigh")),
        &[rel("PackHigh/Shared/Scripts/main.lua")],
    )
    .expect("high package");
    let plan = plan_install(&PALWORLD, &roots(), &[low, high], None).expect("loose priority");
    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].package, 1);
    assert_eq!(
        plan.files[0].source,
        rel("PackHigh/Shared/Scripts/main.lua")
    );
    assert_eq!(
        plan.files[0].destination,
        project_root().join("Binaries/Win64/ue4ss/Mods/Shared/Scripts/main.lua")
    );

    let flattened = package(
        &PALWORLD,
        &[
            "Content/Paks/~mods/Low/Skin.pak",
            "Content/Paks/~mods/High/Skin.pak",
        ],
    );
    assert_eq!(
        plan_install(&PALWORLD, &roots(), &[flattened], None),
        Err(Refusal::AmbiguousDestination)
    );
}

#[test]
fn classified_key_package_reaching_the_planner_is_refused() {
    let key = package(&PALWORLD, &["Crypto.json"]);
    assert_eq!(key.intent, PackageIntent::Key);
    assert_eq!(
        plan_install(&PALWORLD, &roots(), &[key], None),
        Err(Refusal::KeyDestination)
    );
}

#[test]
fn account_substitution_requires_one_portable_component() {
    for account in ["", "nested/account", "..", "bad:name"] {
        let roots = InstallRoots {
            account: Some(account.to_owned()),
            ..roots()
        };
        assert_eq!(
            user_root_candidates(&PALWORLD.user_roots, &roots),
            Err(Refusal::InvalidAccount),
            "{account:?}"
        );
    }

    let wgs = UserRootPolicy {
        project_config: None,
        documents_config: None,
        local_config: None,
        saves: Some(SaveDepot::MicrosoftWgs("Vendor.Package_1")),
    };
    let roots = InstallRoots {
        account: Some("a/b".to_owned()),
        ..roots()
    };
    assert_eq!(
        user_root_candidates(&wgs, &roots),
        Err(Refusal::InvalidAccount)
    );
}

#[test]
fn ue5_plug_ignores_metadata_and_strips_project_and_wrapper_dirs() {
    use marduk_games::behaviour::lookup_behaviour;
    use marduk_games::features::layout::{LayoutError, LayoutMapping};
    use marduk_games::titles::title;

    let plug = lookup_behaviour("ue5").unwrap();
    let pal = title("Palworld").unwrap().socket_meta();

    let entries: Vec<RelativePath> = [
        "Wrapper/Pal/Content/Paks/~mods/Skin.pak",
        "Wrapper/Pal/Binaries/Win64/proxy.dll",
        "README.md",
        "LICENSE",
        "changelog_v1.txt",
        "how_to_read.txt",
        "Wrapper/Pal/Binaries/Win64/ue4ss/Mods/MyMod/enabled.txt",
    ]
    .into_iter()
    .map(rel)
    .collect();
    let out = plug.plan_import(&pal, &entries, None).unwrap();
    assert_eq!(out.mapping, LayoutMapping::WrapperData);
    assert_eq!(out.ignored, vec![2, 3, 4, 5]);
    assert_eq!(
        out.files
            .iter()
            .map(|f| (f.source, f.target.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (0, "Content/Paks/~mods/Skin.pak"),
            (1, "Binaries/Win64/proxy.dll"),
            (6, "Binaries/Win64/ue4ss/Mods/MyMod/enabled.txt"),
        ]
    );

    let direct_proj: Vec<RelativePath> = ["Pal/Binaries/Win64/proxy.dll", "Pal/Content/Paks/a.pak"]
        .into_iter()
        .map(rel)
        .collect();
    let proj_out = plug.plan_import(&pal, &direct_proj, None).unwrap();
    assert_eq!(proj_out.mapping, LayoutMapping::Data);
    assert_eq!(
        proj_out
            .files
            .iter()
            .map(|f| f.target.as_str())
            .collect::<Vec<_>>(),
        vec!["Binaries/Win64/proxy.dll", "Content/Paks/a.pak"]
    );

    let wrapped_anchor: Vec<RelativePath> =
        ["OuterMod/UE4SS/Mods/Test/main.lua", "OuterMod/README.md"]
            .into_iter()
            .map(rel)
            .collect();
    let anchor_out = plug.plan_import(&pal, &wrapped_anchor, None).unwrap();
    assert_eq!(anchor_out.mapping, LayoutMapping::Wrapper);
    assert_eq!(anchor_out.ignored, vec![1]);
    assert_eq!(
        anchor_out.files[0].target.as_str(),
        "UE4SS/Mods/Test/main.lua"
    );

    let fomod = [rel("Wrapper/fomod/ModuleConfig.xml"), rel("Wrapper/a.pak")];
    assert_eq!(
        plug.plan_import(&pal, &fomod, None),
        Err(LayoutError::UnsupportedInstaller)
    );

    let kh3 = title("Kingdom_Hearts_3").unwrap().socket_meta();
    let kh3_entries = [
        rel("KINGDOM HEARTS III/Content/Paks/~mods/a.pak"),
        rel("KINGDOM HEARTS III/Binaries/Win64/ue4ss/UE4SS.dll"),
    ];
    let kh3_out = plug.plan_import(&kh3, &kh3_entries, None).unwrap();
    assert_eq!(kh3_out.mapping, LayoutMapping::Data);
    assert_eq!(
        kh3_out
            .files
            .iter()
            .map(|f| f.target.as_str())
            .collect::<Vec<_>>(),
        vec!["Content/Paks/~mods/a.pak", "Binaries/Win64/ue4ss/UE4SS.dll",]
    );
}

#[test]
fn ue5_plug_plan_deploy_routes_project_root_title() {
    use marduk_core::targets::RootRole;
    use marduk_games::behaviour::{DeployContext, DeployInputFile, lookup_behaviour};
    use marduk_games::titles::title;

    let plug = lookup_behaviour("ue5").unwrap();
    let pal = title("Palworld").unwrap().socket_meta();

    let paths: Vec<RelativePath> = [
        "LogicMods/Mod/a.pak",
        "Content/Paks/LogicMods/Mod2/b.pak",
        "Paks/LogicMods/Mod3/c.pak",
        "Mod/Paks/x.pak",
        "Mod/Paks/x.utoc",
        "Mod/Paks/x.ucas",
        "Mod/Paks/x.sig",
        "Content/Paks/~Mods/y.pak",
        "Content/Paks/~Mods/SwapJSON/cfg.json",
        "UE4SS/Mods/Test/main.lua",
        "ue4ss/Mods/Test2/main.lua",
        "Binaries/Win64/UE4SS/UE4SS.dll",
        "Binaries/Win64/proxy.dll",
        "Content/Movies/intro.bk2",
    ]
    .into_iter()
    .map(rel)
    .collect();

    let placed: Vec<DeployInputFile<'_>> = paths
        .iter()
        .enumerate()
        .map(|(i, p)| DeployInputFile::new(if i < 3 { "logic" } else { "mod" }, p, p, None))
        .collect();

    let plan = plug
        .plan_deploy(&DeployContext {
            socket: pal,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();

    assert!(plan.warnings.is_empty(), "{:?}", plan.warnings);

    let routes: Vec<(&str, RootRole, &str)> = plan
        .route_overrides
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), *role, dest.as_str()))
        .collect();

    assert_eq!(
        routes,
        vec![
            (
                "LogicMods/Mod/a.pak",
                RootRole::Data,
                "Content/Paks/LogicMods/Mod/a.pak"
            ),
            (
                "Paks/LogicMods/Mod3/c.pak",
                RootRole::Data,
                "Content/Paks/LogicMods/Mod3/c.pak"
            ),
            ("Mod/Paks/x.pak", RootRole::Data, "Content/Paks/~mods/x.pak"),
            (
                "Mod/Paks/x.utoc",
                RootRole::Data,
                "Content/Paks/~mods/x.utoc"
            ),
            (
                "Mod/Paks/x.ucas",
                RootRole::Data,
                "Content/Paks/~mods/x.ucas"
            ),
            ("Mod/Paks/x.sig", RootRole::Data, "Content/Paks/~mods/x.sig"),
            (
                "Content/Paks/~Mods/y.pak",
                RootRole::Data,
                "Content/Paks/~mods/y.pak"
            ),
            (
                "Content/Paks/~Mods/SwapJSON/cfg.json",
                RootRole::Data,
                "Content/Paks/~mods/SwapJSON/cfg.json"
            ),
            (
                "UE4SS/Mods/Test/main.lua",
                RootRole::Data,
                "Binaries/Win64/ue4ss/Mods/Test/main.lua"
            ),
            (
                "ue4ss/Mods/Test2/main.lua",
                RootRole::Data,
                "Binaries/Win64/ue4ss/Mods/Test2/main.lua"
            ),
            (
                "Binaries/Win64/UE4SS/UE4SS.dll",
                RootRole::Data,
                "Binaries/Win64/ue4ss/UE4SS.dll"
            ),
        ]
    );
}

#[test]
fn ue5_plug_plan_deploy_routes_direct_pak_title_across_data_and_game_root() {
    use marduk_core::targets::RootRole;
    use marduk_games::behaviour::{DeployContext, DeployInputFile, lookup_behaviour};
    use marduk_games::titles::title;

    let plug = lookup_behaviour("ue5").unwrap();
    let kh3 = title("Kingdom_Hearts_3").unwrap().socket_meta();

    let paths: Vec<RelativePath> = [
        "a.pak",
        "Mod/Paks/x.pak",
        "Content/Paks/~Mods/y.pak",
        "ue4ss/UE4SS.dll",
        "Binaries/Win64/proxy.dll",
        "LogicMods/BpMod/bp.pak",
        "Content/Movies/cutscene.mp4",
    ]
    .into_iter()
    .map(rel)
    .collect();

    let placed: Vec<DeployInputFile<'_>> = paths
        .iter()
        .map(|p| DeployInputFile::new("kh3mod", p, p, None))
        .collect();

    let plan = plug
        .plan_deploy(&DeployContext {
            socket: kh3,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();

    let routes: Vec<(&str, RootRole, &str)> = plan
        .route_overrides
        .iter()
        .map(|(orig, role, dest)| (orig.as_str(), *role, dest.as_str()))
        .collect();

    assert_eq!(
        routes,
        vec![
            ("Mod/Paks/x.pak", RootRole::Data, "x.pak"),
            ("Content/Paks/~Mods/y.pak", RootRole::Data, "y.pak"),
            (
                "ue4ss/UE4SS.dll",
                RootRole::GameRoot,
                "KINGDOM HEARTS III/Binaries/Win64/ue4ss/UE4SS.dll"
            ),
            (
                "Binaries/Win64/proxy.dll",
                RootRole::GameRoot,
                "KINGDOM HEARTS III/Binaries/Win64/proxy.dll"
            ),
            (
                "LogicMods/BpMod/bp.pak",
                RootRole::GameRoot,
                "KINGDOM HEARTS III/Content/Paks/LogicMods/BpMod/bp.pak"
            ),
            (
                "Content/Movies/cutscene.mp4",
                RootRole::GameRoot,
                "KINGDOM HEARTS III/Content/Movies/cutscene.mp4"
            ),
        ]
    );
}

#[test]
fn ue5_plug_warns_on_orphan_utoc_or_ucas_without_blocking() {
    use marduk_games::behaviour::{DeployContext, DeployInputFile, lookup_behaviour};
    use marduk_games::titles::title;

    let plug = lookup_behaviour("ue5").unwrap();
    let pal = title("Palworld").unwrap().socket_meta();

    let paths: Vec<RelativePath> = [
        "ModA/only_utoc.utoc",
        "ModB/only_ucas.ucas",
        "ModC/complete.pak",
        "ModC/complete.utoc",
        "ModC/complete.ucas",
        "ModD/legacy_only.pak",
    ]
    .into_iter()
    .map(rel)
    .collect();

    let placed: Vec<DeployInputFile<'_>> = paths
        .iter()
        .map(|p| DeployInputFile::new("pkg", p, p, None))
        .collect();

    let plan = plug
        .plan_deploy(&DeployContext {
            socket: pal,
            appmanifest_acf: None,
            loadorder_txt: None,
            placed_files: &placed,
            pak_archives: &[],
            target_is_linux: false,
            mod_library: None,
            mod_order: &[],
        })
        .unwrap();

    assert_eq!(plan.warnings.len(), 2, "{:?}", plan.warnings);
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("only_utoc.utoc") && w.contains(".ucas")),
        "{:?}",
        plan.warnings
    );
    assert!(
        plan.warnings
            .iter()
            .any(|w| w.contains("only_ucas.ucas") && w.contains(".utoc")),
        "{:?}",
        plan.warnings
    );
}
