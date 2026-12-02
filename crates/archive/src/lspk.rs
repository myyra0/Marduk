//! Bounded Larian LSPK package inspection for v15, v16 and v18.
//!
//! The reader returns only the module identity and whether the package carries
//! non-meta members. It never extracts members or joins a caller path.

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use quick_xml::{Reader, XmlVersion, events::Event};

use crate::ArchiveLimits;

const MAGIC: &[u8; 4] = b"LSPK";
const ZSTD_MAGIC: &[u8; 4] = b"\x28\xb5\x2f\xfd";
const NAME_BYTES: usize = 256;
const V15_ENTRY_BYTES: usize = 296;
const V18_ENTRY_BYTES: usize = 272;
/// Zstd frames declare a window that can otherwise request a large allocation.
const MAX_ZSTD_WINDOW: u64 = 64 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LspkError {
    NotLspk,
    Truncated,
    UnsupportedVersion { version: u32 },
    LimitExceeded,
    OutOfBounds,
    UnsupportedCompression { method: u8 },
    Corrupt,
    InvalidMetadata,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspkModule {
    pub uuid: String,
    pub name: String,
    pub folder: String,
    pub author: String,
    pub version64: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LspkMetadata {
    pub version: u32,
    pub module: Option<LspkModule>,
    /// Any indexed member other than the selected `meta.lsx`.
    pub has_asset_files: bool,
}

#[derive(Clone, Debug)]
pub struct LspkInspection {
    pub metadata: LspkMetadata,
    pub entries: Vec<String>,
    pub details: LspkModuleDetails,
    pub extender_config: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default)]
pub struct LspkModuleDetails {
    pub md5: String,
    pub publish_handle: Option<u64>,
    pub adventure: bool,
    pub dependencies: Vec<String>,
}

struct Entry {
    name: String,
    offset: u64,
    stored: u64,
    expanded: u64,
    part: u32,
    method: u8,
}

/// Inspect an LSPK package from its own bytes. A `.pak` suffix is never read.
///
/// Module selection does not know a title's built-in folders; use
/// [`read_lspk_metadata_with_builtin_folders`] when it does.
pub fn read_lspk_metadata(
    input: impl Read + Seek,
    limits: ArchiveLimits,
) -> Result<LspkMetadata, LspkError> {
    Ok(read_lspk(input, limits, false, &[])?.metadata)
}

/// Inspect an LSPK package, preferring a module meta outside `builtin_folders`.
pub fn inspect_lspk(
    input: impl Read + Seek,
    limits: ArchiveLimits,
) -> Result<LspkInspection, LspkError> {
    read_lspk(input, limits, true, &[])
}

/// Read module metadata, preferring a meta outside the title's `builtin_folders`.
pub fn read_lspk_metadata_with_builtin_folders(
    input: impl Read + Seek,
    limits: ArchiveLimits,
    builtin_folders: &[&str],
) -> Result<LspkMetadata, LspkError> {
    Ok(read_lspk(input, limits, false, builtin_folders)?.metadata)
}

/// Inspect a package, preferring a module meta outside the title's
/// `builtin_folders` and refusing two authored candidates as ambiguous.
pub fn inspect_lspk_with_builtin_folders(
    input: impl Read + Seek,
    limits: ArchiveLimits,
    builtin_folders: &[&str],
) -> Result<LspkInspection, LspkError> {
    read_lspk(input, limits, true, builtin_folders)
}

fn read_lspk(
    mut input: impl Read + Seek,
    limits: ArchiveLimits,
    inspect: bool,
    builtin_folders: &[&str],
) -> Result<LspkInspection, LspkError> {
    let len = input
        .seek(SeekFrom::End(0))
        .map_err(|_| LspkError::Truncated)?;
    if len > limits.max_archive_bytes {
        return Err(LspkError::LimitExceeded);
    }
    seek(&mut input, 0)?;
    let mut magic = [0; 4];
    read_exact(&mut input, &mut magic)?;
    if &magic != MAGIC {
        return Err(LspkError::NotLspk);
    }
    let version = u32::from_le_bytes(read_array(&mut input)?);
    let header_len = match version {
        15 => 24u64,
        16 | 18 => 40u64,
        version => return Err(LspkError::UnsupportedVersion { version }),
    };
    if len < header_len {
        return Err(LspkError::Truncated);
    }

    let file_list_offset = u64::from_le_bytes(read_array(&mut input)?);
    let file_list_size = u32::from_le_bytes(read_array(&mut input)?) as u64;
    if version != 15 {
        let mut rest = [0; 20];
        read_exact(&mut input, &mut rest)?;
    }
    if file_list_offset < header_len
        || file_list_offset > len
        || file_list_size > len - file_list_offset
        || file_list_size > limits.max_directory_bytes
    {
        return Err(LspkError::OutOfBounds);
    }
    if file_list_offset
        .checked_add(8)
        .filter(|&end| end <= len)
        .is_none()
    {
        return Err(LspkError::Truncated);
    }

    seek(&mut input, file_list_offset)?;
    let count = u32::from_le_bytes(read_array(&mut input)?) as usize;
    let compressed_size = u32::from_le_bytes(read_array(&mut input)?) as u64;
    if count > limits.max_entries || compressed_size > limits.max_directory_bytes {
        return Err(LspkError::LimitExceeded);
    }
    if compressed_size > len - file_list_offset - 8 {
        return Err(LspkError::OutOfBounds);
    }

    let entry_bytes = match version {
        15 | 16 => V15_ENTRY_BYTES,
        18 => V18_ENTRY_BYTES,
        _ => unreachable!(),
    };
    let table_len = count
        .checked_mul(entry_bytes)
        .filter(|&len| len as u64 <= limits.max_directory_bytes)
        .ok_or(LspkError::LimitExceeded)?;
    let mut compressed = vec![0u8; compressed_size as usize];
    read_exact(&mut input, &mut compressed)?;
    let table = if table_len == 0 {
        Vec::new()
    } else {
        decode_lz4(&compressed, table_len as u64, limits.max_directory_bytes)?
    };
    if table.len() != table_len {
        return Err(LspkError::Corrupt);
    }

    let mut entries = Vec::with_capacity(count);
    for row in table.chunks_exact(entry_bytes) {
        entries.push(parse_entry(version, row)?);
    }
    let chosen = choose_meta(&entries, builtin_folders)?;
    let has_asset_files = entries
        .iter()
        .enumerate()
        .any(|(index, _)| Some(index) != chosen);
    let (module, details, extender_config) = match chosen {
        Some(index) => {
            let xml = read_metadata_entry(&mut input, len, &entries[index], limits)?;
            let (module, details) =
                parse_module(&xml, inspect).ok_or(LspkError::InvalidMetadata)?;
            let config_name = format!("Mods/{}/ScriptExtender/Config.json", module.folder);
            let config = if inspect {
                let mut matched = entries
                    .iter()
                    .filter(|entry| entry.name.eq_ignore_ascii_case(&config_name));
                let config = matched.next();
                if matched.next().is_some() {
                    return Err(LspkError::InvalidMetadata);
                }
                config
                    .map(|entry| read_metadata_entry(&mut input, len, entry, limits))
                    .transpose()?
            } else {
                None
            };
            (Some(module), details, config)
        }
        None => (None, LspkModuleDetails::default(), None),
    };
    Ok(LspkInspection {
        metadata: LspkMetadata {
            version,
            module,
            has_asset_files,
        },
        entries: if inspect {
            entries.into_iter().map(|entry| entry.name).collect()
        } else {
            Vec::new()
        },
        details,
        extender_config,
    })
}

fn parse_entry(version: u32, row: &[u8]) -> Result<Entry, LspkError> {
    let name = row[..NAME_BYTES]
        .iter()
        .position(|byte| *byte == 0)
        .map_or(&row[..NAME_BYTES], |end| &row[..end]);
    let name = String::from_utf8(name.to_vec()).map_err(|_| LspkError::Corrupt)?;
    let name = name.replace('\\', "/").trim_start_matches('/').to_owned();
    if name.is_empty() {
        return Err(LspkError::Corrupt);
    }
    let (offset, stored, expanded, part, method) = if version == 15 || version == 16 {
        (
            u64::from_le_bytes(read_row(row, 256)?),
            u64::from_le_bytes(read_row(row, 264)?),
            u64::from_le_bytes(read_row(row, 272)?),
            u32::from_le_bytes(read_row(row, 280)?),
            u32::from_le_bytes(read_row(row, 284)?) as u8 & 0x0f,
        )
    } else {
        let low = u32::from_le_bytes(read_row(row, 256)?) as u64;
        let high = u16::from_le_bytes(read_row(row, 260)?) as u64;
        (
            low | (high << 32),
            u32::from_le_bytes(read_row(row, 264)?) as u64,
            u32::from_le_bytes(read_row(row, 268)?) as u64,
            row[262] as u32,
            row[263] & 0x0f,
        )
    };
    Ok(Entry {
        name,
        offset,
        stored,
        expanded,
        part,
        method,
    })
}

fn read_row<const N: usize>(row: &[u8], offset: usize) -> Result<[u8; N], LspkError> {
    row.get(offset..offset + N)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(LspkError::Corrupt)
}

fn choose_meta(entries: &[Entry], builtin_folders: &[&str]) -> Result<Option<usize>, LspkError> {
    let readable = |entry: &Entry| entry.part == 0;
    let builtin = |folder: &str| {
        builtin_folders
            .iter()
            .any(|name| name.eq_ignore_ascii_case(folder))
    };

    let mut authored = Vec::new();
    let mut builtin_anchored = None;
    for (index, entry) in entries.iter().enumerate() {
        if !readable(entry) {
            continue;
        }
        let parts: Vec<&str> = entry
            .name
            .split('/')
            .filter(|part| !part.is_empty())
            .collect();
        if parts.len() != 3
            || !parts[0].eq_ignore_ascii_case("mods")
            || !parts[2].eq_ignore_ascii_case("meta.lsx")
        {
            continue;
        }
        if builtin(parts[1]) {
            builtin_anchored = builtin_anchored.or(Some(index));
        } else {
            authored.push(index);
        }
    }
    match authored.as_slice() {
        [index] => Ok(Some(*index)),
        [] => Ok(builtin_anchored.or_else(|| {
            entries.iter().position(|entry| {
                readable(entry) && entry.name.to_ascii_lowercase().ends_with("meta.lsx")
            })
        })),
        _ => Err(LspkError::InvalidMetadata),
    }
}

fn read_metadata_entry(
    input: &mut (impl Read + Seek),
    len: u64,
    entry: &Entry,
    limits: ArchiveLimits,
) -> Result<Vec<u8>, LspkError> {
    if entry.part != 0 {
        return Err(LspkError::InvalidMetadata);
    }
    entry
        .offset
        .checked_add(entry.stored)
        .filter(|&end| end <= len)
        .ok_or(LspkError::OutOfBounds)?;
    if entry.stored > limits.max_file_bytes {
        return Err(LspkError::LimitExceeded);
    }
    seek(input, entry.offset)?;
    let mut packed = vec![0u8; entry.stored as usize];
    read_exact(input, &mut packed)?;
    decode_chunk(&packed, entry.method, entry.expanded, limits)
}

/// Decode one metadata entry within `max_file_bytes`. The declared expanded
/// size is a hint: stored entries carry `0` and LZ4 hints can be inaccurate.
fn decode_chunk(
    packed: &[u8],
    method: u8,
    hint: u64,
    limits: ArchiveLimits,
) -> Result<Vec<u8>, LspkError> {
    let limit = limits.max_file_bytes;
    if method == 0 {
        return Ok(packed.to_vec());
    }
    let bytes = match method {
        1 => decode_zlib(packed, limit)?,
        2 | 3 if packed.len() >= 4 && &packed[..4] == ZSTD_MAGIC => decode_zstd(packed, limit)?,
        2 | 3 => decode_lz4(packed, hint, limit)?,
        method => return Err(LspkError::UnsupportedCompression { method }),
    };
    if bytes.is_empty() {
        return Err(LspkError::Corrupt);
    }
    if bytes.len() as u64 > limit {
        return Err(LspkError::LimitExceeded);
    }
    Ok(bytes)
}

fn decode_zlib(packed: &[u8], limit: u64) -> Result<Vec<u8>, LspkError> {
    let mut decoder = flate2::read::ZlibDecoder::new(packed);
    let mut out = Vec::new();
    decoder
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|_| LspkError::Corrupt)?;
    Ok(out)
}

fn decode_zstd(packed: &[u8], limit: u64) -> Result<Vec<u8>, LspkError> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new_with_max_window_size(
        Cursor::new(packed),
        MAX_ZSTD_WINDOW,
    )
    .map_err(|_| LspkError::Corrupt)?;
    let mut out = Vec::new();
    decoder
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut out)
        .map_err(|_| LspkError::Corrupt)?;
    Ok(out)
}

fn decode_lz4(packed: &[u8], hint: u64, limit: u64) -> Result<Vec<u8>, LspkError> {
    let limit = limit.min(usize::MAX as u64) as usize;
    let hint = usize::try_from(hint).unwrap_or(usize::MAX).min(limit);
    let first = hint.max(64 * 1024).min(limit);
    let mut size = first;
    loop {
        let mut out = vec![0u8; size];
        if let Ok(written) = lz4::block::decompress_to_buffer(packed, Some(size as i32), &mut out) {
            out.truncate(written);
            return Ok(out);
        }
        if size >= limit {
            return Err(LspkError::Corrupt);
        }
        size = size.saturating_mul(2).min(limit);
    }
}

fn parse_module(xml: &[u8], inspect: bool) -> Option<(LspkModule, LspkModuleDetails)> {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().check_end_names = true;
    let mut nodes = Vec::new();
    let mut uuid = None;
    let mut name = None;
    let mut folder = None;
    let mut author = None;
    let mut version64 = None;
    let mut details = LspkModuleDetails::default();
    loop {
        match reader.read_event().ok()? {
            Event::Start(start) if start.local_name().as_ref() == "node" => {
                nodes.push(attribute(&start, "id")?);
            }
            Event::Start(start) | Event::Empty(start)
                if start.local_name().as_ref() == "attribute" =>
            {
                let scope = nodes.last().map(String::as_str);
                let is_dependency = inspect
                    && scope == Some("ModuleShortDesc")
                    && nodes.iter().any(|node| node == "Dependencies");
                if scope != Some("ModuleInfo") && !is_dependency {
                    continue;
                }
                let id = attribute(&start, "id")?;
                let value = attribute(&start, "value")?;
                if is_dependency {
                    if id == "UUID" && !value.trim().is_empty() {
                        details.dependencies.push(value.trim().to_owned());
                    }
                    continue;
                }
                match id.as_str() {
                    "UUID" => uuid = Some(value),
                    "Name" => name = Some(value),
                    "Folder" => folder = Some(value),
                    "Author" => author = Some(value),
                    "Version64" => version64 = Some(value),
                    "Version" if version64.is_none() => version64 = Some(value),
                    "MD5" if inspect => details.md5 = value,
                    "PublishHandle" if inspect => {
                        details.publish_handle = Some(value.parse().ok()?)
                    }
                    "Type" if inspect => {
                        details.adventure = value.eq_ignore_ascii_case("Adventure")
                    }
                    _ => {}
                }
            }
            Event::End(end) if end.local_name().as_ref() == "node" => {
                nodes.pop()?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let uuid = uuid?;
    if uuid.len() != 36 {
        return None;
    }
    Some((
        LspkModule {
            uuid,
            name: name?,
            folder: folder?,
            author: author.unwrap_or_default(),
            version64: version64.and_then(|value| value.parse().ok()),
        },
        details,
    ))
}

fn attribute(start: &quick_xml::events::BytesStart<'_>, key: &str) -> Option<String> {
    for attribute in start.attributes().with_checks(false) {
        let attribute = attribute.ok()?;
        if attribute.key.as_ref() != key {
            continue;
        }
        return Some(
            attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .ok()?
                .into_owned(),
        );
    }
    None
}

fn seek(input: &mut impl Seek, offset: u64) -> Result<(), LspkError> {
    input
        .seek(SeekFrom::Start(offset))
        .map(|_| ())
        .map_err(|_| LspkError::Truncated)
}

fn read_exact(input: &mut impl Read, bytes: &mut [u8]) -> Result<(), LspkError> {
    input.read_exact(bytes).map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => LspkError::Truncated,
        _ => LspkError::Corrupt,
    })
}

fn read_array<const N: usize>(input: &mut impl Read) -> Result<[u8; N], LspkError> {
    let mut bytes = [0; N];
    read_exact(input, &mut bytes)?;
    Ok(bytes)
}
