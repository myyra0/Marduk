//! Steam `appinfo.vdf` compatibility-alias reader.
//!
//! This is an internal Linux adapter step: it reads one compatibility alias
//! from Steam's local cache and never writes. Only the fixed registry record
//! `891390` may be consulted, and only these paths inside it are inspected:
//! `appinfo/extended/compat_tools/<alias>/{appid,from_oslist,to_oslist}`.
//!
//! Format sources: the SteamDatabase/SteamAppInfo `appinfo.vdf` layout notes,
//! and SteamKit's binary KeyValue reader as the structural comparator.
//!
//! Supported layouts:
//!
//! - v41, `appcache/appinfo.vdf`: header (magic `0x07564429`, universe,
//!   string-table offset i64), entries (`appid` u32, `size` u32, `size` bytes;
//!   `appid == 0` ends the file), then the string table at the header offset
//!   (count u32, then count NUL-terminated UTF-8 strings). An entry body is a
//!   60-byte prefix (info state, last updated, PICS token, SHA-1, change
//!   number, binary SHA-1) followed by the binary VDF.
//! - v42, `appcache/appinfo/appinfo_XX.vdf` (`XX` lowercase hex shard index,
//!   shard = low byte of the MurmurHash3 finalizer of the appid): 44-byte
//!   header (magic `0x0756442A`, universe, shard index, shard count, app
//!   count, index size, string count, string-table size, data size, index
//!   CRC, header CRC), index (appid u32, data offset u32, data size u32,
//!   summary size u32, summary bytes), string table, then the data section.
//!   A data entry is a 20-byte binary SHA-1 followed by the binary VDF.
//!
//! The v42 string table region holds exactly the header's string count of
//! NUL-terminated strings, with no count prefix of its own; the header's
//! string-table size is its byte length.
//!
//! Binary VDF: a type byte, the key as a u32 string-table index, then the
//! value. `0x00` opens a nested object ended by `0x08`; `0x01` is a
//! NUL-terminated inline string; the fixed widths are 4 bytes (`0x02` int32,
//! `0x03` float32, `0x04` pointer, `0x06` color) and 8 bytes (`0x07` uint64,
//! `0x0A` int64). `0x0B` is an alternate end. A record's binary VDF is one
//! root object and ends immediately after that object's `0x08`.
//!
//! Limits: cache file 128 MiB, selected record 8 MiB, each string 1 MiB,
//! 1,048,576 strings, nesting depth 32.

use std::fs;
use std::io::Read;
use std::path::Path;

/// The fixed `appinfo` record that lists compatibility-tool aliases.
const REGISTRY_APP_ID: u32 = 891_390;

const MAGIC_V41: u32 = 0x0756_4429;
const MAGIC_V42: u32 = 0x0756_442A;
/// Steam's fixed v42 shard count; every shard header must declare it.
const SHARD_COUNT: u32 = 256;

const HEADER_V41_LEN: usize = 16;
const HEADER_V42_LEN: usize = 44;
/// v41 entry metadata: info state, last updated, PICS token, SHA-1, change
/// number, binary SHA-1.
const PREFIX_V41_LEN: usize = 60;
/// A v42 data entry starts with the binary VDF's SHA-1.
const PREFIX_V42_LEN: usize = 20;

const MAX_CACHE: u64 = 128 * 1024 * 1024;
const MAX_RECORD: usize = 8 * 1024 * 1024;
const MAX_STRING: usize = 1024 * 1024;
const MAX_STRINGS: u32 = 1024 * 1024;
const MAX_DEPTH: u32 = 32;

const TYPE_OBJECT: u8 = 0x00;
const TYPE_STRING: u8 = 0x01;
const TYPE_END: u8 = 0x08;
const TYPE_END_ALT: u8 = 0x0B;

/// Why an alias could not be read. Every case is a typed refusal; a caller
/// never falls back to another record, another shard or a guessed tool.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AppInfoError {
    /// An existing source path that had to be read failed to read.
    Io,
    /// The local data is malformed or violates the documented bounds.
    Invalid,
    /// The file's magic or version is not one this reader supports, or the
    /// file cannot carry the fixed header that identifies a supported source.
    Unsupported,
}

/// Resolve the Valve tool app id an alias declares in record `891390`.
///
/// A present `appcache/appinfo/` directory is authoritative: only its shard
/// for the registry record is read. The v41 cache is read only when that
/// directory is absent.
#[allow(dead_code)]
pub(super) fn valve_tool_app_id(
    client_root: &Path,
    alias: &str,
) -> Result<Option<u32>, AppInfoError> {
    let shard_directory = client_root.join("appcache/appinfo");
    match fs::metadata(&shard_directory) {
        Ok(metadata) if metadata.is_dir() => {
            let shard = shard_index(REGISTRY_APP_ID);
            let path = shard_directory.join(format!("appinfo_{shard:02x}.vdf"));
            let Some(bytes) = read_source(&path)? else {
                return Ok(None);
            };
            read_v42(&bytes, alias)
        }
        Ok(_) => Err(AppInfoError::Invalid),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            read_v41_source(client_root, alias)
        }
        Err(_) => Err(AppInfoError::Io),
    }
}

/// The low byte of the MurmurHash3 finalizer, as Steam shards v42 records.
fn shard_index(app_id: u32) -> u8 {
    let mut hash = app_id;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85EB_CA6B);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xC2B2_AE35);
    hash ^= hash >> 16;
    hash as u8
}

/// Read one existing source through a single open handle. Absence is
/// `Ok(None)`; a path that exists but cannot be read is `Io`; a file larger
/// than the cache limit is `Invalid`.
fn read_source(path: &Path) -> Result<Option<Vec<u8>>, AppInfoError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(AppInfoError::Io),
    };
    let length = file.metadata().map_err(|_| AppInfoError::Io)?.len();
    if length > MAX_CACHE {
        return Err(AppInfoError::Invalid);
    }
    let mut bytes = Vec::new();
    file.take(MAX_CACHE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| AppInfoError::Io)?;
    if bytes.len() as u64 > MAX_CACHE {
        return Err(AppInfoError::Invalid);
    }
    Ok(Some(bytes))
}

fn read_v41_source(client_root: &Path, alias: &str) -> Result<Option<u32>, AppInfoError> {
    let Some(bytes) = read_source(&client_root.join("appcache/appinfo.vdf"))? else {
        return Ok(None);
    };
    read_v41(&bytes, alias)
}

fn read_v41(bytes: &[u8], alias: &str) -> Result<Option<u32>, AppInfoError> {
    // The magic is four bytes: an unsupported version is refused even when the
    // rest of the header is truncated.
    if u32_at(bytes, 0)? != MAGIC_V41 {
        return Err(AppInfoError::Unsupported);
    }
    let table_offset = i64_at(bytes, 8)?;
    let table_offset = usize::try_from(table_offset).map_err(|_| AppInfoError::Invalid)?;
    if !(HEADER_V41_LEN..=bytes.len()).contains(&table_offset) {
        return Err(AppInfoError::Invalid);
    }

    // The entry scan, its terminator and every body end at the string table:
    // table bytes are never read as entries.
    let mut position = HEADER_V41_LEN;
    let mut registry: Option<&[u8]> = None;
    loop {
        if !within(table_offset, position, 4) {
            return Err(AppInfoError::Invalid);
        }
        let app_id = u32_at(bytes, position)?;
        position += 4;
        if app_id == 0 {
            break;
        }
        if !within(table_offset, position, 4) {
            return Err(AppInfoError::Invalid);
        }
        let size = u32_at(bytes, position)? as usize;
        position += 4;
        let end = position.checked_add(size).ok_or(AppInfoError::Invalid)?;
        if end > table_offset {
            return Err(AppInfoError::Invalid);
        }
        let body = bytes.get(position..end).ok_or(AppInfoError::Invalid)?;
        if app_id == REGISTRY_APP_ID {
            if registry.is_some() || !(PREFIX_V41_LEN..=MAX_RECORD).contains(&size) {
                return Err(AppInfoError::Invalid);
            }
            registry = Some(body);
        }
        position = end;
    }

    let table = bytes.get(table_offset..).ok_or(AppInfoError::Invalid)?;
    let count = u32_at(table, 0)?;
    let (strings, _) = split_strings(&table[4..], count)?;

    match registry {
        Some(body) => read_registry_vdf(&body[PREFIX_V41_LEN..], &strings, alias),
        None => Ok(None),
    }
}

fn read_v42(bytes: &[u8], alias: &str) -> Result<Option<u32>, AppInfoError> {
    // The magic is four bytes: an unsupported version is refused even when the
    // rest of the header is truncated.
    if u32_at(bytes, 0)? != MAGIC_V42 {
        return Err(AppInfoError::Unsupported);
    }
    // A v42 source is a fixed 44-byte shard header. A file too short to hold
    // one cannot be attributed to the selected shard, so it is not a supported
    // shard layout rather than a malformed one.
    if bytes.len() < HEADER_V42_LEN {
        return Err(AppInfoError::Unsupported);
    }

    if u32_at(bytes, 8)? != u32::from(shard_index(REGISTRY_APP_ID)) {
        return Err(AppInfoError::Invalid);
    }
    if u32_at(bytes, 12)? != SHARD_COUNT {
        return Err(AppInfoError::Invalid);
    }
    let app_count = u32_at(bytes, 16)? as usize;
    let index_size = u32_at(bytes, 20)? as usize;
    let string_count = u32_at(bytes, 24)?;
    let table_size = u32_at(bytes, 28)? as usize;
    let data_size = u32_at(bytes, 32)? as usize;

    let index_end = HEADER_V42_LEN
        .checked_add(index_size)
        .ok_or(AppInfoError::Invalid)?;
    let table_end = index_end
        .checked_add(table_size)
        .ok_or(AppInfoError::Invalid)?;
    let data_end = table_end
        .checked_add(data_size)
        .ok_or(AppInfoError::Invalid)?;
    if data_end > bytes.len() {
        return Err(AppInfoError::Invalid);
    }

    let table = bytes
        .get(index_end..table_end)
        .ok_or(AppInfoError::Invalid)?;
    let (strings, used) = split_strings(table, string_count)?;
    if used != table.len() {
        return Err(AppInfoError::Invalid);
    }

    let mut position = HEADER_V42_LEN;
    let mut entries = 0usize;
    let mut registry: Option<(u32, u32)> = None;
    while position < index_end {
        if !within(index_end, position, 16) {
            return Err(AppInfoError::Invalid);
        }
        let app_id = u32_at(bytes, position)?;
        let offset = u32_at(bytes, position + 4)?;
        let size = u32_at(bytes, position + 8)?;
        let summary_size = u32_at(bytes, position + 12)? as usize;
        position = position
            .checked_add(16)
            .and_then(|start| start.checked_add(summary_size))
            .ok_or(AppInfoError::Invalid)?;
        if position > index_end {
            return Err(AppInfoError::Invalid);
        }
        // Every entry's payload must stay inside the data section, whether or
        // not this reader ever parses it.
        let data_offset = offset as usize;
        let data_length = size as usize;
        if data_offset
            .checked_add(data_length)
            .is_none_or(|end| end > data_size)
        {
            return Err(AppInfoError::Invalid);
        }
        entries += 1;
        if app_id == REGISTRY_APP_ID {
            if registry.is_some() {
                return Err(AppInfoError::Invalid);
            }
            registry = Some((offset, size));
        }
    }
    if entries != app_count {
        return Err(AppInfoError::Invalid);
    }

    let Some((offset, size)) = registry else {
        return Ok(None);
    };
    let size = size as usize;
    if !(PREFIX_V42_LEN..=MAX_RECORD).contains(&size) {
        return Err(AppInfoError::Invalid);
    }
    let start = table_end
        .checked_add(offset as usize)
        .ok_or(AppInfoError::Invalid)?;
    let end = start.checked_add(size).ok_or(AppInfoError::Invalid)?;
    if end > data_end {
        return Err(AppInfoError::Invalid);
    }
    let body = bytes
        .get(start + PREFIX_V42_LEN..end)
        .ok_or(AppInfoError::Invalid)?;
    read_registry_vdf(body, &strings, alias)
}

/// Split `count` NUL-terminated UTF-8 strings from the front of `data` and
/// report how many bytes they occupied.
fn split_strings(data: &[u8], count: u32) -> Result<(Vec<&str>, usize), AppInfoError> {
    if count > MAX_STRINGS {
        return Err(AppInfoError::Invalid);
    }
    let count = count as usize;
    // Every string occupies at least its terminator, so this bounds the
    // allocation before the table is read.
    if count > data.len() {
        return Err(AppInfoError::Invalid);
    }
    let mut strings = Vec::with_capacity(count);
    let mut position = 0;
    for _ in 0..count {
        let rest = &data[position..];
        let window = &rest[..rest.len().min(MAX_STRING + 1)];
        let length = window
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(AppInfoError::Invalid)?;
        strings.push(std::str::from_utf8(&rest[..length]).map_err(|_| AppInfoError::Invalid)?);
        position += length + 1;
    }
    Ok((strings, position))
}

fn parse_app_id(text: &str) -> Result<u32, AppInfoError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AppInfoError::Invalid);
    }
    let value: u32 = text.parse().map_err(|_| AppInfoError::Invalid)?;
    if value == 0 {
        return Err(AppInfoError::Invalid);
    }
    Ok(value)
}

/// The inspected fields of the queried alias's declaration object.
#[derive(Default)]
struct Declaration<'a> {
    app_id: Option<u32>,
    from: Option<&'a str>,
    to: Option<&'a str>,
}

struct Search<'a> {
    alias: &'a str,
    found: bool,
    saw_extended: bool,
    saw_compat_tools: bool,
    declaration: Declaration<'a>,
}

/// Which object of the record's `appinfo` tree is being parsed.
#[derive(Clone, Copy)]
enum Stage {
    Appinfo,
    Extended,
    CompatTools,
    Declaration,
    Other,
}

struct Vdf<'a> {
    data: &'a [u8],
    position: usize,
    strings: &'a [&'a str],
}

impl<'a> Vdf<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], AppInfoError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(AppInfoError::Invalid)?;
        let slice = self
            .data
            .get(self.position..end)
            .ok_or(AppInfoError::Invalid)?;
        self.position = end;
        Ok(slice)
    }

    fn u8(&mut self) -> Result<u8, AppInfoError> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, AppInfoError> {
        let raw = self.take(4)?;
        Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    fn key(&mut self) -> Result<&'a str, AppInfoError> {
        let index = self.u32()? as usize;
        self.strings
            .get(index)
            .copied()
            .ok_or(AppInfoError::Invalid)
    }

    fn text(&mut self) -> Result<&'a str, AppInfoError> {
        let rest = &self.data[self.position..];
        let window = &rest[..rest.len().min(MAX_STRING + 1)];
        let length = window
            .iter()
            .position(|byte| *byte == 0)
            .ok_or(AppInfoError::Invalid)?;
        let text = std::str::from_utf8(&rest[..length]).map_err(|_| AppInfoError::Invalid)?;
        self.position += length + 1;
        Ok(text)
    }

    fn object(
        &mut self,
        depth: u32,
        stage: Stage,
        search: &mut Search<'a>,
    ) -> Result<(), AppInfoError> {
        if depth > MAX_DEPTH {
            return Err(AppInfoError::Invalid);
        }
        loop {
            let kind = self.u8()?;
            if kind == TYPE_END || kind == TYPE_END_ALT {
                return Ok(());
            }
            let key = self.key()?;
            match stage {
                Stage::Appinfo => {
                    if key == "extended" {
                        if kind != TYPE_OBJECT || search.saw_extended {
                            return Err(AppInfoError::Invalid);
                        }
                        search.saw_extended = true;
                        self.object(depth + 1, Stage::Extended, search)?;
                    } else {
                        self.value(kind, depth, search)?;
                    }
                }
                Stage::Extended => {
                    if key == "compat_tools" {
                        if kind != TYPE_OBJECT || search.saw_compat_tools {
                            return Err(AppInfoError::Invalid);
                        }
                        search.saw_compat_tools = true;
                        self.object(depth + 1, Stage::CompatTools, search)?;
                    } else {
                        self.value(kind, depth, search)?;
                    }
                }
                Stage::CompatTools => {
                    if kind == TYPE_OBJECT {
                        if key == search.alias {
                            if search.found {
                                return Err(AppInfoError::Invalid);
                            }
                            search.found = true;
                            self.object(depth + 1, Stage::Declaration, search)?;
                        } else {
                            self.object(depth + 1, Stage::Other, search)?;
                        }
                    } else {
                        self.value(kind, depth, search)?;
                    }
                }
                Stage::Declaration => self.field(kind, key, depth, search)?,
                Stage::Other => self.value(kind, depth, search)?,
            }
        }
    }

    /// Inspect one direct key of the queried alias's declaration object.
    fn field(
        &mut self,
        kind: u8,
        key: &str,
        depth: u32,
        search: &mut Search<'a>,
    ) -> Result<(), AppInfoError> {
        match key {
            "appid" => {
                if search.declaration.app_id.is_some() {
                    return Err(AppInfoError::Invalid);
                }
                let app_id = match kind {
                    TYPE_STRING => parse_app_id(self.text()?)?,
                    0x02 => {
                        let value = self.u32()?;
                        if value == 0 || value > i32::MAX as u32 {
                            return Err(AppInfoError::Invalid);
                        }
                        value
                    }
                    _ => return Err(AppInfoError::Invalid),
                };
                search.declaration.app_id = Some(app_id);
                Ok(())
            }
            "from_oslist" => {
                if kind != TYPE_STRING || search.declaration.from.is_some() {
                    return Err(AppInfoError::Invalid);
                }
                search.declaration.from = Some(self.text()?);
                Ok(())
            }
            "to_oslist" => {
                if kind != TYPE_STRING || search.declaration.to.is_some() {
                    return Err(AppInfoError::Invalid);
                }
                search.declaration.to = Some(self.text()?);
                Ok(())
            }
            _ => self.value(kind, depth, search),
        }
    }

    /// Parse one value whose contents are not inspected at this position.
    fn value(&mut self, kind: u8, depth: u32, search: &mut Search<'a>) -> Result<(), AppInfoError> {
        match kind {
            TYPE_OBJECT => self.object(depth + 1, Stage::Other, search),
            TYPE_STRING => {
                self.text()?;
                Ok(())
            }
            0x02 | 0x03 | 0x04 | 0x06 => {
                self.take(4)?;
                Ok(())
            }
            0x07 | 0x0A => {
                self.take(8)?;
                Ok(())
            }
            _ => Err(AppInfoError::Invalid),
        }
    }
}

/// Parse one record body as a single binary-VDF root object and resolve the
/// queried alias's declaration from it.
fn read_registry_vdf<'a>(
    body: &'a [u8],
    strings: &'a [&'a str],
    alias: &'a str,
) -> Result<Option<u32>, AppInfoError> {
    let mut vdf = Vdf {
        data: body,
        position: 0,
        strings,
    };
    // The body is exactly one root object holding the `appinfo` tree.
    if vdf.u8()? != TYPE_OBJECT {
        return Err(AppInfoError::Invalid);
    }
    if vdf.key()? != "appinfo" {
        return Err(AppInfoError::Invalid);
    }
    let mut search = Search {
        alias,
        found: false,
        saw_extended: false,
        saw_compat_tools: false,
        declaration: Declaration::default(),
    };
    vdf.object(1, Stage::Appinfo, &mut search)?;
    if vdf.position != body.len() {
        return Err(AppInfoError::Invalid);
    }
    if !search.found {
        return Ok(None);
    }
    let declaration = search.declaration;
    if declaration.from != Some("windows") || declaration.to != Some("linux") {
        return Ok(None);
    }
    Ok(declaration.app_id)
}

/// Whether `start..start + length` fits inside `limit`.
fn within(limit: usize, start: usize, length: usize) -> bool {
    start.checked_add(length).is_some_and(|end| end <= limit)
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32, AppInfoError> {
    let end = at.checked_add(4).ok_or(AppInfoError::Invalid)?;
    let raw = bytes.get(at..end).ok_or(AppInfoError::Invalid)?;
    Ok(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
}

fn i64_at(bytes: &[u8], at: usize) -> Result<i64, AppInfoError> {
    let end = at.checked_add(8).ok_or(AppInfoError::Invalid)?;
    let raw = bytes.get(at..end).ok_or(AppInfoError::Invalid)?;
    Ok(i64::from_le_bytes([
        raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7],
    ]))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    const REGISTRY: u32 = 891390;
    const ALIAS: &str = "proton_experimental";
    const TOOL: u32 = 1493710;

    // ---------------------------------------------------------------------
    // Synthetic builders.
    //
    // Every fixture is a deterministic buffer laid out exactly as the module
    // documents. Hashes, CRC fields and summary bytes are zero-filled
    // placeholders: this reader never validates them, so no real cache bytes
    // and no proprietary strings are involved.
    // ---------------------------------------------------------------------

    /// One `compat_tools/<alias>` declaration.
    struct Alias<'a> {
        name: &'a str,
        app_id: AppId<'a>,
        from: &'a str,
        to: &'a str,
        /// Emit a second `appid` key after the first.
        duplicate_app_id: bool,
    }

    /// The declaration's `appid` value: an accepted form, or a fixed-width
    /// type the reader must refuse.
    enum AppId<'a> {
        Int(u32),
        Text(&'a str),
        Float(f32),
    }

    /// One `appinfo` record: the cache entry's appid and its declarations.
    struct Record<'a> {
        app_id: u32,
        aliases: Vec<Alias<'a>>,
    }

    impl<'a> Record<'a> {
        fn new(app_id: u32, aliases: Vec<Alias<'a>>) -> Self {
            Self { app_id, aliases }
        }
    }

    impl<'a> Alias<'a> {
        fn duplicate_app_id(mut self) -> Self {
            self.duplicate_app_id = true;
            self
        }
    }

    fn declaration<'a>(name: &'a str, app_id: AppId<'a>, from: &'a str, to: &'a str) -> Alias<'a> {
        Alias {
            name,
            app_id,
            from,
            to,
            duplicate_app_id: false,
        }
    }

    /// The v41/v42 string table, grown in first-use order so fixtures stay
    /// deterministic.
    #[derive(Default)]
    struct Strings {
        keys: Vec<String>,
    }

    impl Strings {
        fn index(&mut self, key: &str) -> u32 {
            if let Some(position) = self.keys.iter().position(|known| known == key) {
                return position as u32;
            }
            self.keys.push(key.to_owned());
            (self.keys.len() - 1) as u32
        }

        /// The bare NUL-terminated strings, without a count prefix.
        fn table(&self) -> Vec<u8> {
            let mut out = Vec::new();
            for key in &self.keys {
                out.extend_from_slice(key.as_bytes());
                out.push(0);
            }
            out
        }
    }

    fn object(
        out: &mut Vec<u8>,
        strings: &mut Strings,
        key: &str,
        body: impl FnOnce(&mut Vec<u8>, &mut Strings),
    ) {
        let index = strings.index(key);
        object_with_key(out, strings, index, body);
    }

    /// Object header with a caller-chosen string-table index, so a fixture can
    /// name a key outside the table.
    fn object_with_key(
        out: &mut Vec<u8>,
        strings: &mut Strings,
        key: u32,
        body: impl FnOnce(&mut Vec<u8>, &mut Strings),
    ) {
        out.push(0x00);
        out.extend_from_slice(&key.to_le_bytes());
        body(out, strings);
        out.push(0x08);
    }

    fn vdf_string(out: &mut Vec<u8>, strings: &mut Strings, key: &str, value: &str) {
        out.push(0x01);
        out.extend_from_slice(&strings.index(key).to_le_bytes());
        out.extend_from_slice(value.as_bytes());
        out.push(0);
    }

    fn vdf_int32(out: &mut Vec<u8>, strings: &mut Strings, key: &str, value: u32) {
        out.push(0x02);
        out.extend_from_slice(&strings.index(key).to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn vdf_float(out: &mut Vec<u8>, strings: &mut Strings, key: &str, value: f32) {
        out.push(0x03);
        out.extend_from_slice(&strings.index(key).to_le_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }

    /// The record's binary VDF: `appinfo/extended/compat_tools/<alias>/…`,
    /// closed by the root object's `0x08`, which also ends the record.
    fn record_vdf(record: &Record<'_>, strings: &mut Strings, alias_key: Option<u32>) -> Vec<u8> {
        let mut out = Vec::new();
        object(&mut out, strings, "appinfo", |out, strings| {
            object(out, strings, "extended", |out, strings| {
                object(out, strings, "compat_tools", |out, strings| {
                    for alias in &record.aliases {
                        let declaration = |out: &mut Vec<u8>, strings: &mut Strings| {
                            match alias.app_id {
                                AppId::Int(value) => vdf_int32(out, strings, "appid", value),
                                AppId::Text(value) => vdf_string(out, strings, "appid", value),
                                AppId::Float(value) => vdf_float(out, strings, "appid", value),
                            }
                            if alias.duplicate_app_id {
                                vdf_int32(out, strings, "appid", 660001);
                            }
                            vdf_string(out, strings, "from_oslist", alias.from);
                            vdf_string(out, strings, "to_oslist", alias.to);
                        };
                        match alias_key {
                            Some(index) => object_with_key(out, strings, index, declaration),
                            None => object(out, strings, alias.name, declaration),
                        }
                    }
                });
            });
        });
        out
    }

    /// A v41 entry body: the 60-byte prefix, then the binary VDF.
    fn v41_body(record: &Record<'_>, strings: &mut Strings, alias_key: Option<u32>) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(&1u32.to_le_bytes()); // info state
        body.extend_from_slice(&0u32.to_le_bytes()); // last updated
        body.extend_from_slice(&0u64.to_le_bytes()); // PICS token
        body.extend_from_slice(&[0u8; 20]); // SHA-1
        body.extend_from_slice(&1u32.to_le_bytes()); // change number
        body.extend_from_slice(&[0u8; 20]); // binary SHA-1
        body.extend_from_slice(&record_vdf(record, strings, alias_key));
        body
    }

    /// Assemble a v41 file from complete entry bodies and one string table.
    fn assemble_v41(entries: &[(u32, Vec<u8>)], strings: &Strings) -> Vec<u8> {
        let mut cache = Vec::new();
        cache.extend_from_slice(&0x0756_4429u32.to_le_bytes());
        cache.extend_from_slice(&1u32.to_le_bytes()); // universe
        cache.extend_from_slice(&0i64.to_le_bytes()); // string-table offset, patched below
        for (app_id, body) in entries {
            cache.extend_from_slice(&app_id.to_le_bytes());
            cache.extend_from_slice(&(body.len() as u32).to_le_bytes());
            cache.extend_from_slice(body);
        }
        cache.extend_from_slice(&0u32.to_le_bytes()); // appid 0 ends the file
        let table_offset = cache.len() as i64;
        cache.extend_from_slice(&(strings.keys.len() as u32).to_le_bytes());
        cache.extend_from_slice(&strings.table());
        cache[8..16].copy_from_slice(&table_offset.to_le_bytes());
        cache
    }

    fn v41_cache_inner(records: &[Record<'_>], alias_key: Option<u32>) -> Vec<u8> {
        let mut strings = Strings::default();
        let mut entries = Vec::new();
        for record in records {
            entries.push((record.app_id, v41_body(record, &mut strings, alias_key)));
        }
        assemble_v41(&entries, &strings)
    }

    /// A complete v41 `appcache/appinfo.vdf`.
    fn v41_cache(records: &[Record<'_>]) -> Vec<u8> {
        v41_cache_inner(records, None)
    }

    /// A v41 cache whose every declaration object names a key outside the
    /// string table.
    fn v41_cache_with_alias_key(records: &[Record<'_>], key_index: u32) -> Vec<u8> {
        v41_cache_inner(records, Some(key_index))
    }

    /// A v41 cache whose only entry is an unrelated record whose body starts
    /// with an unknown binary-VDF type byte (0x99). The reader must skip it by
    /// the declared size, so the empty string table is never consulted.
    fn v41_cache_unknown_type_entry(app_id: u32) -> Vec<u8> {
        let mut body = vec![0u8; 60];
        body.push(0x99);
        assemble_v41(&[(app_id, body)], &Strings::default())
    }

    /// Overwrite the declared size of the first v41 entry: header 16 bytes,
    /// appid 4, size 4.
    fn with_record_size(mut cache: Vec<u8>, size: u32) -> Vec<u8> {
        cache[20..24].copy_from_slice(&size.to_le_bytes());
        cache
    }

    /// The v42 shard index for an appid: low byte of the MurmurHash3 finalizer.
    fn shard_index(app_id: u32) -> u8 {
        let mut hash = app_id;
        hash ^= hash >> 16;
        hash = hash.wrapping_mul(0x85EB_CA6B);
        hash ^= hash >> 13;
        hash = hash.wrapping_mul(0xC2B2_AE35);
        hash ^= hash >> 16;
        (hash & 0xFF) as u8
    }

    /// Bytes of the zero-filled summary that follows each index entry.
    const SUMMARY_SIZE: usize = 8;

    /// Steam's fixed v42 shard count; every header must declare it.
    const SHARD_COUNT: u32 = 256;

    /// A complete v42 shard file. Its string table is the bare NUL-terminated
    /// strings named by the header's string count.
    fn v42_shard(shard: u8, records: &[Record<'_>]) -> Vec<u8> {
        let mut strings = Strings::default();
        let mut index = Vec::new();
        let mut data = Vec::new();
        for record in records {
            let mut entry = vec![0u8; 20]; // binary SHA-1
            entry.extend_from_slice(&record_vdf(record, &mut strings, None));
            index.extend_from_slice(&record.app_id.to_le_bytes());
            index.extend_from_slice(&(data.len() as u32).to_le_bytes()); // data offset
            index.extend_from_slice(&(entry.len() as u32).to_le_bytes()); // data size
            index.extend_from_slice(&(SUMMARY_SIZE as u32).to_le_bytes());
            index.extend_from_slice(&[0u8; SUMMARY_SIZE]);
            data.extend_from_slice(&entry);
        }
        let table = strings.table();

        let mut shard_bytes = Vec::new();
        shard_bytes.extend_from_slice(&0x0756_442Au32.to_le_bytes());
        shard_bytes.extend_from_slice(&1u32.to_le_bytes()); // universe
        shard_bytes.extend_from_slice(&u32::from(shard).to_le_bytes());
        shard_bytes.extend_from_slice(&SHARD_COUNT.to_le_bytes());
        shard_bytes.extend_from_slice(&(records.len() as u32).to_le_bytes());
        shard_bytes.extend_from_slice(&(index.len() as u32).to_le_bytes());
        shard_bytes.extend_from_slice(&(strings.keys.len() as u32).to_le_bytes());
        shard_bytes.extend_from_slice(&(table.len() as u32).to_le_bytes());
        shard_bytes.extend_from_slice(&(data.len() as u32).to_le_bytes());
        shard_bytes.extend_from_slice(&0u32.to_le_bytes()); // index CRC
        shard_bytes.extend_from_slice(&0u32.to_le_bytes()); // header CRC
        shard_bytes.extend_from_slice(&index);
        shard_bytes.extend_from_slice(&table);
        shard_bytes.extend_from_slice(&data);
        shard_bytes
    }

    /// Overwrite the v42 header's data-size field: the ninth u32 of the
    /// 44-byte header.
    fn with_data_size(mut shard: Vec<u8>, size: u32) -> Vec<u8> {
        shard[32..36].copy_from_slice(&size.to_le_bytes());
        shard
    }

    fn write_v41(client: &Path, bytes: &[u8]) {
        let path = client.join("appcache/appinfo.vdf");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn write_v42_shard(client: &Path, shard: u8, bytes: &[u8]) {
        let path = client
            .join("appcache/appinfo")
            .join(format!("appinfo_{shard:02x}.vdf"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// Create the v42 shard directory with no shard files in it.
    fn write_empty_shard_directory(client: &Path) {
        fs::create_dir_all(client.join("appcache/appinfo")).unwrap();
    }

    /// The registry record declaring `ALIAS` for the installed tool.
    fn installed_record() -> Record<'static> {
        Record::new(
            REGISTRY,
            vec![declaration(
                ALIAS,
                AppId::Text("1493710"),
                "windows",
                "linux",
            )],
        )
    }

    #[test]
    fn v41_resolves_installed_registry_alias() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let records = [Record::new(
            REGISTRY,
            vec![
                declaration(ALIAS, AppId::Text("1493710"), "windows", "linux"),
                declaration("proton_synthetic", AppId::Int(660001), "windows", "linux"),
            ],
        )];
        write_v41(client, &v41_cache(&records));

        assert_eq!(valve_tool_app_id(client, ALIAS), Ok(Some(TOOL)));
        assert_eq!(valve_tool_app_id(client, "absent_alias"), Ok(None));
        assert_eq!(
            valve_tool_app_id(client, "proton_synthetic"),
            Ok(Some(660001))
        );
    }

    #[test]
    fn v42_resolves_only_registry_shard() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let shard = shard_index(REGISTRY);
        let decoy = shard.wrapping_sub(1);
        let decoy_record = Record::new(
            REGISTRY,
            vec![declaration(ALIAS, AppId::Int(660001), "windows", "linux")],
        );
        write_v42_shard(client, shard, &v42_shard(shard, &[installed_record()]));
        write_v42_shard(client, decoy, &v42_shard(decoy, &[decoy_record]));

        assert_eq!(valve_tool_app_id(client, ALIAS), Ok(Some(TOOL)));
    }

    #[test]
    fn corrupt_v42_does_not_fall_back_to_v41() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(client, &v41_cache(&[installed_record()]));
        let shard = shard_index(REGISTRY);
        let corrupt = with_data_size(v42_shard(shard, &[installed_record()]), u32::MAX);
        write_v42_shard(client, shard, &corrupt);

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));

        // The shard layout directory is authoritative: an existing directory
        // with the target shard missing is `Ok(None)`, never the v41 answer.
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(client, &v41_cache(&[installed_record()]));
        write_empty_shard_directory(client);
        assert_eq!(valve_tool_app_id(client, ALIAS), Ok(None));
    }

    #[test]
    fn bounded_record_rejects_string_table_escape_and_wrong_platform() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(
            client,
            &v41_cache_with_alias_key(&[installed_record()], 4096),
        );
        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));

        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(
            client,
            &with_record_size(v41_cache(&[installed_record()]), 1 << 24),
        );
        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));

        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let records = [Record::new(
            REGISTRY,
            vec![
                declaration("proton_macos", AppId::Int(660002), "macos", "linux"),
                declaration("proton_windows_mac", AppId::Int(660003), "windows", "macos"),
            ],
        )];
        write_v41(client, &v41_cache(&records));
        assert_eq!(valve_tool_app_id(client, "proton_macos"), Ok(None));
        assert_eq!(valve_tool_app_id(client, "proton_windows_mac"), Ok(None));
    }

    #[test]
    fn unrelated_records_do_not_supply_alias_authority() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let other = Record::new(
            900000,
            vec![declaration(ALIAS, AppId::Int(660004), "windows", "linux")],
        );
        write_v41(client, &v41_cache(&[other]));
        assert_eq!(valve_tool_app_id(client, ALIAS), Ok(None));

        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(
            client,
            &v41_cache(&[installed_record(), installed_record()]),
        );
        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));
    }

    #[test]
    fn absent_sources_resolve_to_none() {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(valve_tool_app_id(temp.path(), ALIAS), Ok(None));
    }

    #[test]
    fn appinfo_file_that_is_a_directory_is_io() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        fs::create_dir_all(client.join("appcache/appinfo.vdf")).unwrap();

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Io));
    }

    #[test]
    fn zero_app_id_is_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let records = [Record::new(
            REGISTRY,
            vec![declaration(ALIAS, AppId::Int(0), "windows", "linux")],
        )];
        write_v41(client, &v41_cache(&records));

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));
    }

    #[test]
    fn non_integer_app_id_type_is_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let records = [Record::new(
            REGISTRY,
            vec![declaration(
                ALIAS,
                AppId::Float(1493710.0),
                "windows",
                "linux",
            )],
        )];
        write_v41(client, &v41_cache(&records));

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));
    }

    #[test]
    fn duplicate_app_id_key_is_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        let records = [Record::new(
            REGISTRY,
            vec![declaration(ALIAS, AppId::Text("1493710"), "windows", "linux").duplicate_app_id()],
        )];
        write_v41(client, &v41_cache(&records));

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));
    }

    #[test]
    fn unknown_type_in_unrelated_record_is_skipped() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(client, &v41_cache_unknown_type_entry(900000));

        assert_eq!(valve_tool_app_id(client, ALIAS), Ok(None));
    }

    fn resolve_v41(cache: Vec<u8>) -> Result<Option<u32>, AppInfoError> {
        let temp = tempfile::tempdir().unwrap();
        write_v41(temp.path(), &cache);
        drop(cache);
        valve_tool_app_id(temp.path(), ALIAS)
    }

    fn resolve_v42(shard: u8, cache: Vec<u8>) -> Result<Option<u32>, AppInfoError> {
        let temp = tempfile::tempdir().unwrap();
        write_v42_shard(temp.path(), shard, &cache);
        drop(cache);
        valve_tool_app_id(temp.path(), ALIAS)
    }

    fn v41_with_vdf(build: impl FnOnce(&mut Vec<u8>, &mut Strings)) -> Vec<u8> {
        let mut strings = Strings::default();
        let mut body = vec![0; PREFIX_V41_LEN];
        build(&mut body, &mut strings);
        assemble_v41(&[(REGISTRY, body)], &strings)
    }

    fn v41_with_path_fields(fields: impl FnOnce(&mut Vec<u8>, &mut Strings)) -> Vec<u8> {
        v41_with_vdf(|out, strings| {
            object(out, strings, "appinfo", |out, strings| {
                object(out, strings, "extended", |out, strings| {
                    object(out, strings, "compat_tools", |out, strings| {
                        object(out, strings, ALIAS, |out, strings| {
                            vdf_int32(out, strings, "appid", TOOL);
                            vdf_string(out, strings, "to_oslist", "linux");
                            fields(out, strings);
                        });
                    });
                });
            });
        })
    }

    fn v41_with_duplicate_object(key: &str, closing_objects: usize) -> Vec<u8> {
        v41_with_vdf(|out, strings| {
            let vdf = record_vdf(&installed_record(), strings, None);
            let insert = vdf.len() - closing_objects;
            out.extend_from_slice(&vdf[..insert]);
            object(out, strings, key, |_, _| {});
            out.extend_from_slice(&vdf[insert..]);
        })
    }

    /// Grow a complete record by adding unrelated strings inside its root.
    fn pad_record(cache: &mut Vec<u8>, end: usize, extra: usize) {
        const FIELD_OVERHEAD: usize = 6; // type, key index, NUL
        let tail = cache.split_off(end - 1);
        cache.reserve_exact(extra + tail.len());
        let fields = extra.div_ceil(MAX_STRING + FIELD_OVERHEAD);
        for field in 0..fields {
            let size = extra / fields + usize::from(field < extra % fields);
            cache.push(TYPE_STRING);
            cache.extend_from_slice(&0u32.to_le_bytes()); // "appinfo" is an unrelated key inside the root
            cache.resize(cache.len() + size - FIELD_OVERHEAD, b'x');
            cache.push(0);
        }
        cache.extend_from_slice(&tail);
    }

    #[test]
    fn v41_entries_cannot_cross_into_the_string_table() {
        let mut strings = Strings::default();
        strings.index("");
        let body = v41_body(&installed_record(), &mut strings, None);
        let end = HEADER_V41_LEN + 8 + body.len();
        let mut cache = assemble_v41(&[(REGISTRY, body)], &strings);

        // Start the table one byte inside the entry. The root's 0x08 close
        // byte and the zero appid now encode count 8 and the first empty key.
        let table = end + 4;
        drop(cache.drain(table..table + 5));
        cache[8..HEADER_V41_LEN].copy_from_slice(&((end - 1) as i64).to_le_bytes());

        assert_eq!(resolve_v41(cache), Err(AppInfoError::Invalid));
    }

    #[test]
    fn v42_header_must_match_the_selected_shard() {
        let shard = shard_index(REGISTRY);
        let results = [
            (8, u32::from(shard.wrapping_add(1))),
            (12, SHARD_COUNT - 1),
            (16, 2),
        ]
        .map(|(offset, value)| {
            let mut cache = v42_shard(shard, &[installed_record()]);
            cache[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            resolve_v42(shard, cache)
        });

        assert_eq!(
            results,
            [Err(AppInfoError::Invalid); 3],
            "shard index, shard count, app count"
        );
    }

    #[test]
    fn v42_unrelated_data_ranges_are_checked() {
        let shard = shard_index(REGISTRY);
        let other = Record::new(891_426, vec![]); // another appid in the same shard
        let mut cache = v42_shard(shard, &[installed_record(), other]);
        let data_size = u32_at(&cache, 32).unwrap();
        let other_offset = HEADER_V42_LEN + 16 + SUMMARY_SIZE + 4;
        cache[other_offset..other_offset + 4].copy_from_slice(&data_size.to_le_bytes());

        assert_eq!(resolve_v42(shard, cache), Err(AppInfoError::Invalid));
    }

    #[test]
    fn duplicate_or_wrong_typed_path_fields_are_invalid() {
        let duplicate_from = v41_with_path_fields(|out, strings| {
            vdf_string(out, strings, "from_oslist", "windows");
            vdf_string(out, strings, "from_oslist", "windows");
        });
        let int_from = v41_with_path_fields(|out, strings| {
            vdf_int32(out, strings, "from_oslist", 1);
        });
        let results = [
            duplicate_from,
            int_from,
            v41_with_duplicate_object("extended", 1),
            v41_with_duplicate_object("compat_tools", 2),
        ]
        .map(resolve_v41);

        assert_eq!(
            results,
            [Err(AppInfoError::Invalid); 4],
            "duplicate from_oslist, integer from_oslist, duplicate extended, duplicate compat_tools"
        );
    }

    #[test]
    fn unexpected_record_shape_is_invalid() {
        let wrong_root = v41_with_vdf(|out, strings| object(out, strings, "other", |_, _| {}));
        let int_root = v41_with_vdf(|out, strings| vdf_int32(out, strings, "appinfo", 1));
        let int_extended = v41_with_vdf(|out, strings| {
            object(out, strings, "appinfo", |out, strings| {
                vdf_int32(out, strings, "extended", 1);
            });
        });

        assert_eq!(
            [wrong_root, int_root, int_extended].map(resolve_v41),
            [Err(AppInfoError::Invalid); 3],
            "wrong root key, integer appinfo, integer extended"
        );
    }

    #[test]
    fn record_and_cache_limits_are_enforced() {
        let oversized = MAX_RECORD + 1;

        let v41_result = {
            let mut cache = v41_cache(&[installed_record()]);
            let size_offset = HEADER_V41_LEN + 4;
            let start = size_offset + 4;
            let size = u32_at(&cache, size_offset).unwrap() as usize;
            pad_record(&mut cache, start + size, oversized - size);
            cache[size_offset..start].copy_from_slice(&(oversized as u32).to_le_bytes());
            let table_offset = (start + oversized + 4) as i64;
            cache[8..HEADER_V41_LEN].copy_from_slice(&table_offset.to_le_bytes());
            resolve_v41(cache)
        };

        let v42_result = {
            let shard = shard_index(REGISTRY);
            let mut cache = v42_shard(shard, &[installed_record()]);
            let size_offset = HEADER_V42_LEN + 8;
            let size = u32_at(&cache, size_offset).unwrap() as usize;
            let end = cache.len();
            pad_record(&mut cache, end, oversized - size);
            cache[size_offset..size_offset + 4].copy_from_slice(&(oversized as u32).to_le_bytes());
            resolve_v42(shard, with_data_size(cache, oversized as u32))
        };

        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(client, &v41_cache(&[installed_record()]));
        fs::OpenOptions::new()
            .write(true)
            .open(client.join("appcache/appinfo.vdf"))
            .unwrap()
            .set_len(MAX_CACHE + 1)
            .unwrap();

        assert_eq!(
            [v41_result, v42_result, valve_tool_app_id(client, ALIAS)],
            [Err(AppInfoError::Invalid); 3],
            "v41 record limit, v42 record limit, cache limit"
        );
    }

    #[test]
    fn unsupported_magic_precedes_truncated_headers() {
        let unsupported = resolve_v41(0x0756_4427u32.to_le_bytes().to_vec());
        let v41 = resolve_v41(MAGIC_V41.to_le_bytes().to_vec());
        let v42 = resolve_v42(shard_index(REGISTRY), MAGIC_V42.to_le_bytes().to_vec());

        assert_eq!(
            [unsupported, v41, v42],
            [
                Err(AppInfoError::Unsupported),
                Err(AppInfoError::Invalid),
                Err(AppInfoError::Invalid),
            ],
            "unsupported magic, truncated v41, truncated v42"
        );
    }

    #[test]
    fn alias_declaration_that_is_not_an_object_is_invalid() {
        let resolve = |scalar: fn(&mut Vec<u8>, &mut Strings)| {
            resolve_v41(v41_with_vdf(|out, strings| {
                object(out, strings, "appinfo", |out, strings| {
                    object(out, strings, "extended", |out, strings| {
                        object(out, strings, "compat_tools", scalar);
                    });
                });
            }))
        };

        assert_eq!(
            [
                resolve(|out, strings| vdf_string(out, strings, ALIAS, "1493710")),
                resolve(|out, strings| vdf_int32(out, strings, ALIAS, TOOL)),
            ],
            [Err(AppInfoError::Invalid); 2],
            "string alias, integer alias"
        );
    }

    #[test]
    fn duplicate_to_oslist_is_invalid() {
        let cache = v41_with_path_fields(|out, strings| {
            vdf_string(out, strings, "from_oslist", "windows");
            vdf_string(out, strings, "to_oslist", "linux");
        });

        assert_eq!(resolve_v41(cache), Err(AppInfoError::Invalid));
    }

    #[test]
    fn layout_path_that_is_not_a_directory_is_invalid() {
        let temp = tempfile::tempdir().unwrap();
        let client = temp.path();
        write_v41(client, &v41_cache(&[installed_record()]));
        fs::write(client.join("appcache/appinfo"), []).unwrap();

        assert_eq!(valve_tool_app_id(client, ALIAS), Err(AppInfoError::Invalid));
    }
}
