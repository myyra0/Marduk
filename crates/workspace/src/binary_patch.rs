//! Checked byte edits. The caller supplies the reviewed prefix; this module
//! does not parse archive formats or maintain engine repair files.

use std::fs::File;

use marduk_core::binary_patch::restore_bytes;
use marduk_core::root_identity::RootError;
use marduk_platform::{InstallationBinding, ResolvedTarget};
use marduk_storage::operation_journal::BinaryPatchRecord;
use sha2::{Digest, Sha256};

use super::{Code, WireError, root_error};

pub(crate) fn conflict() -> WireError {
    WireError::new(Code::RecoveryConflict)
}

pub(crate) fn resolve<'a>(
    binding: &'a InstallationBinding,
    path: &str,
) -> Result<Option<ResolvedTarget<'a>>, WireError> {
    let path = marduk_core::targets::RelativePath::parse(path)
        .map_err(|_| WireError::new(Code::InvalidPath))?;
    match marduk_platform::resolve_game_parent(binding, &path) {
        Ok(target) => Ok(Some(target)),
        Err(RootError::MissingParent) => Ok(None),
        Err(error) => Err(root_error(error)),
    }
}

pub(crate) fn open(target: &ResolvedTarget<'_>, writable: bool) -> Result<Option<File>, WireError> {
    match marduk_platform::effects::open_checked_leaf(target, writable) {
        Ok(file) => Ok(Some(file)),
        Err(RootError::MissingParent) => Ok(None),
        Err(error) => Err(root_error(error)),
    }
}

/// Reconstruct the reviewed prefix and return the ranges that still need undo.
/// A digest mismatch identifies a different prefix; a damaged slot in a
/// matching prefix remains a recovery conflict.
pub(crate) fn pending<'a>(
    mut prefix: Vec<u8>,
    records: &'a [BinaryPatchRecord],
) -> Result<Option<Vec<&'a BinaryPatchRecord>>, WireError> {
    let first = &records[0];
    let mut pending = Vec::new();
    let mut invalid = false;
    let mut previous_end = 0;
    for record in records {
        if record.expected_sha256 != first.expected_sha256
            || record.reviewed_len != first.reviewed_len
        {
            return Err(conflict());
        }
        let start = usize::try_from(record.offset).map_err(|_| conflict())?;
        let end = start
            .checked_add(record.original.len())
            .ok_or_else(conflict)?;
        if start < previous_end
            || record.original.is_empty()
            || record.original.len() != record.replacement.len()
            || record.reviewed_len.is_some_and(|len| end as u64 > len)
        {
            return Err(conflict());
        }
        previous_end = end;
        let Some(range) = prefix.get_mut(start..end) else {
            invalid = true;
            continue;
        };
        match restore_bytes(range, &record.original, &record.replacement) {
            Ok(false) => {}
            Ok(true) => pending.push(record),
            Err(_) => invalid = true,
        }
        range.copy_from_slice(&record.original);
    }
    if first.expected_sha256 != [0; 32]
        && Sha256::digest(&prefix).as_slice() != first.expected_sha256
    {
        return Ok(None);
    }
    if invalid {
        return Err(conflict());
    }
    Ok(Some(pending))
}

pub(crate) fn read_prefix(file: &mut File, len: u64) -> Result<Vec<u8>, WireError> {
    let len = usize::try_from(len).map_err(|_| conflict())?;
    marduk_platform::effects::read_file_range(file, 0, len).map_err(root_error)
}

pub(crate) fn write(file: &mut File, offset: u64, bytes: &[u8]) -> Result<(), WireError> {
    marduk_platform::effects::write_file_range_sync(file, offset, bytes).map_err(root_error)
}

/// Undo one file. Missing and different files need no writes. The read-only
/// pass lets an already-restored file settle without requiring write access.
pub(crate) fn undo(
    binding: &InstallationBinding,
    records: &[BinaryPatchRecord],
    prefix: impl Fn(&mut File, Option<u64>) -> Result<Option<Vec<u8>>, WireError>,
) -> Result<Option<usize>, WireError> {
    let Some(target) = resolve(binding, &records[0].pak_rel)? else {
        return Ok(None);
    };
    let Some(mut file) = open(&target, false)? else {
        return Ok(None);
    };
    let len = records[0].reviewed_len;
    let Some(bytes) = prefix(&mut file, len)? else {
        return Ok(None);
    };
    let Some(patches) = pending(bytes, records)? else {
        return Ok(None);
    };
    if patches.is_empty() {
        return Ok(Some(0));
    }

    let mut file = open(&target, true)?.ok_or_else(|| WireError::new(Code::Io))?;
    let bytes = prefix(&mut file, len)?.ok_or_else(conflict)?;
    let patches = pending(bytes, records)?.ok_or_else(conflict)?;
    for record in &patches {
        write(&mut file, record.offset, &record.original)?;
    }
    Ok(Some(patches.len()))
}
