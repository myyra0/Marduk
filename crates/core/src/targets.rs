//! Validated logical target paths.
//!
//! Admission is deliberately narrower than filesystem support: slash-separated
//! portable ASCII with no reserved or malformed components. Native identity,
//! links and length limits are separate checks.

use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootRole {
    Data,
    /// The verified directory holding `plugins.txt`.
    PluginSettings,
    /// The verified directory holding the game INIs.
    GameIni,
    /// The installation directory for explicitly reviewed game-root files.
    GameRoot,
    /// The verified user-data directory of the selected game runtime.
    UserData,
}

impl RootRole {
    /// The durable token stored with a plan intent and operation step.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Data => "data",
            Self::PluginSettings => "plugin_settings",
            Self::GameIni => "game_ini",
            Self::GameRoot => "game_root",
            Self::UserData => "user_data",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        match token {
            "data" => Some(Self::Data),
            "plugin_settings" => Some(Self::PluginSettings),
            "game_ini" => Some(Self::GameIni),
            "game_root" => Some(Self::GameRoot),
            "user_data" => Some(Self::UserData),
            _ => None,
        }
    }

    pub fn is_settings(self) -> bool {
        matches!(self, Self::PluginSettings | Self::GameIni)
    }

    /// A reviewed file whose bytes the operation generates and publishes as a
    /// copy, with a displaced original. `UserData` is not a settings role.
    pub fn is_generated(self) -> bool {
        self == Self::UserData
    }

    /// Canonical sort identity; keeps ordering out of the public role type.
    pub(crate) fn canonical_key(self) -> u8 {
        match self {
            Self::Data => 0,
            Self::PluginSettings => 1,
            Self::GameIni => 2,
            Self::GameRoot => 3,
            Self::UserData => 4,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TargetFile {
    pub root: RootRole,
    pub relative: RelativePath,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelativePath(String);

impl RelativePath {
    /// Validate and preserve the spelling. Reports the first invalid component,
    /// zero-based.
    pub fn parse(spelling: &str) -> Result<Self, PathError> {
        if spelling.is_empty() {
            return Err(PathError::EmptyPath);
        }

        for (index, component) in spelling.split('/').enumerate() {
            if let Some(reason) = component_violation(component) {
                return Err(PathError::InvalidComponent { index, reason });
            }
        }

        Ok(Self(spelling.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

fn component_violation(component: &str) -> Option<PathViolation> {
    if component.is_empty() {
        return Some(PathViolation::Empty);
    }
    if component == "." || component == ".." {
        return Some(PathViolation::Dot);
    }
    if component.bytes().any(|byte| {
        !(0x20..=0x7e).contains(&byte)
            || matches!(byte, b'<' | b'>' | b':' | b'"' | b'\\' | b'|' | b'?' | b'*')
    }) {
        return Some(PathViolation::ForbiddenCharacter);
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return Some(PathViolation::TrailingDotOrSpace);
    }
    if is_reserved_device_name(component) {
        return Some(PathViolation::ReservedDeviceName);
    }
    None
}

fn is_reserved_device_name(component: &str) -> bool {
    let stem = component
        .split_once('.')
        .map_or(component, |(stem, _)| stem)
        .trim_end_matches(' ')
        .to_ascii_lowercase();

    matches!(
        stem.as_str(),
        "con" | "prn" | "aux" | "nul" | "conin$" | "conout$"
    ) || numbered_device(&stem, "com")
        || numbered_device(&stem, "lpt")
}

fn numbered_device(stem: &str, prefix: &str) -> bool {
    stem.strip_prefix(prefix)
        .is_some_and(|suffix| matches!(suffix.as_bytes(), [b'1'..=b'9']))
}

/// Report the first portable claim conflict among `(index, spelling, is_dir)`
/// entries as `(earlier index, later index)`.
///
/// Each spelling claims every component: a trailing component is a directory
/// when the entry is one and a file otherwise. ASCII-folded equivalence, mixed
/// parent spellings and file/directory overlaps conflict; the earliest earlier
/// witness is reported.
///
/// Claims live in a trie so a deep name stores each component once instead of
/// cloning every prefix. A directory-sized name budget therefore bounds the
/// claim map, not the number of prefixes times their length.
pub fn portable_name_conflict<'a>(
    entries: impl IntoIterator<Item = (usize, &'a str, bool)>,
) -> Result<(), (usize, usize)> {
    struct Claim {
        spelling: String,
        first: usize,
        is_dir: bool,
    }

    struct Node {
        children: HashMap<Box<[u8]>, usize>,
        claim: Claim,
    }

    fn fold(folded: &mut Vec<u8>, component: &str) {
        folded.clear();
        folded.extend(component.bytes().map(|byte| byte.to_ascii_lowercase()));
    }

    /// Claim one folded component below `parent`. The caller reuses `folded`
    /// so a lookup allocates nothing; only a new node stores its key once.
    fn claim(
        nodes: &mut Vec<Node>,
        parent: usize,
        component: &str,
        folded: &mut Vec<u8>,
        index: usize,
        is_dir: bool,
    ) -> Result<usize, (usize, usize)> {
        fold(folded, component);
        if let Some(&child) = nodes[parent].children.get(folded.as_slice()) {
            let existing = &nodes[child].claim;
            if existing.is_dir != is_dir || existing.spelling != component {
                return Err((existing.first, index));
            }
            return Ok(child);
        }

        let child = nodes.len();
        nodes.push(Node {
            children: HashMap::new(),
            claim: Claim {
                spelling: component.to_owned(),
                first: index,
                is_dir,
            },
        });
        nodes[parent]
            .children
            .insert(folded.as_slice().into(), child);
        Ok(child)
    }

    let mut nodes = Vec::new();
    nodes.push(Node {
        children: HashMap::new(),
        claim: Claim {
            spelling: String::new(),
            first: 0,
            is_dir: true,
        },
    });

    let mut folded = Vec::new();
    for (index, spelling, is_dir) in entries {
        let mut parent = 0;
        let mut components = spelling.split('/').peekable();
        while let Some(component) = components.next() {
            let is_dir = components.peek().is_some() || is_dir;
            let child = claim(&mut nodes, parent, component, &mut folded, index, is_dir)?;
            if components.peek().is_some() {
                parent = child;
            }
        }
    }
    Ok(())
}

#[derive(Debug)]
pub enum PathError {
    EmptyPath,
    InvalidComponent { index: usize, reason: PathViolation },
}

#[derive(Debug, PartialEq, Eq)]
pub enum PathViolation {
    Empty,
    Dot,
    ForbiddenCharacter,
    TrailingDotOrSpace,
    ReservedDeviceName,
}
