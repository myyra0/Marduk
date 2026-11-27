//! BSA decoder module.

use std::io::{Read, Seek};

use super::{
    ArchiveError, ArchiveLimits, Codec, EntrySource, GameArchiveError, GameArchiveFormat,
    GameArchiveIndex, LimitKind, Segment, canonical_name, check_limit, le32, le64, metadata_error,
    payload_error, read_array, seek,
};

const HEADER_LEN: u64 = 36;
const FILE_RECORD_LEN: u64 = 16;
const DIRECTORY_AND_FILE_NAMES: u32 = 0x03;
const DEFAULT_COMPRESSED: u32 = 0x04;
const RETENTION_FLAGS: u32 = 0x38 | 0x80;
const EMBEDDED_NAMES: u32 = 0x100;
const COMPRESSION_TOGGLE: u32 = 1 << 30;

pub(super) fn index(
    input: &mut (impl Read + Seek),
    len: u64,
    limits: ArchiveLimits,
) -> Result<GameArchiveIndex, GameArchiveError> {
    let version = le32(&read_array::<4>(input)?);
    let format = GameArchiveFormat::Bsa { version };
    let folder_record_len = match version {
        104 => 16u64,
        105 => 24,
        _ => return Err(GameArchiveError::UnsupportedVersion { format }),
    };
    let header = read_array::<28>(input)?;
    let flags = le32(&header[4..]);
    if u64::from(le32(&header)) != HEADER_LEN {
        return Err(ArchiveError::InvalidContainer.into());
    }
    let supported_flags =
        DIRECTORY_AND_FILE_NAMES | DEFAULT_COMPRESSED | RETENTION_FLAGS | EMBEDDED_NAMES;
    if flags & DIRECTORY_AND_FILE_NAMES != DIRECTORY_AND_FILE_NAMES || flags & !supported_flags != 0
    {
        return Err(ArchiveError::UnsupportedContainer.into());
    }
    let folder_count = u64::from(le32(&header[8..]));
    let count = u64::from(le32(&header[12..]));
    let folder_names_len = u64::from(le32(&header[16..]));
    let file_names_len = u64::from(le32(&header[20..]));
    check_limit(count, limits.max_entries as u64, LimitKind::Entries)?;
    let blocks_at = HEADER_LEN + folder_record_len * folder_count;
    let names_at = blocks_at + folder_count + folder_names_len + FILE_RECORD_LEN * count;
    let data_at = names_at + file_names_len;
    check_limit(
        data_at - HEADER_LEN,
        limits.max_directory_bytes,
        LimitKind::DirectoryBytes,
    )?;
    if data_at > len || folder_names_len < folder_count || file_names_len < count {
        return Err(ArchiveError::InvalidContainer.into());
    }

    let mut folders = Vec::new();
    let mut files_left = count;
    for _ in 0..folder_count {
        let record = read_array::<16>(input)?;
        let files = u64::from(le32(&record[8..]));
        files_left = files_left
            .checked_sub(files)
            .ok_or(ArchiveError::InvalidContainer)?;
        let offset = if version == 105 {
            le64(&read_array::<8>(input)?)
        } else {
            u64::from(le32(&record[12..]))
        };
        // The on-disk folder offset includes the length of the later file-name table.
        let block = offset
            .checked_sub(file_names_len)
            .ok_or(ArchiveError::InvalidContainer)?;
        folders.push((files, block));
    }
    if files_left != 0 {
        return Err(ArchiveError::InvalidContainer.into());
    }

    let name_bytes = usize::try_from(file_names_len).map_err(|_| ArchiveError::InvalidContainer)?;
    seek(input, names_at)?;
    let mut names = vec![0; name_bytes];
    input.read_exact(&mut names).map_err(metadata_error)?;
    let mut names = names.split_inclusive(|&byte| byte == 0);
    seek(input, blocks_at)?;
    let mut members = Vec::new();
    let mut pos = blocks_at;
    for (files, block) in folders {
        if block != pos || pos >= names_at {
            return Err(ArchiveError::InvalidContainer.into());
        }
        let folder_len = read_array::<1>(input)?[0];
        pos += 1 + u64::from(folder_len) + FILE_RECORD_LEN * files;
        if pos > names_at {
            return Err(ArchiveError::InvalidContainer.into());
        }
        let mut folder = [0; 255];
        let folder = &mut folder[..usize::from(folder_len)];
        input.read_exact(folder).map_err(metadata_error)?;
        let folder = nul_terminated(folder)?;
        for _ in 0..files {
            let index = members.len();
            let file = nul_terminated(names.next().ok_or(ArchiveError::InvalidContainer)?)?;
            if file.is_empty() || file.contains(&b'/') || file.contains(&b'\\') {
                return Err(ArchiveError::UnsafeName { index }.into());
            }
            let path = if folder.is_empty() {
                canonical_name(file, index)?
            } else {
                let mut joined = Vec::with_capacity(folder.len() + 1 + file.len());
                joined.extend_from_slice(folder);
                joined.push(b'/');
                joined.extend_from_slice(file);
                canonical_name(&joined, index)?
            };
            let record = read_array::<16>(input)?;
            let size = le32(&record[8..]);
            if size & (1 << 31) != 0 {
                return Err(ArchiveError::UnsupportedEntry { index }.into());
            }
            let offset = u64::from(le32(&record[12..]));
            let stored = u64::from(size & (COMPRESSION_TOGGLE - 1));
            let codec = match (flags & DEFAULT_COMPRESSED != 0) ^ (size & COMPRESSION_TOGGLE != 0) {
                false => Codec::Stored,
                true if version == 105 => Codec::Lz4,
                true => Codec::Zlib,
            };
            members.push((
                path,
                Segment {
                    offset,
                    stored,
                    expanded: stored,
                    codec,
                },
            ));
        }
    }
    if pos != names_at {
        return Err(ArchiveError::InvalidContainer.into());
    }

    for (index, (path, segment)) in members.iter_mut().enumerate() {
        let end = segment.end(len, index)?;
        if segment.offset < data_at {
            return Err(GameArchiveError::InvalidExtent { index });
        }
        let embedded = flags & EMBEDDED_NAMES != 0;
        let compressed = !matches!(segment.codec, Codec::Stored);
        if embedded || compressed {
            seek(input, segment.offset)?;
            let mut prefix = (&mut *input).take(segment.stored);
            let read_error = |error| payload_error(error, index);
            if embedded {
                let mut size = [0];
                prefix.read_exact(&mut size).map_err(read_error)?;
                let mut name = [0; 255];
                let name = &mut name[..usize::from(size[0])];
                prefix.read_exact(name).map_err(read_error)?;
                if canonical_name(name, index)? != *path {
                    return Err(ArchiveError::CorruptEntry { index }.into());
                }
            }
            segment.expanded = if compressed {
                let mut size = [0; 4];
                prefix.read_exact(&mut size).map_err(read_error)?;
                u64::from(le32(&size))
            } else {
                prefix.limit()
            };
            segment.stored = prefix.limit();
            segment.offset = end - segment.stored;
        }
    }
    GameArchiveIndex::new(
        format,
        members
            .into_iter()
            .map(|(path, segment)| (path, EntrySource::Single(segment))),
        limits,
    )
}

fn nul_terminated(bytes: &[u8]) -> Result<&[u8], ArchiveError> {
    bytes
        .strip_suffix(&[0])
        .ok_or(ArchiveError::InvalidContainer)
}
