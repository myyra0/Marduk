//! Verified settings directory binding.
//!
//! The two settings roots are opened once, by native identity, and every leaf
//! resolution is confined to the recorded root. One ordinary spelling is
//! accepted; two case-insensitive aliases are refused instead of resolved by
//! directory order. Nothing is created and no parent is synthesized.

use std::fs;
use std::path::{Path, PathBuf};

use marduk_core::root_identity::RootIdentity;
use marduk_core::targets::{RelativePath, RootRole};

use crate::effects;

/// One verified pair of settings directories for a selected installation.
#[derive(Clone, Debug)]
pub struct SettingsBinding {
    plugins_path: PathBuf,
    ini_path: PathBuf,
    plugins: RootIdentity,
    ini: RootIdentity,
}

/// One resolved settings leaf. `leaf` is the spelling that exists, or the
/// planned spelling when the leaf is absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedSetting {
    pub root: RootRole,
    pub relative: RelativePath,
    pub leaf: String,
    pub path: PathBuf,
    pub parent: RootIdentity,
}

impl SettingsBinding {
    pub fn identities(&self) -> (&RootIdentity, &RootIdentity) {
        (&self.plugins, &self.ini)
    }

    pub fn path(&self, role: RootRole) -> Option<&Path> {
        match role {
            RootRole::PluginSettings => Some(&self.plugins_path),
            RootRole::GameIni => Some(&self.ini_path),
            RootRole::Data | RootRole::GameRoot => None,
        }
    }

    /// Re-prove both recorded roots against their live directories.
    pub fn verify(&self) -> Result<(), crate::RootError> {
        verify_root(&self.plugins_path, &self.plugins)?;
        verify_root(&self.ini_path, &self.ini)
    }

    /// Resolve one leaf confined to the recorded root. A missing leaf is
    /// returned under its planned spelling; a redirected or ambiguous one is a
    /// typed refusal.
    pub fn resolve_leaf(
        &self,
        role: RootRole,
        relative: &RelativePath,
    ) -> Result<ResolvedSetting, crate::RootError> {
        let root_path = self.path(role).ok_or(crate::RootError::UnsupportedTarget(
            marduk_core::root_identity::UnsupportedReason::Configuration,
        ))?;
        let spelling = relative.as_str();
        if spelling.contains('/') || spelling.is_empty() {
            return Err(crate::RootError::UnsupportedTarget(
                marduk_core::root_identity::UnsupportedReason::Configuration,
            ));
        }
        self.verify()?;
        let leaf = existing_spelling(root_path, spelling)?;
        let path = root_path.join(&leaf);
        Ok(ResolvedSetting {
            root: role,
            relative: relative.clone(),
            leaf,
            path,
            parent: match role {
                RootRole::PluginSettings => self.plugins.clone(),
                RootRole::GameIni => self.ini.clone(),
                RootRole::Data | RootRole::GameRoot => {
                    return Err(crate::RootError::UnsupportedTarget(
                        marduk_core::root_identity::UnsupportedReason::Configuration,
                    ));
                }
            },
        })
    }
}

/// Bind both settings directories, refusing a missing, linked or unreadable
/// one. Nothing is created.
pub fn bind_settings(plugins: &Path, ini: &Path) -> Result<SettingsBinding, crate::RootError> {
    let plugins = ordinary_absolute(plugins)?;
    let ini = ordinary_absolute(ini)?;
    let plugins_identity = effects::directory_identity(&plugins)?;
    let ini_identity = effects::directory_identity(&ini)?;
    Ok(SettingsBinding {
        plugins_path: plugins,
        ini_path: ini,
        plugins: plugins_identity,
        ini: ini_identity,
    })
}

fn ordinary_absolute(path: &Path) -> Result<PathBuf, crate::RootError> {
    let absolute = std::path::absolute(path).map_err(|_| crate::RootError::TargetUnavailable)?;
    if absolute.components().any(|component| {
        !matches!(
            component,
            std::path::Component::Prefix(_)
                | std::path::Component::Normal(_)
                | std::path::Component::RootDir
        )
    }) {
        return Err(crate::RootError::UnsupportedTarget(
            marduk_core::root_identity::UnsupportedReason::Configuration,
        ));
    }
    Ok(absolute)
}

fn verify_root(path: &Path, expected: &RootIdentity) -> Result<(), crate::RootError> {
    let actual = effects::directory_identity(path)?;
    if &actual != expected {
        return Err(crate::RootError::TargetUnavailable);
    }
    Ok(())
}

/// Resolve one leaf under a single existing settings directory without binding
/// the other settings role. The live plugin view needs only the plugin side and
/// must not fail because the INI directory is missing. Nothing is created.
pub fn live_leaf(directory: &Path, name: &str) -> Result<PathBuf, crate::RootError> {
    let directory = ordinary_absolute(directory)?;
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return Err(crate::RootError::UnsupportedTarget(
            marduk_core::root_identity::UnsupportedReason::Configuration,
        ));
    }
    // Proves the directory exists and is an ordinary directory.
    effects::directory_identity(&directory)?;
    let leaf = existing_spelling(&directory, name)?;
    Ok(directory.join(leaf))
}

/// One ordinary spelling for `name` under `directory`.
///
/// Every case-insensitive match is counted, including an exact entry, so an
/// exact-plus-variant pair is ambiguous and refused. A single match keeps its
/// existing spelling; a leaf with no entry keeps the planned spelling.
fn existing_spelling(directory: &Path, name: &str) -> Result<String, crate::RootError> {
    let mut found = None;
    let entries = fs::read_dir(directory).map_err(|_| crate::RootError::TargetUnavailable)?;
    for entry in entries {
        let entry = entry.map_err(|_| crate::RootError::TargetUnavailable)?;
        let candidate = entry.file_name();
        let Some(candidate) = candidate.to_str() else {
            continue;
        };
        if candidate.eq_ignore_ascii_case(name) {
            if found.is_some() {
                return Err(crate::RootError::AmbiguousName);
            }
            found = Some(candidate.to_owned());
        }
    }
    Ok(found.unwrap_or_else(|| name.to_owned()))
}
