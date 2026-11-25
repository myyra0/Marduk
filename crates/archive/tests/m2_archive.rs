//! M2-I01 reader-family witnesses.
//!
//! Every fixture below is checked-in bytes produced by independent tooling
//! (7-Zip, GNU tar, gzip, bzip2, xz, Python's zipfile/tarfile), never by the
//! reader under test. Admission must reject a whole archive before any visitor
//! sees bytes; a streamed failure must never report success.

use std::fs::File;
use std::io::Read;
use std::path::PathBuf;

use marduk_archive::{ArchiveError, ArchiveFormat, LimitKind, M1_ZIP_LIMITS, admit_archive};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/m2")
        .join(name)
}

struct Streamed {
    seen: Vec<(usize, Vec<u8>)>,
    result: Result<(), ArchiveError>,
}

fn admit(name: &str) -> Result<marduk_archive::AdmittedArchive<File>, ArchiveError> {
    admit_archive(File::open(fixture(name)).unwrap(), M1_ZIP_LIMITS)
}

fn stream(mut archive: marduk_archive::AdmittedArchive<File>) -> Streamed {
    let mut seen = Vec::new();
    let result = archive.stream_entries(|index, reader| {
        let mut bytes = Vec::new();
        reader
            .read_to_end(&mut bytes)
            .map_err(|_| ArchiveError::Io)?;
        seen.push((index, bytes));
        Ok(())
    });
    Streamed { seen, result }
}

#[test]
fn each_supported_container_streams_same_payload() {
    let cases = [
        ("payload.zip", ArchiveFormat::Zip),
        ("payload-solid.7z", ArchiveFormat::SevenZ),
        ("payload-nonsolid.7z", ArchiveFormat::SevenZ),
        ("payload-bcj.7z", ArchiveFormat::SevenZ),
        // A 7z archive named as a ZIP is selected by its bytes, not its suffix.
        ("payload-disguised.zip", ArchiveFormat::SevenZ),
        ("payload.tar", ArchiveFormat::Tar),
        ("payload.tar.gz", ArchiveFormat::TarGz),
        ("payload-multigzip.tar.gz", ArchiveFormat::TarGz),
        ("payload-dot.tar.gz", ArchiveFormat::TarGz),
        ("payload-pax-global.tar.gz", ArchiveFormat::TarGz),
        ("payload.tar.bz2", ArchiveFormat::TarBz2),
        ("payload.tar.xz", ArchiveFormat::TarXz),
    ];

    for (name, format) in cases {
        let mut archive = admit(name).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!(archive.format(), format, "{name}");
        let manifest: Vec<_> = archive
            .entries()
            .iter()
            .map(|entry| (entry.path.as_str(), entry.uncompressed_len))
            .collect();
        assert_eq!(
            manifest,
            [("Data/textures/winner.dds", 4)],
            "{name} admitted order"
        );

        let Streamed { seen, result } = stream(archive);
        assert_eq!(result, Ok(()), "{name} stream result");
        assert_eq!(
            seen,
            [(0, b"mod\n".to_vec())],
            "{name} emitted bytes and index"
        );
    }
}

/// Admission refuses the whole archive; no callback runs and no payload byte
/// can reach a caller sink.
#[test]
fn failed_entry_cannot_publish_replacement() {
    let cases = [
        ("bad-path.zip", Some(ArchiveError::UnsafeName { index: 1 })),
        ("bad-path.tar", Some(ArchiveError::UnsafeName { index: 1 })),
        ("duplicate.zip", Some(ArchiveError::DuplicateRawName)),
        ("duplicate.tar", Some(ArchiveError::DuplicateRawName)),
        (
            "symlink.tar",
            Some(ArchiveError::UnsupportedEntry { index: 0 }),
        ),
        (
            "payload-symlink.7z",
            Some(ArchiveError::UnsupportedEntry { index: 0 }),
        ),
        (
            "payload-unsupported.7z",
            Some(ArchiveError::UnsupportedEntry { index: 0 }),
        ),
        // A verified container whose payload is truncated fails while
        // streaming; it still never reports success.
        ("truncated.7z", None),
        ("truncated.tar.gz", None),
        // gzip bytes that do not decode to a verified TAR header are refused,
        // not treated as an empty archive.
        ("not-tar.gz", None),
    ];

    for (name, expected) in cases {
        match admit(name) {
            Err(error) => {
                if let Some(expected) = expected {
                    assert_eq!(error, expected, "{name} admission error");
                }
            }
            Ok(archive) => {
                assert!(
                    expected.is_none(),
                    "{name} was admitted but must be refused at admission"
                );
                let Streamed { seen, result } = stream(archive);
                assert!(
                    result.is_err(),
                    "{name} streamed successfully after a refusal case: {seen:?}"
                );
            }
        }
    }
}

/// A 7z zero-length member has no stream. It must still reach the visitor so an
/// empty payload file is published rather than silently dropped.
/// A PAX long path with many leading `./` components must be normalized in one
/// pass, not by copying the suffix per prefix.
#[test]
fn deep_dot_rooted_path_is_linear_and_admitted() {
    let mut archive = admit("payload-deep-dot.tar.gz").unwrap();
    assert_eq!(
        archive.entries()[0].path.as_str(),
        "Data/textures/winner.dds"
    );
    let Streamed { seen, result } = stream(archive);
    assert_eq!(result, Ok(()));
    assert_eq!(seen, [(0, b"mod\n".to_vec())]);
}

#[test]
fn sevenz_empty_file_is_admitted_and_streamed() {
    let mut archive = admit("payload-empty.7z").unwrap();
    assert_eq!(
        archive
            .entries()
            .iter()
            .map(|entry| (entry.path.as_str(), entry.uncompressed_len))
            .collect::<Vec<_>>(),
        [
            ("Data/textures/empty.dds", 0),
            ("Data/textures/winner.dds", 4)
        ]
    );
    let Streamed { seen, result } = stream(archive);
    assert_eq!(result, Ok(()));
    let mut seen = seen;
    seen.sort_by_key(|(index, _)| *index);
    assert_eq!(
        seen,
        [(0, Vec::new()), (1, b"mod\n".to_vec())],
        "the empty member is visited with its admitted index"
    );
}

#[test]
fn sevenz_decoder_memory_ceiling_refuses_before_payload() {
    let name = "payload-bigmem.7z";
    let error = match admit(name) {
        Ok(archive) => {
            let Streamed { seen, result } = stream(archive);
            panic!("{name} must be refused at admission; streamed {seen:?} then {result:?}");
        }
        Err(error) => error,
    };
    assert_eq!(
        error,
        ArchiveError::LimitExceeded {
            kind: LimitKind::DecoderMemory
        },
        "{name} must be refused by the pinned decoder memory ceiling"
    );
}

#[test]
fn admission_is_not_driven_by_the_file_suffix() {
    let archive = admit("payload-disguised.zip").unwrap();
    assert_eq!(archive.format(), ArchiveFormat::SevenZ);
    assert_eq!(
        archive.entries()[0].path.as_str(),
        "Data/textures/winner.dds"
    );
}
