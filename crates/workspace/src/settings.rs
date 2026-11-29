//! Settings sources, plugin rows and the reviewed settings seal.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use marduk_core::deployment::{SettingsFile, SettingsInputs, SettingsRoots};
use marduk_core::ids::{MemberId, ModId, ProfileId};
use marduk_core::profile_groups::{GroupSpec, compose_group};
use marduk_core::resolve::ResolvedFiles;
use marduk_core::targets::{RelativePath, RootRole};
use marduk_core::{profiles::ProfileSnapshot, resolve::ResolvedInputs};
use marduk_games::skyrim_se;
use marduk_games::skyrim_se::bethesda::{
    InspectedPlugin, OrderError, OrderRule, PluginSource, propose_order,
};
use marduk_games::{PluginCapability, Title};
use marduk_storage::operation_journal::{FileEdit, SelectedInstallation};
use marduk_storage::profile_groups::{
    GroupAdoption, GroupAdoptionSource, GroupSettingsFiles, group_output_path,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::profiles::group_error;
use super::{
    Code, Detail, PluginEntry, PluginEntryArgs, PluginLive, PluginView, ReasonDto, WireError,
    Workspace, decimal, deploy_error, edit_error, game, hex, import_error, ini_files, io_error,
    label, root_error,
};

/// The exact reviewed bytes behind one settings seal. The same values are read
/// once to build the payload and to compute the seal, so Preview and Apply can
/// never attest different bytes for the same payload.
struct SettingsSources {
    loadorder: Vec<u8>,
    ccc: Option<Vec<u8>>,
    ini: Vec<(&'static str, Option<Vec<u8>>)>,
}

/// Upper bound on the TES4 record body read from a managed plugin.
///
/// Managed plugin facts are the header flags and `MAST` subrecords. A declared
/// body above this bound is refused instead of read.
pub(crate) const MAX_PLUGIN_RECORD_BYTES: u64 = 16 * 1024 * 1024;

/// One explicit local precedence rule supplied by the caller: `before` loads
/// above `after`. No rule corpus, network or external executable is consulted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SortRule {
    pub before: String,
    pub after: String,
}

/// A proposal defect that blocks publication. Sorting reports it instead of
/// repairing the sequence by enabling or inventing a plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum SortDiagnostic {
    MissingMaster { plugin: String, master: String },
    Cycle { plugins: Vec<String> },
}

/// One proposed profile row. It carries the stored enablement unchanged so an
/// explicit Off row and an ineligible pinned row survive a sort.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortRow {
    pub name: String,
    pub enabled: bool,
}

/// A replacement for a game-declared profile INI.
#[derive(Clone, Debug)]
pub struct GroupIniEdit {
    pub name: RelativePath,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug)]
pub enum GroupSettingsChange {
    Edit {
        loadorder: Option<Vec<SortRow>>,
        inis: Vec<GroupIniEdit>,
    },
    /// Look for member INIs and review the individually nominated local outputs.
    Rebuild { outputs: Vec<GroupAdoptionSource> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupAdoptionDecision {
    Copy(GroupAdoption),
    DisableIni(RelativePath),
}

#[derive(Clone, Debug)]
pub struct GroupSettingsPreview {
    pub plan_id: String,
    /// Competing sources can name the same target; Apply chooses a reviewed one.
    pub proposed: Vec<GroupAdoption>,
}

pub(super) enum ReviewedGroupSettings {
    Edit(Vec<FileEdit>),
    Rebuild {
        candidates: Vec<(GroupAdoption, [u8; 32])>,
        ini_files: &'static [&'static str],
    },
}

impl ReviewedGroupSettings {
    pub(super) fn proposed(&self) -> Vec<GroupAdoption> {
        match self {
            Self::Edit(_) => Vec::new(),
            Self::Rebuild { candidates, .. } => {
                candidates.iter().map(|(item, _)| item.clone()).collect()
            }
        }
    }
}

impl Workspace {
    pub(super) fn group_loadorder_seed(
        &mut self,
        selected: &SelectedInstallation,
        members: &[u64],
    ) -> Result<Vec<u8>, WireError> {
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let implicit: BTreeSet<_> = skyrim_se::implicit_plugins(&ccc)
            .map_err(plugin_error)?
            .into_iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();
        let mut merged: Vec<skyrim_se::LoadOrderEntry> = Vec::new();
        let mut positions: BTreeMap<String, usize> = BTreeMap::new();
        let mut unlisted = Vec::new();
        let mut unlisted_names = BTreeSet::new();
        for &member in members {
            let profile = ProfileId::new(member);
            let (named, inputs, resolved) = self.resolve_profile_files(profile)?;
            let bytes = self.catalog.read_loadorder(member).map_err(import_error)?;
            let order = skyrim_se::parse_loadorder(&bytes).map_err(plugin_error)?;
            let managed = self.managed_plugins(&named.snapshot, &inputs, &resolved)?;
            let mut eligible: BTreeSet<_> = managed
                .iter()
                .map(|row| row.name.to_ascii_lowercase())
                .filter(|key| !implicit.contains(key))
                .collect();
            for row in order {
                let key = row.name.to_ascii_lowercase();
                if !eligible.remove(&key) {
                    continue;
                }
                if let Some(&index) = positions.get(&key) {
                    merged[index].enabled |= row.enabled;
                } else {
                    positions.insert(key, merged.len());
                    merged.push(row);
                }
            }
            for plugin in managed {
                let key = plugin.name.to_ascii_lowercase();
                if eligible.contains(&key) && unlisted_names.insert(key) {
                    unlisted.push(plugin.name);
                }
            }
        }

        let spec = GroupSpec {
            group: ProfileId::new(0),
            members: members.iter().copied().map(ProfileId::new).collect(),
            exclusions: Vec::new(),
        };
        let invalid = || WireError::new(Code::InvalidRequest);
        let (sources, _) = self
            .group_sources(selected.id, &spec.members)
            .map_err(|_| invalid())?;
        let group = compose_group(&spec, &sources).map_err(group_error)?;
        let mods: BTreeMap<_, _> = group
            .entries
            .into_iter()
            .map(|row| (row.owner, row.mod_id))
            .collect();
        let winners: BTreeMap<_, _> = group
            .winners
            .into_iter()
            .filter_map(|winner| {
                let target = winner.target;
                let name = target.relative.as_str();
                if target.root != RootRole::Data || name.contains('/') || !is_plugin_name(name) {
                    return None;
                }
                Some((name.to_ascii_lowercase(), (winner.owner, target.relative)))
            })
            .collect();

        let mut winner_plugins = Vec::new();
        for name in unlisted {
            let key = name.to_ascii_lowercase();
            // An unlisted contribution defaults on without moving an authored row.
            if let Some(&index) = positions.get(&key) {
                merged[index].enabled = true;
                continue;
            }
            let (owner, relative) = winners.get(&key).ok_or_else(invalid)?;
            let mod_id = mods.get(owner).ok_or_else(invalid)?;
            winner_plugins.push(skyrim_se::ManagedPlugin {
                name,
                facts: self.mod_plugin_facts(*mod_id, relative)?,
            });
        }
        merged.extend(
            skyrim_se::effective_plugins(&[], &winner_plugins, &[])
                .into_iter()
                .map(|plugin| skyrim_se::LoadOrderEntry {
                    name: plugin.name,
                    enabled: plugin.enabled,
                }),
        );
        checked_group_loadorder(&merged).map_err(|_| WireError::new(Code::InvalidOrder))
    }

    pub(super) fn review_group_settings(
        &mut self,
        members: &[u64],
        ini_files: &'static [&'static str],
        files: &GroupSettingsFiles,
        change: GroupSettingsChange,
    ) -> Result<ReviewedGroupSettings, WireError> {
        let invalid = || WireError::new(Code::InvalidRequest);
        let mut candidates = Vec::new();
        match change {
            GroupSettingsChange::Edit { loadorder, inis } => {
                let mut edits = Vec::new();
                if let Some(rows) = loadorder {
                    let entries: Vec<_> = rows
                        .into_iter()
                        .map(|row| skyrim_se::LoadOrderEntry {
                            name: row.name,
                            enabled: row.enabled,
                        })
                        .collect();
                    let bytes = checked_group_loadorder(&entries).map_err(plugin_error)?;
                    edits.push(
                        files
                            .edit(RelativePath::parse("loadorder.txt").unwrap(), bytes)
                            .map_err(import_error)?,
                    );
                }
                let mut seen = BTreeSet::new();
                for ini in inis {
                    let name = ini.name.as_str();
                    if !ini_files.contains(&name) || !seen.insert(name.to_owned()) {
                        return Err(invalid());
                    }
                    edits.push(files.edit(ini.name, ini.bytes).map_err(import_error)?);
                }
                Ok(ReviewedGroupSettings::Edit(edits))
            }
            GroupSettingsChange::Rebuild { outputs } => {
                for &member in members {
                    for name in ini_files {
                        let path = RelativePath::parse(name).map_err(|_| invalid())?;
                        if files.blocks_adoption(&path) {
                            continue;
                        }
                        let source = GroupAdoptionSource {
                            profile: ProfileId::new(member),
                            path,
                        };
                        if let Some(digest) = self
                            .catalog
                            .group_input_digest(&source)
                            .map_err(import_error)?
                        {
                            candidates.push((
                                GroupAdoption {
                                    target: source.path.clone(),
                                    source,
                                },
                                digest,
                            ));
                        }
                    }
                }
                for source in outputs {
                    if !members.contains(&source.profile.get()) || !group_output_path(&source.path)
                    {
                        return Err(invalid());
                    }
                    let digest = self
                        .catalog
                        .group_input_digest(&source)
                        .map_err(import_error)?
                        .ok_or_else(invalid)?;
                    if !files.blocks_adoption(&source.path)
                        && !candidates.iter().any(|(item, _)| item.source == source)
                    {
                        candidates.push((
                            GroupAdoption {
                                target: source.path.clone(),
                                source,
                            },
                            digest,
                        ));
                    }
                }
                Ok(ReviewedGroupSettings::Rebuild {
                    candidates,
                    ini_files,
                })
            }
        }
    }

    pub(super) fn group_settings_edits(
        &mut self,
        change: ReviewedGroupSettings,
        files: GroupSettingsFiles,
        decisions: &[GroupAdoptionDecision],
    ) -> Result<Vec<FileEdit>, WireError> {
        let invalid = || WireError::new(Code::InvalidRequest);
        let (candidates, ini_files) = match change {
            ReviewedGroupSettings::Edit(edits) if decisions.is_empty() => return Ok(edits),
            ReviewedGroupSettings::Edit(_) => return Err(invalid()),
            ReviewedGroupSettings::Rebuild {
                candidates,
                ini_files,
            } => (candidates, ini_files),
        };
        // Every proposed target was vacant at review. The byte seal does not
        // cover directories, so check the bound vacancies separately.
        if candidates
            .iter()
            .any(|(item, _)| files.blocks_adoption(&item.target))
        {
            return Err(WireError::new(Code::StalePlan));
        }
        let mut edits = Vec::new();
        let mut copies = Vec::new();
        let mut disabled = Vec::new();
        let mut seen = BTreeSet::new();
        for decision in decisions {
            let target = match decision {
                GroupAdoptionDecision::Copy(item) => &item.target,
                GroupAdoptionDecision::DisableIni(name) => name,
            };
            if !seen.insert(target.as_str().to_ascii_lowercase()) {
                return Err(invalid());
            }
            match decision {
                GroupAdoptionDecision::Copy(item) => {
                    let (_, expected) = candidates
                        .iter()
                        .find(|(proposal, _)| proposal == item)
                        .ok_or_else(invalid)?;
                    let stale = || WireError::new(Code::StalePlan);
                    let bytes = self
                        .catalog
                        .read_group_input(&item.source)
                        .map_err(|_| stale())?
                        .ok_or_else(stale)?;
                    if sha256(&bytes) != *expected {
                        return Err(stale());
                    }
                    edits.push(
                        files
                            .edit(item.target.clone(), bytes)
                            .map_err(import_error)?,
                    );
                    copies.push(item.clone());
                }
                GroupAdoptionDecision::DisableIni(name) => {
                    if !ini_files.contains(&name.as_str())
                        || !candidates.iter().any(|(item, _)| item.target == *name)
                    {
                        return Err(invalid());
                    }
                    disabled.push(name.as_str().to_owned());
                }
            }
        }
        if !decisions.is_empty() {
            edits.push(
                files
                    .receipt_edit(&copies, &disabled)
                    .map_err(import_error)?,
            );
        }
        Ok(edits)
    }
}

fn checked_group_loadorder(
    entries: &[skyrim_se::LoadOrderEntry],
) -> Result<Vec<u8>, skyrim_se::PluginError> {
    let bytes = skyrim_se::render_loadorder(entries);
    if skyrim_se::parse_loadorder(&bytes)? != entries {
        return Err(skyrim_se::PluginError::InvalidOrder);
    }
    Ok(bytes)
}

/// A read-only sort review bound to the exact profile token, loose inventory
/// and local rule input it was computed over. Apply rechecks all three.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SortProposal {
    pub installation_id: String,
    pub profile_id: String,
    pub profile_token: String,
    pub inventory: String,
    pub rules: String,
    pub entries: Vec<SortRow>,
    pub diagnostics: Vec<SortDiagnostic>,
}

/// Read the TES4 header and its declared record body, nothing after it.
pub(crate) fn read_plugin_header<R: Read>(mut reader: R) -> Result<Vec<u8>, ()> {
    let mut header = [0u8; 24];
    reader.read_exact(&mut header).map_err(|_| ())?;
    if &header[..4] != b"TES4" {
        return Err(());
    }
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as u64;
    if size > MAX_PLUGIN_RECORD_BYTES {
        return Err(());
    }
    let mut bytes = Vec::with_capacity((24 + size) as usize);
    bytes.extend_from_slice(&header);
    reader.take(size).read_to_end(&mut bytes).map_err(|_| ())?;
    if bytes.len() as u64 != 24 + size {
        return Err(());
    }
    Ok(bytes)
}

/// The reviewed plugin list name a text plugin route writes or reads.
///
/// `None` means this title's plugin format is not text. Callers refuse
/// `UnsupportedTarget` instead of resolving an empty path. The INI prerequisite
/// belongs to the full settings transfer, which refuses before this accessor
/// through `selected_settings_paths`; the read-only plugin view needs only the
/// plugin side.
fn plugin_file(title: &Title) -> Option<&'static str> {
    match title.plugins() {
        PluginCapability::PluginsTxt => Some("plugins.txt"),
        _ => None,
    }
}

impl Workspace {
    /// The verified settings directories for one registration, preferring the
    /// proof lane's explicit pair over the live Steam route.
    fn settings_paths_for(
        &self,
        installation_id: u64,
        steamapps: Option<&Path>,
        title: &Title,
    ) -> Option<marduk_platform::steam::SettingsPaths> {
        if let Some(paths) = self.proof.settings.get(&installation_id) {
            return Some(paths.clone());
        }
        if let Some(roles) = &self.proof.settings_roles {
            let plugins = roles
                .iter()
                .find(|(name, _)| name == "PluginSettings")
                .map(|(_, path)| path.clone());
            let ini = roles
                .iter()
                .find(|(name, _)| name == "GameIni")
                .map(|(_, path)| path.clone());
            if let (Some(plugins), Some(ini)) = (plugins, ini) {
                return Some(marduk_platform::steam::SettingsPaths { plugins, ini });
            }
        }
        steamapps.and_then(|steamapps| {
            marduk_platform::steam::settings_paths(
                steamapps,
                title.steam_app_id()?,
                title.settings_directory(),
            )
        })
    }

    pub(crate) fn selected_settings_paths(
        &self,
        selected: &SelectedInstallation,
        title: &Title,
    ) -> Result<marduk_platform::steam::SettingsPaths, WireError> {
        self.settings_paths_for(selected.id, selected.steamapps.as_deref(), title)
            .ok_or_else(full_settings_unsupported)
    }

    /// Settings paths for an already-recorded full plan or generation.
    ///
    /// Preview reports a missing settings route as an unsupported
    /// configuration; Apply, Restore and Recover operate on recorded work, so a
    /// route that no longer resolves is an unavailable target.
    pub(crate) fn recorded_settings_paths(
        &self,
        selected: &SelectedInstallation,
        title: &Title,
    ) -> Result<marduk_platform::steam::SettingsPaths, WireError> {
        self.settings_paths_for(selected.id, selected.steamapps.as_deref(), title)
            .ok_or_else(|| WireError::new(Code::TargetUnavailable))
    }

    /// The live plugin settings directory alone. The read-only plugin view does
    /// not need the INI side.
    pub(crate) fn settings_plugin_dir_for(
        &self,
        installation_id: u64,
        steamapps: Option<&Path>,
        title: &Title,
    ) -> Option<PathBuf> {
        if let Some(paths) = self.proof.settings.get(&installation_id) {
            return Some(paths.plugins.clone());
        }
        if let Some(roles) = &self.proof.settings_roles {
            return roles
                .iter()
                .find(|(name, _)| name == "PluginSettings")
                .map(|(_, path)| path.clone());
        }
        steamapps.and_then(|steamapps| {
            marduk_platform::steam::plugin_settings_path(
                steamapps,
                title.steam_app_id()?,
                title.settings_directory(),
            )
        })
    }

    /// The label of another registration that resolves to either settings
    /// directory identity. A `full` route refuses before any write.
    pub(crate) fn settings_shared_label(
        &mut self,
        selected: &SelectedInstallation,
        paths: &marduk_platform::steam::SettingsPaths,
    ) -> Result<Option<String>, WireError> {
        let plugins = match marduk_platform::effects::directory_identity(&paths.plugins) {
            Ok(identity) => identity,
            Err(_) => return Ok(None),
        };
        let ini = match marduk_platform::effects::directory_identity(&paths.ini) {
            Ok(identity) => identity,
            Err(_) => return Ok(None),
        };
        for record in self.journal.installations().map_err(deploy_error)? {
            if record.id == selected.id {
                continue;
            }
            let Ok(definition) = game(&record.game_key) else {
                continue;
            };
            let Some(other) =
                self.settings_paths_for(record.id, record.steamapps.as_deref(), definition)
            else {
                continue;
            };
            let other_plugins = marduk_platform::effects::directory_identity(&other.plugins).ok();
            let other_ini = marduk_platform::effects::directory_identity(&other.ini).ok();
            if other_plugins.as_ref() == Some(&plugins) || other_ini.as_ref() == Some(&ini) {
                return Ok(Some(label(&record.locator)));
            }
        }
        Ok(None)
    }

    pub(crate) fn settings_refusal(label: String) -> WireError {
        WireError::with_message(
            Code::Busy,
            format!("settings are owned by another registration: {label}"),
        )
    }

    /// Read the raw reviewed settings inputs once.
    ///
    /// The seal and the payload are derived from these exact values; Apply
    /// re-reads the same inputs and recomputes the seal the same way.
    fn read_settings_sources(
        &mut self,
        selected: &SelectedInstallation,
        title: &Title,
        profile: ProfileId,
    ) -> Result<SettingsSources, WireError> {
        let loadorder = self
            .catalog
            .read_loadorder(profile.get())
            .map_err(import_error)?;
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let directory = self
            .catalog
            .profile_path_for(profile.get())
            .map_err(import_error)?;
        let mut ini = Vec::new();
        for name in ini_files(title) {
            let bytes = match fs::read(directory.join(name)) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(io_error("read a profile settings file", &error)),
            };
            ini.push((*name, bytes));
        }
        Ok(SettingsSources {
            loadorder,
            ccc,
            ini,
        })
    }

    /// The seal of the exact reviewed settings inputs.
    pub(crate) fn settings_current_seal(
        &mut self,
        selected: &SelectedInstallation,
        title: &Title,
        profile: ProfileId,
        inventory: Option<[u8; 32]>,
    ) -> Result<[u8; 32], WireError> {
        let sources = self.read_settings_sources(selected, title, profile)?;
        Ok(settings_seal(profile, &sources, inventory))
    }

    /// Compute the reviewed settings payloads and reviewed seal for one plan.
    pub(crate) fn reviewed_settings(
        &mut self,
        selected: &SelectedInstallation,
        title: &Title,
        profile: ProfileId,
        snapshot: &ProfileSnapshot,
        inputs: &ResolvedInputs,
        resolved: &ResolvedFiles,
    ) -> Result<(SettingsInputs, Vec<String>), WireError> {
        let paths = self.selected_settings_paths(selected, title)?;
        if let Some(label) = self.settings_shared_label(selected, &paths)? {
            return Err(Self::settings_refusal(label));
        }
        let binding = marduk_platform::settings::bind_settings(&paths.plugins, &paths.ini)
            .map_err(|_| full_settings_unsupported())?;
        let roots = SettingsRoots {
            plugins: binding.identities().0.clone(),
            ini: binding.identities().1.clone(),
        };
        let sources = self.read_settings_sources(selected, title, profile)?;
        let loadorder = skyrim_se::parse_loadorder(&sources.loadorder).map_err(plugin_error)?;
        let ccc = sources.ccc.as_deref().unwrap_or(&[]);
        let implicit = skyrim_se::implicit_plugins(ccc).map_err(plugin_error)?;
        let managed = self.managed_plugins(snapshot, inputs, resolved)?;

        let plugin_name =
            plugin_file(title).ok_or_else(|| WireError::new(Code::UnsupportedTarget))?;
        let live_path = binding
            .resolve_leaf(
                RootRole::PluginSettings,
                &RelativePath::parse(plugin_name).unwrap(),
            )
            .map_err(root_error)?
            .path;
        let live = match fs::read(&live_path) {
            Ok(bytes) => skyrim_se::parse_plugins_txt(&bytes).map_err(plugin_error)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => skyrim_se::LivePlugins {
                entries: Vec::new(),
                ignored: Vec::new(),
            },
            Err(error) => return Err(io_error("read the live plugin list", &error)),
        };
        let generated = skyrim_se::generate_plugins_txt(&loadorder, &managed, &live, &implicit)
            .map_err(plugin_error)?;

        let mut files = Vec::new();
        files.push(settings_file(
            RootRole::PluginSettings,
            plugin_name,
            generated.bytes,
        ));
        for (name, bytes) in &sources.ini {
            if let Some(bytes) = bytes {
                files.push(settings_file(RootRole::GameIni, name, bytes.clone()));
            }
        }
        // The seal is computed from the exact bytes that built the payload, not
        // from a second read.
        let seal = settings_seal(profile, &sources, inputs.inventory);
        Ok((
            SettingsInputs { roots, files, seal },
            generated.ignored_live,
        ))
    }

    fn mod_plugin_path(
        &self,
        mod_id: ModId,
        relative: &RelativePath,
    ) -> Result<PathBuf, WireError> {
        let mut path = self.app_data.join("mods").join(mod_id.get().to_string());
        for component in relative.as_str().split('/') {
            path = resolve_component(&path, component).map_err(|_| {
                WireError::with_message(
                    Code::UnsupportedTarget,
                    format!("the reviewed plugin {relative:?} is unavailable"),
                )
            })?;
        }
        Ok(path)
    }

    fn mod_plugin_facts(
        &self,
        mod_id: ModId,
        relative: &RelativePath,
    ) -> Result<skyrim_se::PluginFacts, WireError> {
        let path = self.mod_plugin_path(mod_id, relative)?;
        let name = relative.as_str();
        let file = File::open(&path).map_err(|_| {
            WireError::with_message(
                Code::UnsupportedTarget,
                format!("the reviewed plugin {name} could not be read"),
            )
        })?;
        let bytes = read_plugin_header(file).map_err(|_| {
            WireError::with_message(
                Code::UnsupportedTarget,
                format!("the reviewed plugin {name} has no readable TES4 header"),
            )
        })?;
        skyrim_se::read_plugin_facts(&bytes).map_err(|_| {
            WireError::with_message(
                Code::UnsupportedTarget,
                format!("the reviewed plugin {name} has no readable TES4 header"),
            )
        })
    }

    /// Plugin view, edit and sort are the Skyrim profile-settings route. A
    /// config-only game has no plugin file to read or publish.
    fn require_plugin_route(&self, selected: &SelectedInstallation) -> Result<(), WireError> {
        let title = game(&selected.game_key)?;
        if matches!(title.plugins(), PluginCapability::PluginsTxt) {
            Ok(())
        } else {
            Err(WireError::new(Code::UnsupportedTarget))
        }
    }

    /// The profile plugin rows and `at` token. It reads only the profile
    /// loadorder and the reviewed inventory; the live file is not consulted.
    fn plugin_rows(
        &mut self,
        selected: &SelectedInstallation,
        profile_id: u64,
    ) -> Result<(String, Vec<PluginEntry>), WireError> {
        let profile = ProfileId::new(profile_id);
        let (named, inputs, resolved) = self.resolve_profile_files(profile)?;
        let loadorder_bytes = self
            .catalog
            .read_loadorder(profile_id)
            .map_err(import_error)?;
        let loadorder = skyrim_se::parse_loadorder(&loadorder_bytes).map_err(plugin_error)?;
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let implicit = skyrim_se::implicit_plugins(&ccc).map_err(plugin_error)?;
        let managed = self.managed_plugins(&named.snapshot, &inputs, &resolved)?;
        Ok((
            sha256_hex(&loadorder_bytes),
            effective_plugin_rows(&loadorder, &managed, &implicit),
        ))
    }

    pub(crate) fn plugin_view(
        &mut self,
        installation_id: u64,
        profile_id: u64,
    ) -> Result<PluginView, WireError> {
        let selected = self.installation(installation_id)?;
        self.require_plugin_route(&selected)?;
        let view = self
            .catalog
            .profile_view(profile_id)
            .map_err(import_error)?;
        if view.header.installation_id != installation_id {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let game = game(&selected.game_key)?;
        let (at, profile) = self.plugin_rows(&selected, profile_id)?;
        let directory = self
            .settings_plugin_dir_for(selected.id, selected.steamapps.as_deref(), game)
            .ok_or_else(full_settings_unsupported)?;
        let plugin_name =
            plugin_file(game).ok_or_else(|| WireError::new(Code::UnsupportedTarget))?;
        let live_path =
            marduk_platform::settings::live_leaf(&directory, plugin_name).map_err(root_error)?;
        let live = match fs::read(&live_path) {
            Ok(bytes) => {
                let parsed = skyrim_se::parse_plugins_txt(&bytes).map_err(plugin_error)?;
                PluginLive {
                    absent: false,
                    entries: parsed
                        .entries
                        .into_iter()
                        .map(|entry| PluginEntry {
                            name: entry.name,
                            enabled: entry.enabled,
                            implicit: false,
                        })
                        .collect(),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => PluginLive {
                absent: true,
                entries: Vec::new(),
            },
            Err(error) => return Err(io_error("read the live plugin list", &error)),
        };
        Ok(PluginView { at, profile, live })
    }

    pub(crate) fn plugin_edit(
        &mut self,
        installation_id: u64,
        profile_id: u64,
        at: &str,
        entries: &[PluginEntryArgs],
    ) -> Result<PluginView, WireError> {
        let selected = self.installation(installation_id)?;
        self.require_plugin_route(&selected)?;
        let view = self
            .catalog
            .profile_view(profile_id)
            .map_err(import_error)?;
        if view.header.installation_id != installation_id {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let (current_at, current_rows) = self.plugin_rows(&selected, profile_id)?;
        if current_at != at {
            return Err(WireError::new(Code::StalePlan));
        }
        let current = PluginView {
            at: current_at,
            profile: current_rows,
            live: PluginLive {
                absent: true,
                entries: Vec::new(),
            },
        };
        let implicit_names: std::collections::BTreeSet<String> = current
            .profile
            .iter()
            .filter(|row| row.implicit)
            .map(|row| row.name.to_ascii_lowercase())
            .collect();
        let expected: std::collections::BTreeSet<String> = current
            .profile
            .iter()
            .filter(|row| !row.implicit)
            .map(|row| row.name.to_ascii_lowercase())
            .collect();
        let mut seen = std::collections::BTreeSet::new();
        let mut ordered = Vec::with_capacity(entries.len());
        for entry in entries {
            let key = entry.name.to_ascii_lowercase();
            if implicit_names.contains(&key) || !seen.insert(key.clone()) {
                return Err(WireError::new(Code::InvalidOrder));
            }
            ordered.push(skyrim_se::LoadOrderEntry {
                name: entry.name.clone(),
                enabled: entry.enabled,
            });
        }
        if seen != expected {
            return Err(WireError::new(Code::InvalidOrder));
        }
        let bytes = skyrim_se::render_loadorder(&ordered);
        self.catalog
            .write_loadorder(profile_id, at, &bytes)
            .map_err(edit_error)?;
        self.plugin_view(installation_id, profile_id)
    }

    /// Propose a plugin sequence from explicit local rules and the current
    /// profile/inventory. It writes nothing.
    ///
    /// `rules` is caller-supplied typed data, never a fetched corpus. The
    /// proposal is bound to the profile token, loose inventory seal and rule
    /// digest so [`Self::plugin_sort_apply`] can refuse a changed input.
    pub fn plugin_sort_proposal(
        &mut self,
        installation_id: u64,
        profile_id: u64,
        rules: &[SortRule],
    ) -> Result<SortProposal, WireError> {
        let state = self.sort_state(installation_id, profile_id, rules)?;
        Ok(SortProposal {
            installation_id: decimal(installation_id),
            profile_id: decimal(profile_id),
            profile_token: state.profile_token,
            inventory: state.inventory,
            rules: state.rules,
            entries: state.entries,
            diagnostics: state.diagnostics,
        })
    }

    /// Publish a reviewed sort proposal through the checked profile settings
    /// path. A changed token, inventory or rule input refuses without a write.
    pub fn plugin_sort_apply(
        &mut self,
        installation_id: u64,
        profile_id: u64,
        rules: &[SortRule],
        proposal: &SortProposal,
    ) -> Result<PluginView, WireError> {
        let mut view = self.plugin_view(installation_id, profile_id)?;
        let mut live_names = BTreeSet::new();
        if view
            .live
            .entries
            .iter()
            .any(|entry| !live_names.insert(entry.name.to_ascii_lowercase()))
        {
            return Err(WireError::new(Code::InvalidOrder));
        }
        let state = self.sort_state(installation_id, profile_id, rules)?;
        if proposal.installation_id != decimal(installation_id)
            || proposal.profile_id != decimal(profile_id)
            || state.profile_token != proposal.profile_token
            || state.inventory != proposal.inventory
            || state.rules != proposal.rules
        {
            return Err(WireError::new(Code::StalePlan));
        }
        if state
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic, SortDiagnostic::MissingMaster { .. }))
        {
            return Err(WireError::new(Code::MissingPrerequisite));
        }
        if state
            .diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic, SortDiagnostic::Cycle { .. }))
        {
            return Err(WireError::new(Code::InvalidOrder));
        }
        if state.entries != proposal.entries {
            return Err(WireError::new(Code::StalePlan));
        }
        let entries: Vec<_> = state
            .entries
            .into_iter()
            .map(|row| skyrim_se::LoadOrderEntry {
                name: row.name,
                enabled: row.enabled,
            })
            .collect();
        let bytes = skyrim_se::render_loadorder(&entries);
        self.catalog
            .write_loadorder(profile_id, &proposal.profile_token, &bytes)
            .map_err(edit_error)?;
        view.at = sha256_hex(&bytes);
        view.profile = effective_plugin_rows(&entries, &state.managed, &state.implicit);
        Ok(view)
    }

    /// Recompute the proposal from current inputs for both Proposal and Apply.
    fn sort_state(
        &mut self,
        installation_id: u64,
        profile_id: u64,
        rules: &[SortRule],
    ) -> Result<SortState, WireError> {
        let selected = self.installation(installation_id)?;
        self.require_plugin_route(&selected)?;
        let view = self
            .catalog
            .profile_view(profile_id)
            .map_err(import_error)?;
        if view.header.installation_id != installation_id {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let profile = ProfileId::new(profile_id);
        let (named, inputs, resolved) = self.resolve_profile_files(profile)?;
        let loadorder_bytes = self
            .catalog
            .read_loadorder(profile_id)
            .map_err(import_error)?;
        let loadorder = skyrim_se::parse_loadorder(&loadorder_bytes).map_err(plugin_error)?;
        let ccc = match fs::read(selected.locator.join("Skyrim.ccc")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(io_error("read Skyrim.ccc", &error)),
        };
        let implicit = skyrim_se::implicit_plugins(&ccc).map_err(plugin_error)?;
        let managed = self.managed_plugins(&named.snapshot, &inputs, &resolved)?;
        let inspected = inspected_plugins(&managed, &loadorder, &implicit, &resolved);
        let implicit_keys: std::collections::BTreeSet<String> = implicit
            .iter()
            .map(|name| name.to_ascii_lowercase())
            .collect();

        let proposed = propose_order(&loadorder, &inspected, &implicit, &order_rules(rules));
        let (entries, diagnostics) = match proposed {
            Ok(entries) => {
                let entries: Vec<skyrim_se::LoadOrderEntry> = entries
                    .into_iter()
                    .filter(|entry| !implicit_keys.contains(&entry.name.to_ascii_lowercase()))
                    .collect();
                if skyrim_se::parse_loadorder(&skyrim_se::render_loadorder(&entries)).as_ref()
                    != Ok(&entries)
                {
                    return Err(WireError::new(Code::InvalidOrder));
                }
                let managed_keys: std::collections::BTreeSet<String> = managed
                    .iter()
                    .map(|plugin| plugin.name.to_ascii_lowercase())
                    .collect();
                let generated = skyrim_se::generate_plugins_txt(
                    &entries,
                    &managed,
                    &skyrim_se::LivePlugins {
                        entries: Vec::new(),
                        ignored: Vec::new(),
                    },
                    &implicit,
                )
                .map_err(plugin_error)?;
                let text = skyrim_se::decode_cp1252(&generated.bytes).map_err(plugin_error)?;
                let generated_round_trips =
                    skyrim_se::parse_loadorder(text.as_bytes()).is_ok_and(|parsed| {
                        parsed
                            .iter()
                            .map(|entry| (entry.name.as_str(), entry.enabled))
                            .eq(generated
                                .entries
                                .iter()
                                .map(|entry| (entry.name.as_str(), entry.enabled)))
                    });
                let proposed = entries
                    .iter()
                    .filter(|entry| managed_keys.contains(&entry.name.to_ascii_lowercase()))
                    .map(|entry| (entry.name.as_str(), entry.enabled));
                let written = generated
                    .entries
                    .iter()
                    .filter(|entry| managed_keys.contains(&entry.name.to_ascii_lowercase()))
                    .map(|entry| (entry.name.as_str(), entry.enabled));
                if !generated_round_trips || !proposed.eq(written) {
                    return Err(WireError::new(Code::InvalidOrder));
                }
                (
                    entries
                        .into_iter()
                        .map(|entry| SortRow {
                            name: entry.name,
                            enabled: entry.enabled,
                        })
                        .collect(),
                    Vec::new(),
                )
            }
            Err(OrderError::MissingMaster { plugin, master }) => (
                unchanged_rows(&loadorder, &implicit_keys),
                vec![SortDiagnostic::MissingMaster { plugin, master }],
            ),
            Err(OrderError::Cycle { plugins }) => (
                unchanged_rows(&loadorder, &implicit_keys),
                vec![SortDiagnostic::Cycle { plugins }],
            ),
            Err(OrderError::InvalidOrder) => return Err(WireError::new(Code::InvalidOrder)),
        };
        Ok(SortState {
            profile_token: sha256_hex(&loadorder_bytes),
            inventory: hex(&marduk_storage::library::inventory_seal(&inputs)),
            rules: sort_rules_digest(rules),
            entries,
            diagnostics,
            managed,
            implicit,
        })
    }

    fn managed_plugins(
        &self,
        snapshot: &ProfileSnapshot,
        inputs: &ResolvedInputs,
        resolved: &ResolvedFiles,
    ) -> Result<Vec<skyrim_se::ManagedPlugin>, WireError> {
        let winners = plugin_winners(resolved);
        let mut managed = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for member in snapshot.members.iter().filter(|member| member.enabled) {
            let Some(manifest) = inputs.manifests.get(&member.mod_id) else {
                continue;
            };
            for target in manifest {
                if target.root != RootRole::Data || target.relative.as_str().contains('/') {
                    continue;
                }
                let name = target.relative.as_str();
                if !is_plugin_name(name) {
                    continue;
                }
                let key = name.to_ascii_lowercase();
                if winners.get(&key) != Some(&member.id.get()) || !seen.insert(key) {
                    continue;
                }
                managed.push(skyrim_se::ManagedPlugin {
                    name: name.to_owned(),
                    facts: self.mod_plugin_facts(member.mod_id, &target.relative)?,
                });
            }
        }
        Ok(managed)
    }
}

/// The recomputed inputs and outcome of one sort review.
struct SortState {
    profile_token: String,
    inventory: String,
    rules: String,
    entries: Vec<SortRow>,
    diagnostics: Vec<SortDiagnostic>,
    managed: Vec<skyrim_se::ManagedPlugin>,
    implicit: Vec<String>,
}

fn effective_plugin_rows(
    loadorder: &[skyrim_se::LoadOrderEntry],
    managed: &[skyrim_se::ManagedPlugin],
    implicit: &[String],
) -> Vec<PluginEntry> {
    skyrim_se::effective_plugins(loadorder, managed, implicit)
        .into_iter()
        .map(|row| PluginEntry {
            name: row.name,
            enabled: row.enabled,
            implicit: row.implicit,
        })
        .collect()
}

/// Loose Data winners for plugin names, keyed case-insensitively.
fn plugin_winners(resolved: &ResolvedFiles) -> BTreeMap<String, u64> {
    let mut winners = BTreeMap::new();
    for entry in &resolved.entries {
        if entry.target.root != RootRole::Data || entry.target.relative.as_str().contains('/') {
            continue;
        }
        if !is_plugin_name(entry.target.relative.as_str()) {
            continue;
        }
        if let Some(candidate) = entry.winner() {
            winners.insert(
                entry.target.relative.as_str().to_ascii_lowercase(),
                candidate.member.get(),
            );
        }
    }
    winners
}

/// The checked plugin records used for sorting.
///
/// A managed loose winner is an eligible candidate. A profile row with no
/// managed source stays fixed where it is, so an explicit Off row survives the
/// proposal unchanged instead of disappearing from the sequence.
fn inspected_plugins(
    managed: &[skyrim_se::ManagedPlugin],
    loadorder: &[skyrim_se::LoadOrderEntry],
    implicit: &[String],
    resolved: &ResolvedFiles,
) -> Vec<InspectedPlugin> {
    let winners = plugin_winners(resolved);
    let implicit_keys: BTreeSet<String> = implicit
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let mut keys = BTreeSet::new();
    let mut inspected = Vec::with_capacity(managed.len() + loadorder.len());
    for plugin in managed {
        let key = plugin.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) || !keys.insert(key.clone()) {
            continue;
        }
        let Some(&member) = winners.get(&key) else {
            continue;
        };
        inspected.push(InspectedPlugin {
            name: plugin.name.clone(),
            source: PluginSource::EligibleMod(MemberId::new(member)),
            facts: Some(plugin.facts.clone()),
        });
    }
    for entry in loadorder {
        let key = entry.name.to_ascii_lowercase();
        if implicit_keys.contains(&key) || !keys.insert(key) {
            continue;
        }
        inspected.push(InspectedPlugin {
            name: entry.name.clone(),
            source: PluginSource::IneligibleMod(MemberId::new(0)),
            facts: None,
        });
    }
    inspected
}

fn unchanged_rows(
    entries: &[skyrim_se::LoadOrderEntry],
    implicit: &BTreeSet<String>,
) -> Vec<SortRow> {
    entries
        .iter()
        .filter(|entry| !implicit.contains(&entry.name.to_ascii_lowercase()))
        .map(|entry| SortRow {
            name: entry.name.clone(),
            enabled: entry.enabled,
        })
        .collect()
}

fn order_rules(rules: &[SortRule]) -> Vec<OrderRule> {
    rules
        .iter()
        .map(|rule| OrderRule {
            before: rule.before.clone(),
            after: rule.after.clone(),
        })
        .collect()
}

/// The reviewed rule input's stable digest: order is preserved and the
/// version tag keeps the encoding unambiguous across releases.
fn sort_rules_digest(rules: &[SortRule]) -> String {
    let mut digest = Sha256::new();
    digest.update(b"marduk-sort-rules-v1");
    for rule in rules {
        for value in [&rule.before, &rule.after] {
            digest.update((value.len() as u64).to_le_bytes());
            digest.update(value.as_bytes());
        }
    }
    hex(&digest.finalize())
}

fn is_plugin_name(name: &str) -> bool {
    name.rsplit_once('.')
        .map(|(_, extension)| {
            extension.eq_ignore_ascii_case("esp")
                || extension.eq_ignore_ascii_case("esm")
                || extension.eq_ignore_ascii_case("esl")
        })
        .unwrap_or(false)
        && !name.contains('/')
}

fn settings_file(role: RootRole, name: &str, bytes: Vec<u8>) -> SettingsFile {
    SettingsFile {
        role,
        relative: RelativePath::parse(name)
            .expect("a game settings name is one ordinary component"),
        sha256: sha256(&bytes),
        len: bytes.len() as u64,
        bytes,
    }
}

/// Digest the exact reviewed settings inputs. Preview and Apply both call this
/// over bytes read by [`Workspace::read_settings_sources`], so one byte order
/// protects the reviewed payload.
fn settings_seal(
    profile: ProfileId,
    sources: &SettingsSources,
    inventory: Option<[u8; 32]>,
) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"marduk-settings-seal-v1");
    digest.update(profile.get().to_le_bytes());
    digest.update(&sources.loadorder);
    match &sources.ccc {
        Some(bytes) => {
            digest.update([1]);
            digest.update(bytes);
        }
        None => digest.update([0]),
    }
    for (name, bytes) in &sources.ini {
        digest.update(name.as_bytes());
        match bytes {
            Some(bytes) => {
                digest.update([1]);
                digest.update(bytes);
            }
            None => digest.update([0]),
        }
    }
    match inventory {
        Some(inventory) => {
            digest.update([1]);
            digest.update(inventory);
        }
        None => digest.update([0]),
    }
    digest.finalize().into()
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(bytes);
    digest.finalize().into()
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&sha256(bytes))
}

fn plugin_error(error: skyrim_se::PluginError) -> WireError {
    match error {
        skyrim_se::PluginError::InvalidOrder => WireError::new(Code::InvalidOrder),
        skyrim_se::PluginError::MissingPrerequisite => WireError::new(Code::MissingPrerequisite),
        skyrim_se::PluginError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
    }
}

/// Resolve one installed component by its exact spelling or a unique
/// case-insensitive match. Two aliases are refused.
fn resolve_component(directory: &Path, component: &str) -> Result<PathBuf, ()> {
    let exact = directory.join(component);
    match fs::symlink_metadata(&exact) {
        Ok(_) => return Ok(exact),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return Err(()),
    }
    let mut found = None;
    for entry in fs::read_dir(directory).map_err(|_| ())? {
        let entry = entry.map_err(|_| ())?;
        let name = entry.file_name();
        if name
            .to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case(component))
        {
            if found.is_some() {
                return Err(());
            }
            found = Some(name);
        }
    }
    found.map(|name| directory.join(name)).ok_or(())
}

/// A settings transfer this boundary cannot perform. The message names the
/// unqualified route instead of offering a silent assets-only fallback.
pub(crate) fn full_settings_unsupported() -> WireError {
    WireError {
        code: Code::UnsupportedTarget,
        detail: Some(Detail::Reason {
            reason: ReasonDto::Configuration,
        }),
        message: Some(
            "full settings transfer requires a verified plugins.txt/INI settings route; register the installation from Steam or request assets_only explicitly"
                .to_owned(),
        ),
    }
}
