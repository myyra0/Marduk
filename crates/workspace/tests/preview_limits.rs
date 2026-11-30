//! D02.1/D02.2 bounded offline preview oracle.
//!
//! The archive and image bytes come from the frozen synthetic builders and
//! generated fixtures under `crates/workspace/tests/fixtures/previews`; no game
//! asset is copied.

#[path = "../../archive/tests/fixtures/game_archives.rs"]
#[allow(dead_code)]
mod archive_fixture;
mod support;
#[path = "../../archive/tests/fixtures/mod.rs"]
#[allow(dead_code)]
mod zip_fixture;

use std::fs;

use image::GenericImageView as _;
use marduk_workspace::{
    ArchivePreview, ArchivePreviewEntry, ArchivePreviewFormat, Code, Envelope, FileIndexRequest,
    FileIndexScope, FileIndexView, FileMutation, FileMutationApplyRequest, FileMutationPreview,
    FileMutationPreviewRequest, FileOriginDto, FilePreview, FilePreviewRequest,
    IMAGE_PREVIEW_ENCODED_BYTES, IMAGE_PREVIEW_MAX_DIMENSION, IMAGE_PREVIEW_MAX_PIXELS,
    IMAGE_PREVIEW_SOURCE_BYTES, ModFile, PreviewContent, PreviewUnavailable, Request, Role,
    Snapshot, TEXT_PREVIEW_BYTES, Target,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use support::{Fixture, expect_ok, ok, read, sha256_hex};
use zip_fixture::{ClassicZip, Record};

const TEXT_PATH: &str = "docs/readme.txt";
const HUGE_PATH: &str = "docs/huge.txt";
const TOO_BIG_PATH: &str = "docs/too-big.txt";
const BINARY_PATH: &str = "docs/binary.dds";
const LOOSE_PACKED_PATH: &str = "textures/oracle/witness.nif";
const FOREIGN_PACKED_PATH: &str = "textures/oracle/other.nif";
const BSA_PATH: &str = "Synthetic.bsa";
const ZIP_PATH: &str = "Pack.zip";
const BSA_MEMBER: &str = "textures/oracle/witness.nif";
const BSA_MEMBER_LEN: u64 = 72;

// Synthetic preview fixtures, generated without any game asset. Bytes and
// hashes are recorded in `docs/superpowers/plans/m3/d02-ledger.md`.
const PNG_PATH: &str = "textures/preview/pixel.png";
const JPEG_PATH: &str = "textures/preview/pixel.jpg";
const DDS_PATH: &str = "textures/preview/bc1.dds";
const DX10_PATH: &str = "textures/preview/bc1-dx10.dds";
const BC3_PATH: &str = "textures/preview/bc3.dds";
const CUBEMAP_PATH: &str = "textures/preview/bc1-cubemap.dds";
const ODD_PATH: &str = "textures/preview/bc1-odd.dds";
const TRUNCATED_DDS_PATH: &str = "textures/preview/bc1-truncated.dds";
const OVERSIZED_PATH: &str = "textures/preview/oversized.png";
const TRUNCATED_PNG_PATH: &str = "textures/preview/truncated.png";
const BIG_SOURCE_PATH: &str = "textures/preview/over-budget.png";
const NOISY_PATH: &str = "textures/preview/noisy.dds";
const HUGE_HEADER_DDS_PATH: &str = "textures/preview/huge-header.dds";
const PNG16_SMALL_PATH: &str = "textures/preview/rgba16-small.png";
const PNG16_OVER_PATH: &str = "textures/preview/rgba16-over.png";
const PNG16_RGB_PATH: &str = "textures/preview/rgb16-wide.png";
const BA2_TEXTURE_PATH: &str = "SyntheticTextures.ba2";
const BA2_TEXTURE_MEMBER: &str = "textures/oracle/check.dds";
const IMAGE_ZIP_PATH: &str = "PreviewTextures.zip";
const PACKED_PNG_MEMBER: &str = "textures/preview/packed.png";
const PACKED_HUGE_MEMBER: &str = "textures/preview/packed-huge.png";

const PIXEL_PNG: &[u8] = include_bytes!("fixtures/previews/pixel.png");
const PIXEL_JPEG: &[u8] = include_bytes!("fixtures/previews/pixel.jpg");
const BC1_DDS: &[u8] = include_bytes!("fixtures/previews/bc1.dds");
const BC1_DX10_DDS: &[u8] = include_bytes!("fixtures/previews/bc1-dx10.dds");
const BC3_DDS: &[u8] = include_bytes!("fixtures/previews/bc3.dds");
const BC1_CUBEMAP_DDS: &[u8] = include_bytes!("fixtures/previews/bc1-cubemap.dds");
const BC1_ODD_DDS: &[u8] = include_bytes!("fixtures/previews/bc1-odd.dds");
const BC1_TRUNCATED_DDS: &[u8] = include_bytes!("fixtures/previews/bc1-truncated.dds");
const OVERSIZED_PNG: &[u8] = include_bytes!("fixtures/previews/oversized.png");
const TRUNCATED_PNG: &[u8] = include_bytes!("fixtures/previews/truncated.png");

#[track_caller]
fn result<T: DeserializeOwned>(envelope: Envelope<Value>) -> T {
    assert!(
        envelope.is_ok(),
        "expected an accepted operation, got {envelope:?}"
    );
    serde_json::from_value(expect_ok(envelope)).unwrap()
}

#[track_caller]
fn refusal(envelope: Envelope<Value>, code: Code) {
    assert!(
        matches!(&envelope, Envelope::Error { error } if error.code == code),
        "expected {code:?}, got {envelope:?}"
    );
}

/// Minimal base64 decode for the normalized image payloads.
fn decode_base64(text: &str) -> Vec<u8> {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = Vec::with_capacity(text.len() / 4 * 3);
    let mut accumulator = 0u32;
    let mut bits = 0u8;
    for byte in text.bytes() {
        if byte == b'=' {
            break;
        }
        let value = ALPHABET
            .iter()
            .position(|candidate| *candidate == byte)
            .unwrap_or_else(|| panic!("not base64: {text}")) as u32;
        accumulator = (accumulator << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push((accumulator >> bits) as u8);
        }
    }
    output
}

/// A standard DDS BC1 header for the runtime-generated noisy fixture: the
/// `DDS_PIXELFORMAT` starts at 76, `dwCaps` at 108 and `dwCaps2` at 112.
fn bc1_header(width: u32, height: u32) -> Vec<u8> {
    let mut header = vec![0u8; 128];
    header[0..4].copy_from_slice(b"DDS ");
    header[4..8].copy_from_slice(&124u32.to_le_bytes());
    // dwFlags | height | width | linear size
    header[8..12].copy_from_slice(&0x0008_1007u32.to_le_bytes());
    header[12..16].copy_from_slice(&height.to_le_bytes());
    header[16..20].copy_from_slice(&width.to_le_bytes());
    let top = (width as u64).div_ceil(4) * (height as u64).div_ceil(4) * 8;
    header[20..24].copy_from_slice(&(top as u32).to_le_bytes());
    header[28..32].copy_from_slice(&1u32.to_le_bytes());
    header[76..80].copy_from_slice(&32u32.to_le_bytes());
    header[80..84].copy_from_slice(&4u32.to_le_bytes());
    header[84..88].copy_from_slice(b"DXT1");
    header[108..112].copy_from_slice(&0x1000u32.to_le_bytes());
    header
}

/// A BC1 source whose decoded PNG cannot fit the encoded preview budget.
/// Deterministic so the oracle is reproducible.
fn noisy_bc1() -> Vec<u8> {
    let (width, height) = (2048u32, 2048u32);
    let mut bytes = bc1_header(width, height);
    let blocks = width.div_ceil(4) as usize * height.div_ceil(4) as usize;
    let mut state = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..blocks * 8 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        bytes.push((state >> 33) as u8);
    }
    bytes
}

/// A source larger than the image budget yet still shaped like a PNG.
fn over_budget_png() -> Vec<u8> {
    let mut bytes = PIXEL_PNG.to_vec();
    bytes.resize(IMAGE_PREVIEW_SOURCE_BYTES as usize + 1, 0);
    bytes
}

/// A 16-bit RGBA PNG at `width` x `height`, all transparent black so the
/// source itself stays far below the source budget even when the decoded
/// allocation is over budget.
fn rgba16_png(width: u32, height: u32) -> Vec<u8> {
    let pixels = image::ImageBuffer::<image::Rgba<u16>, _>::new(width, height);
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba16(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// A 16-bit RGB PNG at `width` x `height`. Six packed bytes per pixel fit the
/// decoded budget where the conservative eight-byte RGBA budget does not.
fn rgb16_png(width: u32, height: u32) -> Vec<u8> {
    let pixels = image::ImageBuffer::<image::Rgb<u16>, _>::new(width, height);
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb16(pixels)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// A non-solid 7z whose entries are stored (COPY), so one unrelated block can
/// be damaged in place without changing the container layout.
fn stored_sevenz(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    writer.set_encrypt_header(false);
    writer.set_content_methods(vec![sevenz_rust2::EncoderConfiguration::new(
        sevenz_rust2::EncoderMethod::COPY,
    )]);
    for (name, bytes) in records {
        writer
            .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(*bytes))
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// One stored (COPY) solid block holding every record in order.
fn solid_sevenz(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    writer.set_encrypt_header(false);
    writer.set_content_methods(vec![sevenz_rust2::EncoderConfiguration::new(
        sevenz_rust2::EncoderMethod::COPY,
    )]);
    let entries = records
        .iter()
        .map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(name))
        .collect();
    let readers = records
        .iter()
        .map(|(_, bytes)| sevenz_rust2::SourceReader::new(std::io::Cursor::new(bytes.to_vec())))
        .collect();
    writer.push_archive_entries(entries, readers).unwrap();
    writer.finish().unwrap().into_inner()
}

/// One solid LZMA2 block encoded as independent multi-threaded chunks. A
/// decoder given more than one thread reads whole chunks ahead of the member
/// being returned.
fn solid_sevenz_mt(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    writer.set_encrypt_header(false);
    let options = sevenz_rust2::encoder_options::Lzma2Options::from_level_mt(0, 4, 1 << 20);
    writer.set_content_methods(vec![options.into()]);
    let entries = records
        .iter()
        .map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(name))
        .collect();
    let readers = records
        .iter()
        .map(|(_, bytes)| sevenz_rust2::SourceReader::new(std::io::Cursor::new(bytes.to_vec())))
        .collect();
    writer.push_archive_entries(entries, readers).unwrap();
    writer.finish().unwrap().into_inner()
}

/// A stored (COPY) solid block followed by one stored block per trailing entry.
/// The first block holds more than one stream, so the archive reports as solid
/// while the selected trailing member still lives in its own block.
fn solid_then_independent_sevenz(
    solid: &[(&str, &[u8])],
    independent: &[(&str, &[u8])],
) -> Vec<u8> {
    let mut writer = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
    writer.set_encrypt_header(false);
    writer.set_content_methods(vec![sevenz_rust2::EncoderConfiguration::new(
        sevenz_rust2::EncoderMethod::COPY,
    )]);
    let entries = solid
        .iter()
        .map(|(name, _)| sevenz_rust2::ArchiveEntry::new_file(name))
        .collect();
    let readers = solid
        .iter()
        .map(|(_, bytes)| sevenz_rust2::SourceReader::new(std::io::Cursor::new(bytes.to_vec())))
        .collect();
    writer.push_archive_entries(entries, readers).unwrap();
    for (name, bytes) in independent {
        writer
            .push_archive_entry(sevenz_rust2::ArchiveEntry::new_file(name), Some(*bytes))
            .unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Flip one byte of the stored marker, so that member's block CRC no longer
/// matches while the archive directory stays readable.
fn corrupt_once(mut bytes: Vec<u8>, marker: &[u8]) -> Vec<u8> {
    let at = bytes
        .windows(marker.len())
        .position(|window| window == marker)
        .expect("the stored marker is present");
    bytes[at] ^= 0xff;
    bytes
}

/// A zlib stream for a BSA member whose declared expansion is larger than the
/// source budget.
fn zlib(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

struct Images {
    png: FileOriginDto,
    jpeg: FileOriginDto,
    dds: FileOriginDto,
    dx10: FileOriginDto,
    bc3: FileOriginDto,
    cubemap: FileOriginDto,
    odd: FileOriginDto,
    truncated_dds: FileOriginDto,
    oversized: FileOriginDto,
    truncated_png: FileOriginDto,
    big_source: FileOriginDto,
    noisy: FileOriginDto,
    huge_header_dds: FileOriginDto,
    png16_small: FileOriginDto,
    png16_over: FileOriginDto,
    png16_rgb: FileOriginDto,
    packed_png: FileOriginDto,
    packed_huge: FileOriginDto,
}

struct Lab {
    fixture: Fixture,
    installation: String,
    profile: String,
    scope: FileIndexScope,
    text: FileOriginDto,
    huge: FileOriginDto,
    too_big: FileOriginDto,
    binary: FileOriginDto,
    loose_packed: FileOriginDto,
    packed: ModFile,
    images: Option<Images>,
}

impl Lab {
    fn new() -> Self {
        Self::build(false)
    }

    /// The same workspace plus the synthetic image family, because most tests
    /// do not need its larger fixtures.
    fn with_images() -> Self {
        Self::build(true)
    }

    fn build(images: bool) -> Self {
        let mut fixture = Fixture::new();
        let setup = expect_ok(fixture.workspace.dispatch(Request::setup_from_path(
            fixture.game.to_str().unwrap(),
            None,
        )));
        let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
        let profile = setup["profile"]["id"].as_str().unwrap().to_owned();

        let huge = "a".repeat(TEXT_PREVIEW_BYTES as usize);
        let too_big = "a".repeat(TEXT_PREVIEW_BYTES as usize + 1);
        let text = Self::import(
            &mut fixture,
            &profile,
            "Text",
            &[
                Record::file(TEXT_PATH.as_bytes(), b"alpha\n"),
                Record::file(HUGE_PATH.as_bytes(), huge.as_bytes()),
                Record::file(TOO_BIG_PATH.as_bytes(), too_big.as_bytes()),
                Record::file(BINARY_PATH.as_bytes(), b"DDS \xff\x00\x7f"),
            ],
        );
        let loose = Self::import(
            &mut fixture,
            &profile,
            "Loose",
            &[Record::file(LOOSE_PACKED_PATH.as_bytes(), b"loose\n")],
        );

        let bsa = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
        let pack = ClassicZip::new(&[
            Record::file(b"scripts/a.txt", b"one\n"),
            Record::file(b"scripts/b.txt", b"two!\n"),
        ])
        .bytes;
        let packed = Self::import(
            &mut fixture,
            &profile,
            "Packed",
            &[Record::file(BSA_PATH.as_bytes(), &bsa)],
        );
        fs::write(fixture.game.join("Data").join(BSA_PATH), &bsa).unwrap();
        fs::write(fixture.game.join("Data").join(ZIP_PATH), &pack).unwrap();

        let mut members = vec![
            text.member_id.clone(),
            loose.member_id.clone(),
            packed.member_id.clone(),
        ];
        let mut packed_images = None;
        if images {
            let over = over_budget_png();
            let noisy = noisy_bc1();
            let huge_header = bc1_header(16_384, 16_384);
            let png16_small = rgba16_png(4, 3);
            let png16_over = rgba16_png(4_096, 2_049);
            let png16_rgb = rgb16_png(4_096, 2_049);
            let textures = Self::import(
                &mut fixture,
                &profile,
                "Textures",
                &[
                    Record::file(PNG_PATH.as_bytes(), PIXEL_PNG),
                    Record::file(JPEG_PATH.as_bytes(), PIXEL_JPEG),
                    Record::file(DDS_PATH.as_bytes(), BC1_DDS),
                    Record::file(DX10_PATH.as_bytes(), BC1_DX10_DDS),
                    Record::file(BC3_PATH.as_bytes(), BC3_DDS),
                    Record::file(CUBEMAP_PATH.as_bytes(), BC1_CUBEMAP_DDS),
                    Record::file(ODD_PATH.as_bytes(), BC1_ODD_DDS),
                    Record::file(TRUNCATED_DDS_PATH.as_bytes(), BC1_TRUNCATED_DDS),
                    Record::file(OVERSIZED_PATH.as_bytes(), OVERSIZED_PNG),
                    Record::file(TRUNCATED_PNG_PATH.as_bytes(), TRUNCATED_PNG),
                    Record::file(BIG_SOURCE_PATH.as_bytes(), &over),
                    Record::file(NOISY_PATH.as_bytes(), &noisy),
                    Record::file(HUGE_HEADER_DDS_PATH.as_bytes(), &huge_header),
                    Record::file(PNG16_SMALL_PATH.as_bytes(), &png16_small),
                    Record::file(PNG16_OVER_PATH.as_bytes(), &png16_over),
                    Record::file(PNG16_RGB_PATH.as_bytes(), &png16_rgb),
                ],
            );
            let image_zip = ClassicZip::new(&[
                Record::file(PACKED_PNG_MEMBER.as_bytes(), PIXEL_PNG),
                Record::file(PACKED_HUGE_MEMBER.as_bytes(), &over),
            ])
            .bytes;
            // The mod claims the archive; the game-effective container lives in
            // Data, exactly like the synthetic BSA above. A nested ZIP cannot be
            // stored inside another admitted ZIP, so the claim is a stub record.
            let archive = Self::import(
                &mut fixture,
                &profile,
                "PackedTextures",
                &[Record::file(IMAGE_ZIP_PATH.as_bytes(), PIXEL_PNG)],
            );
            fs::write(fixture.game.join("Data").join(IMAGE_ZIP_PATH), &image_zip).unwrap();
            members.push(textures.member_id.clone());
            members.push(archive.member_id.clone());
            packed_images = Some(archive);
        }

        let view = ok(
            &mut fixture.workspace,
            "profile_view",
            json!({ "profileId": profile }),
        );
        expect_ok(fixture.workspace.dispatch(Request::edit_modlist(
            &profile,
            view["modlistAt"].as_str().unwrap(),
            json!({
                "kind": "set_enabled",
                "memberIds": members,
                "enabled": true,
            }),
        )));

        let view: FileIndexView = result(fixture.workspace.dispatch(Request::file_index(
            &FileIndexRequest {
                installation_id: installation.clone(),
                profile_id: profile.clone(),
            },
        )));
        let origin = |path: &str| Self::origin(&view, path);
        let images = if images {
            let archive = packed_images.as_ref().unwrap();
            let packed = |member: &str| FileOriginDto::Archive {
                member_id: archive.member_id.clone(),
                mod_id: archive.mod_id.clone(),
                archive: Target {
                    role: Role::Data,
                    path: IMAGE_ZIP_PATH.to_owned(),
                },
                entry: member.to_owned(),
            };
            Some(Images {
                png: origin(PNG_PATH),
                jpeg: origin(JPEG_PATH),
                dds: origin(DDS_PATH),
                dx10: origin(DX10_PATH),
                bc3: origin(BC3_PATH),
                cubemap: origin(CUBEMAP_PATH),
                odd: origin(ODD_PATH),
                truncated_dds: origin(TRUNCATED_DDS_PATH),
                oversized: origin(OVERSIZED_PATH),
                truncated_png: origin(TRUNCATED_PNG_PATH),
                big_source: origin(BIG_SOURCE_PATH),
                noisy: origin(NOISY_PATH),
                huge_header_dds: origin(HUGE_HEADER_DDS_PATH),
                png16_small: origin(PNG16_SMALL_PATH),
                png16_over: origin(PNG16_OVER_PATH),
                png16_rgb: origin(PNG16_RGB_PATH),
                packed_png: packed(PACKED_PNG_MEMBER),
                packed_huge: packed(PACKED_HUGE_MEMBER),
            })
        } else {
            None
        };
        Self {
            fixture,
            installation,
            profile,
            scope: view.scope.clone(),
            text: origin(TEXT_PATH),
            huge: origin(HUGE_PATH),
            too_big: origin(TOO_BIG_PATH),
            binary: origin(BINARY_PATH),
            loose_packed: origin(LOOSE_PACKED_PATH),
            packed,
            images,
        }
    }

    fn import(fixture: &mut Fixture, profile: &str, name: &str, records: &[Record<'_>]) -> ModFile {
        let archive = fixture.temp.path().join(format!("{name}.zip"));
        fs::write(&archive, ClassicZip::new(records).bytes).unwrap();
        let at = expect_ok(fixture.workspace.dispatch(Request::status()))["profile"]["revision"]
            .as_str()
            .unwrap()
            .to_owned();
        let preview = expect_ok(fixture.workspace.dispatch(Request::import_preview(
            None,
            archive.to_str(),
            profile,
            &at,
            json!({ "kind": "append", "name": name }),
        )));
        let snapshot: Snapshot = result(
            fixture
                .workspace
                .dispatch(Request::import_apply(preview["id"].as_str().unwrap())),
        );
        let row = snapshot.members.last().unwrap();
        ModFile {
            member_id: row.id.clone(),
            mod_id: row.mod_id.clone(),
            source: records[0]
                .name
                .iter()
                .map(|byte| char::from(*byte))
                .collect(),
        }
    }

    fn mod_file(view: &FileIndexView, path: &str) -> ModFile {
        match &view
            .loose
            .iter()
            .find(|row| row.target.path == path)
            .unwrap_or_else(|| panic!("no loose row for {path}"))
            .winner
        {
            FileOriginDto::Mod(file) => file.clone(),
            other => panic!("{path} is not a mod origin: {other:?}"),
        }
    }

    fn origin(view: &FileIndexView, path: &str) -> FileOriginDto {
        FileOriginDto::Mod(Self::mod_file(view, path))
    }

    fn images(&self) -> &Images {
        self.images
            .as_ref()
            .expect("this lab has no image fixtures")
    }

    fn archive_origin(&self, archive: &str, entry: &str) -> FileOriginDto {
        FileOriginDto::Archive {
            member_id: self.packed.member_id.clone(),
            mod_id: self.packed.mod_id.clone(),
            archive: Target {
                role: Role::Data,
                path: archive.to_owned(),
            },
            entry: entry.to_owned(),
        }
    }

    fn preview(&mut self, generation: u64, origin: &FileOriginDto) -> Envelope<Value> {
        self.fixture
            .workspace
            .dispatch(Request::file_preview(&FilePreviewRequest {
                scope: self.scope.clone(),
                generation,
                origin: origin.clone(),
            }))
    }

    #[track_caller]
    fn preview_ok(&mut self, generation: u64, origin: &FileOriginDto) -> FilePreview {
        result(self.preview(generation, origin))
    }

    fn origin_bytes(&self, file: &ModFile) -> Vec<u8> {
        read(
            &self
                .fixture
                .app
                .join("mods")
                .join(&file.mod_id)
                .join(&file.source),
        )
    }

    fn data_path(&self, relative: &str) -> std::path::PathBuf {
        self.fixture.game.join("Data").join(relative)
    }

    fn write_data(&self, relative: &str, bytes: &[u8]) {
        let path = self.data_path(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    fn text_of(preview: &FilePreview) -> &str {
        match &preview.content {
            PreviewContent::Text { text } => text,
            other => panic!("expected text, got {other:?}"),
        }
    }

    fn reason_of(preview: &FilePreview) -> &PreviewUnavailable {
        match &preview.content {
            PreviewContent::Unavailable { reason } => reason,
            other => panic!("expected an unavailable reason, got {other:?}"),
        }
    }

    fn archive_of(preview: &FilePreview) -> &ArchivePreview {
        match &preview.content {
            PreviewContent::Archive { archive } => archive,
            other => panic!("expected archive metadata, got {other:?}"),
        }
    }

    /// The normalized image payload, decoded from base64.
    fn image_of(preview: &FilePreview) -> (String, u32, u32, Vec<u8>) {
        match &preview.content {
            PreviewContent::Image {
                mime,
                width,
                height,
                bytes,
            } => (mime.clone(), *width, *height, decode_base64(bytes)),
            other => panic!("expected an image, got {other:?}"),
        }
    }

    fn mod_file_of(origin: &FileOriginDto) -> ModFile {
        match origin {
            FileOriginDto::Mod(file) => file.clone(),
            other => panic!("origin is not a mod file: {other:?}"),
        }
    }

    fn text_member(&self) -> String {
        match &self.text {
            FileOriginDto::Mod(file) => file.member_id.clone(),
            other => panic!("text origin is not a mod file: {other:?}"),
        }
    }
}

#[test]
fn text_preview_returns_exact_utf8_and_touches_nothing_outside_it() {
    let mut lab = Lab::new();
    let sentinel = lab.data_path("sentinel.bin");
    fs::write(&sentinel, b"sentinel\n").unwrap();
    let text_origin = lab.text.clone();
    let text_file = match &text_origin {
        FileOriginDto::Mod(file) => file.clone(),
        other => panic!("text origin is not a mod file: {other:?}"),
    };

    let preview = lab.preview_ok(1, &text_origin);

    assert_eq!(preview.scope, lab.scope);
    assert_eq!(preview.generation, 1);
    assert_eq!(preview.origin, text_origin);
    assert_eq!(Lab::text_of(&preview), "alpha\n");
    assert_eq!(read(&sentinel), b"sentinel\n");
    assert_eq!(lab.origin_bytes(&text_file), b"alpha\n");
}

#[test]
fn text_preview_is_capped_at_one_mib_without_reading_the_rest() {
    let mut lab = Lab::new();
    assert_eq!(TEXT_PREVIEW_BYTES, 1_048_576);
    let huge = lab.huge.clone();
    let too_big = lab.too_big.clone();

    let exact = lab.preview_ok(1, &huge);
    assert_eq!(
        Lab::text_of(&exact),
        "a".repeat(TEXT_PREVIEW_BYTES as usize)
    );

    let over = lab.preview_ok(2, &too_big);
    assert_eq!(
        Lab::reason_of(&over),
        &PreviewUnavailable::TextTooLarge {
            limit: TEXT_PREVIEW_BYTES,
            observed: TEXT_PREVIEW_BYTES + 1,
        }
    );
}

#[test]
fn non_utf8_origin_is_unsupported_instead_of_lossy_text() {
    let mut lab = Lab::new();
    let binary = lab.binary.clone();

    let preview = lab.preview_ok(1, &binary);

    assert_eq!(
        Lab::reason_of(&preview),
        &PreviewUnavailable::UnsupportedFormat
    );
}

#[test]
fn ba2_only_title_refuses_a_bsa_before_indexing() {
    let mut fixture = Fixture::new();
    let root = fixture.temp.path().join("Fallout 4");
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("Fallout4.exe"), []).unwrap();
    fs::write(root.join("Data/Fallout4.esm"), []).unwrap();
    let setup = support::expect_ok(
        fixture.send("setup", json!({ "gameKey": "fallout4", "gameDir": root })),
    );
    let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
    let created = support::expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "Format gate" }),
    ));
    let profile = created["profile"]["id"].as_str().unwrap().to_owned();
    support::expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile }),
    ));

    let stub = Lab::import(
        &mut fixture,
        &profile,
        "Stub",
        &[Record::file(b"docs/stub.txt", b"stub\n")],
    );
    let bsa = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    fs::write(root.join("Data").join(BSA_PATH), &bsa).unwrap();
    let view: FileIndexView = result(fixture.workspace.dispatch(Request::file_index(
        &FileIndexRequest {
            installation_id: installation.clone(),
            profile_id: profile.clone(),
        },
    )));
    let origin = FileOriginDto::Archive {
        member_id: stub.member_id,
        mod_id: stub.mod_id,
        archive: Target {
            role: Role::Data,
            path: BSA_PATH.to_owned(),
        },
        entry: BSA_MEMBER.to_owned(),
    };
    let response = fixture
        .workspace
        .dispatch(Request::file_preview(&FilePreviewRequest {
            scope: view.scope,
            generation: 1,
            origin,
        }));
    let error = support::expect_error(response);
    support::expect_code(&error, "UnsupportedTarget");
}

#[test]
fn archive_metadata_lists_admitted_members_and_refuses_a_foreign_selection() {
    let mut lab = Lab::new();
    let bsa = lab.archive_origin(BSA_PATH, BSA_MEMBER);

    let preview = lab.preview_ok(1, &bsa);
    let archive = Lab::archive_of(&preview);
    assert_eq!(
        archive.archive,
        Target {
            role: Role::Data,
            path: BSA_PATH.to_owned(),
        }
    );
    assert_eq!(archive.format, ArchivePreviewFormat::Bsa);
    assert_eq!(archive.version, Some(105));
    assert_eq!(
        archive.entries,
        [ArchivePreviewEntry {
            entry: BSA_MEMBER.to_owned(),
            len: BSA_MEMBER_LEN,
        }]
    );
    assert_eq!(archive.selected, archive.entries[0]);
    assert_eq!(archive.total_bytes, BSA_MEMBER_LEN);

    let pack = lab.archive_origin(ZIP_PATH, "scripts/a.txt");
    let preview = lab.preview_ok(2, &pack);
    let archive = Lab::archive_of(&preview);
    assert_eq!(archive.format, ArchivePreviewFormat::Zip);
    assert_eq!(archive.version, None);
    assert_eq!(
        archive
            .entries
            .iter()
            .map(|entry| (entry.entry.as_str(), entry.len))
            .collect::<Vec<_>>(),
        [("scripts/a.txt", 4), ("scripts/b.txt", 5)]
    );
    assert_eq!(archive.selected.entry, "scripts/a.txt");
    assert_eq!(archive.total_bytes, 9);

    // A loose file with the selected spelling never satisfies a packed origin.
    lab.write_data(FOREIGN_PACKED_PATH, b"loose-other\n");
    let foreign = lab.archive_origin(BSA_PATH, FOREIGN_PACKED_PATH);
    let preview = lab.preview_ok(3, &foreign);
    assert_eq!(Lab::reason_of(&preview), &PreviewUnavailable::WrongMember);
}

#[test]
fn corrupt_unrelated_zip_member_does_not_block_selected_image() {
    let mut lab = Lab::with_images();
    let corrupt = ClassicZip::new(&[
        Record::deflated(
            b"textures/preview/corrupt.bin",
            b"an unrelated member that must not be decoded",
            b"\xff\xff\xff\xff",
        ),
        Record::file(PACKED_PNG_MEMBER.as_bytes(), PIXEL_PNG),
        Record::file(b"docs/readme.txt", b"read me\n"),
    ])
    .bytes;
    lab.write_data("CorruptUnrelated.zip", &corrupt);

    let image = lab.archive_origin("CorruptUnrelated.zip", PACKED_PNG_MEMBER);
    let (mime, width, height, bytes) = Lab::image_of(&lab.preview_ok(1, &image));
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );

    // Metadata listing reads the admitted directory, not unrelated payloads.
    let text = lab.archive_origin("CorruptUnrelated.zip", "docs/readme.txt");
    let preview = lab.preview_ok(2, &text);
    assert_eq!(Lab::archive_of(&preview).selected.entry, "docs/readme.txt");
}

#[test]
fn non_solid_sevenz_selected_image_skips_corrupt_unrelated_block() {
    let mut lab = Lab::with_images();
    const MARKER: &[u8] = b"marduk-unrelated-block-that-must-not-be-decoded";
    let stored = stored_sevenz(&[
        ("textures/preview/corrupt.bin", MARKER),
        (PACKED_PNG_MEMBER, PIXEL_PNG),
        ("textures/preview/trailing.txt", b"trailing\n"),
    ]);
    let reader = sevenz_rust2::ArchiveReader::new(
        std::io::Cursor::new(stored.clone()),
        sevenz_rust2::Password::empty(),
    )
    .unwrap();
    assert!(
        !reader.archive().is_solid,
        "the witness archive must stay non-solid"
    );
    lab.write_data("CorruptUnrelated.7z", &corrupt_once(stored, MARKER));

    let image = lab.archive_origin("CorruptUnrelated.7z", PACKED_PNG_MEMBER);
    let (mime, width, height, bytes) = Lab::image_of(&lab.preview_ok(1, &image));
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );
}

#[test]
fn solid_sevenz_selected_image_skips_damaged_earlier_block() {
    let mut lab = Lab::with_images();
    const MARKER: &[u8] = b"marduk-solid-prefix-block-that-must-not-be-decoded";
    // The first block is solid and damaged; the selected image is its own later
    // block, so reaching it must not decode the earlier block.
    let stored = solid_then_independent_sevenz(
        &[
            ("textures/preview/corrupt-a.bin", MARKER),
            ("textures/preview/corrupt-b.bin", b"second\n"),
        ],
        &[(PACKED_PNG_MEMBER, PIXEL_PNG)],
    );
    let reader = sevenz_rust2::ArchiveReader::new(
        std::io::Cursor::new(stored.clone()),
        sevenz_rust2::Password::empty(),
    )
    .unwrap();
    assert!(reader.archive().is_solid);
    assert_eq!(reader.archive().blocks.len(), 2);
    lab.write_data("SolidEarlier.7z", &corrupt_once(stored, MARKER));

    let image = lab.archive_origin("SolidEarlier.7z", PACKED_PNG_MEMBER);
    let (mime, width, height, bytes) = Lab::image_of(&lab.preview_ok(1, &image));
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );
}

#[test]
fn solid_sevenz_decodes_preceding_entries_in_the_selected_block() {
    let mut lab = Lab::with_images();
    let stored = solid_sevenz(&[
        ("textures/preview/prefix.txt", b"prefix\n"),
        (PACKED_PNG_MEMBER, PIXEL_PNG),
        ("textures/preview/trailing.txt", b"trailing\n"),
    ]);
    lab.write_data("SolidSameBlock.7z", &stored);

    let image = lab.archive_origin("SolidSameBlock.7z", PACKED_PNG_MEMBER);
    let (mime, width, height, _) = Lab::image_of(&lab.preview_ok(1, &image));
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
}

#[test]
fn solid_sevenz_mt_selected_image_ignores_large_trailing_member() {
    let mut lab = Lab::with_images();
    // The trailing member is larger than the 16 MiB image source budget, so a
    // selected-member read that drained or accepted trailing block output would
    // surface as over budget instead of the 4x3 PNG.
    let trailing = vec![0u8; IMAGE_PREVIEW_SOURCE_BYTES as usize + (8 << 20)];
    let stored = solid_sevenz_mt(&[
        (PACKED_PNG_MEMBER, PIXEL_PNG),
        ("textures/preview/trailing-large.bin", trailing.as_slice()),
    ]);
    let reader = sevenz_rust2::ArchiveReader::new(
        std::io::Cursor::new(stored.clone()),
        sevenz_rust2::Password::empty(),
    )
    .unwrap();
    assert!(reader.archive().is_solid);
    assert_eq!(reader.archive().blocks.len(), 1);
    lab.write_data("SolidMtTrailing.7z", &stored);

    let image = lab.archive_origin("SolidMtTrailing.7z", PACKED_PNG_MEMBER);
    let (mime, width, height, bytes) = Lab::image_of(&lab.preview_ok(1, &image));
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );
}

#[test]
fn solid_sevenz_prefix_over_budget_refuses_before_decode() {
    let mut lab = Lab::with_images();
    let prefix = vec![0u8; IMAGE_PREVIEW_SOURCE_BYTES as usize + 1];
    let stored = solid_sevenz(&[
        ("textures/preview/prefix.bin", prefix.as_slice()),
        (PACKED_PNG_MEMBER, PIXEL_PNG),
    ]);
    let reader = sevenz_rust2::ArchiveReader::new(
        std::io::Cursor::new(stored.clone()),
        sevenz_rust2::Password::empty(),
    )
    .unwrap();
    assert!(reader.archive().is_solid);
    lab.write_data("SolidOverBudget.7z", &stored);

    let image = lab.archive_origin("SolidOverBudget.7z", PACKED_PNG_MEMBER);
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(1, &image)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );
}

#[test]
fn oversized_game_archive_member_is_refused_without_reading_it_all() {
    let mut lab = Lab::with_images();
    // The member declares more than the source budget. Its compressed payload
    // is only the PNG header, so a reader that copied to EOF would report the
    // truncated stream as `Corrupt` instead of the budget refusal.
    let compressed = zlib(PIXEL_PNG);
    let bsa = archive_fixture::bsa(
        104,
        0x3,
        r"Textures\Oracle",
        0,
        &[archive_fixture::BsaMember {
            file: "Huge.png",
            hash: 0,
            toggle_compression: true,
            expanded_and_codec: Some((IMAGE_PREVIEW_SOURCE_BYTES as u32 + 1, &compressed)),
            stored: b"",
        }],
    );
    lab.write_data("HugeMember.bsa", &bsa);
    let origin = lab.archive_origin("HugeMember.bsa", "textures/oracle/huge.png");

    assert_eq!(
        Lab::reason_of(&lab.preview_ok(1, &origin)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );
}

#[test]
fn packed_member_never_resolves_the_loose_file_of_the_same_name() {
    let mut lab = Lab::new();
    lab.write_data(LOOSE_PACKED_PATH, b"loose\n");

    let packed = lab.preview_ok(1, &lab.archive_origin(BSA_PATH, BSA_MEMBER));
    let archive = Lab::archive_of(&packed);
    assert_eq!(archive.selected.entry, BSA_MEMBER);
    assert_eq!(archive.selected.len, BSA_MEMBER_LEN);
    assert_ne!(
        archive.selected.len, 6,
        "the loose bytes are not the member"
    );
    assert!(matches!(packed.content, PreviewContent::Archive { .. }));

    let loose_origin = lab.loose_packed.clone();
    let loose = lab.preview_ok(2, &loose_origin);
    assert_eq!(loose.origin, loose_origin);
    assert_eq!(Lab::text_of(&loose), "loose\n");
}

#[test]
fn disappeared_archive_reports_missing_instead_of_substituting_loose_bytes() {
    let mut lab = Lab::new();
    lab.write_data(LOOSE_PACKED_PATH, b"loose\n");
    let archive = lab.archive_origin(BSA_PATH, BSA_MEMBER);
    assert!(matches!(
        lab.preview_ok(1, &archive).content,
        PreviewContent::Archive { .. }
    ));

    fs::remove_file(lab.data_path(BSA_PATH)).unwrap();
    let preview = lab.preview_ok(2, &archive);

    assert_eq!(Lab::reason_of(&preview), &PreviewUnavailable::Missing);
}

#[test]
fn stale_generation_refuses_before_the_archive_is_read() {
    let mut lab = Lab::new();
    let archive = lab.archive_origin(BSA_PATH, BSA_MEMBER);
    assert!(matches!(
        lab.preview_ok(1, &archive).content,
        PreviewContent::Archive { .. }
    ));
    fs::remove_file(lab.data_path(BSA_PATH)).unwrap();

    // The first generation was already answered, so a replay cannot read the
    // vanished archive and turn into a `Missing` result.
    refusal(lab.preview(1, &archive), Code::StalePlan);
    refusal(lab.preview(0, &archive), Code::InvalidRequest);
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &archive)),
        &PreviewUnavailable::Missing
    );
}

#[test]
fn stale_scope_refuses_after_the_reviewed_inventory_changes() {
    let mut lab = Lab::new();
    let text = lab.text.clone();
    assert_eq!(Lab::text_of(&lab.preview_ok(1, &text)), "alpha\n");

    let view = ok(
        &mut lab.fixture.workspace,
        "profile_view",
        json!({ "profileId": lab.profile }),
    );
    expect_ok(lab.fixture.workspace.dispatch(Request::edit_modlist(
        &lab.profile,
        view["modlistAt"].as_str().unwrap(),
        json!({ "kind": "set_enabled", "memberIds": [lab.text_member()], "enabled": false }),
    )));

    refusal(lab.preview(2, &text), Code::StalePlan);
}

#[test]
fn unrelated_inventory_change_still_refuses_stale_scope() {
    let mut lab = Lab::new();
    let text = lab.text.clone();
    assert_eq!(Lab::text_of(&lab.preview_ok(1, &text)), "alpha\n");

    // An unrelated mod gains a loose file between generations. The reviewed
    // scope no longer names the live inventory, so the old review cannot be
    // served even though the requested origin is untouched.
    let unrelated = Lab::mod_file_of(&lab.loose_packed);
    let root = lab.fixture.app.join("mods").join(&unrelated.mod_id);
    let added = root.join("docs/added.txt");
    fs::create_dir_all(added.parent().unwrap()).unwrap();
    fs::write(&added, b"added\n").unwrap();
    refusal(lab.preview(2, &text), Code::StalePlan);

    // A rename is the same inventory mismatch, not a reviewed-snapshot read.
    let renamed = root.join("docs/renamed.txt");
    fs::rename(&added, &renamed).unwrap();
    refusal(lab.preview(3, &text), Code::StalePlan);
}

#[test]
fn unrelated_conflict_after_cache_is_stale_not_invalid() {
    let mut lab = Lab::new();
    let text = lab.text.clone();
    assert_eq!(Lab::text_of(&lab.preview_ok(1, &text)), "alpha\n");

    // An unrelated mod gains a path below a file another mod already owns.
    // Live resolution would now refuse the conflicting target shape, but the
    // reviewed inventory simply stopped matching: this is a stale review.
    let text_file = Lab::mod_file_of(&text);
    let root = lab.fixture.app.join("mods").join(&text_file.mod_id);
    let conflicting = root.join("textures/oracle/witness.nif/child.nif");
    fs::create_dir_all(conflicting.parent().unwrap()).unwrap();
    fs::write(&conflicting, b"conflict\n").unwrap();

    refusal(lab.preview(2, &text), Code::StalePlan);
}

#[test]
fn first_preview_after_selected_loose_file_removed_is_missing() {
    let mut lab = Lab::new();
    let origin = lab.text.clone();
    let file = Lab::mod_file_of(&origin);
    fs::remove_file(
        lab.fixture
            .app
            .join("mods")
            .join(&file.mod_id)
            .join(&file.source),
    )
    .unwrap();

    // No preview has run yet: the file index review is what remembers the
    // reviewed inventory, so its removal is the exact live difference.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(1, &origin)),
        &PreviewUnavailable::Missing
    );
}

#[test]
fn cached_missing_requires_exact_inventory_difference() {
    let mut lab = Lab::new();
    let origin = lab.text.clone();
    let file = Lab::mod_file_of(&origin);
    assert_eq!(Lab::text_of(&lab.preview_ok(1, &origin)), "alpha\n");

    // The reviewed file vanishes, but an unrelated file also appears. Only a
    // removal that exactly explains the inventory difference may report
    // `Missing`; this review is stale instead.
    fs::remove_file(
        lab.fixture
            .app
            .join("mods")
            .join(&file.mod_id)
            .join(&file.source),
    )
    .unwrap();
    let unrelated = Lab::mod_file_of(&lab.loose_packed);
    let root = lab.fixture.app.join("mods").join(&unrelated.mod_id);
    let added = root.join("docs/added.txt");
    fs::create_dir_all(added.parent().unwrap()).unwrap();
    fs::write(&added, b"added\n").unwrap();
    refusal(lab.preview(2, &origin), Code::StalePlan);

    // A rename is still a different inventory, not the selected removal.
    let renamed = root.join("docs/renamed.txt");
    fs::rename(&added, &renamed).unwrap();
    refusal(lab.preview(3, &origin), Code::StalePlan);
}

#[test]
fn text_preview_hands_edits_to_the_reviewed_mutation_route() {
    let mut lab = Lab::new();
    let text_origin = lab.text.clone();
    let text_file = match &text_origin {
        FileOriginDto::Mod(file) => file.clone(),
        other => panic!("text origin is not a mod file: {other:?}"),
    };
    assert_eq!(Lab::text_of(&lab.preview_ok(1, &text_origin)), "alpha\n");

    let request = FileMutationPreviewRequest {
        scope: lab.scope.clone(),
        changes: vec![FileMutation::Replace {
            origin: text_file.clone(),
            expected_sha256: sha256_hex(b"alpha\n"),
            replacement: b"beta\n".to_vec(),
        }],
    };
    let preview: FileMutationPreview = result(
        lab.fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&request)),
    );
    expect_ok(lab.fixture.workspace.dispatch(Request::file_mutation_apply(
        &FileMutationApplyRequest {
            installation_id: lab.installation.clone(),
            plan_id: preview.plan_id,
        },
    )));

    assert_eq!(lab.origin_bytes(&text_file), b"beta\n");
    assert_eq!(Lab::text_of(&lab.preview_ok(2, &text_origin)), "beta\n");

    // The draft written against the pre-edit bytes is refused, not re-applied.
    let stale = FileMutationPreviewRequest {
        scope: lab.scope.clone(),
        changes: vec![FileMutation::Replace {
            origin: text_file,
            expected_sha256: sha256_hex(b"alpha\n"),
            replacement: b"gamma\n".to_vec(),
        }],
    };
    refusal(
        lab.fixture
            .workspace
            .dispatch(Request::file_mutation_preview(&stale)),
        Code::StalePlan,
    );
}

#[test]
fn image_previews_normalize_png_and_jpeg_to_bounded_png() {
    let mut lab = Lab::with_images();
    let sentinel = lab.data_path("preview-sentinel.bin");
    fs::write(&sentinel, b"sentinel\n").unwrap();
    let png = lab.images().png.clone();
    let jpeg = lab.images().jpeg.clone();
    let png_file = Lab::mod_file_of(&png);
    let png_bytes = lab.origin_bytes(&png_file);

    let preview = lab.preview_ok(1, &png);
    assert_eq!(preview.scope, lab.scope);
    assert_eq!(preview.generation, 1);
    assert_eq!(preview.origin, png);
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(decoded.dimensions(), (4, 3));
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(decoded.get_pixel(3, 0).0, [0, 0, 0, 0]);
    assert_eq!(decoded.get_pixel(3, 2).0, [200, 150, 100, 128]);

    let jpeg_preview = lab.preview_ok(2, &jpeg);
    let (mime, width, height, bytes) = Lab::image_of(&jpeg_preview);
    assert_eq!(mime, "image/png", "a JPEG source is normalized to PNG");
    assert_eq!((width, height), (8, 8));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        image::load_from_memory(&bytes).unwrap().dimensions(),
        (8, 8)
    );

    // The payload names no client path and the read changed nothing.
    let json = serde_json::to_string(&preview).unwrap();
    assert!(
        !json.contains("\"path\""),
        "image preview carries no path: {json}"
    );
    assert!(!json.contains(lab.fixture.app.to_str().unwrap()));
    assert_eq!(lab.origin_bytes(&png_file), png_bytes);
    assert_eq!(read(&sentinel), b"sentinel\n");
}

#[test]
fn dds_bc1_previews_normalize_and_every_other_layout_is_unsupported() {
    let mut lab = Lab::with_images();
    let dds = lab.images().dds.clone();
    let dx10 = lab.images().dx10.clone();
    let bc3 = lab.images().bc3.clone();
    let cubemap = lab.images().cubemap.clone();
    let odd = lab.images().odd.clone();
    let truncated = lab.images().truncated_dds.clone();

    let preview = lab.preview_ok(1, &dds);
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (8, 8));
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(decoded.dimensions(), (8, 8));
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(decoded.get_pixel(7, 7).0, [255, 0, 0, 255]);

    // A DX10 header carrying BC1_UNORM is the same frozen format.
    let dx10_preview = lab.preview_ok(2, &dx10);
    let (mime, width, height, bytes) = Lab::image_of(&dx10_preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 4));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );

    // BC3/DXT5, a cubemap layout and sizes the frozen decoder does not admit
    // are refused, never guessed at.
    for (generation, origin) in [(3, bc3), (4, cubemap), (5, odd)] {
        assert_eq!(
            Lab::reason_of(&lab.preview_ok(generation, &origin)),
            &PreviewUnavailable::UnsupportedFormat
        );
    }

    // A truncated top mip is corrupt, not an unsupported format. The fixture
    // itself must still carry the standard header (dwCaps at 108), otherwise
    // the old offset bug could hide behind the Corrupt reason.
    assert_ne!(
        u32::from_le_bytes(BC1_TRUNCATED_DDS[108..112].try_into().unwrap()) & 0x1000,
        0
    );
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(6, &truncated)),
        &PreviewUnavailable::Corrupt
    );
}

#[test]
fn oversized_header_only_dds_is_too_large_not_corrupt() {
    let mut lab = Lab::with_images();
    let origin = lab.images().huge_header_dds.clone();

    // The declared edge exceeds the bound and the mip payload is absent. The
    // dimension check runs before the mip-length check, so this is a size
    // refusal rather than a corrupt chain.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(1, &origin)),
        &PreviewUnavailable::ImageTooLarge {
            width: 16_384,
            height: 16_384,
        }
    );
}

#[test]
fn sixteen_bit_png_is_normalized_or_limited_without_corrupt() {
    let mut lab = Lab::with_images();
    let small = lab.images().png16_small.clone();
    let over = lab.images().png16_over.clone();

    // A small 16-bit source decodes and is normalized to an 8-bit PNG.
    let preview = lab.preview_ok(1, &small);
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(bytes[24], 8, "normalized PNG is 8-bit");
    assert_eq!(bytes[25], 6, "normalized PNG is RGBA");

    // 4096x2049 16-bit RGBA needs 8 bytes per pixel, over the 64 MiB allocation
    // budget. It is refused before decode, not reported as corrupt.
    assert!(u64::from(4_096u32) * u64::from(2_049u32) > 8 << 20);
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &over)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );

    // RGB16 packs six bytes per pixel, which would fit the same dimensions, but
    // a decoder can still expand a 16-bit source to RGBA16. Budget every
    // 16-bit PNG at eight bytes so the refusal is a limit, never `Corrupt`.
    let rgb = lab.images().png16_rgb.clone();
    assert!(u64::from(4_096u32) * u64::from(2_049u32) * 6 <= IMAGE_PREVIEW_MAX_PIXELS * 4);
    assert!(u64::from(4_096u32) * u64::from(2_049u32) * 8 > IMAGE_PREVIEW_MAX_PIXELS * 4);
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(3, &rgb)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );
}

#[test]
fn loose_standard_header_dds_previews_independently_of_an_archive() {
    let mut lab = Lab::with_images();

    // The committed fixture carries the standard DDS_HEADER layout the archive
    // texture normalizer also writes: DDS_PIXELFORMAT at 76, dwCaps at 108 and
    // dwCaps2 at 112. A header check at any other offset refuses this source.
    assert_eq!(&BC1_DDS[0..4], b"DDS ");
    assert_eq!(u32::from_le_bytes(BC1_DDS[4..8].try_into().unwrap()), 124);
    assert_eq!(BC1_DDS[84..88], *b"DXT1");
    assert_eq!(
        u32::from_le_bytes(BC1_DDS[76..80].try_into().unwrap()),
        32,
        "DDS_PIXELFORMAT.dwSize"
    );
    assert_eq!(
        u32::from_le_bytes(BC1_DDS[104..108].try_into().unwrap()),
        0,
        "dwABitMask is not dwCaps"
    );
    assert_ne!(
        u32::from_le_bytes(BC1_DDS[108..112].try_into().unwrap()) & 0x1000,
        0,
        "DDSCAPS_TEXTURE at 108"
    );
    assert_eq!(
        u32::from_le_bytes(BC1_DDS[112..116].try_into().unwrap()),
        0,
        "dwCaps2 at 112"
    );

    let dds = lab.images().dds.clone();
    let preview = lab.preview_ok(1, &dds);
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (8, 8));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgba8();
    assert_eq!(decoded.dimensions(), (8, 8));
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
}

#[test]
fn image_previews_fail_visibly_beyond_their_frozen_budgets() {
    let mut lab = Lab::with_images();
    assert_eq!(IMAGE_PREVIEW_SOURCE_BYTES, 16 << 20);
    assert_eq!(IMAGE_PREVIEW_MAX_DIMENSION, 8_192);
    assert_eq!(IMAGE_PREVIEW_MAX_PIXELS, 16 << 20);
    assert_eq!(IMAGE_PREVIEW_ENCODED_BYTES, 8 << 20);
    assert_eq!(IMAGE_PREVIEW_MAX_PIXELS * 4, 64 << 20, "decoded RGBA bound");
    let oversized = lab.images().oversized.clone();
    let truncated = lab.images().truncated_png.clone();
    let big_source = lab.images().big_source.clone();
    let noisy = lab.images().noisy.clone();

    // The declared 100000x100000 header fails before a decode buffer exists.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(1, &oversized)),
        &PreviewUnavailable::ImageTooLarge {
            width: 100_000,
            height: 100_000,
        }
    );

    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &truncated)),
        &PreviewUnavailable::Corrupt
    );

    // A source over the byte budget is refused before it is read whole.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(3, &big_source)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );

    // A valid 2048x2048 BC1 decode whose normalized PNG cannot fit the
    // encoded budget is refused, not returned in part.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(4, &noisy)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::PreviewBytes,
        }
    );
}

#[test]
fn packed_image_previews_bind_the_admitted_archive_member() {
    let mut lab = Lab::with_images();
    let packed = lab.images().packed_png.clone();
    let huge = lab.images().packed_huge.clone();

    let preview = lab.preview_ok(1, &packed);
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (4, 3));
    assert_eq!(
        image::load_from_memory(&bytes)
            .unwrap()
            .to_rgba8()
            .get_pixel(0, 0)
            .0,
        [255, 0, 0, 255]
    );

    // One packed member over the source budget is refused, and the archive
    // itself is still the only origin.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &huge)),
        &PreviewUnavailable::LimitExceeded {
            kind: marduk_workspace::LimitKindDto::ImageBytes,
        }
    );

    let absent = FileOriginDto::Archive {
        member_id: match &packed {
            FileOriginDto::Archive { member_id, .. } => member_id.clone(),
            other => panic!("not an archive origin: {other:?}"),
        },
        mod_id: match &packed {
            FileOriginDto::Archive { mod_id, .. } => mod_id.clone(),
            other => panic!("not an archive origin: {other:?}"),
        },
        archive: Target {
            role: Role::Data,
            path: IMAGE_ZIP_PATH.to_owned(),
        },
        entry: "textures/preview/absent.png".to_owned(),
    };
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(3, &absent)),
        &PreviewUnavailable::WrongMember
    );

    fs::remove_file(lab.data_path(IMAGE_ZIP_PATH)).unwrap();
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(4, &packed)),
        &PreviewUnavailable::Missing
    );
}

#[test]
fn ba2_texture_member_image_preview() {
    let mut fixture = Fixture::new();
    let root = fixture.temp.path().join("Fallout 4");
    fs::create_dir_all(root.join("Data")).unwrap();
    fs::write(root.join("Fallout4.exe"), []).unwrap();
    fs::write(root.join("Data/Fallout4.esm"), []).unwrap();
    let setup = support::expect_ok(
        fixture.send("setup", json!({ "gameKey": "fallout4", "gameDir": root })),
    );
    let installation = setup["installation"]["id"].as_str().unwrap().to_owned();
    let created = support::expect_ok(fixture.send(
        "create_profile",
        json!({ "installationId": installation, "name": "BA2 preview" }),
    ));
    let profile = created["profile"]["id"].as_str().unwrap().to_owned();
    support::expect_ok(fixture.send(
        "select_profile",
        json!({ "installationId": installation, "profileId": profile }),
    ));
    let stub = Lab::import(
        &mut fixture,
        &profile,
        "Stub",
        &[Record::file(b"docs/stub.txt", b"stub\n")],
    );
    // A BA2 v1 DX10 texture member: the archive normalizer synthesizes the
    // standard DDS header (dwCaps at 108, dwCaps2 at 112) around the mip chain.
    fs::write(
        root.join("Data").join(BA2_TEXTURE_PATH),
        archive_fixture::dx10(),
    )
    .unwrap();
    let view: FileIndexView = result(fixture.workspace.dispatch(Request::file_index(
        &FileIndexRequest {
            installation_id: installation.clone(),
            profile_id: profile.clone(),
        },
    )));
    let origin = |entry: &str| FileOriginDto::Archive {
        member_id: stub.member_id.clone(),
        mod_id: stub.mod_id.clone(),
        archive: Target {
            role: Role::Data,
            path: BA2_TEXTURE_PATH.to_owned(),
        },
        entry: entry.to_owned(),
    };
    let mut run_preview = |generation: u64, origin: FileOriginDto| -> FilePreview {
        result(
            fixture
                .workspace
                .dispatch(Request::file_preview(&FilePreviewRequest {
                    scope: view.scope.clone(),
                    generation,
                    origin,
                })),
        )
    };

    let texture = origin(BA2_TEXTURE_MEMBER);
    let preview = run_preview(1, texture.clone());
    assert_eq!(preview.origin, texture);
    // A standard-header BA2 texture decodes; `image_of` would panic on the
    // `Corrupt` unavailability the old offset check produced.
    let (mime, width, height, bytes) = Lab::image_of(&preview);
    assert_eq!(mime, "image/png");
    assert_eq!((width, height), (8, 4));
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(
        image::load_from_memory(&bytes).unwrap().dimensions(),
        (8, 4)
    );

    // The member stays bound to the packed origin: a foreign selection is
    // refused instead of falling back to the archive metadata view.
    let absent = origin("textures/oracle/absent.dds");
    assert_eq!(
        Lab::reason_of(&run_preview(2, absent)),
        &PreviewUnavailable::WrongMember
    );
}

#[test]
fn superseded_image_preview_refuses_before_any_decode() {
    let mut lab = Lab::with_images();
    let origin = lab.images().png.clone();
    let file = Lab::mod_file_of(&origin);
    assert_eq!(Lab::image_of(&lab.preview_ok(1, &origin)).0, "image/png");

    // Replace the reviewed origin's bytes with a malformed PNG after the
    // generation was answered: the replay is refused before it can decode.
    let path = lab
        .fixture
        .app
        .join("mods")
        .join(&file.mod_id)
        .join(&file.source);
    let mut corrupted = b"\x89PNG\r\n\x1a\n".to_vec();
    corrupted.resize(64, 0xff);
    fs::write(&path, &corrupted).unwrap();

    refusal(lab.preview(1, &origin), Code::StalePlan);
    refusal(lab.preview(0, &origin), Code::InvalidRequest);
    assert_eq!(
        read(&path),
        corrupted,
        "a preview never rewrites its source"
    );

    // A fresh generation reads the new bytes and reports them as corrupt.
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &origin)),
        &PreviewUnavailable::Corrupt
    );

    let view = ok(
        &mut lab.fixture.workspace,
        "profile_view",
        json!({ "profileId": lab.profile }),
    );
    expect_ok(lab.fixture.workspace.dispatch(Request::edit_modlist(
        &lab.profile,
        view["modlistAt"].as_str().unwrap(),
        json!({ "kind": "set_enabled", "memberIds": [file.member_id], "enabled": false }),
    )));
    refusal(lab.preview(3, &origin), Code::StalePlan);
}

#[test]
fn image_preview_reports_missing_and_never_writes_the_source() {
    let mut lab = Lab::with_images();
    let origin = lab.images().dds.clone();
    let file = Lab::mod_file_of(&origin);
    let before = lab.origin_bytes(&file);
    assert_eq!(Lab::image_of(&lab.preview_ok(1, &origin)).0, "image/png");
    assert_eq!(
        lab.origin_bytes(&file),
        before,
        "the DDS source is unchanged"
    );

    let path = lab
        .fixture
        .app
        .join("mods")
        .join(&file.mod_id)
        .join(&file.source);
    fs::remove_file(&path).unwrap();
    assert_eq!(
        Lab::reason_of(&lab.preview_ok(2, &origin)),
        &PreviewUnavailable::Missing
    );
}
