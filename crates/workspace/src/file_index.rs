use marduk_core::{
    file_index::{ArchiveInventory, LocalRequirementStatus},
    resolve::ResolvedFiles,
};

use crate::{
    Code, FileIndexRequest, FileIndexScope, FileIndexView, FileMapExport, FileMapExportRequest,
    FileMutationApplied, FileMutationApplyRequest, FileMutationPreview, FileMutationPreviewRequest,
    WireError, Workspace,
};

/// Project a single resolved snapshot and the ordered archive evidence from
/// the game adapter. The client does not supply either input.
pub fn file_index_view(
    scope: FileIndexScope,
    _resolved: &ResolvedFiles,
    _archives: &[ArchiveInventory],
    _requirements: &[LocalRequirementStatus],
) -> FileIndexView {
    FileIndexView {
        scope,
        loose: Vec::new(),
        packed: Vec::new(),
        requirements: Vec::new(),
    }
}

impl Workspace {
    pub(crate) fn file_index(
        &mut self,
        _args: FileIndexRequest,
    ) -> Result<FileIndexView, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub(crate) fn file_map_export(
        &mut self,
        _args: FileMapExportRequest,
    ) -> Result<FileMapExport, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub(crate) fn file_mutation_preview(
        &mut self,
        _args: FileMutationPreviewRequest,
    ) -> Result<FileMutationPreview, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub(crate) fn file_mutation_apply(
        &mut self,
        _args: FileMutationApplyRequest,
    ) -> Result<FileMutationApplied, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }
}
