use marduk_core::{
    installer::{InstallerDefinition, InstallerError},
    targets::RelativePath,
};

pub fn detect_bain(_names: &[RelativePath]) -> Result<Option<InstallerDefinition>, InstallerError> {
    Err(InstallerError::UnsupportedInstaller)
}
