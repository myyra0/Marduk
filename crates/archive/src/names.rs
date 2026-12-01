//! Shared admitted-name validation for every supported container.
//!
//! Format parsers own decoding; this module owns the cross-format rules:
//! exact raw-name duplicates, ASCII-case-fold equivalence, mixed parent
//! spellings and file/directory overlaps.

use std::collections::HashSet;

use marduk_core::{import::ArchiveError, targets::portable_name_conflict};

pub(crate) trait NamedEntry {
    fn entry_index(&self) -> usize;
    fn entry_raw_name(&self) -> &[u8];
    fn entry_spelling(&self) -> &str;
    fn entry_is_dir(&self) -> bool;
}

/// Validation pass 2a: an exact raw-name duplicate is never a last-wins entry.
pub(crate) fn validate_duplicate_names<T: NamedEntry>(records: &[T]) -> Result<(), ArchiveError> {
    let mut seen: HashSet<&[u8]> = HashSet::with_capacity(records.len());
    for record in records {
        if !seen.insert(record.entry_raw_name()) {
            return Err(ArchiveError::DuplicateRawName);
        }
    }
    Ok(())
}

/// Validation pass 2b: ASCII-folded equivalence, mixed parent spellings and
/// file/directory overlaps. Conflicts report the earliest earlier witness.
pub(crate) fn validate_conflicts<T: NamedEntry>(records: &[T]) -> Result<(), ArchiveError> {
    portable_name_conflict(records.iter().map(|record| {
        (
            record.entry_index(),
            record.entry_spelling(),
            record.entry_is_dir(),
        )
    }))
    .map_err(|(first, second)| ArchiveError::ConflictingNames { first, second })
}

/// 7z and TAR may spell separators as `\`; every validated name uses `/`.
pub(crate) fn normalize_separators(name: &str) -> String {
    if name.contains('\\') {
        name.replace('\\', "/")
    } else {
        name.to_owned()
    }
}
