//! M2-P01 wire witnesses for editable, file-backed profiles.
//!
//! These drive the typed `Request`/`Envelope` dispatcher only. Documents live
//! under `<app>/profiles/<profileId>/` and installed payload under
//! `<app>/mods/<modId>/`; every expected path is derived from the app root and
//! the IDs the wire returns, never from a new Rust API.

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{Code, Envelope, Request, Workspace};
use rusqlite::Connection;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

const TITLE: &str = "Skyrim Special Edition";
const SQL_MIRROR_NAME: &str = "MirrorCheckLivesOnlyInTheDocument";
const SQL_MIRROR_NOTE: &str = "sql-mirror-marker-7f3d";

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join(TITLE);
        fs::create_dir_all(game.join("Data/textures")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"fixture\n").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        Self {
            temp,
            app,
            game,
            workspace,
        }
    }

    fn reopen(&self) -> Workspace {
        Workspace::open(&self.app).unwrap()
    }
}

fn profile_file(app: &Path, profile: &str, name: &str) -> PathBuf {
    app.join("profiles").join(profile).join(name)
}

fn mod_dir(app: &Path, id: &str) -> PathBuf {
    app.join("mods").join(id)
}

fn send(workspace: &mut Workspace, op: &str, args: Value) -> Envelope<Value> {
    let request: Request = serde_json::from_value(json!({ "op": op, "args": args }))
        .unwrap_or_else(|error| panic!("wire op {op:?} does not decode in this tree: {error}"));
    workspace.dispatch(request)
}

fn ok(workspace: &mut Workspace, op: &str, args: Value) -> Value {
    match send(workspace, op, args) {
        Envelope::Ok { result } => result,
        Envelope::Error { error } => panic!("{op} failed: {error:?}"),
    }
}

fn err(workspace: &mut Workspace, op: &str, args: Value) -> Value {
    match send(workspace, op, args) {
        Envelope::Ok { result } => panic!("{op} succeeded unexpectedly: {result}"),
        Envelope::Error { error } => serde_json::to_value(error).unwrap(),
    }
}

#[track_caller]
fn expect_code(error: &Value, expected: &str) {
    assert_eq!(
        error["code"].as_str().unwrap_or_default(),
        expected,
        "unexpected refusal: {error}"
    );
}

fn expect_error(workspace: &mut Workspace, op: &str, args: Value, expected: &str) -> Value {
    let error = err(workspace, op, args);
    expect_code(&error, expected);
    error
}

fn message(error: &Value) -> &str {
    error["message"].as_str().unwrap_or_default()
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn read(path: &Path) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// Canonical positive decimal string, bounded by `i64::MAX` on the wire.
fn canonical_id(value: &str) -> u64 {
    let parsed: u64 = value
        .parse()
        .unwrap_or_else(|_| panic!("not a decimal wire ID: {value:?}"));
    assert_eq!(
        parsed.to_string(),
        value,
        "wire ID is not canonical: {value:?}"
    );
    assert!(parsed > 0, "wire ID must be positive: {value:?}");
    assert!(
        parsed <= i64::MAX as u64,
        "wire ID exceeds i64::MAX: {value:?}"
    );
    parsed
}

fn import_available(workspace: &mut Workspace) -> bool {
    ok(workspace, "status", json!({}))["availability"]["import"]["available"] == json!(true)
}

/// On an unqualified volume the staging gate is the only answer an import
/// preview can give; assert that instead of letting the test fail later.
fn assert_unqualified_stage(workspace: &mut Workspace, temp: &Path) {
    let zip = temp.join("unqualified.zip");
    fs::write(
        &zip,
        ClassicZip::new(&[Record::file(b"unqualified.txt", b"bytes")]).bytes,
    )
    .unwrap();
    let profile = ok(workspace, "status", json!({}))["profile"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    expect_error(
        workspace,
        "import_preview",
        json!({
            "archive": zip.to_str().unwrap(),
            "profileId": profile,
            "at": "0000000000000000000000000000000000000000000000000000000000000000",
            "target": { "kind": "append", "name": "Unqualified" },
        }),
        Code::StageUnavailable.as_str(),
    );
}

fn profile_view(workspace: &mut Workspace, profile: &str) -> Value {
    ok(workspace, "profile_view", json!({ "profileId": profile }))
}

fn header_at(workspace: &mut Workspace, profile: &str) -> String {
    profile_view(workspace, profile)["profile"]["at"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn modlist_at(workspace: &mut Workspace, profile: &str) -> String {
    profile_view(workspace, profile)["modlistAt"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn token(workspace: &mut Workspace) -> String {
    let status = ok(workspace, "status", json!({}));
    status["profile"]["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("status carries no profile token: {status}"))
        .to_owned()
}

fn edit(workspace: &mut Workspace, profile: &str, at: &str, edit: Value) -> Value {
    ok(
        workspace,
        "edit_modlist",
        json!({ "profileId": profile, "at": at, "edit": edit }),
    )
}

/// Append one empty mod row through the wire and return its row ID and mod ID.
fn create_empty(workspace: &mut Workspace, profile: &str, name: &str) -> (String, String) {
    let at = modlist_at(workspace, profile);
    let view = edit(
        workspace,
        profile,
        &at,
        json!({ "kind": "create_empty", "name": name }),
    );
    let rows = view["rows"].as_array().unwrap();
    let row = rows.last().expect("create_empty appends a row");
    (
        row["memberId"].as_str().unwrap().to_owned(),
        row["modId"].as_str().unwrap().to_owned(),
    )
}

fn row_ids(view: &Value) -> Vec<String> {
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["memberId"].as_str().unwrap().to_owned())
        .collect()
}

fn row_metadata(row: &Value) -> Value {
    let mut fields = row.as_object().unwrap().clone();
    fields.remove("memberId");
    fields.remove("modId");
    Value::Object(fields)
}

fn mod_at<'a>(view: &'a Value, member: &str) -> &'a Value {
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["memberId"].as_str() == Some(member))
        .unwrap_or_else(|| panic!("row {member} is not in {view}"))
}

/// A stable native identity, so a copy or a hand edit cannot silently replace
/// the registered directory.
fn directory_identity(path: &Path) -> marduk_core::root_identity::RootIdentity {
    marduk_platform::effects::directory_identity(path).expect("an identity for a real directory")
}

/// Paths and exact bytes below `root`, so a refused request can be shown to
/// have written nothing into the game tree.
fn tree(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    fn walk(base: &Path, directory: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        let mut entries: Vec<_> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap())
            .collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let path = entry.path();
            let relative = path.strip_prefix(base).unwrap().to_path_buf();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                out.push((relative, b"<dir>".to_vec()));
                walk(base, &path, out);
            } else if metadata.file_type().is_symlink() {
                out.push((
                    relative,
                    format!("<link:{}>", fs::read_link(&path).unwrap().display()).into_bytes(),
                ));
            } else {
                out.push((relative, read(&path)));
            }
        }
    }

    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

/// The catalog plus its write-ahead log, so a membership mirror committed but
/// not yet checkpointed is still visible to the absence witness.
fn catalog_bytes(app: &Path) -> Vec<u8> {
    let mut bytes = Vec::new();
    for name in ["catalog.sqlite3", "catalog.sqlite3-wal"] {
        if let Ok(data) = fs::read(app.join(name)) {
            bytes.extend_from_slice(&data);
        }
    }
    bytes
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

fn setup(fixture: &mut Fixture) -> String {
    let args = json!({ "gameDir": fixture.game.to_str().unwrap() });
    let status = ok(&mut fixture.workspace, "setup", args);
    status["installation"]["id"].as_str().unwrap().to_owned()
}

fn create_profile(workspace: &mut Workspace, installation: &str, name: &str) -> Value {
    ok(
        workspace,
        "create_profile",
        json!({ "installationId": installation, "name": name }),
    )
}

#[test]
fn profile_edits_persist_without_sql_mirroring() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;

    let headers = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation }),
    );
    assert_eq!(headers.as_array().unwrap().len(), 1);
    let default = headers[0].clone();
    assert_eq!(default["isDefault"], json!(true));
    assert_eq!(default["hidden"], json!(false));
    assert_eq!(default["locked"], json!(false));
    let default_id = default["id"].as_str().unwrap().to_owned();
    canonical_id(&default_id);
    assert_eq!(
        default["at"],
        json!(sha256_hex(&read(&profile_file(
            &fixture.app,
            &default_id,
            "profile.toml"
        ))))
    );

    let created = create_profile(workspace, &installation, SQL_MIRROR_NAME);
    let profile = created["profile"].clone();
    let profile_id = profile["id"].as_str().unwrap().to_owned();
    assert_ne!(profile_id, default_id);
    canonical_id(&profile_id);
    assert_eq!(profile["installationId"], json!(installation));
    assert_eq!(profile["name"], json!(SQL_MIRROR_NAME));
    assert_eq!(profile["isDefault"], json!(false));
    assert_eq!(profile["hidden"], json!(false));
    assert_eq!(profile["locked"], json!(false));
    assert!(created["rows"].as_array().unwrap().is_empty());
    assert_eq!(
        profile["at"],
        json!(sha256_hex(&read(&profile_file(
            &fixture.app,
            &profile_id,
            "profile.toml"
        ))))
    );
    assert_eq!(
        created["modlistAt"],
        json!(sha256_hex(&read(&profile_file(
            &fixture.app,
            &profile_id,
            "modlist.toml"
        ))))
    );
    let stale_header_at = profile["at"].as_str().unwrap().to_owned();
    let stale_modlist_at = created["modlistAt"].as_str().unwrap().to_owned();

    // A wire edit is the state a SQL mirror would persist; the note marker is
    // document-only by contract.
    let (member, mod_id) = create_empty(workspace, &profile_id, "Textures");
    let at = modlist_at(workspace, &profile_id);
    let with_note = edit(
        workspace,
        &profile_id,
        &at,
        json!({
            "kind": "set_member",
            "memberId": member,
            "patch": { "name": "Textures", "notes": SQL_MIRROR_NOTE },
        }),
    );
    assert_eq!(with_note["rows"][0]["notes"], json!(SQL_MIRROR_NOTE));

    // Hand edits are current state: rename and hide the header, enable the row
    // and rename it on disk, with the exact bytes the contract describes.
    let hand_profile = "name = \"Hand\"\nhidden = true\nlocked = false\n";
    let hand_modlist = format!(
        "[[rows]]\nkind = \"mod\"\nmember_id = {member}\nmod_id = {mod_id}\n\
         name = \"HandTextures\"\nenabled = true\nnotes = \"\"\nurl = \"\"\n"
    );
    let profile_path = profile_file(&fixture.app, &profile_id, "profile.toml");
    let modlist_path = profile_file(&fixture.app, &profile_id, "modlist.toml");
    fs::write(&profile_path, hand_profile.as_bytes()).unwrap();
    fs::write(&modlist_path, hand_modlist.as_bytes()).unwrap();

    let selected = ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": profile_id }),
    );
    assert_eq!(selected["profile"]["id"], json!(profile_id));
    assert_eq!(selected["profile"]["name"], json!("Hand"));
    assert_eq!(selected["profile"]["hidden"], json!(true));
    assert_eq!(
        selected["profile"]["at"],
        json!(sha256_hex(hand_profile.as_bytes()))
    );
    assert_eq!(
        selected["modlistAt"],
        json!(sha256_hex(hand_modlist.as_bytes()))
    );
    let rows = selected["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["kind"], json!("mod"));
    assert_eq!(rows[0]["memberId"], json!(member));
    assert_eq!(rows[0]["modId"], json!(mod_id));
    assert_eq!(rows[0]["name"], json!("HandTextures"));
    assert_eq!(rows[0]["enabled"], json!(true));
    assert_eq!(rows[0]["notes"], json!(""));

    // Refresh rereads the documents instead of returning a projection.
    let refreshed = profile_view(workspace, &profile_id);
    assert_eq!(refreshed, selected);

    // No current membership or name/notes mirror in SQL. The registration row
    // may hold the IDs, but not the editable state.
    let sql = catalog_bytes(&fixture.app);
    assert!(
        !contains(&sql, SQL_MIRROR_NAME),
        "the catalog stored an editable profile name"
    );
    assert!(
        !contains(&sql, SQL_MIRROR_NOTE),
        "the catalog stored editable row notes"
    );

    // A reopen reloads the same registrations and document bytes.
    let mut reopened = fixture.reopen();
    let reread = profile_view(&mut reopened, &profile_id);
    assert_eq!(reread, selected);
    let headers = ok(
        &mut reopened,
        "list_profiles",
        json!({ "installationId": installation }),
    );
    let ids: Vec<&str> = headers
        .as_array()
        .unwrap()
        .iter()
        .map(|header| header["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&default_id.as_str()));
    assert!(ids.contains(&profile_id.as_str()));

    // Stale tokens never rewrite either document.
    let before = read(&profile_path);
    let error = expect_error(
        &mut reopened,
        "edit_profile",
        json!({
            "profileId": profile_id,
            "at": stale_header_at,
            "patch": { "name": "Stale" },
        }),
        Code::StalePlan.as_str(),
    );
    assert_eq!(error["code"].as_str(), Some(Code::StalePlan.as_str()));
    assert_eq!(read(&profile_path), before);

    let before = read(&modlist_path);
    let error = expect_error(
        &mut reopened,
        "edit_modlist",
        json!({
            "profileId": profile_id,
            "at": stale_modlist_at,
            "edit": { "kind": "add_separator", "name": "Stale" },
        }),
        Code::StalePlan.as_str(),
    );
    assert_eq!(error["code"].as_str(), Some(Code::StalePlan.as_str()));
    assert_eq!(read(&modlist_path), before);

    // Unknown app fields and malformed TOML are reported with the real path and
    // are neither rewritten nor reseeded.
    let with_unknown = format!("{hand_profile}mystery = 1\n");
    fs::write(&profile_path, with_unknown.as_bytes()).unwrap();
    let error = expect_error(
        &mut reopened,
        "profile_view",
        json!({ "profileId": profile_id }),
        "InvalidProfileFile",
    );
    assert!(
        message(&error).contains(profile_path.to_str().unwrap()),
        "unknown-field refusal names no path: {error}"
    );
    assert_eq!(read(&profile_path), with_unknown.as_bytes());

    let malformed = b"name = [\n";
    fs::write(&profile_path, malformed).unwrap();
    let error = expect_error(
        &mut reopened,
        "profile_view",
        json!({ "profileId": profile_id }),
        "InvalidProfileFile",
    );
    assert!(
        message(&error).contains(profile_path.to_str().unwrap()),
        "malformed refusal names no path: {error}"
    );
    assert_eq!(read(&profile_path), malformed);

    fs::remove_file(&modlist_path).unwrap();
    fs::write(&profile_path, hand_profile.as_bytes()).unwrap();
    let error = expect_error(
        &mut reopened,
        "profile_view",
        json!({ "profileId": profile_id }),
        "InvalidProfileFile",
    );
    assert!(
        message(&error).contains(modlist_path.to_str().unwrap()),
        "missing-document refusal names no path: {error}"
    );
    assert!(
        !modlist_path.exists(),
        "a missing registered document is never reseeded"
    );

    // An unusable selected profile does not block status, Restore, Recover or
    // operation reads.
    let status = ok(&mut reopened, "status", json!({}));
    assert_eq!(status["profile"], Value::Null);
    assert_eq!(status["profileError"]["code"], json!("InvalidProfileFile"));
    assert!(
        message(&status["profileError"]).contains(profile_path.to_str().unwrap()),
        "status names no profile path: {status}"
    );
    let restore = ok(
        &mut reopened,
        "restore",
        json!({ "installationId": installation }),
    );
    assert_eq!(restore["outcome"], json!("noActiveDeployment"));
    let recovered = ok(
        &mut reopened,
        "recover",
        json!({ "installationId": installation }),
    );
    assert_eq!(recovered, Value::Null);
    let error = err(&mut reopened, "operation", json!({ "operationId": "1" }));
    expect_code(&error, Code::UnknownOperation.as_str());
}

#[test]
fn copies_keep_shared_mods_but_independent_rows() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;

    let source = create_profile(workspace, &installation, "Source");
    let source_id = source["profile"]["id"].as_str().unwrap().to_owned();
    assert!(source["rows"].as_array().unwrap().is_empty());

    let (member_a, mod_a) = create_empty(workspace, &source_id, "Alpha");
    let (member_b, mod_b) = create_empty(workspace, &source_id, "Beta");
    canonical_id(&member_a);
    canonical_id(&member_b);
    canonical_id(&mod_a);
    canonical_id(&mod_b);
    assert_ne!(mod_a, mod_b);

    // An empty mod is a registered, published empty directory with no
    // installed revision.
    for id in [&mod_a, &mod_b] {
        let directory = mod_dir(&fixture.app, id);
        assert!(directory.is_dir(), "registered folder {id} is missing");
        assert_eq!(
            fs::read_dir(&directory).unwrap().count(),
            0,
            "a fresh empty mod holds no files"
        );
    }
    let revisions = fixture.app.join("revisions");
    let revision_dirs = fs::read_dir(&revisions).map(|dir| dir.count()).unwrap_or(0);
    assert_eq!(revision_dirs, 0, "empty mods have no installed revision");

    // Populate both by hand; copying shares these folders, not the bytes.
    let textures_a = mod_dir(&fixture.app, &mod_a).join("textures");
    fs::create_dir_all(&textures_a).unwrap();
    fs::write(textures_a.join("stone.dds"), b"stone").unwrap();
    let textures_b = mod_dir(&fixture.app, &mod_b).join("textures");
    fs::create_dir_all(&textures_b).unwrap();
    fs::write(textures_b.join("wood.dds"), b"wood").unwrap();

    let at = modlist_at(workspace, &source_id);
    let view = edit(
        workspace,
        &source_id,
        &at,
        json!({ "kind": "set_enabled", "memberIds": [member_a], "enabled": true }),
    );
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &source_id,
        &at,
        json!({ "kind": "set_enabled", "memberIds": [member_b], "enabled": false }),
    );
    assert_eq!(mod_at(&view, &member_a)["enabled"], json!(true));
    assert_eq!(mod_at(&view, &member_b)["enabled"], json!(false));
    let source_rows = view["rows"].clone();

    let source_profile_bytes = read(&profile_file(&fixture.app, &source_id, "profile.toml"));
    let source_modlist_bytes = read(&profile_file(&fixture.app, &source_id, "modlist.toml"));
    let source_loadorder = read(&profile_file(&fixture.app, &source_id, "loadorder.txt"));
    let identity_a = directory_identity(&mod_dir(&fixture.app, &mod_a));
    let identity_b = directory_identity(&mod_dir(&fixture.app, &mod_b));

    let copy = ok(
        workspace,
        "copy_profile",
        json!({ "profileId": source_id, "name": "Copy" }),
    );
    let copy_profile = copy["profile"].clone();
    let copy_id = copy_profile["id"].as_str().unwrap().to_owned();
    assert_ne!(copy_id, source_id);
    canonical_id(&copy_id);
    assert_eq!(copy_profile["name"], json!("Copy"));
    assert_eq!(copy_profile["isDefault"], json!(false));
    assert_eq!(copy_profile["hidden"], json!(false));
    assert_eq!(copy_profile["locked"], json!(false));
    assert_eq!(
        copy["modlistAt"],
        json!(sha256_hex(&read(&profile_file(
            &fixture.app,
            &copy_id,
            "modlist.toml"
        ))))
    );
    assert_eq!(
        copy_profile["at"],
        json!(sha256_hex(&read(&profile_file(
            &fixture.app,
            &copy_id,
            "profile.toml"
        ))))
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &copy_id, "loadorder.txt")),
        source_loadorder,
        "loadorder.txt is copied as text"
    );

    let copy_rows = copy["rows"].as_array().unwrap();
    assert_eq!(copy_rows.len(), 2);
    assert_eq!(copy_rows[0]["modId"], json!(mod_a));
    assert_eq!(copy_rows[1]["modId"], json!(mod_b));
    assert_eq!(copy_rows[0]["enabled"], json!(true));
    assert_eq!(copy_rows[1]["enabled"], json!(false));
    assert_eq!(row_metadata(&copy_rows[0]), row_metadata(&source_rows[0]));
    assert_eq!(row_metadata(&copy_rows[1]), row_metadata(&source_rows[1]));
    let copy_member_a = copy_rows[0]["memberId"].as_str().unwrap().to_owned();
    let copy_member_b = copy_rows[1]["memberId"].as_str().unwrap().to_owned();
    assert_ne!(copy_member_a, member_a);
    assert_ne!(copy_member_b, member_b);
    assert_ne!(copy_member_a, copy_member_b);
    assert_eq!(
        row_ids(&copy),
        vec![copy_member_a.clone(), copy_member_b.clone()]
    );

    // Rename and toggle in the copy only; they are independent rows over the
    // same mods.
    let at = copy["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &copy_id,
        &at,
        json!({
            "kind": "set_member",
            "memberId": copy_member_a,
            "patch": { "name": "Renamed" },
        }),
    );
    assert_eq!(view["rows"][0]["name"], json!("Renamed"));
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &copy_id,
        &at,
        json!({ "kind": "set_enabled", "memberIds": [copy_member_b], "enabled": true }),
    );
    assert_eq!(view["rows"][1]["enabled"], json!(true));
    assert_eq!(view["rows"][0]["name"], json!("Renamed"));
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &copy_id,
        &at,
        json!({ "kind": "remove", "memberIds": [copy_member_a] }),
    );
    assert_eq!(row_ids(&view), vec![copy_member_b.clone()]);

    // Removing a copy's membership changes no shared bytes and no original row.
    assert_eq!(
        read(&profile_file(&fixture.app, &source_id, "profile.toml")),
        source_profile_bytes
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &source_id, "modlist.toml")),
        source_modlist_bytes
    );
    let source_view = profile_view(workspace, &source_id);
    assert_eq!(source_view["rows"], source_rows);
    assert_eq!(
        source_view["modlistAt"],
        json!(sha256_hex(&source_modlist_bytes))
    );
    assert_eq!(
        read(&mod_dir(&fixture.app, &mod_a).join("textures/stone.dds")),
        b"stone"
    );
    assert_eq!(
        read(&mod_dir(&fixture.app, &mod_b).join("textures/wood.dds")),
        b"wood"
    );
    assert!(mod_dir(&fixture.app, &mod_b).is_dir());
    assert_eq!(
        directory_identity(&mod_dir(&fixture.app, &mod_a)),
        identity_a
    );
    assert_eq!(
        directory_identity(&mod_dir(&fixture.app, &mod_b)),
        identity_b
    );

    // App allocations advance past every ID the copy has seen; a removed row
    // ID is not recycled.
    let highest_member = [
        member_a.as_str(),
        member_b.as_str(),
        copy_member_a.as_str(),
        copy_member_b.as_str(),
    ]
    .iter()
    .map(|id| canonical_id(id))
    .max()
    .unwrap();
    let highest_mod = [mod_a.as_str(), mod_b.as_str()]
        .iter()
        .map(|id| canonical_id(*id))
        .max()
        .unwrap();
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let grown = edit(
        workspace,
        &copy_id,
        &at,
        json!({ "kind": "create_empty", "name": "Fresh" }),
    );
    let fresh = grown["rows"].as_array().unwrap().last().unwrap();
    let fresh_member = fresh["memberId"].as_str().unwrap();
    let fresh_mod = fresh["modId"].as_str().unwrap();
    assert!(canonical_id(fresh_member) > highest_member);
    assert!(canonical_id(fresh_mod) > highest_mod);
    assert_ne!(fresh_member, copy_member_a);
    assert_ne!(fresh_mod, mod_a);
    assert!(mod_dir(&fixture.app, fresh_mod).is_dir());
    assert_eq!(
        fs::read_dir(mod_dir(&fixture.app, fresh_mod))
            .unwrap()
            .count(),
        0
    );

    // The original still has both rows and the same document.
    let source_view = profile_view(workspace, &source_id);
    assert_eq!(source_view["rows"], source_rows);
}

#[test]
fn profile_lifecycle_is_local_to_installation() {
    let mut fixture = Fixture::new();
    let game_b = fixture.temp.path().join("Other Skyrim");
    fs::create_dir_all(game_b.join("Data")).unwrap();
    fs::write(game_b.join("SkyrimSE.exe"), b"fixture\n").unwrap();

    let installation_a = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    let status = ok(
        workspace,
        "setup",
        json!({ "gameDir": game_b.to_str().unwrap() }),
    );
    let installation_b = status["installation"]["id"].as_str().unwrap().to_owned();
    assert_ne!(installation_a, installation_b);

    let headers_a = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    );
    let headers_b = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_b }),
    );
    assert_eq!(headers_a.as_array().unwrap().len(), 1);
    assert_eq!(headers_b.as_array().unwrap().len(), 1);
    let default_a = headers_a[0]["id"].as_str().unwrap().to_owned();
    let default_b = headers_b[0]["id"].as_str().unwrap().to_owned();
    assert_ne!(default_a, default_b);
    assert_eq!(headers_a[0]["isDefault"], json!(true));
    assert_eq!(headers_b[0]["isDefault"], json!(true));

    // A Default cannot be hidden or removed, and the refusal writes nothing.
    let default_profile = read(&profile_file(&fixture.app, &default_a, "profile.toml"));
    expect_error(
        workspace,
        "edit_profile",
        json!({
            "profileId": default_a,
            "at": headers_a[0]["at"],
            "patch": { "hidden": true },
        }),
        Code::InvalidRequest.as_str(),
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &default_a, "profile.toml")),
        default_profile
    );
    expect_error(
        workspace,
        "remove_profile",
        json!({ "profileId": default_a, "at": headers_a[0]["at"] }),
        Code::InvalidRequest.as_str(),
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &default_a, "profile.toml")),
        default_profile
    );

    let profile_a = create_profile(workspace, &installation_a, "A");
    let a = profile_a["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation_a, "profileId": a }),
    );
    let profile_b = create_profile(workspace, &installation_b, "B");
    let b = profile_b["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation_b, "profileId": b }),
    );

    // Selection is scoped: a profile of one installation never serves another.
    expect_error(
        workspace,
        "select_profile",
        json!({ "installationId": installation_b, "profileId": a }),
        Code::InvalidRequest.as_str(),
    );
    expect_error(
        workspace,
        "select_profile",
        json!({ "installationId": installation_a, "profileId": b }),
        Code::InvalidRequest.as_str(),
    );
    ok(
        workspace,
        "select_installation",
        json!({ "installationId": installation_a }),
    );
    assert_eq!(
        ok(workspace, "status", json!({}))["profile"]["id"],
        json!(a)
    );
    ok(
        workspace,
        "select_installation",
        json!({ "installationId": installation_b }),
    );
    assert_eq!(
        ok(workspace, "status", json!({}))["profile"]["id"],
        json!(b)
    );
    ok(
        workspace,
        "select_installation",
        json!({ "installationId": installation_a }),
    );

    // Hiding the selected profile does not change the selection.
    let at = header_at(workspace, &a);
    ok(
        workspace,
        "edit_profile",
        json!({ "profileId": a, "at": at, "patch": { "hidden": true } }),
    );
    let hidden = profile_view(workspace, &a);
    assert_eq!(hidden["profile"]["hidden"], json!(true));
    assert_eq!(
        ok(workspace, "status", json!({}))["profile"]["id"],
        json!(a)
    );
    let hidden_headers = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    );
    assert!(
        hidden_headers
            .as_array()
            .unwrap()
            .iter()
            .any(|header| header["id"] == json!(a) && header["hidden"] == json!(true)),
        "list_profiles includes the hidden registration"
    );

    // The app lock refuses header and modlist edits but allows a separate
    // unlock through edit_profile.
    let at = header_at(workspace, &a);
    ok(
        workspace,
        "edit_profile",
        json!({ "profileId": a, "at": at, "patch": { "locked": true } }),
    );
    let profile_bytes = read(&profile_file(&fixture.app, &a, "profile.toml"));
    let modlist_bytes = read(&profile_file(&fixture.app, &a, "modlist.toml"));
    let at = header_at(workspace, &a);
    expect_error(
        workspace,
        "edit_profile",
        json!({
            "profileId": a,
            "at": at,
            "patch": { "name": "Locked" },
        }),
        "ProfileLocked",
    );
    let at = modlist_at(workspace, &a);
    expect_error(
        workspace,
        "edit_modlist",
        json!({
            "profileId": a,
            "at": at,
            "edit": { "kind": "add_separator", "name": "Locked" },
        }),
        "ProfileLocked",
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &a, "profile.toml")),
        profile_bytes
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &a, "modlist.toml")),
        modlist_bytes
    );
    let at = header_at(workspace, &a);
    let unlocked = ok(
        workspace,
        "edit_profile",
        json!({ "profileId": a, "at": at, "patch": { "locked": false } }),
    );
    assert_eq!(unlocked["locked"], json!(false));
    let at = header_at(workspace, &a);
    let renamed = ok(
        workspace,
        "edit_profile",
        json!({ "profileId": a, "at": at, "patch": { "name": "A renamed" } }),
    );
    assert_eq!(renamed["name"], json!("A renamed"));

    // An unused profile on the same installation is removable and the selected
    // profile is reported unchanged.
    let unused = create_profile(workspace, &installation_a, "Unused");
    let unused_id = unused["profile"]["id"].as_str().unwrap().to_owned();
    let removed = ok(
        workspace,
        "remove_profile",
        json!({ "profileId": unused_id, "at": unused["profile"]["at"] }),
    );
    assert_eq!(removed["removedProfileId"], json!(unused_id));
    assert_eq!(removed["selectedProfileId"], json!(a));

    // A profile with no active generation is removable; selection moves to the
    // installation's Default.
    let game_before = tree(&fixture.game);
    let at = header_at(workspace, &a);
    let removed = ok(
        workspace,
        "remove_profile",
        json!({ "profileId": a, "at": at }),
    );
    assert_eq!(removed["removedProfileId"], json!(a));
    assert_eq!(removed["selectedProfileId"], json!(default_a));
    let status = ok(workspace, "status", json!({}));
    assert_eq!(status["profile"]["id"], json!(default_a));
    assert_eq!(status["activeGenerationId"], Value::Null);
    assert_eq!(tree(&fixture.game), game_before);

    // Only installation A changed: B still selects its own profile.
    let headers_a = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    );
    assert!(
        headers_a
            .as_array()
            .unwrap()
            .iter()
            .all(|header| header["id"] != json!(a))
    );
    let headers_a = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    );
    assert_eq!(headers_a[0]["id"], json!(default_a));
    assert_eq!(headers_a[0]["isDefault"], json!(true));
    assert_eq!(headers_a.as_array().unwrap().len(), 1);
    ok(
        workspace,
        "select_installation",
        json!({ "installationId": installation_b }),
    );
    assert_eq!(
        ok(workspace, "status", json!({}))["profile"]["id"],
        json!(b)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn removing_an_active_profile_is_refused() {
    let mut fixture = Fixture::new();
    let installation_a = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    let headers = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    );
    let default_a = headers[0]["id"].as_str().unwrap().to_owned();

    let profile_a = create_profile(workspace, &installation_a, "A");
    let a = profile_a["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation_a, "profileId": a }),
    );

    // Deploy A from a hand-populated empty mod, then removal is refused while
    // the recorded generation is active.
    let (member, mod_id) = create_empty(workspace, &a, "Live");
    let payload = mod_dir(&fixture.app, &mod_id).join("textures");
    fs::create_dir_all(&payload).unwrap();
    fs::write(payload.join("winner.dds"), b"winner").unwrap();
    let at = modlist_at(workspace, &a);
    let enabled = edit(
        workspace,
        &a,
        &at,
        json!({ "kind": "set_enabled", "memberIds": [member], "enabled": true }),
    );
    assert_eq!(enabled["rows"][0]["enabled"], json!(true));

    let at_revision = token(workspace);
    let preview = ok(
        workspace,
        "deploy_preview",
        json!({
            "atRevision": at_revision,
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    let plan = preview["id"].as_str().unwrap().to_owned();
    let applied = ok(workspace, "deploy_apply", json!({ "planId": plan }));
    assert_eq!(applied["phase"], json!("completed"));
    assert_eq!(
        read(&fixture.game.join("Data/textures/winner.dds")),
        b"winner"
    );
    let active = ok(workspace, "status", json!({}))["activeGenerationId"]
        .as_str()
        .unwrap()
        .to_owned();

    let profile_bytes = read(&profile_file(&fixture.app, &a, "profile.toml"));
    let modlist_bytes = read(&profile_file(&fixture.app, &a, "modlist.toml"));
    let at = header_at(workspace, &a);
    expect_error(
        workspace,
        "remove_profile",
        json!({ "profileId": a, "at": at }),
        "ProfileInUse",
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &a, "profile.toml")),
        profile_bytes
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &a, "modlist.toml")),
        modlist_bytes
    );
    let status = ok(workspace, "status", json!({}));
    assert_eq!(status["activeGenerationId"], json!(active));
    assert_eq!(
        read(&fixture.game.join("Data/textures/winner.dds")),
        b"winner"
    );

    let restored = ok(
        workspace,
        "restore",
        json!({ "installationId": installation_a }),
    );
    assert_eq!(restored["outcome"], json!("operation"));
    assert_eq!(restored["operation"]["phase"], json!("completed"));
    assert_eq!(
        ok(workspace, "status", json!({}))["activeGenerationId"],
        Value::Null
    );
    assert!(!fixture.game.join("Data/textures/winner.dds").exists());

    // A SQL-only preview does not block removal, but its plan never retargets
    // the Default that selection moves to.
    let at_revision = token(workspace);
    let preview = ok(
        workspace,
        "deploy_preview",
        json!({
            "atRevision": at_revision,
            "mode": "linux_hardlink",
            "settings": "assets_only",
        }),
    );
    let stale_plan = preview["id"].as_str().unwrap().to_owned();
    let game_before = tree(&fixture.game);
    let at = header_at(workspace, &a);
    let removed = ok(
        workspace,
        "remove_profile",
        json!({ "profileId": a, "at": at }),
    );
    assert_eq!(removed["removedProfileId"], json!(a));
    assert_eq!(removed["selectedProfileId"], json!(default_a));
    let status = ok(workspace, "status", json!({}));
    assert_eq!(status["profile"]["id"], json!(default_a));
    assert_eq!(status["activeGenerationId"], Value::Null);
    let error = expect_error(
        workspace,
        "deploy_apply",
        json!({ "planId": stale_plan }),
        Code::StalePlan.as_str(),
    );
    assert_eq!(error["code"].as_str(), Some(Code::StalePlan.as_str()));
    assert_eq!(tree(&fixture.game), game_before);
    assert_eq!(
        ok(workspace, "status", json!({}))["activeGenerationId"],
        Value::Null
    );
}

#[test]
fn ordered_rows_respect_locked_separators() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;

    let profile = create_profile(workspace, &installation, "Rows");
    let profile_id = profile["profile"]["id"].as_str().unwrap().to_owned();
    let (member_a, _) = create_empty(workspace, &profile_id, "A");
    let (member_b, _) = create_empty(workspace, &profile_id, "B");
    let at = modlist_at(workspace, &profile_id);
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({ "kind": "add_separator", "name": "Meshes" }),
    );
    let member_s = view["rows"].as_array().unwrap().last().unwrap()["memberId"]
        .as_str()
        .unwrap()
        .to_owned();
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({ "kind": "set_separator", "memberId": member_s, "patch": { "locked": true } }),
    );
    assert_eq!(mod_at(&view, &member_s)["locked"], json!(true));
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({ "kind": "create_empty", "name": "C" }),
    );
    let (member_c, _mod_c) = (
        view["rows"][3]["memberId"].as_str().unwrap().to_owned(),
        view["rows"][3]["modId"].as_str().unwrap().to_owned(),
    );
    assert_eq!(
        row_ids(&view),
        vec![
            member_a.clone(),
            member_b.clone(),
            member_s.clone(),
            member_c.clone()
        ]
    );
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": profile_id }),
    );

    // All mods start disabled so a batch enable is observable per row.
    let at = modlist_at(workspace, &profile_id);
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({
            "kind": "set_enabled",
            "memberIds": [member_a, member_b, member_c],
            "enabled": false,
        }),
    );
    let token_before = token(workspace);
    let bytes_before = read(&profile_file(&fixture.app, &profile_id, "modlist.toml"));

    // Swapping two mod rows around a locked separator keeps every row ID on
    // its side of the separator.
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({
            "kind": "reorder",
            "memberIds": [member_b, member_a, member_s, member_c],
        }),
    );
    assert_eq!(
        row_ids(&view),
        vec![
            member_b.clone(),
            member_a.clone(),
            member_s.clone(),
            member_c.clone()
        ]
    );
    let bytes_after = read(&profile_file(&fixture.app, &profile_id, "modlist.toml"));
    assert_ne!(
        bytes_after, bytes_before,
        "a real reorder writes the document"
    );
    let token_after = token(workspace);
    assert_ne!(
        token_after, token_before,
        "a real reorder changes the token"
    );

    // Crossing the locked separator fails without rewriting or advancing.
    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let error = expect_error(
        workspace,
        "edit_modlist",
        json!({
            "profileId": profile_id,
            "at": at,
            "edit": { "kind": "reorder", "memberIds": [member_c, member_a, member_s, member_b] },
        }),
        Code::InvalidOrder.as_str(),
    );
    assert_eq!(error["code"].as_str(), Some(Code::InvalidOrder.as_str()));
    assert_eq!(
        read(&profile_file(&fixture.app, &profile_id, "modlist.toml")),
        bytes_after
    );
    assert_eq!(token(workspace), token_after);

    // A duplicate row ID is not a permutation.
    let at = modlist_at(workspace, &profile_id);
    expect_error(
        workspace,
        "edit_modlist",
        json!({
            "profileId": profile_id,
            "at": at,
            "edit": { "kind": "reorder", "memberIds": [member_b, member_a, member_s, member_b] },
        }),
        Code::InvalidOrder.as_str(),
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &profile_id, "modlist.toml")),
        bytes_after
    );
    assert_eq!(token(workspace), token_after);

    // Batches touch only the named mod rows.
    let at = modlist_at(workspace, &profile_id);
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({
            "kind": "set_enabled",
            "memberIds": [member_b, member_a],
            "enabled": true,
        }),
    );
    assert_eq!(mod_at(&view, &member_a)["enabled"], json!(true));
    assert_eq!(mod_at(&view, &member_b)["enabled"], json!(true));
    assert_eq!(mod_at(&view, &member_c)["enabled"], json!(false));
    assert_eq!(mod_at(&view, &member_s)["kind"], json!("separator"));
    assert_eq!(mod_at(&view, &member_s)["locked"], json!(true));

    let at = view["modlistAt"].as_str().unwrap().to_owned();
    let before_separator_batch = read(&profile_file(&fixture.app, &profile_id, "modlist.toml"));
    let token_before_separator_batch = token(workspace);
    expect_error(
        workspace,
        "edit_modlist",
        json!({
            "profileId": profile_id,
            "at": at,
            "edit": { "kind": "set_enabled", "memberIds": [member_s], "enabled": true },
        }),
        Code::InvalidRequest.as_str(),
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &profile_id, "modlist.toml")),
        before_separator_batch
    );
    assert_eq!(token(workspace), token_before_separator_batch);

    let at = modlist_at(workspace, &profile_id);
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({ "kind": "remove", "memberIds": [member_a] }),
    );
    assert_eq!(
        row_ids(&view),
        vec![member_b.clone(), member_s.clone(), member_c.clone()]
    );
    assert_eq!(mod_at(&view, &member_b)["enabled"], json!(true));

    // The retained `order` route sees the same locked separator, takes only
    // mod rows, and a byte-identical no-op keeps the token.
    let (member_d, mod_d) = create_empty(workspace, &profile_id, "D");
    canonical_id(&mod_d);
    let token_before = token(workspace);
    let bytes_before = read(&profile_file(&fixture.app, &profile_id, "modlist.toml"));
    let error = expect_error(
        workspace,
        "order",
        json!({
            "atRevision": token_before,
            "memberIds": [member_d, member_b, member_c],
        }),
        Code::InvalidOrder.as_str(),
    );
    assert_eq!(error["code"].as_str(), Some(Code::InvalidOrder.as_str()));
    assert_eq!(
        read(&profile_file(&fixture.app, &profile_id, "modlist.toml")),
        bytes_before
    );
    assert_eq!(token(workspace), token_before);

    let moved = ok(
        workspace,
        "order",
        json!({
            "atRevision": token_before,
            "memberIds": [member_b, member_d, member_c],
        }),
    );
    let moved_ids: Vec<&str> = moved["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        moved_ids,
        vec![member_b.as_str(), member_d.as_str(), member_c.as_str()]
    );
    let token_moved = token(workspace);
    assert_ne!(token_moved, token_before);
    let bytes_moved = read(&profile_file(&fixture.app, &profile_id, "modlist.toml"));

    let no_op = ok(
        workspace,
        "order",
        json!({
            "atRevision": token_moved,
            "memberIds": [member_b, member_d, member_c],
        }),
    );
    let no_op_ids: Vec<&str> = no_op["members"]
        .as_array()
        .unwrap()
        .iter()
        .map(|member| member["id"].as_str().unwrap())
        .collect();
    assert_eq!(no_op_ids, moved_ids);
    assert_eq!(token(workspace), token_moved);
    assert_eq!(
        read(&profile_file(&fixture.app, &profile_id, "modlist.toml")),
        bytes_moved
    );

    // The locked separator itself never moves through either route.
    let at = modlist_at(workspace, &profile_id);
    let view = edit(
        workspace,
        &profile_id,
        &at,
        json!({
            "kind": "reorder",
            "memberIds": [member_b, member_s, member_d, member_c],
        }),
    );
    assert_eq!(
        row_ids(&view),
        vec![
            member_b.clone(),
            member_s.clone(),
            member_d.clone(),
            member_c.clone()
        ]
    );
}

#[cfg(target_os = "linux")]
fn steam_tree(temp: &Path, name: &str) -> (PathBuf, PathBuf) {
    let client = temp.join(format!("steam-{name}"));
    let library = temp.join(format!("library-{name}"));
    let steamapps = library.join("steamapps");
    let game = steamapps.join("common").join(TITLE);
    fs::create_dir_all(game.join("Data")).unwrap();
    fs::write(game.join("SkyrimSE.exe"), b"fixture\n").unwrap();
    fs::create_dir_all(client.join("steamapps")).unwrap();
    fs::write(
        steamapps.join("appmanifest_489830.acf"),
        r#""AppState" { "appid" "489830" "installdir" "Skyrim Special Edition" }"#,
    )
    .unwrap();
    fs::write(
        client.join("steamapps/libraryfolders.vdf"),
        format!(
            r#""libraryfolders" {{ "0" {{ "path" "{}" }} }}"#,
            library.to_str().unwrap()
        ),
    )
    .unwrap();
    (client, library)
}

#[cfg(target_os = "linux")]
fn settings_root(library: &Path) -> PathBuf {
    library
        .join("steamapps/compatdata/489830/pfx/drive_c/users/steamuser/Documents/My Games")
        .join(TITLE)
}

#[cfg(target_os = "linux")]
fn seed_ini(library: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    // A verified settings binding needs both the plugins and INI directories;
    // one without the other is unavailable by contract.
    let user = library.join("steamapps/compatdata/489830/pfx/drive_c/users/steamuser");
    fs::create_dir_all(user.join("AppData/Local").join(TITLE)).unwrap();
    let root = settings_root(library);
    fs::create_dir_all(&root).unwrap();
    let path = root.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

#[cfg(target_os = "linux")]
fn setup_steam(workspace: &mut Workspace, client: &Path) -> String {
    let scan = workspace
        .proof()
        .scan_installations(&[client.to_path_buf()])
        .unwrap();
    let scan = serde_json::to_value(scan).unwrap();
    let candidates = scan["candidates"].as_array().unwrap();
    assert_eq!(candidates.len(), 1, "one Steam candidate in this library");
    let selection = candidates[0]["selectionId"].as_str().unwrap().to_owned();
    let status = ok(workspace, "setup", json!({ "selectionId": selection }));
    status["installation"]["id"].as_str().unwrap().to_owned()
}

#[cfg(target_os = "linux")]
#[test]
fn copies_inis_as_opaque_files() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let mut workspace = Workspace::open(&app).unwrap();

    // Installation one: a verified, unowned Proton settings binding exists
    // before the first profile initialization, so the baseline is captured.
    let (client_one, library_one) = steam_tree(temp.path(), "one");
    let live_one = seed_ini(&library_one, "SkyrimPrefs.ini", b"baseline\n");
    let installation_one = setup_steam(&mut workspace, &client_one);

    let headers = ok(
        &mut workspace,
        "list_profiles",
        json!({ "installationId": installation_one }),
    );
    let default_one = headers[0]["id"].as_str().unwrap().to_owned();
    let profile_one = app.join("profiles").join(&default_one);
    assert_eq!(
        read(&profile_one.join("SkyrimPrefs.ini")),
        b"baseline\n",
        "New/Default seeds the captured baseline"
    );
    assert!(
        !profile_one.join("Skyrim.ini").exists(),
        "an absent named INI is not materialized"
    );
    assert!(!profile_one.join("SkyrimCustom.ini").exists());
    let baseline_one = app
        .join("profiles/baselines")
        .join(&installation_one)
        .join("SkyrimPrefs.ini");
    assert_eq!(read(&baseline_one), b"baseline\n");
    assert!(
        !app.join("profiles/baselines")
            .join(&installation_one)
            .join("Skyrim.ini")
            .exists()
    );

    let new = create_profile(&mut workspace, &installation_one, "New");
    let new_id = new["profile"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        read(&app.join("profiles").join(&new_id).join("SkyrimPrefs.ini")),
        b"baseline\n"
    );
    assert!(
        !app.join("profiles")
            .join(&new_id)
            .join("SkyrimCustom.ini")
            .exists()
    );

    // A hand-changed profile INI is opaque text: Copy takes the source bytes,
    // not the baseline and not the live file.
    let a = create_profile(&mut workspace, &installation_one, "A");
    let a_id = a["profile"]["id"].as_str().unwrap().to_owned();
    let a_root = app.join("profiles").join(&a_id);
    fs::write(a_root.join("SkyrimPrefs.ini"), b"changed\n").unwrap();

    let copied = ok(
        &mut workspace,
        "copy_profile",
        json!({ "profileId": a_id, "name": "Copy" }),
    );
    let copy_id = copied["profile"]["id"].as_str().unwrap().to_owned();
    let copy_root = app.join("profiles").join(&copy_id);
    assert_eq!(read(&copy_root.join("SkyrimPrefs.ini")), b"changed\n");
    assert!(!copy_root.join("Skyrim.ini").exists());
    assert!(!copy_root.join("SkyrimCustom.ini").exists());

    // A later live change is never recaptured and never overwrites existing
    // profile INIs.
    fs::write(&live_one, b"live\n").unwrap();
    let c = create_profile(&mut workspace, &installation_one, "C");
    let c_id = c["profile"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        read(&app.join("profiles").join(&c_id).join("SkyrimPrefs.ini")),
        b"baseline\n"
    );
    assert_eq!(read(&a_root.join("SkyrimPrefs.ini")), b"changed\n");
    assert_eq!(read(&copy_root.join("SkyrimPrefs.ini")), b"changed\n");
    assert_eq!(read(&live_one), b"live\n", "profile work never writes live");

    // Installation two: settings are unavailable at first profile creation and
    // become identifiable later; explicit creation captures the later baseline
    // without reseeding the registered profile.
    let (client_two, library_two) = steam_tree(temp.path(), "two");
    let installation_two = setup_steam(&mut workspace, &client_two);
    let headers = ok(
        &mut workspace,
        "list_profiles",
        json!({ "installationId": installation_two }),
    );
    let default_two = headers[0]["id"].as_str().unwrap().to_owned();
    let default_two_root = app.join("profiles").join(&default_two);
    assert!(
        !default_two_root.join("SkyrimPrefs.ini").exists(),
        "an unavailable binding seeds no INI"
    );

    let live_two = seed_ini(&library_two, "SkyrimPrefs.ini", b"late\n");
    let late = create_profile(&mut workspace, &installation_two, "Late");
    let late_id = late["profile"]["id"].as_str().unwrap().to_owned();
    let late_root = app.join("profiles").join(&late_id);
    assert_eq!(
        read(&late_root.join("SkyrimPrefs.ini")),
        b"late\n",
        "explicit creation captures the later verified baseline"
    );
    assert!(
        !default_two_root.join("SkyrimPrefs.ini").exists(),
        "a registered profile is not reseeded by a later capture"
    );
    let baseline_two = app
        .join("profiles/baselines")
        .join(&installation_two)
        .join("SkyrimPrefs.ini");
    assert_eq!(read(&baseline_two), b"late\n");

    fs::write(&live_two, b"later\n").unwrap();
    let later = create_profile(&mut workspace, &installation_two, "Later");
    let later_id = later["profile"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        read(&app.join("profiles").join(&later_id).join("SkyrimPrefs.ini")),
        b"late\n",
        "the staged baseline is captured once"
    );
    assert_eq!(read(&late_root.join("SkyrimPrefs.ini")), b"late\n");
    assert_eq!(read(&live_two), b"later\n");
    assert!(!late_root.join("SkyrimCustom.ini").exists());
    assert!(!late_root.join("Skyrim.ini").exists());
}

#[test]
fn zip_append_publication_is_file_visible_and_not_replayed() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    if !import_available(workspace) {
        assert_unqualified_stage(workspace, fixture.temp.path());
        return;
    }

    let profile = create_profile(workspace, &installation, "Zipped");
    let profile_id = profile["profile"]["id"].as_str().unwrap().to_owned();
    let profile_root = fixture.app.join("profiles").join(&profile_id);
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": profile_id }),
    );

    let zip_path = fixture.temp.path().join("append.zip");
    fs::write(
        &zip_path,
        ClassicZip::new(&[Record::file(b"synthetic.txt", b"fixture bytes")]).bytes,
    )
    .unwrap();
    let before_modlist = read(&profile_root.join("modlist.toml"));
    let before_game = tree(&fixture.game);
    let before_token = token(workspace);

    // Preview prepares a receipt and changes no membership.
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": before_token,
            "target": { "kind": "append", "name": "Published" },
        }),
    );
    let import_id = prepared["id"].as_str().unwrap().to_owned();
    assert_eq!(
        prepared["files"][0]["path"],
        json!("synthetic.txt"),
        "preview names the staged payload"
    );
    assert!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), before_modlist);
    assert_eq!(token(workspace), before_token);
    assert_eq!(tree(&fixture.game), before_game);

    // Apply publishes the named bytes under the returned row's mod folder and
    // makes the row visible in the document.
    let snapshot = ok(workspace, "import_apply", json!({ "importId": import_id }));
    let members = snapshot["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["displayName"], json!("Published"));
    let member_id = members[0]["id"].as_str().unwrap().to_owned();
    let view = profile_view(workspace, &profile_id);
    assert_eq!(view["rows"].as_array().unwrap().len(), 1);
    let row = &view["rows"][0];
    assert_eq!(row["memberId"], json!(member_id));
    let mod_id = row["modId"].as_str().unwrap().to_owned();
    let payload = mod_dir(&fixture.app, &mod_id).join("synthetic.txt");
    assert_eq!(read(&payload), b"fixture bytes");
    let published_modlist = read(&profile_root.join("modlist.toml"));
    assert_ne!(published_modlist, before_modlist);
    assert!(
        contains(&published_modlist, "Published"),
        "the visibility point is the modlist document"
    );
    let published_token = token(workspace);
    assert_ne!(published_token, before_token);
    assert_eq!(view["modlistAt"], json!(sha256_hex(&published_modlist)));
    assert_eq!(
        tree(&fixture.game),
        before_game,
        "Append writes no game file"
    );

    // The recorded receipt replays identically, before and after reopen.
    let replay = ok(workspace, "import_apply", json!({ "importId": import_id }));
    assert_eq!(replay, snapshot);
    assert_eq!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    let mut reopened = fixture.reopen();
    let replay = ok(
        &mut reopened,
        "import_apply",
        json!({ "importId": import_id }),
    );
    assert_eq!(replay, snapshot, "a recorded result survives a reopen");
    assert_eq!(
        profile_view(&mut reopened, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(read(&payload), b"fixture bytes");
    let workspace = &mut reopened;

    // A changed profile token leaves the prior document untouched.
    let before_stale = token(workspace);
    let stale = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": before_stale,
            "target": { "kind": "append", "name": "Stale" },
        }),
    );
    let stale_id = stale["id"].as_str().unwrap().to_owned();
    let at = modlist_at(workspace, &profile_id);
    edit(
        workspace,
        &profile_id,
        &at,
        json!({ "kind": "add_separator", "name": "After preview" }),
    );
    let edited_bytes = read(&profile_root.join("modlist.toml"));
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": stale_id }),
        Code::StalePlan.as_str(),
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), edited_bytes);
    assert_eq!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "the stale apply adds no row"
    );

    // A locked profile refuses the publish under the library gate.
    let at_revision = token(workspace);
    let locked_preview = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": at_revision,
            "target": { "kind": "append", "name": "Locked" },
        }),
    );
    let locked_id = locked_preview["id"].as_str().unwrap().to_owned();
    let at = header_at(workspace, &profile_id);
    ok(
        workspace,
        "edit_profile",
        json!({ "profileId": profile_id, "at": at, "patch": { "locked": true } }),
    );
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": locked_id }),
        "ProfileLocked",
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), edited_bytes);
    let at = header_at(workspace, &profile_id);
    ok(
        workspace,
        "edit_profile",
        json!({ "profileId": profile_id, "at": at, "patch": { "locked": false } }),
    );

    // A changed stage is refused, not published and not inferred.
    let at_revision = token(workspace);
    let changed = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": at_revision,
            "target": { "kind": "append", "name": "Changed" },
        }),
    );
    let changed_id = changed["id"].as_str().unwrap().to_owned();
    let staged = fixture
        .app
        .join("revisions")
        .join(&changed_id)
        .join("payload/synthetic.txt");
    assert_eq!(read(&staged), b"fixture bytes");
    fs::write(&staged, b"tampered").unwrap();
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": changed_id }),
        Code::StageChanged.as_str(),
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), edited_bytes);
    assert_eq!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // A cut before publication leaves the old document and no receipt: retry
    // does not resume, roll forward, or reclaim the owned stage through the
    // row.
    let at_revision = token(workspace);
    let cut = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": at_revision,
            "target": { "kind": "append", "name": "Cut" },
        }),
    );
    let cut_id = cut["id"].as_str().unwrap().to_owned();
    let cut_stage = fixture.app.join("revisions").join(&cut_id);
    assert!(cut_stage.is_dir());
    fs::remove_dir_all(&cut_stage).unwrap();
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": cut_id }),
        Code::StageUnavailable.as_str(),
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), edited_bytes);
    let mod_dirs_before: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    // Reopening neither adds nor removes a row, and never reclaims a possibly
    // published folder.
    drop(reopened);
    let mut reopened = fixture.reopen();
    let rows = profile_view(&mut reopened, &profile_id)["rows"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(rows, 2);
    let mut mod_dirs_after: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    mod_dirs_after.sort();
    let mut mod_dirs_before = mod_dirs_before;
    mod_dirs_before.sort();
    assert_eq!(mod_dirs_after, mod_dirs_before);
    assert!(mod_dir(&fixture.app, &mod_id).is_dir());
    assert_eq!(read(&payload), b"fixture bytes");
}

/// A recorded publication intent is never resumed. The staged payload moves to
/// its fresh mod folder before the visibility write; refusing that write leaves
/// `ImportNotPrepared`, keeps the folder, and no reopen or recover reclaims it.
#[cfg(unix)]
#[test]
fn post_intent_failure_is_not_replayed_or_reclaimed() {
    use std::os::unix::fs::PermissionsExt;

    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    if !import_available(workspace) {
        assert_unqualified_stage(workspace, fixture.temp.path());
        return;
    }

    let profile = create_profile(workspace, &installation, "Intent");
    let profile_id = profile["profile"]["id"].as_str().unwrap().to_owned();
    let profile_root = fixture.app.join("profiles").join(&profile_id);
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": profile_id }),
    );

    let zip_path = fixture.temp.path().join("intent.zip");
    fs::write(
        &zip_path,
        ClassicZip::new(&[Record::file(b"synthetic.txt", b"fixture bytes")]).bytes,
    )
    .unwrap();
    let before_modlist = read(&profile_root.join("modlist.toml"));
    let at_revision = token(workspace);
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile_id,
            "at": at_revision,
            "target": { "kind": "append", "name": "Intent" },
        }),
    );
    let import_id = prepared["id"].as_str().unwrap().to_owned();
    let mods_before: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    // Deny the visibility write after the payload has moved and the intent is
    // recorded, so the failure lands post-intent.
    fs::set_permissions(&profile_root, fs::Permissions::from_mode(0o500)).unwrap();
    let error = err(workspace, "import_apply", json!({ "importId": import_id }));
    fs::set_permissions(&profile_root, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(
        error["code"].is_string(),
        "a post-intent refusal is typed: {error}"
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), before_modlist);
    assert!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .is_empty(),
        "the failed apply adds no row"
    );
    let mut mods_after: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    mods_after.sort();
    let mut mods_before = mods_before;
    mods_before.sort();
    assert_eq!(
        mods_after.len(),
        mods_before.len() + 1,
        "the payload moved to one fresh mod folder"
    );
    let moved: Vec<String> = mods_after
        .iter()
        .filter(|name| !mods_before.contains(name))
        .cloned()
        .collect();
    assert_eq!(moved.len(), 1);
    let moved_dir = mod_dir(&fixture.app, &moved[0]);
    assert_eq!(read(&moved_dir.join("synthetic.txt")), b"fixture bytes");

    // The intent is not resumed: a retry reports ImportNotPrepared and writes
    // nothing.
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": import_id }),
        Code::ImportNotPrepared.as_str(),
    );
    assert_eq!(read(&profile_root.join("modlist.toml")), before_modlist);
    assert!(
        profile_view(workspace, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Reopen and recover neither add a row nor reclaim the possibly published
    // folder.
    let mut reopened = fixture.reopen();
    assert!(
        profile_view(&mut reopened, &profile_id)["rows"]
            .as_array()
            .unwrap()
            .is_empty(),
        "reopen adds no row"
    );
    let recovered = ok(
        &mut reopened,
        "recover",
        json!({ "installationId": installation }),
    );
    assert_eq!(recovered, Value::Null);
    assert_eq!(read(&profile_root.join("modlist.toml")), before_modlist);
    assert!(
        moved_dir.is_dir(),
        "a possibly published folder is kept, never reclaimed"
    );
    assert_eq!(read(&moved_dir.join("synthetic.txt")), b"fixture bytes");
}

fn imports_count(app: &Path) -> i64 {
    Connection::open(app.join("catalog.sqlite3"))
        .unwrap()
        .query_row("SELECT count(*) FROM imports", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn import_apply_refuses_a_profile_selected_after_preview() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    if !import_available(workspace) {
        assert_unqualified_stage(workspace, fixture.temp.path());
        return;
    }
    let a = create_profile(workspace, &installation, "A");
    let a_id = a["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": a_id }),
    );
    let zip_path = fixture.temp.path().join("selection.zip");
    fs::write(
        &zip_path,
        ClassicZip::new(&[Record::file(b"selection.txt", b"bytes")]).bytes,
    )
    .unwrap();
    let at_revision = token(workspace);
    let prepared = ok(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": a_id,
            "at": at_revision,
            "target": { "kind": "append", "name": "Selection" },
        }),
    );
    let import_id = prepared["id"].as_str().unwrap().to_owned();
    let before_modlist = read(&profile_file(&fixture.app, &a_id, "modlist.toml"));
    let before_mods: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();

    let b = create_profile(workspace, &installation, "B");
    let b_id = b["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        workspace,
        "select_profile",
        json!({ "installationId": installation, "profileId": b_id }),
    );
    expect_error(
        workspace,
        "import_apply",
        json!({ "importId": import_id }),
        Code::StalePlan.as_str(),
    );
    assert_eq!(
        read(&profile_file(&fixture.app, &a_id, "modlist.toml")),
        before_modlist
    );
    let after_mods: Vec<String> = fs::read_dir(fixture.app.join("mods"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(after_mods.len(), before_mods.len(), "no mod folder moved");
}

#[test]
fn locked_profile_preview_reserves_no_stage() {
    let mut fixture = Fixture::new();
    let installation = setup(&mut fixture);
    let workspace = &mut fixture.workspace;
    if !import_available(workspace) {
        assert_unqualified_stage(workspace, fixture.temp.path());
        return;
    }
    let headers = ok(
        workspace,
        "list_profiles",
        json!({ "installationId": installation }),
    );
    let profile = headers[0]["id"].as_str().unwrap().to_owned();
    let revision = token(workspace);
    ok(
        workspace,
        "edit_profile",
        json!({
            "profileId": profile,
            "at": headers[0]["at"],
            "patch": { "locked": true },
        }),
    );
    let zip_path = fixture.temp.path().join("locked.zip");
    fs::write(
        &zip_path,
        ClassicZip::new(&[Record::file(b"locked.txt", b"bytes")]).bytes,
    )
    .unwrap();
    expect_error(
        workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": profile,
            "at": revision,
            "target": { "kind": "append", "name": "Locked" },
        }),
        Code::ProfileLocked.as_str(),
    );
    assert_eq!(imports_count(&fixture.app), 0, "no import row was reserved");
    assert_eq!(
        fs::read_dir(fixture.app.join("revisions"))
            .map(|entries| entries.count())
            .unwrap_or(0),
        0,
        "no stage directory was created"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn baseline_skips_owned_settings_and_reports_malformed_modlist() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let mut workspace = Workspace::open(&app).unwrap();
    let catalog_id = marduk_storage::Catalog::open(&app).unwrap().id();

    let (client_a, library_a) = steam_tree(temp.path(), "a");
    let game_a = library_a.join("steamapps/common").join(TITLE);
    seed_ini(&library_a, "SkyrimPrefs.ini", b"baseline\n");
    let binding_a =
        marduk_platform::bind_installation(&game_a, &marduk_games::skyrim_se::LAYOUT).unwrap();
    assert_eq!(
        binding_a.claim_deployment(catalog_id, &app).unwrap(),
        marduk_platform::DeploymentOwner::Owned(app.clone())
    );
    let installation_a = setup_steam(&mut workspace, &client_a);
    let default_a = ok(
        &mut workspace,
        "list_profiles",
        json!({ "installationId": installation_a }),
    )[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let baseline_a = app.join("profiles/baselines").join(&installation_a);
    assert!(!baseline_a.is_dir(), "an owned target captures no baseline");

    // A second installation whose steamapps spelling aliases A's resolves to the
    // same settings directory identities even though the paths differ.
    let game_b = temp.path().join("Skyrim Second");
    fs::create_dir_all(game_b.join("Data")).unwrap();
    fs::write(game_b.join("SkyrimSE.exe"), b"fixture\n").unwrap();
    let binding_b =
        marduk_platform::bind_installation(&game_b, &marduk_games::skyrim_se::LAYOUT).unwrap();
    let (installation_b, data_b) = binding_b.identities();
    let installation_b = installation_b.clone();
    let data_b = data_b.clone();
    let steamapps_alias = library_a.join("steamapps/.");
    marduk_storage::operation_journal::OperationJournal::open(&app)
        .unwrap()
        .select_verified_game_installation(
            &game_b,
            "skyrim_se",
            Some(&steamapps_alias),
            &installation_b,
            &data_b,
        )
        .unwrap();

    binding_a.clear_deployment(catalog_id).unwrap();
    assert_eq!(
        binding_b.claim_deployment(catalog_id, &app).unwrap(),
        marduk_platform::DeploymentOwner::Owned(app.clone())
    );
    let blocked = create_profile(&mut workspace, &installation_a, "Blocked");
    let blocked_id = blocked["profile"]["id"].as_str().unwrap().to_owned();
    assert!(
        !baseline_a.is_dir(),
        "an owned aliasing installation also blocks capture"
    );
    assert!(
        !app.join("profiles")
            .join(&blocked_id)
            .join("SkyrimPrefs.ini")
            .exists(),
        "a blocked capture seeds no INI"
    );

    binding_b.clear_deployment(catalog_id).unwrap();
    ok(
        &mut workspace,
        "select_installation",
        json!({ "installationId": installation_a }),
    );
    let captured = create_profile(&mut workspace, &installation_a, "Captured");
    let captured_id = captured["profile"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        read(&baseline_a.join("SkyrimPrefs.ini")),
        b"baseline\n",
        "a released marker allows the capture"
    );
    assert_eq!(
        read(
            &app.join("profiles")
                .join(&captured_id)
                .join("SkyrimPrefs.ini")
        ),
        b"baseline\n"
    );

    if !import_available(&mut workspace) {
        assert_unqualified_stage(&mut workspace, temp.path());
        return;
    }

    // A malformed modlist is reported by path before a preview consumes a picker
    // handle or reserves a stage.
    let modlist = app.join("profiles").join(&default_a).join("modlist.toml");
    fs::write(&modlist, b"rows = [\n").unwrap();
    let zip_path = temp.path().join("malformed.zip");
    fs::write(
        &zip_path,
        ClassicZip::new(&[Record::file(b"malformed.txt", b"bytes")]).bytes,
    )
    .unwrap();
    let error = expect_error(
        &mut workspace,
        "import_preview",
        json!({
            "archive": zip_path.to_str().unwrap(),
            "profileId": default_a,
            "at": "0000000000000000000000000000000000000000000000000000000000000000",
            "target": { "kind": "append", "name": "Malformed" },
        }),
        Code::InvalidProfileFile.as_str(),
    );
    assert!(
        message(&error).contains(modlist.to_str().unwrap()),
        "the refusal names the malformed document: {error}"
    );
}
