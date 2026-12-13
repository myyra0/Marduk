use std::{collections::BTreeMap, fs};

use marduk_core::{
    deployment::{GenerationId, PreState},
    ids::ProfileId,
    recovery::Journal,
    targets::RootRole,
};
use marduk_games::{
    ArchiveCapability, DeployCapability, features::bethesda::archive_matches_plugin,
};

use crate::{
    ArchiveView, Code, ConfigProjectRequest, FileIndexRequest, GameArchiveRow, GameArchiveState,
    WireError, Workspace, deploy_error, import_error, parse_id,
};

impl Workspace {
    pub(crate) fn archive_view(
        &mut self,
        request: FileIndexRequest,
    ) -> Result<ArchiveView, WireError> {
        let installation = parse_id(&request.installation_id)?;
        let profile = parse_id(&request.profile_id)?;
        if self
            .catalog
            .profile_installation_id(profile)
            .map_err(import_error)?
            != installation
        {
            return Err(WireError::new(Code::InvalidRequest));
        }
        let selected = self.installation(installation)?;
        let title = self.game(&selected.game_key)?;
        let capability = title.archives();
        crate::optional_actions::archives(capability)?;
        if selected.pending.is_some() {
            return Err(WireError::new(Code::Busy));
        }
        let config_route = matches!(title.deploy(), DeployCapability::Config(_));
        let binding = self.reopen(&selected)?;
        self.marker_owner(&binding)?;
        let mut candidates = BTreeMap::new();
        for file in fs::read_dir(binding.data_path()).map_err(|_| WireError::new(Code::Io))? {
            let file = file.map_err(|_| WireError::new(Code::Io))?;
            if !file
                .file_type()
                .map_err(|_| WireError::new(Code::Io))?
                .is_file()
            {
                continue;
            }
            let name = file.file_name();
            if let Some(name) = name.to_str().filter(|name| accepts(capability, name)) {
                candidates.insert(
                    name.to_ascii_lowercase(),
                    (name.to_owned(), "Base game".to_owned()),
                );
            }
        }
        // The visible Data directory may contain a previous deployment. Its
        // preimages, not the deployed files, describe the base archive names.
        if let Some(generation) = selected.active_generation {
            let id = GenerationId::try_from_u64(generation).map_err(deploy_error)?;
            let generation = self.journal.generation(id).map_err(deploy_error)?;
            for step in generation.steps {
                let spec = step.prepared.spec;
                let relative = spec.target.target.relative.as_str();
                if spec.target.target.root != RootRole::Data || !accepts(capability, relative) {
                    continue;
                }
                let key = relative.to_ascii_lowercase();
                match spec.original.observation {
                    PreState::Absent => {
                        candidates.remove(&key);
                    }
                    PreState::Regular(_) => {
                        candidates.insert(key, (relative.to_owned(), "Base game".to_owned()));
                    }
                }
            }
        }
        let (named, _, resolved) = self.resolve_profile_files(ProfileId::new(profile))?;
        for entry in &resolved.entries {
            let name = entry.target.relative.as_str();
            if entry.target.root == RootRole::Data
                && accepts(capability, name)
                && let Some(winner) = entry.winner()
                && let Some(owner) = named.names.get(&winner.member)
            {
                candidates.insert(name.to_ascii_lowercase(), (name.to_owned(), owner.clone()));
            }
        }
        let plugins = if config_route {
            None
        } else {
            self.plugin_rows(&selected, profile)
                .ok()
                .map(|(_, plugins)| plugins)
        };
        let fallback = if config_route {
            self.config_project_preview(ConfigProjectRequest {
                installation_id: installation,
                profile_id: profile,
                fallback_archives: None,
            })
            .ok()
            .map(|view| view.fallback_archives())
        } else {
            None
        };
        let rows = candidates
            .into_values()
            .map(|(name, owner)| {
                let (state, reason) = if let Some(fallback) = &fallback {
                    let active = fallback
                        .iter()
                        .any(|entry| entry.eq_ignore_ascii_case(&name));
                    (
                        if active {
                            GameArchiveState::Active
                        } else {
                            GameArchiveState::Inactive
                        },
                        "Game configuration".to_owned(),
                    )
                } else if let Some(plugin) = plugins.as_ref().and_then(|plugins| {
                    plugins
                        .iter()
                        .filter(|plugin| archive_matches_plugin(&name, &plugin.name))
                        .max_by_key(|plugin| {
                            plugin
                                .name
                                .rsplit_once('.')
                                .map_or(0, |(stem, _)| stem.len())
                        })
                }) {
                    (
                        if plugin.enabled {
                            GameArchiveState::Active
                        } else {
                            GameArchiveState::Inactive
                        },
                        plugin.name.clone(),
                    )
                } else {
                    (
                        GameArchiveState::Unknown,
                        "The game activation rule could not be determined.".to_owned(),
                    )
                };
                GameArchiveRow {
                    name,
                    owner,
                    state,
                    reason,
                }
            })
            .collect();
        Ok(ArchiveView {
            installation_id: request.installation_id,
            profile_id: request.profile_id,
            rows,
        })
    }
}

fn accepts(capability: ArchiveCapability, name: &str) -> bool {
    if name.contains('/') {
        return false;
    }
    let Some((_, extension)) = name.rsplit_once('.') else {
        return false;
    };
    match capability {
        ArchiveCapability::Bsa => extension.eq_ignore_ascii_case("bsa"),
        ArchiveCapability::Ba2Only => extension.eq_ignore_ascii_case("ba2"),
        ArchiveCapability::BsaBa2 => ["bsa", "ba2"]
            .iter()
            .any(|kind| extension.eq_ignore_ascii_case(kind)),
        ArchiveCapability::None => false,
    }
}
