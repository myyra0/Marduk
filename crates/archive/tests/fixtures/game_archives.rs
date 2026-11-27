pub const BSA_ZLIB: &[u8] = b"\x78\xda\x2b\xce\xae\x2c\xca\xcc\xd5\xcd\x49\x55\x28\x48\
    \xac\xcc\xc9\x4f\x4c\xe1\x02\x00\x43\x64\x06\xb2";
pub const BSA_LZ4: &[u8] =
    b"\x04\x22\x4d\x18\x60\x40\x82\x1d\x00\x00\x00\xff\x03skyrim-se payload\n\x12\x00\x1e\x50load\n\0\0\0\0";
pub const GNRL_ZLIB: &[u8] = b"\x78\xda\x4b\x4f\xcd\x4b\x2d\x4a\xcc\x51\x28\x48\
    \xac\xcc\xc9\x4f\x4c\xe1\x02\x00\x35\x35\x05\xf3";
pub const MIP_ZLIB: &[u8] = b"\x78\xda\xcb\xcd\x2c\xd0\xcd\xcf\x4b\x55\x04\x00\x0d\xc1\x02\xd7";
pub const GNRL_DATA: usize = 24 + 2 * 36;

pub struct BsaMember<'a> {
    pub file: &'a str,
    pub hash: u64,
    pub toggle_compression: bool,
    pub expanded_and_codec: Option<(u32, &'a [u8])>,
    pub stored: &'a [u8],
}

pub fn bsa(
    version: u32,
    flags: u32,
    folder: &str,
    folder_hash: u64,
    members: &[BsaMember],
) -> Vec<u8> {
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

pub fn bsa104() -> Vec<u8> {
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

pub fn bsa105(codec: &[u8]) -> Vec<u8> {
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

pub fn ba2_header(tag: &[u8; 4], count: u32, names_at: u64) -> Vec<u8> {
    let mut out = b"BTDX\x01\0\0\0".to_vec();
    out.extend(tag);
    out.extend(count.to_le_bytes());
    out.extend(names_at.to_le_bytes());
    out
}

pub fn ba2_name(out: &mut Vec<u8>, name: &str) {
    out.extend((name.len() as u16).to_le_bytes());
    out.extend(name.as_bytes());
}

pub fn gnrl(names: [&str; 2], expanded: u32) -> Vec<u8> {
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

pub const GNRL_NAMES: [&str; 2] = [r"Scripts\Oracle\Sample.pex", r"Scripts\Oracle\Raw.pex"];

pub fn dx10() -> Vec<u8> {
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
pub fn dx10_texture(dxgi: u8, flags: u8, tile_mode: u8) -> Vec<u8> {
    let mut bytes = dx10();
    bytes[45] = dxgi;
    bytes[46] = flags;
    bytes[47] = tile_mode;
    bytes
}

pub fn expected_dds() -> Vec<u8> {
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
