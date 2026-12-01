//! One-use selections for setup, import and relocation.
//!
//! The CLI names a path directly; the desktop shell only ever sees the opaque
//! [`SelectionId`] minted here. The owning module resolves the handle, so a
//! renderer can never supply a path, replay a handle or reuse one across
//! operations. Archive picks are opened immediately and consumed as a file
//! descriptor; installation picks keep their absolute spelling, so the native
//! binder sees any redirected link instead of validating its target; a
//! relocation pick names a destination that does not exist yet, so it binds no
//! identity.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::path::PathBuf;

use marduk_core::root_identity::RootIdentity;

use crate::{Code, WireError};

/// Why a native selection was recorded. A handle from one picker is never
/// accepted by the other operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Installation,
    Archive,
    Relocate,
    /// The config registration picker. Its handle is bound to the config
    /// title's layout when it is picked and is refused by ordinary setup.
    ConfigInstallation,
    GameConfig,
    ExternalProgram,
}

/// Trusted process-local handle. Only its decimal form crosses the IPC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SelectionId(u64);

impl SelectionId {
    pub fn parse(value: &str) -> Result<Self, WireError> {
        let digits = !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit());
        let canonical = value.len() == 1 || !value.starts_with('0');
        if !digits || !canonical {
            return Err(WireError::new(Code::InvalidRequest));
        }
        value
            .parse()
            .ok()
            .filter(|id| *id > 0 && *id <= i64::MAX as u64)
            .map(Self)
            .ok_or_else(|| WireError::new(Code::InvalidRequest))
    }

    /// The decimal value behind the handle.
    pub fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for SelectionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Where a setup or import input came from. The wire never carries this type;
/// each client decoder builds it from its own frozen argument shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    CliPath(PathBuf),
    Desktop(SelectionId),
}

/// Applies the argument rule every operation that accepts a CLI path or a
/// desktop handle shares: exactly one form is named, and a path must be
/// non-empty. The path may be a game directory or an archive; each caller
/// keeps its own extra rules on top.
pub(crate) fn from_arguments(
    path: Option<&str>,
    selection_id: Option<&str>,
) -> Result<Selection, WireError> {
    match (path, selection_id) {
        (Some(path), None) if !path.is_empty() => Ok(Selection::CliPath(path.into())),
        (None, Some(id)) => Ok(Selection::Desktop(SelectionId::parse(id)?)),
        _ => Err(WireError::new(Code::InvalidRequest)),
    }
}

/// A picked installation plus the identity pair verified when it was picked.
#[derive(Debug)]
pub(crate) struct PickedInstallation {
    pub game_key: String,
    pub path: PathBuf,
    pub installation: RootIdentity,
    pub data: RootIdentity,
    pub steam: Option<(PathBuf, u32)>,
}

#[derive(Debug)]
pub(crate) enum Source {
    Installation(PickedInstallation),
    Archive(File),
    Relocate(PathBuf),
    /// One existing native file retained by spelling. Config and program picks
    /// use it; the purpose recorded with the handle decides which one is which.
    PickedFile(PathBuf),
}

/// Bounds process memory if a client keeps opening pickers without consuming.
pub(crate) const MAX_SELECTIONS: usize = 32;

pub(crate) struct SelectionStore {
    next: u64,
    entries: BTreeMap<u64, Entry>,
}

struct Entry {
    purpose: Purpose,
    source: Source,
}

impl SelectionStore {
    pub(crate) fn new() -> Self {
        Self {
            next: 1,
            entries: BTreeMap::new(),
        }
    }

    pub(crate) fn insert_archive(&mut self, path: PathBuf) -> Result<SelectionId, WireError> {
        let source = Source::Archive(File::open(&path).map_err(|_| WireError::new(Code::Io))?);
        Ok(self.insert(Purpose::Archive, source))
    }

    pub(crate) fn insert_installation_for(
        &mut self,
        game_key: &str,
        path: PathBuf,
        installation: RootIdentity,
        data: RootIdentity,
        steam: Option<(PathBuf, u32)>,
    ) -> Result<SelectionId, WireError> {
        self.insert_installation_as(
            Purpose::Installation,
            game_key,
            path,
            installation,
            data,
            steam,
        )
    }

    pub(crate) fn insert_installation_as(
        &mut self,
        purpose: Purpose,
        game_key: &str,
        path: PathBuf,
        installation: RootIdentity,
        data: RootIdentity,
        steam: Option<(PathBuf, u32)>,
    ) -> Result<SelectionId, WireError> {
        let absolute = std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        Ok(self.insert(
            purpose,
            Source::Installation(PickedInstallation {
                game_key: game_key.to_owned(),
                path: absolute,
                installation,
                data,
                steam,
            }),
        ))
    }

    pub(crate) fn insert_picked_file(
        &mut self,
        purpose: Purpose,
        path: PathBuf,
    ) -> Result<SelectionId, WireError> {
        let absolute = std::path::absolute(&path).map_err(|_| WireError::new(Code::InvalidPath))?;
        Ok(self.insert(purpose, Source::PickedFile(absolute)))
    }

    pub(crate) fn insert_relocate(&mut self, path: PathBuf) -> SelectionId {
        self.insert(Purpose::Relocate, Source::Relocate(path))
    }

    fn insert(&mut self, purpose: Purpose, source: Source) -> SelectionId {
        if self.entries.len() >= MAX_SELECTIONS
            && let Some(oldest) = self.entries.keys().next().copied()
        {
            self.entries.remove(&oldest);
        }
        let id = self.next;
        self.next += 1;
        self.entries.insert(id, Entry { purpose, source });
        SelectionId(id)
    }

    pub(crate) fn take(
        &mut self,
        selection_id: SelectionId,
        purpose: Purpose,
    ) -> Result<Source, WireError> {
        let entry = self
            .entries
            .remove(&selection_id.0)
            .ok_or_else(|| WireError::new(Code::InvalidRequest))?;
        if entry.purpose != purpose {
            return Err(WireError::new(Code::InvalidRequest));
        }
        Ok(entry.source)
    }

    /// Drop every outstanding handle of one purpose.
    pub(crate) fn discard(&mut self, purpose: Purpose) {
        self.entries.retain(|_, entry| entry.purpose != purpose);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use marduk_core::root_identity::NativeIdentity;

    use super::*;

    fn root(id: u8) -> RootIdentity {
        RootIdentity::from_adapter_evidence(NativeIdentity::Windows {
            volume_serial: 1,
            file_id: [id; 16],
            creation_100ns: 1,
        })
    }

    #[test]
    fn handles_are_single_use() {
        let temp = tempfile::tempdir().unwrap();
        let game = temp.path().join("game");
        fs::create_dir(&game).unwrap();
        let mut store = SelectionStore::new();

        let id = store
            .insert_installation_for(
                marduk_games::DEFAULT_GAME_KEY,
                game.clone(),
                root(1),
                root(2),
                None,
            )
            .unwrap();
        match store.take(id, Purpose::Installation).unwrap() {
            Source::Installation(picked) => {
                assert_eq!(picked.path, std::path::absolute(&game).unwrap());
                assert_eq!((picked.installation, picked.data), (root(1), root(2)));
            }
            Source::Archive(_) | Source::Relocate(_) | Source::PickedFile(_) => {
                panic!("wrong source kind")
            }
        }
        assert_eq!(
            store.take(id, Purpose::Installation).unwrap_err(),
            WireError::new(Code::InvalidRequest)
        );
    }

    #[test]
    fn archive_selections_are_opened_before_the_handle_is_minted() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("mods.zip");
        fs::write(&archive, b"not a zip").unwrap();
        let mut store = SelectionStore::new();

        let id = store.insert_archive(archive).unwrap();
        assert!(matches!(
            store.take(id, Purpose::Archive).unwrap(),
            Source::Archive(_)
        ));
    }

    #[test]
    fn a_handle_is_bound_to_its_purpose() {
        let temp = tempfile::tempdir().unwrap();
        let archive = temp.path().join("mods.zip");
        fs::write(&archive, b"not a zip").unwrap();
        let mut store = SelectionStore::new();

        let id = store.insert_archive(archive).unwrap();
        assert_eq!(
            store.take(id, Purpose::Installation).unwrap_err(),
            WireError::new(Code::InvalidRequest)
        );
        // Consumed even by the refused attempt, so it cannot be replayed.
        assert!(store.take(id, Purpose::Archive).is_err());
    }

    #[test]
    fn from_arguments_accepts_exactly_one_form() {
        assert_eq!(
            from_arguments(Some("/games/morrowind"), None).unwrap(),
            Selection::CliPath(PathBuf::from("/games/morrowind"))
        );
        assert_eq!(
            from_arguments(None, Some("5")).unwrap(),
            Selection::Desktop(SelectionId::parse("5").unwrap())
        );
        // Whitespace is not empty, so it still names a path.
        assert_eq!(
            from_arguments(Some(" "), None).unwrap(),
            Selection::CliPath(PathBuf::from(" "))
        );
        for (path, selection_id) in [
            (None, None),
            (Some(""), None),
            (None, Some("")),
            (None, Some("abc")),
            (Some("/games/morrowind"), Some("5")),
            (Some(""), Some("5")),
        ] {
            assert_eq!(
                from_arguments(path, selection_id).unwrap_err(),
                WireError::new(Code::InvalidRequest),
                "{path:?} {selection_id:?}"
            );
        }
    }

    #[test]
    fn malformed_handles_are_refused() {
        for id in ["", "0", "01", "-1", "1.0", "9223372036854775808"] {
            assert!(
                matches!(SelectionId::parse(id), Err(ref error) if error.code == Code::InvalidRequest),
                "{id}"
            );
        }
        assert!(SelectionId::parse("9007199254740993").is_ok());
    }

    #[test]
    fn record_count_stays_bounded() {
        let temp = tempfile::tempdir().unwrap();
        let mut store = SelectionStore::new();
        let mut ids = Vec::new();
        for index in 0..=MAX_SELECTIONS {
            let archive = temp.path().join(format!("{index}.zip"));
            fs::write(&archive, b"not a zip").unwrap();
            ids.push(store.insert_archive(archive).unwrap());
        }
        assert!(store.take(ids[0], Purpose::Archive).is_err());
        assert!(
            store
                .take(ids.last().copied().unwrap(), Purpose::Archive)
                .is_ok()
        );
    }
}
