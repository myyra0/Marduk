//! Import policies carried by bundled catalogue data.
//!
//! A data rule is values only. A code-backed family registers one named
//! transform: a function plus the preset and Data root it admits. Neither form
//! is selected by a title or family key.

use std::collections::HashSet;

use marduk_core::targets::{RelativePath, portable_name_conflict};

use crate::features::layout::{LayoutError, LayoutMapping, MappedLayout};
use crate::title::TitleSource;
use crate::titles::Preset;

/// One archive-root basename rule with values interned from the catalogue.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RootSuffix {
    pub(crate) suffix: &'static str,
    pub(crate) directory: &'static str,
    pub(crate) lowercase: bool,
}

impl RootSuffix {
    /// The destination for an archive-root file with this suffix, or `None`
    /// when the spelling does not match. Matching is ASCII-insensitive; the
    /// stem keeps its spelling, and the configured suffix is written only when
    /// lowercase canonicalization is selected.
    pub(crate) fn target_name(&self, basename: &str) -> Option<String> {
        let split = basename.len().checked_sub(self.suffix.len())?;
        let tail = basename.get(split..)?;
        if !tail.eq_ignore_ascii_case(self.suffix) {
            return None;
        }
        let name = if self.lowercase {
            format!("{}{}", &basename[..split], self.suffix.to_ascii_lowercase())
        } else {
            basename.to_owned()
        };
        Some(format!("{}/{}", self.directory, name))
    }

    fn retarget(
        &self,
        entries: &[RelativePath],
    ) -> Result<Vec<(usize, RelativePath)>, LayoutError> {
        let mut updates = Vec::new();
        for (source, entry) in entries.iter().enumerate() {
            let Some(name) = single_component(entry) else {
                continue;
            };
            let Some(destination) = self.target_name(name) else {
                continue;
            };
            updates.push((
                source,
                RelativePath::parse(&destination).map_err(|_| LayoutError::InvalidPath)?,
            ));
        }
        Ok(updates)
    }
}

/// The owned form a document declares before its strings are interned.
#[derive(Clone, Debug)]
pub(crate) enum ImportLayoutSpec {
    RootSuffix {
        suffix: String,
        directory: String,
        lowercase: bool,
        label: LayoutMapping,
    },
    Named(&'static NamedTransform),
}

/// Validate a data rule's values. The object form is data, not a language: the
/// rule name is fixed and every target value is checked here.
pub(crate) fn root_suffix_spec(
    suffix: &str,
    directory: &str,
    lowercase: bool,
    label: LayoutMapping,
    effective_data: &str,
) -> Result<ImportLayoutSpec, String> {
    let one_component = suffix.strip_prefix('.').is_some()
        && suffix.len() > 1
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'.');
    if !one_component {
        return Err("import_layout: `suffix` must be one dot-prefixed portable component".into());
    }
    if RelativePath::parse(directory).is_err() {
        return Err("import_layout: `directory` must be a relative portable path".into());
    }
    if label == LayoutMapping::ReframeworkLua
        && (effective_data != "install"
            || suffix != ".lua"
            || directory != "reframework/autorun"
            || !lowercase)
    {
        return Err(
            "import_layout: `reframework_lua` requires install, `.lua`, `reframework/autorun` and lowercase"
                .into(),
        );
    }
    Ok(ImportLayoutSpec::RootSuffix {
        suffix: suffix.to_owned(),
        directory: directory.to_owned(),
        lowercase,
        label,
    })
}

/// Indexed destination changes produced by a named transform.
pub(crate) type Retarget = fn(&[RelativePath]) -> Result<Vec<(usize, RelativePath)>, LayoutError>;

/// A code-backed transform registered by its family module.
#[derive(Clone, Copy, Debug)]
pub(crate) struct NamedTransform {
    pub(crate) token: &'static str,
    pub(crate) preset: Preset,
    pub(crate) required_data: &'static str,
    pub(crate) label: LayoutMapping,
    pub(crate) retarget: Retarget,
}

/// A frozen import policy on one title.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ImportLayout {
    RootSuffix {
        rule: RootSuffix,
        label: LayoutMapping,
    },
    Named(&'static NamedTransform),
}

impl ImportLayout {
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
        let (label, updates) = match self {
            Self::RootSuffix { rule, label } => (*label, rule.retarget(entries)?),
            Self::Named(transform) => (transform.label, (transform.retarget)(entries)?),
        };

        let mut changed = false;
        let mut seen = HashSet::with_capacity(updates.len());
        for (source, target) in updates {
            if !seen.insert(source) {
                return Err(LayoutError::InvalidPath);
            }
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
        layout.mapping = label;
        Ok(layout)
    }
}

fn single_component(path: &RelativePath) -> Option<&str> {
    let mut components = path.as_str().split('/');
    let only = components.next()?;
    components.next().is_none().then_some(only)
}

const BEPINEX_PLUGINS: NamedTransform = NamedTransform {
    token: "bepinex_plugins",
    preset: Preset::UnityBepInEx,
    required_data: "install",
    label: LayoutMapping::FamilyLayout,
    retarget: crate::features::unity_bepinex::route_explicit_plugins,
};

/// Every named transform a bundled document may select.
pub(crate) static TRANSFORMS: &[NamedTransform] = &[BEPINEX_PLUGINS];

/// Select a named transform for one bundled definition. The token must match
/// exactly, and the definition's preset and effective Data root must equal the
/// registration's own declaration: the token alone grants nothing.
pub(crate) fn resolve_transform(
    token: &str,
    source: TitleSource,
    preset: Preset,
    effective_data: &str,
) -> Result<&'static NamedTransform, String> {
    let transform = TRANSFORMS
        .iter()
        .find(|transform| transform.token == token)
        .ok_or_else(|| format!("import_layout: unknown transform `{token}`"))?;
    if source != TitleSource::Builtin {
        return Err("import_layout: bundled titles only".into());
    }
    if transform.preset != preset {
        return Err(format!(
            "import_layout: `{token}` does not admit this preset"
        ));
    }
    if transform.required_data != effective_data {
        return Err(format!(
            "import_layout: `{token}` requires a `{}` data root",
            transform.required_data
        ));
    }
    Ok(transform)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_RULE: RootSuffix = RootSuffix {
        suffix: ".lua",
        directory: "reframework/autorun",
        lowercase: true,
    };

    fn mapped(entries: &[&str]) -> Result<MappedLayout, LayoutError> {
        let entries: Vec<RelativePath> = entries
            .iter()
            .map(|entry| RelativePath::parse(entry).unwrap())
            .collect();
        let layout = crate::features::layout::map_layout(&entries)?;
        ImportLayout::RootSuffix {
            rule: TEST_RULE,
            label: LayoutMapping::ReframeworkLua,
        }
        .apply(&entries, layout)
    }

    #[test]
    fn a_route_that_duplicates_an_exact_final_target_refuses() {
        assert_eq!(
            mapped(&["start.LUA", "reframework/autorun/start.lua"]),
            Err(LayoutError::InvalidPath)
        );
    }

    #[test]
    fn transforms_are_well_formed() {
        let mut tokens = HashSet::new();
        for transform in TRANSFORMS {
            assert!(!transform.token.is_empty(), "empty token");
            assert!(
                tokens.insert(transform.token.to_ascii_lowercase()),
                "case-folded token overlap: {}",
                transform.token
            );
            assert!(
                !transform.required_data.is_empty()
                    && RelativePath::parse(transform.required_data).is_ok(),
                "unparseable data root: {}",
                transform.required_data
            );
        }
    }
}
