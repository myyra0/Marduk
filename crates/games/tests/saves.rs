#![cfg(any(target_os = "linux", windows))]

use std::fs;
use std::path::Path;

use marduk_games::saves::{
    BUNDLED_SAVE_PATH_DATA, SAVE_PATH_DATA_SCHEMA, SAVE_PATH_DATA_SHA256, SaveEntryError,
    SaveLocation, SaveLocationAvailability, SaveLocationKind, SaveLocationRequest, SaveProfileRef,
    SaveRoot, SaveRootError, save_entries, save_locations, save_path_data_digest,
    save_path_records,
};
use marduk_games::titles::title;
use marduk_games::{SaveCapability, StoreKind};

fn scratch() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

fn request<'a>(
    documents: &'a Path,
    profile: Option<SaveProfileRef<'a>>,
    manual: Option<&'a Path>,
) -> SaveLocationRequest<'a> {
    SaveLocationRequest {
        game_key: "skyrim_se",
        store: StoreKind::Steam,
        native_documents: Some(documents),
        prefix_documents: None,
        profile,
        manual,
    }
}

fn location<'a>(locations: &'a [SaveLocation], kind: SaveLocationKind) -> &'a SaveLocation {
    locations
        .iter()
        .find(|location| location.kind == kind)
        .unwrap_or_else(|| panic!("missing {kind:?} location in {locations:?}"))
}

#[test]
fn save_discovery_distinguishes_missing_profile_and_live_location() {
    let scratch = scratch();
    let documents = scratch.path().join("Documents");
    let native_saves = documents.join("My Games/Skyrim Special Edition/Saves");
    write(&native_saves.join("Save1.ess"), b"save one");
    write(&native_saves.join("Save1.skse"), b"save one co-file");
    write(&native_saves.join("notes.txt"), b"not a save");
    fs::create_dir_all(native_saves.join("nested")).unwrap();

    let profile = scratch.path().join("profiles/A");
    fs::create_dir_all(&profile).unwrap();

    let locations = save_locations(&request(
        &documents,
        Some(SaveProfileRef {
            id: "A",
            root: &profile,
        }),
        None,
    ));

    let native = location(&locations, SaveLocationKind::Native);
    assert_eq!(native.availability, SaveLocationAvailability::Available);
    assert_eq!(native.path, native_saves);

    let profile = location(&locations, SaveLocationKind::Profile);
    assert_eq!(profile.availability, SaveLocationAvailability::Missing);
    assert!(!profile.path.exists(), "a read must not create the row");

    let entries = save_entries(native).expect("the live location lists its save files");
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.relative.as_str())
            .collect::<Vec<_>>(),
        vec!["Save1.ess", "Save1.skse"],
        "subdirectories and unrelated extensions are not entries"
    );
    let before = entries[0].revision;

    write(&native_saves.join("Save1.ess"), b"save one with changes");
    let after = save_entries(native).expect("the location is still readable");
    assert_ne!(
        before, after[0].revision,
        "the observed revision follows the file"
    );

    assert!(matches!(
        save_entries(location(&locations, SaveLocationKind::Profile)),
        Err(SaveEntryError::Unavailable)
    ));
    assert!(
        !profile.path.exists(),
        "listing a missing profile location creates nothing"
    );
}

#[test]
fn decoy_title_does_not_authorize_a_save_location() {
    let scratch = scratch();
    let documents = scratch.path().join("Documents");
    let native_saves = documents.join("My Games/Skyrim Special Edition/Saves");
    write(
        &native_saves.join("Save1.ess"),
        b"the selected installation",
    );

    let decoy = documents.join("My Games/Skyrim Special Edition Decoy/Saves");
    write(&decoy.join("Decoy.ess"), b"same display name, other folder");
    let gog = documents.join("My Games/Skyrim Special Edition GOG/Saves");
    write(&gog.join("Gog.ess"), b"another store");
    let vr = documents.join("My Games/Skyrim VR/Saves");
    write(&vr.join("Vr.ess"), b"another edition");

    let locations = save_locations(&request(&documents, None, None));

    assert_eq!(locations.len(), 1, "only the reviewed store root resolves");
    let native = location(&locations, SaveLocationKind::Native);
    assert_eq!(native.path, native_saves);
    assert_ne!(native.path, decoy);
    assert_ne!(native.path, gog);
    assert_ne!(native.path, vr);

    let entries = save_entries(native).expect("the exact native root lists");
    assert_eq!(
        entries
            .iter()
            .map(|entry| entry.relative.as_str())
            .collect::<Vec<_>>(),
        vec!["Save1.ess"]
    );
    assert_eq!(
        fs::read(decoy.join("Decoy.ess")).unwrap(),
        b"same display name, other folder"
    );
}

#[test]
fn manual_native_alias_is_listed_once() {
    let scratch = scratch();
    let documents = scratch.path().join("Documents");
    let native_saves = documents.join("My Games/Skyrim Special Edition/Saves");
    write(&native_saves.join("Save1.ess"), b"save one");

    let alias = documents.join("My Games/Skyrim Special Edition/../Skyrim Special Edition/Saves");
    let locations = save_locations(&request(&documents, None, Some(&alias)));

    assert_eq!(locations.len(), 1, "an alias is not a second save location");
    assert_eq!(locations[0].kind, SaveLocationKind::Manual);
    assert_eq!(locations[0].path, alias);
    assert_eq!(
        save_entries(&locations[0]).unwrap()[0].relative,
        "Save1.ess"
    );
}

#[test]
fn save_read_never_creates_a_missing_root() {
    let scratch = scratch();
    let documents = scratch.path().join("Documents");
    fs::create_dir_all(&documents).unwrap();
    let native_saves = documents.join("My Games/Skyrim Special Edition/Saves");
    let profile_root = scratch.path().join("profiles/A");
    fs::create_dir_all(&profile_root).unwrap();
    let manual = scratch.path().join("manual-untouched");
    let prefix = scratch.path().join("prefix-documents");

    let mut request = request(
        &documents,
        Some(SaveProfileRef {
            id: "A",
            root: &profile_root,
        }),
        Some(&manual),
    );
    request.prefix_documents = Some(&prefix);

    let locations = save_locations(&request);
    assert_eq!(locations.len(), 4, "each explicit root stays visible");
    for location in &locations {
        assert_eq!(location.availability, SaveLocationAvailability::Missing);
        assert!(
            !location.path.exists(),
            "{} was created",
            location.path.display()
        );
    }

    assert!(matches!(
        save_entries(location(&locations, SaveLocationKind::Native)),
        Err(SaveEntryError::Unavailable)
    ));
    assert!(!native_saves.exists());
    assert!(!manual.exists());
    assert!(!prefix.exists());
    assert!(!profile_root.join("Saves").exists());
}

#[test]
fn bundled_save_path_data_is_versioned_with_provenance_and_hash() {
    assert_eq!(SAVE_PATH_DATA_SCHEMA, 1);

    let mut steam = save_path_records("skyrim_se", StoreKind::Steam);
    let steam = steam.next().expect("Skyrim SE Steam has a record");
    let mut gog = save_path_records("skyrim_se", StoreKind::Gog);
    let gog = gog.next().expect("Skyrim SE GOG has a record");
    let mut vr = save_path_records("skyrimvr", StoreKind::Steam);
    let vr = vr.next().expect("Skyrim VR has a record");

    assert_ne!(steam.root.relative, gog.root.relative);
    assert_ne!(steam.root.relative, vr.root.relative);
    assert_ne!(gog.root.relative, vr.root.relative);
    assert!(
        BUNDLED_SAVE_PATH_DATA
            .iter()
            .any(|record| record.game_key != "skyrimvr"),
        "the data covers a non-VR case"
    );

    for record in BUNDLED_SAVE_PATH_DATA {
        assert!(!record.provenance.source.is_empty());
        assert!(!record.provenance.reviewed.is_empty());
        assert!(!record.provenance.redistribution.is_empty());
        record.root.validate().expect("bundled roots are portable");
    }

    assert_eq!(SAVE_PATH_DATA_SHA256.len(), 64);
    assert!(
        SAVE_PATH_DATA_SHA256
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit()),
        "the frozen digest is lowercase hex"
    );
    assert_eq!(
        save_path_data_digest(),
        SAVE_PATH_DATA_SHA256,
        "bundled save path data changed without updating its frozen digest"
    );
}

#[test]
fn morrowind_keeps_an_install_relative_save_root_without_a_documents_row() {
    let morrowind = title("morrowind").unwrap();
    let SaveCapability::GameRelative(roots) = morrowind.saves() else {
        panic!("Morrowind saves belong to the installation");
    };
    assert_eq!(
        roots.iter().map(|root| root.relative).collect::<Vec<_>>(),
        ["Saves"]
    );
    assert!(
        save_path_records("morrowind", StoreKind::Steam)
            .next()
            .is_none(),
        "an install-relative root must not become Documents/Saves"
    );

    let scratch = scratch();
    let documents = scratch.path().join("Documents");
    fs::create_dir_all(documents.join("Saves")).unwrap();
    let locations = save_locations(&SaveLocationRequest {
        game_key: "morrowind",
        store: StoreKind::Steam,
        native_documents: Some(&documents),
        prefix_documents: None,
        profile: None,
        manual: None,
    });
    assert!(locations.is_empty(), "{locations:?}");
}

#[test]
fn new_california_has_only_its_gog_save_row() {
    assert!(
        save_path_records("falloutnc", StoreKind::Steam)
            .next()
            .is_none(),
        "New California has no Steam identity"
    );
    assert_eq!(
        save_path_records("falloutnc", StoreKind::Gog)
            .map(|record| record.root.relative)
            .collect::<Vec<_>>(),
        ["My Games/FalloutNV GOG/Saves"]
    );
}

#[test]
fn definition_save_roots_are_data_only_and_reject_unportable_values() {
    let title = title("skyrim_se").expect("the built-in title exists");
    let SaveCapability::Documents(save_roots) = title.saves() else {
        panic!("Skyrim saves belong under Documents");
    };
    assert!(!save_roots.is_empty(), "save roots are declared");
    for root in save_roots {
        root.validate().expect("the declared root is portable");
    }

    let identity = save_roots[0].location_identity(SaveLocationKind::Native);
    assert_eq!(
        identity.as_str(),
        "native:My Games/Skyrim Special Edition/Saves",
        "location identity carries no definition revision or display name"
    );

    for (value, expected) in [
        (r"/saves", SaveRootError::Absolute),
        (r"C:\saves", SaveRootError::Absolute),
        (r"..\saves", SaveRootError::ParentTraversal),
        ("My Games/../../saves", SaveRootError::ParentTraversal),
        (
            "https://example.invalid/saves",
            SaveRootError::RemoteTransport,
        ),
        ("My Games//Saves", SaveRootError::ParentTraversal),
        ("", SaveRootError::Empty),
    ] {
        assert_eq!(
            SaveRoot::new(value, &["ess"]),
            Err(expected),
            "{value:?} must be refused"
        );
    }
    assert!(SaveRoot::new("My Games/Game/Saves", &[]).is_err());
    assert!(SaveRoot::new("My Games/Game/Saves", &["e.ss"]).is_err());
}
