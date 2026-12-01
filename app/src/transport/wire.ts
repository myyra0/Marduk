/**
 * Runtime mirrors of the frozen Rust client wire types.
 *
 * Every value crosses the boundary as JSON produced by `marduk-workspace`.
 * IDs and revisions stay decimal strings: parsing uses BigInt for range checks
 * only and always returns the original text, so values above `2^53` survive.
 * Unknown shapes are refused instead of being coerced.
 *
 * The `$defs`-backed shapes and their parsers are generated from the wire
 * schema into `wire.parsers.ts` and `wire.types.ts`.
 * This module re-exports them under their public names and keeps the few
 * hand-written shapes that the schema does not own.
 */

import type { FileTargetRole, LimitKind, ModFile, Operation, Selection, WireError } from './wire.types';
import type { GAME_CATALOG_SOURCES } from './wire.enums';
import type { Id } from './wire.special';
import { WireFormatError } from './wire.special';

export type * from './wire.types';
export * from './wire.enums';
export * from './wire.parsers';

export type { Envelope, Id, Revision } from './wire.special';
export type {
  CleanupState,
  ClientDeploySettings,
  DeploySettings,
  LaunchState,
  ManagedMode,
  Phase,
  PhysicalMode,
  PreviewRole,
  QuarantineReason,
  SupportLogSource,
} from './wire.special';
export {
  CLEANUP_STATES,
  CLIENT_DEPLOY_SETTINGS,
  DEPLOY_SETTINGS,
  LAUNCH_STATES,
  MANAGED_MODES,
  PHASES,
  PHYSICAL_MODES,
  PREVIEW_ROLES,
  QUARANTINE_REASONS,
  SUPPORT_LOG_SOURCES,
  WireFormatError,
  parseAvailability,
  parseDecimal,
  parseDetail,
  parseEnvelope,
  parseFolderChoice,
  parseId,
  parseReconciliation,
  parseRevision,
  parseSelection,
  parseSupportDestination,
  parseWireError,
} from './wire.special';

export { parseFileIndexView as parseFileIndex } from './wire.parsers';
export { parseTarget as parseFileTarget } from './wire.parsers';

export type Blocker = WireError;

export type GameCatalogSource = (typeof GAME_CATALOG_SOURCES)[number];

export type Mapping = 'none' | 'data' | 'wrapper' | 'wrapper_data';

/**
 * A folder the backend may open. Every variant names registered IDs only; no
 * path is representable here.
 */
export type OpenFolderTarget =
  | { kind: 'library' }
  | { kind: 'game'; installationId?: Id }
  | { kind: 'profile'; installationId?: Id; profileId: Id }
  | { kind: 'mod'; modId: Id }
  | { kind: 'settings'; installationId: Id; profileId: Id };

/** One plugin row a `plugin_edit` request may carry. */
export type PluginEditEntry = { name: string; enabled: boolean };

/** Crash reconciliation result: the recorded operation, or nothing pending. */
export type Recover = Operation | null;

/** A native folder choice; the renderer receives a one-use selection handle. */
export type FolderChoice = Selection;

export type HeaderPatch = { name?: string; hidden?: boolean; locked?: boolean };

export type RowPatch = {
  name?: string;
  enabled?: boolean;
  notes?: string;
  url?: string;
  properties?: Record<string, string>;
};

export type SeparatorPatch = { name?: string; locked?: boolean };

/** Tagged `edit_modlist` request. Field names match the Rust camelCase args. */
export type ModlistEdit =
  | { kind: 'set_member'; memberId: Id; patch: RowPatch }
  | { kind: 'set_enabled'; memberIds: Id[]; enabled: boolean }
  | { kind: 'remove'; memberIds: Id[] }
  | { kind: 'create_empty'; name: string }
  | { kind: 'add_separator'; name: string }
  | { kind: 'set_separator'; memberId: Id; patch: SeparatorPatch }
  | { kind: 'remove_separator'; memberId: Id }
  | { kind: 'reorder'; memberIds: Id[] };

/** File-index targets can address every reviewed root, not only `data`. */
export type FileTarget = { role: FileTargetRole; path: string };

export type ModFileOrigin = ModFile & { kind: 'mod' };
export type ArchiveFileOrigin = {
  kind: 'archive';
  memberId: Id;
  modId: Id;
  archive: FileTarget;
  entry: string;
};
export type CapturedFileOrigin = {
  kind: 'captured_output';
  profileId: Id;
  source: string;
};

/**
 * The image route's normalized payload: base64 PNG bytes and their decoded
 * dimensions. No filesystem path ever crosses this boundary.
 */
export type ImagePreview = {
  kind: 'image';
  mime: string;
  width: number;
  height: number;
  /** Base64 of the encoded PNG named by `mime`. */
  bytes: string;
};

export type ImagePreviewReason =
  | { reason: 'unsupported_format' }
  | { reason: 'wrong_member' }
  | { reason: 'missing' }
  | { reason: 'corrupt' }
  | { reason: 'image_too_large'; width: number; height: number }
  | { reason: 'limit_exceeded'; kind: LimitKind };

export type ImagePreviewContent = ImagePreview | { kind: 'unavailable'; reason: ImagePreviewReason };

/** A command whose result is always `null` still validates the payload. */
export function onlyNull(value: unknown, field: string): null {
  if (value !== null) {
    throw new WireFormatError(`${field}: expected null`);
  }
  return null;
}
