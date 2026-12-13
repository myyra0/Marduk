//! M2-I01 local-install witnesses at the typed wire.
//!
//! Fixtures are checked-in bytes produced by independent tooling under
//! `crates/archive/tests/fixtures/m2`. Each successful import is verified by
//! reading the published `mods/<modId>/` bytes and the `modlist.toml`
//! visibility point, not by a header match.

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::targets::RelativePath;
use marduk_games::skyrim_se::{LayoutMapping, map_layout};
use marduk_workspace::{Code, Workspace};
use rusqlite::Connection;
use serde_json::{Value, json};
use support::{code, err, ok, read};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;

const TITLE: &str = "Skyrim Special Edition";

struct Fixture {
    temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    workspace: Workspace,
    profile: String,
    installation: String,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join(TITLE);
        fs::create_dir_all(game.join("Data/textures")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"fixture\n").unwrap();
        let mut workspace = Workspace::open(&app).unwrap();
        let setup = ok(
            &mut workspace,
            "setup",
            json!({ "gameDir": game.to_str().unwrap() }),
        );
        let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
        let profile = create_profile(&mut workspace, &installation, "Install");
        let profile = profile["profile"]["id"].as_str().unwrap().to_owned();
        ok(
            &mut workspace,
            "select_profile",
            json!({ "installationId": installation, "profileId": profile }),
        );
        Self {
            temp,
            app,
            game,
            workspace,
            profile,
            installation,
        }
    }

    fn fixture(&self, name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../archive/tests/fixtures/m2")
            .join(name)
    }

    fn profile_root(&self) -> PathBuf {
        self.app.join("profiles").join(&self.profile)
    }

    fn modlist(&self) -> Vec<u8> {
        read(&self.profile_root().join("modlist.toml"))
    }

    fn view(&mut self) -> Value {
        profile_view(&mut self.workspace, &self.profile)
    }

    fn token(&mut self) -> String {
        token(&mut self.workspace)
    }
}

fn create_profile(workspace: &mut Workspace, installation: &str, name: &str) -> Value {
    ok(
        workspace,
        "create_profile",
        json!({ "installationId": installation, "name": name }),
    )
}

fn profile_view(workspace: &mut Workspace, profile: &str) -> Value {
    ok(workspace, "profile_view", json!({ "profileId": profile }))
}

fn token(workspace: &mut Workspace) -> String {
    let status = ok(workspace, "status", json!({}));
    status["profile"]["revision"]
        .as_str()
        .unwrap_or_else(|| panic!("status carries no profile token: {status}"))
        .to_owned()
}

fn import_available(workspace: &mut Workspace) -> bool {
    ok(workspace, "status", json!({}))["availability"]["import"]["available"] == json!(true)
}

fn preview_append(fixture: &mut Fixture, archive: &Path, name: &str) -> Value {
    let profile = fixture.profile.clone();
    let at = fixture.token();
    ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "append", "name": name },
        }),
    )
}

fn preview_replace(fixture: &mut Fixture, archive: &Path, member: &str) -> Value {
    let profile = fixture.profile.clone();
    let at = fixture.token();
    ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "replace", "memberId": member },
        }),
    )
}

fn preview_reinstall(fixture: &mut Fixture, archive: &Path, member: &str) -> Value {
    let profile = fixture.profile.clone();
    let at = fixture.token();
    ok(
        &mut fixture.workspace,
        "reinstall_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "memberId": member,
        }),
    )
}

fn apply(fixture: &mut Fixture, import: &Value) -> Value {
    let id = import["id"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": id }),
    )
}

fn append_apply(fixture: &mut Fixture, archive: &Path, name: &str) {
    let prepared = preview_append(fixture, archive, name);
    apply(fixture, &prepared);
}

fn rows(view: &Value) -> &Vec<Value> {
    view["rows"].as_array().unwrap()
}

fn member_id(row: &Value) -> String {
    row["memberId"].as_str().unwrap().to_owned()
}

fn mod_id(row: &Value) -> String {
    row["modId"].as_str().unwrap().to_owned()
}

#[test]
fn rar_import_publishes_only_after_review_and_keeps_old_bytes_on_crc_failure() {
    let mut fixture = Fixture::new();
    assert!(import_available(&mut fixture.workspace));
    let mut bytes = include_bytes!("../../archive/tests/fixtures/rar/stored-rar5.rar").to_vec();
    let source = fixture.temp.path().join("archive.with-wrong-suffix");
    fs::write(&source, &bytes).unwrap();
    let review = preview_append(&mut fixture, &source, "RAR textures");
    assert!(rows(&fixture.view()).is_empty());
    apply(&mut fixture, &review);
    let view = fixture.view();
    let member = &rows(&view)[0];
    let installed = fixture
        .app
        .join("mods")
        .join(mod_id(member))
        .join("textures/winner.dds");
    assert_eq!(read(&installed), b"b\n");
    assert_eq!(read(&source), bytes);

    bytes[55] ^= 1;
    fs::write(&source, &bytes).unwrap();
    let at = fixture.token();
    let error = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": source,
            "profileId": fixture.profile,
            "at": at,
            "target": { "kind": "replace", "memberId": member_id(member) },
        }),
    );
    assert_eq!(code(&error), Code::CorruptEntry.as_str());
    assert_eq!(fixture.view(), view);
    assert_eq!(read(&installed), b"b\n");
    assert_eq!(read(&source), bytes);
}

#[test]
fn mapping_preserves_internal_layout() {
    let path = |spelling: &str| RelativePath::parse(spelling).unwrap();

    let mapped = map_layout(&[path("Wrapper/Data/textures/sub/a.dds")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::WrapperData);
    assert_eq!(mapped.mapping.as_str(), "wrapper_data");
    assert_eq!(mapped.files[0].target.as_str(), "textures/sub/a.dds");

    let mapped = map_layout(&[path("textures/sub/a.dds")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::None);
    assert_eq!(mapped.files[0].target.as_str(), "textures/sub/a.dds");

    let mapped = map_layout(&[path("Data/textures/a.dds")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::Data);
    assert_eq!(mapped.files[0].target.as_str(), "textures/a.dds");

    let mapped = map_layout(&[path("Wrapper/scripts/a.pex")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::Wrapper);
    assert_eq!(mapped.files[0].target.as_str(), "scripts/a.pex");

    let mapped = map_layout(&[path("Wrapper/Plugin.esp")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::Wrapper);
    assert_eq!(mapped.files[0].target.as_str(), "Plugin.esp");

    // A known Data directory is never stripped as an outer wrapper.
    let mapped = map_layout(&[path("textures/Wrapper/a.dds")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::None);
    assert_eq!(mapped.files[0].target.as_str(), "textures/Wrapper/a.dds");

    // A wrapper is only stripped when every file is below it and the result
    // looks like Data.
    let mapped = map_layout(&[path("Wrapper/readme.txt")]).unwrap();
    assert_eq!(mapped.mapping, LayoutMapping::None);
    assert_eq!(mapped.files[0].target.as_str(), "Wrapper/readme.txt");

    assert_eq!(
        map_layout(&[path("Data/textures/a.dds"), path("textures/a.dds")]),
        Err(marduk_games::skyrim_se::LayoutError::InvalidPath),
        "competing Data and independent payload are refused"
    );
    assert_eq!(
        map_layout(&[path("Wrapper/Data/textures/a.dds"), path("Wrapper/other/b")]),
        Err(marduk_games::skyrim_se::LayoutError::InvalidPath),
        "one wrapper strip leaves Data competing with an independent subtree"
    );
    assert_eq!(
        map_layout(&[path("fomod/ModuleConfig.xml"), path("textures/a.dds")]),
        Err(marduk_games::skyrim_se::LayoutError::UnsupportedInstaller),
        "FOMOD is reported, never installed as loose files"
    );
    assert_eq!(
        map_layout(&[path("Wrapper/fomod/ModuleConfig.xml")]),
        Err(marduk_games::skyrim_se::LayoutError::UnsupportedInstaller),
        "FOMOD is detected after the one wrapper strip"
    );
}

#[test]
fn each_supported_container_imports_the_same_payload() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        let archive = fixture.fixture("payload.zip");
        let profile = fixture.profile.clone();
        let at = fixture.token();
        let error = err(
            &mut fixture.workspace,
            "import_preview",
            json!({
                "archive": archive.to_str().unwrap(),
                "profileId": profile,
                "at": at,
                "target": { "kind": "append", "name": "Unqualified" },
            }),
        );
        assert_eq!(code(&error), Code::StageUnavailable.as_str());
        return;
    }

    let before_game = tree(&fixture.game);
    for name in [
        "payload.zip",
        "payload-solid.7z",
        "payload-nonsolid.7z",
        "payload-bcj.7z",
        "payload-disguised.zip",
        "payload.tar",
        "payload.tar.gz",
        "payload-multigzip.tar.gz",
        "payload-dot.tar.gz",
        "payload-pax-global.tar.gz",
        "payload.tar.bz2",
        "payload.tar.xz",
    ] {
        let archive = fixture.fixture(name);
        let prepared = preview_append(&mut fixture, &archive, name);
        assert_eq!(prepared["mapping"], json!("data"), "{name}");
        assert_eq!(
            prepared["files"],
            json!([{ "role": "data", "path": "textures/winner.dds" }]),
            "{name}"
        );
        let snapshot = apply(&mut fixture, &prepared);
        let visible = snapshot["members"].as_array().unwrap();
        let row = visible.last().unwrap();
        assert_eq!(row["displayName"], json!(name));
        let payload = fixture
            .app
            .join("mods")
            .join(mod_id(row))
            .join("textures/winner.dds");
        assert_eq!(read(&payload), b"mod\n", "{name} published bytes");
        assert_eq!(
            rows(&fixture.view()).len(),
            visible.len(),
            "{name} visibility point"
        );
    }
    assert_eq!(
        tree(&fixture.game),
        before_game,
        "imports write no game file"
    );
}

#[test]
fn wire_mapping_reports_the_reviewed_layout_and_refusals() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }

    for (name, expected) in [
        ("fomod.zip", Code::UnsupportedInstaller.as_str()),
        ("competing.zip", Code::InvalidPath.as_str()),
    ] {
        let archive = fixture.fixture(name);
        let profile = fixture.profile.clone();
        let at = fixture.token();
        let error = err(
            &mut fixture.workspace,
            "import_preview",
            json!({
                "archive": archive.to_str().unwrap(),
                "profileId": profile,
                "at": at,
                "target": { "kind": "append", "name": name },
            }),
        );
        assert_eq!(code(&error), expected, "{name}");
    }

    for (name, mapping) in [
        ("wrapper-data.zip", "wrapper_data"),
        ("plain-data.zip", "none"),
    ] {
        let archive = fixture.fixture(name);
        let prepared = preview_append(&mut fixture, &archive, name);
        assert_eq!(prepared["mapping"], json!(mapping), "{name}");
        assert_eq!(
            prepared["files"],
            json!([{ "role": "data", "path": "textures/sub/a.dds" }]),
            "{name}"
        );
        let snapshot = apply(&mut fixture, &prepared);
        let mod_id = mod_id(snapshot["members"].as_array().unwrap().last().unwrap());
        assert_eq!(
            read(
                &fixture
                    .app
                    .join("mods")
                    .join(mod_id)
                    .join("textures/sub/a.dds")
            ),
            b"a\n",
            "{name}"
        );
    }
}

#[test]
fn sevenz_empty_member_is_published() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }
    let archive = fixture.fixture("payload-empty.7z");
    let prepared = preview_append(&mut fixture, &archive, "Empty");
    assert_eq!(
        prepared["files"],
        json!([
            { "role": "data", "path": "textures/empty.dds" },
            { "role": "data", "path": "textures/winner.dds" }
        ])
    );
    let snapshot = apply(&mut fixture, &prepared);
    let mod_id = mod_id(snapshot["members"].as_array().unwrap().last().unwrap());
    let root = fixture.app.join("mods").join(mod_id);
    assert_eq!(read(&root.join("textures/empty.dds")), b"");
    assert_eq!(read(&root.join("textures/winner.dds")), b"mod\n");
}

#[test]
fn failed_entry_cannot_publish_replacement() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }
    let original = fixture.temp.path().join("original.zip");
    fs::write(
        &original,
        ClassicZip::new(&[Record::file(b"textures/winner.dds", b"old\n")]).bytes,
    )
    .unwrap();
    let prepared = preview_append(&mut fixture, &original, "Original");
    apply(&mut fixture, &prepared);
    let view = fixture.view();
    let member = member_id(&view["rows"][0]);
    let original_mod = mod_id(&view["rows"][0]);
    let original_bytes = read(
        &fixture
            .app
            .join("mods")
            .join(&original_mod)
            .join("textures/winner.dds"),
    );
    let before_modlist = fixture.modlist();

    let cases = [
        ("bad-path.zip", Some("UnsafeName")),
        ("bad-path.tar", Some("UnsafeName")),
        ("duplicate.zip", Some("DuplicateRawName")),
        ("duplicate.tar", Some("DuplicateRawName")),
        ("symlink.tar", Some("UnsupportedEntry")),
        ("payload-symlink.7z", Some("UnsupportedEntry")),
        ("payload-unsupported.7z", Some("UnsupportedEntry")),
        ("truncated.7z", None),
        ("truncated.tar.gz", None),
        ("not-tar.gz", None),
        ("payload-bigmem.7z", Some("LimitExceeded")),
    ];

    for (name, expected) in cases {
        let archive = fixture.fixture(name);
        let profile = fixture.profile.clone();
        let at = fixture.token();
        let error = err(
            &mut fixture.workspace,
            "import_preview",
            json!({
                "archive": archive.to_str().unwrap(),
                "profileId": profile,
                "at": at,
                "target": { "kind": "replace", "memberId": member },
            }),
        );
        if let Some(expected) = expected {
            assert_eq!(code(&error), expected, "{name}");
        }
        if name == "payload-bigmem.7z" {
            assert_eq!(
                error["detail"],
                json!({ "kind": "DecoderMemory" }),
                "the decoder ceiling is reported, not generic corruption"
            );
        }
        if name == "payload-symlink.7z" {
            assert_eq!(
                error["detail"],
                json!({ "index": 0 }),
                "the first admitted 7z file is the special entry"
            );
        }
        assert_eq!(
            fixture.modlist(),
            before_modlist,
            "{name} changed membership"
        );
        let view = fixture.view();
        assert_eq!(rows(&view).len(), 1, "{name} added a row");
        assert_eq!(
            mod_id(&view["rows"][0]),
            original_mod,
            "{name} moved the member"
        );
        assert_eq!(
            read(
                &fixture
                    .app
                    .join("mods")
                    .join(&original_mod)
                    .join("textures/winner.dds")
            ),
            original_bytes,
            "{name} replaced the old payload"
        );
    }
}

#[test]
fn replace_and_reinstall_are_bound_to_exact_member() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }

    let first = fixture.temp.path().join("first.zip");
    fs::write(
        &first,
        ClassicZip::new(&[Record::file(b"textures/first.dds", b"first\n")]).bytes,
    )
    .unwrap();
    append_apply(&mut fixture, &first, "Same");

    let second = fixture.temp.path().join("second.zip");
    fs::write(
        &second,
        ClassicZip::new(&[Record::file(b"textures/second.dds", b"second\n")]).bytes,
    )
    .unwrap();
    append_apply(&mut fixture, &second, "Same");

    let view = fixture.view();
    assert_eq!(rows(&view).len(), 2);
    let first_row = &view["rows"][0];
    let second_row = &view["rows"][1];
    assert_eq!(first_row["name"], json!("Same"));
    assert_eq!(second_row["name"], json!("Same"));
    let first_member = member_id(first_row);
    let second_member = member_id(second_row);
    assert_ne!(first_member, second_member);
    let first_mod = mod_id(first_row);
    let second_mod = mod_id(second_row);

    // Disable the second member; replace must preserve that and the row index.
    let profile = fixture.profile.clone();
    let at = profile_view(&mut fixture.workspace, &profile)["modlistAt"].clone();
    ok(
        &mut fixture.workspace,
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": at,
            "edit": { "kind": "set_enabled", "memberIds": [second_member.clone()], "enabled": false },
        }),
    );
    let at = fixture.token();
    let profile = fixture.profile.clone();
    let replacement = fixture.temp.path().join("replacement.zip");
    fs::write(
        &replacement,
        ClassicZip::new(&[Record::file(b"textures/second.dds", b"replacement\n")]).bytes,
    )
    .unwrap();
    let prepared = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": replacement.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "replace", "memberId": second_member },
        }),
    );
    assert_eq!(prepared["mapping"], json!("none"));
    apply(&mut fixture, &prepared);

    let view = fixture.view();
    assert_eq!(rows(&view).len(), 2, "replace never appends");
    assert_eq!(member_id(&view["rows"][0]), first_member);
    assert_eq!(member_id(&view["rows"][1]), second_member);
    assert_eq!(
        mod_id(&view["rows"][0]),
        first_mod,
        "first member is untouched"
    );
    let replaced_mod = mod_id(&view["rows"][1]);
    assert_ne!(
        replaced_mod, second_mod,
        "only the chosen member changes modId"
    );
    assert_eq!(view["rows"][1]["name"], json!("Same"));
    assert_eq!(view["rows"][1]["enabled"], json!(false));
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&first_mod)
                .join("textures/first.dds")
        ),
        b"first\n"
    );
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&replaced_mod)
                .join("textures/second.dds")
        ),
        b"replacement\n"
    );
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&second_mod)
                .join("textures/second.dds")
        ),
        b"second\n",
        "the displaced payload is retained, never deleted"
    );

    // Reinstall uses the same Replace path with the same stored digest.
    let reinstalled = preview_reinstall(&mut fixture, &replacement, &second_member);
    apply(&mut fixture, &reinstalled);
    let view = fixture.view();
    assert_eq!(rows(&view).len(), 2);
    assert_eq!(member_id(&view["rows"][1]), second_member);
    assert_eq!(view["rows"][1]["enabled"], json!(false));
    let reinstalled_mod = mod_id(&view["rows"][1]);
    assert_ne!(reinstalled_mod, replaced_mod);
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&reinstalled_mod)
                .join("textures/second.dds")
        ),
        b"replacement\n"
    );

    // Same name and length, different bytes: the stored digest refuses it.
    let different = fixture.temp.path().join("different.zip");
    fs::write(
        &different,
        ClassicZip::new(&[Record::file(b"textures/second.dds", b"replacemenX\n")]).bytes,
    )
    .unwrap();
    let profile = fixture.profile.clone();
    let at = fixture.token();
    let error = err(
        &mut fixture.workspace,
        "reinstall_preview",
        json!({
            "archive": different.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "memberId": second_member,
        }),
    );
    assert_eq!(code(&error), Code::StageChanged.as_str());
    let view = fixture.view();
    assert_eq!(mod_id(&view["rows"][1]), reinstalled_mod);
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&reinstalled_mod)
                .join("textures/second.dds")
        ),
        b"replacement\n"
    );

    // A member created by Append also has a recorded source digest to reinstall.
    let reinstalled_first = preview_reinstall(&mut fixture, &first, &first_member);
    apply(&mut fixture, &reinstalled_first);
    let view = fixture.view();
    assert_eq!(rows(&view).len(), 2);
    assert_eq!(member_id(&view["rows"][0]), first_member);
    assert_eq!(view["rows"][0]["name"], json!("Same"));
    assert_eq!(view["rows"][0]["enabled"], json!(true));
    let reinstalled_first_mod = mod_id(&view["rows"][0]);
    assert_ne!(reinstalled_first_mod, first_mod);
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&reinstalled_first_mod)
                .join("textures/first.dds")
        ),
        b"first\n"
    );

    // Discard abandons the stage, not the chosen source or the membership.
    let cancel = fixture.temp.path().join("cancel.zip");
    fs::write(
        &cancel,
        ClassicZip::new(&[Record::file(b"textures/second.dds", b"cancelled\n")]).bytes,
    )
    .unwrap();
    let cancelled = preview_replace(&mut fixture, &cancel, &second_member);
    let cancel_id = cancelled["id"].as_str().unwrap().to_owned();
    let before_modlist = fixture.modlist();
    let discarded = ok(
        &mut fixture.workspace,
        "import_discard",
        json!({ "importId": cancel_id }),
    );
    assert_eq!(discarded, json!({ "discarded": true }));
    assert_eq!(fixture.modlist(), before_modlist);
    assert!(cancel.is_file(), "discard keeps the source");
    let error = err(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": cancel_id }),
    );
    assert_eq!(code(&error), Code::ImportNotPrepared.as_str());

    // Replace targeting a separator or an unknown member is refused.
    let profile = fixture.profile.clone();
    let at = profile_view(&mut fixture.workspace, &profile)["modlistAt"].clone();
    let added = ok(
        &mut fixture.workspace,
        "edit_modlist",
        json!({
            "profileId": profile,
            "at": at,
            "edit": { "kind": "add_separator", "name": "Group" },
        }),
    );
    let separator = added["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row.get("memberId").is_some() && row.get("modId").is_none())
        .unwrap()["memberId"]
        .as_str()
        .unwrap()
        .to_owned();
    let profile = fixture.profile.clone();
    let at = fixture.token();
    let error = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": replacement.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "replace", "memberId": separator },
        }),
    );
    assert_eq!(code(&error), Code::InvalidRequest.as_str());
    let profile = fixture.profile.clone();
    let at = fixture.token();
    let error = err(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": replacement.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "replace", "memberId": "999999" },
        }),
    );
    assert_eq!(code(&error), Code::MemberNotFound.as_str());
}

#[test]
fn reinstall_uses_the_import_that_wrote_the_mod() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }
    let first = fixture.temp.path().join("source.zip");
    fs::write(
        &first,
        ClassicZip::new(&[Record::file(b"textures/source.dds", b"source\n")]).bytes,
    )
    .unwrap();
    append_apply(&mut fixture, &first, "Source");
    let original = fixture.view();
    let original_row = &original["rows"][0];
    let original_member = member_id(original_row);
    let original_mod = mod_id(original_row);

    let profile = fixture.profile.clone();
    let copied = ok(
        &mut fixture.workspace,
        "copy_profile",
        json!({ "profileId": profile, "name": "Copy" }),
    );
    let copy = copied["profile"]["id"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "select_profile",
        json!({ "installationId": fixture.installation, "profileId": copy }),
    );
    let copied_view = profile_view(&mut fixture.workspace, &copy);
    assert_eq!(mod_id(&copied_view["rows"][0]), original_mod);
    let copied_member = member_id(&copied_view["rows"][0]);
    assert_ne!(copied_member, original_member);
    fixture.profile = copy;

    // A later import in the copy snapshots the shared member; it did not write
    // those bytes and its archive must not become the reinstall source.
    let other = fixture.temp.path().join("other.zip");
    fs::write(
        &other,
        ClassicZip::new(&[Record::file(b"textures/other.dds", b"other\n")]).bytes,
    )
    .unwrap();
    append_apply(&mut fixture, &other, "Other");
    let profile = fixture.profile.clone();
    let at = fixture.token();
    let error = err(
        &mut fixture.workspace,
        "reinstall_preview",
        json!({
            "archive": other.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "memberId": copied_member,
        }),
    );
    assert_eq!(code(&error), Code::StageChanged.as_str());

    let prepared = preview_reinstall(&mut fixture, &first, &copied_member);
    apply(&mut fixture, &prepared);
    let view = fixture.view();
    assert_eq!(member_id(&view["rows"][0]), copied_member);
    assert_eq!(view["rows"][0]["enabled"], json!(true));
    let reinstalled = mod_id(&view["rows"][0]);
    assert_ne!(reinstalled, original_mod);
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&reinstalled)
                .join("textures/source.dds")
        ),
        b"source\n"
    );
}

/// A cut after the document publication but before the success receipt is not
/// resumed and never undoes the visible install.
#[test]
fn cut_after_document_publication_is_not_replayed() {
    let mut fixture = Fixture::new();
    if !import_available(&mut fixture.workspace) {
        return;
    }
    let archive = fixture.temp.path().join("visible.zip");
    fs::write(
        &archive,
        ClassicZip::new(&[Record::file(b"textures/visible.dds", b"visible\n")]).bytes,
    )
    .unwrap();
    let prepared = preview_append(&mut fixture, &archive, "Visible");
    let import_id = prepared["id"].as_str().unwrap().to_owned();
    apply(&mut fixture, &prepared);
    let view = fixture.view();
    let visible_mod = mod_id(&view["rows"][0]);
    let visible_bytes = fixture.modlist();

    // Roll the receipt back to the exact state at the cut: document published,
    // payload moved, intent recorded, success receipt not committed.
    Connection::open(fixture.app.join("catalog.sqlite3"))
        .unwrap()
        .execute(
            "UPDATE imports SET state = 'prepared', publication = 'intended', result_revision = NULL \
             WHERE id = ?1",
            [import_id.parse::<i64>().unwrap()],
        )
        .unwrap();

    let error = err(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": import_id }),
    );
    assert_eq!(code(&error), Code::ImportNotPrepared.as_str());
    assert_eq!(
        fixture.modlist(),
        visible_bytes,
        "retry does not rewrite the document"
    );
    let view = fixture.view();
    assert_eq!(rows(&view).len(), 1);
    assert_eq!(mod_id(&view["rows"][0]), visible_mod);
    assert_eq!(
        read(
            &fixture
                .app
                .join("mods")
                .join(&visible_mod)
                .join("textures/visible.dds")
        ),
        b"visible\n"
    );
}

fn tree(root: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(base: &Path, path: &Path, out: &mut Vec<(String, Vec<u8>)>) {
        for entry in fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            let relative = path
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                out.push((relative, b"<dir>".to_vec()));
                walk(base, &path, out);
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
