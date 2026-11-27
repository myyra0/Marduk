//! B01.3/C01 packed game-archive inventory oracle.
//!
//! The archive bytes come from the frozen synthetic builders in
//! `crates/archive/tests/fixtures/game_archives.rs`; no game asset is copied.

#[path = "../../archive/tests/fixtures/game_archives.rs"]
#[allow(dead_code)]
mod archive_fixture;

use marduk_archive::{ArchiveLimits, M1_ZIP_LIMITS};
use marduk_core::{
    ids::{MemberId, ModId, ProfileId, ProfileRevision},
    profiles::{ProfileMember, ProfileSnapshot},
    resolve::{ResolvedInputs, resolve_files},
    targets::{RelativePath, RootRole, TargetFile},
};
use marduk_workspace::{
    ArchiveDiagnosticReason, ArchiveSource, FileIndexScope, FileOriginDto, Role, Target,
    file_index_view, game_archive_inventory,
};

const LOOSE_PATH: &str = "textures/Winner.dds";
const PACKED_PATH: &str = "textures/oracle/witness.nif";

fn file(path: &str) -> TargetFile {
    TargetFile {
        root: RootRole::Data,
        relative: RelativePath::parse(path).unwrap(),
    }
}

fn source<'a>(archive: &str, bytes: &'a [u8]) -> ArchiveSource<'a> {
    ArchiveSource {
        archive: file(archive),
        member: MemberId::new(11),
        mod_id: ModId::new(41),
        bytes,
    }
}

fn loose_resolution() -> marduk_core::resolve::ResolvedFiles {
    let mod_id = ModId::new(41);
    resolve_files(
        &ProfileSnapshot {
            id: ProfileId::new(3),
            revision: ProfileRevision::from_u64(13),
            members: vec![ProfileMember {
                id: MemberId::new(11),
                mod_id,
                enabled: true,
            }],
        },
        &ResolvedInputs {
            manifests: [(mod_id, vec![file(LOOSE_PATH)])].into_iter().collect(),
            inventory: None,
        },
    )
    .unwrap()
}

#[test]
fn packed_entry_reports_exact_archive_path_and_length() {
    let bytes = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let inventory = game_archive_inventory(&[source("Synthetic.bsa", &bytes)], M1_ZIP_LIMITS);

    assert!(
        inventory.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        inventory.diagnostics
    );
    assert_eq!(inventory.archives.len(), 1);
    let archive = &inventory.archives[0];
    assert_eq!(archive.archive.root, RootRole::Data);
    assert_eq!(archive.archive.relative.as_str(), "Synthetic.bsa");
    assert_eq!(archive.member, MemberId::new(11));
    assert_eq!(archive.mod_id, ModId::new(41));
    assert_eq!(archive.entries.len(), 1);

    assert_eq!(inventory.entries.len(), 1);
    let entry = &inventory.entries[0];
    assert_eq!(entry.archive.root, RootRole::Data);
    assert_eq!(entry.archive.relative.as_str(), "Synthetic.bsa");
    assert_eq!(entry.entry.root, RootRole::Data);
    assert_eq!(entry.entry.relative.as_str(), PACKED_PATH);
    assert_eq!(entry.len, 72);
}

#[test]
fn packed_rows_stay_distinct_from_loose_files() {
    let bytes = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let inventory = game_archive_inventory(&[source("Synthetic.bsa", &bytes)], M1_ZIP_LIMITS);
    assert_eq!(inventory.entries.len(), 1, "one admitted packed entry");

    let resolved = loose_resolution();
    let scope = FileIndexScope {
        installation_id: "2".to_owned(),
        profile_id: "3".to_owned(),
        revision: resolved.revision.to_hex(),
        index_id: "1".to_owned(),
    };
    let view = file_index_view(scope, &resolved, &inventory.archives, &[]).unwrap();

    assert_eq!(view.loose.len(), 1);
    assert_eq!(
        view.loose[0].target,
        Target {
            role: Role::Data,
            path: LOOSE_PATH.to_owned()
        }
    );
    assert!(
        view.loose.iter().all(|row| row.target.path != PACKED_PATH),
        "a packed index never becomes a loose row"
    );

    assert_eq!(view.packed.len(), 1);
    assert_eq!(
        view.packed[0].target,
        Target {
            role: Role::Data,
            path: PACKED_PATH.to_owned()
        }
    );
    assert!(matches!(
        view.packed[0].winner,
        FileOriginDto::Archive { .. }
    ));
    assert_eq!(
        view.packed[0].candidates,
        [FileOriginDto::Archive {
            member_id: "11".to_owned(),
            mod_id: "41".to_owned(),
            archive: Target {
                role: Role::Data,
                path: "Synthetic.bsa".to_owned(),
            },
            entry: PACKED_PATH.to_owned(),
        }]
    );
}

#[test]
fn unsupported_and_corrupt_archives_do_not_abort_the_inventory() {
    let good = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let mut unsupported = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    unsupported[4..8].copy_from_slice(&106u32.to_le_bytes());
    let mut corrupt = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    corrupt.truncate(64);

    let inventory = game_archive_inventory(
        &[
            source("Synthetic.bsa", &good),
            source("Future.bsa", &unsupported),
            source("Truncated.bsa", &corrupt),
        ],
        M1_ZIP_LIMITS,
    );

    assert_eq!(inventory.archives.len(), 1, "the good archive stays");
    assert_eq!(inventory.entries.len(), 1);
    assert_eq!(inventory.diagnostics.len(), 2);
    assert_eq!(
        inventory.diagnostics[0].archive.relative.as_str(),
        "Future.bsa"
    );
    assert_eq!(
        inventory.diagnostics[0].reason,
        ArchiveDiagnosticReason::Unsupported
    );
    assert_eq!(
        inventory.diagnostics[1].archive.relative.as_str(),
        "Truncated.bsa"
    );
    assert_eq!(
        inventory.diagnostics[1].reason,
        ArchiveDiagnosticReason::Corrupt
    );
}

#[test]
fn unsupported_member_and_limits_are_distinct() {
    let good = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let unsupported = archive_fixture::dx10_texture(98, 0, 8);
    let inventory = game_archive_inventory(
        &[
            source("Texture.ba2", &unsupported),
            source("Good.bsa", &good),
            source("Truncated.bsa", &good[..64]),
        ],
        M1_ZIP_LIMITS,
    );
    let limited = game_archive_inventory(
        &[source("Limited.bsa", &good)],
        ArchiveLimits {
            max_entries: 0,
            ..M1_ZIP_LIMITS
        },
    );

    assert_eq!(
        inventory
            .diagnostics
            .iter()
            .chain(&limited.diagnostics)
            .map(|diagnostic| (
                diagnostic.archive.relative.as_str(),
                format!("{:?}", diagnostic.reason)
            ))
            .collect::<Vec<_>>(),
        [
            ("Texture.ba2", "Unsupported".to_owned()),
            ("Truncated.bsa", "Corrupt".to_owned()),
            ("Limited.bsa", "LimitExceeded".to_owned())
        ]
    );
    assert_eq!(inventory.archives.len(), 1);
    assert_eq!(inventory.archives[0].archive.relative.as_str(), "Good.bsa");
    assert_eq!(inventory.entries.len(), 1);
    assert!(limited.archives.is_empty());
    assert!(limited.entries.is_empty());
}

#[test]
fn unsupported_container_archive_is_diagnostic() {
    let bsa = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let ba2 = archive_fixture::dx10();
    let inventory = game_archive_inventory(
        &[
            source("Good.bsa", &bsa),
            source("NotPacked.bsa", b"PK\x03\x04not a game archive"),
            source("Good.ba2", &ba2),
        ],
        M1_ZIP_LIMITS,
    );

    assert_eq!(inventory.diagnostics.len(), 1);
    assert_eq!(inventory.diagnostics[0].archive.root, RootRole::Data);
    assert_eq!(
        inventory.diagnostics[0].archive.relative.as_str(),
        "NotPacked.bsa"
    );
    assert_eq!(
        inventory.diagnostics[0].reason,
        ArchiveDiagnosticReason::Unsupported
    );
    assert_eq!(
        inventory
            .archives
            .iter()
            .map(|archive| archive.archive.relative.as_str())
            .collect::<Vec<_>>(),
        ["Good.bsa", "Good.ba2"]
    );
    assert_eq!(
        inventory
            .entries
            .iter()
            .map(|entry| (
                entry.archive.root,
                entry.archive.relative.as_str(),
                entry.entry.root,
                entry.entry.relative.as_str(),
                entry.len,
            ))
            .collect::<Vec<_>>(),
        [
            (RootRole::Data, "Good.bsa", RootRole::Data, PACKED_PATH, 72),
            (
                RootRole::Data,
                "Good.ba2",
                RootRole::Data,
                "textures/oracle/check.dds",
                172,
            ),
        ]
    );
}

#[test]
fn archives_keep_source_order() {
    let bsa = archive_fixture::bsa105(archive_fixture::BSA_LZ4);
    let ba2 = archive_fixture::gnrl([PACKED_PATH, archive_fixture::GNRL_NAMES[1]], 16);
    let inventory = game_archive_inventory(
        &[source("ZFirst.bsa", &bsa), source("ALast.ba2", &ba2)],
        M1_ZIP_LIMITS,
    );

    assert!(inventory.diagnostics.is_empty());
    assert_eq!(
        inventory
            .archives
            .iter()
            .map(|archive| (
                archive.archive.relative.as_str(),
                archive
                    .entries
                    .iter()
                    .map(|entry| entry.relative.as_str())
                    .collect::<Vec<_>>(),
            ))
            .collect::<Vec<_>>(),
        [
            ("ZFirst.bsa", vec![PACKED_PATH]),
            ("ALast.ba2", vec![PACKED_PATH, "scripts/oracle/raw.pex"]),
        ]
    );
    let resolved = loose_resolution();
    let scope = FileIndexScope {
        installation_id: "2".to_owned(),
        profile_id: "3".to_owned(),
        revision: resolved.revision.to_hex(),
        index_id: "1".to_owned(),
    };
    let view = file_index_view(scope, &resolved, &inventory.archives, &[]).unwrap();
    let shared = view
        .packed
        .iter()
        .find(|row| row.target.path == PACKED_PATH)
        .expect("both archives contain the shared packed entry");
    let origin = |path: &str| FileOriginDto::Archive {
        member_id: "11".to_owned(),
        mod_id: "41".to_owned(),
        archive: Target {
            role: Role::Data,
            path: path.to_owned(),
        },
        entry: PACKED_PATH.to_owned(),
    };
    assert_eq!(
        shared.candidates,
        [origin("ZFirst.bsa"), origin("ALast.ba2")]
    );
    assert_eq!(shared.winner, origin("ALast.ba2"));
}
