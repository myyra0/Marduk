//! One resolver path for both clients, including Linux XDG fallback.

use std::{fs, path::Path};

use marduk_workspace::{APP_IDENTIFIER, Workspace, app_data_root, app_data_root_in};

#[cfg(target_os = "linux")]
#[test]
fn relative_xdg_data_home_is_ignored_consistently() {
    let home = tempfile::tempdir().unwrap();
    // The other tests use the pure resolver and do not read these variables.
    unsafe {
        std::env::set_var("HOME", home.path());
        std::env::set_var("XDG_DATA_HOME", "relative/data");
    }

    let root = app_data_root().expect("HOME supplies the fallback");
    let fallback = home.path().join(".local/share");
    assert_eq!(root, fallback.join(APP_IDENTIFIER).join("m2"));

    let absolute = home.path().join("absolute-data");
    unsafe { std::env::set_var("XDG_DATA_HOME", &absolute) };
    assert_eq!(
        app_data_root().unwrap(),
        absolute.join(APP_IDENTIFIER).join("m2")
    );

    unsafe {
        std::env::remove_var("XDG_DATA_HOME");
        std::env::remove_var("HOME");
    }
}

#[test]
fn the_identifier_is_joined_once() {
    let base = Path::new(if cfg!(windows) {
        "C:/var/lib/user-data"
    } else {
        "/var/lib/user-data"
    });
    assert_eq!(app_data_root_in(base), base.join(APP_IDENTIFIER).join("m2"));
}

#[test]
fn opening_m2_leaves_the_old_catalog_untouched() {
    let data = tempfile::tempdir().unwrap();
    let old_root = data.path().join(APP_IDENTIFIER);
    fs::create_dir(&old_root).unwrap();
    let old_catalog = old_root.join("catalog.sqlite3");
    fs::write(&old_catalog, b"old catalog sentinel\n").unwrap();

    let new_root = app_data_root_in(data.path());
    if let Err(error) = Workspace::open(&new_root) {
        panic!("could not open the fresh catalog without using the old one: {error:?}");
    }
    assert_eq!(fs::read(old_catalog).unwrap(), b"old catalog sentinel\n");
    assert!(old_root.join("m2/catalog.sqlite3").is_file());
}
