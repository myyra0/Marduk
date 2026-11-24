use std::{fs, path::PathBuf};

use marduk_platform::steam::{SteamIssueKind, scan_libraries};
use tempfile::TempDir;

const SKYRIM_SE: u32 = 489830;
const MANIFEST: &str = "appmanifest_489830.acf";
const TITLE: &str = "Skyrim Special Edition";

struct Fixture {
    _temp: TempDir,
    client: PathBuf,
    library: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path().join("client");
        let library = temp.path().join("library");
        let client_apps = client.join("steamapps");
        let library_apps = library.join("steamapps");
        fs::create_dir_all(client_apps.join("compatdata/489830")).unwrap();
        fs::create_dir_all(library_apps.join("common").join(TITLE)).unwrap();
        let vdf_path = |path: &PathBuf| path.to_str().unwrap().replace('\\', "\\\\");
        fs::write(
            client_apps.join("libraryfolders.vdf"),
            format!(
                r#""libraryfolders" {{ "0" {{ "path" "{}" }} "1" {{ "path" "{}" "apps" {{ "489830" "1" }} }} }}"#,
                vdf_path(&client),
                vdf_path(&library),
            ),
        )
        .unwrap();
        fs::write(
            library_apps.join(MANIFEST),
            r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
        )
        .unwrap();
        Self {
            _temp: temp,
            client,
            library,
        }
    }
}

#[test]
fn discovers_second_library_from_manifest() {
    let fixture = Fixture::new();
    let scan = scan_libraries(&[fixture.client], SKYRIM_SE);
    let steamapps = fixture.library.join("steamapps");
    assert_eq!(scan.installs.len(), 1);
    assert_eq!(scan.installs[0].root, steamapps.join("common").join(TITLE));
    assert_eq!(scan.installs[0].steamapps, steamapps);
    assert!(scan.issues.is_empty(), "a missing manifest is not an issue");
}

#[test]
fn invalid_manifest_does_not_hide_other_library() {
    let fixture = Fixture::new();
    let manifest = fixture.client.join("steamapps").join(MANIFEST);
    fs::write(
        &manifest,
        r#""AppState" { "appid" "489830" "installdir" ".." }"#,
    )
    .unwrap();

    let scan = scan_libraries(&[fixture.client], SKYRIM_SE);
    assert_eq!(scan.installs.len(), 1);
    assert_eq!(
        scan.installs[0].root,
        fixture.library.join("steamapps/common").join(TITLE)
    );
    assert_eq!(scan.issues.len(), 1);
    assert_eq!(scan.issues[0].path, manifest);
    assert!(matches!(
        scan.issues[0].kind,
        SteamIssueKind::InvalidMetadata
    ));
}

#[test]
fn reads_legacy_library_entries_and_comments() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    let library = temp.path().join("legacy-library");
    let client_apps = client.join("steamapps");
    let library_apps = library.join("steamapps");
    fs::create_dir_all(&client_apps).unwrap();
    fs::create_dir_all(library_apps.join("common").join(TITLE)).unwrap();
    fs::write(
        client_apps.join("libraryfolders.vdf"),
        format!(
            "// written by an older client\n\"libraryfolders\"\n{{\n  \"TimeNextStatsReport\" \"1\"\n  \"1\" \"{}\"\n}}\n",
            library.to_str().unwrap().replace('\\', "\\\\"),
        ),
    )
    .unwrap();
    fs::write(
        library_apps.join(MANIFEST),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();

    let scan = scan_libraries(&[client], SKYRIM_SE);
    assert_eq!(scan.installs.len(), 1);
    assert_eq!(
        scan.installs[0].root,
        library_apps.join("common").join(TITLE)
    );
    assert!(scan.issues.is_empty());
}

#[test]
fn refuses_metadata_outside_the_documented_limits() {
    const LIMIT: usize = 1024 * 1024;

    let oversized = tempfile::tempdir().unwrap();
    let manifest = oversized.path().join("steamapps").join(MANIFEST);
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    let mut bytes =
        Vec::from(br#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#);
    bytes.resize(LIMIT + 1, b' ');
    fs::write(&manifest, bytes).unwrap();
    let scan = scan_libraries(&[oversized.path().to_path_buf()], SKYRIM_SE);
    assert!(scan.installs.is_empty());
    assert_eq!(scan.issues.len(), 1);
    assert_eq!(scan.issues[0].path, manifest);
    assert!(matches!(
        scan.issues[0].kind,
        SteamIssueKind::InvalidMetadata
    ));

    let deep = tempfile::tempdir().unwrap();
    let manifest = deep.path().join("steamapps").join(MANIFEST);
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    let mut document =
        String::from(r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" "#);
    for _ in 0..8 {
        document.push_str("\"a\" { ");
    }
    for _ in 0..8 {
        document.push_str("} ");
    }
    document.push('}');
    fs::write(&manifest, document).unwrap();
    let scan = scan_libraries(&[deep.path().to_path_buf()], SKYRIM_SE);
    assert!(scan.installs.is_empty());
    assert_eq!(scan.issues.len(), 1);
    assert!(matches!(
        scan.issues[0].kind,
        SteamIssueKind::InvalidMetadata
    ));

    let other_app = tempfile::tempdir().unwrap();
    let manifest = other_app.path().join("steamapps").join(MANIFEST);
    fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    fs::write(
        &manifest,
        r#""AppState" { "appid" "489831" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    let scan = scan_libraries(&[other_app.path().to_path_buf()], SKYRIM_SE);
    assert!(scan.installs.is_empty());
    assert_eq!(scan.issues.len(), 1);
    assert!(matches!(
        scan.issues[0].kind,
        SteamIssueKind::InvalidMetadata
    ));
}

#[test]
fn identical_client_roots_are_visited_once() {
    let temp = tempfile::tempdir().unwrap();
    let client = temp.path().join("client");
    fs::create_dir_all(client.join("steamapps")).unwrap();
    fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        "not a Valve document",
    )
    .unwrap();

    let scan = scan_libraries(&[client.clone(), client], SKYRIM_SE);
    assert!(scan.installs.is_empty());
    assert_eq!(scan.issues.len(), 1, "one path is one observation");
}
