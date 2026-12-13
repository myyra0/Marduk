use std::fs::File;
use std::io::{self, Cursor, Read, Write};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

use marduk_core::targets::RelativePath;
use rars::{
    Archive, ArchiveMemberDetail, ArchiveMemberHash, ArchiveReadOptions, ArchiveReader, AttrSource,
    ErrorKind,
};

use crate::names::{
    NamedEntry, normalize_separators, validate_conflicts, validate_duplicate_names,
};
use crate::{ArchiveError, CountingReader, Limit, ZipEntry, ZipLimits, drain_and_check, limit};

pub(crate) struct Rar {
    archive: Archive,
    entries: Vec<ZipEntry>,
    members: Vec<Member>,
    limits: ZipLimits,
}

struct Member {
    index: usize,
    name: Vec<u8>,
    prefix: u64,
}

struct Name {
    index: usize,
    raw: Vec<u8>,
    spelling: String,
    directory: bool,
}

impl NamedEntry for Name {
    fn entry_index(&self) -> usize {
        self.index
    }

    fn entry_raw_name(&self) -> &[u8] {
        &self.raw
    }

    fn entry_spelling(&self) -> &str {
        &self.spelling
    }

    fn entry_is_dir(&self) -> bool {
        self.directory
    }
}

const WORKSPACE_BYTES: u64 = 256 << 20;
const CHUNK: usize = 64 * 1024;

fn options(limits: ZipLimits) -> ArchiveReadOptions<'static> {
    ArchiveReadOptions::new()
        .with_strict_member_sizes(true)
        .with_strict_rar5_extra_records(true)
        .with_max_header_count((limits.max_entries as u64).saturating_add(2))
        .with_max_header_bytes(limits.max_directory_bytes)
        .with_max_reader_workspace_bytes(WORKSPACE_BYTES)
        .with_max_rar50_dictionary_bytes(WORKSPACE_BYTES)
        .with_max_member_output_bytes(limits.max_file_bytes)
        .with_max_total_output_bytes(limits.max_total_bytes)
}

impl Rar {
    pub(crate) fn admit(file: File, limits: ZipLimits) -> Result<Self, ArchiveError> {
        let archive = ArchiveReader::read_reader_with_options(file, options(limits))
            .map_err(|error| rar_error(&error, None))?;
        if archive.is_volume() {
            return Err(ArchiveError::UnsupportedContainer);
        }
        if archive.truncation().is_some() || !archive.header_damage().is_empty() {
            return Err(ArchiveError::InvalidContainer);
        }
        let mut names = Vec::new();
        let mut members = Vec::new();
        let mut entries = Vec::new();
        let mut total = 0u64;
        let mut prefix = 0u64;
        for (index, member) in archive.members().enumerate() {
            if index >= limits.max_entries {
                return Err(limit(Limit::Entries));
            }
            let solid = member.is_solid();
            let has_integrity = member.crc32().is_some()
                || matches!(
                    member.detail,
                    ArchiveMemberDetail::Rar50Plus {
                        hash: Some(ArchiveMemberHash::Blake2sp(_)),
                        ..
                    }
                );
            let meta = member.meta;
            let directory = meta.is_directory;
            let special = match meta.attr_source() {
                AttrSource::Unix => {
                    let mode = meta.file_attr & 0o170000;
                    mode != 0 && mode != if directory { 0o040000 } else { 0o100000 }
                }
                AttrSource::Dos => meta.file_attr & 0x400 != 0,
                _ => true,
            };
            if special
                || meta.is_redirection
                || meta.is_encrypted
                || meta.is_split_before
                || meta.is_split_after
                || (!has_integrity && meta.unpacked_size != 0)
                || (directory && (meta.unpacked_size != 0 || meta.packed_size != 0))
            {
                return Err(ArchiveError::UnsupportedEntry { index });
            }
            let raw = meta.name;
            let name = std::str::from_utf8(&raw).map_err(|_| ArchiveError::UnsafeName { index })?;
            let spelling = normalize_separators(name);
            let spelling = if directory {
                spelling.trim_end_matches('/')
            } else {
                &spelling
            };
            let path =
                RelativePath::parse(spelling).map_err(|_| ArchiveError::UnsafeName { index })?;
            let name = Name {
                index,
                raw,
                spelling: path.as_str().to_owned(),
                directory,
            };
            if directory {
                names.push(name);
                continue;
            }
            if meta.unpacked_size > limits.max_file_bytes {
                return Err(limit(Limit::FileBytes));
            }
            total = total
                .checked_add(meta.unpacked_size)
                .filter(|total| *total <= limits.max_total_bytes)
                .ok_or_else(|| limit(Limit::TotalBytes))?;
            if !solid {
                prefix = 0;
            }
            members.push(Member {
                index,
                name: name.raw.clone(),
                prefix,
            });
            names.push(name);
            prefix += meta.unpacked_size;
            entries.push(ZipEntry {
                path,
                uncompressed_len: meta.unpacked_size,
            });
        }
        validate_duplicate_names(&names)?;
        validate_conflicts(&names)?;
        Ok(Self {
            archive,
            entries,
            members,
            limits,
        })
    }

    pub(crate) fn entries(&self) -> &[ZipEntry] {
        &self.entries
    }

    pub(crate) fn copy_entry(
        &self,
        index: usize,
        out: &mut impl Write,
        prefix_budget: u64,
    ) -> Result<u64, ArchiveError> {
        let member = self
            .members
            .get(index)
            .ok_or(ArchiveError::MissingEntry { index })?;
        if member.prefix > prefix_budget {
            return Err(limit(Limit::TotalBytes));
        }
        let mut reader = self
            .archive
            .open_member(member.index, options(self.limits))
            .map_err(|error| rar_error(&error, Some(index)))?;
        let written = io::copy(&mut reader, out).map_err(|error| {
            error
                .get_ref()
                .and_then(|cause| cause.downcast_ref::<rars::Error>())
                .map_or(ArchiveError::Io, |cause| rar_error(cause, Some(index)))
        })?;
        if written != self.entries[index].uncompressed_len {
            return Err(ArchiveError::CorruptEntry { index });
        }
        Ok(written)
    }

    pub(crate) fn stream_entries(
        &self,
        visit: &mut impl FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    ) -> Result<(), ArchiveError> {
        // RAR pushes decoded bytes to writers. A rendezvous channel keeps one
        // member moving through the existing pull visitor without a disk spool
        // or another pass over its solid predecessors.
        std::thread::scope(|scope| {
            let (send, receive) = sync_channel(0);
            let worker = scope.spawn(move || self.extract(send));
            let result = self.visit_entries(&receive, visit);
            drop(receive);
            let decoded = worker.join().map_err(|_| ArchiveError::Io)?;
            match decoded {
                Err(ArchiveError::Io) if result.is_err() => result,
                _ => decoded.and(result),
            }
        })
    }

    fn extract(&self, send: SyncSender<Stream>) -> Result<(), ArchiveError> {
        let mut index = 0;
        let result = self
            .archive
            .extract_to_with_options(options(self.limits), |meta| {
                if meta.is_directory {
                    return Ok(Box::new(io::sink()));
                }
                let member = self
                    .members
                    .get(index)
                    .ok_or(rars::Error::InvalidHeader("unexpected RAR member"))?;
                if meta.name != member.name {
                    return Err(rars::Error::InvalidHeader("RAR member order changed"));
                }
                send.send(Stream::Start).map_err(disconnected)?;
                index += 1;
                Ok(Box::new(ChunkWriter(send.clone())))
            });
        result.map_err(|error| rar_error(&error, index.checked_sub(1)))?;
        if index != self.members.len() {
            return Err(ArchiveError::InvalidContainer);
        }
        Ok(())
    }

    fn visit_entries(
        &self,
        receive: &Receiver<Stream>,
        visit: &mut impl FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    ) -> Result<(), ArchiveError> {
        for (index, entry) in self.entries.iter().enumerate() {
            if !matches!(receive.recv(), Ok(Stream::Start)) {
                return Err(ArchiveError::CorruptEntry { index });
            }
            let mut reader = ChunkReader {
                receive,
                current: Cursor::new(Vec::new()),
                finished: false,
            };
            let mut reader = CountingReader::new(&mut reader);
            visit(index, &mut reader)?;
            drain_and_check(&mut reader, entry.uncompressed_len, index)?;
        }
        Ok(())
    }
}

enum Stream {
    Start,
    Bytes(Vec<u8>),
    End,
}

fn disconnected(_: std::sync::mpsc::SendError<Stream>) -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}

struct ChunkWriter(SyncSender<Stream>);

impl Write for ChunkWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let len = bytes.len().min(CHUNK);
        if len != 0 {
            self.0
                .send(Stream::Bytes(bytes[..len].to_vec()))
                .map_err(disconnected)?;
        }
        Ok(len)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.send(Stream::End).map_err(disconnected)
    }
}

struct ChunkReader<'a> {
    receive: &'a Receiver<Stream>,
    current: Cursor<Vec<u8>>,
    finished: bool,
}

impl Read for ChunkReader<'_> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if self.finished || output.is_empty() {
            return Ok(0);
        }
        let read = self.current.read(output)?;
        if read != 0 {
            return Ok(read);
        }
        match self.receive.recv() {
            Ok(Stream::Bytes(bytes)) => {
                self.current = Cursor::new(bytes);
                self.current.read(output)
            }
            Ok(Stream::End) => {
                self.finished = true;
                Ok(0)
            }
            _ => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

fn rar_error(error: &rars::Error, index: Option<usize>) -> ArchiveError {
    match error.kind() {
        ErrorKind::Io => ArchiveError::Io,
        ErrorKind::UnsupportedFeature
        | ErrorKind::UnsupportedFormat
        | ErrorKind::PasswordRequired => index
            .map_or(ArchiveError::UnsupportedContainer, |index| {
                ArchiveError::UnsupportedEntry { index }
            }),
        ErrorKind::ResourceLimit => limit(match error.limit_detail().map(|detail| detail.kind) {
            Some(rars::LimitKind::HeaderCount) => Limit::Entries,
            Some(rars::LimitKind::HeaderBytes) => Limit::DirectoryBytes,
            Some(rars::LimitKind::MemberOutput) => Limit::FileBytes,
            Some(rars::LimitKind::TotalOutput) => Limit::TotalBytes,
            _ => Limit::DecoderMemory,
        }),
        _ => index.map_or(ArchiveError::InvalidContainer, |index| {
            ArchiveError::CorruptEntry { index }
        }),
    }
}
