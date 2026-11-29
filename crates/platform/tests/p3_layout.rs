#![cfg(any(target_os = "linux", windows))]

use std::{fs, path::Path};

use marduk_core::root_identity::{
    DataRoot, GameLayout, MAX_DATA_ALTERNATIVES, MarkerGroup, MarkerRoot, RootError,
    UnsupportedReason,
};
use marduk_platform::{bind_installation, effects::directory_identity, reopen_installation};

const MARKERS: &[MarkerGroup] = &[MarkerGroup {
    root: MarkerRoot::Install,
    any_of: &["edition.exe"],
}];

fn marked(root: &Path) {
    fs::write(root.join("edition.exe"), b"inert fixture").unwrap();
}

fn assert_bound_data_path(actual: &Path, expected: &Path) {
    #[cfg(target_os = "linux")]
    assert_eq!(actual, expected);
    #[cfg(windows)]
    {
        assert_eq!(actual.file_name(), expected.file_name());
        assert_eq!(
            directory_identity(actual).unwrap(),
            directory_identity(expected).unwrap()
        );
    }
}

#[test]
fn nested_data_uses_the_unique_case_insensitive_child() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = root.join("dAtA");
    fs::create_dir(&data).unwrap();
    marked(root);

    let layout = GameLayout {
        data: DataRoot::Child("Data"),
        markers: MARKERS,
    };
    let binding = bind_installation(root, &layout).unwrap();
    assert_bound_data_path(&binding.data_path(), &data);
    let (install_id, data_id) = binding.identities();
    assert_ne!(install_id, data_id);
    assert_eq!(*data_id, directory_identity(&data).unwrap());
    assert_bound_data_path(
        &reopen_installation(root, &layout, install_id, data_id)
            .unwrap()
            .data_path(),
        &data,
    );
}

#[test]
fn install_as_data_binds_and_reopens_the_same_root_in_both_roles() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marked(root);
    let layout = GameLayout {
        data: DataRoot::Install,
        markers: MARKERS,
    };

    let binding = bind_installation(root, &layout);
    assert!(binding.is_ok(), "{binding:?}");
    let binding = binding.unwrap();
    let (install_id, data_id) = binding.identities();
    assert_eq!(*install_id, directory_identity(root).unwrap());
    assert_eq!(install_id, data_id);
    assert_bound_data_path(&binding.data_path(), root);
    assert_bound_data_path(
        &reopen_installation(root, &layout, install_id, data_id)
            .unwrap()
            .data_path(),
        root,
    );
}

const ALTERNATES: GameLayout = GameLayout {
    data: DataRoot::Alternatives(&["Data", "Content"]),
    markers: MARKERS,
};

#[test]
fn alternatives_bind_the_only_present_declared_child() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marked(root);
    fs::create_dir(root.join("Data Files")).unwrap();
    fs::create_dir(root.join("coNTent")).unwrap();

    let binding = bind_installation(root, &ALTERNATES);
    assert!(binding.is_ok(), "{binding:?}");
    let binding = binding.unwrap();
    assert_bound_data_path(&binding.data_path(), &root.join("coNTent"));
    assert_eq!(
        *binding.identities().1,
        directory_identity(&root.join("coNTent")).unwrap()
    );
}

#[test]
fn alternatives_refuse_two_matches_even_after_a_previous_binding() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marked(root);
    fs::create_dir(root.join("Data")).unwrap();
    fs::create_dir(root.join("Content")).unwrap();

    assert_eq!(
        bind_installation(root, &ALTERNATES).unwrap_err(),
        RootError::AmbiguousName
    );
    fs::remove_dir(root.join("Content")).unwrap();
    let binding = bind_installation(root, &ALTERNATES).unwrap();
    let (install_id, data_id) = binding.identities();
    fs::create_dir(root.join("Content")).unwrap();
    assert_eq!(
        reopen_installation(root, &ALTERNATES, install_id, data_id).unwrap_err(),
        RootError::TargetUnavailable
    );
}

#[cfg(target_os = "linux")]
#[test]
fn an_ambiguous_case_match_does_not_fall_back_to_another_child() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marked(root);
    for name in ["Data", "data", "Content"] {
        fs::create_dir(root.join(name)).unwrap();
    }

    assert_eq!(
        bind_installation(root, &ALTERNATES).unwrap_err(),
        RootError::AmbiguousName
    );
}

#[test]
fn oversized_alternatives_refuse_even_if_the_first_child_matches() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    marked(root);
    fs::create_dir(root.join("A")).unwrap();
    const NAMES: [&str; MAX_DATA_ALTERNATIVES + 1] = ["A", "B", "C", "D", "E", "F", "G", "H", "I"];
    let layout = GameLayout {
        data: DataRoot::Alternatives(&NAMES),
        markers: MARKERS,
    };
    assert_eq!(
        bind_installation(root, &layout).unwrap_err(),
        RootError::UnsupportedTarget(UnsupportedReason::Configuration)
    );
}

const EDITION: GameLayout = GameLayout {
    data: DataRoot::Child("Data"),
    markers: &[
        MarkerGroup {
            root: MarkerRoot::Install,
            any_of: &["game.exe", "launcher.exe"],
        },
        MarkerGroup {
            root: MarkerRoot::Data,
            any_of: &["standard.dat", "deluxe.dat"],
        },
    ],
};

#[test]
fn each_group_accepts_any_one_marker_in_its_own_root() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = root.join("Data");
    fs::create_dir(&data).unwrap();
    fs::write(root.join("launcher.exe"), []).unwrap();
    fs::write(data.join("Deluxe.DAT"), []).unwrap();

    let binding = bind_installation(root, &EDITION);
    assert!(binding.is_ok(), "{binding:?}");
    assert_bound_data_path(&binding.unwrap().data_path(), &data);
}

#[test]
fn shared_launcher_and_the_wrong_edition_cannot_satisfy_all_groups() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = root.join("Data");
    fs::create_dir(&data).unwrap();
    fs::write(root.join("launcher.exe"), []).unwrap();
    fs::write(root.join("standard.dat"), []).unwrap();
    fs::write(data.join("classic.dat"), []).unwrap();

    assert_eq!(
        bind_installation(root, &EDITION).unwrap_err(),
        RootError::UnsupportedTarget(UnsupportedReason::Configuration)
    );
    fs::rename(root.join("launcher.exe"), data.join("launcher.exe")).unwrap();
    fs::rename(root.join("standard.dat"), data.join("standard.dat")).unwrap();
    assert_eq!(
        bind_installation(root, &EDITION).unwrap_err(),
        RootError::UnsupportedTarget(UnsupportedReason::Configuration)
    );
}
