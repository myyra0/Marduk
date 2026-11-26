//! Workspace oracle for group review, publication, and scoped row transfers.

use std::fs;
use std::path::PathBuf;

use marduk_storage::Catalog;
use marduk_workspace::{Code, Envelope};
use serde_json::{Value, json};
use support::{Fixture, canonical_id, err, expect_code, ok, read, send, sha256_hex};

mod support;

const ASSET: &str = "textures/stone.dds";

struct Profiles {
    fixture: Fixture,
    installation: String,
    a: String,
    b: String,
}

impl Profiles {
    fn new() -> Self {
        let mut fixture = Fixture::new();
        let args = json!({ "gameDir": fixture.game.to_str().unwrap() });
        let status = ok(&mut fixture.workspace, "setup", args);
        let installation = text(&status["installation"], "id");
        let a = text(&status["profile"], "id");
        let b = text(
            &ok(
                &mut fixture.workspace,
                "create_profile",
                json!({"installationId": installation, "name": "Testing"}),
            )["profile"],
            "id",
        );
        Self {
            fixture,
            installation,
            a,
            b,
        }
    }

    fn seed_group(&mut self) -> String {
        let group = Catalog::open(&self.fixture.app)
            .unwrap()
            .create_group_profile(
                canonical_id(&self.installation),
                "Combined",
                &[canonical_id(&self.a), canonical_id(&self.b)],
            )
            .unwrap();
        group.header.id.to_string()
    }

    fn view(&mut self, profile: &str) -> Value {
        self.ok("profile_view", json!({ "profileId": profile }))
    }

    fn edit(&mut self, profile: &str, edit: Value) -> Value {
        let at = text(&self.view(profile), "modlistAt");
        self.ok(
            "edit_modlist",
            json!({ "profileId": profile, "at": at, "edit": edit }),
        )
    }

    fn add_mod(&mut self, profile: &str, name: &str, bytes: &[u8]) -> (String, String) {
        let view = self.edit(profile, json!({ "kind": "create_empty", "name": name }));
        let row = view["rows"].as_array().unwrap().last().unwrap();
        let member = text(row, "memberId");
        let mod_id = text(row, "modId");
        let asset = self.mod_dir(&mod_id).join(ASSET);
        fs::create_dir_all(asset.parent().unwrap()).unwrap();
        fs::write(&asset, bytes).unwrap();
        self.edit(
            profile,
            json!({ "kind": "set_enabled", "memberIds": [member], "enabled": true }),
        );
        (member, mod_id)
    }

    fn profile_file(&self, profile: &str, name: &str) -> PathBuf {
        self.fixture.app.join("profiles").join(profile).join(name)
    }

    fn profile_bytes(&self, profile: &str) -> [Vec<u8>; 3] {
        ["profile.toml", "modlist.toml", "loadorder.txt"]
            .map(|name| read(&self.profile_file(profile, name)))
    }

    fn mod_dir(&self, id: &str) -> PathBuf {
        self.fixture.app.join("mods").join(id)
    }

    fn ok(&mut self, op: &str, args: Value) -> Value {
        let envelope = send(&mut self.fixture.workspace, op, args);
        assert!(envelope.is_ok(), "{op} refused: {envelope:?}");
        let Envelope::Ok { result } = envelope else {
            unreachable!()
        };
        result
    }

    fn refuse(&mut self, op: &str, args: Value, code: Code) {
        expect_code(&err(&mut self.fixture.workspace, op, args), code.as_str());
    }

    fn group_preview(&mut self, change: Value) -> Value {
        self.ok(
            "group_preview",
            json!({ "installationId": self.installation, "change": change }),
        )
    }

    fn group_apply_args(&self, preview: &Value) -> Value {
        json!({ "installationId": self.installation, "planId": text(preview, "planId") })
    }

    fn transfer_preview(&mut self, transfer: &Value) -> Value {
        self.ok(
            "profile_transfer_preview",
            json!({ "installationId": self.installation, "transfer": transfer }),
        )
    }

    fn transfer_apply_args(&self, preview: &Value, transfer: &Value) -> Value {
        json!({
            "installationId": self.installation,
            "action": { "kind": "apply", "planId": text(preview, "planId"), "transfer": transfer }
        })
    }
}

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("missing {field}: {value}"))
        .to_owned()
}

fn owner(profile: &str, member: &str) -> Value {
    json!({ "profileId": profile, "memberId": member })
}

#[test]
fn group_preview_lists_origin_counts_and_effects() {
    let mut p = Profiles::new();
    let (a, b) = (p.a.clone(), p.b.clone());
    let (first, first_mod) = p.add_mod(&a, "Stone", b"a");
    let (excluded, _) = p.add_mod(&a, "Excluded", b"excluded");
    let (later, later_mod) = p.add_mod(&b, "Stone", b"b");
    let (missing, missing_mod) = p.add_mod(&b, "Missing", b"missing");
    let (disabled, disabled_mod) = p.add_mod(&b, "Disabled", b"disabled");
    p.edit(
        &b,
        json!({ "kind": "set_enabled", "memberIds": [disabled], "enabled": false }),
    );
    fs::remove_dir_all(p.mod_dir(&missing_mod)).unwrap();

    let group = p.seed_group();
    let path = p.profile_file(&group, "group.toml");
    let (a_before, b_before, group_before) =
        (p.profile_bytes(&a), p.profile_bytes(&b), read(&path));
    let spec = json!({ "members": [b, a], "exclusions": [owner(&a, &excluded)] });
    let preview = p.group_preview(json!({ "kind": "edit", "profileId": group, "spec": spec }));
    assert_ne!(first_mod, later_mod);
    assert_eq!(preview["spec"], spec);
    assert_eq!(
        preview["rows"],
        json!([
            { "owner": owner(&b, &later), "ownerName": "Testing", "modId": later_mod, "name": "Stone", "status": "active" },
            { "owner": owner(&b, &missing), "ownerName": "Testing", "modId": missing_mod, "name": "Missing", "status": "missing" },
            { "owner": owner(&b, &disabled), "ownerName": "Testing", "modId": disabled_mod, "name": "Disabled", "status": "disabled" },
            { "owner": owner(&a, &first), "ownerName": "Default", "modId": first_mod, "name": "Stone", "status": "active" },
        ])
    );
    assert_eq!(
        preview["counts"],
        json!({ "effectiveRows": 4, "excludedRows": 1, "missingOwners": 1 })
    );
    assert_eq!(
        preview["winners"],
        json!([{ "role": "data", "path": ASSET, "owner": owner(&a, &first) }])
    );
    assert_eq!(read(&path), group_before);
    assert_eq!(p.profile_bytes(&a), a_before);
    assert_eq!(p.profile_bytes(&b), b_before);
}

#[test]
fn group_apply_publishes_only_the_reviewed_group() {
    let mut p = Profiles::new();
    let (a, b) = (p.a.clone(), p.b.clone());
    let (excluded, _) = p.add_mod(&a, "Excluded", b"excluded");
    let group = p.seed_group();
    let path = p.profile_file(&group, "group.toml");
    let before = read(&path);
    let change = json!({
        "kind": "edit", "profileId": group,
        "spec": { "members": [b, a], "exclusions": [owner(&a, &excluded)] },
    });

    let stale_member = p.group_preview(change.clone());
    p.add_mod(&b, "New member", b"after review");
    p.refuse(
        "group_apply",
        p.group_apply_args(&stale_member),
        Code::StalePlan,
    );
    assert_eq!(read(&path), before);

    let stale_group = p.group_preview(json!({
        "kind": "edit", "profileId": group,
        "spec": { "members": [b], "exclusions": [] },
    }));
    let preview = p.group_preview(change);
    let (a_before, b_before, group_local_before) = (
        p.profile_bytes(&a),
        p.profile_bytes(&b),
        p.profile_bytes(&group),
    );
    let result = p.ok("group_apply", p.group_apply_args(&preview));
    assert_eq!(result["profile"]["id"], group);
    assert_eq!(result["spec"]["members"], json!([b, a]));
    assert_eq!(result["spec"]["exclusions"], json!([owner(&a, &excluded)]));
    let published = format!(
        "[[members]]\nprofile_id = {b}\n\n[[members]]\nprofile_id = {a}\n\n\
         [[exclusions]]\nprofile_id = {a}\nmember_id = {excluded}\n"
    );
    assert_eq!(read(&path), published.as_bytes());
    assert_eq!(result["groupAt"], sha256_hex(published.as_bytes()));
    p.refuse(
        "group_apply",
        p.group_apply_args(&stale_group),
        Code::StalePlan,
    );
    assert_eq!(read(&path), published.as_bytes());
    assert_eq!(p.profile_bytes(&a), a_before);
    assert_eq!(p.profile_bytes(&b), b_before);
    assert_eq!(p.profile_bytes(&group), group_local_before);

    let list = json!({ "installationId": p.installation });
    let registered = p.ok("list_profiles", list.clone());
    let create =
        p.group_preview(json!({ "kind": "create", "name": "New group", "members": [b, a] }));
    assert_eq!(p.ok("list_profiles", list), registered);
    let created = p.ok("group_apply", p.group_apply_args(&create));
    assert_eq!(created["profile"]["name"], "New group");
    let created_id = text(&created["profile"], "id");
    assert_ne!(created_id, group);
    assert_eq!(
        created["spec"],
        json!({ "members": [b, a], "exclusions": [] })
    );
    let mut catalog = Catalog::open(&p.fixture.app).unwrap();
    assert_eq!(
        catalog
            .group_view(canonical_id(&created_id))
            .unwrap()
            .members,
        [canonical_id(&b), canonical_id(&a)]
    );
    assert_eq!(p.profile_bytes(&a), a_before);
    assert_eq!(p.profile_bytes(&b), b_before);
}

#[test]
fn transfer_preview_binds_both_scopes_and_kind() {
    let mut p = Profiles::new();
    let (a, b) = (p.a.clone(), p.b.clone());
    let (source, source_mod) = p.add_mod(&a, "Stone", b"source");
    let target = p.edit(&b, json!({ "kind": "add_separator", "name": "Section" }));
    let before = text(&target["rows"][0], "memberId");
    let (a_before, b_before) = (p.profile_bytes(&a), p.profile_bytes(&b));
    for action in [
        json!({ "kind": "link" }),
        json!({ "kind": "copy" }),
        json!({ "kind": "move", "method": "copy" }),
    ] {
        let transfer = json!({
            "sourceProfileId": a, "sourceMemberId": source, "targetProfileId": b,
            "action": action, "beforeMemberId": before,
        });
        let preview = p.transfer_preview(&transfer);
        assert_eq!(preview["installationId"], p.installation);
        assert_eq!(preview["transfer"], transfer);
        assert_eq!(preview["sourceProfileName"], "Default");
        assert_eq!(preview["targetProfileName"], "Testing");
        assert_eq!(preview["sourceModId"], source_mod);
        assert_eq!(preview["beforeMemberName"], "Section");

        for (field, substitute) in [
            ("sourceProfileId", json!(b)),
            ("sourceMemberId", json!(before)),
            ("targetProfileId", json!(a)),
            ("action", json!({ "kind": "move", "method": "link" })),
            ("beforeMemberId", Value::Null),
        ] {
            let mut changed = transfer.clone();
            changed[field] = substitute;
            p.refuse(
                "profile_transfer_apply",
                p.transfer_apply_args(&preview, &changed),
                Code::StalePlan,
            );
        }
    }
    assert_eq!(p.profile_bytes(&a), a_before);
    assert_eq!(p.profile_bytes(&b), b_before);
}

#[test]
fn transfer_apply_reports_partial_commit() {
    let mut p = Profiles::new();
    let (a, b) = (p.a.clone(), p.b.clone());
    let (source, source_mod) = p.add_mod(&a, "Stone", b"source");
    let (same_name, existing_mod) = p.add_mod(&b, "Stone", b"existing");
    let source_revision = text(&p.ok("status", json!({}))["profile"], "revision");
    let transfer = json!({
        "sourceProfileId": a, "sourceMemberId": source, "targetProfileId": b,
        "action": { "kind": "move", "method": "copy" }, "beforeMemberId": same_name,
    });
    let preview = p.transfer_preview(&transfer);
    let source_before = p.profile_bytes(&a);
    let apply = p.transfer_apply_args(&preview, &transfer);

    // Refuse only source replacement; target publication must still succeed.
    #[cfg(unix)]
    let restricted = p
        .profile_file(&a, "modlist.toml")
        .parent()
        .unwrap()
        .to_path_buf();
    #[cfg(windows)]
    let restricted = p.profile_file(&a, "modlist.toml");
    let original = fs::metadata(&restricted).unwrap().permissions();
    let mut readonly = original.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&restricted, readonly).unwrap();
    let result = send(&mut p.fixture.workspace, "profile_transfer_apply", apply);
    fs::set_permissions(&restricted, original).unwrap();
    assert!(
        result.is_ok(),
        "Move must report its committed target: {result:?}"
    );
    let Envelope::Ok { result } = result else {
        unreachable!()
    };
    assert_eq!(result["outcome"], "target_committed_source_pending");
    let pending = &result["pending"];
    assert_eq!(pending["sourceProfileId"], a);
    assert_eq!(pending["sourceMemberId"], source);
    assert_eq!(pending["sourceRevision"], source_revision);
    assert_eq!(pending["targetProfileId"], b);
    let target_member = text(pending, "targetMemberId");
    let target_mod = text(pending, "targetModId");
    assert_ne!(target_mod, source_mod);
    assert_ne!(target_mod, existing_mod);
    assert_eq!(read(&p.mod_dir(&target_mod).join(ASSET)), b"source");
    assert_eq!(read(&p.mod_dir(&existing_mod).join(ASSET)), b"existing");
    assert_eq!(p.profile_bytes(&a), source_before);
    let target = p.view(&b);
    assert_eq!(target["rows"][0]["memberId"], target_member);
    assert_eq!(target["rows"][0]["modId"], target_mod);
    assert_eq!(target["rows"][1]["memberId"], same_name);
    assert_eq!(target["rows"].as_array().unwrap().len(), 2);
    let target_before = p.profile_bytes(&b);
    let mod_count = fs::read_dir(p.fixture.app.join("mods")).unwrap().count();

    p.fixture.workspace = p.fixture.reopen();
    let mut finish = json!({
        "installationId": p.installation,
        "action": { "kind": "finish", "pending": pending },
    });
    finish["action"]["pending"]["targetMemberId"] = json!(same_name);
    p.refuse("profile_transfer_apply", finish.clone(), Code::StalePlan);
    assert_eq!(p.profile_bytes(&a), source_before);
    finish["action"]["pending"]["targetMemberId"] = json!(target_member);
    let result = p.ok("profile_transfer_apply", finish);
    assert_eq!(result["outcome"], "complete");
    assert_eq!(result["target"]["profile"]["id"], b);
    assert_eq!(result["target"]["rows"], target["rows"]);
    assert_eq!(p.view(&a)["rows"], json!([]));
    assert_eq!(p.profile_bytes(&b), target_before);
    assert_eq!(
        fs::read_dir(p.fixture.app.join("mods")).unwrap().count(),
        mod_count
    );
    assert_eq!(read(&p.mod_dir(&source_mod).join(ASSET)), b"source");

    let transfer = json!({
        "sourceProfileId": b, "sourceMemberId": same_name, "targetProfileId": a,
        "action": { "kind": "link" },
    });
    let preview = p.transfer_preview(&transfer);
    let linked = p.ok(
        "profile_transfer_apply",
        p.transfer_apply_args(&preview, &transfer),
    );
    assert_eq!(linked["outcome"], "complete");
    assert_eq!(linked["target"]["rows"][0]["modId"], existing_mod);
    assert_eq!(
        fs::read_dir(p.fixture.app.join("mods")).unwrap().count(),
        mod_count
    );
}

#[test]
fn group_edit_redirects_to_the_owning_profile() {
    let mut p = Profiles::new();
    let b = p.b.clone();
    let (member, _) = p.add_mod(&b, "Owned by Testing", b"owner");
    let group = p.seed_group();
    let preview = p.group_preview(json!({ "kind": "edit", "profileId": group }));
    assert_eq!(preview["rows"][0]["owner"], owner(&b, &member));
    let (owner_before, group_before) = (p.profile_bytes(&b), p.profile_bytes(&group));
    let edit = json!({ "kind": "set_member", "memberId": member, "patch": { "enabled": false } });
    let group_at = text(&p.view(&group), "modlistAt");
    p.refuse(
        "edit_modlist",
        json!({ "profileId": group, "at": group_at, "edit": edit }),
        Code::InvalidRequest,
    );
    assert_eq!(p.profile_bytes(&b), owner_before);
    assert_eq!(p.profile_bytes(&group), group_before);

    let selected = p.ok(
        "select_profile",
        json!({ "installationId": p.installation, "profileId": preview["rows"][0]["owner"]["profileId"] }),
    );
    assert_eq!(selected["profile"]["id"], b);
    assert_eq!(
        p.profile_bytes(&b),
        owner_before,
        "a redirect is not an edit"
    );
    assert_eq!(p.edit(&b, edit)["rows"][0]["enabled"], false);
    assert_eq!(p.profile_bytes(&group), group_before);
}
