//! The request envelope's two declaration-level properties: `args` may be
//! omitted, and a third top-level key is refused before any handler runs.

use marduk_workspace::Request;
use serde_json::json;

#[test]
fn request_decodes_without_args() {
    let request: Request = serde_json::from_value(json!({ "op": "status" }))
        .expect("a request without args must decode");
    assert_eq!(
        serde_json::to_value(&request).unwrap()["args"],
        json!({}),
        "an omitted args value defaults to an empty object"
    );
}

#[test]
fn request_refuses_an_unknown_top_level_key() {
    let decoded = serde_json::from_value::<Request>(json!({
        "op": "status",
        "args": {},
        "extra": 1,
    }));
    assert!(
        decoded.is_err(),
        "a third top-level key must be refused, not ignored"
    );
}
