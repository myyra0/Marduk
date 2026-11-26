use marduk_core::{
    installer::{InstallerDefinition, InstallerError},
    targets::RelativePath,
};

pub fn parse_fomod(
    _xml: &[u8],
    _names: &[RelativePath],
) -> Result<InstallerDefinition, InstallerError> {
    Err(InstallerError::UnsupportedInstaller)
}

/// Returns the marker's index in the admitted names.
pub fn detect_fomod_marker(_names: &[RelativePath]) -> Result<Option<usize>, InstallerError> {
    Err(InstallerError::UnsupportedInstaller)
}
