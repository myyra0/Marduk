//! Keeps the one wire enum array the schema cannot express in lockstep.
//!
//! `QuarantineReason` lives in the storage crate and is carried as a plain
//! `String` on `QuarantinedLeftover`, so it has no schema definition. The
//! array in `app/src/transport/wire.ts` mirrors it by hand; this test and
//! `app/src/transport/fixtures/wire-enums.json` are its Rust witness.
//! `UPDATE_WIRE_ENUMS=1` rewrites the fixture.

use std::fs;
use std::path::PathBuf;

use marduk_storage::library::QuarantineReason;
use serde_json::Value;

const QUARANTINE_REASONS: [QuarantineReason; 4] = [
    QuarantineReason::OwnershipMissing,
    QuarantineReason::StageChanged,
    QuarantineReason::StageUnavailable,
    QuarantineReason::Published,
];

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/transport/fixtures/wire-enums.json")
}

fn expected() -> Value {
    serde_json::json!({
        "quarantineReasons": QUARANTINE_REASONS
            .into_iter()
            .map(|reason| reason.as_str())
            .collect::<Vec<_>>(),
    })
}

#[test]
fn quarantine_reasons_match_fixture() {
    let path = fixture_path();
    let expected = expected();

    if std::env::var("UPDATE_WIRE_ENUMS").as_deref() == Ok("1") {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture directory");
        }
        let mut text = serde_json::to_string_pretty(&expected).expect("serialize fixture");
        text.push('\n');
        fs::write(&path, text).expect("write fixture");
        return;
    }

    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let actual: Value = serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("parse {}: {error}", path.display()));
    assert_eq!(
        actual, expected,
        "wire enum fixture drifted; rerun with UPDATE_WIRE_ENUMS=1"
    );
}
