//! BA2 decoder module.

use std::io::{Read, Seek};

use super::{
    ArchiveError, ArchiveLimits, Codec, DDS_HEADER_LEN, EntrySource, GameArchiveError,
    GameArchiveFormat, GameArchiveIndex, LimitKind, Segment, canonical_name, check_limit, le16,
    le32, le64, metadata_error, read_array, seek,
};

const HEADER_LEN: u64 = 24;
const GENERAL_RECORD_LEN: u64 = 36;
const TEXTURE_RECORD_LEN: u64 = 24;
const CHUNK_RECORD_LEN: u64 = 24;
const END_MARKER: u32 = 0xbaad_f00d;
const BC1_UNORM: u8 = 71;

pub(super) fn index(
    input: &mut (impl Read + Seek),
    len: u64,
    limits: ArchiveLimits,
) -> Result<GameArchiveIndex, GameArchiveError> {
    let header = read_array::<20>(input)?;
    let version = le32(&header);
    let format = match &header[4..8] {
        b"GNRL" => GameArchiveFormat::Ba2General { version },
        b"DX10" => GameArchiveFormat::Ba2Texture { version },
        _ => return Err(ArchiveError::UnsupportedContainer.into()),
    };
    if version != 1 {
        return Err(GameArchiveError::UnsupportedVersion { format });
    }
    let count = u64::from(le32(&header[8..]));
    let names_at = le64(&header[12..]);
    let texture = matches!(format, GameArchiveFormat::Ba2Texture { .. });
    let fixed_len = if texture {
        TEXTURE_RECORD_LEN
    } else {
        GENERAL_RECORD_LEN
    };
    let mut record_len = fixed_len * count;
    check_limit(count, limits.max_entries as u64, LimitKind::Entries)?;
    check_limit(
        record_len,
        limits.max_directory_bytes,
        LimitKind::DirectoryBytes,
    )?;
    if HEADER_LEN + record_len > names_at || names_at > len {
        return Err(ArchiveError::InvalidContainer.into());
    }
    let mut sources = Vec::new();
    for index in 0..count as usize {
        let source = if texture {
            let record = read_array::<{ TEXTURE_RECORD_LEN as usize }>(input)?;
            let chunk_count = u64::from(record[13]);
            record_len += chunk_count * CHUNK_RECORD_LEN;
            check_limit(
                record_len,
                limits.max_directory_bytes,
                LimitKind::DirectoryBytes,
            )?;
            if HEADER_LEN + record_len > names_at {
                return Err(ArchiveError::InvalidContainer.into());
            }
            read_texture(input, &record, index)?
        } else {
            let record = read_array::<{ GENERAL_RECORD_LEN as usize }>(input)?;
            EntrySource::Single(segment(&record[16..], le32(&record[32..]), index)?)
        };
        sources.push(source);
    }

    seek(input, names_at)?;
    let mut names_len = 0u64;
    let mut members = Vec::new();
    let mut name = Vec::new();
    for (index, source) in sources.into_iter().enumerate() {
        if len - names_at - names_len < 2 {
            return Err(ArchiveError::InvalidContainer.into());
        }
        let size = usize::from(le16(&read_array::<2>(input)?));
        names_len += 2 + size as u64;
        check_limit(
            record_len + names_len,
            limits.max_directory_bytes,
            LimitKind::DirectoryBytes,
        )?;
        if names_len > len - names_at {
            return Err(ArchiveError::InvalidContainer.into());
        }
        name.resize(size, 0);
        input.read_exact(&mut name).map_err(metadata_error)?;
        members.push((canonical_name(&name, index)?, source));
    }
    for (index, (_, source)) in members.iter().enumerate() {
        let segments = match source {
            EntrySource::Single(segment) => std::slice::from_ref(segment),
            EntrySource::Texture { chunks, .. } => chunks.as_slice(),
        };
        for segment in segments {
            let end = segment.end(len, index)?;
            if segment.offset < HEADER_LEN + record_len
                || (segment.stored != 0 && segment.offset < names_at + names_len && end > names_at)
            {
                return Err(GameArchiveError::InvalidExtent { index });
            }
        }
    }
    GameArchiveIndex::new(format, members, limits)
}

fn segment(fields: &[u8], marker: u32, index: usize) -> Result<Segment, ArchiveError> {
    if marker != END_MARKER {
        return Err(ArchiveError::CorruptEntry { index });
    }
    let packed = u64::from(le32(&fields[8..]));
    let expanded = u64::from(le32(&fields[12..]));
    let (stored, codec) = if packed == 0 {
        (expanded, Codec::Stored)
    } else {
        (packed, Codec::Zlib)
    };
    Ok(Segment {
        offset: le64(fields),
        stored,
        expanded,
        codec,
    })
}

fn read_texture(
    input: &mut impl Read,
    record: &[u8; TEXTURE_RECORD_LEN as usize],
    index: usize,
) -> Result<EntrySource, ArchiveError> {
    let chunk_count = record[13];
    let height = u32::from(le16(&record[16..]));
    let width = u32::from(le16(&record[18..]));
    let mips = u16::from(record[20]);
    if chunk_count == 0
        || u16::from(chunk_count) > mips
        || u64::from(le16(&record[14..])) != CHUNK_RECORD_LEN
        || record[22] != 0
        || !matches!(record[23], 0 | 8)
        || record[21] != BC1_UNORM
        || !(1..=16384).contains(&width)
        || !(1..=16384).contains(&height)
        || u32::from(mips) > width.max(height).ilog2() + 1
    {
        return Err(ArchiveError::UnsupportedEntry { index });
    }
    let mip_len = |mip: u16| {
        let blocks = |dimension: u32| (dimension >> mip).max(1).div_ceil(4);
        u64::from(blocks(width)) * u64::from(blocks(height)) * 8
    };
    let mut chunks = Vec::with_capacity(usize::from(chunk_count));
    let mut next_mip = 0;
    for _ in 0..chunk_count {
        let chunk = read_array::<{ CHUNK_RECORD_LEN as usize }>(input)?;
        let start = le16(&chunk[16..]);
        let end = le16(&chunk[18..]);
        let segment = segment(&chunk, le32(&chunk[20..]), index)?;
        if start != next_mip
            || end < start
            || end >= mips
            || segment.expanded != (start..=end).map(mip_len).sum::<u64>()
        {
            return Err(ArchiveError::CorruptEntry { index });
        }
        next_mip = end + 1;
        chunks.push(segment);
    }
    if next_mip != mips {
        return Err(ArchiveError::CorruptEntry { index });
    }
    Ok(EntrySource::Texture {
        header: dds_header(width, height, mips, mip_len(0) as u32),
        chunks,
    })
}

fn dds_header(width: u32, height: u32, mips: u16, linear_size: u32) -> Box<[u8; DDS_HEADER_LEN]> {
    let mut header = Box::new([0; DDS_HEADER_LEN]);
    header[..4].copy_from_slice(b"DDS ");
    let mip_flags = if mips > 1 { 0x2_0000 } else { 0 };
    let mip_caps = if mips > 1 { 0x40_0008 } else { 0 };
    // DDS_HEADER followed by DDS_HEADER_DXT10; indices count 32-bit words after the magic.
    for (word, value) in [
        (0, 124),
        (1, 0x8_1007 | mip_flags),
        (2, height),
        (3, width),
        (4, linear_size),
        (6, u32::from(mips)),
        (18, 32),
        (19, 4),
        (20, u32::from_le_bytes(*b"DX10")),
        (26, 0x1000 | mip_caps),
        (31, u32::from(BC1_UNORM)),
        (32, 3),
        (34, 1),
    ] {
        let at = 4 + word * 4;
        header[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    header
}
