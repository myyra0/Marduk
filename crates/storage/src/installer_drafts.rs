//! Storage boundary for [installer drafts and review](../../../docs/contracts/m3-installer-sessions.md).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;

use marduk_core::ids::{MemberId, ModId, ProfileId, ProfileRevision};
use marduk_core::import::{ImportError, ImportId, ImportTarget, SelectiveMapping};
use marduk_core::installer::{
    InstallerError, InstallerFormat, InstallerProfile, InstallerView, OptionId,
};

use crate::Catalog;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstallerDraftId(u64);

impl InstallerDraftId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DraftRevision(u64);

impl DraftRevision {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstallPlanId(u64);

impl InstallPlanId {
    pub fn new(value: u64) -> Self {
        Self(value)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerScope {
    pub installation: u64,
    pub profile: ProfileId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerDraftKey {
    pub profile: ProfileId,
    pub id: InstallerDraftId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerPlanKey {
    pub profile: ProfileId,
    pub id: InstallPlanId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerArchive {
    pub format: InstallerFormat,
    pub sha256: [u8; 32],
    pub parser_version: u32,
}

/// Data in the profile-owned v1 draft (see I02.3). Its admitted source is
/// the checked sibling `<id>.archive`, not a pathname returned by an adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerDraft {
    pub key: InstallerDraftKey,
    pub installation: u64,
    pub archive: InstallerArchive,
    pub profile_revision: ProfileRevision,
    pub files_seal: [u8; 32],
    pub at: DraftRevision,
    pub choices: BTreeMap<OptionId, bool>,
}

pub enum InstallerPlanSource<'a> {
    Draft {
        key: InstallerDraftKey,
        at: DraftRevision,
    },
    /// Trusted adapter input after admission; no durable draft is needed.
    Admitted {
        scope: InstallerScope,
        expected_revision: ProfileRevision,
        archive_sha256: [u8; 32],
        input: &'a mut dyn Read,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerChild {
    pub target: ImportTarget,
    pub mapping: SelectiveMapping,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerChildren {
    Single(InstallerChild),
    /// Declared independent children, in publication order.
    Independent(Vec<InstallerChild>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedInstallerPlan {
    pub key: InstallerPlanKey,
    pub children: InstallerChildren,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstallerChildReceipt {
    pub import: ImportId,
    pub member: MemberId,
    pub mod_id: ModId,
    pub revision: ProfileRevision,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallerChildOutcome {
    Complete(InstallerChildReceipt),
    /// The exact import receipt proves target commit; source work is not confirmed.
    TargetCommittedSourcePending(InstallerChildReceipt),
    Failed {
        import: Option<ImportId>,
        error: ImportError,
    },
    Unstarted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallerChildResult {
    pub index: usize,
    pub target: ImportTarget,
    pub outcome: InstallerChildOutcome,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DraftError {
    MissingInput,
    StaleDraft,
    OptionUnavailable(OptionId),
    TargetCollision { first: usize, second: usize },
    Installer(InstallerError),
    Import(ImportError),
}

impl Catalog {
    /// Save admitted XML FOMOD choices; other formats refuse with
    /// `Import(ImportError::UnsupportedInstaller)`.
    pub fn save_installer_draft(
        &mut self,
        _scope: InstallerScope,
        _expected_revision: ProfileRevision,
        _archive: InstallerArchive,
        _choices: BTreeMap<OptionId, bool>,
        _input: impl Read,
    ) -> Result<InstallerDraft, DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    pub fn get_installer_draft(
        &mut self,
        _key: InstallerDraftKey,
    ) -> Result<InstallerDraft, DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    /// Evaluate the verified private bytes. A successful reopen issues a new
    /// revision. The replacement reader is used only if the original is absent.
    pub fn resume_installer_draft(
        &mut self,
        _key: InstallerDraftKey,
        _parser_version: u32,
        _replacement: Option<&mut dyn Read>,
        _evaluate: impl FnOnce(
            &mut File,
            &InstallerProfile,
            &BTreeMap<OptionId, bool>,
        ) -> Result<InstallerView, DraftError>,
    ) -> Result<(InstallerDraft, InstallerView), DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    pub fn update_installer_draft(
        &mut self,
        _key: InstallerDraftKey,
        _at: DraftRevision,
        _option: OptionId,
        _desired: bool,
        _parser_version: u32,
        _evaluate: impl Fn(
            &mut File,
            &InstallerProfile,
            &BTreeMap<OptionId, bool>,
        ) -> Result<InstallerView, DraftError>,
    ) -> Result<(InstallerDraft, InstallerView), DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    pub fn close_installer_draft(
        &mut self,
        _key: InstallerDraftKey,
        _at: DraftRevision,
    ) -> Result<(), DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    /// Mappings come from trusted installer evaluation, not wire input.
    pub fn preview_installer_plan(
        &mut self,
        _source: InstallerPlanSource<'_>,
        _children: InstallerChildren,
    ) -> Result<ReviewedInstallerPlan, DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    pub fn apply_installer_plan(
        &mut self,
        _key: InstallerPlanKey,
    ) -> Result<Vec<InstallerChildResult>, DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }

    /// Read/reconcile by plan ID without claiming a new publication. An
    /// unconfirmed import intent with no exact receipt is `ImportNotPrepared`.
    pub fn installer_plan_outcome(
        &mut self,
        _key: InstallerPlanKey,
    ) -> Result<Option<Vec<InstallerChildResult>>, DraftError> {
        Err(DraftError::Import(ImportError::Storage))
    }
}
