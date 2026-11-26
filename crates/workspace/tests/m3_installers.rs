//! I02.3b frozen client oracle for installer drafts, explicit review and
//! publication. Archives are synthetic; every assertion goes through the typed
//! workspace wire, never a storage helper.

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::{Path, PathBuf};

use marduk_workspace::{Code, Workspace};
use serde_json::{Value, json};
use support::{code, err, ok, read};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;

const TITLE: &str = "Skyrim Special Edition";
const SHA_BASE: &str = "f34848ca92665c342abd5816c9e3eda0e82180671195362bcd0080544a3bc2ac";
const SHA_B: &str = "0263829989b6fd954f72baaf2fc64bc2e2f01d692d4de72986ea808f6e99813f";

struct Fixture {
    temp: TempDir,
    app: PathBuf,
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
        let profile = ok(
            &mut workspace,
            "create_profile",
            json!({ "installationId": installation, "name": "Install" }),
        )["profile"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        ok(
            &mut workspace,
            "select_profile",
            json!({ "installationId": installation, "profileId": profile }),
        );
        Self {
            temp,
            app,
            workspace,
            profile,
            installation,
        }
    }

    fn reopen(&mut self) {
        self.workspace = Workspace::open(&self.app).unwrap();
    }

    fn archive(&self, name: &str, records: &[Record<'_>]) -> PathBuf {
        let path = self.temp.path().join(name);
        fs::write(&path, ClassicZip::new(records).bytes).unwrap();
        path
    }

    fn archive_bytes(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.temp.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    fn token(&mut self) -> String {
        ok(&mut self.workspace, "status", json!({}))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn view(&mut self) -> Value {
        ok(
            &mut self.workspace,
            "profile_view",
            json!({ "profileId": self.profile }),
        )
    }

    fn open(&mut self, archive: &Path) -> Value {
        let profile = self.profile.clone();
        let at = self.token();
        ok(
            &mut self.workspace,
            "installer_open",
            json!({
                "archive": archive.to_str().unwrap(),
                "profileId": profile,
                "at": at,
            }),
        )
    }

    fn draft_archive(&self, draft: &Value) -> PathBuf {
        self.app
            .join("profiles")
            .join(&self.profile)
            .join("installer-drafts")
            .join(format!("{}.archive", draft["draftId"].as_str().unwrap()))
    }

    fn draft_document(&self, draft: &Value) -> PathBuf {
        self.app
            .join("profiles")
            .join(&self.profile)
            .join("installer-drafts")
            .join(format!("{}.toml", draft["draftId"].as_str().unwrap()))
    }

    fn published(&self, mod_id: &str, relative: &str) -> Vec<u8> {
        read(&self.app.join("mods").join(mod_id).join(relative))
    }

    fn member_count(&mut self) -> usize {
        self.view()["rows"].as_array().unwrap().len()
    }
}

fn fomod(b: &[u8], extra_files: &[(&[u8], &[u8])]) -> Vec<u8> {
    let module = r#"<config>
  <moduleName>Fixture</moduleName>
  <requiredInstallFiles><file source="base.dds" destination="textures/base.dds"/></requiredInstallFiles>
  <installSteps><installStep name="Step"><optionalFileGroups>
    <group name="Choice" type="SelectExactlyOne"><plugins>
      <plugin name="A"><files><file source="a.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
      <plugin name="B"><files><file source="b.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group>
  </optionalFileGroups></installStep></installSteps>
</config>"#;
    let mut records = vec![
        Record::file(b"fomod/ModuleConfig.xml", module.as_bytes()),
        Record::file(b"base.dds", b"base\n"),
        Record::file(b"a.dds", b"a\n"),
        Record::file(b"b.dds", b),
    ];
    records.extend(
        extra_files
            .iter()
            .map(|(name, data)| Record::file(name, data)),
    );
    ClassicZip::new(&records).bytes
}

fn fomod_with_image(path: &str, extra: &[(&[u8], &[u8])]) -> Vec<u8> {
    let module = format!(
        r#"<config>
  <moduleName>Fixture</moduleName>
  <requiredInstallFiles><file source="base.dds" destination="textures/base.dds"/></requiredInstallFiles>
  <installSteps><installStep name="Step"><optionalFileGroups>
    <group name="Choice" type="SelectAny"><plugins>
      <plugin name="A"><image path="{path}"/><files><file source="a.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
      <plugin name="B"><files><file source="b.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group>
    <group name="Hidden" type="SelectAny"><plugins>
      <plugin name="C">
        <conditionFlags><flag name="never">on</flag></conditionFlags>
        <files><file source="c.dds" destination="textures/hidden.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group>
  </optionalFileGroups></installStep></installSteps>
</config>"#
    );
    let mut records = vec![
        Record::file(b"fomod/ModuleConfig.xml", module.as_bytes()),
        Record::file(b"base.dds", b"base\n"),
        Record::file(b"a.dds", b"a\n"),
        Record::file(b"b.dds", b"b\n"),
        Record::file(b"c.dds", b"c\n"),
    ];
    records.extend(extra.iter().map(|(name, data)| Record::file(name, data)));
    ClassicZip::new(&records).bytes
}

fn update(fixture: &mut Fixture, session: &Value, option: [u16; 3], desired: bool) -> Value {
    let session_id = session["sessionId"].as_str().unwrap().to_owned();
    let at = session["at"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "installer_update",
        json!({
            "sessionId": session_id,
            "at": at,
            "option": { "step": option[0], "group": option[1], "option": option[2] },
            "desired": desired,
        }),
    )
}

fn stale_update(fixture: &mut Fixture, session: &Value, at: &str, option: [u16; 3]) -> Value {
    let session_id = session["sessionId"].as_str().unwrap().to_owned();
    err(
        &mut fixture.workspace,
        "installer_update",
        json!({
            "sessionId": session_id,
            "at": at,
            "option": { "step": option[0], "group": option[1], "option": option[2] },
            "desired": true,
        }),
    )
}

fn append(name: &str) -> Value {
    json!({ "kind": "append", "name": name })
}

fn replace(member: &str) -> Value {
    json!({ "kind": "replace", "memberId": member })
}

fn preview(fixture: &mut Fixture, session: &Value, targets: Vec<Value>) -> Value {
    let session_id = session["sessionId"].as_str().unwrap().to_owned();
    let at = session["at"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "installer_preview",
        json!({ "sessionId": session_id, "at": at, "targets": targets }),
    )
}

fn preview_error(fixture: &mut Fixture, session: &Value, targets: Vec<Value>) -> Value {
    let session_id = session["sessionId"].as_str().unwrap().to_owned();
    let at = session["at"].as_str().unwrap().to_owned();
    err(
        &mut fixture.workspace,
        "installer_preview",
        json!({ "sessionId": session_id, "at": at, "targets": targets }),
    )
}

fn apply(fixture: &mut Fixture, plan: &Value) -> Value {
    let plan_id = plan["planId"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "installer_apply",
        json!({ "planId": plan_id }),
    )
}

fn options(session: &Value) -> Vec<&Value> {
    session["steps"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|step| step["groups"].as_array().unwrap())
        .flat_map(|group| group["options"].as_array().unwrap())
        .collect()
}

fn option(session: &Value, step: u16, group: u16, option: u16) -> &Value {
    options(session)
        .into_iter()
        .find(|row| {
            row["id"]["step"] == json!(step)
                && row["id"]["group"] == json!(group)
                && row["id"]["option"] == json!(option)
        })
        .unwrap_or_else(|| panic!("missing option {step}.{group}.{option}: {session}"))
}

fn file_rows(preview: &Value, child: usize) -> &Vec<Value> {
    preview["children"][child]["files"].as_array().unwrap()
}

fn append_import(fixture: &mut Fixture, archive: &Path, name: &str) {
    let profile = fixture.profile.clone();
    let at = fixture.token();
    let prepared = ok(
        &mut fixture.workspace,
        "import_preview",
        json!({
            "archive": archive.to_str().unwrap(),
            "profileId": profile,
            "at": at,
            "target": { "kind": "append", "name": name },
        }),
    );
    let import_id = prepared["id"].as_str().unwrap().to_owned();
    ok(
        &mut fixture.workspace,
        "import_apply",
        json!({ "importId": import_id }),
    );
}

#[test]
fn fomod_selection_changes_only_reviewed_output() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive_bytes("fomod.zip", &fomod(b"b\n", &[]));
    let session = fixture.open(&archive);
    assert_eq!(session["format"], json!("fomod"));
    assert_eq!(
        options(&session)
            .iter()
            .map(|row| row["label"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["A", "B"]
    );

    let opened_at = session["at"].as_str().unwrap().to_owned();
    let selected = update(&mut fixture, &session, [0, 0, 1], true);
    assert_eq!(option(&selected, 0, 0, 1)["selected"], json!(true));
    assert_eq!(option(&selected, 0, 0, 0)["selected"], json!(false));

    // A stale update names a real option but the wrong draft revision; it has
    // no effect on the saved choices.
    let stale = stale_update(&mut fixture, &selected, &opened_at, [0, 0, 0]);
    assert_eq!(code(&stale), Code::StaleDraft.as_str());
    let reread = ok(
        &mut fixture.workspace,
        "installer_get",
        json!({ "sessionId": selected["sessionId"] }),
    );
    assert_eq!(option(&reread, 0, 0, 1)["selected"], json!(true));

    let review = preview(&mut fixture, &reread, vec![append("Selected")]);
    assert_eq!(review["children"].as_array().unwrap().len(), 1);
    assert_eq!(
        file_rows(&review, 0),
        &vec![
            json!({
                "source": "base.dds",
                "target": { "role": "data", "path": "textures/base.dds" },
                "sha256": SHA_BASE,
                "len": 5,
            }),
            json!({
                "source": "b.dds",
                "target": { "role": "data", "path": "textures/choice.dds" },
                "sha256": SHA_B,
                "len": 2,
            }),
        ]
    );

    let applied = apply(&mut fixture, &review);
    let receipt = &applied["children"][0]["outcome"];
    assert_eq!(receipt["status"], json!("complete"));
    let mod_id = receipt["modId"].as_str().unwrap();
    assert_eq!(fixture.published(mod_id, "textures/base.dds"), b"base\n");
    assert_eq!(fixture.published(mod_id, "textures/choice.dds"), b"b\n");
    assert_eq!(fixture.member_count(), 1);
}

#[test]
fn reopened_fomod_rechecks_context_and_requires_new_apply() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive_bytes("fomod.zip", &fomod(b"b\n", &[]));
    let opened = fixture.open(&archive);
    let selected = update(&mut fixture, &opened, [0, 0, 1], true);
    let old_plan = preview(&mut fixture, &selected, vec![append("Selected")]);
    let draft_id = selected["draftId"].as_str().unwrap().to_owned();
    let profile = fixture.profile.clone();

    fixture.reopen();
    let reopened = ok(
        &mut fixture.workspace,
        "installer_resume",
        json!({ "profileId": profile, "draftId": draft_id }),
    );
    assert_eq!(reopened["draftId"], json!(draft_id));
    assert_ne!(reopened["at"], selected["at"]);
    assert_eq!(option(&reopened, 0, 0, 1)["selected"], json!(true));

    let refused = err(
        &mut fixture.workspace,
        "installer_apply",
        json!({ "planId": old_plan["planId"] }),
    );
    assert_eq!(code(&refused), Code::StaleDraft.as_str());
    assert_eq!(fixture.member_count(), 0);

    let fresh = preview(&mut fixture, &reopened, vec![append("Selected")]);
    let applied = apply(&mut fixture, &fresh);
    let mod_id = applied["children"][0]["outcome"]["modId"].as_str().unwrap();
    assert_eq!(fixture.published(mod_id, "textures/choice.dds"), b"b\n");

    // Changed bytes under the same filename are a typed input mismatch, keep
    // the saved evidence and publish nothing.
    let second = fixture.open(&archive);
    let second = update(&mut fixture, &second, [0, 0, 1], true);
    let second_draft = second["draftId"].as_str().unwrap().to_owned();
    let document = fixture.draft_document(&second);
    let before_document = read(&document);
    fs::remove_file(fixture.draft_archive(&second)).unwrap();
    let changed = fixture.archive_bytes("fomod.zip", &fomod(b"x\n", &[]));
    let mismatch = err(
        &mut fixture.workspace,
        "installer_resume",
        json!({
            "profileId": profile,
            "draftId": second_draft,
            "archive": changed.to_str().unwrap(),
        }),
    );
    assert_eq!(code(&mismatch), Code::StageChanged.as_str());
    assert_eq!(read(&document), before_document);
    assert_eq!(fixture.member_count(), 1);

    // A changed relevant profile revision refuses before a fresh revision is
    // issued and leaves the saved draft untouched.
    let third = fixture.open(&archive);
    let third = update(&mut fixture, &third, [0, 0, 1], true);
    let third_draft = third["draftId"].as_str().unwrap().to_owned();
    let header = fixture.view()["profile"].clone();
    ok(
        &mut fixture.workspace,
        "edit_profile",
        json!({
            "profileId": profile,
            "at": header["at"],
            "patch": { "name": "Changed" },
        }),
    );
    let stale = err(
        &mut fixture.workspace,
        "installer_resume",
        json!({ "profileId": profile, "draftId": third_draft }),
    );
    assert_eq!(code(&stale), Code::StaleDraft.as_str());
    assert_eq!(fixture.member_count(), 1);
}

#[test]
fn bain_selection_vets_packages_without_fomod_replay() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive(
        "bain.zip",
        &[
            Record::file(b"00 Base/textures/base.dds", b"base\n"),
            Record::file(b"01 Optional/textures/bonus.dds", b"bonus\n"),
        ],
    );
    let base = fixture.open(&archive);
    assert_eq!(base["format"], json!("bain"));
    assert_eq!(base["draftId"], Value::Null);
    assert_eq!(
        options(&base)
            .iter()
            .map(|row| row["label"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["00 Base", "01 Optional"]
    );

    let only_base = preview(&mut fixture, &base, vec![append("BAIN")]);
    assert_eq!(
        file_rows(&only_base, 0)
            .iter()
            .map(|row| row["target"]["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["textures/base.dds"]
    );

    let both = update(&mut fixture, &base, [0, 0, 1], true);
    let review = preview(&mut fixture, &both, vec![append("BAIN")]);
    assert_eq!(
        file_rows(&review, 0)
            .iter()
            .map(|row| row["target"]["path"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["textures/base.dds", "textures/bonus.dds"]
    );
    let applied = apply(&mut fixture, &review);
    let mod_id = applied["children"][0]["outcome"]["modId"].as_str().unwrap();
    assert_eq!(fixture.published(mod_id, "textures/base.dds"), b"base\n");
    assert_eq!(fixture.published(mod_id, "textures/bonus.dds"), b"bonus\n");

    // BAIN has no saved FOMOD route: resume never reinterprets it as XML.
    let profile = fixture.profile.clone();
    let resume = err(
        &mut fixture.workspace,
        "installer_resume",
        json!({ "profileId": profile, "draftId": "1" }),
    );
    assert_eq!(code(&resume), Code::MissingInput.as_str());
}

#[test]
fn exclusive_bundle_is_one_mod_not_two_children() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive(
        "bundle.zip",
        &[
            Record::file(b"variant-a/textures/choice.dds", b"a\n"),
            Record::file(b"variant-b/textures/choice.dds", b"b\n"),
        ],
    );
    let session = fixture.open(&archive);
    assert_eq!(session["format"], json!("bundle"));
    let session = update(&mut fixture, &session, [0, 0, 1], true);
    let review = preview(&mut fixture, &session, vec![append("Bundle")]);
    assert_eq!(review["children"].as_array().unwrap().len(), 1);
    assert_eq!(
        file_rows(&review, 0),
        &vec![json!({
            "source": "variant-b/textures/choice.dds",
            "target": { "role": "data", "path": "textures/choice.dds" },
            "sha256": SHA_B,
            "len": 2,
        })]
    );

    let before = fixture.view()["profile"]["revision"].clone();
    let both = update(&mut fixture, &session, [0, 0, 0], true);
    assert!(
        both["violations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["kind"] == json!("cardinality")),
        "selecting both exclusive variants is invalid: {both}"
    );
    let refused = preview_error(&mut fixture, &both, vec![append("Bundle")]);
    assert_eq!(code(&refused), Code::InvalidRequest.as_str());
    assert_eq!(fixture.view()["profile"]["revision"], before);
    assert_eq!(fixture.member_count(), 0);
}

#[test]
fn independent_children_report_partial_publication() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive(
        "multi.zip",
        &[
            Record::file(b"A/textures/choice.dds", b"a\n"),
            Record::file(b"B/textures/choice.dds", b"b\n"),
            Record::file(b"C/textures/choice.dds", b"c\n"),
        ],
    );
    let session = fixture.open(&archive);
    assert_eq!(session["format"], json!("multi_mod"));
    assert_eq!(
        session["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["label"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["A", "B", "C"]
    );

    let prior = fixture.temp.path().join("prior.zip");
    fs::write(
        &prior,
        ClassicZip::new(&[Record::file(b"textures/choice.dds", b"prior B\n")]).bytes,
    )
    .unwrap();
    append_import(&mut fixture, &prior, "B");
    let before = fixture.view();
    let member = before["rows"][0]["memberId"].as_str().unwrap().to_owned();
    let prior_mod = before["rows"][0]["modId"].as_str().unwrap().to_owned();
    let prior_revision = before["profile"]["revision"].clone();

    let review = preview(
        &mut fixture,
        &session,
        vec![append("A"), replace(&member), append("C")],
    );
    let connection = rusqlite::Connection::open(fixture.app.join("catalog.sqlite3")).unwrap();
    connection
        .execute_batch(&format!(
            "CREATE TRIGGER fail_b BEFORE UPDATE OF publication ON imports \
             WHEN NEW.publication = 'intended' AND NEW.member_id = {member} \
             BEGIN SELECT RAISE(ABORT, 'synthetic pre-commit refusal'); END;"
        ))
        .unwrap();
    let applied = apply(&mut fixture, &review);
    let children = applied["children"].as_array().unwrap();
    assert_eq!(children.len(), 3);
    assert_eq!(children[0]["outcome"]["status"], json!("complete"));
    assert_eq!(children[1]["outcome"]["status"], json!("failed"));
    assert_eq!(children[2]["outcome"]["status"], json!("unstarted"));
    assert_eq!(children[1]["outcome"]["error"]["code"], json!("Storage"));
    let a_mod = children[0]["outcome"]["modId"].as_str().unwrap();
    assert_eq!(fixture.published(a_mod, "textures/choice.dds"), b"a\n");
    assert_eq!(
        fixture.published(&prior_mod, "textures/choice.dds"),
        b"prior B\n"
    );
    assert_eq!(
        fixture.view()["profile"]["revision"],
        children[0]["outcome"]["revision"]
    );
    assert_ne!(fixture.view()["profile"]["revision"], prior_revision);

    fixture.reopen();
    let replay = apply(&mut fixture, &review);
    assert_eq!(replay["children"], applied["children"]);
    assert_eq!(fixture.member_count(), 2);

    // Duplicate logical child destinations are refused at preview, before A.
    let duplicate = preview_error(&mut fixture, &session, vec![append("Same"), append("Same")]);
    assert_eq!(code(&duplicate), Code::TargetCollision.as_str());
    assert_eq!(duplicate["detail"], json!({ "first": 0, "second": 1 }));
    assert_eq!(fixture.member_count(), 2);
}

#[test]
fn close_or_disconnect_does_not_publish() {
    let mut fixture = Fixture::new();
    let archive = fixture.archive_bytes("fomod.zip", &fomod(b"b\n", &[]));
    let archive_bytes = read(&archive);
    let revision = fixture.view()["profile"]["revision"].clone();

    let opened = fixture.open(&archive);
    let selected = update(&mut fixture, &opened, [0, 0, 1], true);
    let draft_id = selected["draftId"].as_str().unwrap().to_owned();
    let profile = fixture.profile.clone();

    // Disconnect at a prompt: no close and no publication.
    fixture.reopen();
    assert_eq!(fixture.view()["profile"]["revision"], revision);
    let reopened = ok(
        &mut fixture.workspace,
        "installer_resume",
        json!({ "profileId": profile, "draftId": draft_id }),
    );
    let closed = ok(
        &mut fixture.workspace,
        "installer_close",
        json!({ "sessionId": reopened["sessionId"], "at": reopened["at"] }),
    );
    assert_eq!(closed, json!({ "closed": true }));
    assert_eq!(fixture.view()["profile"]["revision"], revision);
    assert_eq!(
        read(&archive),
        archive_bytes,
        "the admitted archive survives"
    );

    // A sibling draft is untouched by closing a different session.
    let sibling = fixture.open(&archive);
    let sibling = update(&mut fixture, &sibling, [0, 0, 1], true);
    let other = fixture.open(&archive);
    ok(
        &mut fixture.workspace,
        "installer_close",
        json!({ "sessionId": other["sessionId"], "at": other["at"] }),
    );
    let sibling = ok(
        &mut fixture.workspace,
        "installer_get",
        json!({ "sessionId": sibling["sessionId"] }),
    );
    assert_eq!(option(&sibling, 0, 0, 1)["selected"], json!(true));

    // Replaying a committed plan returns the recorded outcome and does not
    // publish a second member.
    let review = preview(&mut fixture, &sibling, vec![append("Selected")]);
    let first = apply(&mut fixture, &review);
    let count = fixture.member_count();
    let replay = apply(&mut fixture, &review);
    assert_eq!(replay["children"], first["children"]);
    assert_eq!(fixture.member_count(), count);
}

#[test]
fn preview_image_cannot_escape_admitted_stage() {
    let mut fixture = Fixture::new();
    // A valid 1x1 GIF so the normal case exercises a real decode.
    let gif: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    let normal = fixture.archive_bytes(
        "normal.zip",
        &fomod_with_image("preview/ok.gif", &[(b"preview/ok.gif", gif)]),
    );
    let session = fixture.open(&normal);
    let preview_image = &option(&session, 0, 0, 0)["preview"];
    assert_eq!(preview_image["kind"], json!("available"));
    assert!(preview_image["data"].as_str().unwrap_or_default().len() > 0);

    let sentinel = fixture.temp.path().join("sentinel.png");
    fs::write(&sentinel, b"outside\n").unwrap();
    let escape = fixture.archive_bytes("escape.zip", &fomod_with_image("../sentinel.png", &[]));
    let escaped = fixture.open(&escape);
    assert_eq!(
        option(&escaped, 0, 0, 0)["preview"],
        json!({ "kind": "unavailable", "reason": "outside_stage" })
    );
    assert_eq!(read(&sentinel), b"outside\n");
    let before_revision = fixture.view()["profile"]["revision"].clone();
    let before_archive = read(&escape);

    // A hidden option cannot be addressed even by its stable ID.
    let hidden = err(
        &mut fixture.workspace,
        "installer_update",
        json!({
            "sessionId": escaped["sessionId"],
            "at": escaped["at"],
            "option": { "step": 0, "group": 1, "option": 0 },
            "desired": true,
        }),
    );
    assert_eq!(code(&hidden), Code::OptionUnavailable.as_str());

    let huge = vec![0u8; 8 * 1024 * 1024];
    let oversized = fixture.archive_bytes(
        "oversized.zip",
        &fomod_with_image(
            "preview/huge.gif",
            &[(b"preview/huge.gif", huge.as_slice())],
        ),
    );
    let oversized_session = fixture.open(&oversized);
    assert_eq!(
        option(&oversized_session, 0, 0, 0)["preview"],
        json!({ "kind": "unavailable", "reason": "too_large" })
    );

    assert_eq!(fixture.view()["profile"]["revision"], before_revision);
    assert_eq!(read(&escape), before_archive, "no staged payload changed");
    assert_eq!(fixture.member_count(), 0);
}
