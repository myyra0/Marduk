//! Shared RE Engine deployment/launch helpers: bounded PAK scanning,
//! `.tex.10` transform staging, journaled byte-range patching, and
//! `.mm_pak_restore.json` failsafe maintenance.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use marduk_core::deployment::DeploymentPlan;
use marduk_core::ids::{ModId, ProfileId};
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::resolve::ResolvedFiles;
use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::Title;
use marduk_games::behaviour::{
    BehaviourDeployPlan, BinaryPatch, DeployContext, DeployInputFile, PakHeaderInput,
};
use marduk_games::features::re_engine::ends_with_ascii;
use marduk_games::features::re_engine::pak::{PAK_HEADER_SIZE, parse_pak_header};
use marduk_storage::operation_journal::SelectedInstallation;
use marduk_storage::operation_journal::{BinaryPatchRecord, BinaryPatchScope, OperationJournal};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Code, WireError, deploy_error, hex, selected_steam};

const PAK_MANIFEST_FILE: &str = ".mm_pak_restore.json";
const MAX_APPMANIFEST_BYTES: u64 = 1024 * 1024;
static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Default, Serialize, Deserialize)]
struct PakRestoreManifest {
    #[serde(default)]
    paks: BTreeMap<String, BTreeMap<String, String>>,
}

struct OwnedPakInput {
    path: RelativePath,
    sha256: [u8; 32],
    header_and_table: Vec<u8>,
}

struct OwnedFileBytes {
    source_package: String,
    bytes: Option<Vec<u8>>,
}

pub(crate) fn profile_transforms_dir(app_data: &Path, profile: ProfileId) -> PathBuf {
    app_data
        .join("profiles")
        .join(profile.get().to_string())
        .join("re_transforms")
}

pub(crate) fn cleanup_profile_transforms(app_data: &Path, profile: ProfileId) {
    let dir = profile_transforms_dir(app_data, profile);
    let _ = fs::remove_dir_all(dir);
}

fn read_appmanifest_acf(selected: &SelectedInstallation, title: &Title) -> Option<Vec<u8>> {
    let candidate = if let Some((steamapps, app_id)) = selected_steam(selected) {
        steamapps.join(format!("appmanifest_{app_id}.acf"))
    } else if let Some(app_id) = title.steam_app_id() {
        selected
            .locator
            .parent()
            .and_then(Path::parent)?
            .join(format!("appmanifest_{app_id}.acf"))
    } else {
        return None;
    };
    let meta = fs::symlink_metadata(&candidate).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_APPMANIFEST_BYTES {
        return None;
    }
    fs::read(&candidate).ok()
}

/// Read only the 16-byte header + entry table from each top-level `*.pak` in `game_root`.
fn read_top_level_pak_headers(game_root: &Path) -> Result<Vec<OwnedPakInput>, WireError> {
    let entries = match fs::read_dir(game_root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(WireError::new(Code::Io)),
    };
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|_| WireError::new(Code::Io))?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if ends_with_ascii(name_str, ".pak") {
            names.push((name_str.to_owned(), entry.path()));
        }
    }
    names.sort_by(|left, right| left.0.cmp(&right.0));

    let mut out = Vec::new();
    for (name, path) in names {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Ok(rel) = RelativePath::parse(&name) else {
            continue;
        };
        let mut file = File::open(&path).map_err(|_| WireError::new(Code::Io))?;
        let file_len = meta.len();
        let mut header_and_table = Vec::new();
        if file_len < PAK_HEADER_SIZE as u64 {
            file.take(PAK_HEADER_SIZE as u64)
                .read_to_end(&mut header_and_table)
                .map_err(|_| WireError::new(Code::Io))?;
        } else {
            let mut header_buf = [0u8; PAK_HEADER_SIZE];
            file.read_exact(&mut header_buf)
                .map_err(|_| WireError::new(Code::Io))?;
            header_and_table.extend_from_slice(&header_buf);
            if let Ok(header) = parse_pak_header(&header_buf)
                && let Some(table_size) =
                    (header.entry_count as usize).checked_mul(header.version.entry_size())
                && file_len >= (PAK_HEADER_SIZE + table_size) as u64
            {
                let mut table = vec![0u8; table_size];
                file.read_exact(&mut table)
                    .map_err(|_| WireError::new(Code::Io))?;
                header_and_table.extend_from_slice(&table);
            }
        }
        let sha256: [u8; 32] = Sha256::digest(&header_and_table).into();
        out.push(OwnedPakInput {
            path: rel,
            sha256,
            header_and_table,
        });
    }
    Ok(out)
}

fn mod_file_path(app_data: &Path, mod_id: u64, relative: &RelativePath) -> PathBuf {
    let mut path = app_data.join("mods").join(mod_id.to_string());
    for component in relative.as_str().split('/') {
        path.push(component);
    }
    path
}

pub(crate) fn plan_behaviour_for_targets<'a>(
    selected: &SelectedInstallation,
    title: &Title,
    targets: impl Iterator<Item = (u64, &'a RelativePath, &'a RelativePath, Option<Vec<u8>>)>,
) -> Result<BehaviourDeployPlan, WireError> {
    let appmanifest = read_appmanifest_acf(selected, title);
    let pak_inputs = if title
        .tools()
        .contains(&marduk_games::ToolKind::RePakRestore)
    {
        read_top_level_pak_headers(&selected.locator)?
    } else {
        Vec::new()
    };

    let mut owned_files = Vec::new();
    let mut refs = Vec::new();
    for (mod_id, source_rel, target_rel, bytes) in targets {
        owned_files.push((
            source_rel,
            target_rel,
            OwnedFileBytes {
                source_package: mod_id.to_string(),
                bytes,
            },
        ));
    }
    for (source_rel, target_rel, owned) in &owned_files {
        refs.push(DeployInputFile {
            source_package: &owned.source_package,
            source_relative: source_rel,
            target_path: target_rel,
            bytes: owned.bytes.as_deref(),
        });
    }
    let pak_refs: Vec<PakHeaderInput<'_>> = pak_inputs
        .iter()
        .map(|pak| PakHeaderInput {
            path: &pak.path,
            sha256: pak.sha256,
            header_and_table: &pak.header_and_table,
        })
        .collect();
    let ctx = DeployContext {
        socket: title.socket_meta(),
        appmanifest_acf: appmanifest.as_deref(),
        placed_files: &refs,
        pak_archives: &pak_refs,
    };
    crate::optional_actions::plan_deploy(title.behaviour(), &ctx)
}

pub(crate) fn plan_behaviour_for_resolved(
    app_data: &Path,
    selected: &SelectedInstallation,
    title: &Title,
    resolved: &ResolvedFiles,
    read_transform_bytes: bool,
) -> Result<BehaviourDeployPlan, WireError> {
    let mut items = Vec::new();
    for entry in &resolved.entries {
        if !matches!(entry.target.root, RootRole::Data | RootRole::GameRoot) {
            continue;
        }
        let winner = entry
            .winner()
            .ok_or_else(|| WireError::new(Code::StalePlan))?;
        let bytes =
            if read_transform_bytes && ends_with_ascii(entry.target.relative.as_str(), ".tex.10") {
                let source = mod_file_path(app_data, winner.mod_id.get(), &winner.input.relative);
                Some(fs::read(&source).map_err(|_| WireError::new(Code::StalePlan))?)
            } else {
                None
            };
        items.push((
            winner.mod_id.get(),
            &winner.input.relative,
            &entry.target.relative,
            bytes,
        ));
    }
    plan_behaviour_for_targets(selected, title, items.into_iter())
}

/// Apply `route_overrides` to `resolved`, merge colliding canonical targets by
/// profile member priority, and stage winning `transforms` into
/// `<app_data>/profiles/<profile>/re_transforms/<mod_id>/<target_path>`.
///
/// Returns the map of `(ModId, lowercase_target_path) -> staged_path` for every
/// transformed entry so callers scope transform lookups strictly to those keys.
pub(crate) fn apply_overrides_and_stage_transforms(
    app_data: &Path,
    snapshot: &ProfileSnapshot,
    resolved: &mut ResolvedFiles,
    plan: &BehaviourDeployPlan,
) -> Result<BTreeMap<(ModId, String), PathBuf>, WireError> {
    let mut was_overridden = vec![false; resolved.entries.len()];
    for (index, entry) in resolved.entries.iter_mut().enumerate() {
        if entry.target.root != RootRole::Data {
            continue;
        }
        if let Some((_, new_root, new_path)) = plan
            .route_overrides
            .iter()
            .find(|(orig, _, _)| *orig == entry.target.relative)
        {
            entry.target.root = *new_root;
            entry.target.relative = new_path.clone();
            was_overridden[index] = true;
        }
    }

    resolved
        .merge_retargeted(snapshot, &was_overridden)
        .map_err(|_| WireError::new(Code::InvalidPath))?;

    let mut transformed = BTreeMap::new();
    if plan.transforms.is_empty() {
        return Ok(transformed);
    }

    let transforms_root = profile_transforms_dir(app_data, snapshot.id);
    for entry in &mut resolved.entries {
        let Some(winner) = entry.winner() else {
            continue;
        };
        let mod_id = winner.mod_id;
        let mod_pkg = mod_id.get().to_string();
        let source_rel = winner.input.relative.clone();
        let Some(transform) = plan.transforms.iter().find(|t| {
            t.target_root == entry.target.root
                && t.target_path == entry.target.relative
                && t.source_package == mod_pkg
                && t.source_relative == source_rel
        }) else {
            continue;
        };
        let mod_dir = transforms_root.join(&mod_pkg);
        let dest = super::join_relative(&mod_dir, transform.target_path.as_str())?;
        stage_bytes_preserving_matching(&dest, &transform.bytes)?;
        if let Some(winner_mut) = entry.winner_mut() {
            winner_mut.input.relative = transform.target_path.clone();
        }
        transformed.insert(
            (mod_id, transform.target_path.as_str().to_ascii_lowercase()),
            dest,
        );
    }
    Ok(transformed)
}

pub(crate) fn prune_stale_transforms(
    app_data: &Path,
    profile: ProfileId,
    keep: &BTreeMap<(ModId, String), PathBuf>,
) {
    if keep.is_empty() {
        cleanup_profile_transforms(app_data, profile);
        return;
    }
    let root = profile_transforms_dir(app_data, profile);
    if !root.exists() {
        return;
    }
    let keep_paths: BTreeSet<&Path> = keep.values().map(PathBuf::as_path).collect();
    prune_dir(&root, &keep_paths);
}

fn prune_dir(dir: &Path, keep: &BTreeSet<&Path>) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut empty = true;
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            if prune_dir(&path, keep) {
                let _ = fs::remove_dir(&path);
            } else {
                empty = false;
            }
        } else if keep.contains(path.as_path()) {
            empty = false;
        } else {
            let _ = fs::remove_file(&path);
        }
    }
    empty
}

/// Resolve the subset of `plan.intents` backed by staged transform files.
pub(crate) fn plan_transformed_sources(
    app_data: &Path,
    plan: &DeploymentPlan,
) -> BTreeMap<(ModId, String), PathBuf> {
    let transforms_root = profile_transforms_dir(app_data, plan.profile);
    let mut out = BTreeMap::new();
    for intent in &plan.intents {
        let Some(source) = intent.source() else {
            continue;
        };
        let mod_segment = source.mod_id.get().to_string();
        let Ok(staged) =
            super::join_relative(&transforms_root.join(&mod_segment), source.path.as_str())
        else {
            continue;
        };
        let Ok(staged_meta) = fs::symlink_metadata(&staged) else {
            continue;
        };
        if !staged_meta.file_type().is_file() || staged_meta.len() != source.len {
            continue;
        }
        let mod_path = mod_file_path(app_data, source.mod_id.get(), &source.path);
        if let Ok(mod_meta) = fs::symlink_metadata(&mod_path)
            && mod_meta.file_type().is_file()
            && mod_meta.len() == source.len
            && let Ok(mod_bytes) = fs::read(&mod_path)
            && <[u8; 32]>::from(Sha256::digest(&mod_bytes)) == source.sha256
        {
            continue;
        }
        if let Ok(staged_bytes) = fs::read(&staged)
            && <[u8; 32]>::from(Sha256::digest(&staged_bytes)) == source.sha256
        {
            out.insert(
                (source.mod_id, source.path.as_str().to_ascii_lowercase()),
                staged,
            );
        }
    }
    out
}

fn stage_bytes_preserving_matching(dest: &Path, bytes: &[u8]) -> Result<(), WireError> {
    let expected_sha: [u8; 32] = Sha256::digest(bytes).into();
    let expected_len = bytes.len() as u64;
    if let Ok(meta) = fs::symlink_metadata(dest)
        && meta.file_type().is_file()
        && meta.len() == expected_len
        && let Ok(existing) = fs::read(dest)
        && <[u8; 32]>::from(Sha256::digest(&existing)) == expected_sha
    {
        return Ok(());
    }

    let parent = dest.parent().ok_or_else(|| WireError::new(Code::Io))?;
    fs::create_dir_all(parent).map_err(|_| WireError::new(Code::Io))?;
    let leaf = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{leaf}.tmp.{}.{seq}", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut file = marduk_platform::effects::create_private_document(&tmp)
            .map_err(|_| io::Error::other("create private staged transform"))?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, dest)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err(WireError::new(Code::Io));
    }
    let _ = marduk_platform::effects::sync_directory(parent);
    Ok(())
}

fn write_atomic_manifest(game_root: &Path, manifest: &PakRestoreManifest) -> Result<(), WireError> {
    let path = game_root.join(PAK_MANIFEST_FILE);
    if manifest.paks.is_empty() {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(WireError::new(Code::Io)),
        }
        let _ = marduk_platform::effects::sync_directory(game_root);
        return Ok(());
    }
    let json = serde_json::to_vec_pretty(manifest).map_err(|_| WireError::new(Code::Storage))?;
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = game_root.join(format!(
        "{PAK_MANIFEST_FILE}.tmp.{}.{seq}",
        std::process::id()
    ));
    let res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, &path)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err(WireError::new(Code::Io));
    }
    let _ = marduk_platform::effects::sync_directory(game_root);
    Ok(())
}

fn read_manifest(game_root: &Path) -> Result<PakRestoreManifest, WireError> {
    let path = game_root.join(PAK_MANIFEST_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(PakRestoreManifest::default());
        }
        Err(_) => return Err(WireError::new(Code::Io)),
    };
    serde_json::from_slice(&bytes).map_err(|_| WireError::new(Code::InvalidRequest))
}

fn records_from_patches(patches: &[BinaryPatch]) -> Vec<BinaryPatchRecord> {
    patches
        .iter()
        .map(|patch| BinaryPatchRecord {
            pak_rel: patch.path.as_str().to_owned(),
            expected_sha256: patch.expected_sha256,
            offset: patch.offset,
            original: patch.original.clone(),
            replacement: patch.replacement.clone(),
        })
        .collect()
}

pub(crate) fn verify_binary_patches_ready(
    game_root: &Path,
    patches: &[BinaryPatch],
) -> Result<(), WireError> {
    let records = records_from_patches(patches);
    for record in &records {
        let path = super::join_relative(game_root, &record.pak_rel)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|_| WireError::new(Code::Io))?;
        let current = read_range(&mut file, record.offset, record.original.len())?;
        if current != record.original && current != record.replacement {
            return Err(WireError::new(Code::RecoveryConflict));
        }
    }
    Ok(())
}

fn read_range(file: &mut File, offset: u64, len: usize) -> Result<Vec<u8>, WireError> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| WireError::new(Code::Io))?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)
        .map_err(|_| WireError::new(Code::RecoveryConflict))?;
    Ok(buf)
}

fn write_range(file: &mut File, offset: u64, bytes: &[u8]) -> Result<(), WireError> {
    file.seek(SeekFrom::Start(offset))
        .map_err(|_| WireError::new(Code::Io))?;
    file.write_all(bytes)
        .map_err(|_| WireError::new(Code::Io))?;
    file.sync_data().map_err(|_| WireError::new(Code::Io))?;
    Ok(())
}

/// Persist `BinaryPatchRecord`s in SQLite and `<game_root>/.mm_pak_restore.json`,
/// then apply the byte-range patches. Rolls back on any error.
pub(crate) fn apply_binary_patches(
    journal: &mut OperationJournal,
    game_root: &Path,
    scope: BinaryPatchScope,
    scope_id: u64,
    patches: &[BinaryPatch],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    let records = records_from_patches(patches);
    verify_binary_patches_ready(game_root, patches)?;

    journal
        .record_binary_patches(scope, scope_id, &records)
        .map_err(deploy_error)?;

    let mut manifest = read_manifest(game_root)?;
    for record in &records {
        manifest
            .paks
            .entry(record.pak_rel.clone())
            .or_default()
            .entry(record.offset.to_string())
            .or_insert_with(|| hex(&record.original));
    }
    write_atomic_manifest(game_root, &manifest)?;

    if let Err(err) = apply_records_to_tree(game_root, &records) {
        let _ = remove_manifest_entries(game_root, &records);
        let _ = journal.clear_binary_patches(scope, scope_id);
        return Err(err);
    }
    Ok(())
}

fn apply_records_to_tree(game_root: &Path, records: &[BinaryPatchRecord]) -> Result<(), WireError> {
    let mut written: Vec<&BinaryPatchRecord> = Vec::new();
    for record in records {
        let res = (|| -> Result<(), WireError> {
            let path = super::join_relative(game_root, &record.pak_rel)?;
            let mut file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .map_err(|_| WireError::new(Code::Io))?;
            let current = read_range(&mut file, record.offset, record.original.len())?;
            if current == record.original {
                write_range(&mut file, record.offset, &record.replacement)?;
                written.push(record);
            } else if current != record.replacement {
                return Err(WireError::new(Code::RecoveryConflict));
            }
            Ok(())
        })();
        if let Err(err) = res {
            for prev in written.into_iter().rev() {
                if let Ok(path) = super::join_relative(game_root, &prev.pak_rel)
                    && let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path)
                {
                    let _ = write_range(&mut file, prev.offset, &prev.original);
                }
            }
            return Err(err);
        }
    }
    Ok(())
}

/// Apply the exact same patch byte-ranges to the Linux private shadow root
/// (`<view_root>/root`) without touching SQLite or `.mm_pak_restore.json`.
#[cfg(target_os = "linux")]
pub(crate) fn apply_binary_patches_to_view(
    view_root_dir: &Path,
    patches: &[BinaryPatch],
    manifest: &mut [marduk_platform::linux_view::ManifestEntry],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    use std::os::unix::fs::MetadataExt;

    let records = records_from_patches(patches);
    apply_records_to_tree(view_root_dir, &records)?;
    for record in &records {
        let key = format!("root/{}", record.pak_rel).into_bytes();
        if let Some(entry) = manifest.iter_mut().find(|entry| entry.path == key) {
            let path = super::join_relative(view_root_dir, &record.pak_rel)?;
            let meta = fs::symlink_metadata(&path).map_err(|_| WireError::new(Code::Io))?;
            entry.len = meta.len();
            entry.mtime = meta.mtime();
            entry.mtime_nsec = meta.mtime_nsec() as u32;
        }
    }
    Ok(())
}

fn remove_manifest_entries(
    game_root: &Path,
    records: &[BinaryPatchRecord],
) -> Result<(), WireError> {
    let manifest_path = game_root.join(PAK_MANIFEST_FILE);
    if !manifest_path.exists() {
        return Ok(());
    }
    let mut manifest = read_manifest(game_root)?;
    for record in records {
        if let Some(offsets) = manifest.paks.get_mut(&record.pak_rel) {
            offsets.remove(&record.offset.to_string());
            if offsets.is_empty() {
                manifest.paks.remove(&record.pak_rel);
            }
        }
    }
    write_atomic_manifest(game_root, &manifest)
}

fn restore_records(game_root: &Path, records: &[BinaryPatchRecord]) -> Result<usize, WireError> {
    let mut restored = 0usize;
    for record in records {
        let path = super::join_relative(game_root, &record.pak_rel)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|_| WireError::new(Code::Io))?;
        let current = read_range(&mut file, record.offset, record.original.len())?;
        if current == record.replacement {
            write_range(&mut file, record.offset, &record.original)?;
            restored += 1;
        } else if current != record.original {
            return Err(WireError::new(Code::RecoveryConflict));
        }
    }
    Ok(restored)
}

/// Restore all journaled binary patches for `(scope, scope_id)`, clean matching
/// entries from `.mm_pak_restore.json`, and clear the SQLite records.
pub(crate) fn restore_binary_patches(
    journal: &mut OperationJournal,
    game_root: &Path,
    scope: BinaryPatchScope,
    scope_id: u64,
) -> Result<usize, WireError> {
    let records = journal
        .binary_patches_for(scope, scope_id)
        .map_err(deploy_error)?;
    if records.is_empty() {
        return Ok(0);
    }
    let restored = restore_records(game_root, &records)?;
    remove_manifest_entries(game_root, &records)?;
    journal
        .clear_binary_patches(scope, scope_id)
        .map_err(deploy_error)?;
    Ok(restored)
}

fn decode_hex_bytes(text: &str) -> Result<Vec<u8>, WireError> {
    if text.len() != 16 || !text.is_ascii() {
        return Err(WireError::new(Code::InvalidRequest));
    }
    let mut out = Vec::with_capacity(8);
    for chunk in text.as_bytes().chunks(2) {
        let pair = std::str::from_utf8(chunk).map_err(|_| WireError::new(Code::InvalidRequest))?;
        let byte =
            u8::from_str_radix(pair, 16).map_err(|_| WireError::new(Code::InvalidRequest))?;
        out.push(byte);
    }
    Ok(out)
}

/// Restore any stranded zeroed PAK entries recorded in `<game_root>/.mm_pak_restore.json`.
pub(crate) fn restore_from_pak_manifest(game_root: &Path) -> Result<usize, WireError> {
    let manifest_path = game_root.join(PAK_MANIFEST_FILE);
    if !manifest_path.exists() {
        return Ok(0);
    }
    let manifest = read_manifest(game_root)?;
    let mut records = Vec::new();
    for (pak_rel, offsets) in &manifest.paks {
        let pak_rel = RelativePath::parse(pak_rel)
            .map_err(|_| WireError::new(Code::InvalidPath))?
            .as_str()
            .to_owned();
        for (offset_str, hex_original) in offsets {
            let offset: u64 = offset_str
                .parse()
                .map_err(|_| WireError::new(Code::InvalidRequest))?;
            let original = decode_hex_bytes(hex_original)?;
            records.push(BinaryPatchRecord {
                pak_rel: pak_rel.clone(),
                expected_sha256: [0u8; 32],
                offset,
                original,
                replacement: vec![0u8; 8],
            });
        }
    }
    let restored = restore_records(game_root, &records)?;
    remove_manifest_entries(game_root, &records)?;
    Ok(restored)
}
