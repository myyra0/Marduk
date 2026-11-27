//! Game-native archive indexes, separate from mod package admission.

mod ba2;
mod bsa;

use std::io::{Read, Seek, Write};

use marduk_core::targets::RelativePath;

use crate::{ArchiveError, ZipLimits};

pub type ArchiveLimits = ZipLimits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameArchiveFormat {
    Bsa { version: u32 },
    Ba2General { version: u32 },
    Ba2Texture { version: u32 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameArchiveError {
    Archive(ArchiveError),
    UnsupportedVersion { format: GameArchiveFormat },
    InvalidExtent { index: usize },
}

impl From<ArchiveError> for GameArchiveError {
    fn from(error: ArchiveError) -> Self {
        Self::Archive(error)
    }
}

#[derive(Debug)]
pub struct GameArchiveEntry {
    pub path: RelativePath,
    pub uncompressed_len: u64,
}

#[derive(Debug)]
pub struct GameArchiveIndex {
    format: GameArchiveFormat,
    entries: Vec<GameArchiveEntry>,
}

pub fn index_game_archive(
    _input: impl Read + Seek,
    _limits: ArchiveLimits,
) -> Result<GameArchiveIndex, GameArchiveError> {
    Err(ArchiveError::InvalidContainer.into())
}

impl GameArchiveIndex {
    pub fn format(&self) -> GameArchiveFormat {
        self.format
    }

    pub fn entries(&self) -> &[GameArchiveEntry] {
        &self.entries
    }

    /// Stream one member from the same unchanged source used to build this index.
    /// On failure the destination may contain partial output.
    pub fn copy_entry(
        &self,
        _input: &mut (impl Read + Seek),
        _index: usize,
        _out: &mut impl Write,
    ) -> Result<u64, GameArchiveError> {
        Err(ArchiveError::InvalidContainer.into())
    }
}
