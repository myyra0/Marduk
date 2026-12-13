use std::io::{Seek, Write};

use marduk_archive::{ArchiveError, M1_ZIP_LIMITS, admit_archive_file};

const VALID: &[u8] = include_bytes!("fixtures/rar/stored-rar5.rar");
const INCOMPLETE: &[u8] = include_bytes!("fixtures/rar/incomplete-rar5.rar");
const RAR4: &[u8] = include_bytes!("fixtures/rar/stored-rar4.rar");

fn file(bytes: &[u8]) -> std::fs::File {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    file.rewind().unwrap();
    file
}

#[test]
fn solid_rar_keeps_history_and_checks_skipped_members() {
    let rar4 = include_bytes!("fixtures/rar/solid-rar4.rar");
    let rar5 = include_bytes!("fixtures/rar/solid-rar5.rar");
    let mut input = file(rar4);
    let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
    let mut streamed = Vec::new();
    archive
        .stream_entries(|_, reader| {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes).unwrap();
            streamed.push(bytes);
            Ok(())
        })
        .unwrap();
    assert_eq!(
        streamed,
        [
            b"shared prefix shared prefix shared prefix alpha\n".to_vec(),
            b"shared prefix shared prefix shared prefix beta\n".to_vec(),
        ]
    );
    assert!(matches!(
        archive.copy_entry_within(1, &mut Vec::new(), 0),
        Err(ArchiveError::LimitExceeded { .. })
    ));
    let mut input = file(rar5);
    let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
    let mut visited = Vec::new();
    archive
        .stream_entries(|index, reader| {
            let mut word = [0; 4];
            reader.read_exact(&mut word).unwrap();
            assert_eq!(u32::from_le_bytes(word), index as u32);
            visited.push(index);
            Ok(())
        })
        .unwrap();
    assert_eq!(visited, [0, 1, 2, 3]);
}

#[test]
fn corrupt_rar_payload_fails_even_with_a_skipping_visitor() {
    let mut corrupt = VALID.to_vec();
    corrupt[55] ^= 1;
    let mut input = file(&corrupt);
    let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
    assert_eq!(
        archive.stream_entries(|_, _| Ok(())),
        Err(ArchiveError::CorruptEntry { index: 0 })
    );
}

#[test]
fn a_failed_rar_visitor_releases_the_decoder() {
    let mut input = file(VALID);
    let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
    assert_eq!(
        archive.stream_entries(|_, _| Err(ArchiveError::MissingEntry { index: 0 })),
        Err(ArchiveError::MissingEntry { index: 0 })
    );
    let mut bytes = Vec::new();
    assert_eq!(archive.copy_entry(0, &mut bytes).unwrap(), 2);
    assert_eq!(bytes, b"b\n");
}

#[test]
fn valid_rar_members_use_the_common_manifest_and_stream() {
    for fixture in [RAR4, VALID] {
        let mut input = file(fixture);
        let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
        assert_eq!(archive.entries().len(), 1);
        assert_eq!(archive.entries()[0].path.as_str(), "textures/winner.dds");
        let mut bytes = Vec::new();
        archive
            .stream_entries(|index, reader| {
                assert_eq!(index, 0);
                reader.read_to_end(&mut bytes).unwrap();
                Ok(())
            })
            .unwrap();
        assert_eq!(bytes, b"b\n");
    }
}

#[test]
fn truncated_extra_metadata_keeps_the_verified_member() {
    // 7-Zip, UnRAR and both reference apps read this archive: the optional
    // record is short, the file data and its checksum are intact.
    let mut input = file(INCOMPLETE);
    let mut archive = admit_archive_file(&mut input, M1_ZIP_LIMITS).unwrap();
    let mut bytes = Vec::new();
    archive.copy_entry(0, &mut bytes).unwrap();
    assert_eq!(bytes, b"b\n");
}

#[test]
fn a_short_rar_header_is_refused_at_admission() {
    let truncated = include_bytes!("fixtures/rar/truncated-rar5.rar");
    assert!(matches!(
        admit_archive_file(&mut file(truncated), M1_ZIP_LIMITS),
        Err(ArchiveError::InvalidContainer)
    ));
}
