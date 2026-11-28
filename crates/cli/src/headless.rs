//! Newline-delimited JSON framing for the local stdio client.
//!
//! One frame at a time on stdin/stdout. A request frame is
//! `{"v":1,"id":"...","request":{...}}` and its reply is
//! `{"v":1,"id":"...","response":{...}}`, where `response` is the existing
//! workspace [`Envelope`](marduk_workspace::Envelope) and `id` is the same
//! string, or `null` when the frame itself was rejected.
//!
//! Limits are enforced while reading, before any workspace dispatch: at most
//! [`MAX_FRAME_BYTES`] including the newline, at most [`MAX_JSON_DEPTH`]
//! nested containers and at most [`MAX_ID_BYTES`] UTF-8 bytes in `id`. A line
//! that exceeds the byte cap is answered once with `InvalidRequest` and ends
//! the session: resynchronizing would require reading a line with no bound.
//! Other rejected frames leave the stream aligned, so the next line is read
//! normally. Fatal I/O ends the session; EOF is a clean close.
//!
//! Contract: `docs/superpowers/plans/m3/clients-and-acceptance.md` A02.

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
/// The reader is never asked for more than [`MAX_FRAME_BYTES`] bytes. A
/// missing trailing newline at EOF is an incomplete frame, not a request.
pub fn read_frame<R: BufRead>(_reader: &mut R) -> std::io::Result<FrameRead> {
    // Skeleton: the bounded read, depth scan, duplicate-key and version
    // checks belong to the implementation task; the frozen witnesses expect
    // them now.
    Ok(FrameRead::Eof)
}

/// Write exactly one response line and flush it.
pub fn write_response<W: Write>(
    _writer: &mut W,
    _id: Option<&str>,
    _response: &Envelope<Value>,
) -> std::io::Result<()> {
    // Skeleton: response serialization belongs to the implementation task.
    Ok(())
}

/// Serve frames until EOF, a terminal frame error or I/O failure.
///
/// A dispatch happens exactly once per accepted frame. A writer failure ends
/// the loop; the same frame is never retried.
pub fn serve<R: BufRead, W: Write, F>(
    _reader: &mut R,
    _writer: &mut W,
    _dispatch: F,
) -> std::io::Result<()>
where
    F: FnMut(Request) -> Envelope<Value>,
{
    // Skeleton: the read/dispatch/write loop belongs to the implementation
    // task.
    Ok(())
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
            eprintln!("marduk headless: {error}");
            1
        }
    }
}
