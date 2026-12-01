//! Static import policy registrations.
//!
//! A bundled title selects at most one registration. A data rule is compiled
//! data, not a JSON language: the archive-root basename suffix and its
//! Data-relative destination directory are fixed here.

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, portable_name_conflict};

use crate::features::layout::{LayoutError, LayoutMapping, MappedLayout};
use crate::title::TitleSource;
use crate::titles::Preset;

/// One archive-root basename rule.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RootSuffix {
    pub suffix: &'static str,
    pub directory: &'static str,
    pub canonicalize_suffix: bool,
}

impl RootSuffix {
    /// The destination for an archive-root file with this suffix, or `None`
    /// when the spelling does not match. Matching is ASCII-insensitive; the
    /// stem keeps its spelling, and the configured suffix is written only when
    /// canonicalization is selected.
    pub(crate) fn target_name(&self, basename: &str) -> Option<String> {
        let split = basename.len().checked_sub(self.suffix.len())?;
        let tail = basename.get(split..)?;
        if !tail.eq_ignore_ascii_case(self.suffix) {
            return None;
        }
        let name = if self.canonicalize_suffix {
            format!("{}{}", &basename[..split], self.suffix)
        } else {
            basename.to_owned()
        };
        Some(format!("{}/{}", self.directory, name))
    }
}

/// The operation form a registration applies after the generic layout.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Transform {
    RootSuffix(&'static [RootSuffix]),
}

/// A family-wide import policy declared by bundled catalogue data. It never
/// adds authority beyond the declared route.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ImportLayoutPolicy {
    /// The catalogue spelling that selects this registration.
    pub token: &'static str,
    /// The one preset whose definitions this policy admits.
    pub preset: Preset,
    /// The effective Data root the definition must declare.
    pub required_data: &'static str,
    pub label: LayoutMapping,
    pub transform: Transform,
}

impl ImportLayoutPolicy {
    /// Retarget admitted entries after a generic layout. Only destination
    /// indexes change: entries are neither filtered, reordered nor read.
    pub(crate) fn apply(
        &self,
        entries: &[RelativePath],
        mut layout: MappedLayout,
    ) -> Result<MappedLayout, LayoutError> {
        if layout.mapping != LayoutMapping::None {
            return Ok(layout);
        }
        let mut changed = false;
        match self.transform {
            Transform::RootSuffix(rules) => {
                for (source, entry) in entries.iter().enumerate() {
                    let Some(name) = single_component(entry) else {
                        continue;
                    };
                    let Some(destination) = rules.iter().find_map(|rule| rule.target_name(name))
                    else {
                        continue;
                    };
                    let target =
                        RelativePath::parse(&destination).map_err(|_| LayoutError::InvalidPath)?;
                    let file = layout
                        .files
                        .iter_mut()
                        .find(|file| file.source == source)
                        .ok_or(LayoutError::InvalidPath)?;
                    if file.target != target {
                        file.target = target;
                        changed = true;
                    }
                }
            }
        }
        if !changed {
            return Ok(layout);
        }
        // The shared trie deliberately accepts an identical spelling, because
        // archive admission already rejects exact raw duplicates. A route can
        // still duplicate an untouched target exactly, which staging would
        // only detect later; the mapper owns that collision.
        let mut exact = HashSet::with_capacity(layout.files.len());
        if layout
            .files
            .iter()
            .any(|file| !exact.insert(file.target.as_str()))
        {
            return Err(LayoutError::InvalidPath);
        }
        portable_name_conflict(
            layout
                .files
                .iter()
                .map(|file| (file.source, file.target.as_str(), false)),
        )
        .map_err(|_| LayoutError::InvalidPath)?;
        layout.mapping = self.label;
        Ok(layout)
    }
}

fn single_component(path: &RelativePath) -> Option<&str> {
    let mut components = path.as_str().split('/');
    let only = components.next()?;
    components.next().is_none().then_some(only)
}

/// The reviewed REFramework autorun rule, shared by the import registration and
/// the RE classifier. The routed file keeps its stem and takes the canonical
/// route suffix spelling.
pub(crate) const RE_LUA_RULE: RootSuffix = RootSuffix {
    suffix: ".lua",
    directory: "reframework/autorun",
    canonicalize_suffix: true,
};

const RE_LUA_RULES: &[RootSuffix] = &[RE_LUA_RULE];

pub(crate) static RE_ENGINE_LUA: ImportLayoutPolicy = ImportLayoutPolicy {
    token: "reframework_lua",
    preset: Preset::ReEngine,
    required_data: "install",
    label: LayoutMapping::ReframeworkLua,
    transform: Transform::RootSuffix(RE_LUA_RULES),
};

/// Every registration a bundled document may select.
pub(crate) static REGISTRATIONS: &[ImportLayoutPolicy] = &[RE_ENGINE_LUA];

/// Select a registration for one bundled definition. The token must match
/// exactly, and the definition's preset and effective Data root must equal the
/// registration's own declaration: the token alone grants nothing.
pub(crate) fn resolve(
    token: &str,
    source: TitleSource,
    preset: Preset,
    effective_data: &str,
) -> Result<&'static ImportLayoutPolicy, String> {
    let registration = REGISTRATIONS
        .iter()
        .find(|registration| registration.token == token)
        .ok_or_else(|| format!("import_layout: unknown layout `{token}`"))?;
    if source != TitleSource::Builtin {
        return Err("import_layout: bundled titles only".into());
    }
    if registration.preset != preset {
        return Err(format!(
            "import_layout: `{token}` does not admit this preset"
        ));
    }
    if registration.required_data != effective_data {
        return Err(format!(
            "import_layout: `{token}` requires a `{}` data root",
            registration.required_data
        ));
    }
    Ok(registration)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(entries: &[&str]) -> Result<MappedLayout, LayoutError> {
        let entries: Vec<RelativePath> = entries
            .iter()
            .map(|entry| RelativePath::parse(entry).unwrap())
            .collect();
        let layout = crate::features::layout::map_layout(&entries)?;
        RE_ENGINE_LUA.apply(&entries, layout)
    }

    #[test]
    fn a_route_that_duplicates_an_exact_final_target_refuses() {
        assert_eq!(
            mapped(&["start.LUA", "reframework/autorun/start.LUA"]),
            Err(LayoutError::InvalidPath)
        );
    }

    #[test]
    fn registrations_are_well_formed() {
        let mut tokens = HashSet::new();
        for registration in REGISTRATIONS {
            assert!(!registration.token.is_empty(), "empty token");
            assert!(
                tokens.insert(registration.token.to_ascii_lowercase()),
                "case-folded token overlap: {}",
                registration.token
            );
            assert!(
                !registration.required_data.is_empty()
                    && RelativePath::parse(registration.required_data).is_ok(),
                "unparseable data root: {}",
                registration.required_data
            );
            let Transform::RootSuffix(rules) = registration.transform;
            let mut suffixes = HashSet::new();
            let mut directories = HashSet::new();
            for rule in rules {
                assert!(
                    rule.suffix.starts_with('.') && rule.suffix.len() > 1 && rule.suffix.is_ascii(),
                    "invalid suffix: {}",
                    rule.suffix
                );
                assert!(
                    suffixes.insert(rule.suffix.to_ascii_lowercase()),
                    "case-folded suffix overlap: {}",
                    rule.suffix
                );
                assert!(
                    RelativePath::parse(rule.directory).is_ok(),
                    "unparseable directory: {}",
                    rule.directory
                );
                assert!(
                    directories.insert(rule.directory.to_ascii_lowercase()),
                    "case-folded directory overlap: {}",
                    rule.directory
                );
            }
        }
    }
}
