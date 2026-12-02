//! Pure RE Engine PAK v2/v4 header, entry-table, and Murmur3-32 path hash codec.

use std::collections::HashSet;
use std::fmt;
use std::io::{Read, Seek, SeekFrom};

pub const PAK_MAGIC: u32 = 0x414B_504B; // "KPKA"
pub const PAK_HEADER_SIZE: usize = 16;
pub const ENTRY_SIZE_V2: usize = 24;
pub const ENTRY_SIZE_V4: usize = 48;
pub const HASH_OFFSET_V2: usize = 16;
pub const HASH_OFFSET_V4: usize = 0;

/// Upper bound on entry count before allocating an entry table buffer.
pub const MAX_ENTRY_COUNT: u32 = 4_000_000;

const MURMUR_SEED: u32 = 0xFFFF_FFFF;
const MURMUR_C1: u32 = 0xCC9E_2D51;
const MURMUR_C2: u32 = 0x1B87_3593;

/// Murmur3-32 hash matching RE Engine's path hash (`seed = 0xFFFFFFFF`).
pub fn murmur3_32(data: &[u8], seed: u32) -> u32 {
    let mut h1 = seed;
    let chunks = data.chunks_exact(4);
    let tail = chunks.remainder();

    for chunk in chunks {
        let mut k1 = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        k1 = k1
            .wrapping_mul(MURMUR_C1)
            .rotate_left(15)
            .wrapping_mul(MURMUR_C2);
        h1 ^= k1;
        h1 = h1.rotate_left(13).wrapping_mul(5).wrapping_add(0xE654_6B64);
    }

    if !tail.is_empty() {
        let mut k1 = 0u32;
        if tail.len() >= 3 {
            k1 ^= (tail[2] as u32) << 16;
        }
        if tail.len() >= 2 {
            k1 ^= (tail[1] as u32) << 8;
        }
        k1 ^= tail[0] as u32;
        k1 = k1
            .wrapping_mul(MURMUR_C1)
            .rotate_left(15)
            .wrapping_mul(MURMUR_C2);
        h1 ^= k1;
    }

    h1 ^= data.len() as u32;
    h1 ^= h1 >> 16;
    h1 = h1.wrapping_mul(0x85EB_CA6B);
    h1 ^= h1 >> 13;
    h1 = h1.wrapping_mul(0xC2B2_AE35);
    h1 ^= h1 >> 16;
    h1
}

fn utf16le_bytes(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 2);
    for unit in s.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Returns `(hash_lower, hash_upper)` as Murmur3-32 over UTF-16LE lowercase/uppercase paths.
pub fn hash_filepath(rel_path: &str) -> (u32, u32) {
    let lower = utf16le_bytes(&rel_path.to_lowercase());
    let upper = utf16le_bytes(&rel_path.to_uppercase());
    (
        murmur3_32(&lower, MURMUR_SEED),
        murmur3_32(&upper, MURMUR_SEED),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PakVersion {
    V2,
    V4,
}

impl PakVersion {
    pub const fn entry_size(self) -> usize {
        match self {
            Self::V2 => ENTRY_SIZE_V2,
            Self::V4 => ENTRY_SIZE_V4,
        }
    }

    pub const fn hash_offset(self) -> usize {
        match self {
            Self::V2 => HASH_OFFSET_V2,
            Self::V4 => HASH_OFFSET_V4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PakHeader {
    pub version: PakVersion,
    pub minor: u8,
    pub feature: u16,
    pub entry_count: u32,
    pub fingerprint: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PakMatch {
    pub entry_index: usize,
    pub hash_offset: u64,
    pub original_bytes: [u8; 8],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PakError {
    TruncatedHeader,
    InvalidMagic(u32),
    UnsupportedVersion(u8),
    EntryCountTooLarge(u32),
    TruncatedEntryTable { expected: usize, actual: usize },
    Io(String),
}

impl fmt::Display for PakError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader => write!(f, "PAK header smaller than {PAK_HEADER_SIZE} bytes"),
            Self::InvalidMagic(magic) => write!(f, "invalid PAK magic 0x{magic:08X}"),
            Self::UnsupportedVersion(ver) => {
                write!(f, "unsupported PAK major version {ver} (expected 2 or 4)")
            }
            Self::EntryCountTooLarge(count) => {
                write!(f, "PAK entry count {count} exceeds limit {MAX_ENTRY_COUNT}")
            }
            Self::TruncatedEntryTable { expected, actual } => {
                write!(
                    f,
                    "truncated PAK entry table: expected {expected} bytes, got {actual}"
                )
            }
            Self::Io(msg) => write!(f, "PAK I/O error: {msg}"),
        }
    }
}

impl std::error::Error for PakError {}

impl From<std::io::Error> for PakError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

pub fn parse_pak_header(header: &[u8]) -> Result<PakHeader, PakError> {
    if header.len() < PAK_HEADER_SIZE {
        return Err(PakError::TruncatedHeader);
    }
    let magic = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    if magic != PAK_MAGIC {
        return Err(PakError::InvalidMagic(magic));
    }
    let major = header[4];
    let version = match major {
        2 => PakVersion::V2,
        4 => PakVersion::V4,
        other => return Err(PakError::UnsupportedVersion(other)),
    };
    let minor = header[5];
    let feature = u16::from_le_bytes([header[6], header[7]]);
    let entry_count = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
    if entry_count > MAX_ENTRY_COUNT {
        return Err(PakError::EntryCountTooLarge(entry_count));
    }
    let fingerprint = u32::from_le_bytes([header[12], header[13], header[14], header[15]]);

    Ok(PakHeader {
        version,
        minor,
        feature,
        entry_count,
        fingerprint,
    })
}

fn scan_entry_table(
    table: &[u8],
    header: PakHeader,
    target_hashes: &[(u32, u32)],
) -> Vec<PakMatch> {
    let targets: HashSet<(u32, u32)> = target_hashes
        .iter()
        .copied()
        .filter(|&(hl, hu)| hl != 0 || hu != 0)
        .collect();
    if targets.is_empty() || header.entry_count == 0 {
        return Vec::new();
    }

    let entry_size = header.version.entry_size();
    let hash_off = header.version.hash_offset();
    let count = header.entry_count as usize;
    let mut matches = Vec::new();

    for entry_index in 0..count {
        let hash_start = entry_index * entry_size + hash_off;
        let slice = &table[hash_start..hash_start + 8];
        let hl = u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]);
        let hu = u32::from_le_bytes([slice[4], slice[5], slice[6], slice[7]]);
        if (hl == 0 && hu == 0) || !targets.contains(&(hl, hu)) {
            continue;
        }
        let mut original_bytes = [0u8; 8];
        original_bytes.copy_from_slice(slice);
        matches.push(PakMatch {
            entry_index,
            hash_offset: (PAK_HEADER_SIZE + hash_start) as u64,
            original_bytes,
        });
    }

    matches
}

/// Scans an in-memory buffer containing at least the PAK header and entry table.
pub fn scan_pak_matches(
    pak_bytes: &[u8],
    target_hashes: &[(u32, u32)],
) -> Result<Vec<PakMatch>, PakError> {
    let header = parse_pak_header(pak_bytes)?;
    let table_size = (header.entry_count as usize)
        .checked_mul(header.version.entry_size())
        .ok_or(PakError::EntryCountTooLarge(header.entry_count))?;
    let required = PAK_HEADER_SIZE
        .checked_add(table_size)
        .ok_or(PakError::EntryCountTooLarge(header.entry_count))?;

    if pak_bytes.len() < required {
        return Err(PakError::TruncatedEntryTable {
            expected: table_size,
            actual: pak_bytes.len() - PAK_HEADER_SIZE,
        });
    }

    Ok(scan_entry_table(
        &pak_bytes[PAK_HEADER_SIZE..required],
        header,
        target_hashes,
    ))
}

/// Reads only the 16-byte header and entry table from `reader`, never loading payload data.
pub fn scan_pak_matches_reader<R: Read + Seek>(
    reader: &mut R,
    target_hashes: &[(u32, u32)],
) -> Result<Vec<PakMatch>, PakError> {
    let total_len = reader.seek(SeekFrom::End(0))?;
    if total_len < PAK_HEADER_SIZE as u64 {
        return Err(PakError::TruncatedHeader);
    }

    reader.seek(SeekFrom::Start(0))?;
    let mut header_buf = [0u8; PAK_HEADER_SIZE];
    reader.read_exact(&mut header_buf)?;
    let header = parse_pak_header(&header_buf)?;

    let table_size = (header.entry_count as usize)
        .checked_mul(header.version.entry_size())
        .ok_or(PakError::EntryCountTooLarge(header.entry_count))?;
    let available = total_len - PAK_HEADER_SIZE as u64;
    if available < table_size as u64 {
        return Err(PakError::TruncatedEntryTable {
            expected: table_size,
            actual: available as usize,
        });
    }

    let mut table = vec![0u8; table_size];
    reader.read_exact(&mut table)?;
    Ok(scan_entry_table(&table, header, target_hashes))
}
