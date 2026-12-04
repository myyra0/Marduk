//! Typed error mappers from engine refusals to the frozen wire codes.

use marduk_core::deployment::DeployError;
use marduk_core::import::{ArchiveError, ImportError, LimitKind};
use marduk_core::installer::InstallerError;
use marduk_core::root_identity::{RootError, UnsupportedReason};
use marduk_storage::installer_drafts::DraftError;

use crate::{Code, Detail, LimitKindDto, ReasonDto, WireError};

/// Attach the failing step to an I/O refusal. The stable wire code is unchanged.
pub(super) fn io_error(context: &str, error: &std::io::Error) -> WireError {
    WireError::with_message(Code::Io, format!("{context}: {error}"))
}

pub(super) fn unsupported_catalog() -> WireError {
    WireError::with_message(
        Code::UnsupportedCatalog,
        "the catalog was written by an unsupported layout; its bytes were left unchanged",
    )
}

pub(super) fn import_error(error: ImportError) -> WireError {
    match error {
        ImportError::InvalidName => WireError::new(Code::InvalidName),
        ImportError::StalePlan => WireError::new(Code::StalePlan),
        ImportError::MemberNotFound => WireError::new(Code::MemberNotFound),
        ImportError::Busy => WireError::new(Code::Busy),
        ImportError::UnknownImport => WireError::new(Code::UnknownImport),
        ImportError::ImportNotPrepared => WireError::new(Code::ImportNotPrepared),
        ImportError::StageChanged => WireError::new(Code::StageChanged),
        ImportError::StageUnavailable => WireError::new(Code::StageUnavailable),
        ImportError::ProfileLocked => WireError::new(Code::ProfileLocked),
        ImportError::ProfileInUse => WireError::new(Code::ProfileInUse),
        ImportError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
        ImportError::InvalidRequest => WireError::new(Code::InvalidRequest),
        ImportError::UnknownProfile => WireError::new(Code::InvalidRequest),
        ImportError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        ImportError::InvalidPath => WireError::new(Code::InvalidPath),
        ImportError::UnsupportedInstaller => WireError::new(Code::UnsupportedInstaller),
        ImportError::Io => WireError::new(Code::Io),
        ImportError::InvalidProfileFile { path } => {
            WireError::with_message(Code::InvalidProfileFile, path)
        }
        ImportError::ProfileUncertain {
            path,
            retained_output,
        } => WireError::with_message(
            Code::Io,
            format!(
                "{path}: the new document could not be confirmed; the previous bytes are retained at {retained_output}"
            ),
        ),
        ImportError::Archive(error) => archive_error(error),
        ImportError::Storage => WireError::new(Code::Storage),
        ImportError::UnsupportedCatalog => unsupported_catalog(),
    }
}

pub(super) fn installer_error(error: DraftError) -> WireError {
    match error {
        DraftError::MissingInput => WireError::new(Code::MissingInput),
        DraftError::StaleDraft => WireError::new(Code::StaleDraft),
        DraftError::OptionUnavailable(_) => WireError::new(Code::OptionUnavailable),
        DraftError::TargetCollision { first, second } => {
            WireError::with_detail(Code::TargetCollision, Detail::Pair { first, second })
        }
        DraftError::Installer(error) => installer_core_error(error),
        DraftError::Import(error) => import_error(error),
    }
}

fn installer_core_error(error: InstallerError) -> WireError {
    match error {
        InstallerError::InvalidPath => WireError::new(Code::InvalidPath),
        InstallerError::UnsupportedInstaller => WireError::new(Code::UnsupportedInstaller),
        InstallerError::OutputLimitExceeded => WireError::with_detail(
            Code::LimitExceeded,
            Detail::Kind {
                kind: LimitKindDto::Entries,
            },
        ),
    }
}

pub(super) fn edit_error(error: marduk_core::import::ProfileEditError) -> WireError {
    use marduk_core::import::ProfileEditError;
    match error {
        ProfileEditError::StalePlan => WireError::new(Code::StalePlan),
        ProfileEditError::InvalidOrder => WireError::new(Code::InvalidOrder),
        ProfileEditError::InvalidRequest => WireError::new(Code::InvalidRequest),
        ProfileEditError::ProfileLocked => WireError::new(Code::ProfileLocked),
        ProfileEditError::ProfileInUse => WireError::new(Code::ProfileInUse),
        ProfileEditError::Busy => WireError::new(Code::Busy),
        ProfileEditError::UnknownProfile => WireError::new(Code::InvalidRequest),
        ProfileEditError::InvalidProfileFile { path } => {
            WireError::with_message(Code::InvalidProfileFile, path)
        }
        ProfileEditError::Uncertain {
            path,
            retained_output,
        } => WireError::with_message(
            Code::Io,
            format!(
                "{path}: the new document could not be confirmed; the previous bytes are retained at {retained_output}"
            ),
        ),
        ProfileEditError::Storage => WireError::new(Code::Storage),
    }
}

pub(super) fn deploy_error(error: DeployError) -> WireError {
    match error {
        DeployError::StalePlan => WireError::new(Code::StalePlan),
        DeployError::ActiveDeployment => WireError::new(Code::ActiveDeployment),
        DeployError::Busy => WireError::new(Code::Busy),
        DeployError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        DeployError::InstallationConflict => WireError::new(Code::TargetCollision),
        DeployError::UnsupportedTarget => WireError::new(Code::UnsupportedTarget),
        DeployError::InvalidPath => WireError::new(Code::InvalidPath),
        DeployError::InvalidOrder => WireError::new(Code::InvalidOrder),
        DeployError::MissingPrerequisite => WireError::new(Code::MissingPrerequisite),
        DeployError::RecoveryConflict => WireError::new(Code::RecoveryConflict),
        DeployError::UnknownOperation => WireError::new(Code::UnknownOperation),
        DeployError::NoActiveDeployment => WireError::new(Code::NoActiveDeployment),
        DeployError::Io => WireError::new(Code::Io),
        DeployError::UnsupportedCatalog => unsupported_catalog(),
    }
}

/// Map an adapter refusal back into the engine's typed error for a phase hook.
pub(super) fn phase_hook_error(error: WireError) -> DeployError {
    match error.code {
        Code::StalePlan => DeployError::StalePlan,
        Code::Busy => DeployError::Busy,
        Code::TargetUnavailable => DeployError::TargetUnavailable,
        Code::TargetCollision => DeployError::InstallationConflict,
        Code::UnsupportedTarget => DeployError::UnsupportedTarget,
        Code::InvalidPath => DeployError::InvalidPath,
        Code::RecoveryConflict => DeployError::RecoveryConflict,
        _ => DeployError::Io,
    }
}

pub(super) fn root_error(error: RootError) -> WireError {
    match error {
        RootError::TargetUnavailable => WireError::new(Code::TargetUnavailable),
        RootError::MissingParent => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::MissingParent,
            },
        ),
        RootError::AmbiguousName => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::AmbiguousName,
            },
        ),
        RootError::OutsideBoundary => WireError::with_detail(
            Code::InvalidPath,
            Detail::Reason {
                reason: ReasonDto::OutsideBoundary,
            },
        ),
        RootError::UnsupportedTarget(reason) => WireError::with_detail(
            Code::UnsupportedTarget,
            Detail::Reason {
                reason: reason_dto(reason),
            },
        ),
        RootError::Io => WireError::new(Code::Io),
    }
}

pub(super) fn reason_dto(reason: UnsupportedReason) -> ReasonDto {
    match reason {
        UnsupportedReason::ObjectKind => ReasonDto::ObjectKind,
        UnsupportedReason::Metadata => ReasonDto::Metadata,
        UnsupportedReason::Sharing => ReasonDto::Sharing,
        UnsupportedReason::Configuration => ReasonDto::Configuration,
    }
}

pub(super) fn archive_error(error: ArchiveError) -> WireError {
    match error {
        ArchiveError::InvalidContainer => WireError::new(Code::InvalidContainer),
        ArchiveError::UnsupportedContainer => WireError::new(Code::UnsupportedContainer),
        ArchiveError::DuplicateRawName => WireError::new(Code::DuplicateRawName),
        ArchiveError::UnsupportedEntry { index } => {
            WireError::with_detail(Code::UnsupportedEntry, Detail::Index { index })
        }
        ArchiveError::UnsafeName { index } => {
            WireError::with_detail(Code::UnsafeName, Detail::Index { index })
        }
        ArchiveError::ConflictingNames { first, second } => {
            WireError::with_detail(Code::ConflictingNames, Detail::Pair { first, second })
        }
        ArchiveError::LimitExceeded { kind } => WireError::with_detail(
            Code::LimitExceeded,
            Detail::Kind {
                kind: match kind {
                    LimitKind::ArchiveBytes => LimitKindDto::ArchiveBytes,
                    LimitKind::DirectoryBytes => LimitKindDto::DirectoryBytes,
                    LimitKind::Entries => LimitKindDto::Entries,
                    LimitKind::FileBytes => LimitKindDto::FileBytes,
                    LimitKind::TotalBytes => LimitKindDto::TotalBytes,
                    LimitKind::DecoderMemory => LimitKindDto::DecoderMemory,
                },
            },
        ),
        ArchiveError::CorruptEntry { index } => {
            WireError::with_detail(Code::CorruptEntry, Detail::Index { index })
        }
        ArchiveError::MissingEntry { index } => {
            WireError::with_detail(Code::MissingEntry, Detail::Index { index })
        }
        ArchiveError::Io => WireError::new(Code::Io),
    }
}
