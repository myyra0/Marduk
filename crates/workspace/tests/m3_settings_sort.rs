//! B01.3 checked local plugin-sort oracle.
//!
//! A proposal is read-only and consumes explicit local unconditional pairs.
//! Apply rechecks the profile token, loose inventory and rule digest, then
//! publishes through the reviewed profile settings path only.

#![cfg(target_os = "linux")]

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::fs;
use std::path::PathBuf;

use marduk_workspace::{Code, Envelope, SortProposal, SortRow, SortRule, Workspace};
use serde_json::{Value, json};
use tempfile::TempDir;
use zip_fixture::{ClassicZip, Record};

mod support;
use support::expect_ok;

/// One TES4 header with the reviewed flags and `MAST` subrecords.
fn plugin(flags: u32, masters: &[&str]) -> Vec<u8> {
    let mut data = Vec::new();
    for master in masters {
        data.extend_from_slice(b"MAST");
        data.extend_from_slice(&((master.len() + 1) as u16).to_le_bytes());
        data.extend_from_slice(master.as_bytes());
        data.push(0);
    }
    let mut out = b"TES4".to_vec();
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 8]);
    out.extend_from_slice(&data);
    out
}

fn row(name: &str, enabled: bool) -> SortRow {
    SortRow {
        name: name.to_owned(),
        enabled,
    }
}

fn rule(before: &str, after: &str) -> SortRule {
    SortRule {
        before: before.to_owned(),
        after: after.to_owned(),
    }
}

struct Fixture {
    _temp: TempDir,
    app: PathBuf,
    game: PathBuf,
    settings: PathBuf,
    workspace: Workspace,
    installation_id: u64,
    profile_id: u64,
}

impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        let game = temp.path().join("Skyrim Special Edition");
        let settings = temp.path().join("settings");
        fs::create_dir_all(game.join("Data")).unwrap();
        fs::write(game.join("SkyrimSE.exe"), b"").unwrap();
        fs::create_dir_all(settings.join("PluginSettings")).unwrap();
        fs::create_dir_all(settings.join("GameIni")).unwrap();
        fs::write(settings.join("PluginSettings/plugins.txt"), b"").unwrap();
        let workspace = Workspace::open(&app).unwrap();
        let mut fixture = Self {
            _temp: temp,
            app,
            game,
            settings,
            workspace,
            installation_id: 0,
            profile_id: 0,
        };
        fixture.setup();
        fixture
    }

    fn send(&mut self, op: &str, args: Value) -> Envelope<Value> {
        self.workspace
            .dispatch(serde_json::from_value(json!({ "op": op, "args": args })).unwrap())
    }

    fn setup(&mut self) {
        let status =
            expect_ok(self.send("setup", json!({ "gameDir": self.game.to_str().unwrap() })));
        self.installation_id = status["installation"]["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        self.profile_id = status["profile"]["id"].as_str().unwrap().parse().unwrap();
        self.workspace.proof().set_settings_paths(
            self.installation_id,
            self.settings.join("PluginSettings"),
            self.settings.join("GameIni"),
        );
    }

    fn token(&mut self) -> String {
        expect_ok(self.send("status", json!({})))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn import_plugins(&mut self, records: &[(&str, Vec<u8>)]) {
        let zip = self._temp.path().join("plugins.zip");
        let built: Vec<Record> = records
            .iter()
            .map(|(name, bytes)| Record::file(name.as_bytes(), bytes))
            .collect();
        fs::write(&zip, ClassicZip::new(&built).bytes).unwrap();
        let token = self.token();
        let prepared = expect_ok(self.send(
            "import_preview",
            json!({
                "archive": zip.to_str().unwrap(),
                "profileId": self.profile_id.to_string(),
                "at": token,
                "target": { "kind": "append", "name": "Plugins" },
            }),
        ));
        expect_ok(self.send("import_apply", json!({ "importId": prepared["id"] })));
    }

    fn loadorder_path(&self) -> PathBuf {
        self.app
            .join("profiles")
            .join(self.profile_id.to_string())
            .join("loadorder.txt")
    }

    fn write_loadorder(&self, body: &str) {
        fs::write(self.loadorder_path(), body.as_bytes()).unwrap();
    }

    fn loadorder(&self) -> Vec<u8> {
        fs::read(self.loadorder_path()).unwrap()
    }

    fn live_plugins(&self) -> PathBuf {
        self.settings.join("PluginSettings/plugins.txt")
    }

    fn ccc(&self, body: &str) {
        fs::write(self.game.join("Skyrim.ccc"), body.as_bytes()).unwrap();
    }

    fn proposal(&mut self, rules: &[SortRule]) -> SortProposal {
        let result =
            self.workspace
                .plugin_sort_proposal(self.installation_id, self.profile_id, rules);
        assert!(result.is_ok(), "proposal refused: {result:?}");
        result.unwrap()
    }

    fn apply(
        &mut self,
        rules: &[SortRule],
        proposal: &SortProposal,
    ) -> Result<marduk_workspace::PluginView, marduk_workspace::WireError> {
        self.workspace
            .plugin_sort_apply(self.installation_id, self.profile_id, rules, proposal)
    }

    fn plugin_view(&mut self) -> Value {
        expect_ok(self.send(
            "plugin_view",
            json!({
                "installationId": self.installation_id.to_string(),
                "profileId": self.profile_id.to_string(),
            }),
        ))
    }
}

#[test]
fn proposal_reports_a_sequence_and_writes_nothing() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let loadorder_before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();

    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);

    assert_eq!(proposal.entries, [row("A.esp", true), row("Z.esp", true)]);
    assert!(proposal.diagnostics.is_empty());
    assert!(!proposal.profile_token.is_empty());
    assert!(!proposal.inventory.is_empty());
    assert!(!proposal.rules.is_empty());
    assert_eq!(
        fixture.loadorder(),
        loadorder_before,
        "a proposal never rewrites loadorder.txt"
    );
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        live_before,
        "a proposal never publishes the live settings file"
    );
}

#[test]
fn apply_refuses_a_changed_profile_token() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);

    fixture.write_loadorder("*A.esp\n*Z.esp\n");
    let after_edit = fixture.loadorder();
    let result = fixture.apply(&[rule("A.esp", "Z.esp")], &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), after_edit, "refusal wrote nothing");
}

#[test]
fn apply_refuses_a_changed_inventory() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);

    fixture.import_plugins(&[("New.esp", plugin(0, &[]))]);
    let after_import = fixture.loadorder();
    let result = fixture.apply(&[rule("A.esp", "Z.esp")], &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), after_import, "refusal wrote nothing");
}

#[test]
fn apply_refuses_changed_rule_input() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);
    let before = fixture.loadorder();

    let result = fixture.apply(&[], &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "refusal wrote nothing");
}

#[test]
fn missing_master_diagnostic_blocks_apply() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("NeedsAbsent.esp", plugin(0, &["Absent.esm"]))]);
    fixture.write_loadorder("*NeedsAbsent.esp\n");
    let before = fixture.loadorder();

    let proposal = fixture.proposal(&[]);
    assert_eq!(
        proposal.diagnostics,
        [marduk_workspace::SortDiagnostic::MissingMaster {
            plugin: "NeedsAbsent.esp".to_owned(),
            master: "Absent.esm".to_owned(),
        }]
    );

    let result = fixture.apply(&[], &proposal);
    assert!(
        matches!(&result, Err(error) if error.code == Code::MissingPrerequisite),
        "expected MissingPrerequisite, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "blocked apply wrote nothing");
}

#[test]
fn apply_never_enables_a_disabled_master() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Master.esm", plugin(0x1, &[])),
        ("Dep.esp", plugin(0, &["Master.esm"])),
    ]);
    fixture.write_loadorder("Master.esm\n*Dep.esp\n");
    let before = fixture.loadorder();

    let proposal = fixture.proposal(&[]);
    assert_eq!(
        proposal.diagnostics,
        [marduk_workspace::SortDiagnostic::MissingMaster {
            plugin: "Dep.esp".to_owned(),
            master: "Master.esm".to_owned(),
        }]
    );

    let result = fixture.apply(&[], &proposal);
    assert!(
        matches!(&result, Err(error) if error.code == Code::MissingPrerequisite),
        "expected MissingPrerequisite, got {result:?}"
    );
    assert_eq!(
        fixture.loadorder(),
        before,
        "the disabled master stays disabled"
    );
}

#[test]
fn cycle_diagnostic_blocks_apply() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("A.esp", plugin(0, &["B.esp"])),
        ("B.esp", plugin(0, &["A.esp"])),
    ]);
    fixture.write_loadorder("*A.esp\n*B.esp\n");
    let before = fixture.loadorder();

    let proposal = fixture.proposal(&[]);
    let cycles: Vec<&Vec<String>> = proposal
        .diagnostics
        .iter()
        .filter_map(|diagnostic| match diagnostic {
            marduk_workspace::SortDiagnostic::Cycle { plugins } => Some(plugins),
            marduk_workspace::SortDiagnostic::MissingMaster { .. } => None,
        })
        .collect();
    assert_eq!(
        cycles.len(),
        1,
        "expected one cycle diagnostic, got {:?}",
        proposal.diagnostics
    );
    let mut names = cycles[0].clone();
    names.sort();
    assert_eq!(names, ["A.esp", "B.esp"]);

    let result = fixture.apply(&[], &proposal);
    assert!(
        matches!(&result, Err(error) if error.code == Code::InvalidOrder),
        "expected InvalidOrder, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "blocked apply wrote nothing");
}

#[test]
fn sorted_output_keeps_explicit_off_and_implicit_rows() {
    let mut fixture = Fixture::new();
    fixture.ccc("Skyrim.esm\n");
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\nOff.esp\n*A.esp\n");
    let live_before = fs::read(fixture.live_plugins()).unwrap();

    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);
    assert_eq!(
        proposal.entries,
        [
            row("A.esp", true),
            row("Off.esp", false),
            row("Z.esp", true)
        ],
        "the pinned row stays off and implicit rows never join the proposal"
    );
    assert!(
        proposal.entries.iter().all(|row| row.name != "Skyrim.esm"),
        "an implicit CCC row never becomes an editable proposal row"
    );

    let applied = fixture.apply(&[rule("A.esp", "Z.esp")], &proposal);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    let applied = applied.unwrap();
    let fresh = fixture.plugin_view();
    assert_eq!(applied.at, fresh["at"]);
    assert_eq!(
        serde_json::to_value(&applied.profile).unwrap(),
        fresh["profile"]
    );
    assert_eq!(
        fixture.loadorder(),
        b"*A.esp\nOff.esp\n*Z.esp\n".to_vec(),
        "sorted publication keeps the explicit Off row in place"
    );
    assert_eq!(
        fs::read(fixture.live_plugins()).unwrap(),
        live_before,
        "sorting publishes the profile, never the live game file"
    );
}

#[test]
fn skyrim_se_sort_ignores_test_file_ini_and_preserves_the_live_list() {
    let mut fixture = Fixture::new();
    let ini = fixture.settings.join("GameIni/Skyrim.ini");
    let ini_bytes = b"[General]\r\nsTestFile1=Off.esp\r\n";
    let live_bytes = b"Off.esp\n*On.esp\n";
    fs::write(&ini, ini_bytes).unwrap();
    fs::write(fixture.live_plugins(), live_bytes).unwrap();
    fixture.import_plugins(&[("On.esp", plugin(0, &[])), ("Off.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*On.esp\nOff.esp\n");

    let rules = [rule("Off.esp", "On.esp")];
    let proposal = fixture.proposal(&rules);
    assert_eq!(
        proposal.entries,
        [row("Off.esp", false), row("On.esp", true)]
    );
    assert!(fixture.apply(&rules, &proposal).is_ok());
    assert_eq!(fixture.loadorder(), b"Off.esp\n*On.esp\n");
    assert_eq!(fs::read(ini).unwrap(), ini_bytes);
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_bytes);
}

#[test]
fn rule_cannot_move_a_regular_plugin_above_a_master() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Master.esm", plugin(0x1, &[])),
        ("Regular.esp", plugin(0, &[])),
    ]);
    fixture.write_loadorder("*Regular.esp\n*Master.esm\n");
    let before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();
    let rules = [rule("Regular.esp", "Master.esm")];

    let proposal = fixture.proposal(&rules);
    assert!(proposal.diagnostics.is_empty());
    assert_eq!(
        proposal.entries,
        [row("Master.esm", true), row("Regular.esp", true)]
    );
    assert_eq!(
        fixture.loadorder(),
        before,
        "proposal rewrote loadorder.txt"
    );

    let applied = fixture.apply(&rules, &proposal);
    assert!(applied.is_ok(), "apply refused: {applied:?}");
    assert_eq!(fixture.loadorder(), b"*Master.esm\n*Regular.esp\n");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
}

#[test]
fn esl_before_esm_rule_publishes_exactly() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Light.esl", plugin(0, &[])), ("Base.esm", plugin(0, &[]))]);
    fixture.write_loadorder("*Base.esm\n*Light.esl\n");
    let rules = [rule("Light.esl", "Base.esm")];

    let proposal = fixture.proposal(&rules);
    assert!(proposal.diagnostics.is_empty());
    assert_eq!(
        proposal.entries,
        [row("Light.esl", true), row("Base.esm", true)]
    );

    let applied = fixture.apply(&rules, &proposal).unwrap();
    assert_eq!(fixture.loadorder(), b"*Light.esl\n*Base.esm\n");
    assert_eq!(
        serde_json::to_value(applied).unwrap(),
        fixture.plugin_view()
    );
}

#[test]
fn esl_flagged_esp_matches_writer_grouping() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("FlaggedLight.esp", plugin(0x200, &[])),
        ("Native.esl", plugin(0, &[])),
        ("Regular.esp", plugin(0, &[])),
    ]);
    fixture.write_loadorder("*Regular.esp\n*FlaggedLight.esp\n*Native.esl\n");
    fs::write(fixture.live_plugins(), b"*Live.esp\n").unwrap();

    let proposal = fixture.proposal(&[]);
    assert!(proposal.diagnostics.is_empty());
    assert_eq!(
        proposal.entries,
        [
            row("Native.esl", true),
            row("Regular.esp", true),
            row("FlaggedLight.esp", true)
        ]
    );

    let applied = fixture.apply(&[], &proposal).unwrap();
    assert_eq!(
        fixture.loadorder(),
        b"*Native.esl\n*Regular.esp\n*FlaggedLight.esp\n"
    );
    assert_eq!(
        applied
            .profile
            .iter()
            .filter(|entry| !entry.implicit)
            .map(|entry| row(&entry.name, entry.enabled))
            .collect::<Vec<_>>(),
        proposal.entries
    );
    assert_eq!(applied.profile[0].name, "Skyrim.esm");
    assert!(applied.profile[0].implicit);
    assert!(!applied.live.absent);
    assert_eq!(applied.live.entries.len(), 1);
    assert_eq!(applied.live.entries[0].name, "Live.esp");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), b"*Live.esp\n");
}

#[test]
fn serialized_name_drift_is_refused() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[(" Light.esp", plugin(0, &[]))]);
    fixture.write_loadorder("");
    let before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();

    let result =
        fixture
            .workspace
            .plugin_sort_proposal(fixture.installation_id, fixture.profile_id, &[]);

    assert!(
        matches!(&result, Err(error) if error.code == Code::InvalidOrder),
        "expected proposal InvalidOrder, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before);
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
}

#[test]
fn apply_fails_before_writing_when_live_list_is_malformed() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let before = fixture.loadorder();
    let rules = [rule("A.esp", "Z.esp")];
    let proposal = fixture.proposal(&rules);
    fs::write(fixture.live_plugins(), b"*A.esp\n*A.esp\n").unwrap();

    let result = fixture.apply(&rules, &proposal);

    assert_eq!(fixture.loadorder(), before, "refusal wrote loadorder.txt");
    assert!(result.is_err(), "malformed live list accepted: {result:?}");
}

#[test]
fn master_with_a_non_master_mast_is_refused() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Regular.esp", plugin(0, &[])),
        ("Flagged.esp", plugin(0x1, &["Regular.esp"])),
    ]);
    fixture.write_loadorder("*Regular.esp\n*Flagged.esp\n");
    let before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();

    let result =
        fixture
            .workspace
            .plugin_sort_proposal(fixture.installation_id, fixture.profile_id, &[]);

    assert_eq!(
        fixture.loadorder(),
        before,
        "proposal rewrote loadorder.txt"
    );
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
    assert!(
        matches!(&result, Err(error) if error.code == Code::InvalidOrder),
        "expected proposal InvalidOrder, got {result:?}"
    );
}

#[test]
fn apply_refuses_tampered_reviewed_entries() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let before = fixture.loadorder();
    let rules = [rule("A.esp", "Z.esp")];
    let mut proposal = fixture.proposal(&rules);
    assert_eq!(proposal.entries, [row("A.esp", true), row("Z.esp", true)]);
    proposal.entries[0].enabled = false;

    let result = fixture.apply(&rules, &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "refusal wrote nothing");
}

#[test]
fn inventory_change_without_plugin_rows_is_stale() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\n*A.esp\n");
    let before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();
    let rules = [rule("A.esp", "Z.esp")];
    let proposal = fixture.proposal(&rules);
    let view = expect_ok(fixture.send(
        "profile_view",
        json!({ "profileId": fixture.profile_id.to_string() }),
    ));
    let member = &view["rows"][0];
    assert_eq!(member["enabled"], true);
    let payload = fixture
        .app
        .join("mods")
        .join(member["modId"].as_str().unwrap());
    fs::write(payload.join("Readme.txt"), b"loose file").unwrap();
    let refreshed = fixture.proposal(&rules);
    assert_eq!(refreshed.entries, proposal.entries);
    assert_eq!(refreshed.profile_token, proposal.profile_token);
    assert_eq!(refreshed.rules, proposal.rules);

    let result = fixture.apply(&rules, &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "refusal wrote nothing");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
}

#[test]
fn rule_digest_change_without_reorder_is_stale() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[("Z.esp", plugin(0, &[])), ("A.esp", plugin(0, &[]))]);
    fixture.write_loadorder("*Z.esp\nFixed1.esp\nFixed2.esp\n*A.esp\n");
    let before = fixture.loadorder();
    let live_before = fs::read(fixture.live_plugins()).unwrap();
    let proposal = fixture.proposal(&[rule("A.esp", "Z.esp")]);
    let rules = [rule("A.esp", "Z.esp"), rule("Fixed2.esp", "Fixed1.esp")];
    let refreshed = fixture.proposal(&rules);
    assert_eq!(refreshed.entries, proposal.entries);
    assert_eq!(refreshed.profile_token, proposal.profile_token);
    assert_eq!(refreshed.inventory, proposal.inventory);

    let result = fixture.apply(&rules, &proposal);

    assert!(
        matches!(&result, Err(error) if error.code == Code::StalePlan),
        "expected StalePlan, got {result:?}"
    );
    assert_eq!(fixture.loadorder(), before, "refusal wrote nothing");
    assert_eq!(fs::read(fixture.live_plugins()).unwrap(), live_before);
}

#[test]
fn disabled_eligible_plugin_stays_off_after_sort() {
    let mut fixture = Fixture::new();
    fixture.import_plugins(&[
        ("Off.esp", plugin(0, &[])),
        ("Z.esp", plugin(0, &[])),
        ("A.esp", plugin(0, &[])),
    ]);
    fixture.write_loadorder("Off.esp\n*Z.esp\n*A.esp\n");
    let rules = [rule("Z.esp", "Off.esp")];

    let proposal = fixture.proposal(&rules);
    assert_eq!(
        proposal.entries,
        [
            row("Z.esp", true),
            row("Off.esp", false),
            row("A.esp", true)
        ]
    );
    let applied = fixture.apply(&rules, &proposal).unwrap();

    assert_eq!(fixture.loadorder(), b"*Z.esp\nOff.esp\n*A.esp\n");
    let off = applied
        .profile
        .iter()
        .find(|entry| entry.name == "Off.esp")
        .expect("the sorted profile retains the disabled plugin");
    assert!(!off.enabled);
}
