use std::{fs, path::PathBuf};

use marduk_core::import::ImportError;
use marduk_platform::{WriterGuard, effects};

use super::{OperationJournal, decode_root, encode_root, params};
use crate::{Catalog, profile_files};
use marduk_core::{root_identity::RootIdentity, targets::RelativePath};

pub struct FileEdit {
    pub mod_id: Option<u64>,
    pub source: RelativePath,
    pub original_sha: Option<[u8; 32]>,
    pub replacement: Vec<u8>,
}

struct BoundEdit {
    parent: PathBuf,
    leaf: String,
    parent_identity: RootIdentity,
    original: Option<(RootIdentity, [u8; 32])>,
}

#[derive(PartialEq, Eq)]
pub struct FileEditBinding {
    parent: RootIdentity,
    original: Option<RootIdentity>,
}

impl Catalog {
    pub fn review_file_edits(
        &mut self,
        profile: u64,
        edits: &[FileEdit],
    ) -> Result<Vec<FileEditBinding>, ImportError> {
        self.require_file_edit_profile(profile)?;
        edits
            .iter()
            .map(|edit| BoundEdit::bind(self, profile, edit.mod_id, &edit.source)?.review(edit))
            .collect()
    }
}

impl BoundEdit {
    fn bind(
        catalog: &mut Catalog,
        profile: u64,
        mod_id: Option<u64>,
        source: &RelativePath,
    ) -> Result<Self, ImportError> {
        let mut parent = match mod_id {
            Some(id) => catalog.mod_path_for(id)?,
            None if source.as_str() == crate::library::FILE_RULES_FILE => {
                catalog.profile_path_for(profile)?
            }
            None => return Err(ImportError::InvalidPath),
        };
        let mut parts = source.as_str().rsplitn(2, '/');
        let leaf = parts.next().ok_or(ImportError::InvalidPath)?.to_owned();
        if let Some(directories) = parts.next() {
            for part in directories.split('/') {
                parent.push(part);
                effects::directory_identity(&parent).map_err(|_| ImportError::InvalidPath)?;
            }
        }
        let parent_identity =
            effects::directory_identity(&parent).map_err(|_| ImportError::InvalidPath)?;
        let original = observe(&parent.join(&leaf))?;
        Ok(Self {
            parent,
            leaf,
            parent_identity,
            original,
        })
    }

    fn review(&self, edit: &FileEdit) -> Result<FileEditBinding, ImportError> {
        if self.original.as_ref().map(|(_, sha)| *sha) != edit.original_sha
            || (edit.mod_id.is_some() && edit.original_sha.is_none())
        {
            return Err(ImportError::StalePlan);
        }
        Ok(FileEditBinding {
            parent: self.parent_identity.clone(),
            original: self.original.as_ref().map(|(identity, _)| identity.clone()),
        })
    }
}

fn observe(path: &std::path::Path) -> Result<Option<(RootIdentity, [u8; 32])>, ImportError> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(ImportError::Io),
        Ok(_) => {
            let fp = fingerprint_origin(path)?;
            Ok(Some((
                RootIdentity::from_adapter_evidence(fp.identity),
                fp.sha256,
            )))
        }
    }
}

/// A mod origin can carry an operation-owned extra link after Restore. The
/// fingerprint proves the object itself; the operation guard is checked
/// separately before detaching it.
#[cfg(target_os = "linux")]
fn fingerprint_origin(
    path: &std::path::Path,
) -> Result<marduk_core::root_identity::Fingerprint, ImportError> {
    effects::fingerprint_linked_path(path).map_err(|_| ImportError::TargetUnavailable)
}

#[cfg(not(target_os = "linux"))]
fn fingerprint_origin(
    path: &std::path::Path,
) -> Result<marduk_core::root_identity::Fingerprint, ImportError> {
    effects::fingerprint_path(path).map_err(|_| ImportError::TargetUnavailable)
}

/// Exit a cut child at the one requested journal point. Unset is inert.
fn cut(point: &str) {
    if std::env::var_os("MARDUK_TEST_FILE_EDIT_CUT_POINT").as_deref()
        == Some(std::ffi::OsStr::new(point))
    {
        std::process::exit(42);
    }
}

fn storage(_: rusqlite::Error) -> ImportError {
    ImportError::Storage
}

fn sql_id(id: u64) -> Result<i64, ImportError> {
    i64::try_from(id).map_err(|_| ImportError::InvalidRequest)
}

fn affected(count: usize) -> Result<(), ImportError> {
    if count == 1 {
        Ok(())
    } else {
        Err(ImportError::Storage)
    }
}

impl OperationJournal {
    /// The caller's library gate covers review, claim, native effects and cleanup.
    pub fn apply_file_edits(
        &mut self,
        catalog: &mut Catalog,
        guard: &WriterGuard,
        profile: u64,
        edits: &[FileEdit],
        bindings: &[FileEditBinding],
        mut progress: impl FnMut(u64, u64, u64),
    ) -> Result<(), ImportError> {
        catalog.require_file_edit_profile(profile)?;
        if edits.len() != bindings.len() {
            return Err(ImportError::StalePlan);
        }
        if edits.is_empty() {
            return Ok(());
        }
        let mut targets = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (edit, binding) in edits.iter().zip(bindings) {
            if !seen.insert((edit.mod_id, edit.source.as_str())) {
                return Err(ImportError::InvalidRequest);
            }
            let target = BoundEdit::bind(catalog, profile, edit.mod_id, &edit.source)?;
            if target.review(edit)? != *binding {
                return Err(ImportError::StalePlan);
            }
            let replacement_sha = profile_files::sha256(&edit.replacement);
            if Some(replacement_sha) != edit.original_sha {
                targets.push((edit, target, replacement_sha));
            }
        }
        if targets.is_empty() {
            return Ok(());
        }

        let tx = self.immediate().map_err(|_| ImportError::Storage)?;
        tx.execute(
            "INSERT INTO file_edit_batches (profile_id) VALUES (?1)",
            [sql_id(profile)?],
        )
        .map_err(storage)?;
        let id = tx.last_insert_rowid();
        for (ordinal, (edit, target, sha)) in targets.iter().enumerate() {
            let slot = format!(".marduk-edit-{id}-{ordinal}");
            tx.execute(
                "INSERT INTO file_edit_steps (batch_id, ordinal, mod_id, source, parent_identity, \
                 original_identity, original_sha, replacement_sha, retained_slot, status) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'ready')",
                params![
                    id,
                    ordinal as i64,
                    edit.mod_id.map(sql_id).transpose()?,
                    edit.source.as_str(),
                    encode_root(&target.parent_identity),
                    target
                        .original
                        .as_ref()
                        .map(|(identity, _)| encode_root(identity)),
                    edit.original_sha.as_ref().map(|sha| sha.as_slice()),
                    sha.as_slice(),
                    slot
                ],
            )
            .map_err(storage)?;
        }
        tx.commit().map_err(storage)?;
        let total = targets.len() as u64;
        progress(id as u64, 0, total);
        let apply = (|| {
            for (ordinal, (edit, target, expected_sha)) in targets.iter().enumerate() {
                let slot = format!(".marduk-edit-{id}-{ordinal}");
                let staged = format!("{slot}.stage");
                let handle =
                    effects::open_directory(&target.parent).map_err(|_| ImportError::Io)?;
                require_free(&target.parent, &slot, &staged)?;
                if observe(&target.parent.join(&target.leaf))? != target.original {
                    return Err(ImportError::StalePlan);
                }
                affected(
                    self.connection
                        .execute(
                            "UPDATE file_edit_steps SET status = 'attempting' \
                     WHERE batch_id = ?1 AND ordinal = ?2 AND status = 'ready'",
                            params![id, ordinal as i64],
                        )
                        .map_err(storage)?,
                )?;
                let staged_path = target.parent.join(&staged);
                profile_files::write_checked_sibling(&staged_path, &edit.replacement)
                    .map_err(|_| ImportError::Io)?;
                #[cfg(unix)]
                if target.original.is_some() {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = fs::symlink_metadata(target.parent.join(&target.leaf))
                        .map_err(|_| ImportError::Io)?
                        .permissions()
                        .mode();
                    fs::set_permissions(&staged_path, fs::Permissions::from_mode(mode & 0o777))
                        .map_err(|_| ImportError::Io)?;
                    effects::open_file(&staged_path)
                        .map_err(|_| ImportError::Io)?
                        .sync_all()
                        .map_err(|_| ImportError::Io)?;
                }
                let staged_observed = observe(&staged_path)?.ok_or(ImportError::Io)?;
                if staged_observed.1 != *expected_sha {
                    return Err(ImportError::Io);
                }
                affected(
                    self.connection
                        .execute(
                            "UPDATE file_edit_steps SET staged_identity = ?1 \
                     WHERE batch_id = ?2 AND ordinal = ?3 AND status = 'attempting'",
                            params![encode_root(&staged_observed.0), id, ordinal as i64],
                        )
                        .map_err(storage)?,
                )?;
                if target.original.is_some() {
                    let (outcome, _) = effects::publish_document(
                        &handle,
                        &target.parent,
                        &target.leaf,
                        &staged,
                        &slot,
                    )
                    .map_err(|_| ImportError::Io)?;
                    if outcome == effects::DocumentPublish::Uncertain {
                        return Err(ImportError::Io);
                    }
                } else {
                    effects::move_noreplace_in(&handle, &target.parent, &staged, &target.leaf)
                        .map_err(|_| ImportError::Io)?;
                    effects::sync_bound_directory(&handle, &target.parent)
                        .map_err(|_| ImportError::Io)?;
                }
                if observe(&target.parent.join(&target.leaf))? != Some(staged_observed) {
                    return Err(ImportError::Io);
                }
                cut("before_ack");
                affected(
                    self.connection
                        .execute(
                            "UPDATE file_edit_steps SET status = 'applied' \
                     WHERE batch_id = ?1 AND ordinal = ?2 AND status = 'attempting'",
                            params![id, ordinal as i64],
                        )
                        .map_err(storage)?,
                )?;
                progress(id as u64, ordinal as u64 + 1, total);
            }
            affected(self.connection.execute(
                "UPDATE file_edit_batches SET committed = 1 WHERE id = ?1 AND committed = 0",
                [id],
            ).map_err(storage)?)?;
            cut("after_commit");
            Ok(())
        })();
        match apply {
            Ok(()) => {
                // A committed edit is durable even when pruning its retained
                // pre-image fails; the batch stays recorded for the next open.
                let _ = self.recover_file_edits(catalog, guard);
                Ok(())
            }
            Err(error) => {
                self.recover_file_edits(catalog, guard)?;
                Err(error)
            }
        }
    }

    pub fn recover_file_edits(
        &mut self,
        catalog: &mut Catalog,
        _guard: &WriterGuard,
    ) -> Result<(), ImportError> {
        let batches = {
            let mut query = self
                .connection
                .prepare("SELECT id, profile_id, committed FROM file_edit_batches ORDER BY id")
                .map_err(storage)?;
            query
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, bool>(2)?,
                    ))
                })
                .map_err(storage)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(storage)?
        };
        for (id, profile, committed) in batches {
            let steps = {
                let mut query = self.connection.prepare(
                    "SELECT mod_id, source, parent_identity, original_sha, replacement_sha, \
                     retained_slot, staged_identity, ordinal FROM file_edit_steps WHERE batch_id = ?1 \
                     AND status != 'ready' ORDER BY ordinal DESC",
                ).map_err(storage)?;
                query
                    .query_map([id], |row| {
                        Ok((
                            row.get::<_, Option<i64>>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, Vec<u8>>(2)?,
                            row.get::<_, Option<Vec<u8>>>(3)?,
                            row.get::<_, Vec<u8>>(4)?,
                            row.get::<_, String>(5)?,
                            row.get::<_, Option<Vec<u8>>>(6)?,
                            row.get::<_, i64>(7)?,
                        ))
                    })
                    .map_err(storage)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(storage)?
            };
            let mut batch_cleanup_failed = false;
            for (mod_id, source, parent, old, new, slot, staged_identity, ordinal) in steps {
                if slot != format!(".marduk-edit-{id}-{ordinal}") {
                    return Err(ImportError::Storage);
                }
                let source = RelativePath::parse(&source).map_err(|_| ImportError::InvalidPath)?;
                let profile = u64::try_from(profile).map_err(|_| ImportError::Storage)?;
                let mod_id = mod_id
                    .map(u64::try_from)
                    .transpose()
                    .map_err(|_| ImportError::Storage)?;
                let target = BoundEdit::bind(catalog, profile, mod_id, &source)?;
                if encode_root(&target.parent_identity) != parent {
                    return Err(ImportError::TargetUnavailable);
                }
                let handle =
                    effects::open_directory(&target.parent).map_err(|_| ImportError::Io)?;
                let live_sha = target.original.as_ref().map(|(_, sha)| sha.as_slice());
                let staged = format!("{slot}.stage");
                let displaced = format!("{slot}.rollback");
                if !committed && live_sha != old.as_deref() {
                    let expected = staged_identity
                        .as_deref()
                        .map(decode_root)
                        .transpose()
                        .map_err(|_| ImportError::Storage)?;
                    if live_sha != Some(new.as_slice())
                        || target.original.as_ref().map(|(identity, _)| identity)
                            != expected.as_ref()
                    {
                        return Err(ImportError::ProfileUncertain {
                            path: target.parent.join(&target.leaf).display().to_string(),
                            retained_output: target
                                .parent
                                .join(retained_slot(&slot, &staged))
                                .display()
                                .to_string(),
                        });
                    }
                    if let Some(old) = old.as_deref() {
                        let retained = retained_slot(&slot, &staged);
                        if observe(&target.parent.join(retained))?
                            .is_none_or(|(_, sha)| sha.as_slice() != old)
                        {
                            return Err(ImportError::Storage);
                        }
                        // Windows can leave a second complete pre-image on a
                        // failed restoration attempt. The original slot still owns
                        // the old bytes and the live leaf still proves the output.
                        effects::discard_document_retain(&handle, &target.parent, &displaced)
                            .map_err(|_| ImportError::Io)?;
                        effects::publish_document(
                            &handle,
                            &target.parent,
                            &target.leaf,
                            retained,
                            &displaced,
                        )
                        .map_err(|_| ImportError::Io)?;
                    } else {
                        effects::move_noreplace_in(
                            &handle,
                            &target.parent,
                            &target.leaf,
                            &displaced,
                        )
                        .map_err(|_| ImportError::Io)?;
                    }
                    if observe(&target.parent.join(&target.leaf))?
                        .as_ref()
                        .map(|(_, sha)| sha.as_slice())
                        != old.as_deref()
                    {
                        return Err(ImportError::Io);
                    }
                }
                effects::sync_bound_directory(&handle, &target.parent)
                    .map_err(|_| ImportError::Io)?;
                let mut cleanup_failed = false;
                for artifact in [slot.as_str(), staged.as_str(), displaced.as_str()] {
                    if let Err(_) =
                        effects::discard_document_retain(&handle, &target.parent, artifact)
                    {
                        if committed {
                            cleanup_failed = true;
                            break;
                        }
                        return Err(ImportError::Io);
                    }
                }
                if cleanup_failed {
                    batch_cleanup_failed = true;
                    break;
                }
            }
            if batch_cleanup_failed {
                continue;
            }
            let tx = self.immediate().map_err(|_| ImportError::Storage)?;
            tx.execute("DELETE FROM file_edit_steps WHERE batch_id = ?1", [id])
                .map_err(storage)?;
            tx.execute("DELETE FROM file_edit_batches WHERE id = ?1", [id])
                .map_err(storage)?;
            tx.commit().map_err(storage)?;
        }
        Ok(())
    }
}

fn require_free(parent: &std::path::Path, slot: &str, staged: &str) -> Result<(), ImportError> {
    for name in [slot, staged, &format!("{slot}.rollback")] {
        match fs::symlink_metadata(parent.join(name)) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
            _ => return Err(ImportError::Io),
        }
    }
    Ok(())
}

fn retained_slot<'a>(slot: &'a str, staged: &'a str) -> &'a str {
    if cfg!(windows) { slot } else { staged }
}
