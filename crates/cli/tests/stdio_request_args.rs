//! Frozen end-to-end oracle: `marduk headless` refuses a non-object `args`
//! without losing the correlation id or the stream alignment.
//!
//! One child process serves every case. All five frames are sent before any
//! reply is read, so EOF turns a missing reply into a read failure instead of a
//! timeout. Each case is one valid v1 frame, so a null id would mean the
//! envelope or the framing dropped the request rather than the workspace
//! refusing its arguments.

#![cfg(unix)]

mod support;

use serde_json::{Value, json};
use support::Fixture;

fn frame(id: &str, request: &Value) -> Value {
    json!({ "v": 1, "id": id, "request": request })
}

#[test]
fn stdio_request_shape_preserves_correlation_and_stream_alignment() {
    let fixture = Fixture::new();
    let mut stdio = fixture.stdio();

    // (id, request, accepted). The first three are refused as `InvalidRequest`;
    // omitted and empty args both default to `{}` and dispatch.
    let cases = [
        ("array", json!({ "op": "status", "args": [] }), false),
        (
            "unknown-key",
            json!({ "op": "status", "args": {}, "extra": 1 }),
            false,
        ),
        (
            "unknown-op",
            json!({ "op": "not_an_operation", "args": {} }),
            false,
        ),
        ("omitted", json!({ "op": "status" }), true),
        ("empty", json!({ "op": "status", "args": {} }), true),
    ];
    let mut ids = cases.iter().map(|(id, ..)| *id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(
        ids.len(),
        cases.len(),
        "case ids must be unique so a reply from another case cannot satisfy the check"
    );

    for (id, request, _) in &cases {
        stdio.send_frame(&frame(id, request));
    }
    stdio.close_stdin();

    for (id, _, accepted) in &cases {
        let reply = stdio.frame();

        assert_eq!(reply["v"], 1, "{reply}");
        assert!(
            !reply["id"].is_null(),
            "a parsed frame keeps its correlation id: {reply}"
        );
        assert_eq!(reply["id"], *id, "{reply}");

        if *accepted {
            assert_eq!(reply["response"]["ok"], true, "{reply}");
        } else {
            assert_eq!(reply["response"]["ok"], false, "{reply}");
            assert_eq!(
                reply["response"]["error"]["code"], "InvalidRequest",
                "{reply}"
            );
        }
    }

    // Exactly one reply per input: `frame()` read each one, and nothing is left
    // on stdout at EOF.
    stdio.finish().assert_clean();
}
