//! Synthetic LSPK v15/v16/v18 witnesses. The byte builders below are the
//! oracle; the reader must not infer a version from the `.pak` suffix.

use std::io::Cursor;

use marduk_archive::{
    LspkError, LspkMetadata, LspkModule, M1_ZIP_LIMITS, read_lspk_metadata,
    read_lspk_metadata_with_builtin_folders,
};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

const MODULE_XML: &str = concat!(
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
    "<save>\n",
    "  <version major=\"4\" minor=\"8\" revision=\"0\" build=\"100\"/>\n",
    "  <region id=\"ModuleSettings\">\n",
    "    <node id=\"root\">\n",
    "      <children>\n",
    "        <node id=\"ModuleInfo\">\n",
    "          <attribute id=\"Author\" type=\"LSString\" value=\"Fixture Author\"/>\n",
    "          <attribute id=\"Folder\" type=\"LSString\" value=\"TestMod\"/>\n",
    "          <attribute id=\"Name\" type=\"LSString\" value=\"Test Mod &amp; Friends\"/>\n",
    "          <attribute id=\"UUID\" type=\"FixedString\" value=\"20202020-0000-4000-8000-00000000000a\"/>\n",
    "          <attribute id=\"Version64\" type=\"int64\" value=\"36028797018963968\"/>\n",
    "        </node>\n",
    "      </children>\n",
    "    </node>\n",
    "  </region>\n",
    "</save>\n",
);

const OTHER_MODULE_XML: &str = concat!(
    "<save><region id=\"ModuleSettings\"><node id=\"root\"><children>",
    "<node id=\"ModuleInfo\">",
    "<attribute id=\"Folder\" type=\"LSString\" value=\"Other\"/>",
    "<attribute id=\"Name\" type=\"LSString\" value=\"Other\"/>",
    "<attribute id=\"UUID\" type=\"FixedString\" value=\"20202020-0000-4000-8000-00000000000b\"/>",
    "</node>",
    "</children></node></region></save>",
);

const STOCK_XML: &str = concat!(
    "<save><region id=\"ModuleSettings\"><node id=\"root\"><children>",
    "<node id=\"ModuleInfo\">",
    "<attribute id=\"Folder\" type=\"LSString\" value=\"GustavX\"/>",
    "<attribute id=\"Name\" type=\"LSString\" value=\"GustavX\"/>",
    "<attribute id=\"UUID\" type=\"FixedString\" value=\"cb555efe-2d9e-131f-8195-a89329d218ea\"/>",
    "</node>",
    "</children></node></region></save>",
);

#[derive(Clone, Copy)]
struct Entry<'a> {
    name: &'a str,
    payload: &'a [u8],
    method: u8,
    /// Overrides the declared expanded size; stored entries declare `0`.
    hint: Option<u64>,
}

fn compressed(payload: &[u8], method: u8) -> Vec<u8> {
    match method {
        0 => payload.to_vec(),
        1 => {
            use std::io::Write;
            let mut encoder =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(payload).unwrap();
            encoder.finish().unwrap()
        }
        2 | 3 => {
            if method == 3 {
                compress_to_vec(Cursor::new(payload), CompressionLevel::Fastest)
            } else {
                lz4::block::compress(payload, None, false).unwrap()
            }
        }
        _ => payload.to_vec(),
    }
}

fn write_name(row: &mut [u8], name: &str) {
    assert!(name.len() < 256);
    row[..name.len()].copy_from_slice(name.as_bytes());
}

fn build(version: u32, entries: &[Entry<'_>]) -> Vec<u8> {
    let header_len = if version == 15 { 24 } else { 40 };
    let entry_size = if version == 15 || version == 16 {
        296
    } else {
        272
    };

    let payloads: Vec<Vec<u8>> = entries
        .iter()
        .map(|entry| compressed(entry.payload, entry.method))
        .collect();
    let mut table = vec![0u8; entry_size * entries.len()];
    let mut payload_offset = header_len as u64;
    for (index, entry) in entries.iter().enumerate() {
        let row = &mut table[index * entry_size..(index + 1) * entry_size];
        write_name(row, entry.name);
        let size = payloads[index].len();
        // LSLib writes 0 for stored entries; the decoder must not compare it.
        let expanded = entry.hint.unwrap_or(if entry.method == 0 {
            0
        } else {
            entry.payload.len() as u64
        });
        if version == 15 || version == 16 {
            row[256..264].copy_from_slice(&payload_offset.to_le_bytes());
            row[264..272].copy_from_slice(&(size as u64).to_le_bytes());
            row[272..280].copy_from_slice(&expanded.to_le_bytes());
            row[280..284].copy_from_slice(&0u32.to_le_bytes());
            row[284..288].copy_from_slice(&(entry.method as u32).to_le_bytes());
        } else {
            row[256..260].copy_from_slice(&((payload_offset as u32).to_le_bytes()));
            row[260..262].copy_from_slice(&(((payload_offset >> 32) as u16).to_le_bytes()));
            row[262] = 0;
            row[263] = entry.method;
            row[264..268].copy_from_slice(&(size as u32).to_le_bytes());
            row[268..272].copy_from_slice(&(expanded as u32).to_le_bytes());
        }
        payload_offset += size as u64;
    }

    let list = lz4::block::compress(&table, None, false).unwrap();
    let file_list_offset = payload_offset;
    let mut bytes = vec![0u8; header_len];
    bytes[0..4].copy_from_slice(b"LSPK");
    bytes[4..8].copy_from_slice(&version.to_le_bytes());
    bytes[8..16].copy_from_slice(&file_list_offset.to_le_bytes());
    bytes[16..20].copy_from_slice(&((8 + list.len()) as u32).to_le_bytes());
    if version == 15 {
        bytes[20..22].copy_from_slice(&1u16.to_le_bytes());
        bytes[22] = 0;
        bytes[23] = 0;
    } else {
        bytes[20..22].copy_from_slice(&1u16.to_le_bytes());
        bytes[22] = 0;
        bytes[23] = 0;
    }
    for payload in &payloads {
        bytes.extend_from_slice(payload);
    }
    assert_eq!(bytes.len() as u64, file_list_offset);
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(list.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&list);
    bytes
}

fn read(bytes: &[u8]) -> Result<LspkMetadata, LspkError> {
    read_lspk_metadata(Cursor::new(bytes), M1_ZIP_LIMITS)
}

fn read_with_builtins(bytes: &[u8]) -> Result<LspkMetadata, LspkError> {
    read_lspk_metadata_with_builtin_folders(Cursor::new(bytes), M1_ZIP_LIMITS, &["GustavX"])
}

fn module() -> LspkModule {
    LspkModule {
        uuid: "20202020-0000-4000-8000-00000000000a".into(),
        name: "Test Mod & Friends".into(),
        folder: "TestMod".into(),
        author: "Fixture Author".into(),
        version64: Some(36_028_797_018_963_968),
    }
}

#[test]
fn every_reviewed_version_decodes_zlib_lz4_and_zstd_module_chunks() {
    for version in [15, 16, 18] {
        for method in [1, 2, 3] {
            let bytes = build(
                version,
                &[
                    Entry {
                        name: "Mods/TestMod/meta.lsx",
                        payload: MODULE_XML.as_bytes(),
                        method,
                        hint: None,
                    },
                    Entry {
                        name: "Public/TestMod/asset.lsf",
                        payload: b"asset",
                        method: 0,
                        hint: None,
                    },
                ],
            );
            assert_eq!(
                read(&bytes),
                Ok(LspkMetadata {
                    version,
                    module: Some(module()),
                    has_asset_files: true,
                }),
                "v{version} method {method}"
            );
        }
    }
}

#[test]
fn stored_chunks_and_a_meta_only_package_are_reported_without_assets() {
    for version in [15, 16, 18] {
        let bytes = build(
            version,
            &[Entry {
                name: "Mods/TestMod/meta.lsx",
                payload: MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            }],
        );
        assert_eq!(
            read(&bytes),
            Ok(LspkMetadata {
                version,
                module: Some(module()),
                has_asset_files: false,
            }),
            "v{version}"
        );
    }
}

#[test]
fn stored_entries_with_a_zero_expanded_size_decode() {
    for version in [15, 16, 18] {
        let bytes = build(
            version,
            &[Entry {
                name: "Mods/TestMod/meta.lsx",
                payload: MODULE_XML.as_bytes(),
                method: 0,
                hint: Some(0),
            }],
        );
        assert_eq!(
            read(&bytes),
            Ok(LspkMetadata {
                version,
                module: Some(module()),
                has_asset_files: false,
            }),
            "v{version}"
        );
    }
}

#[test]
fn a_wrong_lz4_size_hint_still_yields_the_metadata() {
    for version in [15, 16, 18] {
        let payload = MODULE_XML.as_bytes();
        let bytes = build(
            version,
            &[Entry {
                name: "Mods/TestMod/meta.lsx",
                payload,
                method: 2,
                hint: Some(payload.len() as u64 / 2),
            }],
        );
        assert_eq!(
            read(&bytes),
            Ok(LspkMetadata {
                version,
                module: Some(module()),
                has_asset_files: false,
            }),
            "v{version}"
        );
    }
}

#[test]
fn a_package_without_module_metadata_is_an_override_with_assets() {
    for version in [15, 16, 18] {
        let bytes = build(
            version,
            &[Entry {
                name: "Public/Shared/asset.lsf",
                payload: b"override",
                method: 0,
                hint: None,
            }],
        );
        assert_eq!(
            read(&bytes),
            Ok(LspkMetadata {
                version,
                module: None,
                has_asset_files: true,
            }),
            "v{version}"
        );
    }
}

#[test]
fn the_mods_folder_meta_wins_over_an_unanchored_meta() {
    let bytes = build(
        18,
        &[
            Entry {
                name: "Public/Other/meta.lsx",
                payload: OTHER_MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            },
            Entry {
                name: "Mods/TestMod/meta.lsx",
                payload: MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            },
        ],
    );
    assert_eq!(
        read(&bytes).map(|metadata| metadata.module),
        Ok(Some(module()))
    );
}

#[test]
fn an_authored_meta_wins_over_a_stock_meta_in_the_same_package() {
    let bytes = build(
        18,
        &[
            Entry {
                name: "Mods/GustavX/meta.lsx",
                payload: STOCK_XML.as_bytes(),
                method: 0,
                hint: None,
            },
            Entry {
                name: "Mods/TestMod/meta.lsx",
                payload: MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            },
        ],
    );
    assert_eq!(
        read_with_builtins(&bytes).map(|metadata| metadata.module),
        Ok(Some(module()))
    );
}

#[test]
fn two_authored_metas_are_refused_as_ambiguous() {
    let bytes = build(
        18,
        &[
            Entry {
                name: "Mods/TestMod/meta.lsx",
                payload: MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            },
            Entry {
                name: "Mods/Other/meta.lsx",
                payload: OTHER_MODULE_XML.as_bytes(),
                method: 0,
                hint: None,
            },
        ],
    );
    assert_eq!(read_with_builtins(&bytes), Err(LspkError::InvalidMetadata));
}

#[test]
fn non_lspk_json_and_short_headers_are_refused_by_signature() {
    assert_eq!(read(b"{\"not\":\"a pak\"}"), Err(LspkError::NotLspk));
    assert_eq!(read(b"LSPK"), Err(LspkError::Truncated));
    assert_eq!(read(b"LSPK\x12\x00\x00\x00"), Err(LspkError::Truncated));
}

#[test]
fn unknown_versions_are_refused_instead_of_using_the_v18_layout() {
    let mut bytes = build(18, &[]);
    bytes[4..8].copy_from_slice(&19u32.to_le_bytes());
    assert_eq!(
        read(&bytes),
        Err(LspkError::UnsupportedVersion { version: 19 })
    );
    let mut bytes = build(18, &[]);
    bytes[4..8].copy_from_slice(&17u32.to_le_bytes());
    assert_eq!(
        read(&bytes),
        Err(LspkError::UnsupportedVersion { version: 17 })
    );
}

#[test]
fn file_list_and_payload_extents_are_bounded_before_decompression() {
    let bytes = build(18, &[]);
    let mut outside = bytes.clone();
    outside[8..16].copy_from_slice(&u64::MAX.to_le_bytes());
    assert_eq!(read(&outside), Err(LspkError::OutOfBounds));

    let mut huge_list = bytes.clone();
    huge_list[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(read(&huge_list), Err(LspkError::OutOfBounds));

    let truncated = &bytes[..bytes.len() - 1];
    assert_eq!(read(truncated), Err(LspkError::OutOfBounds));

    let mut oversized_count = build(18, &[]);
    let offset = u32::from_le_bytes(oversized_count[8..12].try_into().unwrap()) as usize;
    oversized_count[offset..offset + 4]
        .copy_from_slice(&(M1_ZIP_LIMITS.max_entries as u32 + 1).to_le_bytes());
    assert_eq!(read(&oversized_count), Err(LspkError::LimitExceeded));
}

#[test]
fn a_meta_entry_that_points_outside_the_archive_is_refused() {
    let mut bytes = build(
        18,
        &[Entry {
            name: "Mods/TestMod/meta.lsx",
            payload: MODULE_XML.as_bytes(),
            method: 0,
            hint: None,
        }],
    );
    let file_list_offset = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let compressed_size = u32::from_le_bytes(
        bytes[file_list_offset + 4..file_list_offset + 8]
            .try_into()
            .unwrap(),
    ) as usize;
    let list = &bytes[file_list_offset + 8..file_list_offset + 8 + compressed_size];
    let mut table = lz4::block::decompress(list, Some(272)).unwrap();
    table[256..260].copy_from_slice(&u32::MAX.to_le_bytes());
    let list = lz4::block::compress(&table, None, false).unwrap();
    bytes.truncate(file_list_offset);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(list.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&list);
    bytes[16..20].copy_from_slice(&((8 + list.len()) as u32).to_le_bytes());
    assert_eq!(read(&bytes), Err(LspkError::OutOfBounds));
}

#[test]
fn unsupported_compression_and_malformed_metadata_are_not_overrides() {
    let bytes = build(
        18,
        &[Entry {
            name: "Mods/TestMod/meta.lsx",
            payload: MODULE_XML.as_bytes(),
            method: 7,
            hint: None,
        }],
    );
    assert_eq!(
        read(&bytes),
        Err(LspkError::UnsupportedCompression { method: 7 })
    );

    let bytes = build(
        18,
        &[Entry {
            name: "Mods/TestMod/meta.lsx",
            payload: b"<save><region/></save>",
            method: 0,
            hint: None,
        }],
    );
    assert_eq!(read(&bytes), Err(LspkError::InvalidMetadata));
}
