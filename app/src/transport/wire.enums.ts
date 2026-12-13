// Generated from fixtures/wire.schema.json; do not edit by hand.
// Regenerate with `UPDATE_WIRE_BINDINGS=1 cargo test -p marduk-workspace --test wire_bindings`.

export const ARCHIVE_PREVIEW_FORMATS = [
  "bsa",
  "ba2_general",
  "ba2_texture",
  "zip",
  "seven_z",
  "rar",
  "tar",
  "tar_gz",
  "tar_bz2",
  "tar_xz",
] as const;

export const CODES = [
  "InvalidRequest",
  "InvalidName",
  "InvalidOrder",
  "MissingPrerequisite",
  "StalePlan",
  "MemberNotFound",
  "Busy",
  "UnknownImport",
  "ImportNotPrepared",
  "StageChanged",
  "StageUnavailable",
  "Storage",
  "UnsupportedCatalog",
  "InvalidContainer",
  "UnsupportedContainer",
  "DuplicateRawName",
  "UnsupportedEntry",
  "UnsafeName",
  "ConflictingNames",
  "LimitExceeded",
  "CorruptEntry",
  "MissingEntry",
  "InvalidPath",
  "UnsupportedInstaller",
  "MissingInput",
  "StaleDraft",
  "OptionUnavailable",
  "TargetCollision",
  "TargetUnavailable",
  "UnsupportedTarget",
  "ActiveDeployment",
  "RecoveryConflict",
  "UnknownOperation",
  "NoActiveDeployment",
  "LaunchFailed",
  "ToolFailed",
  "Io",
  "InvalidProfileFile",
  "ProfileLocked",
  "ProfileInUse",
] as const;

export const DIRECTIONS = [
  "forward",
  "undo",
] as const;

export const FILE_BLACKLIST_KINDS = [
  "deployment",
  "conflict_warning",
] as const;

export const FILE_BLACKLIST_MATCHES = [
  "file",
  "folder",
] as const;

export const FILE_TARGET_ROLES = [
  "data",
  "game_root",
  "user_data",
  "plugin_settings",
  "game_ini",
] as const;

export const GAME_ARCHIVE_KINDS = [
  "bsa",
  "bsa_ba2",
  "none",
  "ba2",
] as const;

export const GAME_CATALOG_AVAILABILITIES = [
  "not_evaluated",
] as const;

export const GAME_CATALOG_SOURCES = [
  "builtin",
  "user",
] as const;

export const GAME_DEPLOY_KINDS = [
  "files",
  "config",
  "none",
] as const;

export const GAME_LAUNCH_KINDS = [
  "in_root",
  "external_program",
  "none",
] as const;

export const GAME_PLUGIN_KINDS = [
  "plugins_txt",
  "content_list",
  "none",
] as const;

export const GAME_SAVE_KINDS = [
  "documents",
  "game_relative",
  "none",
] as const;

export const GAME_SETTINGS_KINDS = [
  "ini",
  "config_file",
  "none",
] as const;

export const GROUP_ROW_STATUSES = [
  "active",
  "disabled",
  "missing",
] as const;

export const INSTALLER_CARDINALITIES = [
  "any",
  "all",
  "exactly_one",
  "at_most_one",
  "at_least_one",
] as const;

export const INSTALLER_FORMATS = [
  "fomod",
  "bain",
  "bundle",
  "multi_mod",
] as const;

export const INSTALLER_OPTION_STATES = [
  "required",
  "recommended",
  "optional",
  "not_usable",
  "could_be_usable",
] as const;

export const INSTALLER_PREVIEW_REASONS = [
  "missing",
  "outside_stage",
  "too_large",
  "undecodable",
  "hidden_option",
] as const;

export const LIMIT_KINDS = [
  "ArchiveBytes",
  "DirectoryBytes",
  "Entries",
  "FileBytes",
  "TotalBytes",
  "DecoderMemory",
  "ImageBytes",
  "PreviewBytes",
] as const;

export const OPERATION_KINDS = [
  "deploy",
  "restore",
] as const;

export const PROFILE_KINDS = [
  "profile",
  "group",
] as const;

export const PROFILE_MOVE_METHODS = [
  "link",
  "copy",
] as const;

export const PROFILE_ROW_KINDS = [
  "mod",
  "separator",
] as const;

export const REASONS = [
  "MissingParent",
  "AmbiguousName",
  "OutsideBoundary",
  "ObjectKind",
  "Metadata",
  "Sharing",
  "Configuration",
] as const;

export const RECONFIGURE_KINDS = [
  "rebind",
  "relocate",
  "replace",
] as const;

export const RETAINED_SLOTS = [
  "original",
  "step",
  "displaced",
  "stage",
  "alternate",
] as const;

export const SAVE_AVAILABILITIES = [
  "available",
  "missing",
  "unavailable",
] as const;

export const SAVE_CHANGE_KINDS = [
  "copy",
  "move",
  "remove",
] as const;

export const SAVE_CLEANUP_REASONS = [
  "source_changed",
  "cleanup_failed",
  "target_unavailable",
] as const;

export const SAVE_CLEANUP_STATUSES = [
  "applied",
  "cleanup_pending",
] as const;

export const SAVE_LOCATION_KINDS = [
  "native",
  "prefix",
  "manual",
  "profile",
] as const;

export const SAVE_STORES = [
  "steam",
  "gog",
  "epic",
  "xbox",
  "manual",
] as const;

export const SCAN_ISSUE_KINDS = [
  "unreadable",
  "invalid_metadata",
] as const;

export const SUPPORT_EXPORT_STATES = [
  "reviewed",
  "attempted",
  "published",
  "refused",
] as const;

