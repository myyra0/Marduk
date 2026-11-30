//! Pure P18 planning surface; oracle and source decisions are in
//! `tests/local_strategies.rs` and `docs/research/game-family-local-strategies.md`.

use marduk_core::targets::RelativePath;

pub mod dao;
pub mod darktide;
pub mod hades;
pub mod ja3;
pub mod kcd;
pub mod lml;
pub mod nms;
pub mod redmod;
pub mod rimworld;
pub mod seven_days;
pub mod shimloader;
pub mod sims;
pub mod smapi;
pub mod ue_consumers;
pub mod witcher3;
pub mod zomboid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Runtime {
    Windows,
    NativeLinux,
    Proton,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope {
    pub installation: u64,
    pub profile: u64,
    pub view: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Variant {
    pub app: Option<u32>,
    pub executable: RelativePath,
    pub runtime: Runtime,
    pub revision: [u8; 32],
    pub scope: Scope,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Root {
    Install,
    Documents,
    LocalLow,
    Roaming,
    NativeConfig,
    UserCache,
    Private,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub root: Root,
    pub path: RelativePath,
}

#[derive(Clone, Debug)]
pub struct Baseline<'a> {
    pub scope: Scope,
    pub target: Target,
    pub bytes: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    pub reviewed: &'a Variant,
    pub current: &'a Variant,
    pub baselines: &'a [Baseline<'a>],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoaderReview<T> {
    pub scope: Scope,
    pub revision: [u8; 32],
    pub selected: T,
}

#[derive(Clone, Debug)]
pub struct Member<'a> {
    pub path: RelativePath,
    pub metadata: Option<&'a [u8]>,
}

#[derive(Clone, Copy, Debug)]
pub struct Package<'a> {
    pub id: &'a str,
    pub enabled: bool,
    pub members: &'a [Member<'a>],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Placement {
    pub package: String,
    pub source: RelativePath,
    pub target: Target,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Effect {
    pub scope: Scope,
    pub target: Target,
    pub original: Option<Vec<u8>>,
    pub written: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan<I = ()> {
    pub files: Vec<Placement>,
    pub effects: Vec<Effect>,
    pub intent: I,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refusal {
    WrongVariant,
    StaleVariant,
    WrongScope,
    MissingLoader,
    InvalidPackage,
    ProtectedMember,
    ExternalImport,
    Collision,
    MissingBaseline,
    OutputChanged,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reverse {
    Restore(Vec<u8>),
    Remove,
}

/// Given a recorded exact write, plan its reversal without touching files.
pub fn reverse(
    owned: &Effect,
    current_scope: Scope,
    current_target: &Target,
    current_bytes: Option<&[u8]>,
) -> Result<Reverse, Refusal> {
    if current_scope != owned.scope || current_target != &owned.target {
        return Err(Refusal::WrongScope);
    }
    if current_bytes != Some(owned.written.as_slice()) {
        return Err(Refusal::OutputChanged);
    }
    match &owned.original {
        Some(original) => Ok(Reverse::Restore(original.clone())),
        None => Ok(Reverse::Remove),
    }
}

pub(crate) fn rel(spelling: &str) -> Result<RelativePath, Refusal> {
    RelativePath::parse(spelling).map_err(|_| Refusal::InvalidPackage)
}

pub(crate) fn join(base: &str, rest: &str) -> Result<RelativePath, Refusal> {
    match (base.is_empty(), rest.is_empty()) {
        (_, true) => rel(base),
        (true, false) => rel(rest),
        (false, false) => rel(&format!("{base}/{rest}")),
    }
}

/// Marker files define a unit directory. The install root is also a unit and
/// is named after the package so every generated target has a real component.
pub(crate) fn manifest_units(package: &Package<'_>, marker: &str) -> Vec<(String, String)> {
    let mut units = Vec::new();
    for member in package.members {
        if !member.path.as_str().ends_with(marker) {
            continue;
        }
        let mut directory = member.path.as_str();
        for _ in 0..marker.split('/').count() {
            directory = directory.rsplit_once('/').map_or("", |(parent, _)| parent);
        }
        if units.iter().any(|(candidate, _)| candidate == directory) {
            continue;
        }
        let name = directory
            .rsplit('/')
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(package.id)
            .to_owned();
        units.push((directory.to_owned(), name));
    }
    units
}

/// Decode required text strictly; a malformed baseline is refused rather than
/// silently merged through replacement characters.
pub(crate) fn text(bytes: &[u8]) -> Result<&str, Refusal> {
    std::str::from_utf8(bytes).map_err(|_| Refusal::InvalidPackage)
}

pub(crate) fn parent(path: &RelativePath) -> Option<&str> {
    path.as_str().rsplit_once('/').map(|(parent, _)| parent)
}

pub(crate) fn file_name(path: &RelativePath) -> &str {
    path.as_str().rsplit('/').next().unwrap_or("")
}

pub(crate) fn extension(path: &RelativePath) -> Option<String> {
    file_name(path)
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
}

pub(crate) fn components(path: &RelativePath) -> Vec<&str> {
    path.as_str().split('/').collect()
}

/// Strip a leading component-wise prefix, returning what follows the slash.
pub(crate) fn strip_prefix<'a>(path: &'a RelativePath, prefix: &str) -> Option<&'a str> {
    let spelling = path.as_str();
    if spelling == prefix {
        return Some("");
    }
    spelling.strip_prefix(prefix)?.strip_prefix('/')
}

pub(crate) fn starts_with(path: &RelativePath, prefix: &str) -> bool {
    strip_prefix(path, prefix).is_some()
}

pub(crate) fn check(context: &Context<'_>) -> Result<(), Refusal> {
    let reviewed = context.reviewed;
    let current = context.current;
    if reviewed.app != current.app
        || reviewed.executable != current.executable
        || reviewed.runtime != current.runtime
    {
        return Err(Refusal::WrongVariant);
    }
    if reviewed.scope != current.scope {
        return Err(Refusal::WrongScope);
    }
    if reviewed.revision != current.revision {
        return Err(Refusal::StaleVariant);
    }
    if context
        .baselines
        .iter()
        .any(|row| row.scope != reviewed.scope)
    {
        return Err(Refusal::WrongScope);
    }
    Ok(())
}

pub(crate) fn check_loader<T>(
    review: &LoaderReview<T>,
    context: &Context<'_>,
) -> Result<(), Refusal> {
    if review.scope != context.reviewed.scope {
        return Err(Refusal::WrongScope);
    }
    if review.revision != context.reviewed.revision {
        return Err(Refusal::StaleVariant);
    }
    Ok(())
}

pub(crate) fn baseline<'a>(
    context: &Context<'a>,
    root: Root,
    path: &str,
) -> Option<&'a Baseline<'a>> {
    let path = rel(path).ok()?;
    let wanted = Target { root, path };
    context.baselines.iter().find(|row| row.target == wanted)
}

pub(crate) fn effect(
    context: &Context<'_>,
    root: Root,
    path: &str,
    original: Option<&[u8]>,
    written: Vec<u8>,
) -> Result<Effect, Refusal> {
    Ok(Effect {
        scope: context.reviewed.scope,
        target: Target {
            root,
            path: rel(path)?,
        },
        original: original.map(<[u8]>::to_vec),
        written,
    })
}

pub(crate) fn place(
    package: &Package<'_>,
    member: &Member<'_>,
    root: Root,
    path: RelativePath,
) -> Placement {
    Placement {
        package: package.id.to_owned(),
        source: member.path.clone(),
        target: Target { root, path },
    }
}

/// First `<tag>` or `<tag attr...>` attribute value, without an XML dependency.
pub(crate) fn attribute<'a>(text: &'a str, attribute: &str) -> Option<&'a str> {
    let marker = format!("{attribute}=\"");
    let start = text.find(&marker)? + marker.len();
    let rest = &text[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

pub(crate) fn element_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = text.find(&open)? + open.len();
    let rest = &text[start..];
    let end = rest.find(&close)?;
    Some(&rest[..end])
}
