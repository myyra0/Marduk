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
    Unimplemented,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reverse {
    Restore(Vec<u8>),
    Remove,
}

/// Given a recorded exact write, plan its reversal without touching files.
pub fn reverse(
    _owned: &Effect,
    _current_scope: Scope,
    _current_target: &Target,
    _current_bytes: Option<&[u8]>,
) -> Result<Reverse, Refusal> {
    Err(Refusal::Unimplemented)
}
