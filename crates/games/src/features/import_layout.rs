//! Static import policy registrations.
//!
//! A bundled title selects at most one registration. A data rule is compiled
//! data, not a JSON language: the archive-root basename suffix and its
//! Data-relative destination directory are fixed here.

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, portable_name_conflict};

use crate::features::layout::{LayoutError, LayoutMapping, MappedLayout};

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
/// the RE classifier. The routed file keeps the spelling the archive declared.
pub(crate) const RE_LUA_RULE: RootSuffix = RootSuffix {
    suffix: ".lua",
    directory: "reframework/autorun",
    canonicalize_suffix: false,
};

const RE_LUA_RULES: &[RootSuffix] = &[RE_LUA_RULE];

pub(crate) static RE_ENGINE_LUA: ImportLayoutPolicy = ImportLayoutPolicy {
    label: LayoutMapping::ReframeworkLua,
    transform: Transform::RootSuffix(RE_LUA_RULES),
};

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
}
