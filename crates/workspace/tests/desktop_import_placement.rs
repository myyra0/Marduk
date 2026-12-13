#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

mod support;

use std::{collections::BTreeMap, fs};

use marduk_workspace::{Code, Envelope};
use rusqlite::Connection;
use serde_json::{Value, json};
use support::{Fixture, err, expect_code, ok, read, send};
use zip_fixture::{ClassicZip, Record};

struct Placement {
    fixture: Fixture,
    installation: Value,
    profile: Value,
    separator: Value,
    anchor: Value,
}

impl Placement {
    fn new() -> Option<Self> {
        let mut fixture = Fixture::new();
        let setup = fixture.send("setup", json!({ "gameDir": fixture.game }));
        let installation = support::expect_ok(setup)["installation"]["id"].clone();
        let profile = support::expect_ok(fixture.send(
            "create_profile",
            json!({ "installationId": installation, "name": "Placement" }),
        ))["profile"]["id"]
            .clone();
        support::expect_ok(fixture.send(
            "select_profile",
            json!({ "installationId": installation, "profileId": profile }),
        ));
        let mut test = Self {
            fixture,
            installation,
            profile,
            separator: Value::Null,
            anchor: Value::Null,
        };
        if test.status()["availability"]["import"]["available"] != true {
            return None;
        }
        let at = test.revision();
        let lead = support::expect_ok(test.prepare("Lead", None, at));
        test.apply(&lead);
        let section = test.edit(json!({ "kind": "add_separator", "name": "Section" }));
        test.separator = section["rows"][1]["memberId"].clone();
        let at = test.revision();
        let anchor = support::expect_ok(test.prepare("Anchor", None, at));
        test.apply(&anchor);
        test.anchor = test.view()["rows"][2]["memberId"].clone();
        Some(test)
    }

    fn status(&mut self) -> Value {
        ok(&mut self.fixture.workspace, "status", json!({}))
    }

    fn revision(&mut self) -> Value {
        self.status()["profile"]["revision"].clone()
    }

    fn view(&mut self) -> Value {
        ok(
            &mut self.fixture.workspace,
            "profile_view",
            json!({ "profileId": self.profile }),
        )
    }

    fn edit(&mut self, edit: Value) -> Value {
        let at = self.view()["modlistAt"].clone();
        ok(
            &mut self.fixture.workspace,
            "edit_modlist",
            json!({ "profileId": self.profile, "at": at, "edit": edit }),
        )
    }

    fn prepare(&mut self, name: &str, before: Option<Value>, at: Value) -> Envelope<Value> {
        let archive = self.fixture.temp.path().join(format!("{name}.zip"));
        fs::write(
            &archive,
            ClassicZip::new(&[Record::file(b"textures/payload.dds", name.as_bytes())]).bytes,
        )
        .unwrap();
        let mut target = json!({ "kind": "append", "name": name });
        if let Some(before) = before {
            target["beforeMemberId"] = before;
        }
        send(
            &mut self.fixture.workspace,
            "import_preview",
            json!({ "archive": archive, "profileId": self.profile, "at": at, "target": target }),
        )
    }

    fn review(&mut self, name: &str, before: Value) -> Value {
        let at = self.revision();
        support::expect_ok(self.prepare(name, Some(before), at))
    }

    fn apply(&mut self, review: &Value) -> Value {
        ok(
            &mut self.fixture.workspace,
            "import_apply",
            json!({ "importId": review["id"] }),
        )
    }

    fn refuse_apply(&mut self, review: &Value, expected: Code) {
        expect_code(
            &err(
                &mut self.fixture.workspace,
                "import_apply",
                json!({ "importId": review["id"] }),
            ),
            expected.as_str(),
        );
    }

    fn document(&self) -> Vec<u8> {
        read(
            &self
                .fixture
                .app
                .join("profiles")
                .join(self.profile.as_str().unwrap())
                .join("modlist.toml"),
        )
    }

    fn payloads(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(self.fixture.app.join("mods"))
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                (
                    entry.file_name().into_string().unwrap(),
                    read(&entry.path().join("textures/payload.dds")),
                )
            })
            .collect()
    }
}

fn names(view: &Value) -> Vec<&str> {
    view["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap())
        .collect()
}

#[test]
fn import_places_new_member_at_reviewed_anchor() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let prior = test.view();
    let document = test.document();
    let payloads = test.payloads();
    let first = test.review("First", test.anchor.clone());
    assert_eq!(
        test.document(),
        document,
        "preview leaves order unpublished"
    );
    assert_eq!(test.payloads(), payloads, "preview leaves bytes private");
    let published = test.apply(&first);
    assert_eq!(published["members"][1]["displayName"], "First");
    assert_eq!(
        names(&test.view()),
        ["Lead", "Section", "First", "Anchor"],
        "Apply itself must insert before the reviewed member"
    );

    let second = test.review("Second", test.anchor.clone());
    test.apply(&second);
    let before_separator = test.review("Before section", test.separator.clone());
    test.apply(&before_separator);
    let view = test.view();
    assert_eq!(
        names(&view),
        [
            "Lead",
            "Before section",
            "Section",
            "First",
            "Second",
            "Anchor"
        ]
    );
    for (current, original) in [(0, 0), (2, 1), (5, 2)] {
        assert_eq!(view["rows"][current], prior["rows"][original]);
    }
    let payloads = test.payloads();
    for row in view["rows"].as_array().unwrap() {
        if let Some(mod_id) = row["modId"].as_str() {
            assert_eq!(payloads[mod_id], row["name"].as_str().unwrap().as_bytes());
        }
    }
}

#[test]
fn anchored_import_refuses_missing_member_before_publication() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let document = test.document();
    let payloads = test.payloads();
    let at = test.revision();
    match test.prepare("Missing", Some(json!("999999")), at) {
        Envelope::Error { error } => assert_eq!(error.code, Code::MemberNotFound),
        Envelope::Ok { result } => test.refuse_apply(&result, Code::MemberNotFound),
    }
    assert_eq!(test.document(), document);
    assert_eq!(test.payloads(), payloads);
}

#[test]
fn anchored_import_refuses_stale_revision_and_removed_anchor() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let at = test.revision();
    let review = test.review("Stale", test.anchor.clone());
    test.edit(json!({ "kind": "remove", "memberIds": [test.anchor] }));
    let document = test.document();
    let payloads = test.payloads();
    let refused = support::expect_error(test.prepare("Old token", Some(test.anchor.clone()), at));
    expect_code(&refused, Code::StalePlan.as_str());
    test.refuse_apply(&review, Code::StalePlan);
    assert_eq!(test.document(), document);
    assert_eq!(test.payloads(), payloads);
    assert_eq!(names(&test.view()), ["Lead", "Section"]);
}

#[test]
fn anchored_import_refuses_a_profile_switch() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let review = test.review("Wrong profile", test.separator.clone());
    let document = test.document();
    let payloads = test.payloads();
    let other = ok(
        &mut test.fixture.workspace,
        "create_profile",
        json!({ "installationId": test.installation, "name": "Other" }),
    );
    let other_id = &other["profile"]["id"];
    let selected = ok(
        &mut test.fixture.workspace,
        "select_profile",
        json!({ "installationId": test.installation, "profileId": other_id }),
    );
    assert_eq!(selected["profile"]["id"], *other_id);
    test.refuse_apply(&review, Code::StalePlan);
    assert_eq!(test.document(), document);
    assert_eq!(test.payloads(), payloads);
    assert_eq!(
        ok(
            &mut test.fixture.workspace,
            "profile_view",
            json!({ "profileId": other_id }),
        )["rows"],
        other["rows"]
    );
}

#[test]
fn anchored_import_replay_returns_the_original_receipt() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let review = test.review("Replay", test.anchor.clone());
    let receipt = test.apply(&review);
    test.edit(json!({ "kind": "add_separator", "name": "Later edit" }));
    let document = test.document();
    let payloads = test.payloads();
    test.fixture.workspace = test.fixture.reopen();
    assert_eq!(test.apply(&review), receipt);
    assert_eq!(test.document(), document);
    assert_eq!(test.payloads(), payloads);
    assert_eq!(
        names(&test.view()),
        ["Lead", "Section", "Replay", "Anchor", "Later edit"]
    );
}

#[test]
fn anchored_import_interruption_preserves_prior_order_and_payloads() {
    let Some(mut test) = Placement::new() else {
        return;
    };
    let review = test.review("Interrupted", test.separator.clone());
    let document = test.document();
    let prior = test.payloads();
    let database = Connection::open(test.fixture.app.join("catalog.sqlite3")).unwrap();
    // Fail after the intent and payload move, before writing modlist.toml.
    database
        .execute(
            "CREATE TRIGGER cut_publication BEFORE INSERT ON mods \
             BEGIN SELECT RAISE(ABORT, 'publication interrupted'); END",
            [],
        )
        .unwrap();
    test.refuse_apply(&review, Code::Storage);
    database
        .execute("DROP TRIGGER cut_publication", [])
        .unwrap();
    assert_eq!(test.document(), document);
    let moved = test.payloads();
    assert_eq!(moved.len(), prior.len() + 1);
    for (id, bytes) in &prior {
        assert_eq!(&moved[id], bytes);
    }
    let (_, bytes) = moved
        .iter()
        .find(|(id, _)| !prior.contains_key(*id))
        .unwrap();
    assert_eq!(bytes, b"Interrupted");

    test.fixture.workspace = test.fixture.reopen();
    test.refuse_apply(&review, Code::ImportNotPrepared);
    assert_eq!(test.document(), document);
    assert_eq!(test.payloads(), moved);
    assert_eq!(names(&test.view()), ["Lead", "Section", "Anchor"]);
}
