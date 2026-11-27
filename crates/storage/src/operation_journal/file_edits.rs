use std::{fs, io::ErrorKind, path::PathBuf};

use marduk_core::import::ImportError;
use marduk_platform::{WriterGuard, effects};

use super::{OperationJournal, OptionalExtension, decode_root, encode_root, params};
use crate::library::{FILE_RULES_FILE, profile_error};
use crate::profile_groups::{
    FILE_EDIT_ARTIFACT_PREFIX, GROUP_ADOPTIONS_FILE, GroupAdoption, group_edit_path,
    parse_adoptions,
};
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
    parent_identity: Option<RootIdentity>,
    original: Option<(RootIdentity, [u8; 32])>,
}

#[derive(PartialEq, Eq)]
pub struct FileEditBinding {
    parent: Option<RootIdentity>,
    original: Option<RootIdentity>,
}

impl Catalog {
    pub fn review_file_edits(
        &mut self,
        profile: u64,
        edits: &[FileEdit],
    ) -> Result<Vec<FileEditBinding>, ImportError> {
        let group = self.require_file_edit_profile(profile)?;
        edits
            .iter()
            .map(|edit| {
                BoundEdit::bind(self, profile, group, edit.mod_id, &edit.source)?.review(edit)
            })
            .collect()
    }
}

impl BoundEdit {
    fn bind(
        catalog: &mut Catalog,
        profile: u64,
        group: bool,
        mod_id: Option<u64>,
        source: &RelativePath,
    ) -> Result<Self, ImportError> {
        let mut parent = match (group, mod_id) {
            (false, Some(id)) => catalog.mod_path_for(id)?,
            (false, None) if source.as_str() == FILE_RULES_FILE => {
                catalog.profile_path_for(profile)?
            }
            (true, None) if group_edit_path(source) => catalog.profile_path_for(profile)?,
            (true, _) => return Err(ImportError::UnsupportedTarget),
            _ => return Err(ImportError::InvalidPath),
        };
        let mut parent_identity =
            Some(effects::directory_identity(&parent).map_err(|_| ImportError::InvalidPath)?);
        let mut parts = source.as_str().rsplitn(2, '/');
        let leaf = parts.next().ok_or(ImportError::InvalidPath)?.to_owned();
        if let Some(directories) = parts.next() {
            for part in directories.split('/') {
                parent.push(part);
                if parent_identity.is_none() {
                    continue;
                }
                parent_identity = match fs::symlink_metadata(&parent) {
                    Err(error) if group && error.kind() == ErrorKind::NotFound => None,
                    _ => Some(
                        effects::directory_identity(&parent)
                            .map_err(|_| ImportError::InvalidPath)?,
                    ),
                };
            }
        }
        let original = if parent_identity.is_some() {
            observe(&parent.join(&leaf))?
        } else {
            None
        };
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

fn create_group_parent(parent: &std::path::Path) -> Result<(), ImportError> {
    match fs::symlink_metadata(parent) {
        Ok(_) => effects::directory_identity(parent)
            .map(|_| ())
            .map_err(|_| ImportError::InvalidPath),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            let ancestor = parent.parent().ok_or(ImportError::InvalidPath)?;
            create_group_parent(ancestor)?;
            fs::create_dir(parent).map_err(|_| ImportError::Io)?;
            effects::sync_directory(ancestor).map_err(|_| ImportError::Io)
        }
        Err(_) => Err(ImportError::Io),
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

/// An optional `:N` selects a one-based step within the batch.
fn cut(point: &str, step: Option<usize>) {
    let Ok(requested) = std::env::var("MARDUK_TEST_FILE_EDIT_CUT_POINT") else {
        return;
    };
    if requested == point
        || requested.split_once(':').is_some_and(|(name, ordinal)| {
            name == point
                && ordinal
                    .parse::<usize>()
                    .ok()
                    .is_some_and(|n| Some(n) == step)
        })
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
        _guard: &WriterGuard,
        profile: u64,
        edits: &[FileEdit],
        bindings: &[FileEditBinding],
        mut progress: impl FnMut(u64, u64, u64),
    ) -> Result<(), ImportError> {
        let group = catalog.require_file_edit_profile(profile)?;
        if edits.len() != bindings.len() {
            return Err(ImportError::StalePlan);
        }
        if edits.is_empty() {
            return Ok(());
        }
        let mut targets = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (edit, binding) in edits.iter().zip(bindings) {
            let key = if group {
                edit.source.as_str().to_ascii_lowercase()
            } else {
                edit.source.as_str().to_owned()
            };
            if !seen.insert((edit.mod_id, key)) {
                return Err(ImportError::InvalidRequest);
            }
            let target = BoundEdit::bind(catalog, profile, group, edit.mod_id, &edit.source)?;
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
        if group {
            for (_, path) in &seen {
                let mut prefix = path.as_str();
                while let Some((parent, _)) = prefix.rsplit_once('/') {
                    if seen.contains(&(None, parent.to_owned())) {
                        return Err(ImportError::InvalidRequest);
                    }
                    prefix = parent;
                }
            }
            // Parent directories are needed for sibling staging. Create them
            // after validating every target; only the files are journaled.
            for (edit, target, _) in &mut targets {
                if target.parent_identity.is_none() {
                    create_group_parent(&target.parent)?;
                    *target = BoundEdit::bind(catalog, profile, group, edit.mod_id, &edit.source)?;
                    target.review(edit)?;
                }
            }
        }

        let profile_id = sql_id(profile)?;
        let tx = self.immediate().map_err(|_| ImportError::Storage)?;
        tx.execute(
            "INSERT INTO file_edit_batches (profile_id) VALUES (?1)",
            [profile_id],
        )
        .map_err(storage)?;
        let id = tx.last_insert_rowid();
        for (ordinal, (edit, target, sha)) in targets.iter().enumerate() {
            let slot = format!("{FILE_EDIT_ARTIFACT_PREFIX}{id}-{ordinal}");
            tx.execute(
                "INSERT INTO file_edit_steps (batch_id, ordinal, mod_id, source, parent_identity, \
                 original_identity, original_sha, replacement_sha, retained_slot, status) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'ready')",
                params![
                    id,
                    ordinal as i64,
                    edit.mod_id.map(sql_id).transpose()?,
                    edit.source.as_str(),
                    encode_root(
                        target
                            .parent_identity
                            .as_ref()
                            .ok_or(ImportError::InvalidPath)?
                    ),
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
                let slot = format!("{FILE_EDIT_ARTIFACT_PREFIX}{id}-{ordinal}");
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
                cut("before_ack", Some(ordinal + 1));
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
            cut("after_commit", None);
            Ok(())
        })();
        match apply {
            Ok(()) => {
                // A committed edit is durable even when pruning its retained
                // pre-image fails; the batch stays recorded for the next open.
                let _ = self.recover_file_edits_scoped(catalog, group.then_some(profile_id));
                Ok(())
            }
            Err(error) => {
                self.recover_file_edits_scoped(catalog, group.then_some(profile_id))?;
                Err(error)
            }
        }
    }

    pub fn recover_file_edits(
        &mut self,
        catalog: &mut Catalog,
        _guard: &WriterGuard,
    ) -> Result<(), ImportError> {
        self.recover_file_edits_scoped(catalog, None)
    }

    pub fn group_file_edit_pending(&self, group: u64) -> Result<bool, ImportError> {
        self.connection
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM file_edit_batches WHERE profile_id = ?1)",
                [sql_id(group)?],
                |row| row.get(0),
            )
            .map_err(storage)
    }

    /// Override visible receipts while their replacement is still uncommitted.
    pub fn group_receipts_before_pending(
        &self,
        catalog: &mut Catalog,
        group: u64,
    ) -> Result<Option<Vec<GroupAdoption>>, ImportError> {
        let step = self
            .connection
            .query_row(
                "SELECT b.id, s.ordinal, s.parent_identity, s.original_sha, s.retained_slot \
                 FROM file_edit_batches b JOIN file_edit_steps s ON s.batch_id = b.id \
                 WHERE b.profile_id = ?1 AND b.committed = 0 AND s.mod_id IS NULL AND s.source = ?2",
                params![sql_id(group)?, GROUP_ADOPTIONS_FILE],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, Option<Vec<u8>>>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(storage)?;
        let Some((id, ordinal, parent_identity, original_sha, slot)) = step else {
            return Ok(None);
        };
        let Some(original_sha) = original_sha else {
            return Ok(Some(Vec::new()));
        };
        if slot != format!("{FILE_EDIT_ARTIFACT_PREFIX}{id}-{ordinal}") {
            return Err(ImportError::Storage);
        }
        let directory = catalog.profile_path_for(group)?;
        let bound =
            effects::directory_identity(&directory).map_err(|_| ImportError::TargetUnavailable)?;
        if encode_root(&bound) != parent_identity {
            return Err(ImportError::TargetUnavailable);
        }
        let live = directory.join(GROUP_ADOPTIONS_FILE);
        let staged = format!("{slot}.stage");
        let retained = directory.join(retained_slot(&slot, &staged));
        // Before replacement or after a partial recovery the old bytes can
        // still be at the live name, with no surviving retain slot.
        for path in [&live, &retained] {
            if let Ok(bytes) = profile_files::read_checked(path)
                && profile_files::sha256(&bytes).as_slice() == original_sha
            {
                let (receipts, _) = parse_adoptions(&bytes, path).map_err(profile_error)?;
                return Ok(Some(receipts));
            }
        }
        Err(ImportError::ProfileUncertain {
            path: live.display().to_string(),
            retained_output: retained.display().to_string(),
        })
    }

    pub fn recover_group_file_edits(
        &mut self,
        catalog: &mut Catalog,
        _guard: &WriterGuard,
        group: u64,
    ) -> Result<(), ImportError> {
        if !catalog.file_edit_profile_is_group(group)? {
            return Err(ImportError::InvalidRequest);
        }
        self.recover_file_edits_scoped(catalog, Some(sql_id(group)?))
    }

    fn recover_file_edits_scoped(
        &mut self,
        catalog: &mut Catalog,
        group: Option<i64>,
    ) -> Result<(), ImportError> {
        // Profile-owned steps other than file rules belong to the group's
        // explicit Status/Recover path, including across Workspace::open.
        let batches = {
            let mut query = self
                .connection
                .prepare(
                    "SELECT b.id, b.profile_id, b.committed FROM file_edit_batches b \
                     WHERE (?1 IS NOT NULL AND b.profile_id = ?1) \
                     OR (?1 IS NULL AND NOT EXISTS ( \
                         SELECT 1 FROM file_edit_steps s WHERE s.batch_id = b.id \
                         AND s.mod_id IS NULL AND s.source != ?2 \
                     )) ORDER BY b.id",
                )
                .map_err(storage)?;
            query
                .query_map(params![group, FILE_RULES_FILE], |row| {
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
                if slot != format!("{FILE_EDIT_ARTIFACT_PREFIX}{id}-{ordinal}") {
                    return Err(ImportError::Storage);
                }
                let source = RelativePath::parse(&source).map_err(|_| ImportError::InvalidPath)?;
                let profile = u64::try_from(profile).map_err(|_| ImportError::Storage)?;
                let mod_id = mod_id
                    .map(u64::try_from)
                    .transpose()
                    .map_err(|_| ImportError::Storage)?;
                let target = BoundEdit::bind(catalog, profile, group.is_some(), mod_id, &source)?;
                if target.parent_identity.as_ref().map(encode_root).as_ref() != Some(&parent) {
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
