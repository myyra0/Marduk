//! The catalogue wire fixture is generated from the same Rust value the
//! `games` command returns. The module-level fixture writer covers every
//! checked-in DTO; this target keeps the catalogue visible on its own because
//! clients read it before any workspace exists.

use std::fs;
use std::path::PathBuf;

use marduk_workspace::{Envelope, game_catalog};
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/transport/fixtures")
        .join(name);
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

#[test]
fn games_fixture_is_the_rust_catalogue() {
    let expected = serde_json::to_value(Envelope::ok(game_catalog())).unwrap();
    assert_eq!(
        fixture("games.json"),
        expected,
        "games.json drifted; run MDUK_WRITE_WIRE_FIXTURES=1 \
         cargo test -p marduk-workspace committed_wire_fixtures_are_rust_serialized"
    );
}
