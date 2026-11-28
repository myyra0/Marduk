//! D02.1 bounded offline preview oracle.
//!
//! The archive bytes come from the frozen synthetic builders in
//! `crates/archive/tests/fixtures`; no game asset is copied.

#[path = "../../archive/tests/fixtures/game_archives.rs"]
#[allow(dead_code)]
mod archive_fixture;
mod support;
#[path = "../../archive/tests/fixtures/mod.rs"]
#[allow(dead_code)]
mod zip_fixture;

use std::fs;

use marduk_workspace::{
    ArchivePreview, ArchivePreviewEntry, ArchivePreviewFormat, Code, Envelope, FileIndexRequest,
    FileIndexScope, FileIndexView, FileMutation, FileMutationApplyRequest, FileMutationPreview,
    FileMutationPreviewRequest, FileOriginDto, FilePreview, FilePreviewRequest, ModFile,
    PreviewContent, PreviewUnavailable, Request, Role, Snapshot, TEXT_PREVIEW_BYTES, Target,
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
}

impl Lab {
    fn new() -> Self {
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
                "memberIds": [text.member_id, loose.member_id, packed.member_id],
                "enabled": true,
            }),
        )));

        let view: FileIndexView = result(fixture.workspace.dispatch(Request::file_index(
            &FileIndexRequest {
                installation_id: installation.clone(),
                profile_id: profile.clone(),
            },
        )));
        let origin = |path: &str| FileOriginDto::Mod(Self::mod_file(&view, path));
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
