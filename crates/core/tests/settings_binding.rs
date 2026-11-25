use marduk_core::deployment::{BoundTarget, same_bound_target};
use marduk_core::root_identity::{NativeIdentity, RootIdentity};
use marduk_core::targets::{RelativePath, RootRole, TargetFile};

fn identity(ino: u64) -> RootIdentity {
    RootIdentity::from_adapter_evidence(NativeIdentity::Linux {
        fs_magic: 0,
        fs_id: [0; 16],
        tree_id: None,
        ino,
        birth: (0, 0),
    })
}

fn bound(role: RootRole, name: &str, parent: RootIdentity) -> BoundTarget {
    BoundTarget {
        target: TargetFile {
            root: role,
            relative: RelativePath::parse(name).unwrap(),
        },
        parent,
        leaf: name.to_owned(),
    }
}

#[test]
fn settings_binding_ignores_a_catalog_parent_from_before_the_fix() {
    let settings = bound(RootRole::PluginSettings, "plugins.txt", identity(1));
    let legacy_parent = bound(RootRole::PluginSettings, "plugins.txt", identity(2));
    assert_ne!(legacy_parent.parent, settings.parent);
    assert!(
        same_bound_target(&settings, &legacy_parent),
        "a settings root is proved separately; its recorded parent is not the leaf binding"
    );

    let data = bound(RootRole::Data, "textures/a.dds", identity(1));
    let other_data = bound(RootRole::Data, "textures/a.dds", identity(2));
    assert!(
        !same_bound_target(&data, &other_data),
        "Data still requires the exact recorded parent"
    );
}
