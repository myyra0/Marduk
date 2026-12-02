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
            RootRole::Data | RootRole::GameRoot | RootRole::UserData => None,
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
                RootRole::Data | RootRole::GameRoot | RootRole::UserData => {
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

/// Set or clear the read-only permission/attribute on a regular settings file
/// without following symlinks. Absent files are ignored (`Ok(())`).
pub fn set_read_only(path: &Path, read_only: bool) -> Result<(), crate::RootError> {
    #[cfg(target_os = "linux")]
    {
        use std::ffi::CString;
        use std::os::fd::{AsRawFd, FromRawFd};
        use std::os::unix::ffi::OsStrExt;

        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| crate::RootError::TargetUnavailable)?;
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            let err = std::io::Error::last_os_error();
            return match err.raw_os_error() {
                Some(libc::ENOENT) => Ok(()),
                Some(libc::ELOOP) => Err(crate::RootError::OutsideBoundary),
                _ => Err(crate::RootError::Io),
            };
        }
        let file = unsafe { fs::File::from_raw_fd(fd) };
        let meta = file.metadata().map_err(|_| crate::RootError::Io)?;
        if !meta.is_file() {
            return Err(crate::RootError::UnsupportedTarget(
                marduk_core::root_identity::UnsupportedReason::Configuration,
            ));
        }
        let mode: libc::mode_t = if read_only { 0o444 } else { 0o644 };
        if unsafe { libc::fchmod(file.as_raw_fd(), mode) } != 0 {
            return Err(crate::RootError::Io);
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        use std::mem::size_of;
        use std::os::windows::ffi::OsStrExt;
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::Foundation::{
            ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY,
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_BASIC_INFO, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
            FILE_WRITE_ATTRIBUTES, FileBasicInfo, GetFileInformationByHandleEx, OPEN_EXISTING,
            SetFileInformationByHandle,
        };

        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return match unsafe { GetLastError() } {
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
                _ => Err(crate::RootError::Io),
            };
        }
        let file = unsafe { fs::File::from_raw_handle(handle as _) };
        let mut info = FILE_BASIC_INFO::default();
        if unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle() as HANDLE,
                FileBasicInfo,
                (&mut info as *mut FILE_BASIC_INFO).cast(),
                size_of::<FILE_BASIC_INFO>() as u32,
            )
        } == 0
        {
            return Err(crate::RootError::Io);
        }
        if info.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(crate::RootError::OutsideBoundary);
        }
        if info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
            return Err(crate::RootError::UnsupportedTarget(
                marduk_core::root_identity::UnsupportedReason::Configuration,
            ));
        }
        let next_attrs = if read_only {
            info.FileAttributes | FILE_ATTRIBUTE_READONLY
        } else {
            let cleared = info.FileAttributes & !FILE_ATTRIBUTE_READONLY;
            if cleared == 0 {
                FILE_ATTRIBUTE_NORMAL
            } else {
                cleared
            }
        };
        if next_attrs != info.FileAttributes {
            info.FileAttributes = next_attrs;
            if unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle() as HANDLE,
                    FileBasicInfo,
                    (&info as *const FILE_BASIC_INFO).cast(),
                    size_of::<FILE_BASIC_INFO>() as u32,
                )
            } == 0
            {
                return Err(crate::RootError::Io);
            }
        }
        Ok(())
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (path, read_only);
        Ok(())
    }
}
