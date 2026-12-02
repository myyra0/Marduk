//! Bounded archive admission and streaming for ZIP, 7z and TAR containers.
//!
//! Format selection uses signature bytes and a verified TAR header, never a
//! file suffix. A recognised format that fails to parse never falls through to
//! another reader.

mod game_archives;
pub mod installers;
mod lspk;
mod names;
mod sevenz;
mod tar;
mod zip;

use std::io::{self, Read, Seek, SeekFrom, Write};

pub use game_archives::{
    ArchiveLimits, GameArchiveEntry, GameArchiveError, GameArchiveFormat, GameArchiveIndex,
    index_game_archive,
};
pub use lspk::{
    LspkError, LspkInspection, LspkMetadata, LspkModule, LspkModuleDetails, inspect_lspk,
    inspect_lspk_with_builtin_folders, read_lspk_metadata, read_lspk_metadata_with_builtin_folders,
};
pub use marduk_core::import::{ArchiveError, LimitKind};

use marduk_core::import::LimitKind as Limit;
pub use zip::{AdmittedZip, M1_ZIP_LIMITS, ZipEntry, ZipLimits, admit_zip};

/// The decoder memory ceiling applied to 7z and xz before any payload staging.
pub const SEVENZ_MEMORY_LIMIT_KB: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarBz2,
    TarXz,
}

enum Inner<R: Read + Seek> {
    Zip(AdmittedZip<R>),
    SevenZ(sevenz::SevenZState<R>),
    Tar(tar::TarState<R>),
}

pub struct AdmittedArchive<R: Read + Seek> {
    format: ArchiveFormat,
    entries: Vec<ZipEntry>,
    inner: Inner<R>,
}

pub fn admit_archive<R: Read + Seek>(
    mut input: R,
    limits: ZipLimits,
) -> Result<AdmittedArchive<R>, ArchiveError> {
    let archive_len = input.seek(SeekFrom::End(0)).map_err(|_| ArchiveError::Io)?;
    if archive_len > limits.max_archive_bytes {
        return Err(limit(Limit::ArchiveBytes));
    }
    input
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;

    let mut prefix = [0u8; 16];
    let prefix_len = read_prefix(&mut input, &mut prefix)?;
    let prefix = &prefix[..prefix_len];
    input
        .seek(SeekFrom::Start(0))
        .map_err(|_| ArchiveError::Io)?;

    if prefix.starts_with(&[0x37, 0x7a, 0xbc, 0xaf, 0x27, 0x1c]) {
        let (state, entries) = sevenz::admit(input, &limits)?;
        return Ok(AdmittedArchive {
            format: ArchiveFormat::SevenZ,
            entries,
            inner: Inner::SevenZ(state),
        });
    }
    if prefix.starts_with(&[0x50, 0x4b, 0x03, 0x04])
        || prefix.starts_with(&[0x50, 0x4b, 0x05, 0x06])
    {
        let zip = admit_zip(input, limits)?;
        let entries = zip.entries().to_vec();
        return Ok(AdmittedArchive {
            format: ArchiveFormat::Zip,
            entries,
            inner: Inner::Zip(zip),
        });
    }
    if let Some(kind) = tar::detect_kind(prefix) {
        if !tar::compressed_is_tar(&mut input, kind)? {
            return Err(ArchiveError::UnsupportedContainer);
        }
        let (format, state, entries) = match kind {
            tar::TarKind::Gzip => {
                let (state, entries) = tar::TarState::admit(input, kind, &limits)?;
                (ArchiveFormat::TarGz, state, entries)
            }
            tar::TarKind::Bzip2 => {
                let (state, entries) = tar::TarState::admit(input, kind, &limits)?;
                (ArchiveFormat::TarBz2, state, entries)
            }
            tar::TarKind::Xz => {
                let (state, entries) = tar::TarState::admit(input, kind, &limits)?;
                (ArchiveFormat::TarXz, state, entries)
            }
            tar::TarKind::Plain => unreachable!("compressed detection never yields plain"),
        };
        return Ok(AdmittedArchive {
            format,
            entries,
            inner: Inner::Tar(state),
        });
    }
    if tar::plain_is_tar(&mut input)? {
        let (state, entries) = tar::TarState::admit(input, tar::TarKind::Plain, &limits)?;
        return Ok(AdmittedArchive {
            format: ArchiveFormat::Tar,
            entries,
            inner: Inner::Tar(state),
        });
    }
    Err(ArchiveError::UnsupportedContainer)
}

fn read_prefix<R: Read>(input: &mut R, buffer: &mut [u8]) -> Result<usize, ArchiveError> {
    let mut filled = 0;
    while filled < buffer.len() {
        match input.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return Err(ArchiveError::Io),
        }
    }
    Ok(filled)
}

impl<R: Read + Seek> AdmittedArchive<R> {
    pub fn format(&self) -> ArchiveFormat {
        self.format
    }

    pub fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    /// Read exactly one admitted member, leaving every other entry untouched.
    /// On a write failure the destination may contain partial output.
    pub fn copy_entry(&mut self, index: usize, out: &mut impl Write) -> Result<u64, ArchiveError> {
        self.copy_entry_within(index, out, u64::MAX)
    }

    /// Read one admitted member and refuse when a solid 7z block would need
    /// more than `prefix_budget` declared bytes of earlier members to reach it.
    pub fn copy_entry_within(
        &mut self,
        index: usize,
        out: &mut impl Write,
        prefix_budget: u64,
    ) -> Result<u64, ArchiveError> {
        match &mut self.inner {
            Inner::Zip(zip) => zip.copy_entry(index, out),
            Inner::SevenZ(state) => {
                state.copy_entry_within(&self.entries, index, out, prefix_budget)
            }
            Inner::Tar(state) => state.copy_entry(&self.entries, index, out),
        }
    }

    pub fn stream_entries(
        &mut self,
        mut visit: impl FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    ) -> Result<(), ArchiveError> {
        match &mut self.inner {
            Inner::Zip(zip) => zip.stream_entries(&mut visit),
            Inner::SevenZ(state) => state.stream_entries(&self.entries, &mut visit),
            Inner::Tar(state) => state.stream_entries(&self.entries, &mut visit),
        }
    }
}

/// A reader that counts consumed payload bytes so the stream wrapper can
/// require the exact declared length before reporting success.
pub(crate) struct CountingReader<'a> {
    inner: &'a mut dyn Read,
    read: u64,
}

impl<'a> CountingReader<'a> {
    pub(crate) fn new(inner: &'a mut dyn Read) -> Self {
        Self { inner, read: 0 }
    }
}

impl Read for CountingReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.read = self.read.saturating_add(read as u64);
        Ok(read)
    }
}

pub(crate) fn drain_and_check(
    reader: &mut CountingReader<'_>,
    declared: u64,
    index: usize,
) -> Result<(), ArchiveError> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                return Err(match error.kind() {
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => {
                        ArchiveError::CorruptEntry { index }
                    }
                    _ => ArchiveError::Io,
                });
            }
        }
    }
    if reader.read != declared {
        return Err(ArchiveError::CorruptEntry { index });
    }
    Ok(())
}

fn limit(kind: Limit) -> ArchiveError {
    ArchiveError::LimitExceeded { kind }
}
