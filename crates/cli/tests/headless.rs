//! Frozen framing oracle for `marduk headless`.
//!
//! These witnesses drive the framing module over in-memory streams, so they
//! observe dispatch counts and exact response lines without a workspace or a
//! subprocess. End-to-end process cases belong to A02.2.

#[path = "../src/headless.rs"]
pub mod headless;

use std::io::{BufReader, Cursor, Read, Write};

use marduk_workspace::{Code, Envelope, Op, Request};
use serde_json::{Value, json};

/// Run the framing loop and collect one JSON document per response line plus
/// every request that reached dispatch.
fn run(input: &[u8]) -> (Vec<Value>, Vec<Request>) {
    let mut reader = BufReader::new(Cursor::new(input.to_vec()));
    let mut output = Vec::new();
    let mut dispatched = Vec::new();
    headless::serve(&mut reader, &mut output, |request| {
        dispatched.push(request.clone());
        Envelope::ok(json!({ "served": true }))
    })
    .expect("in-memory streams do not fail");
    (frames(&output), dispatched)
}

fn frames(output: &[u8]) -> Vec<Value> {
    assert!(
        output.is_empty() || output.ends_with(b"\n"),
        "stdout must end on a line boundary: {}",
        String::from_utf8_lossy(output)
    );
    std::str::from_utf8(output)
        .expect("stdout is UTF-8")
        .lines()
        .map(|line| serde_json::from_str(line).expect("one JSON document per line"))
        .collect()
}

fn assert_invalid_frame(frame: &Value) {
    assert_eq!(frame["v"], 1);
    assert!(
        frame["id"].is_null(),
        "a rejected frame carries a null id: {frame}"
    );
    assert_eq!(frame["response"]["ok"], false);
    assert_eq!(
        frame["response"]["error"]["code"],
        Code::InvalidRequest.as_str()
    );
}

/// A syntactically valid frame whose deepest container count is `levels`,
/// including the envelope, request and args objects.
fn frame_with_nesting(levels: usize, id: &str) -> String {
    let extra = levels.saturating_sub(3);
    let mut deep = json!(0);
    for _ in 0..extra {
        deep = json!([deep]);
    }
    let frame = json!({
        "v": 1,
        "id": id,
        "request": { "op": "status", "args": { "deep": deep } },
    });
    let mut line = serde_json::to_string(&frame).expect("frame serializes");
    line.push('\n');
    line
}

#[test]
fn stdio_never_dispatches_invalid_frames() {
    let long_id = "i".repeat(headless::MAX_ID_BYTES + 1);
    let mut input = String::new();
    input.push('\n');
    input.push_str("   \n");
    input.push_str("{\n");
    input.push_str("{\"v\":2,\"id\":\"v2\",\"request\":{\"op\":\"status\",\"args\":{}}}\n");
    input.push_str("{\"id\":\"missing-v\",\"request\":{\"op\":\"status\",\"args\":{}}}\n");
    input.push_str("{\"v\":1,\"id\":7,\"request\":{\"op\":\"status\",\"args\":{}}}\n");
    input.push_str(&format!(
        "{{\"v\":1,\"id\":\"{long_id}\",\"request\":{{\"op\":\"status\",\"args\":{{}}}}}}\n"
    ));
    input
        .push_str("{\"v\":1,\"id\":\"trailing\",\"request\":{\"op\":\"status\",\"args\":{}}} {}\n");
    input.push_str(
        "{\"v\":1,\"v\":1,\"id\":\"dup-v\",\"request\":{\"op\":\"status\",\"args\":{}}}\n",
    );
    input.push_str(
        "{\"v\":1,\"id\":\"dup-id\",\"id\":\"dup-id-2\",\"request\":{\"op\":\"status\",\"args\":{}}}\n",
    );
    input.push_str(
        "{\"v\":1,\"id\":\"dup-request\",\"request\":{\"op\":\"status\",\"args\":{}},\"request\":{\"op\":\"status\",\"args\":{}}}\n",
    );
    input.push_str("{\"v\":1,\"id\":\"request-type\",\"request\":\"status\"}\n");
    input.push_str(
        "{\"v\":1,\"id\":\"unknown-key\",\"request\":{\"op\":\"status\",\"args\":{}},\"extra\":1}\n",
    );
    input.push_str(&frame_with_nesting(
        headless::MAX_JSON_DEPTH + 1,
        "depth-65",
    ));

    let (frames, dispatched) = run(input.as_bytes());
    assert!(
        dispatched.is_empty(),
        "invalid frames reached dispatch: {dispatched:?}"
    );
    assert_eq!(frames.len(), 14, "one reply per rejected line: {frames:?}");
    for frame in &frames {
        assert_invalid_frame(frame);
    }
}

#[test]
fn stdio_rejects_raw_depth_hidden_by_a_replaced_duplicate_member() {
    // 62 nested arrays under the three envelope levels reach depth 65. The
    // duplicate `deep` member collapses to the shallow copy during parsing, so
    // only a raw pre-parse scan can reject this frame.
    let over = headless::MAX_JSON_DEPTH - 3 + 1;
    let mut deep = String::from("0");
    for _ in 0..over {
        deep = format!("[{deep}]");
    }
    let input = format!(
        "{{\"v\":1,\"id\":\"hidden-depth\",\"request\":{{\"op\":\"status\",\"args\":{{\"deep\":{deep},\"deep\":0}}}}}}\n"
    );
    let (frames, dispatched) = run(input.as_bytes());
    assert!(
        dispatched.is_empty(),
        "an over-depth duplicate member must not dispatch"
    );
    assert_eq!(frames.len(), 1, "one reply for the hidden-depth frame");
    assert_invalid_frame(&frames[0]);

    // The same duplicate shape at exactly the limit still dispatches, so the
    // raw scan rejects depth rather than duplicate members.
    let at_limit = headless::MAX_JSON_DEPTH - 3;
    let mut deep = String::from("0");
    for _ in 0..at_limit {
        deep = format!("[{deep}]");
    }
    let input = format!(
        "{{\"v\":1,\"id\":\"at-depth\",\"request\":{{\"op\":\"status\",\"args\":{{\"deep\":{deep},\"deep\":0}}}}}}\n"
    );
    let (frames, dispatched) = run(input.as_bytes());
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["id"], "at-depth");
    assert_eq!(frames[0]["response"]["ok"], true);
    assert_eq!(dispatched.len(), 1);
}

#[test]
fn stdio_dispatches_one_valid_frame_and_echoes_id() {
    let long_id = "i".repeat(headless::MAX_ID_BYTES);
    let mut input = String::new();
    input.push_str("{\"v\":1,\"id\":\"corr-1\",\"request\":{\"op\":\"status\",\"args\":{}}}\n");
    input.push_str(&frame_with_nesting(headless::MAX_JSON_DEPTH, "deep-64"));
    input.push_str(&format!(
        "{{\"v\":1,\"id\":\"{long_id}\",\"request\":{{\"op\":\"list_installations\"}}}}\n"
    ));

    let (frames, dispatched) = run(input.as_bytes());
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0]["v"], 1);
    assert_eq!(frames[0]["id"], "corr-1");
    assert_eq!(frames[0]["response"]["ok"], true);
    assert_eq!(frames[0]["response"]["result"]["served"], true);
    assert_eq!(frames[1]["id"], "deep-64");
    assert_eq!(frames[2]["id"], long_id);

    assert_eq!(dispatched.len(), 3, "one dispatch per accepted frame");
    assert_eq!(dispatched[0].op, Op::Status);
    assert_eq!(dispatched[0].args, json!({}));
    assert_eq!(dispatched[1].op, Op::Status);
    assert_eq!(dispatched[2].op, Op::ListInstallations);
}

#[test]
fn stdio_workspace_request_validation_keeps_id() {
    let input =
        b"{\"v\":1,\"id\":\"keep-me\",\"request\":{\"op\":\"not_an_operation\",\"args\":{}}}\n";
    let (frames, dispatched) = run(input);
    assert!(
        dispatched.is_empty(),
        "an undecodable workspace request must not dispatch"
    );
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0]["v"], 1);
    assert_eq!(frames[0]["id"], "keep-me");
    assert_eq!(frames[0]["response"]["ok"], false);
    assert_eq!(
        frames[0]["response"]["error"]["code"],
        Code::InvalidRequest.as_str()
    );
}

#[test]
fn stdio_rejects_frames_above_eight_mebibytes_without_reading_them_whole() {
    struct Generated {
        remaining: usize,
        produced: usize,
    }

    impl Read for Generated {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let count = buffer.len().min(self.remaining);
            buffer[..count].fill(b'x');
            self.remaining -= count;
            self.produced += count;
            Ok(count)
        }
    }

    let generated = Generated {
        remaining: 64 * 1024 * 1024,
        produced: 0,
    };
    let mut reader = BufReader::new(generated);
    match headless::read_frame(&mut reader).expect("generated reads do not fail") {
        headless::FrameRead::Invalid(error) => assert!(
            error.is_terminal(),
            "an over-limit frame cannot be resynchronized"
        ),
        other => panic!("expected an over-limit rejection, got {other:?}"),
    }
    let consumed = reader.get_ref().produced;
    assert!(
        consumed <= headless::MAX_FRAME_BYTES + 64 * 1024,
        "read {consumed} bytes for one oversized frame"
    );

    // The reply still exists, and the session closes instead of reading the
    // rest of the unframed line.
    let mut oversized = vec![b'x'; headless::MAX_FRAME_BYTES];
    oversized.push(b'\n');
    oversized.extend_from_slice(
        b"{\"v\":1,\"id\":\"after\",\"request\":{\"op\":\"status\",\"args\":{}}}\n",
    );
    let (frames, dispatched) = run(&oversized);
    assert!(
        dispatched.is_empty(),
        "an oversized frame must not dispatch"
    );
    assert_eq!(frames.len(), 1, "one reply for the oversized frame");
    assert_invalid_frame(&frames[0]);
}

#[test]
fn stdio_closes_cleanly_at_eof() {
    let input = b"{\"v\":1,\"id\":\"a\",\"request\":{\"op\":\"status\",\"args\":{}}}\n{\"v\":1,\"id\":\"b\",\"request\":{\"op\":\"list_installations\",\"args\":{}}}\n";
    let (frames, dispatched) = run(input);
    assert_eq!(frames.len(), 2);
    assert_eq!(dispatched.len(), 2);
    assert_eq!(frames[0]["id"], "a");
    assert_eq!(frames[1]["id"], "b");
    assert!(frames.iter().all(|frame| frame["response"]["ok"] == true));

    let mut reader = BufReader::new(&b""[..]);
    let mut output = Vec::new();
    headless::serve(&mut reader, &mut output, |_| {
        panic!("an empty stream dispatches nothing")
    })
    .expect("EOF is a clean close");
    assert!(output.is_empty());
}

#[test]
fn stdio_writer_failure_closes_without_retrying_the_effect() {
    struct Closed;

    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("client closed stdout"))
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let input = b"{\"v\":1,\"id\":\"one\",\"request\":{\"op\":\"status\",\"args\":{}}}\n{\"v\":1,\"id\":\"two\",\"request\":{\"op\":\"status\",\"args\":{}}}\n";
    let mut reader = BufReader::new(&input[..]);
    let mut writer = Closed;
    let mut dispatched = 0;
    let result = headless::serve(&mut reader, &mut writer, |_| {
        dispatched += 1;
        Envelope::ok(json!({}))
    });
    assert!(result.is_err(), "a writer failure ends the session");
    assert_eq!(
        dispatched, 1,
        "a failed response write must not retry the dispatched request"
    );
}
