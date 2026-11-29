//! Native composition surface for selecting and reviewing an installation definition.

use std::path::Path;

use marduk_games::DefinitionSource;

use crate::{Code, GameCapabilities, WireError, Workspace};

/// Native inputs, not a request or a deserializable renderer argument.
#[derive(Clone, Copy, Debug)]
pub enum DefinitionInput<'a> {
    BuiltIn,
    UserLocal(&'a Path),
    /// An exact entry supplied by trusted verified-cache composition, not a cache scan.
    VerifiedCache(&'a Path),
}

/// Definition identity, independent of schema revision, locator and installation id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DefinitionPin {
    pub source: DefinitionSource,
    pub key: String,
    pub sha256: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct DefinitionStatus {
    pub pin: DefinitionPin,
    /// The last accepted capabilities, including when the source needs attention.
    pub capabilities: GameCapabilities,
    pub issue: Option<Code>,
}

#[derive(Clone, Debug)]
pub struct DefinitionChangeReview {
    pub id: u64,
    pub pin: DefinitionPin,
}

impl Workspace {
    pub fn bundled_definition_pin(_key: &str) -> Result<DefinitionPin, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub fn setup_with_definition(
        &mut self,
        _installation: &Path,
        _input: DefinitionInput<'_>,
        _key: &str,
        _sha256: [u8; 32],
    ) -> Result<u64, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub fn definition_status(
        &mut self,
        _installation_id: u64,
    ) -> Result<DefinitionStatus, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub fn preview_definition_change(
        &mut self,
        _installation_id: u64,
        _at: &str,
        _input: DefinitionInput<'_>,
        _key: &str,
        _sha256: [u8; 32],
    ) -> Result<DefinitionChangeReview, WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }

    pub fn apply_definition_change(
        &mut self,
        _installation_id: u64,
        _review_id: u64,
    ) -> Result<(), WireError> {
        Err(WireError::new(Code::UnsupportedTarget))
    }
}
