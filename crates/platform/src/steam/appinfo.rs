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

use std::path::Path;

/// Why an alias could not be read. Every case is a typed refusal; a caller
/// never falls back to another record, another shard or a guessed tool.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AppInfoError {
    /// An existing source path that had to be read failed to read.
    Io,
    /// The local data is malformed or violates the documented bounds.
    Invalid,
    /// The file's magic or version is not one this reader supports.
    Unsupported,
}

/// Resolve the Valve tool app id an alias declares in record `891390`.
///
/// The skeleton returns a non-matching value for every input so the frozen
/// oracle below is assertion-red rather than a compile error.
#[allow(dead_code)]
pub(super) fn valve_tool_app_id(
    client_root: &Path,
    alias: &str,
) -> Result<Option<u32>, AppInfoError> {
    let _ = (client_root, alias);
    Err(AppInfoError::Unsupported)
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
}
