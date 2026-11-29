//! Select optional routes from the capability that owns each action.

use marduk_games::{ArchiveCapability, InstallerKind, PluginCapability, SaveCapability, ToolKind};

use crate::{Code, WireError};

pub fn plugins(capability: PluginCapability) -> Result<&'static str, WireError> {
    match capability {
        PluginCapability::PluginsTxt => Ok(marduk_games::features::plugins_txt::FILE),
        PluginCapability::ContentList(_) | PluginCapability::None => {
            Err(WireError::new(Code::UnsupportedTarget))
        }
    }
}

// These sockets preserve admission while their refusal oracles are frozen.
pub fn saves(_capability: SaveCapability) -> Result<(), WireError> {
    Ok(())
}

pub fn archives(_capability: ArchiveCapability) -> Result<(), WireError> {
    Ok(())
}

pub fn tool(_capabilities: &[ToolKind], _requested: ToolKind) -> Result<(), WireError> {
    Ok(())
}

pub fn installer(
    _capabilities: &[InstallerKind],
    _detected: InstallerKind,
) -> Result<(), WireError> {
    Ok(())
}
