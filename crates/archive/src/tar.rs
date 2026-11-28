//! TAR family admission and streaming over the pinned decoders.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom, Write};

use bzip2::read::MultiBzDecoder;
use flate2::read::MultiGzDecoder;
use lzma_rust2::XzReader;
use marduk_core::import::{ArchiveError, LimitKind};
use marduk_core::targets::RelativePath;
use tar::EntryType;

use crate::names::{
    NamedEntry, normalize_separators, validate_conflicts, validate_duplicate_names,
};
use crate::zip::tar_error;
use crate::{CountingReader, SEVENZ_MEMORY_LIMIT_KB, ZipEntry, ZipLimits, drain_and_check};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TarKind {
    Plain,
    Gzip,
    Bzip2,
    Xz,
}

pub(crate) struct TarState<R> {
    source: R,
    kind: TarKind,
    by_name: HashMap<String, usize>,
}

struct PendingName {
    index: usize,
    raw: Vec<u8>,
    spelling: String,
    is_dir: bool,
}

impl NamedEntry for PendingName {
    fn entry_index(&self) -> usize {
        self.index
    }

    fn entry_raw_name(&self) -> &[u8] {
        &self.raw
    }

    fn entry_spelling(&self) -> &str {
        &self.spelling
    }

    fn entry_is_dir(&self) -> bool {
        self.is_dir
    }
}

impl<R: Read + Seek> TarState<R> {
    pub(crate) fn admit(
        mut source: R,
        kind: TarKind,
        limits: &ZipLimits,
    ) -> Result<(Self, Vec<ZipEntry>), ArchiveError> {
        let (entries, by_name) = with_decoder(&mut source, kind, |reader| parse(reader, limits))?;
        source
            .seek(SeekFrom::Start(0))
            .map_err(|_| ArchiveError::Io)?;
        Ok((
            Self {
                source,
                kind,
                by_name,
            },
            entries,
        ))
    }

    /// Stream exactly one admitted member, skipping every other entry without
    /// publishing its payload.
    pub(crate) fn copy_entry(
        &mut self,
        entries: &[ZipEntry],
        index: usize,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        let declared = entries
            .get(index)
            .ok_or(ArchiveError::MissingEntry { index })?
            .uncompressed_len;
        with_decoder(&mut self.source, self.kind, |reader| {
            let mut archive = tar::Archive::new(reader);
            let mut ordinal = 0usize;
            for entry in archive
                .entries()
                .map_err(|error| tar_error(error, ordinal))?
            {
                let mut entry = entry.map_err(|error| tar_error(error, ordinal))?;
                let kind = entry.header().entry_type();
                if kind == EntryType::XGlobalHeader {
                    continue;
                }
                if kind == EntryType::Directory {
                    ordinal += 1;
                    continue;
                }
                if kind != EntryType::Regular {
                    return Err(ArchiveError::UnsupportedEntry { index: ordinal });
                }
                let name = normalize_entry_name(entry.path_bytes().as_ref(), ordinal)?;
                let position = *self
                    .by_name
                    .get(&name)
                    .ok_or(ArchiveError::CorruptEntry { index: ordinal })?;
                if position == index {
                    let mut counting = CountingReader::new(&mut entry);
                    io::copy(&mut counting, out).map_err(|_| ArchiveError::Io)?;
                    drain_and_check(&mut counting, declared, index)?;
                    return Ok(declared);
                }
                io::copy(&mut entry, &mut io::sink())
                    .map_err(|error| tar_error(error, position))?;
                ordinal += 1;
            }
            Err(ArchiveError::MissingEntry { index })
        })
    }

    pub(crate) fn stream_entries<F>(
        &mut self,
        entries: &[ZipEntry],
        mut visit: F,
    ) -> Result<(), ArchiveError>
    where
        F: FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    {
        with_decoder(&mut self.source, self.kind, |reader| {
            let mut archive = tar::Archive::new(reader);
            let mut seen = vec![false; entries.len()];
            let mut ordinal = 0usize;
            for entry in archive
                .entries()
                .map_err(|error| tar_error(error, ordinal))?
            {
                let mut entry = entry.map_err(|error| tar_error(error, ordinal))?;
                let kind = entry.header().entry_type();
                if kind == EntryType::XGlobalHeader {
                    continue;
                }
                if kind == EntryType::Directory {
                    ordinal += 1;
                    continue;
                }
                if kind != EntryType::Regular {
                    return Err(ArchiveError::UnsupportedEntry { index: ordinal });
                }
                let name = normalize_entry_name(entry.path_bytes().as_ref(), ordinal)?;
                let index = *self
                    .by_name
                    .get(&name)
                    .ok_or(ArchiveError::CorruptEntry { index: ordinal })?;
                if seen[index] {
                    return Err(ArchiveError::DuplicateRawName);
                }
                seen[index] = true;
                let declared = entries[index].uncompressed_len;
                {
                    let mut counting = CountingReader::new(&mut entry);
                    visit(index, &mut counting)?;
                    drain_and_check(&mut counting, declared, index)?;
                }
                ordinal += 1;
            }
            if seen.iter().any(|seen| !seen) {
                return Err(ArchiveError::CorruptEntry { index: 0 });
            }
            Ok(())
        })
    }
}

fn parse(
    reader: &mut dyn Read,
    limits: &ZipLimits,
) -> Result<(Vec<ZipEntry>, HashMap<String, usize>), ArchiveError> {
    let mut archive = tar::Archive::new(reader);
    let mut names = Vec::new();
    let mut files = Vec::new();
    let mut total = 0u64;
    let mut metadata = 0u64;
    let mut ordinal = 0usize;
    for entry in archive
        .entries()
        .map_err(|error| tar_error(error, ordinal))?
    {
        let entry = entry.map_err(|error| tar_error(error, ordinal))?;
        let kind = entry.header().entry_type();
        if kind == EntryType::XGlobalHeader {
            continue;
        }
        let raw = entry.path_bytes().as_ref().to_vec();
        let spelling = normalize_tar_name(&raw, ordinal)?;
        let (spelling, is_dir) = match kind {
            EntryType::Directory => (spelling, true),
            EntryType::Regular => (spelling, false),
            _ => return Err(ArchiveError::UnsupportedEntry { index: ordinal }),
        };
        if is_dir && spelling.is_empty() {
            continue;
        }
        let path = RelativePath::parse(&spelling)
            .map_err(|_| ArchiveError::UnsafeName { index: ordinal })?;
        let mut raw_norm = spelling.as_bytes().to_vec();
        if is_dir {
            raw_norm.push(b'/');
        }
        metadata =
            metadata
                .checked_add(512 + raw.len() as u64)
                .ok_or(ArchiveError::LimitExceeded {
                    kind: LimitKind::DirectoryBytes,
                })?;
        if metadata > limits.max_directory_bytes {
            return Err(ArchiveError::LimitExceeded {
                kind: LimitKind::DirectoryBytes,
            });
        }
        names.push(PendingName {
            index: ordinal,
            raw: raw_norm,
            spelling: spelling.clone(),
            is_dir,
        });
        if !is_dir {
            // PAX can override the ustar size; the entry's size is the value
            // the stream will actually produce.
            let len = entry.size();
            if len > limits.max_file_bytes {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::FileBytes,
                });
            }
            total = total.checked_add(len).ok_or(ArchiveError::LimitExceeded {
                kind: LimitKind::TotalBytes,
            })?;
            if total > limits.max_total_bytes {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::TotalBytes,
                });
            }
            if names.len() > limits.max_entries {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::Entries,
                });
            }
            files.push(ZipEntry {
                path,
                uncompressed_len: len,
            });
        }
        ordinal += 1;
    }
    validate_duplicate_names(&names)?;
    validate_conflicts(&names)?;
    let mut by_name = HashMap::with_capacity(files.len());
    for (index, entry) in files.iter().enumerate() {
        by_name.insert(entry.path.as_str().to_owned(), index);
    }
    Ok((files, by_name))
}

fn normalize_entry_name(raw: &[u8], index: usize) -> Result<String, ArchiveError> {
    normalize_tar_name(raw, index)
}

/// TAR tools commonly root an archive at `.` (`tar -cf mod.tar .`), spelling
/// entries `./Data/...`. Strip repeated leading `./` components before the
/// portable path rules; the rest of the name is unchanged.
fn normalize_tar_name(raw: &[u8], index: usize) -> Result<String, ArchiveError> {
    let name = std::str::from_utf8(raw).map_err(|_| ArchiveError::UnsafeName { index })?;
    let mut name = normalize_separators(name.trim_end_matches('/'));
    if name.starts_with("./") {
        // One slice pass; re-copying the suffix per prefix is quadratic on a
        // crafted long name.
        name = name.trim_start_matches("./").to_owned();
    }
    if name == "." {
        name.clear();
    }
    Ok(name)
}

pub(crate) fn with_decoder<T>(
    source: &mut dyn Read,
    kind: TarKind,
    operation: impl FnOnce(&mut dyn Read) -> Result<T, ArchiveError>,
) -> Result<T, ArchiveError> {
    match kind {
        TarKind::Plain => operation(source),
        TarKind::Gzip => {
            let mut decoder = MultiGzDecoder::new(source);
            operation(&mut decoder)
        }
        TarKind::Bzip2 => {
            let mut decoder = MultiBzDecoder::new(source);
            operation(&mut decoder)
        }
        TarKind::Xz => {
            let mut decoder = XzReader::new_mem_limit(source, true, SEVENZ_MEMORY_LIMIT_KB as u32);
            operation(&mut decoder)
        }
    }
}

/// Verify the first decoded 512-byte block as a TAR header. An all-zero block
/// is the empty archive terminator.
pub(crate) fn verify_header(reader: &mut dyn Read) -> Result<bool, ArchiveError> {
    let mut block = [0u8; 512];
    match reader.read_exact(&mut block) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
        Err(_) => return Err(ArchiveError::Io),
    }
    if block.iter().all(|byte| *byte == 0) {
        return Ok(true);
    }
    Ok(checksum_matches(&block))
}

fn checksum_matches(block: &[u8]) -> bool {
    let Some(stored) = parse_octal(&block[148..156]) else {
        return false;
    };
    let mut unsigned = 0u64;
    let mut signed = 0i64;
    for (offset, byte) in block.iter().enumerate() {
        let value = if (148..156).contains(&offset) {
            b' '
        } else {
            *byte
        };
        unsigned += u64::from(value);
        signed += i64::from(value as i8);
    }
    stored == unsigned || Some(stored) == u64::try_from(signed).ok()
}

fn parse_octal(field: &[u8]) -> Option<u64> {
    let start = field.iter().position(|byte| *byte != b' ' && *byte != 0)?;
    let end = field.iter().rposition(|byte| *byte != b' ' && *byte != 0)? + 1;
    let digits = &field[start..end];
    if digits.is_empty() || digits.iter().any(|byte| !(b'0'..=b'7').contains(byte)) {
        return None;
    }
    u64::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok()
}

pub(crate) fn detect_kind(prefix: &[u8]) -> Option<TarKind> {
    if prefix.starts_with(&[0x1f, 0x8b]) {
        Some(TarKind::Gzip)
    } else if prefix.starts_with(b"BZh") {
        Some(TarKind::Bzip2)
    } else if prefix.starts_with(&[0xfd, b'7', b'z', b'X', b'Z', 0x00]) {
        Some(TarKind::Xz)
    } else {
        None
    }
}

pub(crate) fn compressed_is_tar<R: Read + Seek>(
    source: &mut R,
    kind: TarKind,
) -> Result<bool, ArchiveError> {
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;
    let verified = with_decoder(source, kind, |reader| verify_header(reader))?;
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;
    Ok(verified)
}

pub(crate) fn plain_is_tar<R: Read + Seek>(source: &mut R) -> Result<bool, ArchiveError> {
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;
    let verified = verify_header(source)?;
    source
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;
    Ok(verified)
}
