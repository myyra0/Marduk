use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;
use marduk_games::openmw::{
    LaunchPreference, LaunchProgram, UserDataRoots, UserDataSource, Variant, VariantEvidence,
    accepts_bain, data_directory_candidates, preferred_launch_program, user_data_roots,
    variant_candidates,
};

fn entries(names: &[&str]) -> Vec<RelativePath> {
    names
        .iter()
        .map(|name| RelativePath::parse(name).unwrap())
        .collect()
}

fn roots(names: &[&str]) -> Vec<Option<RelativePath>> {
    names
        .iter()
        .map(|name| {
            if name.is_empty() {
                None
            } else {
                Some(RelativePath::parse(name).unwrap())
            }
        })
        .collect()
}

fn absolute(name: &str) -> PathBuf {
    #[cfg(windows)]
    let root = Path::new("C:/openmw-fixture");
    #[cfg(not(windows))]
    let root = Path::new("/openmw-fixture");
    root.join(name)
}

#[test]
fn variant_gate_keeps_classic_and_openmw_distinct_over_shared_assets() {
    let both = VariantEvidence {
        morrowind_assets: true,
        classic_runtime: true,
        openmw_engine: true,
        openmw_config: true,
    };
    for (evidence, expected) in [
        (both, &[Variant::Classic, Variant::OpenMw][..]),
        (
            VariantEvidence {
                classic_runtime: false,
                ..both
            },
            &[Variant::OpenMw],
        ),
        (
            VariantEvidence {
                openmw_engine: false,
                ..both
            },
            &[Variant::Classic],
        ),
        (
            VariantEvidence {
                openmw_config: false,
                ..both
            },
            &[Variant::Classic],
        ),
        (
            VariantEvidence {
                classic_runtime: false,
                openmw_engine: false,
                openmw_config: false,
                ..both
            },
            &[],
        ),
        (
            VariantEvidence {
                morrowind_assets: false,
                ..both
            },
            &[],
        ),
    ] {
        assert_eq!(variant_candidates(evidence), expected, "{evidence:?}");
    }
}

#[test]
fn data_candidates_locate_nested_sibling_payloads_without_flattening() {
    let names = entries(&[
        "Release 2/README.md",
        "Release 2/Choice B/Data Files/Sound/effect.wav",
        "Release 2/Choice A/Data Files/Choice.OMWADDON",
        "Release 2/Choice A/Data Files/Meshes/props/object.nif",
        "Release 2/Choice A/Data Files/Textures/props/image.dds",
        "Release 2/Choice A/Data Files/Meshes/props/extension-decoy.esp",
        "Instructions/Example.txt",
    ]);
    assert_eq!(
        data_directory_candidates(&names),
        roots(&[
            "Release 2/Choice A/Data Files",
            "Release 2/Choice B/Data Files",
        ])
    );
}

#[test]
fn data_candidates_include_root_and_independent_plugin_and_archive_payloads() {
    let names = entries(&[
        "Extra/Addon/Addon.omwscripts",
        "Extra/BSA/Archive.BSA",
        "Standalone/Standalone.omwgame",
        "Base.esm",
        "l10n/example/en.yaml",
        "Not Data/Picture.jpg",
    ]);
    assert_eq!(
        data_directory_candidates(&names),
        roots(&["", "Extra/Addon", "Extra/BSA", "Standalone"])
    );
    assert!(data_directory_candidates(&entries(&["Docs/Readme.md"])).is_empty());
}

#[test]
fn bain_needs_two_distinct_reviewed_subpackages_with_immediate_openmw_data() {
    let names = [
        "00 Base/Core.OMWADDON",
        "10 Replacer/Textures/rock.dds",
        "20 Manual/Readme.md",
        "30 Wrapper/Data Files/Other.esp",
    ];
    let base_and_replacer = entries(&["00 Base", "10 Replacer"]);
    assert!(accepts_bain(&entries(&names[..2]), &base_and_replacer));
    for packages in [
        &["00 Base"][..],
        &["00 Base", "00 Base"],
        &["00 Base", "10 Replacer", "20 Manual"],
        &["00 Base", "20 Manual"],
        &["00 Base", "30 Wrapper"],
        &["00 Base", "10 Missing"],
    ] {
        assert!(
            !accepts_bain(&entries(&names), &entries(packages)),
            "{packages:?}"
        );
    }
}

#[test]
fn bain_does_not_turn_a_simple_data_root_into_a_package_choice() {
    let names = ["00 Base/Base.esp", "10 Replacer/Textures/rock.dds"];
    let packages = entries(&["00 Base", "10 Replacer"]);
    assert!(accepts_bain(&entries(&names), &packages));
    assert!(!accepts_bain(
        &entries(&[names[0], names[1], "Root.esp"]),
        &packages,
    ));
}

#[test]
fn linux_user_data_uses_xdg_base_or_home_default_not_config_home() {
    let home = absolute("home/user");
    let xdg = absolute("relocated/data");
    let xdg_roots = UserDataRoots {
        saves: xdg.join("openmw/saves"),
        data_local: xdg.join("openmw/data"),
    };
    assert_eq!(
        user_data_roots(UserDataSource::Linux {
            home: Some(&home),
            xdg_data_home: Some(&xdg),
        }),
        Some(xdg_roots.clone())
    );
    assert_eq!(
        user_data_roots(UserDataSource::Linux {
            home: None,
            xdg_data_home: Some(&xdg),
        }),
        Some(xdg_roots)
    );
    for xdg_data_home in [None, Some(Path::new(""))] {
        assert_eq!(
            user_data_roots(UserDataSource::Linux {
                home: Some(&home),
                xdg_data_home,
            }),
            Some(UserDataRoots {
                saves: home.join(".local/share/openmw/saves"),
                data_local: home.join(".local/share/openmw/data"),
            })
        );
    }
    assert_eq!(
        user_data_roots(UserDataSource::Linux {
            home: Some(&home),
            xdg_data_home: Some(Path::new("relative-data")),
        }),
        None
    );
    assert_eq!(
        user_data_roots(UserDataSource::Linux {
            home: None,
            xdg_data_home: None,
        }),
        None
    );
}

#[test]
fn flatpak_user_roots_use_the_application_data_tree() {
    let home = absolute("home/user");
    assert_eq!(
        user_data_roots(UserDataSource::Flatpak { home: &home }),
        Some(UserDataRoots {
            saves: home.join(".var/app/org.openmw.OpenMW/data/openmw/saves"),
            data_local: home.join(".var/app/org.openmw.OpenMW/data/openmw/data"),
        })
    );
    assert_eq!(
        user_data_roots(UserDataSource::Flatpak {
            home: Path::new("relative-home"),
        }),
        None
    );
}

#[test]
fn windows_user_roots_start_at_the_supplied_documents_folder() {
    let documents = absolute("redirection/Personal Files");
    assert_eq!(
        user_data_roots(UserDataSource::Windows {
            documents: &documents,
        }),
        Some(UserDataRoots {
            saves: documents.join("My Games/OpenMW/saves"),
            data_local: documents.join("My Games/OpenMW/data"),
        })
    );
    assert_eq!(
        user_data_roots(UserDataSource::Windows {
            documents: Path::new("Documents"),
        }),
        None
    );
}

#[test]
fn managed_play_requires_the_reviewed_engine_regardless_of_its_basename() {
    let engine = absolute("runtime/Bundled Runtime");
    let launcher = absolute("runtime/openmw");
    assert_eq!(
        preferred_launch_program(
            LaunchPreference::ManagedPlay,
            Some(&engine),
            Some(&launcher),
        ),
        Some(LaunchProgram::Engine(&engine))
    );
    assert_eq!(
        preferred_launch_program(LaunchPreference::ManagedPlay, None, Some(&launcher)),
        None
    );
}

#[test]
fn launcher_preference_falls_back_only_to_a_reviewed_engine() {
    let engine = absolute("runtime/Engine");
    let launcher = absolute("runtime/Control Panel");
    assert_eq!(
        preferred_launch_program(
            LaunchPreference::LauncherPreferred,
            Some(&engine),
            Some(&launcher),
        ),
        Some(LaunchProgram::Launcher(&launcher))
    );
    assert_eq!(
        preferred_launch_program(LaunchPreference::LauncherPreferred, Some(&engine), None),
        Some(LaunchProgram::Engine(&engine))
    );
    assert_eq!(
        preferred_launch_program(LaunchPreference::LauncherPreferred, None, None),
        None
    );
}
