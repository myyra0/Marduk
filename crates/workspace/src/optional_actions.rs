//! Select optional routes from the capability that owns each action.

use marduk_games::{
    ArchiveCapability, InstallerKind, PluginCapability, SaveCapability, ToolKind,
    behaviour::{BehaviourBlocker, BehaviourDeployPlan, GameBehaviour, SocketMeta},
    features::bethesda::ArchiveFormat,
};

use crate::{Code, WireError};

pub fn plan_deploy(
    behaviour: &dyn GameBehaviour,
    socket: &SocketMeta<'_>,
) -> Result<BehaviourDeployPlan, WireError> {
    behaviour
        .plan_deploy(socket)
        .map_err(|blocker| match blocker {
            BehaviourBlocker::MissingTool(message)
            | BehaviourBlocker::IncompleteCompanion(message) => {
                WireError::with_message(Code::MissingPrerequisite, message)
            }
            BehaviourBlocker::UnsupportedVariant(message) => {
                WireError::with_message(Code::UnsupportedTarget, message)
            }
            BehaviourBlocker::UnrecoverableDrift(message) => {
                WireError::with_message(Code::RecoveryConflict, message)
            }
        })
}

pub fn plugins(capability: PluginCapability) -> Result<&'static str, WireError> {
    match capability {
        PluginCapability::PluginsTxt(_) => Ok(marduk_games::features::plugins_txt::FILE),
        PluginCapability::ContentList(_) | PluginCapability::None => {
            Err(WireError::new(Code::UnsupportedTarget))
        }
    }
}

pub fn saves(capability: SaveCapability) -> Result<(), WireError> {
    match capability {
        SaveCapability::Documents(_) => Ok(()),
        SaveCapability::GameRelative(_) | SaveCapability::None => {
            Err(WireError::new(Code::UnsupportedTarget))
        }
    }
}

pub fn archives(capability: ArchiveCapability) -> Result<(), WireError> {
    match capability {
        ArchiveCapability::Bsa | ArchiveCapability::BsaBa2 | ArchiveCapability::Ba2Only => Ok(()),
        ArchiveCapability::None => Err(WireError::new(Code::UnsupportedTarget)),
    }
}

/// Whether the title's declared live lane admits the detected container. The
/// declared format, not the file's own magic, decides.
pub fn archive_format(
    capability: ArchiveCapability,
    detected: ArchiveFormat,
) -> Result<(), WireError> {
    let admitted = match capability {
        ArchiveCapability::Bsa => detected == ArchiveFormat::Bsa,
        ArchiveCapability::Ba2Only => detected == ArchiveFormat::Ba2,
        ArchiveCapability::BsaBa2 => true,
        ArchiveCapability::None => false,
    };
    admitted
        .then_some(())
        .ok_or_else(|| WireError::new(Code::UnsupportedTarget))
}

pub fn tool(capabilities: &[ToolKind], requested: ToolKind) -> Result<(), WireError> {
    capabilities
        .contains(&requested)
        .then_some(())
        .ok_or_else(|| WireError::new(Code::UnsupportedTarget))
}

pub fn installer(capabilities: &[InstallerKind], detected: InstallerKind) -> Result<(), WireError> {
    capabilities
        .contains(&detected)
        .then_some(())
        .ok_or_else(|| WireError::new(Code::UnsupportedInstaller))
}
