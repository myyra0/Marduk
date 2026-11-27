//! B01.2 read-only witnesses. All names and payloads are synthetic.
//!
//! BSA offsets use the folder-block start plus the file-name table length.
//! BA2 v1 uses the 24-byte BTDX header, length-prefixed names, and absolute
//! 64-bit payload offsets. See `docs/research/headless-crosswalk.md` (B01).
//! Codec bytes are literals generated with zlib and liblz4, not by the reader.
//! Whole-archive length and SHA-256 for the four positive builders:
//! - BSA v104, 200: 16261bc7943e7bd768f829a515f35f13d3c7e4338440bb6a459d4d4aff2ad9ed
//! - BSA v105, 153: 621aeaad90654e6712955f347935df10d727552785e3db7ab90f39b20f22f14b
//! - BA2 v1 GNRL, 175: 1d25387cd1e40fcd42eb8571b5eb6433e2ddceada6eb8f8f9da87191c11b7b3f
//! - BA2 v1 DX10, 155: ba0a3e2472f5dc151e604038ac11fc4c7051ef27f367edf8ec26a94a4bdedaa0
//!
//! SHA-256 of each expected output (tests compare the full bytes):
//! - BSA v104 `BSA\0`, flags 0x107, `meshes/oracle/raw.nif`, stored, 5:
//!   769512dc89aa2c919d9e03f2c10ef8fdc12dfbfaa74058030ef450c2c5386fad
//! - BSA v104 `meshes/oracle/readme.txt`, zlib, 18:
//!   ea07e653fbe97be132e9cd62d48ba12e102baad8f4c558d76f8288c3c447304c
//! - BSA v105 `BSA\0`, flags 0x3, `textures/oracle/witness.nif`, LZ4 frame, 72:
//!   16d3914d8487df31c79ad0e2626523eaca22223710001f3cb9d891b73e021ce2
//! - BA2 v1 `BTDX/GNRL`, `scripts/oracle/sample.pex`, zlib, 16:
//!   aff1b6c681e03932451d46accff56c12dde76aea357b9f188503173906438309
//! - BA2 v1 `BTDX/GNRL`, `scripts/oracle/raw.pex`, stored, 4:
//!   c6c1c9a9c8543f1e4cd980064cf1625eeb61a90703b2464fff039f21682508b3
//! - BA2 v1 `BTDX/DX10`, `textures/oracle/check.dds`, stored mip 0 + zlib mip 1,
//!   172 including the generated DDS+DX10 header:
//!   7e59adc431de186fb1be81baafb91e9e018767d4b60bb8db8c7d1e0677809cdb

use std::io::{self, Cursor, Read, Seek, SeekFrom};

use marduk_archive::{
    ArchiveError, ArchiveLimits, GameArchiveError, GameArchiveFormat, GameArchiveIndex, LimitKind,
    M1_ZIP_LIMITS, index_game_archive,
};

const BSA_ZLIB: &[u8] = b"\x78\xda\x2b\xce\xae\x2c\xca\xcc\xd5\xcd\x49\x55\x28\x48\
    \xac\xcc\xc9\x4f\x4c\xe1\x02\x00\x43\x64\x06\xb2";
const BSA_LZ4: &[u8] =
    b"\x04\x22\x4d\x18\x60\x40\x82\x1d\x00\x00\x00\xff\x03skyrim-se payload\n\x12\x00\x1e\x50load\n\0\0\0\0";
const GNRL_ZLIB: &[u8] = b"\x78\xda\x4b\x4f\xcd\x4b\x2d\x4a\xcc\x51\x28\x48\
    \xac\xcc\xc9\x4f\x4c\xe1\x02\x00\x35\x35\x05\xf3";
const MIP_ZLIB: &[u8] = b"\x78\xda\xcb\xcd\x2c\xd0\xcd\xcf\x4b\x55\x04\x00\x0d\xc1\x02\xd7";
const GNRL_DATA: usize = 24 + 2 * 36;

struct BsaMember<'a> {
    file: &'a str,
    hash: u64,
    toggle_compression: bool,
    expanded_and_codec: Option<(u32, &'a [u8])>,
    stored: &'a [u8],
}

fn bsa(version: u32, flags: u32, folder: &str, folder_hash: u64, members: &[BsaMember]) -> Vec<u8> {
    let folder_record_len = if version == 105 { 24 } else { 16 };
    let folder_name_len = folder.len() + 1;
    let file_names_len: usize = members.iter().map(|m| m.file.len() + 1).sum();
    let folder_block = 36 + folder_record_len;
    let first_data = folder_block + 1 + folder_name_len + 16 * members.len() + file_names_len;
    let mut out = b"BSA\0".to_vec();
    for field in [
        version,
        36,
        flags,
        1,
        members.len() as u32,
        folder_name_len as u32,
        file_names_len as u32,
        3,
    ] {
        out.extend(field.to_le_bytes());
    }
    out.extend(folder_hash.to_le_bytes());
    out.extend((members.len() as u32).to_le_bytes());
    if version == 105 {
        out.extend(0u32.to_le_bytes());
        out.extend(((folder_block + file_names_len) as u64).to_le_bytes());
    } else {
        out.extend(((folder_block + file_names_len) as u32).to_le_bytes());
    }
    out.push(folder_name_len as u8);
    out.extend(folder.as_bytes());
    out.push(0);

    let mut data = Vec::new();
    for member in members {
        let start = data.len();
        if flags & 0x100 != 0 {
            data.push((folder.len() + 1 + member.file.len()) as u8);
            data.extend(folder.as_bytes());
            data.push(b'\\');
            data.extend(member.file.as_bytes());
        }
        if let Some((expanded, codec)) = member.expanded_and_codec {
            data.extend(expanded.to_le_bytes());
            data.extend(codec);
        } else {
            data.extend(member.stored);
        }
        let size = (data.len() - start) as u32 | (u32::from(member.toggle_compression) << 30);
        out.extend(member.hash.to_le_bytes());
        out.extend(size.to_le_bytes());
        out.extend(((first_data + start) as u32).to_le_bytes());
    }
    for member in members {
        out.extend(member.file.as_bytes());
        out.push(0);
    }
    out.extend(data);
    out
}

fn bsa104() -> Vec<u8> {
    bsa(
        104,
        0x107,
        r"Meshes\Oracle",
        0x4dc5_a1f9_6d0d_6c65,
        &[
            BsaMember {
                file: "Raw.nif",
                hash: 0x92cd_45fd_7203_e177,
                toggle_compression: true,
                expanded_and_codec: None,
                stored: b"\0NIF\xff",
            },
            BsaMember {
                file: "Readme.txt",
                hash: 0xc7ed_dcea_7206_6d65,
                toggle_compression: false,
                expanded_and_codec: Some((18, BSA_ZLIB)),
                stored: b"",
            },
        ],
    )
}

fn bsa105(codec: &[u8]) -> Vec<u8> {
    bsa(
        105,
        3,
        r"Textures\Oracle",
        0xfa40_aaf5_740f_6c65,
        &[BsaMember {
            file: "Witness.nif",
            hash: 0xe1a6_063f_7707_f373,
            toggle_compression: true,
            expanded_and_codec: Some((72, codec)),
            stored: b"",
        }],
    )
}

fn ba2_header(tag: &[u8; 4], count: u32, names_at: u64) -> Vec<u8> {
    let mut out = b"BTDX\x01\0\0\0".to_vec();
    out.extend(tag);
    out.extend(count.to_le_bytes());
    out.extend(names_at.to_le_bytes());
    out
}

fn ba2_name(out: &mut Vec<u8>, name: &str) {
    out.extend((name.len() as u16).to_le_bytes());
    out.extend(name.as_bytes());
}

fn gnrl(names: [&str; 2], expanded: u32) -> Vec<u8> {
    let second = GNRL_DATA + GNRL_ZLIB.len();
    let mut out = ba2_header(b"GNRL", 2, (second + 4) as u64);
    for (hash, offset, packed, unpacked) in [
        (0x40c9_d760u32, GNRL_DATA, GNRL_ZLIB.len() as u32, expanded),
        (0xe5f2_0247, second, 0, 4),
    ] {
        out.extend(hash.to_le_bytes());
        out.extend(b"pex\0");
        out.extend(0x1c58_cf6au32.to_le_bytes());
        out.extend(0x0010_0100u32.to_le_bytes());
        out.extend((offset as u64).to_le_bytes());
        out.extend(packed.to_le_bytes());
        out.extend(unpacked.to_le_bytes());
        out.extend(0xbaad_f00du32.to_le_bytes());
    }
    out.extend(GNRL_ZLIB);
    out.extend(b"next");
    for name in names {
        ba2_name(&mut out, name);
    }
    out
}

const GNRL_NAMES: [&str; 2] = [r"Scripts\Oracle\Sample.pex", r"Scripts\Oracle\Raw.pex"];

fn dx10() -> Vec<u8> {
    // Chunk records are in mip order, physical data in reverse order.
    let mip1_at = 24 + 24 + 2 * 24;
    let mip0_at = mip1_at + MIP_ZLIB.len();
    let mut out = ba2_header(b"DX10", 1, (mip0_at + 16) as u64);
    out.extend(0xfaac_5b0eu32.to_le_bytes());
    out.extend(b"dds\0");
    out.extend(0xa959_6be5u32.to_le_bytes());
    out.extend([0, 2, 24, 0, 4, 0, 8, 0, 2, 71, 0, 8]); // 8×4, BC1_UNORM
    for (at, packed, expanded, mip) in [
        (mip0_at as u64, 0, 16u32, 0u16),
        (mip1_at as u64, MIP_ZLIB.len() as u32, 8, 1),
    ] {
        out.extend(at.to_le_bytes());
        out.extend(packed.to_le_bytes());
        out.extend(expanded.to_le_bytes());
        out.extend(mip.to_le_bytes());
        out.extend(mip.to_le_bytes());
        out.extend(0xbaad_f00du32.to_le_bytes());
    }
    out.extend(MIP_ZLIB);
    out.extend(0..16);
    ba2_name(&mut out, r"Textures\Oracle\Check.dds");
    out
}

/// Patch the last three bytes of the single texture record, which starts after
/// the 24-byte BA2 header: DXGI format (21), flags (22, bit 0 = cubemap) and
/// tile mode (23, 8 = PC).
fn dx10_texture(dxgi: u8, flags: u8, tile_mode: u8) -> Vec<u8> {
    let mut bytes = dx10();
    bytes[45] = dxgi;
    bytes[46] = flags;
    bytes[47] = tile_mode;
    bytes
}

fn expected_dds() -> Vec<u8> {
    let mut expected = b"DDS ".to_vec();
    // DDS_HEADER (including DDS_PIXELFORMAT), then DDS_HEADER_DXT10.
    let words: [u32; 36] = [
        124,
        0x000a_1007,
        4,
        8,
        16,
        0,
        2,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        32,
        4,
        0x3031_5844,
        0,
        0,
        0,
        0,
        0,
        0x0040_1008,
        0,
        0,
        0,
        0,
        71,
        3,
        0,
        1,
        0,
    ];
    expected.extend(words.into_iter().flat_map(u32::to_le_bytes));
    expected.extend(b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f");
    expected.extend(b"mip-one!");
    expected
}

fn indexed(input: &mut (impl Read + Seek)) -> GameArchiveIndex {
    let result = index_game_archive(input, M1_ZIP_LIMITS);
    assert!(result.is_ok(), "indexing failed: {result:?}");
    result.unwrap()
}

fn assert_contents(
    mut input: impl Read + Seek,
    format: GameArchiveFormat,
    expected: &[(&str, u64, &[u8])],
) {
    let archive = indexed(&mut input);
    assert_eq!(archive.format(), format);
    assert_eq!(
        archive
            .entries()
            .iter()
            .map(|entry| (entry.path.as_str(), entry.uncompressed_len))
            .collect::<Vec<_>>(),
        expected
            .iter()
            .map(|&(path, len, _)| (path, len))
            .collect::<Vec<_>>()
    );
    // Read in reverse order to verify that each member is independently seekable.
    for (n, &(_, len, bytes)) in expected.iter().enumerate().rev() {
        let mut out = Vec::new();
        assert_eq!(archive.copy_entry(&mut input, n, &mut out), Ok(len));
        assert_eq!(out, bytes, "member {n}");
    }
}

#[test]
fn bsa104_skyrim_le_embedded_names_and_compression_inversion() {
    assert_contents(
        Cursor::new(bsa104()),
        GameArchiveFormat::Bsa { version: 104 },
        &[
            ("meshes/oracle/raw.nif", 5, b"\0NIF\xff"),
            ("meshes/oracle/readme.txt", 18, b"skyrim-le payload\n"),
        ],
    );
}

#[test]
fn bsa105_skyrim_se_lz4_frame_and_wide_folder_record() {
    assert_contents(
        Cursor::new(bsa105(BSA_LZ4)),
        GameArchiveFormat::Bsa { version: 105 },
        &[(
            "textures/oracle/witness.nif",
            72,
            &b"skyrim-se payload\n".repeat(4),
        )],
    );
}

const GNRL_CONTENTS: &[(&str, u64, &[u8])] = &[
    ("scripts/oracle/sample.pex", 16, b"general payload\n"),
    ("scripts/oracle/raw.pex", 4, b"next"),
];

#[test]
fn ba2_v1_gnrl_stored_and_zlib_records() {
    assert_contents(
        Cursor::new(gnrl(GNRL_NAMES, 16)),
        GameArchiveFormat::Ba2General { version: 1 },
        GNRL_CONTENTS,
    );
}

#[test]
fn ba2_v1_dx10_reassembles_exact_dds_in_mip_order() {
    assert_contents(
        Cursor::new(dx10_texture(71, 0, 8)),
        GameArchiveFormat::Ba2Texture { version: 1 },
        &[("textures/oracle/check.dds", 172, &expected_dds())],
    );
}

#[test]
fn ba2_dx10_cubemap_is_unsupported() {
    assert_eq!(
        index_error(dx10_texture(71, 1, 8)),
        Some(ArchiveError::UnsupportedEntry { index: 0 }.into())
    );
}

#[test]
fn ba2_dx10_non_bc1_format_is_unsupported() {
    assert_eq!(
        index_error(dx10_texture(98, 0, 8)),
        Some(ArchiveError::UnsupportedEntry { index: 0 }.into())
    );
}

#[test]
fn ba2_dx10_xbox_tile_mode_is_unsupported() {
    assert_eq!(
        index_error(dx10_texture(71, 0, 0)),
        Some(ArchiveError::UnsupportedEntry { index: 0 }.into())
    );
}

fn index_error(bytes: Vec<u8>) -> Option<GameArchiveError> {
    index_game_archive(Cursor::new(bytes), M1_ZIP_LIMITS).err()
}

#[test]
fn bsa105_rejects_payload_extent_past_eof() {
    let mut bytes = bsa105(BSA_LZ4);
    bytes.pop();
    assert_eq!(
        index_error(bytes),
        Some(GameArchiveError::InvalidExtent { index: 0 })
    );
}

#[test]
fn ba2_gnrl_rejects_wrapping_payload_extent() {
    let mut bytes = gnrl(GNRL_NAMES, 16);
    bytes[40..48].copy_from_slice(&(u64::MAX - 2).to_le_bytes());
    assert_eq!(
        index_error(bytes),
        Some(GameArchiveError::InvalidExtent { index: 0 })
    );
}

#[test]
fn ba2_dx10_rejects_chunk_inside_name_table() {
    let mut bytes = dx10();
    let name_table = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
    bytes[48..56].copy_from_slice(&(name_table + 2).to_le_bytes());
    assert_eq!(
        index_error(bytes),
        Some(GameArchiveError::InvalidExtent { index: 0 })
    );
}

/// Models distant extents without allocating a multi-GiB file. A read in
/// the unreferenced gap fails so scanning it cannot make this test hang.
struct Sparse {
    head: Vec<u8>,
    tail: Vec<u8>,
    tail_at: u64,
    pos: u64,
}

impl Read for Sparse {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let head_end = self.head.len() as u64;
        let end = self.tail_at + self.tail.len() as u64;
        let n = if self.pos < head_end {
            (&self.head[self.pos as usize..]).read(buf)?
        } else if self.pos < self.tail_at {
            return Err(io::Error::other("read inside unreferenced archive gap"));
        } else if self.pos < end {
            (&self.tail[(self.pos - self.tail_at) as usize..]).read(buf)?
        } else {
            0
        };
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Sparse {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => (self.tail_at + self.tail.len() as u64).checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

#[test]
fn ba2_gnrl_preserves_payload_and_name_offsets_above_u32() {
    const SHIFT: u64 = 1 << 32;
    let mut head = gnrl(GNRL_NAMES, 16);
    let tail = head.split_off(GNRL_DATA);
    for at in [16, 40, 76] {
        let word = &mut head[at..at + 8];
        let old = u64::from_le_bytes((*word).try_into().unwrap());
        word.copy_from_slice(&(old + SHIFT).to_le_bytes());
    }
    assert_contents(
        Sparse {
            head,
            tail,
            tail_at: SHIFT + GNRL_DATA as u64,
            pos: 0,
        },
        GameArchiveFormat::Ba2General { version: 1 },
        GNRL_CONTENTS,
    );
}

#[test]
fn ba2_rejects_case_and_separator_aliases_before_streaming() {
    let mut bytes = gnrl([GNRL_NAMES[0], "SCRIPTS/ORACLE/SAMPLE.PEX"], 16);
    bytes[60..64].copy_from_slice(&0x40c9_d760u32.to_le_bytes());
    assert_eq!(
        index_error(bytes),
        Some(
            ArchiveError::ConflictingNames {
                first: 0,
                second: 1,
            }
            .into()
        )
    );
}

#[test]
fn ba2_gnrl_file_directory_conflict() {
    assert_eq!(
        index_error(gnrl([r"Scripts\Oracle", r"Scripts\Oracle\Raw.pex"], 16)),
        Some(
            ArchiveError::ConflictingNames {
                first: 0,
                second: 1,
            }
            .into()
        )
    );
}

#[test]
fn bsa_rejects_case_aliases_before_streaming() {
    let duplicate = |file| BsaMember {
        file,
        hash: 0x92cd_45fd_6101_8061,
        toggle_compression: false,
        expanded_and_codec: None,
        stored: b"a",
    };
    assert_eq!(
        index_error(bsa(
            104,
            3,
            r"Meshes\Oracle",
            0x4dc5_a1f9_6d0d_6c65,
            &[duplicate("a.nif"), duplicate("A.nif")],
        )),
        Some(
            ArchiveError::ConflictingNames {
                first: 0,
                second: 1,
            }
            .into()
        )
    );
}

#[test]
fn ba2_rejects_escape_after_separator_normalization() {
    assert_eq!(
        index_error(gnrl([r"..\escape.pex", GNRL_NAMES[1]], 16)),
        Some(ArchiveError::UnsafeName { index: 0 }.into())
    );
}

#[test]
fn bsa_rejects_unknown_version() {
    let mut bsa = bsa105(BSA_LZ4);
    bsa[4..8].copy_from_slice(&106u32.to_le_bytes());
    assert_eq!(
        index_error(bsa),
        Some(GameArchiveError::UnsupportedVersion {
            format: GameArchiveFormat::Bsa { version: 106 },
        })
    );
}

#[test]
fn ba2_rejects_unknown_version() {
    let mut ba2 = gnrl(GNRL_NAMES, 16);
    ba2[4..8].copy_from_slice(&999u32.to_le_bytes());
    assert_eq!(
        index_error(ba2),
        Some(GameArchiveError::UnsupportedVersion {
            format: GameArchiveFormat::Ba2General { version: 999 },
        })
    );
}

#[test]
fn game_archive_index_does_not_fall_back_to_zip() {
    // Valid empty ZIP: EOCD signature followed by the 18 zero-valued fields' bytes.
    let zip = b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";
    assert_eq!(
        index_error(zip.to_vec()),
        Some(ArchiveError::UnsupportedContainer.into())
    );
}

#[test]
fn ba2_rejects_unrecognized_layout() {
    let mut bytes = gnrl(GNRL_NAMES, 16);
    bytes[8..12].copy_from_slice(b"GNMF");
    assert_eq!(
        index_error(bytes),
        Some(ArchiveError::UnsupportedContainer.into())
    );
}

#[test]
fn bsa105_rejects_codec_failure_within_a_valid_extent() {
    let mut codec = BSA_LZ4.to_vec();
    codec[0] ^= 1; // wrong LZ4 frame magic; the extent and expanded size still agree
    let mut input = Cursor::new(bsa105(&codec));
    let archive = indexed(&mut input);
    let mut out = Vec::new();
    assert_eq!(
        archive.copy_entry(&mut input, 0, &mut out),
        Err(ArchiveError::CorruptEntry { index: 0 }.into())
    );
    assert!(out.is_empty());
}

#[test]
fn bsa105_rejects_truncated_lz4_frame() {
    // The trailing four zero bytes are the frame end mark. The block still
    // expands to the declared 72 bytes, so only the bounded read can see it.
    let truncated = &BSA_LZ4[..BSA_LZ4.len() - 4];
    let mut input = Cursor::new(bsa105(truncated));
    let archive = indexed(&mut input);
    let mut out = Vec::new();
    assert_eq!(
        archive.copy_entry(&mut input, 0, &mut out),
        Err(ArchiveError::CorruptEntry { index: 0 }.into())
    );
    assert!(out.len() <= 72);
}

#[test]
fn bsa_limits_are_enforced() {
    let bytes = bsa104();
    for (kind, limits) in [
        (
            LimitKind::Entries,
            ArchiveLimits {
                max_entries: 1,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::FileBytes,
            ArchiveLimits {
                max_file_bytes: 17,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::DirectoryBytes,
            ArchiveLimits {
                max_directory_bytes: 81,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::TotalBytes,
            ArchiveLimits {
                max_total_bytes: 22,
                ..M1_ZIP_LIMITS
            },
        ),
    ] {
        assert_eq!(
            index_game_archive(Cursor::new(&bytes), limits).err(),
            Some(ArchiveError::LimitExceeded { kind }.into())
        );
    }
}

#[test]
fn ba2_gnrl_checks_zlib_checksum_even_after_output_length_is_reached() {
    let mut bytes = gnrl(GNRL_NAMES, 16);
    bytes[GNRL_DATA + GNRL_ZLIB.len() - 1] ^= 1;
    let mut input = Cursor::new(bytes);
    let archive = indexed(&mut input);
    let mut out = Vec::new();
    assert_eq!(
        archive.copy_entry(&mut input, 0, &mut out),
        Err(ArchiveError::CorruptEntry { index: 0 }.into())
    );
    assert!(out.len() <= 16);
}

#[test]
fn ba2_gnrl_does_not_write_past_admitted_expanded_length() {
    let mut input = Cursor::new(gnrl(GNRL_NAMES, 4));
    let archive = indexed(&mut input);
    let mut out = Vec::new();
    assert_eq!(
        archive.copy_entry(&mut input, 0, &mut out),
        Err(ArchiveError::CorruptEntry { index: 0 }.into())
    );
    assert!(out.len() <= 4);
    out.clear();
    assert_eq!(archive.copy_entry(&mut input, 1, &mut out), Ok(4));
    assert_eq!(out, b"next");
}

#[test]
fn copy_rejects_an_out_of_range_entry_without_writing() {
    let mut input = Cursor::new(gnrl(GNRL_NAMES, 16));
    let archive = indexed(&mut input);
    let mut out = Vec::new();
    assert_eq!(
        archive.copy_entry(&mut input, 2, &mut out),
        Err(ArchiveError::MissingEntry { index: 2 }.into())
    );
    assert!(out.is_empty());
}

#[test]
fn ba2_gnrl_admission_applies_all_archive_limits() {
    let bytes = gnrl(GNRL_NAMES, 16);
    for (kind, limits) in [
        (
            LimitKind::ArchiveBytes,
            ArchiveLimits {
                max_archive_bytes: bytes.len() as u64 - 1,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::DirectoryBytes,
            ArchiveLimits {
                max_directory_bytes: 2 * 36 - 1,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::Entries,
            ArchiveLimits {
                max_entries: 1,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::FileBytes,
            ArchiveLimits {
                max_file_bytes: 15,
                ..M1_ZIP_LIMITS
            },
        ),
        (
            LimitKind::TotalBytes,
            ArchiveLimits {
                max_total_bytes: 19,
                ..M1_ZIP_LIMITS
            },
        ),
    ] {
        assert_eq!(
            index_game_archive(Cursor::new(&bytes), limits).err(),
            Some(ArchiveError::LimitExceeded { kind }.into())
        );
    }
}

#[test]
fn ba2_dx10_counts_the_dds_header_in_expanded_limits() {
    let mut limits = M1_ZIP_LIMITS;
    limits.max_file_bytes = 171;
    assert_eq!(
        index_game_archive(Cursor::new(dx10()), limits).err(),
        Some(
            ArchiveError::LimitExceeded {
                kind: LimitKind::FileBytes,
            }
            .into()
        )
    );
}
