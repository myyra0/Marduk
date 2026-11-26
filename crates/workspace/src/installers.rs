//! Installer client boundary for the [installer session contract].
//!
//! The typed request shapes are frozen here; the operations are not implemented
//! in this oracle slice. Every route decodes its exact arguments and refuses
//! with the contract's structured `UnsupportedInstaller` outcome, so clients
//! and witnesses compile against the final wire vocabulary without a partial
//! publication path.
//!
//! [installer session contract]: ../../../docs/contracts/m3-installer-sessions.md

use marduk_core::import::ImportError;
use marduk_storage::installer_drafts::DraftError;
use serde::Deserialize;
use serde_json::Value;

use crate::{WireError, Workspace};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OpenArgs {
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
    profile_id: String,
    at: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SessionArgs {
    session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OptionArgs {
    step: u16,
    group: u16,
    option: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateArgs {
    session_id: String,
    at: String,
    option: OptionArgs,
    desired: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ResumeArgs {
    profile_id: String,
    draft_id: String,
    #[serde(default)]
    archive: Option<String>,
    #[serde(default)]
    selection_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
enum TargetArgs {
    Append { name: String },
    Replace { member_id: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PreviewArgs {
    session_id: String,
    at: String,
    targets: Vec<TargetArgs>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ApplyArgs {
    plan_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CloseArgs {
    session_id: String,
    at: String,
}

fn unsupported() -> WireError {
    crate::errors::installer_error(DraftError::Import(ImportError::UnsupportedInstaller))
}

pub(crate) fn open(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: OpenArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn get(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: SessionArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn update(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: UpdateArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn resume(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: ResumeArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn preview(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: PreviewArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn apply(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: ApplyArgs = crate::decode(args)?;
    Err(unsupported())
}

pub(crate) fn close(_workspace: &mut Workspace, args: Value) -> Result<Value, WireError> {
    let _: CloseArgs = crate::decode(args)?;
    Err(unsupported())
}
