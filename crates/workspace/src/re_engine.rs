//! Shared RE Engine deployment/launch helpers: bounded PAK scanning,
//! `.tex.10` transform staging, journaled byte-range patching, and
//! `.mm_pak_restore.json` failsafe maintenance.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use marduk_core::deployment::{DeploymentPlan, OperationId};
use marduk_core::ids::{ModId, ProfileId};
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::resolve::ResolvedFiles;
use marduk_core::root_identity::{RootError, TargetObservation};
use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::Title;
use marduk_games::behaviour::{
    BehaviourDeployPlan, BinaryPatch, DeployContext, DeployInputFile, FileWrite, PakHeaderInput,
};
use marduk_games::features::re_engine::ends_with_ascii;
use marduk_games::features::re_engine::pak::{PAK_HEADER_SIZE, parse_pak_header};
use marduk_platform::InstallationBinding;
use marduk_storage::operation_journal::SelectedInstallation;
use marduk_storage::operation_journal::{
    BinaryPatchRecord, BinaryPatchScope, DeployedFileWriteRecord, OperationJournal,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::{Code, WireError, deploy_error, hex, root_error, selected_steam};

const PAK_MANIFEST_FILE: &str = ".mm_pak_restore.json";
const MAX_APPMANIFEST_BYTES: u64 = 1024 * 1024;
const MAX_META_INI_BYTES: u64 = 64 * 1024;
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
    mod_id: u64,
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

pub(crate) fn profile_generated_dir(app_data: &Path, profile: ProfileId) -> PathBuf {
    app_data
        .join("profiles")
        .join(profile.get().to_string())
        .join("generated")
}

pub(crate) fn cleanup_profile_generated(app_data: &Path, profile: ProfileId) {
    let dir = profile_generated_dir(app_data, profile);
    let _ = fs::remove_dir_all(dir);
}

pub(crate) fn stage_file_writes(
    app_data: &Path,
    profile: ProfileId,
    writes: &[FileWrite],
) -> Result<Vec<(RootRole, RelativePath, PathBuf)>, WireError> {
    let generated_root = profile_generated_dir(app_data, profile);
    let mut staged = Vec::with_capacity(writes.len());
    for write in writes {
        if write.root.is_settings() {
            return Err(WireError::new(Code::UnsupportedTarget));
        }
        let role_root = generated_root.join(write.root.as_str());
        let dest = super::join_relative(&role_root, write.path.as_str())?;
        stage_bytes_preserving_matching(&dest, &write.bytes)?;
        staged.push((write.root, write.path.clone(), dest));
    }
    Ok(staged)
}

pub(crate) fn prune_stale_generated(app_data: &Path, profile: ProfileId, keep: &[PathBuf]) {
    if keep.is_empty() {
        cleanup_profile_generated(app_data, profile);
        return;
    }
    let root = profile_generated_dir(app_data, profile);
    if !root.exists() {
        return;
    }
    let keep_paths: BTreeSet<&Path> = keep.iter().map(PathBuf::as_path).collect();
    prune_dir(&root, &keep_paths);
}

pub(crate) fn remove_generated_collisions(resolved: &mut ResolvedFiles, writes: &[FileWrite]) {
    if writes.is_empty() {
        return;
    }
    resolved.entries.retain(|entry| {
        !writes.iter().any(|write| {
            write.root == entry.target.root
                && write
                    .path
                    .as_str()
                    .eq_ignore_ascii_case(entry.target.relative.as_str())
        })
    });
}

fn resolve_file_write_target<'a>(
    binding: &'a InstallationBinding,
    role: RootRole,
    relative: &RelativePath,
    create_parents: bool,
) -> Result<marduk_platform::ResolvedTarget<'a>, RootError> {
    match role {
        RootRole::Data => {
            #[cfg(target_os = "linux")]
            if create_parents {
                return marduk_platform::resolve_or_create_parent(binding, relative);
            }
            #[cfg(not(target_os = "linux"))]
            let _ = create_parents;
            marduk_platform::resolve_existing_parent(binding, relative)
        }
        RootRole::GameRoot => marduk_platform::resolve_game_parent(binding, relative),
        RootRole::PluginSettings | RootRole::GameIni | RootRole::UserData => {
            Err(RootError::UnsupportedTarget(
                marduk_core::root_identity::UnsupportedReason::Configuration,
            ))
        }
    }
}

fn write_atomic_target(dest: &Path, bytes: &[u8]) -> Result<(), WireError> {
    let parent = dest.parent().ok_or_else(|| WireError::new(Code::Io))?;
    let leaf = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| WireError::new(Code::InvalidPath))?;
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{leaf}.tmp.{}.{seq}", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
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

/// Verify all behaviour `file_writes` targets are writable regular/absent leaves
/// (not symlinks or directories) before committing the deployment.
pub(crate) fn verify_file_writes_ready(
    binding: &InstallationBinding,
    writes: &[FileWrite],
) -> Result<(), WireError> {
    for write in writes {
        match resolve_file_write_target(binding, write.root, &write.path, false) {
            Ok(resolved) => match marduk_platform::observe_target(&resolved).map_err(root_error)? {
                TargetObservation::Absent | TargetObservation::Regular { .. } => {}
                TargetObservation::Unsupported { .. } => {
                    return Err(WireError::new(Code::RecoveryConflict));
                }
            },
            Err(RootError::MissingParent) if write.root == RootRole::Data => {}
            Err(err) => return Err(root_error(err)),
        }
    }
    Ok(())
}

/// Record and apply behaviour-generated `Data`/`GameRoot` file writes under `deploy_op`.
pub(crate) fn apply_deployed_file_writes(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    deploy_op: OperationId,
    writes: &[FileWrite],
) -> Result<(), WireError> {
    if writes.is_empty() {
        return Ok(());
    }
    let mut records = Vec::with_capacity(writes.len());
    let mut targets = Vec::with_capacity(writes.len());
    for write in writes {
        let resolved = resolve_file_write_target(binding, write.root, &write.path, true)
            .map_err(root_error)?;
        let target_path = resolved.public_path();
        let original_bytes = match marduk_platform::observe_target(&resolved).map_err(root_error)? {
            TargetObservation::Absent => None,
            TargetObservation::Regular { .. } => {
                Some(fs::read(&target_path).map_err(|_| WireError::new(Code::Io))?)
            }
            TargetObservation::Unsupported { .. } => {
                return Err(WireError::new(Code::RecoveryConflict));
            }
        };
        let written_sha256: [u8; 32] = Sha256::digest(&write.bytes).into();
        records.push(DeployedFileWriteRecord {
            role: write.root,
            path: write.path.as_str().to_owned(),
            original_bytes,
            written_sha256,
        });
        targets.push((target_path, write.bytes.as_slice()));
    }
    journal
        .record_deployed_file_writes(deploy_op, &records)
        .map_err(deploy_error)?;

    let mut applied = 0usize;
    for (target_path, bytes) in &targets {
        if let Err(err) = write_atomic_target(target_path, bytes) {
            for idx in (0..applied).rev() {
                match &records[idx].original_bytes {
                    Some(orig) => {
                        let _ = write_atomic_target(&targets[idx].0, orig);
                    }
                    None => {
                        let _ = fs::remove_file(&targets[idx].0);
                    }
                }
            }
            let _ = journal.clear_deployed_file_writes(deploy_op);
            return Err(err);
        }
        applied += 1;
    }
    Ok(())
}

/// Restore or remove all recorded `deployed_file_writes` for `deploy_op`.
pub(crate) fn restore_deployed_file_writes(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    deploy_op: OperationId,
) -> Result<(), WireError> {
    let records = journal
        .deployed_file_writes_for(deploy_op)
        .map_err(deploy_error)?;
    if records.is_empty() {
        return Ok(());
    }
    let data_root = binding.data_path();
    for record in records.iter().rev() {
        let rel =
            RelativePath::parse(&record.path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let target_path = match resolve_file_write_target(binding, record.role, &rel, false) {
            Ok(resolved) => resolved.public_path(),
            Err(RootError::MissingParent) if record.original_bytes.is_none() => continue,
            Err(err) => return Err(root_error(err)),
        };
        match &record.original_bytes {
            Some(orig) => {
                write_atomic_target(&target_path, orig)?;
            }
            None => {
                match fs::remove_file(&target_path) {
                    Ok(()) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return Err(WireError::new(Code::Io)),
                }
                if record.role == RootRole::Data {
                    let mut dir = target_path.parent();
                    while let Some(current) = dir {
                        if current == data_root {
                            break;
                        }
                        if fs::remove_dir(current).is_err() {
                            break;
                        }
                        dir = current.parent();
                    }
                }
            }
        }
    }
    journal
        .clear_deployed_file_writes(deploy_op)
        .map_err(deploy_error)?;
    Ok(())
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

fn read_header_and_table(file: &mut File, file_len: u64) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(0))?;
    let mut header_and_table = Vec::new();
    if file_len < PAK_HEADER_SIZE as u64 {
        file.take(PAK_HEADER_SIZE as u64)
            .read_to_end(&mut header_and_table)?;
        return Ok(header_and_table);
    }
    let mut header_buf = [0u8; PAK_HEADER_SIZE];
    file.read_exact(&mut header_buf)?;
    header_and_table.extend_from_slice(&header_buf);
    if let Ok(header) = parse_pak_header(&header_buf)
        && let Some(table_size) =
            (header.entry_count as usize).checked_mul(header.version.entry_size())
        && file_len >= (PAK_HEADER_SIZE + table_size) as u64
    {
        let mut table = vec![0u8; table_size];
        file.read_exact(&mut table)?;
        header_and_table.extend_from_slice(&table);
    }
    Ok(header_and_table)
}

fn collect_pak_entries(
    dir: &Path,
    prefix: Option<&str>,
    missing_ok: bool,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), WireError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if missing_ok && err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err(WireError::new(Code::Io)),
    };
    for entry in entries {
        let entry = entry.map_err(|_| WireError::new(Code::Io))?;
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if ends_with_ascii(name_str, ".pak") {
            let rel = match prefix {
                Some(p) => format!("{p}/{name_str}"),
                None => name_str.to_owned(),
            };
            out.push((rel, entry.path()));
        }
    }
    Ok(())
}

fn pak_sort_cmp(left: &(String, PathBuf), right: &(String, PathBuf)) -> std::cmp::Ordering {
    fn group(rel: &str) -> u8 {
        if rel.starts_with("dlc/") {
            2
        } else if rel.to_ascii_lowercase().contains(".patch_") {
            0
        } else {
            1
        }
    }
    let gl = group(&left.0);
    let gr = group(&right.0);
    gl.cmp(&gr).then_with(|| {
        let kl = left.0.to_ascii_lowercase();
        let kr = right.0.to_ascii_lowercase();
        if gl == 0 {
            Reverse(kl)
                .cmp(&Reverse(kr))
                .then_with(|| Reverse(&left.0).cmp(&Reverse(&right.0)))
        } else {
            kl.cmp(&kr).then_with(|| left.0.cmp(&right.0))
        }
    })
}

/// Read only the 16-byte header + entry table from each top-level `*.pak` and
/// `dlc/*.pak` in `game_root`, sorted patch -> base -> DLC.
fn read_pak_headers(game_root: &Path) -> Result<Vec<OwnedPakInput>, WireError> {
    let mut names = Vec::new();
    collect_pak_entries(game_root, None, true, &mut names)?;
    let dlc_dir = game_root.join("dlc");
    if let Ok(meta) = fs::symlink_metadata(&dlc_dir)
        && meta.file_type().is_dir()
    {
        collect_pak_entries(&dlc_dir, Some("dlc"), true, &mut names)?;
    }
    names.sort_by(pak_sort_cmp);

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
        let header_and_table =
            read_header_and_table(&mut file, meta.len()).map_err(|_| WireError::new(Code::Io))?;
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

fn read_mod_package_id(app_data: &Path, mod_id: u64) -> Option<String> {
    let meta_path = app_data
        .join("mods")
        .join(mod_id.to_string())
        .join("meta.ini");
    let meta = fs::symlink_metadata(&meta_path).ok()?;
    if !meta.file_type().is_file() || meta.len() > MAX_META_INI_BYTES {
        return None;
    }
    let text = fs::read_to_string(&meta_path).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with(';')
            || trimmed.starts_with('#')
            || trimmed.starts_with('[')
        {
            continue;
        }
        let Some((key, value)) = trimmed.split_once('=') else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("package_id") {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_owned());
            }
        }
    }
    None
}

pub(crate) fn plan_behaviour_for_targets<'a>(
    app_data: &Path,
    selected: &SelectedInstallation,
    title: &Title,
    loadorder_txt: Option<&[u8]>,
    mod_order: &[u64],
    targets: impl Iterator<Item = (u64, &'a RelativePath, &'a RelativePath, Option<Vec<u8>>)>,
) -> Result<BehaviourDeployPlan, WireError> {
    let appmanifest = read_appmanifest_acf(selected, title);
    let pak_inputs = if title.behaviour().needs_pak_headers() {
        read_pak_headers(&selected.locator)?
    } else {
        Vec::new()
    };

    let mut owned_files = Vec::new();
    let mut package_ids: BTreeMap<u64, Option<String>> = BTreeMap::new();
    let mut refs = Vec::new();
    for (mod_id, source_rel, target_rel, bytes) in targets {
        package_ids
            .entry(mod_id)
            .or_insert_with(|| read_mod_package_id(app_data, mod_id));
        owned_files.push((
            source_rel,
            target_rel,
            OwnedFileBytes {
                mod_id,
                source_package: mod_id.to_string(),
                bytes,
            },
        ));
    }
    for (source_rel, target_rel, owned) in &owned_files {
        let package_id = package_ids
            .get(&owned.mod_id)
            .and_then(|value| value.as_deref());
        refs.push(DeployInputFile {
            source_package: &owned.source_package,
            source_relative: source_rel,
            target_path: target_rel,
            bytes: owned.bytes.as_deref(),
            package_id,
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
    let mod_library = app_data.join("mods");
    let ctx = DeployContext {
        socket: title.socket_meta(),
        appmanifest_acf: appmanifest.as_deref(),
        loadorder_txt,
        placed_files: &refs,
        pak_archives: &pak_refs,
        target_is_linux: cfg!(target_os = "linux"),
        mod_library: Some(&mod_library),
        mod_order,
    };
    crate::optional_actions::plan_deploy(title.behaviour(), &ctx)
}

pub(crate) fn plan_behaviour_for_resolved(
    app_data: &Path,
    selected: &SelectedInstallation,
    title: &Title,
    resolved: &ResolvedFiles,
    loadorder_txt: Option<&[u8]>,
    mod_order: &[u64],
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
        let needs_bytes = read_transform_bytes
            && (ends_with_ascii(entry.target.relative.as_str(), ".tex.10")
                || entry
                    .target
                    .relative
                    .as_str()
                    .rsplit('/')
                    .next()
                    .is_some_and(|name| name.eq_ignore_ascii_case("enblocal.ini")));
        let bytes = if needs_bytes {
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
    plan_behaviour_for_targets(
        app_data,
        selected,
        title,
        loadorder_txt,
        mod_order,
        items.into_iter(),
    )
}

/// Apply `skipped_targets`, `route_overrides` to `resolved`, merge colliding
/// canonical targets by profile member priority, and stage winning `transforms`
/// into `<app_data>/profiles/<profile>/re_transforms/<mod_id>/<target_path>`.
///
/// Returns the map of `(ModId, lowercase_target_path) -> staged_path` for every
/// transformed entry so callers scope transform lookups strictly to those keys.
pub(crate) fn apply_overrides_and_stage_transforms(
    app_data: &Path,
    snapshot: &ProfileSnapshot,
    resolved: &mut ResolvedFiles,
    plan: &BehaviourDeployPlan,
) -> Result<BTreeMap<(ModId, String), PathBuf>, WireError> {
    if !plan.skipped_targets.is_empty() {
        resolved.entries.retain(|entry| {
            entry.target.root != RootRole::Data
                || !plan
                    .skipped_targets
                    .iter()
                    .any(|skip| *skip == entry.target.relative)
        });
    }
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
    let mut grouped: BTreeMap<&str, Vec<&BinaryPatchRecord>> = BTreeMap::new();
    for record in &records {
        grouped
            .entry(record.pak_rel.as_str())
            .or_default()
            .push(record);
    }
    for (pak_rel, pak_records) in grouped {
        let path = super::join_relative(game_root, pak_rel)?;
        let meta = fs::symlink_metadata(&path).map_err(|_| WireError::new(Code::Io))?;
        if !meta.file_type().is_file() {
            return Err(WireError::new(Code::Io));
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|_| WireError::new(Code::Io))?;
        let mut header_and_table =
            read_header_and_table(&mut file, meta.len()).map_err(|_| WireError::new(Code::Io))?;
        for record in &pak_records {
            let current = read_range(&mut file, record.offset, record.original.len())?;
            if current == record.replacement {
                if let Some(end) = (record.offset as usize).checked_add(record.original.len())
                    && end <= header_and_table.len()
                {
                    header_and_table[record.offset as usize..end].copy_from_slice(&record.original);
                }
            } else if current != record.original {
                return Err(WireError::new(Code::RecoveryConflict));
            }
        }
        let expected_sha = Sha256::digest(&header_and_table);
        if pak_records
            .iter()
            .any(|r| r.expected_sha256 != [0u8; 32] && expected_sha.as_slice() != r.expected_sha256)
        {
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

/// Apply the exact same patch byte-ranges to the private shadow root
/// (`<view_root>/root`) without touching SQLite or `.mm_pak_restore.json`.
pub(crate) fn apply_binary_patches_to_view(
    view_root_dir: &Path,
    patches: &[BinaryPatch],
    manifest: &mut [marduk_storage::private_views::ManifestEntry],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    let records = records_from_patches(patches);
    apply_records_to_tree(view_root_dir, &records)?;
    for record in &records {
        let key = format!("root/{}", record.pak_rel).into_bytes();
        if let Some(entry) = manifest.iter_mut().find(|entry| entry.path == key) {
            let path = super::join_relative(view_root_dir, &record.pak_rel)?;
            let meta = fs::symlink_metadata(&path).map_err(|_| WireError::new(Code::Io))?;
            let (mtime, mtime_nsec) = meta
                .modified()
                .ok()
                .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                .map_or((0, 0), |dur| (dur.as_secs() as i64, dur.subsec_nanos()));
            entry.len = meta.len();
            entry.mtime = mtime;
            entry.mtime_nsec = mtime_nsec;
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

fn restore_records_tolerant(
    game_root: &Path,
    records: &[BinaryPatchRecord],
) -> (usize, Vec<BinaryPatchRecord>) {
    let mut grouped: BTreeMap<&str, Vec<&BinaryPatchRecord>> = BTreeMap::new();
    for record in records {
        grouped
            .entry(record.pak_rel.as_str())
            .or_default()
            .push(record);
    }

    let mut restored = 0usize;
    let mut resolved = Vec::new();
    for (pak_rel, pak_records) in grouped {
        let Ok(path) = super::join_relative(game_root, pak_rel) else {
            continue;
        };
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let file_len = meta.len();
        let Ok(mut file) = OpenOptions::new().read(true).write(true).open(&path) else {
            continue;
        };

        if pak_records.iter().any(|r| r.expected_sha256 != [0u8; 32]) {
            let Ok(mut table_bytes) = read_header_and_table(&mut file, file_len) else {
                continue;
            };
            for record in &pak_records {
                if let Some(end) = (record.offset as usize).checked_add(record.original.len())
                    && end <= table_bytes.len()
                    && &table_bytes[record.offset as usize..end] == record.replacement.as_slice()
                {
                    table_bytes[record.offset as usize..end].copy_from_slice(&record.original);
                }
            }
            let actual_sha: [u8; 32] = Sha256::digest(&table_bytes).into();
            if pak_records
                .iter()
                .any(|r| r.expected_sha256 != [0u8; 32] && r.expected_sha256 != actual_sha)
            {
                // Archive header/table changed (e.g. Steam update); leave untouched.
                continue;
            }
        }

        for record in pak_records {
            let Some(end) = record.offset.checked_add(record.original.len() as u64) else {
                continue;
            };
            if end > file_len {
                continue;
            }
            let Ok(current) = read_range(&mut file, record.offset, record.original.len()) else {
                continue;
            };
            if current == record.replacement {
                if write_range(&mut file, record.offset, &record.original).is_ok() {
                    restored += 1;
                    resolved.push(record.clone());
                }
            } else if current == record.original {
                resolved.push(record.clone());
            }
        }
    }
    (restored, resolved)
}

/// Restore all journaled binary patches for `(scope, scope_id)`, clean matching
/// entries from `.mm_pak_restore.json`, and clear the SQLite records.
///
/// Tolerates missing or Steam-updated PAKs so `Restore` and `launch_cleanup`
/// never strand deployed files or journal state.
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
    let (restored, _) = restore_records_tolerant(game_root, &records);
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
///
/// Continues across all PAKs/entries so one missing or Steam-updated PAK does
/// not block healing remaining zeroed slots; unhealed entries stay in the
/// manifest while healed/clean entries are removed.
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
    let (restored, resolved) = restore_records_tolerant(game_root, &records);
    remove_manifest_entries(game_root, &resolved)?;
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use marduk_games::features::re_engine::pak::{
        ENTRY_SIZE_V4, HASH_OFFSET_V4, PAK_HEADER_SIZE, PAK_MAGIC,
    };
    use marduk_storage::private_views::ManifestEntry;

    fn make_pak(hash: (u32, u32)) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&PAK_MAGIC.to_le_bytes());
        out.push(4);
        out.push(0);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut entry = vec![0u8; ENTRY_SIZE_V4];
        entry[HASH_OFFSET_V4..HASH_OFFSET_V4 + 4].copy_from_slice(&hash.0.to_le_bytes());
        entry[HASH_OFFSET_V4 + 4..HASH_OFFSET_V4 + 8].copy_from_slice(&hash.1.to_le_bytes());
        out.extend_from_slice(&entry);
        out
    }

    #[test]
    fn read_pak_headers_scans_top_level_and_dlc_in_patch_base_dlc_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("dlc")).unwrap();
        fs::write(root.join("re_chunk_000.pak"), make_pak((1, 2))).unwrap();
        fs::write(
            root.join("re_chunk_000.pak.patch_001.pak"),
            make_pak((3, 4)),
        )
        .unwrap();
        fs::write(
            root.join("re_chunk_000.pak.patch_002.pak"),
            make_pak((5, 6)),
        )
        .unwrap();
        fs::write(root.join("dlc/re_dlc_stm_002.pak"), make_pak((7, 8))).unwrap();
        fs::write(root.join("dlc/re_dlc_stm_001.pak"), make_pak((9, 10))).unwrap();

        let paks = read_pak_headers(root).unwrap();
        let paths: Vec<&str> = paks.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(
            paths,
            vec![
                "re_chunk_000.pak.patch_002.pak",
                "re_chunk_000.pak.patch_001.pak",
                "re_chunk_000.pak",
                "dlc/re_dlc_stm_001.pak",
                "dlc/re_dlc_stm_002.pak",
            ]
        );
    }

    #[test]
    fn apply_binary_patches_to_view_patches_view_root_and_refreshes_manifest() {
        let temp = tempfile::tempdir().unwrap();
        let view_root = temp.path().join("view/root");
        fs::create_dir_all(view_root.join("dlc")).unwrap();
        let pak_bytes = make_pak((0x1122_3344, 0x5566_7788));
        let pak_path = view_root.join("dlc/re_dlc_stm_001.pak");
        fs::write(&pak_path, &pak_bytes).unwrap();

        let expected_sha: [u8; 32] = Sha256::digest(&pak_bytes).into();
        let offset = (PAK_HEADER_SIZE + HASH_OFFSET_V4) as u64;
        let patch = BinaryPatch {
            path: RelativePath::parse("dlc/re_dlc_stm_001.pak").unwrap(),
            expected_sha256: expected_sha,
            offset,
            original: pak_bytes[offset as usize..offset as usize + 8].to_vec(),
            replacement: vec![0u8; 8],
        };
        let mut manifest = vec![ManifestEntry {
            path: b"root/dlc/re_dlc_stm_001.pak".to_vec(),
            len: 0,
            mtime: 0,
            mtime_nsec: 0,
            dev: 0,
            ino: 0,
        }];

        apply_binary_patches_to_view(&view_root, &[patch], &mut manifest).unwrap();
        let updated = fs::read(&pak_path).unwrap();
        assert_eq!(&updated[offset as usize..offset as usize + 8], &[0u8; 8]);
        assert_eq!(manifest[0].len, pak_bytes.len() as u64);
        assert!(manifest[0].mtime > 0);
    }
}
