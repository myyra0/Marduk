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

use marduk_core::binary_patch::{self, PatchFile, PatchRange};
use marduk_core::deployment::{DeploymentPlan, OperationId};
use marduk_core::ids::{ModId, ProfileId};
use marduk_core::profiles::ProfileSnapshot;
use marduk_core::resolve::ResolvedFiles;
use marduk_core::root_identity::{RootError, RootIdentity, TargetObservation};
use marduk_core::targets::{RelativePath, RootRole};
use marduk_games::Title;
use marduk_games::behaviour::{
    BehaviourDeployPlan, BinaryPatch, DeployContext, DeployInputFile, FileWrite, PakHeaderInput,
};
use marduk_games::features::re_engine::ends_with_ascii;
use marduk_games::features::re_engine::pak::{PAK_HEADER_SIZE, parse_pak_header};
use marduk_platform::InstallationBinding;
use marduk_storage::operation_journal::SelectedInstallation;
use marduk_storage::operation_journal::{BinaryPatchRecord, BinaryPatchScope, OperationJournal};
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
    /// Additive build evidence. `paks` stays the compatible repair map; older
    /// readers ignore this map and new readers use it before writing originals.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    builds: BTreeMap<String, PakBuildEvidence>,
}

#[derive(Clone, Serialize, Deserialize)]
struct PakBuildEvidence {
    reviewed_len: u64,
    sha256: String,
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
) -> Result<marduk_platform::ResolvedTarget<'a>, RootError> {
    match role {
        RootRole::Data => marduk_platform::resolve_existing_parent(binding, relative),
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
    marduk_platform::effects::sync_directory(parent).map_err(root_error)
}

/// Pre-v22 records lack a sealed displacement step. Refuse an edit on that
/// compatibility path rather than overwriting it without an owned receipt.
pub(crate) fn restore_previous_file_writes(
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
    let mut restore = Vec::new();
    for record in records.iter().rev() {
        let rel =
            RelativePath::parse(&record.path).map_err(|_| WireError::new(Code::InvalidPath))?;
        let target = match resolve_file_write_target(binding, record.role, &rel) {
            Ok(resolved) => resolved,
            Err(RootError::MissingParent) if record.original_bytes.is_none() => continue,
            Err(err) => return Err(root_error(err)),
        };
        match marduk_platform::observe_target(&target).map_err(root_error)? {
            TargetObservation::Absent if record.original_bytes.is_none() => continue,
            TargetObservation::Regular { fingerprint } => {
                if record.original_bytes.as_ref().is_some_and(|bytes| {
                    <[u8; 32]>::from(Sha256::digest(bytes)) == fingerprint.sha256
                }) {
                    continue;
                }
                if fingerprint.sha256 != record.written_sha256 {
                    return Err(WireError::new(Code::RecoveryConflict));
                }
            }
            _ => return Err(WireError::new(Code::RecoveryConflict)),
        }
        restore.push((target.public_path(), &record.original_bytes));
    }
    for (target, original) in restore {
        match original {
            Some(orig) => {
                write_atomic_target(&target, orig)?;
            }
            None => {
                fs::remove_file(&target).map_err(|_| WireError::new(Code::Io))?;
                marduk_platform::effects::sync_directory(
                    target.parent().ok_or_else(|| WireError::new(Code::Io))?,
                )
                .map_err(root_error)?;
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

fn write_atomic_manifest(path: &Path, manifest: &PakRestoreManifest) -> Result<(), WireError> {
    let parent = path.parent().ok_or_else(|| WireError::new(Code::Io))?;
    if manifest.paks.is_empty() {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return Err(WireError::new(Code::Io)),
        }
        let _ = marduk_platform::effects::sync_directory(parent);
        return Ok(());
    }
    let json = serde_json::to_vec_pretty(manifest).map_err(|_| WireError::new(Code::Storage))?;
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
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
    let _ = marduk_platform::effects::sync_directory(parent);
    Ok(())
}

fn read_manifest(path: &Path) -> Result<PakRestoreManifest, WireError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Ok(PakRestoreManifest::default());
        }
        Err(_) => return Err(WireError::new(Code::Io)),
    };
    serde_json::from_slice(&bytes).map_err(|_| WireError::new(Code::InvalidRequest))
}

fn conflict() -> WireError {
    WireError::new(Code::RecoveryConflict)
}

fn group_patches<'a>(patches: &'a [BinaryPatch]) -> BTreeMap<&'a str, Vec<&'a BinaryPatch>> {
    let mut grouped: BTreeMap<&str, Vec<&BinaryPatch>> = BTreeMap::new();
    for patch in patches {
        grouped.entry(patch.path.as_str()).or_default().push(patch);
    }
    grouped
}

fn consistent_patch_proof(group: &[&BinaryPatch]) -> Result<u64, WireError> {
    let first = group.first().ok_or_else(conflict)?;
    if group.iter().any(|patch| {
        patch.expected_sha256 != first.expected_sha256
            || patch.reviewed_len != first.reviewed_len
    }) {
        return Err(conflict());
    }
    u64::try_from(first.reviewed_len).map_err(|_| conflict())
}

fn validate_patch_batch(patches: &[BinaryPatch]) -> Result<(), WireError> {
    for (_, group) in group_patches(patches) {
        let reviewed_len = consistent_patch_proof(&group)?;
        let ranges: Vec<PatchRange<'_>> = group
            .iter()
            .map(|patch| PatchRange {
                offset: patch.offset,
                original: &patch.original,
                replacement: &patch.replacement,
            })
            .collect();
        let first = group[0];
        binary_patch::validate_file(&PatchFile {
            path: &first.path,
            expected_sha256: first.expected_sha256,
            reviewed_len,
            ranges: &ranges,
        })
        .map_err(|_| conflict())?;
    }
    Ok(())
}

/// Canonical seal of the admitted archive batch. `None` when the batch is empty.
pub(crate) fn archive_seal(patches: &[BinaryPatch]) -> Result<Option<[u8; 32]>, WireError> {
    if patches.is_empty() {
        return Ok(None);
    }
    let grouped = group_patches(patches);
    let mut built = Vec::with_capacity(grouped.len());
    for (_, group) in &grouped {
        let reviewed_len = consistent_patch_proof(group)?;
        let ranges: Vec<PatchRange<'_>> = group
            .iter()
            .map(|patch| PatchRange {
                offset: patch.offset,
                original: &patch.original,
                replacement: &patch.replacement,
            })
            .collect();
        let first = group[0];
        built.push((&first.path, first.expected_sha256, reviewed_len, ranges));
    }
    let files: Vec<PatchFile<'_>> = built
        .iter()
        .map(|(path, expected_sha256, reviewed_len, ranges)| PatchFile {
            path,
            expected_sha256: *expected_sha256,
            reviewed_len: *reviewed_len,
            ranges,
        })
        .collect();
    binary_patch::validate_batch(&files).map_err(|_| conflict())?;
    Ok(Some(binary_patch::seal(&files)))
}

fn resolve_patch_target<'a>(
    binding: &'a InstallationBinding,
    path: &RelativePath,
) -> Result<Option<marduk_platform::ResolvedTarget<'a>>, WireError> {
    match marduk_platform::resolve_game_parent(binding, path) {
        Ok(target) => Ok(Some(target)),
        Err(RootError::MissingParent) => Ok(None),
        Err(error) => Err(root_error(error)),
    }
}

fn open_patch_file(
    target: &marduk_platform::ResolvedTarget<'_>,
    writable: bool,
) -> Result<Option<(File, RootIdentity, u64)>, WireError> {
    match marduk_platform::effects::open_checked_leaf(target, writable) {
        Ok(file) => {
            let identity = marduk_platform::effects::checked_file_identity(&file)
                .map_err(root_error)?;
            let len = marduk_platform::effects::checked_file_len(&file).map_err(root_error)?;
            Ok(Some((file, identity, len)))
        }
        Err(RootError::MissingParent) => Ok(None),
        Err(error) => Err(root_error(error)),
    }
}

fn inspect_patch_prefix(
    file: &mut File,
    file_len: u64,
    group: &[&BinaryPatch],
    reviewed_len: u64,
    expected_sha256: [u8; 32],
) -> Result<(), WireError> {
    if file_len < reviewed_len {
        return Err(conflict());
    }
    let len = usize::try_from(reviewed_len).map_err(|_| conflict())?;
    let mut prefix =
        marduk_platform::effects::read_file_range(file, 0, len).map_err(root_error)?;
    for patch in group {
        let start = usize::try_from(patch.offset).map_err(|_| conflict())?;
        let end = start
            .checked_add(patch.original.len())
            .ok_or_else(conflict)?;
        let range = prefix.get_mut(start..end).ok_or_else(conflict)?;
        match binary_patch::restore_bytes(range, &patch.original, &patch.replacement) {
            Ok(true) => range.copy_from_slice(&patch.original),
            Ok(false) => {}
            Err(_) => return Err(conflict()),
        }
    }
    if expected_sha256 != [0u8; 32]
        && Sha256::digest(&prefix).as_slice() != expected_sha256
    {
        return Err(conflict());
    }
    Ok(())
}

fn pak_manifest_path(binding: &InstallationBinding) -> Result<PathBuf, WireError> {
    let relative =
        RelativePath::parse(PAK_MANIFEST_FILE).map_err(|_| WireError::new(Code::InvalidPath))?;
    let target = marduk_platform::resolve_game_parent(binding, &relative).map_err(root_error)?;
    Ok(target.public_path())
}

pub(crate) fn verify_binary_patches_ready(
    binding: &InstallationBinding,
    patches: &[BinaryPatch],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    validate_patch_batch(patches)?;
    for (_, group) in group_patches(patches) {
        let reviewed_len = consistent_patch_proof(&group)?;
        let first = group[0];
        let Some(target) = resolve_patch_target(binding, &first.path)? else {
            return Err(WireError::new(Code::Io));
        };
        let Some((mut file, _, file_len)) = open_patch_file(&target, false)? else {
            return Err(WireError::new(Code::Io));
        };
        inspect_patch_prefix(
            &mut file,
            file_len,
            &group,
            reviewed_len,
            first.expected_sha256,
        )?;
    }
    Ok(())
}

pub(crate) fn apply_binary_patches(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    scope: BinaryPatchScope,
    scope_id: u64,
    patches: &[BinaryPatch],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    validate_patch_batch(patches)?;
    let mut prepared: Vec<(File, Vec<BinaryPatchRecord>)> = Vec::new();
    let mut records = Vec::new();
    for (_, group) in group_patches(patches) {
        let reviewed_len = consistent_patch_proof(&group)?;
        let first = group[0];
        let Some(target) = resolve_patch_target(binding, &first.path)? else {
            return Err(WireError::new(Code::Io));
        };
        let Some((mut file, identity, file_len)) = open_patch_file(&target, true)? else {
            return Err(WireError::new(Code::Io));
        };
        inspect_patch_prefix(
            &mut file,
            file_len,
            &group,
            reviewed_len,
            first.expected_sha256,
        )?;
        let file_records: Vec<BinaryPatchRecord> = group
            .iter()
            .map(|patch| BinaryPatchRecord {
                pak_rel: patch.path.as_str().to_owned(),
                expected_sha256: patch.expected_sha256,
                offset: patch.offset,
                original: patch.original.clone(),
                replacement: patch.replacement.clone(),
                reviewed_len: Some(reviewed_len),
                file_identity: Some(identity.clone()),
            })
            .collect();
        records.extend(file_records.iter().cloned());
        prepared.push((file, file_records));
    }

    journal
        .record_binary_patches(scope, scope_id, &records)
        .map_err(deploy_error)?;

    // The journal is the receipt. If a write fails, the records stay so the
    // next Recover can classify the observed bytes.
    for (mut file, file_records) in prepared {
        for record in &file_records {
            let current = marduk_platform::effects::read_file_range(
                &mut file,
                record.offset,
                record.original.len(),
            )
            .map_err(root_error)?;
            if current == record.replacement {
                continue;
            }
            match binary_patch::restore_bytes(&current, &record.original, &record.replacement) {
                Ok(_) => marduk_platform::effects::write_file_range_sync(
                    &mut file,
                    record.offset,
                    &record.replacement,
                )
                .map_err(root_error)?,
                Err(_) => return Err(conflict()),
            }
        }
    }
    Ok(())
}

/// Record RE Engine repair evidence after the generic checked apply.
///
/// The mirror format is engine-specific; the common apply seam above only owns
/// the journal and the checked byte effect.
pub(crate) fn apply_re_pak_patches(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    scope: BinaryPatchScope,
    scope_id: u64,
    patches: &[BinaryPatch],
) -> Result<(), WireError> {
    if patches.is_empty() {
        return Ok(());
    }
    validate_patch_batch(patches)?;
    // The repair mirror is written before the byte effect so a cut between the
    // write and its SQLite acknowledgement still has engine-readable evidence.
    let manifest_path = pak_manifest_path(binding)?;
    let records = mirror_records_from_patches(patches)?;
    let mut manifest = read_manifest(&manifest_path)?;
    for record in &records {
        manifest
            .paks
            .entry(record.pak_rel.clone())
            .or_default()
            .entry(record.offset.to_string())
            .or_insert_with(|| hex(&record.original));
        if let Some(reviewed_len) = record.reviewed_len
            && record.expected_sha256 != [0u8; 32]
        {
            manifest.builds.insert(
                record.pak_rel.clone(),
                PakBuildEvidence {
                    reviewed_len,
                    sha256: hex(&record.expected_sha256),
                },
            );
        }
    }
    write_atomic_manifest(&manifest_path, &manifest)?;
    apply_binary_patches(journal, binding, scope, scope_id, patches)
}

fn mirror_records_from_patches(
    patches: &[BinaryPatch],
) -> Result<Vec<BinaryPatchRecord>, WireError> {
    let mut records = Vec::new();
    for (_, group) in group_patches(patches) {
        let reviewed_len = consistent_patch_proof(&group)?;
        for patch in group {
            records.push(BinaryPatchRecord {
                pak_rel: patch.path.as_str().to_owned(),
                expected_sha256: patch.expected_sha256,
                offset: patch.offset,
                original: patch.original.clone(),
                replacement: patch.replacement.clone(),
                reviewed_len: Some(reviewed_len),
                file_identity: None,
            });
        }
    }
    Ok(records)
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
    validate_patch_batch(patches)?;
    for (pak_rel, group) in group_patches(patches) {
        let reviewed_len = consistent_patch_proof(&group)?;
        let first = group[0];
        let path = super::join_relative(view_root_dir, pak_rel)?;
        let meta = fs::symlink_metadata(&path).map_err(|_| WireError::new(Code::Io))?;
        if !meta.file_type().is_file() {
            return Err(WireError::new(Code::Io));
        }
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|_| WireError::new(Code::Io))?;
        inspect_patch_prefix(
            &mut file,
            meta.len(),
            &group,
            reviewed_len,
            first.expected_sha256,
        )?;
        for patch in &group {
            let current = marduk_platform::effects::read_file_range(
                &mut file,
                patch.offset,
                patch.original.len(),
            )
            .map_err(root_error)?;
            if current == patch.replacement {
                continue;
            }
            match binary_patch::restore_bytes(&current, &patch.original, &patch.replacement) {
                Ok(_) => marduk_platform::effects::write_file_range_sync(
                    &mut file,
                    patch.offset,
                    &patch.replacement,
                )
                .map_err(root_error)?,
                Err(_) => return Err(conflict()),
            }
        }
        let key = format!("root/{pak_rel}").into_bytes();
        if let Some(entry) = manifest.iter_mut().find(|entry| entry.path == key) {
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

fn read_prefix_for_records(
    file: &mut File,
    file_len: u64,
    reviewed_len: Option<u64>,
) -> Result<Vec<u8>, WireError> {
    match reviewed_len {
        Some(len) => {
            let len = usize::try_from(len).map_err(|_| conflict())?;
            marduk_platform::effects::read_file_range(file, 0, len).map_err(root_error)
        }
        None => read_header_and_table(file, file_len).map_err(|_| WireError::new(Code::Io)),
    }
}

/// Whether a legacy record's header/table declares more bytes than the file has.
///
/// A shorter file is `Retain`: it may be an interrupted update or a truncation
/// that still holds a patched slot. Its mirror entry stays as repair evidence.
fn legacy_prefix_is_short(file_len: u64, prefix: &[u8]) -> bool {
    if file_len < PAK_HEADER_SIZE as u64 || prefix.len() < PAK_HEADER_SIZE {
        return true;
    }
    parse_pak_header(&prefix[..PAK_HEADER_SIZE]).is_ok_and(|header| {
        (header.entry_count as usize)
            .checked_mul(header.version.entry_size())
            .and_then(|table_size| u64::try_from(PAK_HEADER_SIZE + table_size).ok())
            .is_some_and(|table_end| file_len < table_end)
    })
}

/// Substitute the recorded originals for every recorded range to reconstruct
/// the reviewed build candidate.
///
/// Returns `(needs_write, unrecognized)`. A range that is neither the original
/// nor the replacement still contributes its recorded original to the candidate
/// so a same-build damaged slot can be distinguished from a different build by
/// the reviewed digest. The caller must retain the record when `unrecognized`
/// is true, even if the reconstructed candidate matches.
fn normalize_records_in_prefix(prefix: &mut [u8], group: &[&BinaryPatchRecord]) -> (bool, bool) {
    let mut needs_write = false;
    let mut unrecognized = false;
    for record in group {
        let start = match usize::try_from(record.offset) {
            Ok(start) => start,
            Err(_) => {
                unrecognized = true;
                continue;
            }
        };
        let Some(end) = start.checked_add(record.original.len()) else {
            unrecognized = true;
            continue;
        };
        let Some(range) = prefix.get_mut(start..end) else {
            unrecognized = true;
            continue;
        };
        match binary_patch::restore_bytes(range, &record.original, &record.replacement) {
            Ok(true) => {
                range.copy_from_slice(&record.original);
                needs_write = true;
            }
            Ok(false) => {}
            Err(_) => {
                // A different build also needs a complete candidate; the
                // digest then decides whether the slot is damaged or updated.
                range.copy_from_slice(&record.original);
                unrecognized = true;
            }
        }
    }
    (needs_write, unrecognized)
}

enum PakRestoreOutcome {
    /// The archive is already original, or the recorded edits were applied.
    Settled(usize),
    /// The archive is absent, or a proven different build. The journal route
    /// retires such records; the manifest route keeps the entry only when it
    /// cannot prove settlement.
    Unproven,
    /// The live archive is shorter than what the record reviewed. Never write
    /// old bytes; retire the journal rows but keep the engine mirror entry as
    /// the durable repair source.
    Retain,
}

/// The settled count plus the journal records whose mirror entries must survive.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct RestoredScope {
    pub restored: usize,
    pub retained: Vec<BinaryPatchRecord>,
}

fn restore_one_pak(
    binding: &InstallationBinding,
    pak_rel: &str,
    group: &[&BinaryPatchRecord],
) -> Result<PakRestoreOutcome, WireError> {
    let relative = RelativePath::parse(pak_rel).map_err(|_| WireError::new(Code::InvalidPath))?;
    let Some(target) = resolve_patch_target(binding, &relative)? else {
        return Ok(PakRestoreOutcome::Unproven);
    };
    let Some((mut file, identity, file_len)) = open_patch_file(&target, false)? else {
        return Ok(PakRestoreOutcome::Unproven);
    };

    let first = group.first().ok_or_else(conflict)?;
    let reviewed_len = first.reviewed_len;
    if group.iter().any(|record| {
        record.reviewed_len != reviewed_len || record.expected_sha256 != first.expected_sha256
    }) {
        return Err(conflict());
    }

    if reviewed_len.is_some_and(|len| file_len < len) {
        return Ok(PakRestoreOutcome::Retain);
    }
    let mut prefix = read_prefix_for_records(&mut file, file_len, reviewed_len)?;
    if reviewed_len.is_none() && legacy_prefix_is_short(file_len, &prefix) {
        return Ok(PakRestoreOutcome::Retain);
    }
    let (needs_write, unrecognized) = normalize_records_in_prefix(&mut prefix, group);
    let build_known = first.expected_sha256 != [0u8; 32];
    let build_matches = !build_known || Sha256::digest(&prefix).as_slice() == first.expected_sha256;
    if !build_matches {
        // The reviewed prefix proves another build. Keep its bytes and settle
        // without writing old bytes into the new build.
        return Ok(PakRestoreOutcome::Unproven);
    }
    if unrecognized {
        // The build matches but a slot is neither old nor new. Preserve the
        // originals instead of treating the damaged file as restored.
        return Err(conflict());
    }
    if !needs_write {
        return Ok(PakRestoreOutcome::Settled(0));
    }

    let Some((mut writable, live_identity, live_len)) = open_patch_file(&target, true)? else {
        return Err(WireError::new(Code::Io));
    };
    if live_identity != identity {
        // The read-only object and the writable object are not the same file.
        return Err(WireError::new(Code::TargetUnavailable));
    }
    let mut live_prefix = read_prefix_for_records(&mut writable, live_len, reviewed_len)?;
    let (_, live_unrecognized) = normalize_records_in_prefix(&mut live_prefix, group);
    if live_unrecognized
        || (build_known && Sha256::digest(&live_prefix).as_slice() != first.expected_sha256)
    {
        // The file changed between the read-only pass and the writable open.
        // Do not write; retain the recorded originals.
        return Err(conflict());
    }

    let mut restored = 0usize;
    for record in group {
        let current = marduk_platform::effects::read_file_range(
            &mut writable,
            record.offset,
            record.original.len(),
        )
        .map_err(root_error)?;
        match binary_patch::restore_bytes(&current, &record.original, &record.replacement) {
            Ok(true) => {
                marduk_platform::effects::write_file_range_sync(
                    &mut writable,
                    record.offset,
                    &record.original,
                )
                .map_err(root_error)?;
                restored += 1;
            }
            Ok(false) => {}
            Err(_) => return Err(conflict()),
        }
    }
    Ok(PakRestoreOutcome::Settled(restored))
}

fn remove_manifest_entries(
    manifest_path: &Path,
    records: &[BinaryPatchRecord],
) -> Result<(), WireError> {
    if records.is_empty() || !manifest_path.exists() {
        return Ok(());
    }
    let mut manifest = read_manifest(manifest_path)?;
    for record in records {
        if let Some(offsets) = manifest.paks.get_mut(&record.pak_rel) {
            offsets.remove(&record.offset.to_string());
            if offsets.is_empty() {
                manifest.paks.remove(&record.pak_rel);
                manifest.builds.remove(&record.pak_rel);
            }
        }
    }
    write_atomic_manifest(manifest_path, &manifest)
}

/// Restore and retire the journaled byte edits for one scope.
///
/// This is the format-independent seam: it uses only the checked GameRoot
/// handles and the recorded proof, and it never reads or writes an engine
/// repair record. The engine adapter cleans its own mirror after this returns.
pub(crate) fn restore_binary_patches(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    scope: BinaryPatchScope,
    scope_id: u64,
) -> Result<usize, WireError> {
    let outcome = restore_scope_unfinalized(journal, binding, scope, scope_id)?;
    if !outcome.retained.is_empty() {
        // A generic route has no engine mirror to keep the originals. Refuse
        // settlement and leave the journal rows for a retry.
        return Err(WireError::new(Code::RecoveryConflict));
    }
    journal
        .clear_binary_patches(scope, scope_id)
        .map_err(deploy_error)?;
    Ok(outcome.restored)
}

fn restore_scope_unfinalized(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    scope: BinaryPatchScope,
    scope_id: u64,
) -> Result<RestoredScope, WireError> {
    let records = journal
        .binary_patches_for(scope, scope_id)
        .map_err(deploy_error)?;
    if records.is_empty() {
        return Ok(RestoredScope {
            restored: 0,
            retained: Vec::new(),
        });
    }
    let mut grouped: BTreeMap<&str, Vec<&BinaryPatchRecord>> = BTreeMap::new();
    for record in &records {
        grouped
            .entry(record.pak_rel.as_str())
            .or_default()
            .push(record);
    }

    let mut restored = 0usize;
    let mut retained = Vec::new();
    let mut failure = None;
    for (pak_rel, group) in grouped {
        match restore_one_pak(binding, pak_rel, &group) {
            Ok(PakRestoreOutcome::Settled(count)) => restored += count,
            Ok(PakRestoreOutcome::Unproven) => {}
            Ok(PakRestoreOutcome::Retain) => {
                retained.extend(group.iter().map(|record| (*record).clone()));
            }
            Err(error) => {
                if failure.is_none() {
                    failure = Some(error);
                }
            }
        }
    }
    if let Some(error) = failure {
        // Keep both receipts: the originals are still the only rollback source.
        return Err(error);
    }
    Ok(RestoredScope { restored, retained })
}

fn ensure_mirror_entries(
    manifest_path: &Path,
    records: &[BinaryPatchRecord],
) -> Result<(), WireError> {
    if records.is_empty() {
        return Ok(());
    }
    let mut manifest = read_manifest(manifest_path)?;
    for record in records {
        manifest
            .paks
            .entry(record.pak_rel.clone())
            .or_default()
            .entry(record.offset.to_string())
            .or_insert_with(|| hex(&record.original));
        if let Some(reviewed_len) = record.reviewed_len
            && record.expected_sha256 != [0u8; 32]
        {
            manifest.builds.entry(record.pak_rel.clone()).or_insert(
                PakBuildEvidence {
                    reviewed_len,
                    sha256: hex(&record.expected_sha256),
                },
            );
        }
    }
    write_atomic_manifest(manifest_path, &manifest)
}

/// Restore one archive-edit scope through the engine mirror only where the
/// title declares the repair capability.
pub(crate) fn restore_archive_scope(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    installation_id: u64,
    scope: BinaryPatchScope,
    scope_id: u64,
    re_pak: bool,
) -> Result<usize, WireError> {
    if re_pak {
        restore_re_pak_patches(journal, binding, installation_id, scope, scope_id)
    } else {
        restore_binary_patches(journal, binding, scope, scope_id)
    }
}

/// RE Engine wrapper: settle the journal and then remove the engine's repair
/// mirror. The mirror format is not part of the shared effect seam.
pub(crate) fn restore_re_pak_patches(
    journal: &mut OperationJournal,
    binding: &InstallationBinding,
    installation_id: u64,
    scope: BinaryPatchScope,
    scope_id: u64,
) -> Result<usize, WireError> {
    let records = journal
        .binary_patches_for(scope, scope_id)
        .map_err(deploy_error)?;
    if records.is_empty() {
        // The mirror has no scope identity. Only a Deploy scope with no other
        // owner may run the manifest route; a Launch cleanup must never settle
        // another scope's live entries.
        if scope == BinaryPatchScope::Launch {
            return Ok(0);
        }
        if journal
            .archive_scope_present_for_installation(installation_id, scope, scope_id)
            .map_err(deploy_error)?
        {
            return Ok(0);
        }
        return restore_from_pak_manifest(binding);
    }
    let outcome = restore_scope_unfinalized(journal, binding, scope, scope_id)?;
    let manifest_path = pak_manifest_path(binding)?;
    ensure_mirror_entries(&manifest_path, &outcome.retained)?;
    journal
        .clear_binary_patches(scope, scope_id)
        .map_err(deploy_error)?;
    let retained: BTreeSet<(&str, u64)> = outcome
        .retained
        .iter()
        .map(|record| (record.pak_rel.as_str(), record.offset))
        .collect();
    let removable: Vec<BinaryPatchRecord> = records
        .into_iter()
        .filter(|record| !retained.contains(&(record.pak_rel.as_str(), record.offset)))
        .collect();
    remove_manifest_entries(&manifest_path, &removable)?;
    Ok(outcome.restored)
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

fn decode_sha256_hex(text: &str) -> Result<[u8; 32], WireError> {
    if text.len() != 64 || !text.is_ascii() {
        return Err(WireError::new(Code::InvalidRequest));
    }
    let mut out = [0u8; 32];
    for (index, chunk) in text.as_bytes().chunks(2).enumerate() {
        let pair = std::str::from_utf8(chunk).map_err(|_| WireError::new(Code::InvalidRequest))?;
        out[index] =
            u8::from_str_radix(pair, 16).map_err(|_| WireError::new(Code::InvalidRequest))?;
    }
    Ok(out)
}

/// Repair entries in the engine's `<game_root>/.mm_pak_restore.json` record.
///
/// Entries absent from a verified parent, entries whose reviewed build cannot
/// be proven, and entries whose recorded slots are not old/new bytes stay in
/// the record. Healed or already-clean entries are removed. The operation uses
/// the same checked GameRoot handle and bounded-prefix proof as the journal
/// route; a read-only already-original archive is settled without write access.
pub(crate) fn restore_from_pak_manifest(binding: &InstallationBinding) -> Result<usize, WireError> {
    let manifest_path = pak_manifest_path(binding)?;
    if !manifest_path.exists() {
        return Ok(0);
    }
    let manifest = read_manifest(&manifest_path)?;
    let mut records = Vec::new();
    for (pak_rel, offsets) in &manifest.paks {
        let pak_rel = RelativePath::parse(pak_rel)
            .map_err(|_| WireError::new(Code::InvalidPath))?
            .as_str()
            .to_owned();
        let evidence = manifest.builds.get(&pak_rel);
        let expected_sha256 = evidence
            .map(|evidence| decode_sha256_hex(&evidence.sha256))
            .transpose()?
            .unwrap_or([0u8; 32]);
        for (offset_str, hex_original) in offsets {
            let offset: u64 = offset_str
                .parse()
                .map_err(|_| WireError::new(Code::InvalidRequest))?;
            let original = decode_hex_bytes(hex_original)?;
            records.push(BinaryPatchRecord {
                pak_rel: pak_rel.clone(),
                expected_sha256,
                offset,
                original,
                replacement: vec![0u8; 8],
                reviewed_len: evidence.map(|evidence| evidence.reviewed_len),
                file_identity: None,
            });
        }
    }

    let mut grouped: BTreeMap<&str, Vec<&BinaryPatchRecord>> = BTreeMap::new();
    for record in &records {
        grouped
            .entry(record.pak_rel.as_str())
            .or_default()
            .push(record);
    }
    let mut restored = 0usize;
    let mut resolved: Vec<BinaryPatchRecord> = Vec::new();
    let mut failure = None;
    for (pak_rel, group) in grouped {
        match restore_one_pak(binding, pak_rel, &group) {
            Ok(PakRestoreOutcome::Settled(count)) => {
                restored += count;
                resolved.extend(group.iter().map(|record| (*record).clone()));
            }
            // Missing, different-build and short entries stay for repair.
            Ok(PakRestoreOutcome::Unproven | PakRestoreOutcome::Retain) => {}
            Err(error) => {
                if failure.is_none() {
                    failure = Some(error);
                }
            }
        }
    }
    remove_manifest_entries(&manifest_path, &resolved)?;
    if let Some(error) = failure {
        return Err(error);
    }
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


    #[cfg(target_os = "linux")]
    fn legacy_record(pak: &[u8], path: &str) -> BinaryPatchRecord {
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        BinaryPatchRecord {
            pak_rel: path.to_owned(),
            expected_sha256: Sha256::digest(pak).into(),
            offset: hash_start as u64,
            original: pak[hash_start..hash_start + 8].to_vec(),
            replacement: vec![0u8; 8],
            reviewed_len: None,
            file_identity: None,
        }
    }

    #[cfg(target_os = "linux")]
    fn bind_test_game(root: &Path) -> InstallationBinding {
        use marduk_core::root_identity::{GameLayout, MarkerGroup};

        const MARKERS: &[&str] = &["fixture.marker"];
        const GROUPS: &[MarkerGroup] = &[MarkerGroup::install(MARKERS)];
        fs::create_dir_all(root.join("Data")).unwrap();
        fs::write(root.join("fixture.marker"), b"inert").unwrap();
        let layout = GameLayout::nested("Data", GROUPS);
        marduk_platform::bind_installation(root, &layout).unwrap()
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_journal_row_settles_an_already_original_read_only_pak() {
        use std::os::unix::fs::PermissionsExt;

        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        let pak_bytes = make_pak((0x1122_3344, 0x5566_7788));
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("re_chunk_000.pak"), &pak_bytes).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[legacy_record(&pak_bytes, "re_chunk_000.pak")],
            )
            .unwrap();
        fs::set_permissions(
            game.join("re_chunk_000.pak"),
            fs::Permissions::from_mode(0o444),
        )
        .unwrap();

        let restored =
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9).unwrap();
        assert_eq!(restored, 0);
        assert_eq!(fs::read(game.join("re_chunk_000.pak")).unwrap(), pak_bytes);
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );
        assert!(!game.join(PAK_MANIFEST_FILE).exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_journal_row_keeps_a_steam_updated_pak_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        let original = make_pak_with_hashes(&[
            (0x1122_3344, 0x5566_7788),
            (0x99AA_BBCC, 0xDDEE_FF00),
        ]);
        fs::create_dir_all(&game).unwrap();
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &original).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[legacy_record(&original, "re_chunk_000.pak")],
            )
            .unwrap();

        let updated = make_pak_with_hashes(&[
            (0x0123_4567, 0x89AB_CDEF),
            (0xFEDC_BA98, 0x7654_3210),
        ]);
        fs::write(&pak, &updated).unwrap();
        let restored =
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9).unwrap();
        assert_eq!(restored, 0);
        assert_eq!(fs::read(&pak).unwrap(), updated);
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );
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
            reviewed_len: pak_bytes.len(),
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

    fn make_pak_with_hashes(hashes: &[(u32, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&PAK_MAGIC.to_le_bytes());
        out.push(4);
        out.push(0);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(hashes.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for &(hash_low, hash_high) in hashes {
            let mut entry = vec![0u8; ENTRY_SIZE_V4];
            entry[HASH_OFFSET_V4..HASH_OFFSET_V4 + 4]
                .copy_from_slice(&hash_low.to_le_bytes());
            entry[HASH_OFFSET_V4 + 4..HASH_OFFSET_V4 + 8]
                .copy_from_slice(&hash_high.to_le_bytes());
            out.extend_from_slice(&entry);
        }
        out
    }

    #[cfg(target_os = "linux")]
    fn pak_identity(binding: &InstallationBinding, pak_rel: &str) -> RootIdentity {
        let relative = RelativePath::parse(pak_rel).unwrap();
        let target = marduk_platform::resolve_game_parent(binding, &relative).unwrap();
        let file = marduk_platform::effects::open_checked_leaf(&target, false).unwrap();
        marduk_platform::effects::checked_file_identity(&file).unwrap()
    }

    #[cfg(target_os = "linux")]
    fn evidence_record(
        pak: &[u8],
        identity: RootIdentity,
        pak_rel: &str,
    ) -> BinaryPatchRecord {
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        BinaryPatchRecord {
            pak_rel: pak_rel.to_owned(),
            expected_sha256: Sha256::digest(pak).into(),
            offset: hash_start as u64,
            original: pak[hash_start..hash_start + 8].to_vec(),
            replacement: vec![0u8; 8],
            reviewed_len: Some(pak.len() as u64),
            file_identity: Some(identity),
        }
    }

    #[cfg(target_os = "linux")]
    fn write_manifest(
        game: &Path,
        pak_rel: &str,
        pak: &[u8],
        offset: usize,
        hash: &[u8],
        with_build: bool,
    ) {
        let mut paks = serde_json::Map::new();
        paks.insert(
            pak_rel.to_owned(),
            serde_json::json!({ offset.to_string(): hex(hash) }),
        );
        let mut manifest = serde_json::json!({ "paks": paks });
        if with_build {
            manifest["builds"] = serde_json::json!({
                pak_rel: {
                    "reviewed_len": pak.len(),
                    "sha256": hex(&Sha256::digest(pak)),
                }
            });
        }
        fs::write(
            game.join(PAK_MANIFEST_FILE),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reviewed_evidence_recognizes_a_partial_write_and_reconstructs_the_original() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        let original = make_pak((0x1122_3344, 0x5566_7788));
        fs::create_dir_all(&game).unwrap();
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &original).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[evidence_record(
                    &original,
                    pak_identity(&binding, "re_chunk_000.pak"),
                    "re_chunk_000.pak",
                )],
            )
            .unwrap();

        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        let mut partial = original.clone();
        partial[hash_start..hash_start + 2].fill(0);
        fs::write(&pak, &partial).unwrap();

        let restored =
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9).unwrap();
        assert_eq!(restored, 1);
        assert_eq!(fs::read(&pak).unwrap(), original);
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reviewed_evidence_retains_originals_for_an_unrecognized_changed_slot() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        let original = make_pak((0x1122_3344, 0x5566_7788));
        fs::create_dir_all(&game).unwrap();
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &original).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[evidence_record(
                    &original,
                    pak_identity(&binding, "re_chunk_000.pak"),
                    "re_chunk_000.pak",
                )],
            )
            .unwrap();

        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        let mut damaged = original.clone();
        damaged[hash_start] = 0xAA;
        damaged[hash_start + 1] = 0xBB;
        fs::write(&pak, &damaged).unwrap();

        assert_eq!(
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9),
            Err(WireError::new(Code::RecoveryConflict))
        );
        assert_eq!(fs::read(&pak).unwrap(), damaged);
        assert_eq!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .len(),
            1
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reviewed_evidence_heals_a_same_content_new_identity_archive() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        let original = make_pak((0x1122_3344, 0x5566_7788));
        fs::create_dir_all(&game).unwrap();
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &original).unwrap();
        let binding = bind_test_game(&game);
        let old_identity = pak_identity(&binding, "re_chunk_000.pak");
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[evidence_record(&original, old_identity.clone(), "re_chunk_000.pak")],
            )
            .unwrap();

        let mut patched = original.clone();
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        patched[hash_start..hash_start + 8].fill(0);
        let replacement = game.join("replacement.tmp");
        fs::write(&replacement, &patched).unwrap();
        fs::remove_file(&pak).unwrap();
        fs::rename(&replacement, &pak).unwrap();
        assert_ne!(pak_identity(&binding, "re_chunk_000.pak"), old_identity);

        let restored =
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9).unwrap();
        assert_eq!(restored, 1);
        assert_eq!(fs::read(&pak).unwrap(), original);
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mirror_precedes_bytes_and_an_empty_scope_settles_the_mirror() {
        use std::os::unix::fs::PermissionsExt;

        if unsafe { libc::geteuid() } == 0 {
            eprintln!("skip: root can bypass archive mode bits");
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        let pak_bytes = make_pak((0x1122_3344, 0x5566_7788));
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &pak_bytes).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        let offset = (PAK_HEADER_SIZE + HASH_OFFSET_V4) as u64;
        let patch = BinaryPatch {
            path: RelativePath::parse("re_chunk_000.pak").unwrap(),
            expected_sha256: Sha256::digest(&pak_bytes).into(),
            reviewed_len: pak_bytes.len(),
            offset,
            original: pak_bytes[offset as usize..offset as usize + 8].to_vec(),
            replacement: vec![0u8; 8],
        };
        fs::set_permissions(&pak, fs::Permissions::from_mode(0o444)).unwrap();

        // The writable open is refused, but the repair mirror already exists.
        assert_eq!(
            apply_re_pak_patches(
                &mut journal,
                &binding,
                BinaryPatchScope::Deploy,
                9,
                &[patch],
            ),
            Err(WireError::new(Code::Io))
        );
        let mirror: serde_json::Value =
            serde_json::from_slice(&fs::read(game.join(PAK_MANIFEST_FILE)).unwrap()).unwrap();
        assert_eq!(
            mirror["paks"]["re_chunk_000.pak"][offset.to_string()],
            hex(&pak_bytes[offset as usize..offset as usize + 8])
        );
        assert_eq!(fs::read(&pak).unwrap(), pak_bytes);

        // A cut before the journal row leaves no scope rows; the manifest
        // route still settles an already-original archive and removes it.
        assert_eq!(
            restore_re_pak_patches(&mut journal, &binding, 1, BinaryPatchScope::Deploy, 9),
            Ok(0)
        );
        assert!(!game.join(PAK_MANIFEST_FILE).exists());
        assert_eq!(fs::read(&pak).unwrap(), pak_bytes);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generic_short_reviewed_prefix_keeps_rows_and_settles_after_length_restored() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        let original = make_pak((0x1122_3344, 0x5566_7788));
        let mut patched = original.clone();
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        patched[hash_start..hash_start + 8].fill(0);
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &patched[..hash_start + 8]).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[BinaryPatchRecord {
                    pak_rel: "re_chunk_000.pak".into(),
                    expected_sha256: Sha256::digest(&original).into(),
                    offset: hash_start as u64,
                    original: original[hash_start..hash_start + 8].to_vec(),
                    replacement: vec![0; 8],
                    reviewed_len: Some(original.len() as u64),
                    file_identity: None,
                }],
            )
            .unwrap();

        assert_eq!(
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9)
                .unwrap_err()
                .code,
            Code::RecoveryConflict
        );
        assert_eq!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .len(),
            1
        );

        fs::write(&pak, &patched).unwrap();
        assert_eq!(
            restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9).unwrap(),
            1
        );
        assert_eq!(fs::read(&pak).unwrap(), original);
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_short_re_wrapper_writes_the_mirror_and_later_heals() {
        let temp = tempfile::tempdir().unwrap();
        let app = temp.path().join("app");
        fs::create_dir(&app).unwrap();
        let game = temp.path().join("game");
        fs::create_dir_all(&game).unwrap();
        let original = make_pak((0x1122_3344, 0x5566_7788));
        let mut short = original[..PAK_HEADER_SIZE + ENTRY_SIZE_V4].to_vec();
        short[8..12].copy_from_slice(&5u32.to_le_bytes());
        let pak = game.join("re_chunk_000.pak");
        fs::write(&pak, &short).unwrap();
        let binding = bind_test_game(&game);
        let mut journal = OperationJournal::open(&app).unwrap();
        journal
            .record_binary_patches(
                BinaryPatchScope::Deploy,
                9,
                &[legacy_record(&original, "re_chunk_000.pak")],
            )
            .unwrap();

        assert_eq!(
            restore_re_pak_patches(&mut journal, &binding, 1, BinaryPatchScope::Deploy, 9),
            Ok(0)
        );
        let mirror: serde_json::Value =
            serde_json::from_slice(&fs::read(game.join(PAK_MANIFEST_FILE)).unwrap()).unwrap();
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        assert!(
            mirror["paks"]["re_chunk_000.pak"][hash_start.to_string()].is_string(),
            "the wrapper writes the missing mirror entry: {mirror}"
        );
        assert!(
            journal
                .binary_patches_for(BinaryPatchScope::Deploy, 9)
                .unwrap()
                .is_empty()
        );

        let mut patched = original.clone();
        patched[hash_start..hash_start + 8].fill(0);
        fs::write(&pak, &patched).unwrap();
        assert_eq!(restore_from_pak_manifest(&binding).unwrap(), 1);
        assert_eq!(fs::read(&pak).unwrap(), original);
        assert!(!game.join(PAK_MANIFEST_FILE).exists());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn legacy_short_header_or_table_skips_and_keeps_the_mirror_evidence() {
        for (label, bytes) in [
            ("short header", b"short".to_vec()),
            (
                "table larger than the file",
                {
                    let mut pak = make_pak((1, 2));
                    pak[8..12].copy_from_slice(&5u32.to_le_bytes());
                    pak
                },
            ),
        ] {
            let temp = tempfile::tempdir().unwrap();
            let app = temp.path().join("app");
            fs::create_dir(&app).unwrap();
            let game = temp.path().join("game");
            fs::create_dir_all(&game).unwrap();
            let pak = game.join("re_chunk_000.pak");
            fs::write(&pak, &bytes).unwrap();
            let binding = bind_test_game(&game);
            let mut journal = OperationJournal::open(&app).unwrap();
            journal
                .record_binary_patches(
                    BinaryPatchScope::Deploy,
                    9,
                    &[BinaryPatchRecord {
                        pak_rel: "re_chunk_000.pak".into(),
                        expected_sha256: [0; 32],
                        offset: 0,
                        original: vec![1, 2, 3, 4, 5, 6, 7, 8],
                        replacement: vec![0; 8],
                        reviewed_len: None,
                        file_identity: None,
                    }],
                )
                .unwrap();

            assert_eq!(
                restore_binary_patches(&mut journal, &binding, BinaryPatchScope::Deploy, 9)
                    .unwrap_err()
                    .code,
                Code::RecoveryConflict,
                "{label}"
            );
            assert_eq!(fs::read(&pak).unwrap(), bytes, "{label}");
            assert_eq!(
                journal
                    .binary_patches_for(BinaryPatchScope::Deploy, 9)
                    .unwrap()
                    .len(),
                1,
                "{label}: generic route keeps rows without a mirror"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn manifest_build_evidence_heals_a_matching_build_and_keeps_a_different_one() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("game");
        let original = make_pak((0x1122_3344, 0x5566_7788));
        fs::create_dir_all(&game).unwrap();
        let pak = game.join("re_chunk_000.pak");
        let binding = bind_test_game(&game);
        let hash_start = PAK_HEADER_SIZE + HASH_OFFSET_V4;
        let hash = &original[hash_start..hash_start + 8];

        let mut patched = original.clone();
        patched[hash_start..hash_start + 8].fill(0);
        fs::write(&pak, &patched).unwrap();
        write_manifest(&game, "re_chunk_000.pak", &original, hash_start, hash, true);
        assert_eq!(restore_from_pak_manifest(&binding).unwrap(), 1);
        assert_eq!(fs::read(&pak).unwrap(), original);
        assert!(!game.join(PAK_MANIFEST_FILE).exists());

        let changed = make_pak_with_hashes(&[(1, 2), (3, 4)]);
        fs::write(&pak, &changed).unwrap();
        write_manifest(&game, "re_chunk_000.pak", &original, hash_start, hash, true);
        assert_eq!(restore_from_pak_manifest(&binding).unwrap(), 0);
        assert_eq!(fs::read(&pak).unwrap(), changed);
        let mirror: serde_json::Value =
            serde_json::from_slice(&fs::read(game.join(PAK_MANIFEST_FILE)).unwrap()).unwrap();
        assert!(
            mirror["paks"]["re_chunk_000.pak"]
                [hash_start.to_string()]
                .is_string(),
            "an unproven build keeps its repair entry: {mirror}"
        );
    }
}
