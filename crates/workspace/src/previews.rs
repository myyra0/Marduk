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
    ArchiveError, ArchiveFormat, ArchiveLimits, GameArchiveError, GameArchiveFormat, admit_archive,
    index_game_archive,
};
use marduk_core::{import::LimitKind, targets::RelativePath};

use crate::{
    ArchivePreview, ArchivePreviewEntry, ArchivePreviewFormat, Code, FileOriginDto, FilePreview,
    FilePreviewRequest, LimitKindDto, PreviewContent, PreviewUnavailable, WireError, Workspace,
    decimal, parse_id,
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
}

impl Default for PreviewGenerations {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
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
        // current inventory at all; nothing is opened before it matches.
        let inputs = self.scoped_inputs(installation, profile)?;
        if crate::file_index::current_scope(&inputs, installation)? != args.scope {
            return Err(crate::file_index::stale());
        }
        self.preview_generations
            .accept(&args.scope.index_id, args.generation)?;

        let content = match &args.origin {
            FileOriginDto::Mod(file) => {
                let (mod_id, source) = crate::file_index::checked_origin(&inputs, file)?;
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
                let ArchivePreviewLocation { target, path } =
                    self.archive_origin_path(installation, archive, entry)?;
                Self::read_archive(&path, target, entry)?
            }
            FileOriginDto::CapturedOutput { .. } => PreviewContent::Unavailable {
                reason: PreviewUnavailable::UnsupportedFormat,
            },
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
        let game = crate::game(&selected.game_key)?;
        let root = selected.locator.join(game.layout.data);
        Ok(ArchivePreviewLocation {
            target: archive.clone(),
            path: root.join(target.relative.as_str()),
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

    /// Decode one admitted image origin into a bounded, normalized PNG.
    ///
    /// Skeleton: header validation, decode and PNG normalization are the
    /// D02.2 implementation task; the frozen witness expects them now.
    fn read_image(_path: &Path, _family: image::ImageFormat) -> Result<PreviewContent, WireError> {
        Ok(PreviewContent::Unavailable {
            reason: PreviewUnavailable::UnsupportedFormat,
        })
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
        let game_archive = read == 4 && (&magic == b"BSA\0" || &magic == b"BTDX");

        let (format, version, listed) = if game_archive {
            let index = match index_game_archive(file, PREVIEW_LIMITS) {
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
            (format, version, listed)
        } else {
            let admitted = match admit_archive(file, PREVIEW_LIMITS) {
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
