//! 7z admission, decoder preflight and a single ordered stream pass.

use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};

use lzma_rust2::{lzma_get_memory_usage_by_props, lzma2_get_memory_usage};
use marduk_core::import::{ArchiveError, LimitKind};
use marduk_core::targets::RelativePath;
use sevenz_rust2::{ArchiveReader, EncoderMethod, EntryDecision, Error, Password};

use crate::names::{
    NamedEntry, normalize_separators, validate_conflicts, validate_duplicate_names,
};
use crate::{CountingReader, SEVENZ_MEMORY_LIMIT_KB, ZipEntry, ZipLimits, drain_and_check};

pub(crate) struct SevenZState<R: Read + Seek> {
    reader: ArchiveReader<R>,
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

pub(crate) fn admit<R: Read + Seek>(
    mut input: R,
    limits: &ZipLimits,
) -> Result<(SevenZState<R>, Vec<ZipEntry>), ArchiveError> {
    // The start header names the next-header size before the decoder allocates
    // it. Apply the 16 MiB metadata bound the other containers use; the 256 MiB
    // ceiling below is for decoder dictionaries, not header bytes.
    let mut start = [0u8; 32];
    input
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;
    input
        .read_exact(&mut start)
        .map_err(|_| ArchiveError::InvalidContainer)?;
    let next_header_size = u64::from_le_bytes([
        start[20], start[21], start[22], start[23], start[24], start[25], start[26], start[27],
    ]);
    if next_header_size > limits.max_directory_bytes {
        return Err(ArchiveError::LimitExceeded {
            kind: LimitKind::DirectoryBytes,
        });
    }
    input
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;

    let reader =
        ArchiveReader::new_with_memory_limit(input, Password::empty(), SEVENZ_MEMORY_LIMIT_KB)
            .map_err(admission_error)?;
    let archive = reader.archive();
    if archive.files.len() > limits.max_entries {
        return Err(ArchiveError::LimitExceeded {
            kind: LimitKind::Entries,
        });
    }

    let mut names = Vec::with_capacity(archive.files.len());
    let mut entries = Vec::new();
    let mut total = 0u64;
    let mut metadata = 0u64;
    for (index, file) in archive.files.iter().enumerate() {
        let admitted_index = entries.len();
        if file.is_anti_item || (file.is_directory && file.has_stream) {
            return Err(ArchiveError::UnsupportedEntry {
                index: admitted_index,
            });
        }
        if file.has_windows_attributes {
            let unix_type = (file.windows_attributes >> 16) & 0o170000;
            let reparse = file.windows_attributes & 0x400 != 0;
            let has_stream = file.has_stream;
            if reparse
                || !matches!(unix_type, 0 | 0o100000 | 0o040000)
                || (unix_type == 0o040000 && has_stream)
                || (unix_type == 0o100000 && file.is_directory)
            {
                return Err(ArchiveError::UnsupportedEntry {
                    index: admitted_index,
                });
            }
        }
        let spelling = normalize_separators(file.name.trim_end_matches('/'));
        if spelling.is_empty() {
            return Err(ArchiveError::UnsafeName { index });
        }
        let path =
            RelativePath::parse(&spelling).map_err(|_| ArchiveError::UnsafeName { index })?;
        let mut raw = spelling.as_bytes().to_vec();
        if file.is_directory {
            raw.push(b'/');
        }
        metadata = metadata
            .checked_add(raw.len() as u64)
            .ok_or(ArchiveError::LimitExceeded {
                kind: LimitKind::DirectoryBytes,
            })?;
        if metadata > limits.max_directory_bytes {
            return Err(ArchiveError::LimitExceeded {
                kind: LimitKind::DirectoryBytes,
            });
        }
        names.push(PendingName {
            index,
            raw,
            spelling,
            is_dir: file.is_directory,
        });
        if !file.is_directory {
            if file.size > limits.max_file_bytes {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::FileBytes,
                });
            }
            total = total
                .checked_add(file.size)
                .ok_or(ArchiveError::LimitExceeded {
                    kind: LimitKind::TotalBytes,
                })?;
            if total > limits.max_total_bytes {
                return Err(ArchiveError::LimitExceeded {
                    kind: LimitKind::TotalBytes,
                });
            }
            entries.push(ZipEntry {
                path,
                uncompressed_len: file.size,
            });
        }
    }
    validate_duplicate_names(&names)?;
    validate_conflicts(&names)?;
    preflight(archive)?;

    let by_name = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.path.as_str().to_owned(), index))
        .collect();
    Ok((SevenZState { reader, by_name }, entries))
}

/// Reject every coder the pinned decoder cannot run and every LZMA/LZMA2
/// dictionary over the staging ceiling before any payload byte is written.
fn preflight(archive: &sevenz_rust2::Archive) -> Result<(), ArchiveError> {
    for (block_index, block) in archive.blocks.iter().enumerate() {
        // Report the block's first file in admitted order (directories are
        // metadata and do not occupy an admitted index).
        let first_file = archive
            .stream_map
            .file_block_index
            .iter()
            .enumerate()
            .find_map(|(file, block)| (*block == Some(block_index)).then_some(file))
            .unwrap_or(0);
        let index = archive.files[..first_file]
            .iter()
            .filter(|file| !file.is_directory)
            .count();
        for coder in &block.coders {
            let id = coder.encoder_method_id();
            match id {
                EncoderMethod::ID_COPY
                | EncoderMethod::ID_BCJ_X86
                | EncoderMethod::ID_BCJ_PPC
                | EncoderMethod::ID_BCJ_IA64
                | EncoderMethod::ID_BCJ_ARM
                | EncoderMethod::ID_BCJ_ARM64
                | EncoderMethod::ID_BCJ_ARM_THUMB
                | EncoderMethod::ID_BCJ_SPARC
                | EncoderMethod::ID_BCJ_RISCV
                | EncoderMethod::ID_BCJ2
                | EncoderMethod::ID_DELTA => {}
                EncoderMethod::ID_LZMA => {
                    let properties = coder.properties();
                    if properties.len() < 5 {
                        return Err(ArchiveError::InvalidContainer);
                    }
                    let dictionary = u32::from_le_bytes([
                        properties[1],
                        properties[2],
                        properties[3],
                        properties[4],
                    ]);
                    let memory = lzma_get_memory_usage_by_props(dictionary, properties[0])
                        .map_err(|_| ArchiveError::InvalidContainer)?;
                    if memory as usize > SEVENZ_MEMORY_LIMIT_KB {
                        return Err(ArchiveError::LimitExceeded {
                            kind: LimitKind::DecoderMemory,
                        });
                    }
                }
                EncoderMethod::ID_LZMA2 => {
                    let Some(property) = coder.properties().first().copied() else {
                        return Err(ArchiveError::InvalidContainer);
                    };
                    if property > 40 {
                        return Err(ArchiveError::InvalidContainer);
                    }
                    let dictionary = if property == 40 {
                        u32::MAX
                    } else {
                        (2 | (u32::from(property) & 1)) << (u32::from(property) / 2 + 11)
                    };
                    let memory = lzma2_get_memory_usage(dictionary);
                    if memory as usize > SEVENZ_MEMORY_LIMIT_KB {
                        return Err(ArchiveError::LimitExceeded {
                            kind: LimitKind::DecoderMemory,
                        });
                    }
                }
                _ => return Err(ArchiveError::UnsupportedEntry { index }),
            }
        }
    }
    Ok(())
}

impl<R: Read + Seek> SevenZState<R> {
    /// Stream exactly one admitted member. Unrelated entries are skipped, not
    /// published to the caller.
    ///
    /// Non-solid archives give every member its own block, so an unrelated
    /// block is abandoned without decoding or validating it. A solid archive
    /// must decode the entries before the selected one, so only iteration after
    /// the selected member stops.
    pub(crate) fn copy_entry(
        &mut self,
        entries: &[ZipEntry],
        index: usize,
        out: &mut impl io::Write,
    ) -> Result<u64, ArchiveError> {
        let declared = entries
            .get(index)
            .ok_or(ArchiveError::MissingEntry { index })?
            .uncompressed_len;
        let name = self
            .by_name
            .iter()
            .find(|(_, value)| **value == index)
            .map(|(name, _)| name.clone())
            .ok_or(ArchiveError::MissingEntry { index })?;
        let solid = self.reader.archive().is_solid;
        let mut captured = None;
        let result = self.reader.for_each_entries_with_decision(|entry, reader| {
            if entry.is_directory {
                return Ok(EntryDecision::Continue);
            }
            if normalize_separators(entry.name.trim_end_matches('/')) != name {
                return Ok(if solid {
                    EntryDecision::Continue
                } else {
                    EntryDecision::SkipBlock
                });
            }
            if !entry.has_stream {
                if declared != 0 {
                    captured = Some(ArchiveError::CorruptEntry { index });
                    return Err(stop());
                }
                return Ok(EntryDecision::Stop);
            }
            let mut counting = CountingReader::new(reader);
            if io::copy(&mut counting, out).is_err() {
                captured = Some(ArchiveError::Io);
                return Err(stop());
            }
            if let Err(error) = drain_and_check(&mut counting, declared, index) {
                captured = Some(error);
                return Err(stop());
            }
            Ok(EntryDecision::Stop)
        });
        if let Some(error) = captured {
            return Err(error);
        }
        result.map_err(|error| stream_error(error, index))?;
        Ok(declared)
    }

    pub(crate) fn stream_entries<F>(
        &mut self,
        entries: &[ZipEntry],
        mut visit: F,
    ) -> Result<(), ArchiveError>
    where
        F: FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    {
        let SevenZState { reader, by_name } = self;
        let mut seen = vec![false; entries.len()];
        let mut captured = None;
        let mut current = 0usize;
        let result = reader.for_each_entries(|entry, reader| {
            if entry.is_directory {
                return Ok(true);
            }
            let name = normalize_separators(entry.name.trim_end_matches('/'));
            let Some(&index) = by_name.get(&name) else {
                captured = Some(ArchiveError::CorruptEntry { index: current });
                return Err(stop());
            };
            current = index;
            if seen[index] {
                captured = Some(ArchiveError::DuplicateRawName);
                return Err(stop());
            }
            seen[index] = true;
            let declared = entries[index].uncompressed_len;
            if !entry.has_stream {
                // 7z may omit a stream for a zero-length file. The admitted
                // entry still receives a visitor so an empty payload file is
                // published, exactly like an empty ZIP/TAR member.
                if declared != 0 {
                    captured = Some(ArchiveError::CorruptEntry { index });
                    return Err(stop());
                }
                if let Err(error) = visit(index, &mut io::empty()) {
                    captured = Some(error);
                    return Err(stop());
                }
                return Ok(true);
            }
            let mut counting = CountingReader::new(reader);
            if let Err(error) = visit(index, &mut counting) {
                captured = Some(error);
                return Err(stop());
            }
            if let Err(error) = drain_and_check(&mut counting, declared, index) {
                captured = Some(error);
                return Err(stop());
            }
            Ok(true)
        });
        if let Some(error) = captured {
            return Err(error);
        }
        result.map_err(|error| stream_error(error, current))?;
        if seen.iter().any(|seen| !seen) {
            return Err(ArchiveError::CorruptEntry { index: 0 });
        }
        Ok(())
    }
}

fn stop() -> Error {
    Error::from(io::Error::other("entry refused"))
}

fn admission_error(error: Error) -> ArchiveError {
    match error {
        Error::MaxMemLimited { .. } => ArchiveError::LimitExceeded {
            kind: LimitKind::DecoderMemory,
        },
        Error::Io(inner, _) if inner.kind() == io::ErrorKind::UnexpectedEof => {
            ArchiveError::InvalidContainer
        }
        Error::Io(..) => ArchiveError::Io,
        Error::UnsupportedVersion { .. }
        | Error::Unsupported(_)
        | Error::UnsupportedCompressionMethod(_)
        | Error::ExternalUnsupported => ArchiveError::UnsupportedContainer,
        _ => ArchiveError::InvalidContainer,
    }
}

fn stream_error(error: Error, index: usize) -> ArchiveError {
    match error {
        Error::MaxMemLimited { .. } => ArchiveError::LimitExceeded {
            kind: LimitKind::DecoderMemory,
        },
        Error::Io(inner, _) => match inner.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => {
                ArchiveError::CorruptEntry { index }
            }
            _ => ArchiveError::Io,
        },
        Error::Unsupported(_) | Error::UnsupportedCompressionMethod(_) => {
            ArchiveError::UnsupportedEntry { index }
        }
        _ => ArchiveError::CorruptEntry { index },
    }
}
