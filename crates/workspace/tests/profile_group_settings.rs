//! P02.4 acceptance tests for group-owned writable files.

mod support;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

use marduk_core::ids::ProfileId;
use marduk_core::targets::RelativePath;
use marduk_games::skyrim_se::parse_loadorder;
use marduk_workspace::{
    Code, Envelope, GroupAdoption, GroupAdoptionDecision, GroupAdoptionSource, GroupIniEdit,
    GroupSettingsChange, GroupSettingsPreview, GroupSettingsStatus, SortRow, WireError, Workspace,
};
use serde_json::{Value, json};
use support::{Fixture, canonical_id, err, expect_code, ok, read, sha256_hex};

const ORDER: &str = "loadorder.txt";
const INI: &str = "Skyrim.ini";
const PREFS: &str = "SkyrimPrefs.ini";
const CUSTOM: &str = "SkyrimCustom.ini";

// A cut child can inherit another fixture's writer lock until exec.
static SERIAL: Mutex<()> = Mutex::new(());

fn path(name: &str) -> RelativePath {
    RelativePath::parse(name).unwrap()
}

fn checked<T: std::fmt::Debug>(result: Result<T, WireError>) -> T {
    assert!(
        result.is_ok(),
        "expected checked group settings operation: {result:?}"
    );
    result.unwrap()
}

struct Profiles {
    fixture: Fixture,
    installation: String,
    a: ProfileId,
    b: ProfileId,
    _serial: MutexGuard<'static, ()>,
}

impl Profiles {
    fn new() -> Self {
        let serial = SERIAL.lock().unwrap_or_else(|poison| poison.into_inner());
        let mut fixture = Fixture::new();
        let status = ok(
            &mut fixture.workspace,
            "setup",
            json!({ "gameDir": fixture.game }),
        );
        let installation = status["installation"]["id"].as_str().unwrap().to_owned();
        let a = id(&status["profile"]);
        let b = id(&ok(
            &mut fixture.workspace,
            "create_profile",
            json!({ "installationId": installation, "name": "B" }),
        )["profile"]);
        Self {
            fixture,
            installation,
            a,
            b,
            _serial: serial,
        }
    }

    fn send(&mut self, op: &str, args: Value) -> Value {
        ok(&mut self.fixture.workspace, op, args)
    }

    fn group_change(&mut self, change: Value) -> Value {
        let preview = self.send(
            "group_preview",
            json!({ "installationId": self.installation, "change": change }),
        );
        self.send(
            "group_apply",
            json!({ "installationId": self.installation, "planId": preview["planId"] }),
        )
    }

    fn materialize(&mut self) -> ProfileId {
        id(&self.group_change(json!({
            "kind": "create", "name": "Combined",
            "members": [self.a.get().to_string(), self.b.get().to_string()],
        }))["profile"])
    }

    fn dir(&self, profile: ProfileId) -> PathBuf {
        self.fixture
            .app
            .join("profiles")
            .join(profile.get().to_string())
    }

    fn write(&self, profile: ProfileId, name: &str, bytes: &[u8]) {
        let file = self.dir(profile).join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }

    fn add_plugins(
        &mut self,
        profile: ProfileId,
        name: &str,
        plugins: &[&str],
        enabled: bool,
    ) -> (PathBuf, String, String) {
        let profile = profile.get().to_string();
        let view = self.send("profile_view", json!({ "profileId": profile }));
        let view = self.send(
            "edit_modlist",
            json!({
                "profileId": profile, "at": view["modlistAt"],
                "edit": { "kind": "create_empty", "name": name },
            }),
        );
        let row = view["rows"].as_array().unwrap().last().unwrap();
        let member_id = row["memberId"].as_str().unwrap().to_owned();
        let mod_id = row["modId"].as_str().unwrap().to_owned();
        let payload = self.fixture.app.join("mods").join(&mod_id);
        let mut header = [0; 24];
        header[..4].copy_from_slice(b"TES4");
        for plugin in plugins {
            fs::write(payload.join(plugin), header).unwrap();
        }
        self.send(
            "edit_modlist",
            json!({
                "profileId": profile, "at": view["modlistAt"],
                "edit": { "kind": "set_enabled", "memberIds": [member_id], "enabled": enabled },
            }),
        );
        (payload, member_id, mod_id)
    }

    fn review(&mut self, group: ProfileId, change: GroupSettingsChange) -> GroupSettingsPreview {
        checked(self.fixture.workspace.group_settings_preview(group, change))
    }

    fn apply(
        &mut self,
        review: &GroupSettingsPreview,
        decisions: &[GroupAdoptionDecision],
    ) -> GroupSettingsStatus {
        checked(
            self.fixture
                .workspace
                .group_settings_apply(&review.plan_id, decisions),
        )
    }

    fn status(&mut self, group: ProfileId) -> GroupSettingsStatus {
        checked(self.fixture.workspace.group_settings_status(group))
    }
}

fn id(header: &Value) -> ProfileId {
    ProfileId::new(canonical_id(header["id"].as_str().unwrap()))
}

fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, snapshot: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let at = entry.path();
            if entry.file_type().unwrap().is_dir() {
                visit(root, &at, snapshot);
            } else {
                snapshot.insert(at.strip_prefix(root).unwrap().to_owned(), read(&at));
            }
        }
    }
    let mut snapshot = BTreeMap::new();
    visit(root, root, &mut snapshot);
    snapshot
}

fn edit(rows: &[(&str, bool)], inis: &[(&str, &[u8])]) -> GroupSettingsChange {
    GroupSettingsChange::Edit {
        loadorder: Some(
            rows.iter()
                .map(|&(name, enabled)| SortRow {
                    name: name.to_owned(),
                    enabled,
                })
                .collect(),
        ),
        inis: inis
            .iter()
            .map(|&(name, bytes)| GroupIniEdit {
                name: path(name),
                bytes: bytes.to_vec(),
            })
            .collect(),
    }
}

fn source(profile: ProfileId, name: &str) -> GroupAdoptionSource {
    GroupAdoptionSource {
        profile,
        path: path(name),
    }
}

fn adoption(profile: ProfileId, name: &str, target: &str) -> GroupAdoption {
    GroupAdoption {
        source: source(profile, name),
        target: path(target),
    }
}

fn assert_adoptions(actual: &[GroupAdoption], expected: &[GroupAdoption]) {
    assert_eq!(actual.len(), expected.len(), "{actual:?}");
    for item in expected {
        assert!(actual.contains(item), "missing {item:?} in {actual:?}");
    }
}

#[test]
fn group_plugin_seed_uses_first_occurrence_and_any_active_source() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "A plugins", &["Shared.esp", "AOnly.esp"], true);
    profiles.add_plugins(profiles.a, "Disabled", &["Hidden.esp"], false);
    profiles.add_plugins(profiles.b, "B plugins", &["sHaReD.ESP", "BOnly.esp"], true);
    profiles.write(profiles.a, ORDER, b"Shared.esp\n*AOnly.esp\n*Hidden.esp\n");
    profiles.write(profiles.b, ORDER, b"*BOnly.esp\n*sHaReD.ESP\n");

    let group = profiles.materialize();
    let seeded = parse_loadorder(&read(&profiles.dir(group).join(ORDER))).unwrap();
    assert_eq!(
        seeded
            .iter()
            .map(|row| (row.name.as_str(), row.enabled))
            .collect::<Vec<_>>(),
        [
            ("Shared.esp", true),
            ("AOnly.esp", true),
            ("BOnly.esp", true)
        ],
        "B enables the case identity first listed by A without moving its row",
    );
}

#[test]
fn group_settings_edit_touches_only_group_bytes() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "A plugins", &["First.esp", "Second.esp"], true);
    profiles.write(profiles.a, ORDER, b"*First.esp\n*Second.esp\n");
    profiles.write(profiles.b, ORDER, b"First.esp\n");
    profiles.write(profiles.a, INI, b"[a]\n");
    profiles.write(profiles.b, INI, b"[b]\n");
    let group = profiles.materialize();
    profiles.write(group, INI, b"[group]\n");
    let live_plugins = profiles.fixture.temp.path().join("live/plugins");
    let live_ini = profiles.fixture.temp.path().join("live/ini");
    fs::create_dir_all(&live_plugins).unwrap();
    fs::create_dir_all(&live_ini).unwrap();
    fs::write(live_plugins.join("plugins.txt"), b"*Live.esp\r\n").unwrap();
    fs::write(live_ini.join(INI), b"[live]\r\n").unwrap();
    profiles.fixture.workspace.proof().set_settings_paths(
        canonical_id(&profiles.installation),
        live_plugins.clone(),
        live_ini.clone(),
    );
    let a_before = files(&profiles.dir(profiles.a));
    let b_before = files(&profiles.dir(profiles.b));
    let live_before = (
        files(&live_plugins),
        files(&live_ini),
        files(&profiles.fixture.game),
    );
    let group_before = files(&profiles.dir(group));
    let before = profiles.status(group);

    let change = edit(
        &[("Second.esp", true), ("First.esp", false)],
        &[(INI, b"[edited]\n")],
    );
    let review = profiles.review(group, change);
    assert_eq!(
        files(&profiles.dir(group)),
        group_before,
        "preview writes nothing"
    );
    let published = profiles.apply(&review, &[]);

    let order = profiles.dir(group).join(ORDER);
    assert_eq!(read(&order), b"*Second.esp\nFirst.esp\n");
    assert_eq!(read(&profiles.dir(group).join(INI)), b"[edited]\n");
    assert_ne!(
        published.at, before.at,
        "publication seals the edited group bytes"
    );
    assert_eq!(profiles.status(group), published);
    assert_eq!(files(&profiles.dir(profiles.a)), a_before);
    assert_eq!(files(&profiles.dir(profiles.b)), b_before);
    assert_eq!(
        (
            files(&live_plugins),
            files(&live_ini),
            files(&profiles.fixture.game)
        ),
        live_before
    );

    let stale = profiles.review(
        group,
        edit(
            &[("First.esp", true), ("Second.esp", true)],
            &[(INI, b"[stale]\n")],
        ),
    );
    profiles.write(group, INI, b"[external]\n");
    let refused = profiles
        .fixture
        .workspace
        .group_settings_apply(&stale.plan_id, &[]);
    assert!(
        matches!(refused, Err(ref error) if error.code == Code::StalePlan),
        "{refused:?}"
    );
    assert_eq!(read(&order), b"*Second.esp\nFirst.esp\n");
    assert_eq!(read(&profiles.dir(group).join(INI)), b"[external]\n");
}

#[test]
fn interrupted_second_publish_keeps_originals() {
    const CUT_APP: &str = "MARDUK_TEST_GROUP_SETTINGS_CUT_APP";
    const CUT_GROUP: &str = "MARDUK_TEST_GROUP_SETTINGS_CUT_GROUP";
    if let Some(app) = std::env::var_os(CUT_APP) {
        let mut workspace = Workspace::open(Path::new(&app)).unwrap();
        let group = ProfileId::new(canonical_id(&std::env::var(CUT_GROUP).unwrap()));
        let review =
            checked(workspace.group_settings_preview(group, edit(&[("First.esp", false)], &[])));
        let result = workspace.group_settings_apply(&review.plan_id, &[]);
        panic!("Apply returned before the pre-ack cut: {result:?}");
    }

    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "First", &["First.esp"], true);
    profiles.write(profiles.a, ORDER, b"First.esp\n");
    let group = profiles.materialize();
    let review = profiles.review(
        group,
        edit(&[("First.esp", true)], &[(INI, b"[original]\n")]),
    );
    let first = profiles.apply(&review, &[]);
    assert!(!first.pending);
    let directory = profiles.dir(group);
    let before = files(&directory);
    assert_eq!(read(&directory.join(ORDER)), b"*First.esp\n");
    let cut = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "interrupted_second_publish_keeps_originals"])
        .env(CUT_APP, &profiles.fixture.app)
        .env(CUT_GROUP, group.get().to_string())
        .env("MARDUK_TEST_FILE_EDIT_CUT_POINT", "before_ack")
        .output()
        .unwrap();
    assert_eq!(
        cut.status.code(),
        Some(42),
        "{}",
        String::from_utf8_lossy(&cut.stdout)
    );
    assert_eq!(
        read(&directory.join(ORDER)),
        b"First.esp\n",
        "new public bytes are complete"
    );
    assert_eq!(read(&directory.join(INI)), b"[original]\n");
    assert!(
        profiles.status(group).pending,
        "a replacement without ACK is pending"
    );

    let restored = checked(profiles.fixture.workspace.group_settings_recover(group));
    assert_eq!(restored, first);
    assert_eq!(
        files(&directory),
        before,
        "restored originals, without a duplicate"
    );
    assert_eq!(profiles.status(group), restored);
}

#[test]
fn manual_group_bytes_are_not_overwritten_on_rebuild() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "A plugin", &["First.esp"], true);
    profiles.write(profiles.a, ORDER, b"*First.esp\n");
    let group = profiles.materialize();
    let manual_order = b"# my order\r\nFirst.esp\r\n";
    let manual_ini = b"; my settings\r\n[manual]\r\n";
    profiles.write(group, ORDER, manual_order);
    profiles.write(group, INI, manual_ini);
    profiles.write(profiles.a, INI, b"[do not overwrite]\n");
    profiles.write(profiles.a, PREFS, b"[unapproved]\n");
    profiles.write(profiles.b, CUSTOM, b"[approved]\n");
    profiles.group_change(json!({
        "kind": "edit", "profileId": group.get().to_string(),
        "spec": { "members": [profiles.b.get().to_string(), profiles.a.get().to_string()],
                  "exclusions": [] },
    }));
    let group_dir = profiles.dir(group);
    assert_eq!(read(&group_dir.join(ORDER)), manual_order);
    assert_eq!(read(&group_dir.join(INI)), manual_ini);
    let before = files(&group_dir);
    let review = profiles.review(group, GroupSettingsChange::Rebuild { outputs: vec![] });
    let prefs = adoption(profiles.a, PREFS, PREFS);
    let custom = adoption(profiles.b, CUSTOM, CUSTOM);
    assert_adoptions(&review.proposed, &[prefs, custom.clone()]);
    assert_eq!(
        files(&group_dir),
        before,
        "proposing candidates does not adopt them"
    );
    profiles.apply(&review, &[GroupAdoptionDecision::Copy(custom)]);

    assert_eq!(read(&group_dir.join(ORDER)), manual_order);
    assert_eq!(read(&group_dir.join(INI)), manual_ini);
    assert_eq!(read(&group_dir.join(CUSTOM)), b"[approved]\n");
    assert!(!group_dir.join(PREFS).exists());
}

#[test]
fn deleted_or_disabled_adoption_is_not_recreated() {
    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    profiles.write(profiles.a, INI, b"[adopted]\n");
    profiles.write(profiles.b, PREFS, b"[disabled]\n");
    let review = profiles.review(group, GroupSettingsChange::Rebuild { outputs: vec![] });
    let adopted = adoption(profiles.a, INI, INI);
    let disabled = adoption(profiles.b, PREFS, PREFS);
    assert_adoptions(&review.proposed, &[adopted.clone(), disabled]);
    let original = profiles.apply(
        &review,
        &[
            GroupAdoptionDecision::Copy(adopted.clone()),
            GroupAdoptionDecision::DisableIni(path(PREFS)),
        ],
    );
    assert_adoptions(&original.receipts, std::slice::from_ref(&adopted));
    let dir = profiles.dir(group);
    assert_eq!(read(&dir.join(INI)), b"[adopted]\n");
    assert!(!dir.join(PREFS).exists());

    fs::remove_file(dir.join(INI)).unwrap();
    profiles.write(profiles.b, INI, b"[alternative must not resurrect]\n");
    profiles.write(profiles.a, PREFS, b"[alternative must stay disabled]\n");
    profiles.write(profiles.b, CUSTOM, b"[newly available]\n");
    profiles.fixture.workspace = profiles.fixture.reopen();
    let later = profiles.review(group, GroupSettingsChange::Rebuild { outputs: vec![] });
    let new = adoption(profiles.b, CUSTOM, CUSTOM);
    assert_adoptions(&later.proposed, std::slice::from_ref(&new));
    assert!(
        !dir.join(CUSTOM).exists(),
        "new candidates also require Apply"
    );
    profiles.apply(&later, &[GroupAdoptionDecision::Copy(new.clone())]);

    assert!(!dir.join(INI).exists(), "manual deletion survives rebuild");
    assert!(
        !dir.join(PREFS).exists(),
        "explicit opt-out survives rebuild"
    );
    assert_eq!(read(&dir.join(CUSTOM)), b"[newly available]\n");
    profiles.fixture.workspace = profiles.fixture.reopen();
    assert_adoptions(&profiles.status(group).receipts, &[adopted, new]);
}

#[test]
fn competing_ini_sources_are_copied_not_linked() {
    const OUTPUT: &str = "output/generated.bin";
    const ROOT: &str = "Root_Folder/local.cfg";
    const UNAPPROVED: &str = "output/unapproved.bin";
    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    profiles.write(profiles.a, INI, b"[wrong source]\n");
    profiles.write(profiles.b, INI, b"[selected source]\n");
    profiles.write(profiles.a, OUTPUT, b"overwrite bytes\n");
    profiles.write(profiles.b, ROOT, b"root-folder bytes\n");
    profiles.write(profiles.a, UNAPPROVED, b"not approved\n");
    let a_ini = adoption(profiles.a, INI, INI);
    let chosen = [
        adoption(profiles.b, INI, INI),
        adoption(profiles.a, OUTPUT, OUTPUT),
        adoption(profiles.b, ROOT, ROOT),
    ];
    let a = profiles.dir(profiles.a);
    let b = profiles.dir(profiles.b);
    let before = (files(&a), files(&b));
    let change = GroupSettingsChange::Rebuild {
        outputs: vec![source(profiles.a, OUTPUT), source(profiles.b, ROOT)],
    };
    let review = profiles.review(group, change.clone());
    assert_adoptions(
        &review.proposed,
        &[
            a_ini,
            chosen[0].clone(),
            chosen[1].clone(),
            chosen[2].clone(),
        ],
    );
    let decisions: Vec<_> = chosen
        .iter()
        .cloned()
        .map(GroupAdoptionDecision::Copy)
        .collect();
    let dir = profiles.dir(group);
    let group_before = files(&dir);
    profiles.write(profiles.b, INI, b"[changed after review]\n");
    let refused = profiles
        .fixture
        .workspace
        .group_settings_apply(&review.plan_id, &decisions);
    assert!(
        matches!(refused, Err(ref error) if error.code == Code::StalePlan),
        "{refused:?}"
    );
    assert_eq!(
        files(&dir),
        group_before,
        "a changed source refuses the whole review"
    );

    profiles.write(profiles.b, INI, b"[selected source]\n");
    let review = profiles.review(group, change);
    let publication = profiles.apply(&review, &decisions);

    assert_adoptions(&publication.receipts, &chosen);
    assert_eq!(
        (files(&a), files(&b)),
        before,
        "publication keeps all source files"
    );
    assert!(!dir.join(UNAPPROVED).exists());
    for (source, name, bytes) in [
        (b.as_path(), INI, b"[selected source]\n".as_slice()),
        (a.as_path(), OUTPUT, b"overwrite bytes\n".as_slice()),
        (b.as_path(), ROOT, b"root-folder bytes\n".as_slice()),
    ] {
        let target = dir.join(name);
        assert!(
            fs::symlink_metadata(&target).unwrap().is_file(),
            "{target:?} is not a regular file"
        );
        assert_eq!(read(&target), bytes);
        fs::write(&target, b"group-only edit\n").unwrap();
        assert_eq!(read(&source.join(name)), bytes, "{name} aliases its source");
    }
    assert_eq!(read(&a.join(INI)), b"[wrong source]\n");
    profiles.fixture.workspace = profiles.fixture.reopen();
    assert_adoptions(&profiles.status(group).receipts, &chosen);
}

const EDGE_CUT_APP: &str = "MARDUK_TEST_GROUP_EDGE_CUT_APP";
const EDGE_CUT_GROUP: &str = "MARDUK_TEST_GROUP_EDGE_CUT_GROUP";

fn group_cut_workspace() -> Option<(Workspace, ProfileId)> {
    let app = std::env::var_os(EDGE_CUT_APP)?;
    let group = ProfileId::new(canonical_id(&std::env::var(EDGE_CUT_GROUP).unwrap()));
    Some((Workspace::open(Path::new(&app)).unwrap(), group))
}

fn cut_group_publish(test: &str, app: &Path, group: ProfileId, cut: &str) {
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env(EDGE_CUT_APP, app)
        .env(EDGE_CUT_GROUP, group.get().to_string())
        .env("MARDUK_TEST_FILE_EDIT_CUT_POINT", cut)
        .output()
        .unwrap();
    assert_eq!(
        child.status.code(),
        Some(42),
        "{}\n{}",
        String::from_utf8_lossy(&child.stdout),
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn pending_group_publication_blocks_plugin_edit() {
    if let Some((mut workspace, group)) = group_cut_workspace() {
        let review =
            checked(workspace.group_settings_preview(group, edit(&[("First.esp", false)], &[])));
        let result = workspace.group_settings_apply(&review.plan_id, &[]);
        panic!("Apply returned before the pre-ACK cut: {result:?}");
    }

    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "First", &["First.esp"], true);
    let group = profiles.materialize();
    let directory = profiles.dir(group);
    let before = files(&directory);
    let status = profiles.status(group);
    cut_group_publish(
        "pending_group_publication_blocks_plugin_edit",
        &profiles.fixture.app,
        group,
        "before_ack",
    );

    let pending = files(&directory);
    let loadorder = read(&directory.join(ORDER));
    assert_eq!(loadorder, b"First.esp\n");
    assert!(profiles.status(group).pending);
    let live_plugins = profiles.fixture.temp.path().join("plugins");
    let live_ini = profiles.fixture.temp.path().join("ini");
    fs::create_dir_all(&live_plugins).unwrap();
    fs::create_dir_all(&live_ini).unwrap();
    profiles.fixture.workspace.proof().set_settings_paths(
        canonical_id(&profiles.installation),
        live_plugins,
        live_ini,
    );
    let error = err(
        &mut profiles.fixture.workspace,
        "plugin_edit",
        json!({
            "installationId": profiles.installation,
            "profileId": group.get().to_string(),
            "at": sha256_hex(&loadorder),
            "entries": [{ "name": "First.esp", "enabled": true }],
        }),
    );
    expect_code(&error, Code::StalePlan.as_str());
    assert_eq!(files(&directory), pending);
    assert_eq!(
        checked(profiles.fixture.workspace.group_settings_recover(group)),
        status
    );
    assert_eq!(files(&directory), before);
}

#[test]
fn uncommitted_receipt_is_not_reported_committed() {
    if let Some((mut workspace, group)) = group_cut_workspace() {
        let review = checked(
            workspace
                .group_settings_preview(group, GroupSettingsChange::Rebuild { outputs: vec![] }),
        );
        assert_eq!(review.proposed.len(), 1);
        let copy = GroupAdoptionDecision::Copy(review.proposed[0].clone());
        let result = workspace.group_settings_apply(&review.plan_id, &[copy]);
        panic!("Apply returned before the pre-ACK cut: {result:?}");
    }

    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    profiles.write(profiles.a, INI, b"[original adoption]\n");
    let review = profiles.review(group, GroupSettingsChange::Rebuild { outputs: vec![] });
    let first = adoption(profiles.a, INI, INI);
    let before = profiles.apply(&review, &[GroupAdoptionDecision::Copy(first.clone())]);
    assert_adoptions(&before.receipts, &[first]);
    profiles.write(profiles.b, PREFS, b"[pending adoption]\n");
    let directory = profiles.dir(group);
    let original = files(&directory);
    let receipt = directory.join(".group-adoptions.toml");
    let committed_receipt = read(&receipt);
    cut_group_publish(
        "uncommitted_receipt_is_not_reported_committed",
        &profiles.fixture.app,
        group,
        "before_ack:2",
    );

    assert_eq!(read(&directory.join(PREFS)), b"[pending adoption]\n");
    assert_ne!(
        read(&receipt),
        committed_receipt,
        "cut must occur after the new receipt bytes are visible"
    );
    profiles.fixture.workspace = profiles.fixture.reopen();
    let pending = profiles.status(group);
    assert!(pending.pending);
    assert_ne!(pending.at, before.at);
    assert_eq!(pending.receipts, before.receipts);
    assert_eq!(
        checked(profiles.fixture.workspace.group_settings_recover(group)),
        before
    );
    assert_eq!(files(&directory), original);
}

#[test]
fn copy_target_occupied_after_preview_is_stale() {
    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    profiles.write(profiles.a, INI, b"[candidate]\n");
    let directory = profiles.dir(group);
    let target = directory.join(INI);
    let mut results = Vec::new();
    for decision in [
        GroupAdoptionDecision::Copy(adoption(profiles.a, INI, INI)),
        GroupAdoptionDecision::DisableIni(path(INI)),
    ] {
        let review = profiles.review(group, GroupSettingsChange::Rebuild { outputs: vec![] });
        assert_adoptions(&review.proposed, &[adoption(profiles.a, INI, INI)]);
        let before = files(&directory);
        fs::create_dir(&target).unwrap();
        let result = profiles
            .fixture
            .workspace
            .group_settings_apply(&review.plan_id, &[decision]);
        let unchanged = target.is_dir() && files(&directory) == before;
        results.push((result.map_err(|error| error.code), unchanged));
        fs::remove_dir(&target).unwrap();
    }
    assert_eq!(results, vec![(Err(Code::StalePlan), true); 2]);
}

#[test]
fn output_outside_approved_roots_is_refused() {
    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    for name in ["notes.txt", "OuTPut/new.bin", "root_folder/local.ini"] {
        profiles.write(profiles.a, name, b"member bytes");
    }
    let refused = profiles.fixture.workspace.group_settings_preview(
        group,
        GroupSettingsChange::Rebuild {
            outputs: vec![source(profiles.a, "notes.txt")],
        },
    );
    assert!(matches!(refused, Err(error) if error.code == Code::InvalidRequest));
    let review = profiles.review(
        group,
        GroupSettingsChange::Rebuild {
            outputs: vec![
                source(profiles.a, "OuTPut/new.bin"),
                source(profiles.a, "root_folder/local.ini"),
            ],
        },
    );
    assert_adoptions(
        &review.proposed,
        &[
            adoption(profiles.a, "OuTPut/new.bin", "OuTPut/new.bin"),
            adoption(profiles.a, "root_folder/local.ini", "root_folder/local.ini"),
        ],
    );
}

#[test]
fn group_seed_refuses_name_round_trip_drift() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "Leading space", &[" Light.esp"], true);
    let args = json!({ "installationId": profiles.installation });
    let before = profiles.send("list_profiles", args.clone());
    let preview = profiles.send(
        "group_preview",
        json!({
            "installationId": profiles.installation,
            "change": {
                "kind": "create", "name": "Combined",
                "members": [profiles.a.get().to_string(), profiles.b.get().to_string()],
            }
        }),
    );
    let error = err(
        &mut profiles.fixture.workspace,
        "group_apply",
        json!({ "installationId": profiles.installation, "planId": preview["planId"] }),
    );
    expect_code(&error, Code::InvalidOrder.as_str());
    assert_eq!(profiles.send("list_profiles", args), before);
}

#[test]
fn ini_only_pending_blocks_loadorder_paths() {
    if let Some((mut workspace, group)) = group_cut_workspace() {
        let review = checked(workspace.group_settings_preview(
            group,
            GroupSettingsChange::Edit {
                loadorder: None,
                inis: vec![GroupIniEdit {
                    name: path(INI),
                    bytes: b"[pending]\n".to_vec(),
                }],
            },
        ));
        let result = workspace.group_settings_apply(&review.plan_id, &[]);
        panic!("Apply returned before the pre-ACK cut: {result:?}");
    }

    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "First", &["First.esp"], true);
    let group = profiles.materialize();
    profiles.write(group, INI, b"[original]\n");
    let directory = profiles.dir(group);
    let live_plugins = profiles.fixture.temp.path().join("plugins");
    let live_ini = profiles.fixture.temp.path().join("ini");
    fs::create_dir_all(&live_plugins).unwrap();
    fs::create_dir_all(&live_ini).unwrap();
    let installation = canonical_id(&profiles.installation);
    profiles
        .fixture
        .workspace
        .proof()
        .set_settings_paths(installation, live_plugins, live_ini);
    let scope = json!({
        "installationId": profiles.installation,
        "profileId": group.get().to_string(),
    });
    let view = profiles.send("plugin_view", scope.clone());
    let entries: Vec<_> = view["profile"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["implicit"] == false)
        .map(|row| json!({ "name": row["name"], "enabled": false }))
        .collect();
    assert_eq!(entries, [json!({ "name": "First.esp", "enabled": false })]);
    let edit = json!({
        "installationId": profiles.installation,
        "profileId": group.get().to_string(),
        "at": view["at"],
        "entries": entries,
    });
    let copy = json!({ "profileId": group.get().to_string(), "name": "Copied group" });
    let proposal = checked(profiles.fixture.workspace.plugin_sort_proposal(
        installation,
        group.get(),
        &[],
    ));
    let status = profiles.status(group);
    let profiles_root = profiles.fixture.app.join("profiles");
    let original = files(&profiles_root);
    cut_group_publish(
        "ini_only_pending_blocks_loadorder_paths",
        &profiles.fixture.app,
        group,
        "before_ack",
    );
    assert_eq!(read(&directory.join(INI)), b"[pending]\n");
    assert_eq!(read(&directory.join(ORDER)), b"*First.esp\n");
    assert!(profiles.status(group).pending);
    let pending = files(&profiles_root);

    let sort =
        profiles
            .fixture
            .workspace
            .plugin_sort_apply(installation, group.get(), &[], &proposal);
    let edited = profiles.fixture.send("plugin_edit", edit.clone());
    let copied = profiles.fixture.send("copy_profile", copy.clone());
    assert!(
        matches!(sort, Err(ref error) if error.code == Code::StalePlan)
            && matches!(edited, Envelope::Error { ref error } if error.code == Code::StalePlan)
            && matches!(copied, Envelope::Error { ref error } if error.code == Code::StalePlan),
        "sort={sort:?}, edit={edited:?}, copy={copied:?}"
    );
    assert_eq!(files(&profiles_root), pending);
    assert_eq!(
        checked(profiles.fixture.workspace.group_settings_recover(group)),
        status
    );
    assert_eq!(files(&profiles_root), original);

    checked(profiles.fixture.workspace.plugin_sort_apply(
        installation,
        group.get(),
        &[],
        &proposal,
    ));
    profiles.send("plugin_edit", edit);
    let clone = id(&profiles.send("copy_profile", copy)["profile"]);
    assert_eq!(read(&directory.join(ORDER)), b"First.esp\n");
    assert_eq!(read(&profiles.dir(clone).join(INI)), b"[original]\n");
}

#[test]
fn seed_preserves_authored_order_across_groups() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "Plugins", &["Plain.esp", "Base.esm"], true);
    let authored = b"Plain.esp\n*Base.esm\n";
    profiles.write(profiles.a, ORDER, authored);
    let group = profiles.materialize();
    assert_eq!(read(&profiles.dir(group).join(ORDER)), authored);
}

#[test]
fn nested_output_with_file_parent_is_not_proposed() {
    let mut profiles = Profiles::new();
    let group = profiles.materialize();
    profiles.write(group, "output", b"existing group file");
    profiles.write(profiles.a, "output/nested.bin", b"member output");
    profiles.write(profiles.a, INI, b"[candidate]\n");
    let review = profiles.review(
        group,
        GroupSettingsChange::Rebuild {
            outputs: vec![source(profiles.a, "output/nested.bin")],
        },
    );
    let chosen = adoption(profiles.a, INI, INI);
    assert_adoptions(&review.proposed, std::slice::from_ref(&chosen));
    let result = profiles.apply(&review, &[GroupAdoptionDecision::Copy(chosen.clone())]);
    assert_adoptions(&result.receipts, &[chosen]);
    assert_eq!(
        read(&profiles.dir(group).join("output")),
        b"existing group file"
    );
}

#[test]
fn after_commit_pending_blocks_profile_copy() {
    if let Some((mut workspace, group)) = group_cut_workspace() {
        let review = checked(workspace.group_settings_preview(
            group,
            edit(&[("First.esp", false)], &[(INI, b"[committed]\n")]),
        ));
        let result = workspace.group_settings_apply(&review.plan_id, &[]);
        panic!("Apply returned before the post-commit cut: {result:?}");
    }

    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "First", &["First.esp"], true);
    let group = profiles.materialize();
    profiles.write(group, INI, b"[original]\n");
    let list = json!({ "installationId": profiles.installation });
    let original = profiles.send("list_profiles", list.clone());
    cut_group_publish(
        "after_commit_pending_blocks_profile_copy",
        &profiles.fixture.app,
        group,
        "after_commit",
    );

    let ini = profiles.dir(group).join(INI);
    assert_eq!(read(&ini), b"[committed]\n");
    assert!(profiles.status(group).pending);
    let order = profiles.dir(group).join(ORDER);
    assert_eq!(read(&order), b"First.esp\n");
    let live_plugins = profiles.fixture.temp.path().join("plugins");
    let live_ini = profiles.fixture.temp.path().join("ini");
    fs::create_dir_all(&live_plugins).unwrap();
    fs::create_dir_all(&live_ini).unwrap();
    profiles.fixture.workspace.proof().set_settings_paths(
        canonical_id(&profiles.installation),
        live_plugins,
        live_ini,
    );
    profiles.send(
        "plugin_edit",
        json!({
            "installationId": profiles.installation,
            "profileId": group.get().to_string(),
            "at": sha256_hex(b"First.esp\n"),
            "entries": [{ "name": "First.esp", "enabled": true }],
        }),
    );
    assert_eq!(read(&order), b"*First.esp\n");
    let pending = profiles.status(group);
    assert!(pending.pending);
    let profiles_root = profiles.fixture.app.join("profiles");
    let pending_files = files(&profiles_root);
    let copy = json!({ "profileId": group.get().to_string(), "name": "Copied group" });
    let error = err(
        &mut profiles.fixture.workspace,
        "copy_profile",
        copy.clone(),
    );
    expect_code(&error, Code::StalePlan.as_str());
    assert_eq!(profiles.send("list_profiles", list), original);
    assert_eq!(files(&profiles_root), pending_files);

    let recovered = checked(profiles.fixture.workspace.group_settings_recover(group));
    assert!(!recovered.pending);
    assert_eq!(recovered.at, pending.at);
    let clone = id(&profiles.send("copy_profile", copy)["profile"]);
    assert_eq!(read(&ini), b"[committed]\n");
    assert_eq!(read(&profiles.dir(clone).join(INI)), b"[committed]\n");
    assert_eq!(read(&profiles.dir(clone).join(ORDER)), b"*First.esp\n");
}

fn plugin_requiring_z_base() -> Vec<u8> {
    let masters = b"MAST\x0b\x00Z-Base.esp\0";
    let mut patch = vec![0; 24];
    patch[..4].copy_from_slice(b"TES4");
    patch[4..8].copy_from_slice(&(masters.len() as u32).to_le_bytes());
    patch.extend_from_slice(masters);
    patch
}

#[test]
fn seed_orders_unlisted_plugins_by_dependency() {
    let mut profiles = Profiles::new();
    let (payload, _, _) = profiles.add_plugins(
        profiles.a,
        "Dependent plugins",
        &["A-Patch.esp", "Z-Base.esp"],
        true,
    );
    fs::write(payload.join("A-Patch.esp"), plugin_requiring_z_base()).unwrap();
    assert_eq!(read(&profiles.dir(profiles.a).join(ORDER)), b"");

    let group = profiles.materialize();
    assert_eq!(
        read(&profiles.dir(group).join(ORDER)),
        b"*Z-Base.esp\n*A-Patch.esp\n"
    );
}

#[test]
fn seed_uses_group_winner_header_for_unlisted_dependency() {
    let mut profiles = Profiles::new();
    profiles.add_plugins(profiles.a, "First patch", &["A-Patch.esp"], true);
    let (winner, _, _) = profiles.add_plugins(
        profiles.b,
        "Winning patch",
        &["a-patch.ESP", "Z-Base.esp"],
        true,
    );
    fs::write(winner.join("a-patch.ESP"), plugin_requiring_z_base()).unwrap();

    let group = profiles.materialize();
    assert_eq!(
        read(&profiles.dir(group).join(ORDER)),
        b"*Z-Base.esp\n*A-Patch.esp\n"
    );
}

#[test]
fn seed_uses_composed_group_winner_header() {
    let mut profiles = Profiles::new();
    let (_, shared_member, shared_mod) =
        profiles.add_plugins(profiles.a, "Shared", &["A-Patch.esp"], true);
    let (override_payload, override_member, _) =
        profiles.add_plugins(profiles.a, "Override", &["A-Patch.esp", "Z-Base.esp"], true);
    fs::write(
        override_payload.join("A-Patch.esp"),
        plugin_requiring_z_base(),
    )
    .unwrap();
    let a = profiles.a.get().to_string();
    let b = profiles.b.get().to_string();
    let transfer = json!({
        "sourceProfileId": a, "sourceMemberId": shared_member, "targetProfileId": b,
        "action": { "kind": "link" },
    });
    let review = profiles.send(
        "profile_transfer_preview",
        json!({ "installationId": profiles.installation, "transfer": transfer }),
    );
    let linked = profiles.send(
        "profile_transfer_apply",
        json!({
            "installationId": profiles.installation,
            "action": { "kind": "apply", "planId": review["planId"], "transfer": transfer },
        }),
    );
    assert_eq!(linked["outcome"], "complete");
    let rows = linked["target"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["modId"], shared_mod);
    assert_eq!(rows[0]["enabled"], true);
    let review = profiles.send(
        "group_preview",
        json!({
            "installationId": profiles.installation,
            "change": { "kind": "create", "name": "Combined", "members": [a, b] },
        }),
    );
    let winners = review["winners"].as_array().unwrap();
    assert!(winners.iter().any(|winner| {
        winner["path"] == "A-Patch.esp"
            && winner["owner"] == json!({ "profileId": a, "memberId": override_member })
    }));
    let group = id(&profiles.send(
        "group_apply",
        json!({ "installationId": profiles.installation, "planId": review["planId"] }),
    )["profile"]);
    assert_eq!(
        read(&profiles.dir(group).join(ORDER)),
        b"*Z-Base.esp\n*A-Patch.esp\n"
    );
}

#[test]
fn ccc_implicit_plugin_is_not_seeded() {
    let mut profiles = Profiles::new();
    fs::write(profiles.fixture.game.join("Skyrim.ccc"), b"Extra.esp\n").unwrap();
    profiles.add_plugins(
        profiles.a,
        "Plugins",
        &["Extra.esp", "First.esp", "Second.esp"],
        true,
    );
    profiles.write(profiles.a, ORDER, b"Second.esp\n*Extra.esp\n*First.esp\n");

    let group = profiles.materialize();
    assert_eq!(
        read(&profiles.dir(group).join(ORDER)),
        b"Second.esp\n*First.esp\n"
    );
}
