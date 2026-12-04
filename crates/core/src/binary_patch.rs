//! Format-independent validation and byte classification for bounded patches.
//!
//! A game adapter decides the intended ranges and supplies the reviewed prefix
//! length and digest. This module never opens a file, parses an archive format
//! or chooses the archive: the caller supplies the checked identity and the
//! bytes it read.

use crate::deployment::DeployError;
use crate::targets::RelativePath;

/// One reviewed byte range inside a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchRange<'a> {
    pub offset: u64,
    pub original: &'a [u8],
    pub replacement: &'a [u8],
}

/// The reviewed proof and ranges for one file path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchFile<'a> {
    pub path: &'a RelativePath,
    pub expected_sha256: [u8; 32],
    pub reviewed_len: u64,
    pub ranges: &'a [PatchRange<'a>],
}

/// Classify the current bytes of one recorded range.
///
/// `Ok(false)` means the range already holds the original bytes. `Ok(true)`
/// means every byte is either the recorded original or the recorded replacement
/// and at least one replacement byte is present, so restoring the original bytes
/// is a valid retry. Anything else is [`DeployError::RecoveryConflict`].
pub fn restore_bytes(
    current: &[u8],
    original: &[u8],
    replacement: &[u8],
) -> Result<bool, DeployError> {
    if original.is_empty() || original.len() != replacement.len() || current.len() != original.len()
    {
        return Err(DeployError::RecoveryConflict);
    }
    if current == original {
        return Ok(false);
    }
    for ((current, original), replacement) in current.iter().zip(original).zip(replacement) {
        if current == original {
            continue;
        }
        if current != replacement {
            return Err(DeployError::RecoveryConflict);
        }
    }
    Ok(true)
}

/// Validate one file's proof before mutation.
///
/// The ranges must be non-empty, equal-length, inside the reviewed prefix and
/// pairwise disjoint. The caller still has to prove the live file identity and
/// prefix digest.
pub fn validate_file(file: &PatchFile<'_>) -> Result<(), DeployError> {
    if file.reviewed_len == 0 || file.ranges.is_empty() {
        return Err(DeployError::RecoveryConflict);
    }
    let mut ranges: Vec<(u64, u64)> = Vec::with_capacity(file.ranges.len());
    for range in file.ranges {
        if range.original.is_empty() || range.original.len() != range.replacement.len() {
            return Err(DeployError::RecoveryConflict);
        }
        let len = range.original.len() as u64;
        let end = range
            .offset
            .checked_add(len)
            .ok_or(DeployError::RecoveryConflict)?;
        if end > file.reviewed_len {
            return Err(DeployError::RecoveryConflict);
        }
        ranges.push((range.offset, end));
    }
    ranges.sort_unstable();
    for pair in ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err(DeployError::RecoveryConflict);
        }
    }
    Ok(())
}

/// Validate a batch and require one consistent proof per path.
pub fn validate_batch(files: &[PatchFile<'_>]) -> Result<(), DeployError> {
    if files.is_empty() {
        return Err(DeployError::RecoveryConflict);
    }
    for file in files {
        validate_file(file)?;
    }
    for (index, file) in files.iter().enumerate() {
        for other in &files[..index] {
            if file.path == other.path
                && (file.expected_sha256 != other.expected_sha256
                    || file.reviewed_len != other.reviewed_len)
            {
                return Err(DeployError::RecoveryConflict);
            }
        }
    }
    Ok(())
}

/// Substitute the recorded original bytes for every classified replacement byte
/// in `prefix`.
///
/// Returns whether the prefix changed. A byte that is neither the original nor
/// the replacement is a conflict. The caller compares the normalized prefix
/// digest against the reviewed digest before writing anything.
pub fn normalize_prefix(
    prefix: &mut [u8],
    offset: u64,
    original: &[u8],
    replacement: &[u8],
) -> Result<bool, DeployError> {
    let start = usize::try_from(offset).map_err(|_| DeployError::RecoveryConflict)?;
    let end = start
        .checked_add(original.len())
        .ok_or(DeployError::RecoveryConflict)?;
    let current = prefix
        .get_mut(start..end)
        .ok_or(DeployError::RecoveryConflict)?;
    let needs_original = restore_bytes(current, original, replacement)?;
    if needs_original {
        current.copy_from_slice(original);
    }
    Ok(needs_original)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path() -> RelativePath {
        RelativePath::parse("re_chunk_000.pak").unwrap()
    }

    #[test]
    fn validation_refuses_unequal_overflowing_overlapping_and_outside_ranges() {
        let original = [1u8, 2, 3, 4];
        let replacement = [9u8, 8, 7, 6];
        let path = path();
        for ranges in [
            vec![PatchRange {
                offset: 16,
                original: &original[..4],
                replacement: &replacement[..3],
            }],
            vec![PatchRange {
                offset: u64::MAX,
                original: &original[..4],
                replacement: &replacement,
            }],
            vec![
                PatchRange {
                    offset: 16,
                    original: &original[..4],
                    replacement: &replacement,
                },
                PatchRange {
                    offset: 18,
                    original: &original[..4],
                    replacement: &replacement,
                },
            ],
            vec![PatchRange {
                offset: 61,
                original: &original[..4],
                replacement: &replacement,
            }],
        ] {
            assert_eq!(
                validate_file(&PatchFile {
                    path: &path,
                    expected_sha256: [0; 32],
                    reviewed_len: 64,
                    ranges: &ranges,
                }),
                Err(DeployError::RecoveryConflict)
            );
        }
    }

    #[test]
    fn normalizing_recorded_old_new_bytes_reconstructs_the_prefix() {
        let mut prefix = *b"1234";
        assert_eq!(
            normalize_prefix(&mut prefix, 0, b"1234", b"WXYZ"),
            Ok(false)
        );
        assert_eq!(&prefix, b"1234");

        let mut partial = *b"WX34";
        assert_eq!(
            normalize_prefix(&mut partial, 0, b"1234", b"WXYZ"),
            Ok(true)
        );
        assert_eq!(&partial, b"1234");

        let mut unknown = *b"WQ34";
        assert_eq!(
            normalize_prefix(&mut unknown, 0, b"1234", b"WXYZ"),
            Err(DeployError::RecoveryConflict)
        );
    }
}
