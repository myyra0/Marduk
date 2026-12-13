//! Bounded, read-only file previews.
//!
//! A preview names an origin from a reviewed [`FileIndexView`](crate::FileIndexView)
//! and returns a typed payload or an explicit unsupported/limit reason. It never
//! writes a source file: text editing is the C01 file-mutation review, and this
//! module only reads the exact origin the client selected. The client supplies
//! an origin ID and a preview generation, never a filesystem path.
//!
//! Images are normalized to PNG so a client never decodes an arbitrary source
//! format. The frozen family is PNG, JPEG and DDS BC1/DXT1 with a linear mip
//! layout; every other DDS layout is `UnsupportedFormat`, not guessed. Declared
//! dimensions are checked against [`IMAGE_PREVIEW_MAX_DIMENSION`] and
//! [`IMAGE_PREVIEW_MAX_PIXELS`] before any decode buffer is allocated, and the
//! source is capped by [`IMAGE_PREVIEW_SOURCE_BYTES`] both as a loose file and
//! as one admitted archive member. Non-strict decoder allocation limits are a
//! second line of defence, never the hard bound.
//!
//! Contract: `docs/contracts/m3-previews.md`.

use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use marduk_archive::{
    admit_archive_file, index_game_archive, AdmittedArchive, ArchiveError, ArchiveFormat,
    ArchiveLimits, GameArchiveError, GameArchiveFormat, GameArchiveIndex,
};
use marduk_core::{import::LimitKind, targets::RelativePath};
use marduk_games::features::bethesda::ArchiveFormat as BethesdaArchiveFormat;
use marduk_games::ArchiveCapability;

use crate::base64::base64;
use crate::file_index::FileInputs;
use crate::{
    decimal, parse_id, ArchivePreview, ArchivePreviewEntry, ArchivePreviewFormat, Code,
    FileOriginDto, FilePreview, FilePreviewRequest, LimitKindDto, PreviewContent,
    PreviewUnavailable, WireError, Workspace,
};

/// Largest UTF-8 payload a text preview returns, in bytes.
pub const TEXT_PREVIEW_BYTES: u64 = 1 << 20;
/// Most members a metadata preview admits from one archive.
pub const ARCHIVE_PREVIEW_ENTRIES: usize = 4_096;
/// Largest archive file a metadata preview opens.
pub const ARCHIVE_PREVIEW_ARCHIVE_BYTES: u64 = 256 << 20;
/// Largest declared member length a metadata preview admits.
pub const ARCHIVE_PREVIEW_MEMBER_BYTES: u64 = 256 << 20;
/// Largest summed declared member length a metadata preview admits.
pub const ARCHIVE_PREVIEW_TOTAL_BYTES: u64 = 1 << 30;
/// Largest archive directory a metadata preview admits.
pub const ARCHIVE_PREVIEW_DIRECTORY_BYTES: u64 = 16 << 20;

/// Largest image source a preview reads: a loose file or one admitted member.
pub const IMAGE_PREVIEW_SOURCE_BYTES: u64 = 16 << 20;
/// Largest decoded image edge, in pixels.
pub const IMAGE_PREVIEW_MAX_DIMENSION: u32 = 8_192;
/// Largest decoded image area, in pixels. Four bytes per pixel bounds the
/// decoded buffer at 64 MiB.
pub const IMAGE_PREVIEW_MAX_PIXELS: u64 = 16 << 20;
/// Largest normalized PNG a preview returns, in bytes.
pub const IMAGE_PREVIEW_ENCODED_BYTES: u64 = 8 << 20;

const PREVIEW_LIMITS: ArchiveLimits = ArchiveLimits {
    max_archive_bytes: ARCHIVE_PREVIEW_ARCHIVE_BYTES,
    max_directory_bytes: ARCHIVE_PREVIEW_DIRECTORY_BYTES,
    max_entries: ARCHIVE_PREVIEW_ENTRIES,
    max_file_bytes: ARCHIVE_PREVIEW_MEMBER_BYTES,
    max_total_bytes: ARCHIVE_PREVIEW_TOTAL_BYTES,
};

/// The last accepted generation per reviewed `index_id`, newest first.
///
/// A bounded registry: a client only needs to reject replays for the scopes it
/// is currently showing, so the oldest entries fall away once the window is
/// full.
pub(crate) struct PreviewGenerations {
    entries: VecDeque<(String, u64)>,
    /// The reviewed inputs each accepted index came from, so a source removed
    /// after review still reports `Missing` instead of re-hashing the disk into
    /// a stale scope.
    reviews: VecDeque<(String, FileInputs)>,
}

impl Default for PreviewGenerations {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            reviews: VecDeque::new(),
        }
    }
}

impl PreviewGenerations {
    fn accept(&mut self, index_id: &str, generation: u64) -> Result<(), WireError> {
        const MAX_TRACKED: usize = 32;
        if generation == 0 {
            return Err(WireError::new(Code::InvalidRequest));
        }
        if self
            .entries
            .iter()
            .find(|(id, _)| id == index_id)
            .is_some_and(|(_, last)| generation <= *last)
        {
            return Err(WireError::new(Code::StalePlan));
        }
        self.entries.retain(|(id, _)| id != index_id);
        if self.entries.len() == MAX_TRACKED {
            self.entries.pop_back();
        }
        self.entries.push_front((index_id.to_owned(), generation));
        Ok(())
    }

    pub(crate) fn remember(&mut self, index_id: &str, inputs: FileInputs) {
        const MAX_TRACKED: usize = 32;
        self.reviews.retain(|(id, _)| id != index_id);
        if self.reviews.len() == MAX_TRACKED {
            self.reviews.pop_back();
        }
        self.reviews.push_front((index_id.to_owned(), inputs));
    }

    fn recall(&self, index_id: &str) -> Option<FileInputs> {
        self.reviews
            .iter()
            .find(|(id, _)| id == index_id)
            .map(|(_, inputs)| inputs.clone())
    }
}

impl Workspace {
    /// Read one bounded preview for a reviewed origin.
    pub(crate) fn file_preview(
        &mut self,
        args: FilePreviewRequest,
    ) -> Result<FilePreview, WireError> {
        let installation = parse_id(&args.scope.installation_id)?;
        let profile = parse_id(&args.scope.profile_id)?;
        // The reviewed scope decides whether this generation belongs to a
        // current inventory at all; nothing is opened before it matches. A
        // source that vanished after review keeps the reviewed manifest and
        // reports `Missing`, while a changed revision or rule set is stale.
        let current_inputs = self.scoped_inputs(installation, profile)?;
        let inputs = if let Some(reviewed) = self.preview_generations.recall(&args.scope.index_id) {
            // Compare the remembered inventory with the live manifests before
            // deriving a live scope: an unrelated addition that makes the live
            // targets conflict is a stale review, not a client path error.
            if reviewed.named.snapshot.revision.to_hex()
                != current_inputs.named.snapshot.revision.to_hex()
                || reviewed.rule_bytes != current_inputs.rule_bytes
            {
                return Err(crate::file_index::stale());
            }
            // A reviewed loose file that is the exact reason the live inventory
            // moved keeps `Missing`. Any other mismatch is a different review
            // and must not serve the earlier snapshot.
            let gone = match &args.origin {
                FileOriginDto::Mod(file) => {
                    crate::file_index::reviewed_origin_absent(&reviewed, &current_inputs, file)?
                }
                _ => false,
            };
            if gone {
                self.preview_generations
                    .accept(&args.scope.index_id, args.generation)?;
                return Ok(FilePreview {
                    scope: args.scope,
                    generation: args.generation,
                    origin: args.origin,
                    content: PreviewContent::Unavailable {
                        reason: PreviewUnavailable::Missing,
                    },
                });
            }
            if reviewed.spelling != current_inputs.spelling
                || args.scope.installation_id != decimal(installation)
                || args.scope.profile_id != decimal(profile)
                || args.scope.revision != current_inputs.named.snapshot.revision.to_hex()
            {
                return Err(crate::file_index::stale());
            }
            current_inputs
        } else {
            let current = crate::file_index::current_scope(&current_inputs, installation)?;
            if current != args.scope {
                return Err(crate::file_index::stale());
            }
            self.preview_generations
                .remember(&args.scope.index_id, current_inputs.clone());
            current_inputs
        };
        self.preview_generations
            .accept(&args.scope.index_id, args.generation)?;
        let inputs = &inputs;

        let content = match &args.origin {
            FileOriginDto::Mod(file) => {
                let (mod_id, source) = crate::file_index::checked_origin(inputs, file)?;
                let path = self
                    .catalog
                    .root()
                    .join("mods")
                    .join(decimal(mod_id.get()))
                    .join(source.as_str());
                Self::read_mod(&path)?
            }
            FileOriginDto::Archive {
                member_id,
                mod_id,
                archive,
                entry,
            } => {
                let member = parse_id(member_id)?;
                let mod_id = parse_id(mod_id)?;
                if !inputs.named.snapshot.members.iter().any(|member_entry| {
                    member_entry.enabled
                        && member_entry.id.get() == member
                        && member_entry.mod_id.get() == mod_id
                }) {
                    return Err(crate::file_index::stale());
                }
                let ArchivePreviewLocation {
                    target,
                    path,
                    capability,
                } = self.archive_origin_path(installation, archive, entry)?;
                Self::read_archive(&path, target, entry, capability)?
            }
            FileOriginDto::CapturedOutput { profile_id, source } => {
                let file = inputs
                    .overwrite
                    .iter()
                    .find(|file| file.entry.profile_id == *profile_id && file.entry.path == *source)
                    .ok_or_else(crate::file_index::stale)?;
                Self::read_mod(&file.source)?
            }
        };

        Ok(FilePreview {
            scope: args.scope,
            generation: args.generation,
            origin: args.origin,
            content,
        })
    }

    fn archive_origin_path(
        &mut self,
        installation: u64,
        archive: &crate::Target,
        entry: &str,
    ) -> Result<ArchivePreviewLocation, WireError> {
        let target = crate::file_index::data_target(archive)?;
        RelativePath::parse(entry).map_err(|_| WireError::new(Code::InvalidPath))?;
        let selected = self.installation(installation)?;
        let game = self.game(&selected.game_key)?;
        crate::optional_actions::archives(game.archives())?;
        let root = super::tools::bound_data_root(&selected, game.layout())
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))?;
        Ok(ArchivePreviewLocation {
            target: archive.clone(),
            path: root.join(target.relative.as_str()),
            capability: game.archives(),
        })
    }

    /// Read one loose mod origin. A leading signature that names a complete
    /// image container header takes the image route; everything else stays on
    /// the bounded UTF-8 text route.
    fn read_mod(path: &Path) -> Result<PreviewContent, WireError> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PreviewContent::Unavailable {
                    reason: PreviewUnavailable::Missing,
                });
            }
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let len = file.metadata().map_err(|_| WireError::new(Code::Io))?.len();
        let mut probe = [0u8; 8];
        let read = file
            .read(&mut probe)
            .map_err(|_| WireError::new(Code::Io))?;
        if let Some(family) = image_family(&probe[..read], len) {
            return Self::read_image(path, family);
        }
        Self::read_text(path)
    }

    /// Read one loose image source into a bounded, normalized PNG.
    ///
    /// The source byte budget is checked before the whole file is read, and the
    /// declared dimensions are checked from the container header before the
    /// decoder allocates. The decoder's own limits are a second line of defence,
    /// never the hard bound.
    fn read_image(path: &Path, family: image::ImageFormat) -> Result<PreviewContent, WireError> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PreviewContent::Unavailable {
                    reason: PreviewUnavailable::Missing,
                });
            }
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let len = file.metadata().map_err(|_| WireError::new(Code::Io))?.len();
        if len > IMAGE_PREVIEW_SOURCE_BYTES {
            return Ok(PreviewContent::Unavailable {
                reason: PreviewUnavailable::LimitExceeded {
                    kind: LimitKindDto::ImageBytes,
                },
            });
        }
        let mut bytes = Vec::with_capacity(len as usize);
        file.by_ref()
            .take(IMAGE_PREVIEW_SOURCE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| WireError::new(Code::Io))?;
        if bytes.len() as u64 > IMAGE_PREVIEW_SOURCE_BYTES {
            return Ok(PreviewContent::Unavailable {
                reason: PreviewUnavailable::LimitExceeded {
                    kind: LimitKindDto::ImageBytes,
                },
            });
        }
        Ok(decode_image(&bytes, family))
    }

    fn read_text(path: &Path) -> Result<PreviewContent, WireError> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PreviewContent::Unavailable {
                    reason: PreviewUnavailable::Missing,
                });
            }
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let mut bytes = Vec::new();
        file.by_ref()
            .take(TEXT_PREVIEW_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| WireError::new(Code::Io))?;
        if bytes.len() as u64 > TEXT_PREVIEW_BYTES {
            return Ok(PreviewContent::Unavailable {
                reason: PreviewUnavailable::TextTooLarge {
                    limit: TEXT_PREVIEW_BYTES,
                    observed: bytes.len() as u64,
                },
            });
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(PreviewContent::Text { text }),
            Err(_) => Ok(PreviewContent::Unavailable {
                reason: PreviewUnavailable::UnsupportedFormat,
            }),
        }
    }

    fn read_archive(
        path: &Path,
        archive: crate::Target,
        entry: &str,
        capability: ArchiveCapability,
    ) -> Result<PreviewContent, WireError> {
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(PreviewContent::Unavailable {
                    reason: PreviewUnavailable::Missing,
                });
            }
            Err(_) => return Err(WireError::new(Code::Io)),
        };
        let mut magic = [0u8; 4];
        let read = file
            .read(&mut magic)
            .map_err(|_| WireError::new(Code::Io))?;
        file.seek(SeekFrom::Start(0))
            .map_err(|_| WireError::new(Code::Io))?;
        let detected = match &magic {
            b"BSA\0" => Some(BethesdaArchiveFormat::Bsa),
            b"BTDX" => Some(BethesdaArchiveFormat::Ba2),
            _ => None,
        };
        if let Some(detected) = detected {
            crate::optional_actions::archive_format(capability, detected)?;
        }
        let game_archive = read == 4 && detected.is_some();

        let (format, version, listed) = if game_archive {
            let index = match index_game_archive(&mut file, PREVIEW_LIMITS) {
                Ok(index) => index,
                Err(error) => {
                    return Ok(PreviewContent::Unavailable {
                        reason: game_archive_reason(error),
                    });
                }
            };
            let (format, version) = match index.format() {
                GameArchiveFormat::Bsa { version } => (ArchivePreviewFormat::Bsa, Some(version)),
                GameArchiveFormat::Ba2General { version } => {
                    (ArchivePreviewFormat::Ba2General, Some(version))
                }
                GameArchiveFormat::Ba2Texture { version } => {
                    (ArchivePreviewFormat::Ba2Texture, Some(version))
                }
            };
            let listed = index
                .entries()
                .iter()
                .map(|entry| (entry.path.as_str().to_owned(), entry.uncompressed_len))
                .collect::<Vec<_>>();
            if let Some((position, len)) = selected_entry(&listed, entry) {
                if let Some(content) = game_archive_image(&index, &mut file, position, len)? {
                    return Ok(content);
                }
            }
            (format, version, listed)
        } else {
            let mut admitted = match admit_archive_file(&mut file, PREVIEW_LIMITS) {
                Ok(admitted) => admitted,
                Err(error) => {
                    return Ok(PreviewContent::Unavailable {
                        reason: archive_reason(error),
                    });
                }
            };
            let format = match admitted.format() {
                ArchiveFormat::Zip => ArchivePreviewFormat::Zip,
                ArchiveFormat::SevenZ => ArchivePreviewFormat::SevenZ,
                ArchiveFormat::Rar => ArchivePreviewFormat::Rar,
                ArchiveFormat::Tar => ArchivePreviewFormat::Tar,
                ArchiveFormat::TarGz => ArchivePreviewFormat::TarGz,
                ArchiveFormat::TarBz2 => ArchivePreviewFormat::TarBz2,
                ArchiveFormat::TarXz => ArchivePreviewFormat::TarXz,
            };
            let listed = admitted
                .entries()
                .iter()
                .map(|entry| (entry.path.as_str().to_owned(), entry.uncompressed_len))
                .collect::<Vec<_>>();
            if let Some((position, len)) = selected_entry(&listed, entry) {
                if let Some(content) = archive_image(&mut admitted, position, len)? {
                    return Ok(content);
                }
            }
            (format, None, listed)
        };

        match select_archive(archive, format, version, listed, entry) {
            Ok(preview) => Ok(PreviewContent::Archive { archive: preview }),
            Err(reason) => Ok(PreviewContent::Unavailable { reason }),
        }
    }
}

struct ArchivePreviewLocation {
    target: crate::Target,
    path: std::path::PathBuf,
    capability: ArchiveCapability,
}

/// The exact admitted member position and declared length, matched the same
/// case-insensitive way the metadata selection reports it.
fn selected_entry(listed: &[(String, u64)], requested: &str) -> Option<(usize, u64)> {
    listed
        .iter()
        .position(|(entry, _)| entry.eq_ignore_ascii_case(requested))
        .map(|position| (position, listed[position].1))
}

/// Read the selected member of a game archive only when its declared length is
/// within the image source budget. An over-budget member is sniffed from a
/// bounded header prefix, so the reader never runs to EOF.
fn game_archive_image(
    index: &GameArchiveIndex,
    file: &mut File,
    position: usize,
    len: u64,
) -> Result<Option<PreviewContent>, WireError> {
    if len <= IMAGE_PREVIEW_SOURCE_BYTES {
        let mut bytes = Vec::with_capacity(len as usize);
        if let Err(error) = index.copy_entry(file, position, &mut bytes) {
            return Ok(Some(PreviewContent::Unavailable {
                reason: game_archive_reason(error),
            }));
        }
        let Some(family) = image_family(&bytes, len) else {
            return Ok(None);
        };
        return Ok(Some(decode_image(&bytes, family)));
    }

    let mut prefix = Vec::new();
    let mut writer = PrefixWriter::new(&mut prefix, IMAGE_HEADER_BYTES as usize);
    let result = index.copy_entry(file, position, &mut writer);
    let aborted = writer.aborted;
    if image_family(&prefix, len).is_some() {
        return Ok(Some(PreviewContent::Unavailable {
            reason: PreviewUnavailable::LimitExceeded {
                kind: LimitKindDto::ImageBytes,
            },
        }));
    }
    if aborted || result.is_ok() {
        return Ok(None);
    }
    Ok(Some(PreviewContent::Unavailable {
        reason: game_archive_reason(result.unwrap_err()),
    }))
}

/// Read the selected member of a ZIP/7z/TAR archive. Only that member is
/// opened; an over-budget member is sniffed from a bounded header prefix and
/// the read stops there instead of draining unrelated entries.
fn archive_image(
    admitted: &mut AdmittedArchive<&mut File>,
    position: usize,
    len: u64,
) -> Result<Option<PreviewContent>, WireError> {
    if len <= IMAGE_PREVIEW_SOURCE_BYTES {
        let mut bytes = Vec::with_capacity(len as usize);
        if let Err(error) =
            admitted.copy_entry_within(position, &mut bytes, IMAGE_PREVIEW_SOURCE_BYTES)
        {
            return Ok(Some(PreviewContent::Unavailable {
                reason: archive_image_reason(error),
            }));
        }
        let Some(family) = image_family(&bytes, len) else {
            return Ok(None);
        };
        return Ok(Some(decode_image(&bytes, family)));
    }

    let mut prefix = Vec::new();
    let mut writer = PrefixWriter::new(&mut prefix, IMAGE_HEADER_BYTES as usize);
    let result = admitted.copy_entry_within(position, &mut writer, IMAGE_PREVIEW_SOURCE_BYTES);
    let aborted = writer.aborted;
    if image_family(&prefix, len).is_some() {
        return Ok(Some(PreviewContent::Unavailable {
            reason: PreviewUnavailable::LimitExceeded {
                kind: LimitKindDto::ImageBytes,
            },
        }));
    }
    if aborted || result.is_ok() {
        return Ok(None);
    }
    Ok(Some(PreviewContent::Unavailable {
        reason: archive_image_reason(result.unwrap_err()),
    }))
}

/// A writer that keeps at most `limit` bytes and refuses the rest, so sniffing
/// an over-budget member stops the reader instead of consuming its payload.
struct PrefixWriter<'a> {
    bytes: &'a mut Vec<u8>,
    limit: usize,
    aborted: bool,
}

impl<'a> PrefixWriter<'a> {
    fn new(bytes: &'a mut Vec<u8>, limit: usize) -> Self {
        Self {
            bytes,
            limit,
            aborted: false,
        }
    }
}

impl std::io::Write for PrefixWriter<'_> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let room = self.limit.saturating_sub(self.bytes.len());
        let take = room.min(buffer.len());
        self.bytes.extend_from_slice(&buffer[..take]);
        if take < buffer.len() {
            self.aborted = true;
            return Err(std::io::Error::from(std::io::ErrorKind::Other));
        }
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The longest fixed image header a recognized family needs before decode.
const IMAGE_HEADER_BYTES: u64 = 148;

/// Decode one recognized image source into a bounded, normalized PNG.
///
/// The declared dimensions are checked from the container header before the
/// decoder is entered. A DDS source is rejected unless its layout is legacy
/// DXT1 or DX10 BC1 with a complete, linear mip chain.
fn decode_image(bytes: &[u8], family: image::ImageFormat) -> PreviewContent {
    let dimensions = match family {
        image::ImageFormat::Png => png_dimensions(bytes),
        image::ImageFormat::Jpeg => jpeg_dimensions(bytes),
        image::ImageFormat::Dds => dds_dimensions(bytes),
        _ => Err(PreviewUnavailable::UnsupportedFormat),
    };
    let (width, height) = match dimensions {
        Ok(dimensions) => dimensions,
        Err(reason) => return unavailable(reason),
    };
    if width == 0 || height == 0 {
        return unavailable(PreviewUnavailable::Corrupt);
    }
    if width > IMAGE_PREVIEW_MAX_DIMENSION
        || height > IMAGE_PREVIEW_MAX_DIMENSION
        || u64::from(width) * u64::from(height) > IMAGE_PREVIEW_MAX_PIXELS
    {
        return unavailable(PreviewUnavailable::ImageTooLarge { width, height });
    }
    // The decoder's allocation is bounded before it runs. A PNG can carry 16
    // bits per channel, so a high-pixel source can need twice the RGBA bound;
    // that is a byte-limit refusal, never a `Corrupt` decode failure.
    if image_allocation_bytes(bytes, family, width, height) > IMAGE_PREVIEW_MAX_PIXELS * 4 {
        return unavailable(PreviewUnavailable::LimitExceeded {
            kind: LimitKindDto::ImageBytes,
        });
    }

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(IMAGE_PREVIEW_MAX_DIMENSION);
    limits.max_image_height = Some(IMAGE_PREVIEW_MAX_DIMENSION);
    limits.max_alloc = Some(IMAGE_PREVIEW_MAX_PIXELS * 4);
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(bytes), family);
    reader.limits(limits);
    let decoded = match reader.decode() {
        Ok(image) => image,
        Err(_) => return unavailable(PreviewUnavailable::Corrupt),
    };
    if (decoded.width(), decoded.height()) != (width, height) {
        return unavailable(PreviewUnavailable::Corrupt);
    }

    // Normalize every source to 8-bit RGBA before encoding. A 16-bit PNG then
    // leaves as an 8-bit PNG instead of leaking its source depth.
    let decoded = decoded.to_rgba8();
    let mut encoded = Vec::new();
    if image::DynamicImage::ImageRgba8(decoded)
        .write_to(
            &mut std::io::Cursor::new(&mut encoded),
            image::ImageFormat::Png,
        )
        .is_err()
    {
        return unavailable(PreviewUnavailable::Corrupt);
    }
    if encoded.len() as u64 > IMAGE_PREVIEW_ENCODED_BYTES {
        return unavailable(PreviewUnavailable::LimitExceeded {
            kind: LimitKindDto::PreviewBytes,
        });
    }
    PreviewContent::Image {
        mime: "image/png".to_owned(),
        width,
        height,
        bytes: base64(&encoded),
    }
}

fn unavailable(reason: PreviewUnavailable) -> PreviewContent {
    PreviewContent::Unavailable { reason }
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

/// Bytes per pixel the decoder will allocate for a recognized source. PNG
/// carries its channel depth in IHDR; the other families decode to 8-bit RGBA.
fn image_allocation_bytes(
    bytes: &[u8],
    family: image::ImageFormat,
    width: u32,
    height: u32,
) -> u64 {
    let per_pixel = match family {
        image::ImageFormat::Png => png_bytes_per_pixel(bytes).unwrap_or(4),
        _ => 4,
    };
    u64::from(width) * u64::from(height) * per_pixel
}

/// Decoded bytes per pixel from a complete PNG IHDR chunk.
///
/// A 16-bit source is budgeted as RGBA16 (8 bytes per pixel) whatever its
/// channel count: a decoder may expand it (tRNS, collapsed channels), and
/// without a safe channel parse the conservative bound keeps an over-budget
/// source a limit refusal instead of a decoder `Corrupt`.
fn png_bytes_per_pixel(bytes: &[u8]) -> Option<u64> {
    if bytes.len() < 26 {
        return None;
    }
    let depth = u64::from(bytes[24]);
    let channels = match bytes[25] {
        0 => 1,
        2 => 3,
        3 => return Some(4),
        4 => 2,
        6 => 4,
        _ => return None,
    };
    if depth == 16 {
        return Some(8);
    }
    Some((channels * depth).div_ceil(8).max(1))
}

/// PNG dimensions from the complete IHDR chunk.
fn png_dimensions(bytes: &[u8]) -> Result<(u32, u32), PreviewUnavailable> {
    if bytes.len() < 33
        || u32::from_be_bytes(bytes[8..12].try_into().unwrap()) != 13
        || &bytes[12..16] != b"IHDR"
    {
        return Err(PreviewUnavailable::Corrupt);
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    Ok((width, height))
}

/// JPEG dimensions from the first start-of-frame marker, before any decode.
fn jpeg_dimensions(bytes: &[u8]) -> Result<(u32, u32), PreviewUnavailable> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return Err(PreviewUnavailable::Corrupt);
    }
    let mut position = 2usize;
    loop {
        while position < bytes.len() && bytes[position] != 0xff {
            position += 1;
        }
        while position < bytes.len() && bytes[position] == 0xff {
            position += 1;
        }
        let Some(marker) = bytes.get(position).copied() else {
            return Err(PreviewUnavailable::Corrupt);
        };
        position += 1;
        if marker == 0xd8 || marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        let Some(length_bytes) = bytes.get(position..position + 2) else {
            return Err(PreviewUnavailable::Corrupt);
        };
        let length = u16::from_be_bytes([length_bytes[0], length_bytes[1]]) as usize;
        if length < 2 || position + length > bytes.len() {
            return Err(PreviewUnavailable::Corrupt);
        }
        let is_frame = matches!(
            marker,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf
        );
        if is_frame {
            if length < 7 {
                return Err(PreviewUnavailable::Corrupt);
            }
            let height = u16::from_be_bytes([bytes[position + 3], bytes[position + 4]]);
            let width = u16::from_be_bytes([bytes[position + 5], bytes[position + 6]]);
            return Ok((u32::from(width), u32::from(height)));
        }
        if marker == 0xda {
            return Err(PreviewUnavailable::Corrupt);
        }
        position += length;
    }
}

/// DDS dimensions after proving the only admitted layout: legacy DXT1 or DX10
/// BC1, one 2D non-array surface, with a complete linear mip chain whose bytes
/// exactly fill the source.
fn dds_dimensions(bytes: &[u8]) -> Result<(u32, u32), PreviewUnavailable> {
    const HEADER: usize = 128;
    if bytes.len() < HEADER || &bytes[0..4] != b"DDS " || u32_at(bytes, 4) != 124 {
        return Err(PreviewUnavailable::Corrupt);
    }
    if u32_at(bytes, 8) & 0x1007 != 0x1007 {
        return Err(PreviewUnavailable::Corrupt);
    }
    let height = u32_at(bytes, 12);
    let width = u32_at(bytes, 16);
    let depth = u32_at(bytes, 24);
    let declared_mips = u32_at(bytes, 28);
    // DDS_PIXELFORMAT.dwSize, then DDSCAPS_TEXTURE in dwCaps; dwABitMask sits at
    // 104 and is not the caps word.
    if width == 0 || height == 0 || u32_at(bytes, 76) != 32 || u32_at(bytes, 108) & 0x1000 == 0 {
        return Err(PreviewUnavailable::Corrupt);
    }
    // A declared edge/area over the bound is a size refusal even when the mip
    // payload is absent, so check it before validating the chain length.
    if width > IMAGE_PREVIEW_MAX_DIMENSION
        || height > IMAGE_PREVIEW_MAX_DIMENSION
        || u64::from(width) * u64::from(height) > IMAGE_PREVIEW_MAX_PIXELS
    {
        return Err(PreviewUnavailable::ImageTooLarge { width, height });
    }
    if u32_at(bytes, 112) != 0 || depth > 1 {
        return Err(PreviewUnavailable::UnsupportedFormat);
    }

    let fourcc = &bytes[84..88];
    let data_start = if fourcc == b"DX10" {
        if bytes.len() < HEADER + 20 {
            return Err(PreviewUnavailable::Corrupt);
        }
        let dxgi = u32_at(bytes, HEADER);
        let dimension = u32_at(bytes, HEADER + 4);
        let misc = u32_at(bytes, HEADER + 8);
        let array_size = u32_at(bytes, HEADER + 12);
        if dimension != 3 || misc != 0 || array_size != 1 || !matches!(dxgi, 71 | 72) {
            return Err(PreviewUnavailable::UnsupportedFormat);
        }
        HEADER + 20
    } else if fourcc == b"DXT1" {
        HEADER
    } else {
        return Err(PreviewUnavailable::UnsupportedFormat);
    };

    if width % 4 != 0 || height % 4 != 0 {
        return Err(PreviewUnavailable::UnsupportedFormat);
    }
    let mips = declared_mips.max(1);
    let levels = u32::BITS - width.max(height).leading_zeros();
    if mips > levels {
        return Err(PreviewUnavailable::UnsupportedFormat);
    }
    let mut expected = 0u64;
    for level in 0..mips {
        let edge_width = (width >> level).max(1);
        let edge_height = (height >> level).max(1);
        expected = expected.saturating_add(
            u64::from(edge_width.div_ceil(4)) * u64::from(edge_height.div_ceil(4)) * 8,
        );
    }
    if bytes.len() as u64 != data_start as u64 + expected {
        return Err(PreviewUnavailable::Corrupt);
    }
    Ok((width, height))
}

/// Recognise an image family from its signature, but only once the whole fixed
/// header that identifies the format is present. A shorter stub cannot be that
/// container and stays on the text route.
fn image_family(prefix: &[u8], len: u64) -> Option<image::ImageFormat> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    // Signature plus the complete IHDR chunk.
    const PNG_HEADER_BYTES: u64 = 33;
    // SOI plus the first marker.
    const JPEG_HEADER_BYTES: u64 = 4;
    // The DDS fixed header; a DX10 extension follows it.
    const DDS_HEADER_BYTES: u64 = 128;

    if prefix.starts_with(PNG_SIGNATURE) && len >= PNG_HEADER_BYTES {
        Some(image::ImageFormat::Png)
    } else if prefix.starts_with(&[0xff, 0xd8, 0xff]) && len >= JPEG_HEADER_BYTES {
        Some(image::ImageFormat::Jpeg)
    } else if prefix.starts_with(b"DDS ") && len >= DDS_HEADER_BYTES {
        Some(image::ImageFormat::Dds)
    } else {
        None
    }
}

fn select_archive(
    archive: crate::Target,
    format: ArchivePreviewFormat,
    version: Option<u32>,
    listed: Vec<(String, u64)>,
    requested: &str,
) -> Result<ArchivePreview, PreviewUnavailable> {
    let entries = listed
        .into_iter()
        .take(ARCHIVE_PREVIEW_ENTRIES)
        .map(|(entry, len)| ArchivePreviewEntry { entry, len })
        .collect::<Vec<_>>();
    let total_bytes = entries
        .iter()
        .fold(0u64, |total, entry| total.saturating_add(entry.len));
    let selected = entries
        .iter()
        .find(|entry| entry.entry.eq_ignore_ascii_case(requested))
        .cloned()
        .ok_or(PreviewUnavailable::WrongMember)?;
    Ok(ArchivePreview {
        archive,
        format,
        version,
        entries,
        total_bytes,
        selected,
    })
}

fn game_archive_reason(error: GameArchiveError) -> PreviewUnavailable {
    match error {
        GameArchiveError::UnsupportedVersion { .. } => PreviewUnavailable::UnsupportedFormat,
        GameArchiveError::InvalidExtent { .. } => PreviewUnavailable::Corrupt,
        GameArchiveError::Archive(ArchiveError::LimitExceeded { kind }) => {
            PreviewUnavailable::LimitExceeded {
                kind: limit_kind(kind),
            }
        }
        GameArchiveError::Archive(
            ArchiveError::UnsupportedContainer | ArchiveError::UnsupportedEntry { .. },
        ) => PreviewUnavailable::UnsupportedFormat,
        GameArchiveError::Archive(_) => PreviewUnavailable::Corrupt,
    }
}

fn archive_reason(error: ArchiveError) -> PreviewUnavailable {
    match error {
        ArchiveError::LimitExceeded { kind } => PreviewUnavailable::LimitExceeded {
            kind: limit_kind(kind),
        },
        ArchiveError::UnsupportedContainer | ArchiveError::UnsupportedEntry { .. } => {
            PreviewUnavailable::UnsupportedFormat
        }
        _ => PreviewUnavailable::Corrupt,
    }
}

/// A solid 7z prefix budget is charged against the image source, not against
/// one admitted member, so its `FileBytes` refusal is an `ImageBytes` refusal.
fn archive_image_reason(error: ArchiveError) -> PreviewUnavailable {
    match error {
        ArchiveError::LimitExceeded {
            kind: LimitKind::FileBytes,
        } => PreviewUnavailable::LimitExceeded {
            kind: LimitKindDto::ImageBytes,
        },
        other => archive_reason(other),
    }
}

fn limit_kind(kind: LimitKind) -> LimitKindDto {
    match kind {
        LimitKind::ArchiveBytes => LimitKindDto::ArchiveBytes,
        LimitKind::DirectoryBytes => LimitKindDto::DirectoryBytes,
        LimitKind::Entries => LimitKindDto::Entries,
        LimitKind::FileBytes => LimitKindDto::FileBytes,
        LimitKind::TotalBytes => LimitKindDto::TotalBytes,
        LimitKind::DecoderMemory => LimitKindDto::DecoderMemory,
    }
}
