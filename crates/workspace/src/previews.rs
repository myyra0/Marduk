//! Bounded, read-only file previews.
//!
//! A preview names an origin from a reviewed [`FileIndexView`](crate::FileIndexView)
//! and returns a typed payload or an explicit unsupported/limit reason. It never
//! writes a source file: text editing is the C01 file-mutation review, and this
//! module only reads the exact origin the client selected. The client supplies
//! an origin ID and a preview generation, never a filesystem path.
//!
//! Contract: `docs/contracts/m3-previews.md`.

use crate::{FilePreview, FilePreviewRequest, PreviewContent, WireError, Workspace};

/// Largest UTF-8 payload a text preview returns, in bytes.
pub const TEXT_PREVIEW_BYTES: u64 = 1 << 20;
/// Most members a metadata preview admits from one archive.
pub const ARCHIVE_PREVIEW_ENTRIES: usize = 4_096;
/// Largest archive file a metadata preview opens.
pub const ARCHIVE_PREVIEW_ARCHIVE_BYTES: u64 = 256 << 20;
/// Largest declared member length a metadata preview admits.
pub const ARCHIVE_PREVIEW_MEMBER_BYTES: u64 = 256 << 20;
/// Largest summed declared member length a metadata preview admits.
pub const ARCHIVE_PREVIEW_TOTAL_BYTES: u64 = 1 << 30;
/// Largest archive directory a metadata preview admits.
pub const ARCHIVE_PREVIEW_DIRECTORY_BYTES: u64 = 16 << 20;

impl Workspace {
    /// Read one bounded preview for a reviewed origin.
    ///
    /// Skeleton: echoes the request with an empty text payload. The bounded
    /// read, origin validation and stale-generation refusal belong to the
    /// implementation task; the frozen witness expects them now.
    pub(crate) fn file_preview(
        &mut self,
        args: FilePreviewRequest,
    ) -> Result<FilePreview, WireError> {
        Ok(FilePreview {
            scope: args.scope,
            generation: args.generation,
            origin: args.origin,
            content: PreviewContent::Text {
                text: String::new(),
            },
        })
    }
}
