//! Games-owned Bethesda policy; scoped reads and checked publication are caller responsibilities.

use marduk_core::targets::RelativePath;

use super::plugins_txt;

pub use super::ini::files as ini_files;
pub use super::plugins_txt::bethesda::{ESL_FLAG, FlagEdit, FlagSkip, PluginVariant, edit_flag};
pub use super::plugins_txt::{
    Generated, LiveEntry, LivePlugins, LoadOrderEntry, ManagedPlugin, PluginError, PluginFacts,
    flag_variant, implicit_plugins,
};
pub use crate::saves::{SaveLocationRequest, save_entries, save_locations};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginText {
    ActiveOnly,
    Starred,
}

impl PluginText {
    pub fn read(self, bytes: &[u8]) -> Result<LivePlugins, PluginError> {
        match self {
            Self::ActiveOnly => Err(PluginError::UnsupportedTarget),
            Self::Starred => plugins_txt::parse_plugins_txt(bytes),
        }
    }

    pub fn generate(
        self,
        order: &[LoadOrderEntry],
        managed: &[ManagedPlugin],
        live: &LivePlugins,
        implicit: &[String],
    ) -> Result<Generated, PluginError> {
        match self {
            Self::ActiveOnly => Err(PluginError::UnsupportedTarget),
            Self::Starred => plugins_txt::generate_plugins_txt(order, managed, live, implicit),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderSource {
    Text,
    Timestamps,
    TextUnlessTestFiles,
}

impl OrderSource {
    /// Resolve one order block from live activation, installed names/mtimes and the scoped INI.
    /// The caller supplies mtimes in a common unit. No filesystem or loose-priority input.
    pub fn resolve(
        self,
        _live: &[LiveEntry],
        _installed: &[(&str, u64)],
        _ini: Option<&[u8]>,
    ) -> Result<Vec<LoadOrderEntry>, PluginError> {
        Err(PluginError::UnsupportedTarget)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginHeader {
    ClassicTes4,
    ModernTes4,
}

impl PluginHeader {
    pub fn read(self, bytes: &[u8]) -> Result<PluginFacts, PluginError> {
        match self {
            Self::ClassicTes4 => Err(PluginError::UnsupportedTarget),
            Self::ModernTes4 => plugins_txt::read_plugin_facts(bytes),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CccSource {
    Install,
    DocumentsThenInstall,
}

impl CccSource {
    /// Select from already scoped files. `None` means absent, not unreadable.
    pub fn select<'a>(
        self,
        _documents: Option<&'a [u8]>,
        install: Option<&'a [u8]>,
    ) -> Option<&'a [u8]> {
        match self {
            Self::Install => install,
            Self::DocumentsThenInstall => None,
        }
    }
}

/// Parse manifest entries without extending them with a title's base masters.
pub fn read_ccc(_bytes: &[u8]) -> Result<Vec<String>, PluginError> {
    Err(PluginError::UnsupportedTarget)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveFormat {
    Bsa,
    Ba2,
}

/// Classify an admitted path as a candidate, without inspecting its payload or predicting load order.
pub fn archive_source(_allowed: &[ArchiveFormat], _path: &RelativePath) -> Option<ArchiveFormat> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DummyBsa {
    pub name: &'static str,
    pub version: u32,
    pub backdate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidationRule<'a> {
    RedirectBsa {
        key: &'static str,
        dummy: DummyBsa,
    },
    LooseFiles,
    SyncArchiveList {
        key: &'static str,
        previously_managed: &'a [&'a str],
        selected: &'a [&'a str],
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidationEdit {
    pub ini: Vec<u8>,
    pub dummy: Option<DummyBsa>,
}

/// Plan the INI byte replacement and any dummy archive requirement without publishing either.
pub fn plan_invalidation(
    _rule: InvalidationRule<'_>,
    _ini: &[u8],
) -> Result<InvalidationEdit, PluginError> {
    Err(PluginError::UnsupportedTarget)
}
