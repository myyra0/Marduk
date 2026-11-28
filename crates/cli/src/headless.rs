//! Newline-delimited JSON framing for the local stdio client.
//!
//! One frame at a time on stdin/stdout. A request frame is
//! `{"v":1,"id":"...","request":{...}}` and its reply is
//! `{"v":1,"id":"...","response":{...}}`, where `response` is the existing
//! workspace [`Envelope`](marduk_workspace::Envelope) and `id` is the same
//! string, or `null` when the frame itself was rejected.
//!
//! Limits are enforced before any workspace dispatch: at most
//! [`MAX_FRAME_BYTES`] including the newline, at most [`MAX_JSON_DEPTH`]
//! nested containers counted on the raw line so a duplicate member cannot hide
//! an over-depth copy, and at most [`MAX_ID_BYTES`] UTF-8 bytes in `id`. A line
//! that exceeds the byte cap is answered once with `InvalidRequest` and ends
//! the session: resynchronizing would require reading a line with no bound.
//! Other rejected frames leave the stream aligned, so the next line is read
//! normally. Fatal I/O ends the session; EOF is a clean close. Duplicate
//! envelope keys are refused; duplicate keys inside `request` keep ordinary
//! last-key-wins JSON parsing.
//!
//! Contract: `docs/superpowers/plans/m3/clients-and-acceptance.md` A02.

use std::collections::HashSet;
use std::io::{BufRead, Write};

use marduk_workspace::{Code, Envelope, Request, WireError, Workspace};
use serde_json::Value;

/// Largest request frame, including its terminating newline.
pub const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// Deepest container nesting a request frame may have; the envelope object is
/// depth 1.
pub const MAX_JSON_DEPTH: usize = 64;
/// Longest accepted correlation id, in UTF-8 bytes.
pub const MAX_ID_BYTES: usize = 128;

/// One decoded request frame, before the workspace validates its request.
#[derive(Clone, Debug)]
pub struct Frame {
    id: String,
    request: Value,
}

impl Frame {
    /// The correlation id carried by this frame.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Decode the embedded request with the shared workspace vocabulary.
    /// Argument validation stays in the workspace handlers.
    pub fn into_request(self) -> Result<Request, WireError> {
        serde_json::from_value(self.request).map_err(|_| WireError::new(Code::InvalidRequest))
    }
}

/// Outcome of reading one line from the client stream.
#[derive(Debug)]
pub enum FrameRead {
    /// A framed request that passed the envelope checks.
    Frame(Frame),
    /// The line was rejected before any dispatch.
    Invalid(FrameError),
    /// The stream ended on a frame boundary.
    Eof,
}

/// Why a line was rejected. The reply is always `InvalidRequest`; the reason
/// is diagnostic text for stderr only.
#[derive(Clone, Debug)]
pub struct FrameError {
    reason: &'static str,
    terminal: bool,
}

impl FrameError {
    fn new(reason: &'static str) -> Self {
        Self {
            reason,
            terminal: false,
        }
    }

    fn terminal(reason: &'static str) -> Self {
        Self {
            reason,
            terminal: true,
        }
    }

    /// Diagnostic text for stderr. Clients never branch on it.
    pub fn reason(&self) -> &'static str {
        self.reason
    }

    /// True when the stream cannot be resynchronized, so the caller replies
    /// once and closes instead of reading another line.
    pub fn is_terminal(&self) -> bool {
        self.terminal
    }
}

/// Read one bounded line and decode the frame envelope.
///
/// The reader is asked for at most [`MAX_FRAME_BYTES`] + 1 bytes; the one byte
/// of headroom classifies a capped line without reading the rest. A missing
/// trailing newline at EOF is an incomplete frame, not a request.
pub fn read_frame<R: BufRead>(reader: &mut R) -> std::io::Result<FrameRead> {
    // One byte of headroom distinguishes "exactly at the cap" from "over it"
    // without reading the rest of an unframed line.
    let limit = MAX_FRAME_BYTES + 1;
    let mut buffer = Vec::new();
    let mut limited = std::io::Read::take(reader, limit as u64);
    let read = limited.read_until(b'\n', &mut buffer)?;
    if read == 0 {
        return Ok(FrameRead::Eof);
    }
    let terminated = buffer.last() == Some(&b'\n');
    if read > MAX_FRAME_BYTES {
        return Ok(FrameRead::Invalid(FrameError::terminal(
            "frame exceeds the byte limit",
        )));
    }
    if !terminated {
        return Ok(FrameRead::Invalid(FrameError::new(
            "incomplete frame without a newline",
        )));
    }
    buffer.pop();

    let line = match std::str::from_utf8(&buffer) {
        Ok(line) => line,
        Err(_) => {
            return Ok(FrameRead::Invalid(FrameError::new(
                "frame is not valid UTF-8",
            )));
        }
    };
    match parse_frame(line) {
        Ok(frame) => Ok(FrameRead::Frame(frame)),
        Err(error) => Ok(FrameRead::Invalid(error)),
    }
}

/// Decode one complete line. The caller has already bounded its length.
fn parse_frame(line: &str) -> Result<Frame, FrameError> {
    if line.trim().is_empty() {
        return Err(FrameError::new("blank frame"));
    }
    // Checked on the raw bytes, before the value parser collapses duplicate
    // members: a later shallow copy must not hide an over-depth earlier one.
    if !raw_depth_within(line) {
        return Err(FrameError::new("frame exceeds the depth limit"));
    }
    let value: Value =
        serde_json::from_str(line).map_err(|_| FrameError::new("malformed JSON frame"))?;
    if has_duplicate_root_key(line) {
        return Err(FrameError::new("duplicate envelope key"));
    }
    let Value::Object(mut object) = value else {
        return Err(FrameError::new("frame is not a JSON object"));
    };
    if object.len() != 3
        || !object.contains_key("v")
        || !object.contains_key("id")
        || !object.contains_key("request")
    {
        return Err(FrameError::new("frame has missing or unknown keys"));
    }
    let version = object.remove("v").expect("checked above");
    if version.as_u64() != Some(1) {
        return Err(FrameError::new("unsupported frame version"));
    }
    let id = match object.remove("id").expect("checked above") {
        Value::String(id) => id,
        _ => return Err(FrameError::new("frame id is not a string")),
    };
    if id.len() > MAX_ID_BYTES {
        return Err(FrameError::new("frame id exceeds the byte limit"));
    }
    let request = object.remove("request").expect("checked above");
    if !matches!(request, Value::Object(_)) {
        return Err(FrameError::new("frame request is not an object"));
    }
    Ok(Frame { id, request })
}

/// Count nested containers in the raw line, with the envelope object at
/// depth 1. Only structural bytes outside string literals count, so braces and
/// brackets inside member names or values are not nesting.
fn raw_depth_within(line: &str) -> bool {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in line.as_bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > MAX_JSON_DEPTH {
                    return false;
                }
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    true
}

/// True when the root object repeats a member name. Duplicate JSON members
/// are otherwise silently collapsed by the value parser, which would let the
/// last copy of an envelope key win.
fn has_duplicate_root_key(line: &str) -> bool {
    let bytes = line.as_bytes();
    let mut index = skip_whitespace(bytes, 0);
    if bytes.get(index) != Some(&b'{') {
        return false;
    }
    index += 1;
    let mut seen = HashSet::new();
    loop {
        index = skip_whitespace(bytes, index);
        if bytes.get(index) == Some(&b'}') {
            return false;
        }
        if bytes.get(index) != Some(&b'"') {
            return false;
        }
        let start = index;
        index = skip_string(bytes, index);
        let key = match serde_json::from_str::<String>(&line[start..index]) {
            Ok(key) => key,
            Err(_) => return false,
        };
        if !seen.insert(key) {
            return true;
        }
        index = skip_whitespace(bytes, index);
        if bytes.get(index) != Some(&b':') {
            return false;
        }
        index += 1;
        index = match skip_value(bytes, index) {
            Some(next) => next,
            None => return false,
        };
        index = skip_whitespace(bytes, index);
        match bytes.get(index) {
            Some(b',') => index += 1,
            Some(b'}') => return false,
            _ => return false,
        }
    }
}

fn skip_whitespace(bytes: &[u8], mut index: usize) -> usize {
    while matches!(bytes.get(index), Some(b' ' | b'\t' | b'\n' | b'\r')) {
        index += 1;
    }
    index
}

/// `index` points at the opening quote; returns the index after the closing
/// quote. Input is already valid JSON, so escapes need no further decoding.
fn skip_string(bytes: &[u8], mut index: usize) -> usize {
    index += 1;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'\\' => index += 2,
            b'"' => return index + 1,
            _ => index += 1,
        }
    }
    index
}

/// Skip one JSON value starting at `index`, returning the index after it.
fn skip_value(bytes: &[u8], index: usize) -> Option<usize> {
    let mut index = skip_whitespace(bytes, index);
    match bytes.get(index)? {
        b'"' => Some(skip_string(bytes, index)),
        b'{' | b'[' => {
            let mut depth = 0usize;
            while let Some(&byte) = bytes.get(index) {
                match byte {
                    b'"' => {
                        index = skip_string(bytes, index);
                        continue;
                    }
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(index + 1);
                        }
                    }
                    _ => {}
                }
                index += 1;
            }
            None
        }
        _ => {
            while let Some(&byte) = bytes.get(index) {
                if byte == b',' || byte == b'}' {
                    return Some(index);
                }
                index += 1;
            }
            None
        }
    }
}

/// Write exactly one response line and flush it.
pub fn write_response<W: Write>(
    writer: &mut W,
    id: Option<&str>,
    response: &Envelope<Value>,
) -> std::io::Result<()> {
    let id = match id {
        Some(id) => Value::String(id.to_owned()),
        None => Value::Null,
    };
    let frame = serde_json::json!({
        "v": 1,
        "id": id,
        "response": response,
    });
    let mut line =
        serde_json::to_string(&frame).map_err(|error| std::io::Error::other(error.to_string()))?;
    line.push('\n');
    writer.write_all(line.as_bytes())?;
    writer.flush()
}

/// Serve frames until EOF, a terminal frame error or I/O failure.
///
/// A dispatch happens exactly once per accepted frame. A writer failure ends
/// the loop; the same frame is never retried.
pub fn serve<R: BufRead, W: Write, F>(
    reader: &mut R,
    writer: &mut W,
    mut dispatch: F,
) -> std::io::Result<()>
where
    F: FnMut(Request) -> Envelope<Value>,
{
    loop {
        match read_frame(reader)? {
            FrameRead::Eof => return Ok(()),
            FrameRead::Invalid(error) => {
                // Best effort: a closed stderr pipe must not stop the
                // structured reply on stdout.
                let _ = writeln!(std::io::stderr(), "marduk headless: {}", error.reason());
                let response = Envelope::error(WireError::new(Code::InvalidRequest));
                write_response(writer, None, &response)?;
                if error.is_terminal() {
                    return Ok(());
                }
            }
            FrameRead::Frame(frame) => {
                let id = frame.id().to_owned();
                let response = match frame.into_request() {
                    Ok(request) => dispatch(request),
                    Err(error) => Envelope::error(error),
                };
                write_response(writer, Some(&id), &response)?;
            }
        }
    }
}

/// Run the stdio client over the process streams with one open workspace.
///
/// Returns the process exit code: 0 on a clean EOF, 1 on fatal I/O.
pub fn serve_stdio(workspace: &mut Workspace) -> i32 {
    let mut reader = std::io::stdin().lock();
    let mut writer = std::io::stdout().lock();
    match serve(&mut reader, &mut writer, |request| {
        workspace.dispatch(request)
    }) {
        Ok(()) => 0,
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "marduk headless: {error}");
            1
        }
    }
}
