/**
 * Hand-written wire primitives shared by the generated parsers.
 *
 * The generated `wire.parsers.ts` imports every helper and special parser from
 * here, and `wire.ts` imports the same definitions, so each has exactly one
 * implementation. Anything that is not expressible as structure plus a closed
 * token set lives here.
 */

import type {
  Availability,
  Detail,
  Reconciliation,
  Selection,
  Target,
  WireError,
} from './wire.types';
import { CODES, LIMIT_KINDS, REASONS } from './wire.enums';

export type Id = string;
export type Revision = string;

export type Envelope<T> = { ok: true; result: T } | { ok: false; error: WireError };

/**
 * The only physical mode a client may request. Copy is not a mode, and a
 * Windows hardlink route does not exist, so neither token is representable
 * here or accepted by the parser.
 */
export const PHYSICAL_MODES = ['linux_hardlink'] as const;
export type PhysicalMode = (typeof PHYSICAL_MODES)[number];

/**
 * A plan's settings choice. `full` requires verified settings roots; the
 * workspace refusal is surfaced, never retried as `assets_only`.
 */
export const DEPLOY_SETTINGS = ['assets_only', 'full'] as const;
export type DeploySettings = (typeof DEPLOY_SETTINGS)[number];

/** The client requests the same vocabulary the wire accepts. */
export const CLIENT_DEPLOY_SETTINGS: typeof DEPLOY_SETTINGS = DEPLOY_SETTINGS;
export type ClientDeploySettings = (typeof CLIENT_DEPLOY_SETTINGS)[number];

/** The managed-launch route for the platform. */
export const MANAGED_MODES = ['linux_private_view', 'windows_usvfs'] as const;
export type ManagedMode = (typeof MANAGED_MODES)[number];

export type Phase =
  | 'preparing'
  | 'prepared'
  | 'applying'
  | 'rolling_back'
  | 'restoring'
  | 'completed'
  | 'rolled_back'
  | 'cancelled';

export const PHASES = [
  'preparing',
  'prepared',
  'applying',
  'rolling_back',
  'restoring',
  'completed',
  'rolled_back',
  'cancelled',
] as const satisfies readonly Phase[];

/** Stable reason tokens for a leftover import the catalog refused to reclaim. */
export const QUARANTINE_REASONS = [
  'ownership_missing',
  'stage_changed',
  'stage_unavailable',
  'published',
] as const;
export type QuarantineReason = (typeof QUARANTINE_REASONS)[number];

/** Preview settings can never address `game_root`; the generated role union bounds them. */
export const PREVIEW_ROLES = ['data', 'plugin_settings', 'game_ini'] as const;
export type PreviewRole = (typeof PREVIEW_ROLES)[number];

/** A review target admits the data root or the whole game root, nothing else. */
export const PREVIEW_TARGET_ROLES = ['data', 'game_root'] as const;

export const LAUNCH_STATES = [
  'prepared',
  'running',
  'exited',
  'capture_failed',
  'failed',
] as const;
export type LaunchState = (typeof LAUNCH_STATES)[number];

export const CLEANUP_STATES = ['pending', 'complete', 'blocked'] as const;
export type CleanupState = (typeof CLEANUP_STATES)[number];

export const SUPPORT_LOG_SOURCES = ['session', 'none'] as const;
export type SupportLogSource = (typeof SUPPORT_LOG_SOURCES)[number];

/** How an archive maps into a profile; carried on the wire as a plain string. */
export const PREPARED_MAPPINGS = [
  'none',
  'data',
  'wrapper',
  'wrapper_data',
  'reframework_lua',
  'family_layout',
] as const;

/** The only encoding token an external launch review may carry. */
export const NATIVE_ENCODINGS = ['utf8', 'unixHex', 'windowsUtf16Hex'] as const;

/** Restore reports no active deployment under exactly this code. */
export const NO_ACTIVE_DEPLOYMENT_CODES = ['NoActiveDeployment'] as const;

export class WireFormatError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'WireFormatError';
  }
}

const MAX_WIRE_ID = 9223372036854775807n;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export function record(value: unknown, field: string): Record<string, unknown> {
  if (!isRecord(value)) {
    throw new WireFormatError(`${field}: expected object`);
  }
  return value;
}

export function text(value: unknown, field: string): string {
  if (typeof value !== 'string') {
    throw new WireFormatError(`${field}: expected string`);
  }
  return value;
}

export function bool(value: unknown, field: string): boolean {
  if (typeof value !== 'boolean') {
    throw new WireFormatError(`${field}: expected boolean`);
  }
  return value;
}

export function list(value: unknown, field: string): unknown[] {
  if (!Array.isArray(value)) {
    throw new WireFormatError(`${field}: expected array`);
  }
  return value;
}

export function integer(value: unknown, field: string, max = Number.MAX_SAFE_INTEGER): number {
  if (typeof value !== 'number' || !Number.isInteger(value) || value < 0 || value > max) {
    throw new WireFormatError(`${field}: expected nonnegative integer`);
  }
  return value;
}

export function oneOf<T extends string>(value: unknown, allowed: readonly T[], field: string): T {
  if (typeof value !== 'string' || !(allowed as readonly string[]).includes(value)) {
    throw new WireFormatError(`${field}: unknown value`);
  }
  return value as T;
}

/** Canonical nonnegative decimal string, at most `i64::MAX`. */
export function parseDecimal(value: unknown, field: string, allowZero: boolean): string {
  const raw = text(value, field);
  if (raw.length === 0 || !/^[0-9]+$/.test(raw)) {
    throw new WireFormatError(`${field}: expected canonical decimal string`);
  }
  if (raw.length > 1 && raw.startsWith('0')) {
    throw new WireFormatError(`${field}: leading zero`);
  }
  const parsed = BigInt(raw);
  if (parsed > MAX_WIRE_ID) {
    throw new WireFormatError(`${field}: out of range`);
  }
  if (!allowZero && parsed === 0n) {
    throw new WireFormatError(`${field}: must be positive`);
  }
  return raw;
}

export function parseId(value: unknown, field = 'id'): Id {
  return parseDecimal(value, field, false);
}

/** The profile-scoped token: exactly 64 lowercase hex characters. */
export function parseRevision(value: unknown, field = 'revision'): Revision {
  const raw = text(value, field);
  if (!/^[0-9a-f]{64}$/.test(raw)) {
    throw new WireFormatError(`${field}: expected a 64-character hex token`);
  }
  return raw;
}

/** A lowercase SHA-256 digest carried as text. */
export function parseSha256(value: unknown, field: string): string {
  const sha = text(value, field);
  if (!/^[0-9a-f]{64}$/.test(sha)) {
    throw new WireFormatError(`${field}: expected lowercase hex`);
  }
  return sha;
}

/** A literal `true`, used by result shapes that carry no other state. */
export function parseTrue(value: unknown, field: string): true {
  if (value !== true) {
    throw new WireFormatError(`${field}: expected true`);
  }
  return true;
}

/** A free-form string map, such as a row's user properties. */
export function parseProperties(value: unknown, field: string): Record<string, string> {
  const properties = record(value, field);
  const parsed: Record<string, string> = {};
  for (const [key, entry] of Object.entries(properties)) {
    parsed[key] = text(entry, `${field}.${key}`);
  }
  return parsed;
}

/** A review target, whose role union is narrower than the wire role union. */
export function parsePreviewFileTarget(value: unknown, field: string): Target {
  const target = record(value, field);
  return {
    role: oneOf(target.role, PREVIEW_TARGET_ROLES, `${field}.role`),
    path: text(target.path, `${field}.path`),
  };
}

export function parseDetail(value: unknown, field = 'detail'): Detail {
  const detail = record(value, field);
  const keys = Object.keys(detail);

  if ('index' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { index: integer(detail.index, `${field}.index`) };
  }
  if ('first' in detail || 'second' in detail) {
    if (keys.length !== 2 || !('first' in detail) || !('second' in detail)) {
      throw new WireFormatError(`${field}: incomplete pair`);
    }
    return {
      first: integer(detail.first, `${field}.first`),
      second: integer(detail.second, `${field}.second`),
    };
  }
  if ('kind' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { kind: oneOf(detail.kind, LIMIT_KINDS, `${field}.kind`) };
  }
  if ('reason' in detail) {
    if (keys.length !== 1) throw new WireFormatError(`${field}: unexpected keys`);
    return { reason: oneOf(detail.reason, REASONS, `${field}.reason`) };
  }
  throw new WireFormatError(`${field}: unknown shape`);
}

export function parseWireError(value: unknown, field = 'error'): WireError {
  const error = record(value, field);
  const code = oneOf(error.code, CODES, `${field}.code`);
  const message = error.message == null ? undefined : text(error.message, `${field}.message`);
  const base: WireError = message === undefined ? { code } : { code, message };
  if (error.detail == null) {
    return base;
  }
  return { ...base, detail: parseDetail(error.detail, `${field}.detail`) };
}

export function parseEnvelope<T>(
  value: unknown,
  parseResult: (value: unknown, field: string) => T,
): Envelope<T> {
  const envelope = record(value, 'envelope');
  const keys = Object.keys(envelope);

  if (envelope.ok === true) {
    if (keys.length !== 2 || !('result' in envelope) || 'error' in envelope) {
      throw new WireFormatError('envelope: unexpected success shape');
    }
    return { ok: true, result: parseResult(envelope.result, 'result') };
  }
  if (envelope.ok === false) {
    if (keys.length !== 2 || !('error' in envelope) || 'result' in envelope) {
      throw new WireFormatError('envelope: unexpected failure shape');
    }
    return { ok: false, error: parseWireError(envelope.error) };
  }
  throw new WireFormatError('envelope: missing ok flag');
}

/**
 * A status profile error. `null`/`undefined` mean the error is absent; any
 * other value must be an object (checked at the caller's `field` path) whose
 * fields are parsed as a `WireError` at the fixed `error` path.
 */
export function parseProfileError(value: unknown, field: string): WireError | null {
  if (value === null || value === undefined) {
    return null;
  }
  return parseWireError(record(value, field));
}

export function parseAvailability(value: unknown, field = 'availability'): Availability {
  const availability = record(value, field);
  const available = bool(availability.available, `${field}.available`);
  if (available) {
    if (availability.blocker !== undefined) {
      throw new WireFormatError(`${field}: available result carries a blocker`);
    }
    return { available: true };
  }
  return { available: false, blocker: parseWireError(availability.blocker, `${field}.blocker`) };
}

export function parseReconciliation(value: unknown, field = 'reconciliation'): Reconciliation {
  const reconciliation = record(value, field);
  const quarantined = list(reconciliation.quarantined, `${field}.quarantined`).map(
    (entry, index) => {
      const entryField = `${field}.quarantined[${index}]`;
      const leftover = record(entry, entryField);
      return {
        id: parseId(leftover.id, `${entryField}.id`),
        reason: oneOf(leftover.reason, QUARANTINE_REASONS, `${entryField}.reason`),
      };
    },
  );
  const quarantinedCount = integer(
    reconciliation.quarantinedCount,
    `${field}.quarantinedCount`,
  );
  if (quarantinedCount !== quarantined.length) {
    throw new WireFormatError(`${field}.quarantinedCount: does not match quarantined`);
  }
  return {
    reclaimed: list(reconciliation.reclaimed, `${field}.reclaimed`).map((id, index) =>
      parseId(id, `${field}.reclaimed[${index}]`),
    ),
    quarantined,
    quarantinedCount,
  };
}

export function parseSelection(value: unknown, field = 'selection'): Selection | null {
  if (value === null) {
    return null;
  }
  const selection = record(value, field);
  return {
    selectionId: parseId(selection.selectionId, `${field}.selectionId`),
    label: text(selection.label, `${field}.label`),
  };
}

export function parseFolderChoice(value: unknown, field = 'folder'): Selection {
  const selection = parseSelection(value, field);
  if (selection === null) {
    throw new WireFormatError(`${field}: expected a selection`);
  }
  return selection;
}

/** A native picker's absolute destination, or `null` when it was cancelled. */
export function parseSupportDestination(
  value: unknown,
  field = 'destination',
): string | null {
  return value === null ? null : text(value, field);
}
