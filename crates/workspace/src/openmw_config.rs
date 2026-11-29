//! API-only OpenMW config review and publication. See `docs/contracts/m3-openmw-config.md`.

use std::path::PathBuf;

use marduk_games::openmw::ConfigPlan;

use crate::{Code, Workspace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigPreviewRequest {
    pub destination: PathBuf,
    pub plan: ConfigPlan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMwConfigToken {
    pub len: u64,
    pub sha256: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMwConfigCounts {
    pub data: usize,
    pub content: usize,
    pub groundcover: usize,
    pub fallback_archives: usize,
}

/// Opaque reviewed write consumed by apply.
#[derive(Debug)]
pub struct OpenMwConfigPreview {
    current: OpenMwConfigToken,
    rendered: OpenMwConfigToken,
    managed: OpenMwConfigCounts,
}

impl OpenMwConfigPreview {
    pub fn current(&self) -> OpenMwConfigToken {
        self.current
    }

    pub fn rendered(&self) -> OpenMwConfigToken {
        self.rendered
    }

    pub fn managed(&self) -> OpenMwConfigCounts {
        self.managed
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenMwConfigApplied {
    pub document: OpenMwConfigToken,
    pub retained_path: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenMwConfigError {
    Refused(Code),
    Uncertain { retained_path: PathBuf },
}

impl Workspace {
    pub fn openmw_config_preview(
        &self,
        _request: OpenMwConfigPreviewRequest,
    ) -> Result<OpenMwConfigPreview, OpenMwConfigError> {
        Err(OpenMwConfigError::Refused(Code::UnsupportedTarget))
    }

    pub fn openmw_config_apply(
        &mut self,
        _preview: OpenMwConfigPreview,
    ) -> Result<OpenMwConfigApplied, OpenMwConfigError> {
        Err(OpenMwConfigError::Refused(Code::UnsupportedTarget))
    }
}
