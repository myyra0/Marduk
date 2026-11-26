//! Native Windows Steam discovery and settings-path resolution.
//!
//! The registry read needs the installed Steam client, and the settings-side
//! check creates two disposable leaf directories under the real known folders.
//! No game is installed, and the synthetic `steamapps` tree below never holds a
//! real install.

#![cfg(windows)]

use std::fs;
use std::path::PathBuf;

use marduk_platform::steam::{client_roots, scan_libraries, settings_paths};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Documents, FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};

const APP_ID: u32 = 489830;
const LEAF: &str = "Marduk G01 Synthetic Settings";

fn known_folder(id: &windows_sys::core::GUID) -> PathBuf {
    let mut raw = std::ptr::null_mut();
    let result =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT as u32, std::ptr::null_mut(), &mut raw) };
    assert!(
        result >= 0 && !raw.is_null(),
        "known folder resolution failed"
    );
    let mut len = 0usize;
    while unsafe { *raw.add(len) } != 0 {
        len += 1;
    }
    let path = String::from_utf16(unsafe { std::slice::from_raw_parts(raw, len) })
        .expect("known folder is UTF-16")
        .into();
    unsafe { CoTaskMemFree(raw.cast()) };
    path
}

/// Removes both disposable leaves even if an assertion panics mid-test.
struct LeafDirs {
    plugins: PathBuf,
    ini: PathBuf,
}

impl Drop for LeafDirs {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.plugins);
        let _ = fs::remove_dir_all(&self.ini);
    }
}

#[test]
#[ignore = "requires the installed Steam client and writes two disposable leaf directories"]
fn registry_client_root_and_known_folder_settings_resolve() {
    let roots = client_roots();
    assert!(
        !roots.is_empty(),
        "the installed client writes HKCU\\Software\\Valve\\Steam\\SteamPath"
    );
    for root in &roots {
        assert!(
            root.join("steam.exe").is_file(),
            "client_roots resolved a root without steam.exe: {}",
            root.display()
        );
    }

    // A synthetic library proves manifest discovery independently of a real
    // game install; the prefix is only a directory tree, never a Wine prefix
    // that is executed.
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    let steamapps = client.join("steamapps");
    let title = "Skyrim Special Edition";
    fs::create_dir_all(steamapps.join("common").join(title)).unwrap();
    fs::create_dir_all(
        steamapps
            .join("compatdata")
            .join(APP_ID.to_string())
            .join("pfx/drive_c/users"),
    )
    .unwrap();
    fs::write(
        steamapps.join(format!("appmanifest_{APP_ID}.acf")),
        format!(r#""AppState" {{ "appid" "{APP_ID}" "installdir" "{title}" }}"#),
    )
    .unwrap();
    let scan = scan_libraries(&[client], APP_ID);
    assert!(scan.issues.is_empty(), "{:?}", scan.issues);
    assert_eq!(scan.installs.len(), 1);
    assert_eq!(scan.installs[0].steamapps, steamapps);
    assert_eq!(scan.installs[0].root, steamapps.join("common").join(title));

    // Windows settings are resolved from the known folders, not the Proton
    // prefix, so the synthetic leaf exercises FOLDERID_LocalAppData and
    // FOLDERID_Documents with the same inputs a registration would use.
    let leaves = LeafDirs {
        plugins: known_folder(&FOLDERID_LocalAppData).join(LEAF),
        ini: known_folder(&FOLDERID_Documents)
            .join("My Games")
            .join(LEAF),
    };
    let _ = fs::remove_dir_all(&leaves.plugins);
    let _ = fs::remove_dir_all(&leaves.ini);
    fs::create_dir_all(&leaves.plugins).unwrap();
    fs::create_dir_all(&leaves.ini).unwrap();

    let resolved = settings_paths(&steamapps, APP_ID, LEAF)
        .expect("both verified settings directories resolve");
    assert_eq!(resolved.plugins, leaves.plugins);
    assert_eq!(resolved.ini, leaves.ini);

    // A missing directory is reported as unavailable, never substituted.
    fs::remove_dir_all(&leaves.plugins).unwrap();
    assert!(settings_paths(&steamapps, APP_ID, LEAF).is_none());
    fs::create_dir_all(&leaves.plugins).unwrap();
    fs::remove_dir_all(&leaves.ini).unwrap();
    assert!(settings_paths(&steamapps, APP_ID, LEAF).is_none());
}
