//! Game-native archive indexes, separate from mod package admission.

mod ba2;
mod bsa;

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Take, Write};

use flate2::{Decompress, FlushDecompress, Status};
use marduk_core::targets::RelativePath;

use crate::names::{NamedEntry, normalize_separators, validate_conflicts};
use crate::{ArchiveError, LimitKind, ZipLimits, limit, read_prefix};

pub type ArchiveLimits = ZipLimits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameArchiveFormat {
    Bsa { version: u32 },
    Ba2General { version: u32 },
    Ba2Texture { version: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameArchiveError {
    Archive(ArchiveError),
    UnsupportedVersion { format: GameArchiveFormat },
    InvalidExtent { index: usize },
}

impl From<ArchiveError> for GameArchiveError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}

#[derive(Debug)]
pub struct GameArchiveEntry {
    pub path: RelativePath,
    pub uncompressed_len: u64,
}

struct GameArchiveName<'a> {
    index: usize,
    name: &'a str,
}

impl NamedEntry for GameArchiveName<'_> {
    fn entry_index(&self) -> usize {
        self.index
    }

    fn entry_raw_name(&self) -> &[u8] {
        self.name.as_bytes()
    }

    fn entry_spelling(&self) -> &str {
        self.name
    }

    fn entry_is_dir(&self) -> bool {
        false
    }
}

#[derive(Debug)]
pub struct GameArchiveIndex {
    format: GameArchiveFormat,
    entries: Vec<GameArchiveEntry>,
    sources: Vec<EntrySource>,
}

pub fn index_game_archive(
    mut input: impl Read + Seek,
    limits: ArchiveLimits,
) -> Result<GameArchiveIndex, GameArchiveError> {
    let len = input.seek(SeekFrom::End(0)).map_err(|_| ArchiveError::Io)?;
    check_limit(len, limits.max_archive_bytes, LimitKind::ArchiveBytes)?;
    seek(&mut input, 0)?;
    let mut magic = [0; 4];
    if read_prefix(&mut input, &mut magic)? != 4 {
        return Err(ArchiveError::UnsupportedContainer.into());
    }
    match &magic {
        b"BSA\0" => bsa::index(&mut input, len, limits),
        b"BTDX" => ba2::index(&mut input, len, limits),
        _ => Err(ArchiveError::UnsupportedContainer.into()),
    }
}

impl GameArchiveIndex {
    fn new(
        format: GameArchiveFormat,
        members: impl IntoIterator<Item = (RelativePath, EntrySource)>,
        limits: ArchiveLimits,
    ) -> Result<Self, GameArchiveError> {
        let mut entries = Vec::new();
        let mut sources = Vec::new();
        let mut total = 0u64;
        for (path, source) in members {
            let len = source.expanded_len();
            check_limit(len, limits.max_file_bytes, LimitKind::FileBytes)?;
            total = total
                .checked_add(len)
                .ok_or_else(|| limit(LimitKind::TotalBytes))?;
            check_limit(total, limits.max_total_bytes, LimitKind::TotalBytes)?;
            entries.push(GameArchiveEntry {
                path,
                uncompressed_len: len,
            });
            sources.push(source);
        }
        let mut names = HashMap::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            if let Some(first) = names.insert(entry.path.as_str(), index) {
                return Err(ArchiveError::ConflictingNames {
                    first,
                    second: index,
                }
                .into());
            }
        }
        // The folded map above catches case-folded exact duplicates; the shared rule
        // adds file/directory overlap such as `a` versus `a/b`.
        let views = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| GameArchiveName {
                index,
                name: entry.path.as_str(),
            })
            .collect::<Vec<_>>();
        validate_conflicts(&views)?;
        Ok(Self {
            format,
            entries,
            sources,
        })
    }

    pub fn format(&self) -> GameArchiveFormat {
        self.format
    }

    pub fn entries(&self) -> &[GameArchiveEntry] {
        &self.entries
    }

    /// Stream one member from the same unchanged source used to build this index.
    /// On failure the destination may contain partial output.
    pub fn copy_entry(
        &self,
        input: &mut (impl Read + Seek),
        index: usize,
        out: &mut impl Write,
    ) -> Result<u64, GameArchiveError> {
        match self
            .sources
            .get(index)
            .ok_or(ArchiveError::MissingEntry { index })?
        {
            EntrySource::Single(segment) => segment.copy(input, index, out)?,
            EntrySource::Texture { header, chunks } => {
                out.write_all(header.as_ref())
                    .map_err(|_| ArchiveError::Io)?;
                for chunk in chunks {
                    chunk.copy(input, index, out)?;
                }
            }
        }
        Ok(self.entries[index].uncompressed_len)
    }
}

const DDS_HEADER_LEN: usize = 148;

#[derive(Debug)]
enum EntrySource {
    Single(Segment),
    Texture {
        header: Box<[u8; DDS_HEADER_LEN]>,
        chunks: Vec<Segment>,
    },
}

impl EntrySource {
    fn expanded_len(&self) -> u64 {
        match self {
            Self::Single(segment) => segment.expanded,
            Self::Texture { chunks, .. } => {
                DDS_HEADER_LEN as u64 + chunks.iter().map(|chunk| chunk.expanded).sum::<u64>()
            }
        }
    }
}

#[derive(Debug)]
struct Segment {
    offset: u64,
    stored: u64,
    expanded: u64,
    codec: Codec,
}

#[derive(Debug)]
enum Codec {
    Stored,
    Zlib,
    Lz4,
}

impl Segment {
    fn end(&self, len: u64, index: usize) -> Result<u64, GameArchiveError> {
        self.offset
            .checked_add(self.stored)
            .filter(|&end| end <= len)
            .ok_or(GameArchiveError::InvalidExtent { index })
    }

    fn copy(
        &self,
        input: &mut (impl Read + Seek),
        index: usize,
        out: &mut impl Write,
    ) -> Result<(), GameArchiveError> {
        seek(input, self.offset)?;
        let mut packed = input.take(self.stored);
        let corrupt = ArchiveError::CorruptEntry { index };
        match self.codec {
            Codec::Stored => copy_exact(&mut packed, self.expanded, out, index, |error| {
                payload_error(error, index)
            })?,
            Codec::Zlib => copy_zlib(packed, self.expanded, out, index)?,
            Codec::Lz4 => {
                let mut magic = [0; 4];
                packed
                    .read_exact(&mut magic)
                    .map_err(|error| payload_error(error, index))?;
                if magic != [0x04, 0x22, 0x4d, 0x18] {
                    return Err(corrupt.into());
                }
                let mut frame = lz4::Decoder::new(magic.as_slice().chain(&mut packed))
                    .map_err(|error| frame_error(error, index))?;
                copy_exact(&mut frame, self.expanded, out, index, |error| {
                    frame_error(error, index)
                })?;
                // The reader can return EOF for a truncated frame; finish checks completion.
                let (_, end) = frame.finish();
                if end.is_err() || packed.limit() != 0 {
                    return Err(corrupt.into());
                }
            }
        }
        Ok(())
    }
}

const COPY_BUFFER_LEN: usize = 16 * 1024;

fn copy_exact(
    input: &mut impl Read,
    mut remaining: u64,
    out: &mut impl Write,
    index: usize,
    read_error: impl Fn(io::Error) -> ArchiveError,
) -> Result<(), ArchiveError> {
    let mut buffer = [0; COPY_BUFFER_LEN];
    loop {
        // Probe one byte beyond the declared length without writing excess output.
        let cap = remaining.min((COPY_BUFFER_LEN - 1) as u64) as usize + 1;
        let count = match input.read(&mut buffer[..cap]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result.map_err(&read_error)?,
        };
        if count == 0 && remaining == 0 {
            return Ok(());
        }
        if count == 0 || count as u64 > remaining {
            return Err(ArchiveError::CorruptEntry { index });
        }
        out.write_all(&buffer[..count])
            .map_err(|_| ArchiveError::Io)?;
        remaining -= count as u64;
    }
}

fn copy_zlib(
    packed: Take<impl Read>,
    expanded: u64,
    out: &mut impl Write,
    index: usize,
) -> Result<(), ArchiveError> {
    let stored = packed.limit();
    let mut packed = BufReader::with_capacity(COPY_BUFFER_LEN, packed);
    let mut decoder = Decompress::new(true);
    let mut buffer = [0; COPY_BUFFER_LEN];
    let corrupt = ArchiveError::CorruptEntry { index };
    loop {
        let bytes = match packed.fill_buf() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result.map_err(|error| payload_error(error, index))?,
        };
        let (before_in, before_out) = (decoder.total_in(), decoder.total_out());
        let cap = (expanded - before_out).min((COPY_BUFFER_LEN - 1) as u64) as usize + 1;
        let status = decoder
            .decompress(bytes, &mut buffer[..cap], FlushDecompress::None)
            .map_err(|_| corrupt.clone())?;
        let consumed = (decoder.total_in() - before_in) as usize;
        let produced = (decoder.total_out() - before_out) as usize;
        if decoder.total_out() > expanded {
            return Err(corrupt);
        }
        packed.consume(consumed);
        out.write_all(&buffer[..produced])
            .map_err(|_| ArchiveError::Io)?;
        if status == Status::StreamEnd {
            return if decoder.total_in() == stored && decoder.total_out() == expanded {
                Ok(())
            } else {
                Err(corrupt)
            };
        }
        if consumed == 0 && produced == 0 {
            return Err(corrupt);
        }
    }
}

fn frame_error(error: io::Error, index: usize) -> ArchiveError {
    match error.kind() {
        io::ErrorKind::InvalidData | io::ErrorKind::Other => ArchiveError::CorruptEntry { index },
        _ => ArchiveError::Io,
    }
}

fn payload_error(error: io::Error, index: usize) -> ArchiveError {
    match error.kind() {
        io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => {
            ArchiveError::CorruptEntry { index }
        }
        _ => ArchiveError::Io,
    }
}

fn check_limit(value: u64, max: u64, kind: LimitKind) -> Result<(), ArchiveError> {
    if value > max {
        Err(limit(kind))
    } else {
        Ok(())
    }
}

fn canonical_name(name: &[u8], index: usize) -> Result<RelativePath, ArchiveError> {
    let name = std::str::from_utf8(name).map_err(|_| ArchiveError::UnsafeName { index })?;
    let mut name = normalize_separators(name);
    name.make_ascii_lowercase();
    RelativePath::parse(&name).map_err(|_| ArchiveError::UnsafeName { index })
}

fn seek(input: &mut impl Seek, offset: u64) -> Result<(), ArchiveError> {
    input
        .seek(SeekFrom::Start(offset))
        .map(|_| ())
        .map_err(|_| ArchiveError::Io)
}

fn read_array<const N: usize>(input: &mut impl Read) -> Result<[u8; N], ArchiveError> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).map_err(metadata_error)?;
    Ok(bytes)
}

fn metadata_error(error: io::Error) -> ArchiveError {
    match error.kind() {
        io::ErrorKind::UnexpectedEof => ArchiveError::InvalidContainer,
        _ => ArchiveError::Io,
    }
}

fn le16(bytes: &[u8]) -> u16 {
    u16::from_le_bytes(bytes[..2].try_into().unwrap())
}

fn le32(bytes: &[u8]) -> u32 {
    u32::from_le_bytes(bytes[..4].try_into().unwrap())
}

fn le64(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}
