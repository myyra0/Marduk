use std::io::{Cursor, Read, Seek, SeekFrom};

use marduk_games::features::re_engine::pak::{
    PakError, PakMatch, PakVersion, hash_filepath, murmur3_32, scan_pak_matches,
    scan_pak_matches_reader,
};
use marduk_games::features::re_engine::tex::{
    TEX_MAGIC, TexError, convert_tex_v10_to_v34, tex_needs_conversion,
};

fn build_pak_header(major: u8, minor: u8, feature: u16, entry_count: u32, fp: u32) -> [u8; 16] {
    let mut buf = [0u8; 16];
    buf[0..4].copy_from_slice(&0x414B_504Bu32.to_le_bytes()); // "KPKA"
    buf[4] = major;
    buf[5] = minor;
    buf[6..8].copy_from_slice(&feature.to_le_bytes());
    buf[8..12].copy_from_slice(&entry_count.to_le_bytes());
    buf[12..16].copy_from_slice(&fp.to_le_bytes());
    buf
}

fn build_v2_entry(offset: i64, decompressed_size: i64, hl: u32, hu: u32) -> [u8; 24] {
    let mut entry = [0u8; 24];
    entry[0..8].copy_from_slice(&offset.to_le_bytes());
    entry[8..16].copy_from_slice(&decompressed_size.to_le_bytes());
    entry[16..20].copy_from_slice(&hl.to_le_bytes());
    entry[20..24].copy_from_slice(&hu.to_le_bytes());
    entry
}

fn build_v4_entry(hl: u32, hu: u32, offset: i64, compressed: i64, decompressed: i64) -> [u8; 48] {
    let mut entry = [0u8; 48];
    entry[0..4].copy_from_slice(&hl.to_le_bytes());
    entry[4..8].copy_from_slice(&hu.to_le_bytes());
    entry[8..16].copy_from_slice(&offset.to_le_bytes());
    entry[16..24].copy_from_slice(&compressed.to_le_bytes());
    entry[24..32].copy_from_slice(&decompressed.to_le_bytes());
    entry
}

struct BoundedReadCounter<R> {
    inner: R,
    bytes_read: usize,
}

impl<R: Read> Read for BoundedReadCounter<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.bytes_read += n;
        Ok(n)
    }
}

impl<R: Seek> Seek for BoundedReadCounter<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

#[test]
fn murmur3_and_hash_filepath_match_reference() {
    assert_eq!(murmur3_32(b"", 0xFFFF_FFFF), 0x81F1_6F39);
    assert_eq!(murmur3_32(b"a", 0xFFFF_FFFF), 0x2A68_4527);
    assert_eq!(murmur3_32(b"ab", 0xFFFF_FFFF), 0xAF7D_BDE5);
    assert_eq!(murmur3_32(b"abc", 0xFFFF_FFFF), 0xFC80_C2AF);
    assert_eq!(murmur3_32(b"abcd", 0xFFFF_FFFF), 0x2B7D_C558);

    assert_eq!(
        hash_filepath("natives/stm/player.mesh.2109148288"),
        (0x3857_3D15, 0x7A92_C6B5)
    );
}

#[test]
fn scan_pak_v2_and_v4_matches_and_ignores_zeroed_entries() {
    let target = hash_filepath("natives/stm/player.mesh.2109148288");
    let other = (0x1122_3344, 0x5566_7788);

    // PAK v2: 3 entries (24B each), hash at +16
    let mut v2_pak = Vec::new();
    v2_pak.extend_from_slice(&build_pak_header(2, 0, 0, 3, 0));
    v2_pak.extend_from_slice(&build_v2_entry(1024, 512, other.0, other.1));
    v2_pak.extend_from_slice(&build_v2_entry(2048, 256, 0, 0)); // already zeroed
    v2_pak.extend_from_slice(&build_v2_entry(4096, 128, target.0, target.1));

    let mut expected_bytes = [0u8; 8];
    expected_bytes[0..4].copy_from_slice(&target.0.to_le_bytes());
    expected_bytes[4..8].copy_from_slice(&target.1.to_le_bytes());

    let expected_v2 = vec![PakMatch {
        entry_index: 2,
        hash_offset: 16 + 2 * 24 + 16,
        original_bytes: expected_bytes,
    }];

    // Even if (0, 0) is supplied in target_hashes, zeroed entries must be skipped.
    let targets = [target, (0, 0)];
    assert_eq!(scan_pak_matches(&v2_pak, &targets).unwrap(), expected_v2);

    // Add large trailing payload to ensure reader only reads header + entry table.
    let mut v2_with_payload = v2_pak.clone();
    v2_with_payload.extend_from_slice(&vec![0xAA; 10_000]);
    let mut counter = BoundedReadCounter {
        inner: Cursor::new(&v2_with_payload),
        bytes_read: 0,
    };
    counter.seek(SeekFrom::Start(50)).unwrap();
    assert_eq!(
        scan_pak_matches_reader(&mut counter, &targets).unwrap(),
        expected_v2
    );
    assert_eq!(counter.bytes_read, 16 + 3 * 24);

    // PAK v4: 2 entries (48B each), hash at +0
    let mut v4_pak = Vec::new();
    v4_pak.extend_from_slice(&build_pak_header(4, 1, 0, 2, 0xCAFE_BABE));
    v4_pak.extend_from_slice(&build_v4_entry(target.0, target.1, 4096, 100, 200));
    v4_pak.extend_from_slice(&build_v4_entry(0, 0, 8192, 50, 50));

    let expected_v4 = vec![PakMatch {
        entry_index: 0,
        hash_offset: 16,
        original_bytes: expected_bytes,
    }];
    assert_eq!(scan_pak_matches(&v4_pak, &targets).unwrap(), expected_v4);
    assert_eq!(
        scan_pak_matches_reader(&mut Cursor::new(&v4_pak), &targets).unwrap(),
        expected_v4
    );

    let _ = PakVersion::V2;
    let _ = PakVersion::V4;
}

#[test]
fn scan_pak_rejects_malformed_and_truncated_buffers() {
    assert!(matches!(
        scan_pak_matches(&[0u8; 15], &[]),
        Err(PakError::TruncatedHeader)
    ));
    assert!(matches!(
        scan_pak_matches_reader(&mut Cursor::new(&[0u8; 15]), &[]),
        Err(PakError::TruncatedHeader)
    ));

    let mut bad_magic = build_pak_header(4, 0, 0, 0, 0);
    bad_magic[0] = b'X';
    assert!(matches!(
        scan_pak_matches(&bad_magic, &[]),
        Err(PakError::InvalidMagic(_))
    ));

    let bad_ver = build_pak_header(3, 0, 0, 0, 0);
    assert!(matches!(
        scan_pak_matches(&bad_ver, &[]),
        Err(PakError::UnsupportedVersion(3))
    ));

    let huge_count = build_pak_header(4, 0, 0, 5_000_000, 0);
    assert!(matches!(
        scan_pak_matches(&huge_count, &[]),
        Err(PakError::EntryCountTooLarge(5_000_000))
    ));
    assert!(matches!(
        scan_pak_matches_reader(&mut Cursor::new(&huge_count), &[]),
        Err(PakError::EntryCountTooLarge(5_000_000))
    ));

    let truncated_table = build_pak_header(4, 0, 0, 2, 0);
    assert!(matches!(
        scan_pak_matches(&truncated_table, &[]),
        Err(PakError::TruncatedEntryTable { .. })
    ));
    assert!(matches!(
        scan_pak_matches_reader(&mut Cursor::new(&truncated_table), &[]),
        Err(PakError::TruncatedEntryTable { .. })
    ));
}

fn build_v10_tex(
    extension: u32,
    width: u16,
    height: u16,
    mip_count: u8,
    img_count: u8,
    mips: &[(u64, u32, u32)],
    payload: &[u8],
) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&TEX_MAGIC.to_le_bytes());
    buf.extend_from_slice(&extension.to_le_bytes());
    buf.extend_from_slice(&width.to_le_bytes());
    buf.extend_from_slice(&height.to_le_bytes());
    buf.push(1); // unk1
    buf.push(2); // unk2
    buf.push(mip_count);
    buf.push(img_count);
    buf.extend_from_slice(&28u32.to_le_bytes()); // tex_type
    buf.extend_from_slice(&(-1i32).to_le_bytes()); // unk6
    buf.extend_from_slice(&3u32.to_le_bytes()); // unk7
    buf.extend_from_slice(&0x10u32.to_le_bytes()); // flags
    assert_eq!(buf.len(), 32);

    for &(offset, pitch, size) in mips {
        buf.extend_from_slice(&offset.to_le_bytes());
        buf.extend_from_slice(&pitch.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    }
    buf.extend_from_slice(payload);
    buf
}

#[test]
fn tex_needs_conversion_checks_magic_and_old_extensions() {
    assert!(!tex_needs_conversion(&[0u8; 31]));
    for ext in [8u32, 10, 11, 190_820_018] {
        let header = build_v10_tex(ext, 64, 64, 0, 1, &[], &[]);
        assert!(tex_needs_conversion(&header));
    }
    let v34 = build_v10_tex(34, 64, 64, 0, 1, &[], &[]);
    assert!(!tex_needs_conversion(&v34));

    let mut bad_magic = build_v10_tex(10, 64, 64, 0, 1, &[], &[]);
    bad_magic[0] = b'Z';
    assert!(!tex_needs_conversion(&bad_magic));
}

#[test]
fn convert_tex_v10_to_v34_rewrites_header_and_shifts_mip_offsets() {
    let payload = b"PIXELDATA_0123456789";
    let v10 = build_v10_tex(
        10,
        256,
        128,
        2,
        1,
        &[(64, 512, 1024), (1088, 256, 256)],
        payload,
    );

    let v34 = convert_tex_v10_to_v34(&v10).unwrap();
    assert_eq!(v34.len(), 40 + 2 * 16 + payload.len());
    assert_eq!(u32::from_le_bytes(v34[0..4].try_into().unwrap()), TEX_MAGIC);
    assert_eq!(u32::from_le_bytes(v34[4..8].try_into().unwrap()), 34);
    assert_eq!(u16::from_le_bytes(v34[8..10].try_into().unwrap()), 256);
    assert_eq!(u16::from_le_bytes(v34[10..12].try_into().unwrap()), 128);
    assert_eq!(v34[12], 1); // unk1
    assert_eq!(v34[13], 2); // unk2
    assert_eq!(v34[14], 1); // swapped img_count
    assert_eq!(v34[15], 32); // mip_count * 16 = 2 * 16
    assert_eq!(u32::from_le_bytes(v34[16..20].try_into().unwrap()), 28);
    assert_eq!(i32::from_le_bytes(v34[20..24].try_into().unwrap()), -1);
    assert_eq!(u32::from_le_bytes(v34[24..28].try_into().unwrap()), 3);
    assert_eq!(u32::from_le_bytes(v34[28..32].try_into().unwrap()), 0x10);
    assert_eq!(u64::from_le_bytes(v34[32..40].try_into().unwrap()), 0); // unk8

    // Mip 0: offset 64 + 8 = 72
    assert_eq!(u64::from_le_bytes(v34[40..48].try_into().unwrap()), 72);
    assert_eq!(u32::from_le_bytes(v34[48..52].try_into().unwrap()), 512);
    assert_eq!(u32::from_le_bytes(v34[52..56].try_into().unwrap()), 1024);

    // Mip 1: offset 1088 + 8 = 1096
    assert_eq!(u64::from_le_bytes(v34[56..64].try_into().unwrap()), 1096);
    assert_eq!(u32::from_le_bytes(v34[64..68].try_into().unwrap()), 256);
    assert_eq!(u32::from_le_bytes(v34[68..72].try_into().unwrap()), 256);

    assert_eq!(&v34[72..], payload);
}

#[test]
fn convert_tex_rejects_truncated_and_invalid_inputs() {
    assert!(matches!(
        convert_tex_v10_to_v34(&[0u8; 31]),
        Err(TexError::TruncatedHeader)
    ));

    let mut bad_magic = build_v10_tex(10, 64, 64, 0, 1, &[], &[]);
    bad_magic[0] = b'X';
    assert!(matches!(
        convert_tex_v10_to_v34(&bad_magic),
        Err(TexError::InvalidMagic(_))
    ));

    let already_v34 = build_v10_tex(34, 64, 64, 0, 1, &[], &[]);
    assert!(matches!(
        convert_tex_v10_to_v34(&already_v34),
        Err(TexError::UnsupportedExtension(34))
    ));

    // Claims 2 mips, only 1 mip header present
    let truncated_mips = build_v10_tex(10, 64, 64, 2, 1, &[(64, 128, 256)], &[]);
    assert!(matches!(
        convert_tex_v10_to_v34(&truncated_mips),
        Err(TexError::TruncatedMipTable { .. })
    ));

    // mip_count = 16 would overflow u8 when multiplied by 16
    let overflow_mips = build_v10_tex(10, 64, 64, 16, 1, &[(0, 0, 0); 16], &[]);
    assert!(matches!(
        convert_tex_v10_to_v34(&overflow_mips),
        Err(TexError::InvalidMipCount(16))
    ));
}
