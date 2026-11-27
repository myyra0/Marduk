use RootRole::{Data, GameRoot, PluginSettings};
use RouteReason::{ModFile, ProfileSettings, ReviewedGameRootFile};
use marduk_core::{
    deployment::{DeployError, deploy_preview, launch_preview},
    resolve::{NativeTarget, ReviewedRoute, RootIntent, RouteReason},
    root_identity::{NativeIdentity, RootError, RootIdentity},
    targets::{RelativePath, RootRole, TargetFile},
};

fn target(root: RootRole, path: &str) -> TargetFile {
    TargetFile {
        root,
        relative: RelativePath::parse(path).unwrap(),
    }
}

fn native(ino: u64, tail: &str) -> NativeTarget {
    NativeTarget {
        directory: RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
            fs_magic: 0xef53,
            fs_id: [1; 16],
            tree_id: None,
            ino,
            birth: (1, 0),
        }),
        comparison_tail: RelativePath::parse(tail).unwrap(),
    }
}

#[test]
fn same_leaf_through_nested_roles_refuses_before_effects() {
    let cases = [
        // Existing textures directory, same leaf from both routes.
        ("Data/textures/a.dds", "textures/a.dds", "a.dds", "a.dds"),
        // Missing textures directory: one route makes it a file, the other
        // needs it as a directory. Both walks stop at the actual Data identity.
        (
            "Data/textures",
            "textures/a.dds",
            "textures",
            "textures/a.dds",
        ),
    ];

    let outcomes = cases.map(|(game_path, data_path, game_tail, data_tail)| {
        let targets = [target(GameRoot, game_path), target(Data, data_path)];
        let routes = [
            ReviewedRoute {
                target: targets[0].clone(),
                reason: ReviewedGameRootFile,
            },
            ReviewedRoute {
                target: targets[1].clone(),
                reason: ModFile,
            },
        ];
        let inspect = |claim: &TargetFile| match (claim.root, claim.relative.as_str()) {
            (GameRoot, path) if path == game_path => Ok(native(23, game_tail)),
            (Data, path) if path == data_path => Ok(native(23, data_tail)),
            _ => Err(RootError::Io),
        };

        // Neither route returns an intent map that could be persisted or applied.
        [
            deploy_preview(&targets, &routes, inspect),
            launch_preview(&targets, &routes, inspect),
        ]
    });

    assert_eq!(
        outcomes,
        [
            [Err(DeployError::InvalidPath), Err(DeployError::InvalidPath)],
            [Err(DeployError::InvalidPath), Err(DeployError::InvalidPath)],
        ]
    );
}

#[test]
fn out_of_role_route_refuses() {
    let targets = [
        target(Data, "textures/a.dds"),
        target(GameRoot, "Textures/A.dds"),
    ];
    let routes = [
        ReviewedRoute {
            target: target(Data, "textures/a.dds"),
            reason: ModFile,
        },
        ReviewedRoute {
            target: target(GameRoot, "loader.toml"),
            reason: ReviewedGameRootFile,
        },
    ];
    // A bindable installation is not permission to inspect any unreviewed target.
    let mut inspected = Vec::new();
    let mut inspect = |claim: &TargetFile| {
        inspected.push((claim.root, claim.relative.clone()));
        Ok(native(17, "a.dds"))
    };
    let outcomes = [
        deploy_preview(&targets, &routes, &mut inspect),
        launch_preview(&targets, &routes, &mut inspect),
    ];

    assert_eq!(
        (outcomes, inspected.as_slice()),
        (
            [
                Err(DeployError::UnsupportedTarget),
                Err(DeployError::UnsupportedTarget),
            ],
            &[][..],
        )
    );
}

#[test]
fn path_map_is_same_in_private_and_physical_preview() {
    let targets = [
        target(GameRoot, "Data/textures/a.dds"),
        target(PluginSettings, "plugins.txt"),
        target(Data, "textures/a.dds"),
    ];
    let routes = [
        ReviewedRoute {
            target: target(GameRoot, "data/Textures/A.dds"),
            reason: ReviewedGameRootFile,
        },
        ReviewedRoute {
            target: target(PluginSettings, "plugins.txt"),
            reason: ProfileSettings,
        },
        ReviewedRoute {
            target: target(Data, "Textures/A.dds"),
            reason: ModFile,
        },
    ];
    // Identical-looking tails under different actual parents are not aliases.
    let inspect = |claim: &TargetFile| match (claim.root, claim.relative.as_str()) {
        (GameRoot, "Data/textures/a.dds") => Ok(native(17, "a.dds")),
        (PluginSettings, "plugins.txt") => Ok(native(31, "plugins.txt")),
        (Data, "textures/a.dds") => Ok(native(23, "a.dds")),
        _ => Err(RootError::Io),
    };
    let expected = vec![
        RootIntent {
            target: target(Data, "textures/a.dds"),
            reason: ModFile,
            native: native(23, "a.dds"),
        },
        RootIntent {
            target: target(PluginSettings, "plugins.txt"),
            reason: ProfileSettings,
            native: native(31, "plugins.txt"),
        },
        RootIntent {
            target: target(GameRoot, "Data/textures/a.dds"),
            reason: ReviewedGameRootFile,
            native: native(17, "a.dds"),
        },
    ];
    let outcomes = [
        deploy_preview(&targets, &routes, inspect),
        launch_preview(&targets, &routes, inspect),
    ];

    assert_eq!(outcomes, [Ok(expected.clone()), Ok(expected)]);
}
