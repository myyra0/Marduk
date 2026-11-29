use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::{Code, Workspace};

#[derive(Clone, Debug)]
pub struct OpenMwLaunchRequest {
    pub installation_id: u64,
    pub executable: PathBuf,
}

#[derive(Debug)]
pub struct OpenMwLaunchPreview {
    argv: Vec<OsString>,
    working_directory: PathBuf,
}

impl OpenMwLaunchPreview {
    pub fn argv(&self) -> &[OsString] {
        &self.argv
    }

    pub fn working_directory(&self) -> &Path {
        &self.working_directory
    }

    pub fn environment(&self) -> &[(OsString, OsString)] {
        &[]
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct OpenMwLaunchStarted {
    pub pid: u32,
    pub started: bool,
}

impl Workspace {
    pub fn openmw_launch_preview(
        &mut self,
        _request: OpenMwLaunchRequest,
    ) -> Result<OpenMwLaunchPreview, Code> {
        Err(Code::UnsupportedTarget)
    }

    pub fn openmw_launch_apply(
        &mut self,
        _preview: OpenMwLaunchPreview,
    ) -> Result<OpenMwLaunchStarted, Code> {
        Err(Code::MissingPrerequisite)
    }
}
