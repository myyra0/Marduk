//! Registered mod folders as the deployment input.
//!
//! A mod's payload is the directory itself: `mods/<modId>/<Data-relative path>`.
//! The inventory walks the enabled registered folders with no-follow directory
//! and regular-leaf checks and seals the exact set of relative spellings it
//! reviewed, so a file added or removed after review is a stale plan rather
//! than a silently different deployment.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

use marduk_core::ids::ModId;
use marduk_core::targets::{RelativePath, RootRole, TargetFile};
use sha2::{Digest, Sha256};

pub(crate) const MODS_DIR: &str = "mods";

/// One refusal of the live folder reader. Every variant is a refusal, never an
/// empty successful scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModFolderError {
    /// The `mods/` root or a registered folder is missing.
    Unavailable,
    /// A registered folder no longer matches its recorded identity, or a path
    /// is a link or special object.
    Rebound,
    /// An entry cannot be represented as a portable target path.
    InvalidPath,
    Io,
}

#[derive(Debug)]
pub(crate) struct ModInventory {
    pub manifests: BTreeMap<ModId, Vec<TargetFile>>,
    /// Deterministic seal over the reviewed mod IDs and path spellings.
    pub seal: [u8; 32],
}

/// Read every enabled registered folder.
#[cfg(test)]
pub(crate) fn read_inventory(
    root_handle: &File,
    registered: &[(u64, Vec<u8>)],
) -> Result<ModInventory, ModFolderError> {
    read_inventory_hidden(root_handle, registered, &BTreeSet::new())
}

/// Read enabled folders while omitting exactly the journal-owned artifact
/// spellings. A pending cleanup pre-image is not mod payload.
pub(crate) fn read_inventory_hidden(
    root_handle: &File,
    registered: &[(u64, Vec<u8>)],
    hidden: &BTreeSet<(u64, String)>,
) -> Result<ModInventory, ModFolderError> {
    let mut manifests = BTreeMap::new();
    if !registered.is_empty() {
        // The handle proves `mods/` exists and is a no-follow directory. The
        // inventory walk below is path-based after each folder's recorded
        // identity is re-proved.
        let _mods = marduk_platform::open_private_child_directory_existing(root_handle, MODS_DIR)
            .map_err(|_| ModFolderError::Unavailable)?;
        let mods_path = marduk_platform::private_child_path(root_handle, MODS_DIR)
            .map_err(|_| ModFolderError::Unavailable)?;
        for (id, identity) in registered {
            let path = mods_path.join(id.to_string());
            verify_registered(&path, identity)?;
            let mut files = Vec::new();
            walk(&path, *id, hidden, &mut Vec::new(), &mut files)?;
            files.sort_by(|left, right| left.relative.as_str().cmp(right.relative.as_str()));
            manifests.insert(ModId::new(*id), files);
        }
    }
    let seal = seal(&manifests);
    Ok(ModInventory { manifests, seal })
}

fn verify_registered(path: &Path, identity: &[u8]) -> Result<(), ModFolderError> {
    let expected =
        crate::operation_journal::decode_root(identity).map_err(|_| ModFolderError::Rebound)?;
    let actual = marduk_platform::effects::directory_identity(path)
        .map_err(|_| ModFolderError::Unavailable)?;
    if actual != expected {
        return Err(ModFolderError::Rebound);
    }
    Ok(())
}

fn walk(
    directory: &Path,
    mod_id: u64,
    hidden: &BTreeSet<(u64, String)>,
    components: &mut Vec<String>,
    out: &mut Vec<TargetFile>,
) -> Result<(), ModFolderError> {
    let mut entries: Vec<_> = fs::read_dir(directory)
        .map_err(|_| ModFolderError::Io)?
        .map(|entry| entry.map_err(|_| ModFolderError::Io))
        .collect::<Result<_, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| ModFolderError::InvalidPath)?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(|_| ModFolderError::Io)?;
        let file_type = metadata.file_type();
        components.push(name);
        let joined = components.join("/");
        let relative = RelativePath::parse(&joined).map_err(|_| ModFolderError::InvalidPath)?;
        if file_type.is_symlink() {
            return Err(ModFolderError::Rebound);
        }
        if file_type.is_dir() {
            walk(&entry.path(), mod_id, hidden, components, out)?;
        } else if file_type.is_file() {
            if (components.len() == 1 && components[0].eq_ignore_ascii_case("meta.ini"))
                || hidden.contains(&(mod_id, joined.clone()))
            {
                components.pop();
                continue;
            }
            out.push(TargetFile {
                root: RootRole::Data,
                relative,
            });
        } else {
            // A device, socket or other special object is never admitted.
            return Err(ModFolderError::Rebound);
        }
        components.pop();
    }
    Ok(())
}

/// The seal the preview records and Apply re-observes.
pub fn seal(manifests: &BTreeMap<ModId, Vec<TargetFile>>) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(b"marduk-inventory-v1");
    for (mod_id, manifest) in manifests {
        digest.update(mod_id.get().to_le_bytes());
        let mut paths: Vec<&str> = manifest.iter().map(|file| file.relative.as_str()).collect();
        paths.sort_unstable();
        paths.dedup();
        for path in paths {
            digest.update((path.len() as u64).to_le_bytes());
            digest.update(path.as_bytes());
        }
    }
    digest.finalize().into()
}

/// The exact source path of one reviewed winner inside its registered folder.
pub(crate) fn source_path(root: &Path, mod_id: u64, relative: &str) -> PathBuf {
    let mut path = root.join(MODS_DIR).join(mod_id.to_string());
    for component in relative.split('/') {
        path.push(component);
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn inventory_refuses_unbound_or_ambiguous_sources() {
        let temp = root();
        let root = temp.path();
        let handle = marduk_platform::open_private_directory(root).unwrap();
        let mods = marduk_platform::open_private_child_directory(&handle, MODS_DIR).unwrap();
        let _ = mods;
        let directory = root.join(MODS_DIR).join("4");
        fs::create_dir_all(directory.join("textures")).unwrap();
        fs::write(directory.join("textures/a.dds"), b"a").unwrap();
        let identity = crate::operation_journal::encode_root(
            &marduk_platform::effects::directory_identity(&directory).unwrap(),
        );

        let inventory = read_inventory(&handle, &[(4, identity.clone())]).unwrap();
        assert_eq!(
            inventory.manifests[&ModId::new(4)][0].relative.as_str(),
            "textures/a.dds"
        );

        // A missing registered folder is unavailable, not empty.
        assert_eq!(
            read_inventory(&handle, &[(9, identity.clone())]).unwrap_err(),
            ModFolderError::Unavailable
        );

        // A replaced directory no longer matches its recorded identity.
        fs::rename(&directory, root.join(MODS_DIR).join("4-old")).unwrap();
        fs::create_dir(&directory).unwrap();
        assert_eq!(
            read_inventory(&handle, &[(4, identity.clone())]).unwrap_err(),
            ModFolderError::Rebound
        );

        // A symlink inside the payload is refused.
        let fresh = root.join(MODS_DIR).join("5");
        fs::create_dir(&fresh).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join(MODS_DIR).join("4"), fresh.join("link")).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(root.join(MODS_DIR).join("4"), fresh.join("link"))
            .unwrap();
        let fresh_identity = crate::operation_journal::encode_root(
            &marduk_platform::effects::directory_identity(&fresh).unwrap(),
        );
        assert_eq!(
            read_inventory(&handle, &[(5, fresh_identity)]).unwrap_err(),
            ModFolderError::Rebound
        );
    }

    #[cfg(unix)]
    #[test]
    fn inventory_refuses_case_aliases() {
        let temp = root();
        let root = temp.path();
        let handle = marduk_platform::open_private_directory(root).unwrap();
        let _ = marduk_platform::open_private_child_directory(&handle, MODS_DIR).unwrap();
        let directory = root.join(MODS_DIR).join("6");
        fs::create_dir_all(directory.join("Textures")).unwrap();
        fs::write(directory.join("textures/a.dds"), b"a").unwrap_err();
        fs::create_dir_all(directory.join("textures")).unwrap();
        fs::write(directory.join("Textures/a.dds"), b"a").unwrap();
        fs::write(directory.join("textures/A.dds"), b"b").unwrap();
        let identity = crate::operation_journal::encode_root(
            &marduk_platform::effects::directory_identity(&directory).unwrap(),
        );
        // Two distinct spellings that fold to one target are admitted by the
        // walk and refused by resolution; the inventory does not silently drop
        // either.
        let inventory = read_inventory(&handle, &[(6, identity)]).unwrap();
        assert_eq!(inventory.manifests[&ModId::new(6)].len(), 2);
    }
}
