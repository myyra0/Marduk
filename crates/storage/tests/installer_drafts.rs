//! I02.3a frozen storage oracle. Archive and profile inputs are synthetic.

#[allow(dead_code)]
#[path = "../../archive/tests/fixtures/mod.rs"]
mod zip_fixture;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::panic::{AssertUnwindSafe, catch_unwind, panic_any};
use std::path::{Path, PathBuf};

use marduk_archive::installers::{detect_fomod_marker, parse_fomod};
use marduk_archive::{M1_ZIP_LIMITS, admit_archive};
use marduk_core::ids::ProfileId;
use marduk_core::import::{ArchiveError, BeginImport, ImportError, ImportTarget, SelectiveMapping};
use marduk_core::installer::{
    InstallerFormat, InstallerInputs, InstallerProfile, InstallerView, OptionId, evaluate_installer,
};
use marduk_core::targets::RelativePath;
use marduk_storage::Catalog;
use marduk_storage::installer_drafts::{
    DraftError, InstallerArchive, InstallerChild, InstallerChildOutcome, InstallerChildReceipt,
    InstallerChildResult, InstallerChildren, InstallerDraft, InstallerPlanSource, InstallerScope,
    ReviewedInstallerPlan,
};
use marduk_storage::library::ModlistEdit;
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use zip_fixture::{ClassicZip, Record};

const PARSER_VERSION: u32 = 1;
const A: OptionId = OptionId {
    step: 0,
    group: 0,
    option: 0,
};
const B: OptionId = OptionId {
    step: 0,
    group: 0,
    option: 1,
};
const CONTEXT: &str = "textures/context.dds";
const MODULE: &str = r#"<config>
  <moduleName>Fixture</moduleName>
  {dependency}
  <requiredInstallFiles><file source="base.dds" destination="textures/base.dds"/></requiredInstallFiles>
  <installSteps><installStep name="Step"><optionalFileGroups>
    <group name="Choice" type="SelectExactlyOne"><plugins>
      <plugin name="A"><files><file source="a.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
      <plugin name="B"><files><file source="b.dds" destination="textures/choice.dds"/></files>
        <typeDescriptor><type name="Optional"/></typeDescriptor></plugin>
    </plugins></group>
  </optionalFileGroups></installStep></installSteps>
</config>"#;

fn fomod(b: &[u8], file_dependency: bool) -> Vec<u8> {
    let dependency = if file_dependency {
        r#"<moduleDependencies><fileDependency file="textures/context.dds" state="Active"/></moduleDependencies>"#
    } else {
        ""
    };
    fomod_with_dependencies(b, dependency)
}

fn fomod_with_dependencies(b: &[u8], dependency: &str) -> Vec<u8> {
    let xml = MODULE.replace("{dependency}", dependency);
    ClassicZip::new(&[
        Record::file(b"fomod/ModuleConfig.xml", xml.as_bytes()),
        Record::file(b"base.dds", b"base\n"),
        Record::file(b"a.dds", b"a\n"),
        Record::file(b"b.dds", b),
    ])
    .bytes
}

fn children_zip() -> Vec<u8> {
    ClassicZip::new(&[
        Record::file(b"a.dds", b"new A\n"),
        Record::file(b"b.dds", b"new B\n"),
        Record::file(b"c.dds", b"new C\n"),
    ])
    .bytes
}

fn evaluate(
    input: impl Read + Seek,
    profile: &InstallerProfile,
    choices: &BTreeMap<OptionId, bool>,
) -> Result<InstallerView, DraftError> {
    let archive_error = |error| DraftError::Import(ImportError::Archive(error));
    let mut archive = admit_archive(input, M1_ZIP_LIMITS).map_err(archive_error)?;
    let admitted_names: Vec<_> = archive
        .entries()
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let index = detect_fomod_marker(&admitted_names)
        .map_err(DraftError::Installer)?
        .ok_or(DraftError::Import(ImportError::UnsupportedInstaller))?;
    let mut xml = Vec::new();
    archive
        .stream_entries(|entry, reader| {
            if entry == index {
                reader
                    .take(4 * 1024 * 1024 + 1)
                    .read_to_end(&mut xml)
                    .map_err(|_| ArchiveError::Io)?;
            }
            Ok(())
        })
        .map_err(archive_error)?;
    let definition = parse_fomod(&xml, &admitted_names).map_err(DraftError::Installer)?;
    evaluate_installer(
        &definition,
        &InstallerInputs {
            admitted_names,
            profile: profile.clone(),
        },
        choices,
    )
    .map_err(DraftError::Installer)
}

fn reevaluate(
    input: &mut File,
    profile: &InstallerProfile,
    choices: &BTreeMap<OptionId, bool>,
) -> Result<InstallerView, DraftError> {
    evaluate(input, profile, choices)
}

fn scope(profile: u64) -> InstallerScope {
    InstallerScope {
        installation: 1,
        profile: ProfileId::new(profile),
    }
}

fn fixture() -> Option<(tempfile::TempDir, Catalog)> {
    let root = tempfile::tempdir().unwrap();
    let mut catalog = Catalog::open(root.path()).unwrap();
    if !catalog.stage_available() {
        eprintln!("native installer staging unavailable on fixture volume");
        return None;
    }
    catalog.proof_seed_installation();
    catalog.create_profile(1, "First", &[]).unwrap();
    Some((root, catalog))
}

fn append(name: &str) -> ImportTarget {
    ImportTarget::Append {
        display_name: name.into(),
    }
}

fn install_prior(catalog: &mut Catalog, name: &str, path: &str, bytes: &[u8]) {
    let zip = ClassicZip::new(&[Record::file(path.as_bytes(), bytes)]).bytes;
    let profile = scope(1).profile;
    let plan = BeginImport {
        profile,
        expected_revision: catalog.profile_token(profile).unwrap(),
        target: append(name),
    };
    let import = catalog.prepare_import(zip.as_slice(), plan).unwrap();
    catalog.publish_import(import.id).unwrap();
}

#[track_caller]
fn accepted<T: std::fmt::Debug>(result: Result<T, DraftError>) -> T {
    assert!(result.is_ok(), "expected acceptance, got {result:?}");
    result.unwrap()
}

fn save(
    catalog: &mut Catalog,
    owner: InstallerScope,
    archive: &[u8],
    choice: OptionId,
) -> InstallerDraft {
    let at = catalog.profile_token(owner.profile).unwrap();
    accepted(catalog.save_installer_draft(
        owner,
        at,
        InstallerArchive {
            format: InstallerFormat::Fomod,
            sha256: Sha256::digest(archive).into(),
            parser_version: PARSER_VERSION,
        },
        BTreeMap::from([(choice, true)]),
        archive,
    ))
}

fn draft_path(root: &Path, draft: &InstallerDraft, extension: &str) -> PathBuf {
    root.join("profiles")
        .join(draft.key.profile.get().to_string())
        .join("installer-drafts")
        .join(format!("{}.{extension}", draft.key.id.get()))
}

fn draft_plan(
    catalog: &mut Catalog,
    draft: &InstallerDraft,
    mapping: SelectiveMapping,
) -> Result<ReviewedInstallerPlan, DraftError> {
    catalog.preview_installer_plan(
        InstallerPlanSource::Draft {
            key: draft.key,
            at: draft.at,
        },
        InstallerChildren::Single(InstallerChild {
            target: append("Selected"),
            mapping,
        }),
    )
}

fn child(index: usize, target: ImportTarget) -> InstallerChild {
    let mut targets_by_entry = vec![Vec::new(); 3];
    targets_by_entry[index].push(RelativePath::parse("textures/choice.dds").unwrap());
    InstallerChild {
        target,
        mapping: SelectiveMapping {
            label: "declared".into(),
            targets_by_entry,
        },
    }
}

#[test]
fn installer_reopen_invalidates_old_apply() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    let archive = fomod(b"b\n", false);
    let view = evaluate(
        Cursor::new(&archive),
        &InstallerProfile::default(),
        &BTreeMap::from([(B, true)]),
    )
    .unwrap();
    assert_eq!(view.selected, BTreeMap::from([(A, false), (B, true)]));
    let saved = save(&mut catalog, scope(1), &archive, B);
    let old = accepted(draft_plan(&mut catalog, &saved, view.mapping.unwrap()));

    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    let (reopened, view) =
        accepted(catalog.resume_installer_draft(saved.key, PARSER_VERSION, None, reevaluate));
    assert_eq!(reopened.key, saved.key);
    assert!(reopened.at > saved.at);
    assert_eq!(reopened.choices, BTreeMap::from([(B, true)]));
    assert_eq!(view.selected, BTreeMap::from([(A, false), (B, true)]));
    let mapping = view.mapping.unwrap();
    assert_eq!(
        draft_plan(&mut catalog, &saved, mapping.clone()).unwrap_err(),
        DraftError::StaleDraft
    );
    assert_eq!(
        catalog.apply_installer_plan(old.key).unwrap_err(),
        DraftError::StaleDraft
    );
    assert!(
        catalog
            .snapshot(saved.key.profile)
            .unwrap()
            .members
            .is_empty()
    );

    let review = accepted(draft_plan(&mut catalog, &reopened, mapping));
    let results = accepted(catalog.apply_installer_plan(review.key));
    let [result] = results.as_slice() else {
        panic!("expected one child: {results:?}")
    };
    let InstallerChildOutcome::Complete(receipt) = result.outcome else {
        panic!("expected committed child: {result:?}");
    };
    let snapshot = catalog.snapshot(saved.key.profile).unwrap();
    assert_eq!(snapshot.revision, receipt.revision);
    assert_eq!(snapshot.members.len(), 1);
    let member = &snapshot.members[0];
    assert_eq!((member.id, member.mod_id), (receipt.member, receipt.mod_id));
    let installed = catalog.mod_path_for(member.mod_id.get()).unwrap();
    let names = |dir: &Path| {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&installed), ["textures"]);
    assert_eq!(
        names(&installed.join("textures")),
        ["base.dds", "choice.dds"]
    );
    assert_eq!(
        fs::read(installed.join("textures/base.dds")).unwrap(),
        b"base\n"
    );
    assert_eq!(
        fs::read(installed.join("textures/choice.dds")).unwrap(),
        b"b\n"
    );
}

#[test]
fn installer_two_dialogs_are_isolated() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    catalog.create_profile(1, "Second", &[]).unwrap();
    let archive = fomod(b"b\n", false);
    let first = save(&mut catalog, scope(1), &archive, B);
    let second = save(&mut catalog, scope(2), &archive, A);
    assert!(second.key.id > first.key.id);
    let document = draft_path(root.path(), &second, "toml");
    let source = draft_path(root.path(), &second, "archive");
    let (old_document, old_source) = (fs::read(&document).unwrap(), fs::read(&source).unwrap());
    let data: toml::Table = toml::from_slice(&old_document).unwrap();
    assert_eq!(
        data.get("version").and_then(toml::Value::as_integer),
        Some(1)
    );
    assert_eq!(old_source, archive);
    let old_profile = catalog.profile_token(second.key.profile).unwrap();
    let view = evaluate(
        Cursor::new(&archive),
        &InstallerProfile::default(),
        &first.choices,
    )
    .unwrap();
    let review = accepted(draft_plan(&mut catalog, &first, view.mapping.unwrap()));
    let result = accepted(catalog.apply_installer_plan(review.key));
    assert!(
        matches!(result.as_slice(), [child] if matches!(child.outcome, InstallerChildOutcome::Complete(_)))
    );

    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    assert_eq!(accepted(catalog.get_installer_draft(second.key)), second);
    assert_eq!(second.choices, BTreeMap::from([(A, true)]));
    assert_eq!(fs::read(document).unwrap(), old_document);
    assert_eq!(fs::read(source).unwrap(), old_source);
    let snapshot = catalog.snapshot(second.key.profile).unwrap();
    assert_eq!(snapshot.revision, old_profile);
    assert!(snapshot.members.is_empty());

    let bain = ClassicZip::new(&[
        Record::file(b"00 Base/textures/base.dds", b"base\n"),
        Record::file(b"01 Optional/textures/bonus.dds", b"bonus\n"),
    ])
    .bytes;
    assert_eq!(
        catalog
            .save_installer_draft(
                scope(2),
                old_profile,
                InstallerArchive {
                    format: InstallerFormat::Bain,
                    sha256: Sha256::digest(&bain).into(),
                    parser_version: PARSER_VERSION,
                },
                BTreeMap::new(),
                bain.as_slice(),
            )
            .unwrap_err(),
        DraftError::Import(ImportError::UnsupportedInstaller)
    );
}

#[test]
fn independent_children_report_partial_publication() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    install_prior(&mut catalog, "B", "textures/choice.dds", b"prior B\n");
    let owner = scope(1);
    let before = catalog.snapshot(owner.profile).unwrap();
    let b = &before.members[0];
    let b_folder = catalog.mod_path_for(b.mod_id.get()).unwrap();
    let archive = children_zip();
    let review = accepted(catalog.preview_installer_plan(
        InstallerPlanSource::Admitted {
            scope: owner,
            expected_revision: before.revision,
            archive_sha256: Sha256::digest(&archive).into(),
            input: &mut archive.as_slice(),
        },
        InstallerChildren::Independent(vec![
            child(0, append("A")),
            child(1, ImportTarget::Replace { member: b.id }),
            child(2, append("C")),
        ]),
    ));
    let db = Connection::open(root.path().join("catalog.sqlite3")).unwrap();
    // Fail B's real import before the durable publication intent (and move).
    db.execute_batch(&format!(
        "CREATE TRIGGER fail_b BEFORE UPDATE OF publication ON imports \
         WHEN NEW.publication = 'intended' AND NEW.member_id = {} \
         BEGIN SELECT RAISE(ABORT, 'synthetic pre-commit refusal'); END;",
        b.id.get()
    ))
    .unwrap();
    let result = accepted(catalog.apply_installer_plan(review.key));
    let [a, failed, c] = result.as_slice() else {
        panic!("expected three ordered children: {result:?}")
    };
    assert_eq!([a.index, failed.index, c.index], [0, 1, 2]);
    assert_eq!(a.target, append("A"));
    assert_eq!(failed.target, ImportTarget::Replace { member: b.id });
    assert_eq!(c.target, append("C"));
    let InstallerChildOutcome::Complete(receipt) = a.outcome else {
        panic!("A not committed: {a:?}")
    };
    let InstallerChildOutcome::Failed {
        import: Some(failed_import),
        error: ImportError::Storage,
    } = failed.outcome
    else {
        panic!("expected B's pre-commit refusal: {failed:?}")
    };
    let expected: Vec<u8> = db
        .query_row(
            "SELECT expected_revision FROM imports WHERE id = ?1 AND member_id = ?2 \
         AND publication = 'none' AND result_revision IS NULL",
            [failed_import.get() as i64, b.id.get() as i64],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(expected.as_slice(), receipt.revision.as_bytes());
    assert_eq!(c.outcome, InstallerChildOutcome::Unstarted);
    assert_eq!(
        catalog
            .import_result_names(receipt.import)
            .unwrap()
            .get(&receipt.member)
            .unwrap(),
        "A"
    );
    let snapshot = catalog.snapshot(owner.profile).unwrap();
    assert_eq!(snapshot.revision, receipt.revision);
    assert_eq!(
        snapshot
            .members
            .iter()
            .map(|row| (row.id, row.mod_id))
            .collect::<Vec<_>>(),
        [(b.id, b.mod_id), (receipt.member, receipt.mod_id)]
    );
    let a_folder = catalog.mod_path_for(receipt.mod_id.get()).unwrap();
    assert_eq!(
        fs::read(a_folder.join("textures/choice.dds")).unwrap(),
        b"new A\n"
    );
    assert_eq!(
        fs::read(b_folder.join("textures/choice.dds")).unwrap(),
        b"prior B\n"
    );

    let count = || {
        db.query_row("SELECT count(*) FROM imports", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap()
    };
    let attempts = count();
    db.execute_batch("DROP TRIGGER fail_b").unwrap();
    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    assert_eq!(
        accepted(catalog.installer_plan_outcome(review.key)),
        Some(result.clone())
    );
    assert_eq!(accepted(catalog.apply_installer_plan(review.key)), result);
    assert_eq!(
        catalog.snapshot(owner.profile).unwrap().revision,
        receipt.revision
    );
    assert_eq!(count(), attempts);
}

#[test]
fn draft_resume_requires_the_same_digest_and_seal() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    install_prior(&mut catalog, "Context", CONTEXT, b"present\n");
    let archive = fomod(b"b\n", true);
    let saved = save(&mut catalog, scope(1), &archive, B);
    let document = draft_path(root.path(), &saved, "toml");
    let source = draft_path(root.path(), &saved, "archive");
    let before = fs::read(&document).unwrap();
    fs::remove_file(&source).unwrap();
    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    let changed = fomod(b"x\n", true);
    assert_eq!(archive.len(), changed.len());
    assert_eq!(
        catalog
            .resume_installer_draft(saved.key, PARSER_VERSION, None, reevaluate)
            .unwrap_err(),
        DraftError::MissingInput
    );
    assert_eq!(
        catalog
            .resume_installer_draft(
                saved.key,
                PARSER_VERSION,
                Some(&mut changed.as_slice()),
                reevaluate
            )
            .unwrap_err(),
        DraftError::Import(ImportError::StageChanged)
    );
    assert_eq!(fs::read(&document).unwrap(), before);
    assert!(!source.exists());
    let (reopened, view) = accepted(catalog.resume_installer_draft(
        saved.key,
        PARSER_VERSION,
        Some(&mut archive.as_slice()),
        reevaluate,
    ));
    assert!(reopened.at > saved.at);
    assert_eq!(view.selected.get(&B), Some(&true));
    assert!(view.mapping.is_some());
    assert_eq!(fs::read(source).unwrap(), archive);
    let before = fs::read(&document).unwrap();
    assert_eq!(
        catalog
            .resume_installer_draft(saved.key, PARSER_VERSION + 1, None, reevaluate)
            .unwrap_err(),
        DraftError::StaleDraft
    );
    assert_eq!(fs::read(&document).unwrap(), before);
    let snapshot = catalog.snapshot(saved.key.profile).unwrap();
    let context_mod = catalog
        .mod_path_for(snapshot.members[0].mod_id.get())
        .unwrap();
    fs::remove_file(context_mod.join(CONTEXT)).unwrap();
    assert_eq!(
        catalog.profile_token(saved.key.profile).unwrap(),
        snapshot.revision
    );
    assert_eq!(
        catalog
            .resume_installer_draft(saved.key, PARSER_VERSION, None, reevaluate)
            .unwrap_err(),
        DraftError::StaleDraft
    );
    assert_eq!(fs::read(document).unwrap(), before);
    assert_eq!(
        catalog.snapshot(saved.key.profile).unwrap().members.len(),
        1
    );
}

#[test]
fn duplicate_child_targets_are_refused_at_preview() {
    let Some((_root, mut catalog)) = fixture() else {
        return;
    };
    install_prior(&mut catalog, "Target", "textures/choice.dds", b"prior\n");
    let owner = scope(1);
    let before = catalog.snapshot(owner.profile).unwrap();
    let prior = &before.members[0];
    let target = ImportTarget::Replace { member: prior.id };
    let archive = children_zip();
    let result = catalog.preview_installer_plan(
        InstallerPlanSource::Admitted {
            scope: owner,
            expected_revision: before.revision,
            archive_sha256: Sha256::digest(&archive).into(),
            input: &mut archive.as_slice(),
        },
        InstallerChildren::Independent(vec![child(0, target.clone()), child(1, target.clone())]),
    );
    assert_eq!(
        result.unwrap_err(),
        DraftError::TargetCollision {
            first: 0,
            second: 1
        }
    );
    let after = catalog.snapshot(owner.profile).unwrap();
    assert_eq!(after.revision, before.revision);
    assert_eq!(after.members.len(), 1);
    assert_eq!(after.members[0].mod_id, prior.mod_id);
    let folder = catalog.mod_path_for(prior.mod_id.get()).unwrap();
    assert_eq!(
        fs::read(folder.join("textures/choice.dds")).unwrap(),
        b"prior\n"
    );
}

#[test]
fn post_commit_interruption_recovers_from_receipt() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    let owner = scope(1);
    let archive = children_zip();
    let review = accepted(catalog.preview_installer_plan(
        InstallerPlanSource::Admitted {
            scope: owner,
            expected_revision: catalog.profile_token(owner.profile).unwrap(),
            archive_sha256: Sha256::digest(&archive).into(),
            input: &mut archive.as_slice(),
        },
        InstallerChildren::Independent(vec![
            child(0, append("A")),
            child(1, append("B")),
            child(2, append("C")),
        ]),
    ));
    let mut interrupted = None;
    assert_eq!(
        catalog.proof_apply_installer_plan(review.key, |id| {
            interrupted = Some(id);
            Err(ImportError::Io)
        }),
        Err(DraftError::Import(ImportError::Io))
    );
    let import = interrupted.expect("cut must run after the exact import commits");
    let snapshot = catalog.snapshot(owner.profile).unwrap();
    let [a] = snapshot.members.as_slice() else {
        panic!("only A should be visible at the cut: {snapshot:?}");
    };
    let names = catalog.import_result_names(import).unwrap();
    assert_eq!(names, BTreeMap::from([(a.id, "A".into())]));

    let db = Connection::open(root.path().join("catalog.sqlite3")).unwrap();
    let counts = || {
        db.query_row(
            "SELECT count(*), count(CASE WHEN state = 'committed' THEN 1 END) FROM imports",
            [],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .unwrap()
    };
    assert_eq!(counts(), (1, 1));
    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    let expected = vec![
        InstallerChildResult {
            index: 0,
            target: append("A"),
            outcome: InstallerChildOutcome::Complete(InstallerChildReceipt {
                import,
                member: a.id,
                mod_id: a.mod_id,
                revision: snapshot.revision,
            }),
        },
        InstallerChildResult {
            index: 1,
            target: append("B"),
            outcome: InstallerChildOutcome::Unstarted,
        },
        InstallerChildResult {
            index: 2,
            target: append("C"),
            outcome: InstallerChildOutcome::Unstarted,
        },
    ];
    assert_eq!(accepted(catalog.apply_installer_plan(review.key)), expected);
    assert_eq!(
        accepted(catalog.installer_plan_outcome(review.key)),
        Some(expected.clone())
    );
    assert_eq!(accepted(catalog.apply_installer_plan(review.key)), expected);
    assert_eq!(counts(), (1, 1));
    assert_eq!(
        catalog.profile_token(owner.profile).unwrap(),
        snapshot.revision
    );
}

#[test]
fn close_keeps_receipts_and_refuses_inflight() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    let archive = fomod(b"b\n", false);
    let saved = save(&mut catalog, scope(1), &archive, B);
    let sibling = save(&mut catalog, scope(1), &archive, A);
    let sibling_document = draft_path(root.path(), &sibling, "toml");
    let sibling_bytes = fs::read(&sibling_document).unwrap();
    let (reopened, view) =
        accepted(catalog.resume_installer_draft(saved.key, PARSER_VERSION, None, reevaluate));
    let review = accepted(draft_plan(&mut catalog, &reopened, view.mapping.unwrap()));
    let mut other = Catalog::open(root.path()).unwrap();
    let mut inflight_close = None;
    let result = accepted(catalog.proof_apply_installer_plan(review.key, |_| {
        inflight_close = Some(other.close_installer_draft(reopened.key, reopened.at));
        Ok(())
    }));
    let [child] = result.as_slice() else {
        panic!("expected one child: {result:?}");
    };
    let InstallerChildOutcome::Complete(receipt) = child.outcome else {
        panic!("expected a committed child: {child:?}");
    };
    let names = catalog.import_result_names(receipt.import).unwrap();
    assert_eq!(names, BTreeMap::from([(receipt.member, "Selected".into())]));

    let stale_close = other.close_installer_draft(saved.key, saved.at);
    let after_stale = other.get_installer_draft(reopened.key);
    let idle_close = other.close_installer_draft(reopened.key, reopened.at);
    assert_eq!(
        (inflight_close, stale_close, idle_close),
        (
            Some(Err(DraftError::Import(ImportError::Busy))),
            Err(DraftError::StaleDraft),
            Ok(()),
        )
    );
    assert_eq!(after_stale, Ok(reopened.clone()));

    drop(other);
    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    assert_eq!(
        catalog.get_installer_draft(reopened.key),
        Err(DraftError::MissingInput)
    );
    assert_eq!(
        fs::read(draft_path(root.path(), &reopened, "archive")).unwrap(),
        archive
    );
    assert_eq!(accepted(catalog.get_installer_draft(sibling.key)), sibling);
    assert_eq!(fs::read(sibling_document).unwrap(), sibling_bytes);
    assert_eq!(
        fs::read(draft_path(root.path(), &sibling, "archive")).unwrap(),
        archive
    );
    assert_eq!(catalog.import_result_names(receipt.import).unwrap(), names);
    assert_eq!(
        accepted(catalog.installer_plan_outcome(review.key)),
        Some(result.clone())
    );
    assert_eq!(accepted(catalog.apply_installer_plan(review.key)), result);
    assert_eq!(
        catalog.profile_token(scope(1).profile).unwrap(),
        receipt.revision
    );
}

#[test]
fn predicate_merge_is_case_insensitive() {
    let Some((_root, mut catalog)) = fixture() else {
        return;
    };
    let owner = scope(1);
    install_prior(&mut catalog, "Disabled", "Textures/X.dds", b"disabled\n");
    install_prior(&mut catalog, "Enabled", "textures/x.dds", b"enabled\n");
    let snapshot = catalog.snapshot(owner.profile).unwrap();
    let [disabled, enabled] = snapshot.members.as_slice() else {
        panic!("expected two contributors: {snapshot:?}");
    };
    let at = catalog
        .profile_view(owner.profile.get())
        .unwrap()
        .modlist_at;
    catalog
        .edit_modlist(
            owner.profile.get(),
            &at,
            ModlistEdit::SetEnabled {
                member_ids: vec![disabled.id.get()],
                enabled: false,
            },
        )
        .unwrap();
    let disabled_path = catalog.mod_path_for(disabled.mod_id.get()).unwrap();
    let enabled_path = catalog.mod_path_for(enabled.mod_id.get()).unwrap();
    fs::write(disabled_path.join("Textures/OnlyDisabled.dds"), b"only\n").unwrap();

    let archive = fomod_with_dependencies(
        b"b\n",
        r#"<moduleDependencies operator="And">
          <fileDependency file="TEXTURES/X.dds" state="Active"/>
          <fileDependency file="textures/onlydisabled.dds" state="Inactive"/>
        </moduleDependencies>"#,
    );
    let original = save(&mut catalog, owner, &archive, B);
    let mut files = None;
    let (_, view) = accepted(catalog.resume_installer_draft(
        original.key,
        PARSER_VERSION,
        None,
        |reader, profile, choices| {
            let mut files_by_key: Vec<_> = profile
                .files
                .iter()
                .map(|(path, active)| (path.as_str().to_ascii_lowercase(), *active))
                .collect();
            files_by_key.sort();
            files = Some(files_by_key);
            reevaluate(reader, profile, choices)
        },
    ));

    let disabled_x = disabled_path.join("Textures/X.dds");
    fs::remove_file(&disabled_x).unwrap();
    let without_disabled_x = save(&mut catalog, owner, &archive, B);
    assert_eq!(
        without_disabled_x.profile_revision,
        original.profile_revision
    );
    assert_ne!(without_disabled_x.files_seal, original.files_seal);
    fs::write(disabled_x, b"disabled\n").unwrap();
    fs::remove_file(enabled_path.join("textures/x.dds")).unwrap();
    let without_enabled_x = save(&mut catalog, owner, &archive, B);
    assert_eq!(
        without_enabled_x.profile_revision,
        original.profile_revision
    );
    assert_ne!(without_enabled_x.files_seal, original.files_seal);

    assert_eq!(
        files.unwrap(),
        [
            ("textures/onlydisabled.dds".into(), false),
            ("textures/x.dds".into(), true)
        ]
    );
    assert!(view.violations.is_empty(), "{:?}", view.violations);
    assert!(view.mapping.is_some());
}

fn fail_b_after_publication_intent(root: &Path) -> Connection {
    let db = Connection::open(root.join("catalog.sqlite3")).unwrap();
    // Registration follows the durable intent and payload move, but precedes
    // modlist publication and the success receipt.
    db.execute_batch(
        "CREATE TRIGGER fail_b_registration BEFORE INSERT ON mods
         WHEN EXISTS (SELECT 1 FROM imports
                      WHERE mod_id = NEW.id AND display_name = 'B' AND publication = 'intended')
         BEGIN SELECT RAISE(ABORT, 'synthetic post-intent refusal'); END;",
    )
    .unwrap();
    db
}

fn assert_a_committed_b_intended(db: &Connection) {
    let mut query = db
        .prepare("SELECT display_name, publication, result_revision IS NOT NULL FROM imports ORDER BY id")
        .unwrap();
    let rows: Vec<_> = query
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        rows,
        [
            ("A".into(), "intended".into(), true),
            ("B".into(), "intended".into(), false)
        ]
    );
}

#[test]
fn intent_without_receipt_is_not_reported_failed() {
    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    let owner = scope(1);
    let archive = children_zip();
    let review = accepted(catalog.preview_installer_plan(
        InstallerPlanSource::Admitted {
            scope: owner,
            expected_revision: catalog.profile_token(owner.profile).unwrap(),
            archive_sha256: Sha256::digest(&archive).into(),
            input: &mut archive.as_slice(),
        },
        InstallerChildren::Independent(vec![
            child(0, append("A")),
            child(1, append("B")),
            child(2, append("C")),
        ]),
    ));
    let db = fail_b_after_publication_intent(root.path());
    let first = catalog.apply_installer_plan(review.key);
    assert_a_committed_b_intended(&db);

    db.execute_batch("DROP TRIGGER fail_b_registration")
        .unwrap();
    drop(catalog);
    let mut catalog = Catalog::open(root.path()).unwrap();
    let outcome = catalog.installer_plan_outcome(review.key);
    let retry = catalog.apply_installer_plan(review.key);
    assert_a_committed_b_intended(&db);
    assert_eq!(catalog.snapshot(owner.profile).unwrap().members.len(), 1);
    let uncertain = DraftError::Import(ImportError::ImportNotPrepared);
    assert_eq!(
        (first, outcome, retry),
        (
            Err(uncertain.clone()),
            Err(uncertain.clone()),
            Err(uncertain)
        )
    );
}

#[test]
fn close_refuses_across_the_whole_apply() {
    let mut during_apply = Vec::new();
    let mut after_abandon = None;
    for probe in [Some(0), Some(1), None] {
        let Some((root, mut catalog)) = fixture() else {
            return;
        };
        let archive = fomod(b"b\n", false);
        let saved = save(&mut catalog, scope(1), &archive, B);
        // A declared two-child input bound to one saved source.
        let children = [
            ("A", 1, "textures/base.dds"),
            ("B", 3, "textures/choice.dds"),
        ]
        .into_iter()
        .map(|(name, source, file)| {
            let mut targets_by_entry = vec![Vec::new(); 4];
            targets_by_entry[source].push(RelativePath::parse(file).unwrap());
            InstallerChild {
                target: append(name),
                mapping: SelectiveMapping {
                    label: "declared".into(),
                    targets_by_entry,
                },
            }
        })
        .collect();
        let review = accepted(catalog.preview_installer_plan(
            InstallerPlanSource::Draft {
                key: saved.key,
                at: saved.at,
            },
            InstallerChildren::Independent(children),
        ));
        let db = fail_b_after_publication_intent(root.path());
        let mut other = Catalog::open(root.path()).unwrap();
        let mut committed = Vec::new();
        let _apply = catalog.proof_apply_installer_plan_at_boundaries(
            review.key,
            |position| {
                if Some(position) == probe {
                    during_apply.push(other.close_installer_draft(saved.key, saved.at));
                }
            },
            |import| {
                committed.push(import);
                Ok(())
            },
        );
        assert_a_committed_b_intended(&db);
        let [import] = committed.as_slice() else {
            panic!("only A should have a committed receipt: {committed:?}");
        };
        let names = catalog.import_result_names(*import).unwrap();
        assert_eq!(
            names.values().map(String::as_str).collect::<Vec<_>>(),
            ["A"]
        );

        if probe.is_none() {
            drop(other);
            drop(catalog);
            let mut catalog = Catalog::open(root.path()).unwrap();
            let closed = catalog.close_installer_draft(saved.key, saved.at);
            let draft = catalog.get_installer_draft(saved.key);
            let outcome = catalog.installer_plan_outcome(review.key);
            after_abandon = Some((closed, draft, outcome));
            assert_eq!(catalog.import_result_names(*import).unwrap(), names);
            assert_eq!(
                fs::read(draft_path(root.path(), &saved, "archive")).unwrap(),
                archive
            );
            assert_a_committed_b_intended(&db);
        }
    }
    let busy = DraftError::Import(ImportError::Busy);
    assert_eq!(during_apply, [Err(busy.clone()), Err(busy)]);
    assert_eq!(
        after_abandon,
        Some((
            Ok(()),
            Err(DraftError::MissingInput),
            Err(DraftError::Import(ImportError::ImportNotPrepared)),
        ))
    );
}

#[test]
fn archive_replacement_is_recoverable_after_a_partial_write() {
    struct ReplacementCut;
    struct InterruptedReader<'a>(&'a [u8]);
    impl Read for InterruptedReader<'_> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            if self.0.is_empty() {
                panic_any(ReplacementCut);
            }
            self.0.read(buffer)
        }
    }

    let Some((root, mut catalog)) = fixture() else {
        return;
    };
    let archive = fomod(b"b\n", false);
    let saved = save(&mut catalog, scope(1), &archive, B);
    let archive_path = draft_path(root.path(), &saved, "archive");
    let document_path = draft_path(root.path(), &saved, "toml");
    let document = fs::read(&document_path).unwrap();
    fs::remove_file(&archive_path).unwrap();

    // Fill one prefix, then unwind rather than run the copy's read-error cleanup.
    let cut = catch_unwind(AssertUnwindSafe(|| {
        catalog.resume_installer_draft(
            saved.key,
            PARSER_VERSION,
            Some(&mut InterruptedReader(&archive[..16])),
            reevaluate,
        )
    }))
    .expect_err("replacement must reach the synthetic cut");
    assert!(cut.is::<ReplacementCut>());
    assert_eq!(fs::read(document_path).unwrap(), document);
    drop(catalog);

    let mut catalog = Catalog::open(root.path()).unwrap();
    let (reopened, view) = accepted(catalog.resume_installer_draft(
        saved.key,
        PARSER_VERSION,
        Some(&mut archive.as_slice()),
        reevaluate,
    ));
    assert!(reopened.at > saved.at);
    assert_eq!(view.selected.get(&B), Some(&true));
    assert_eq!(fs::read(archive_path).unwrap(), archive);
}
