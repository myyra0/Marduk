import { describe, expect, it } from 'vitest';
import fixture from './fixtures/wire-enums.json';
import * as enums from './wire.enums';
import * as wire from './wire';

// Every array the generator emits. If `wire.ts` stops re-exporting one, the
// namespace lookup below fails to compile.
const GENERATED = [
  'ARCHIVE_PREVIEW_FORMATS',
  'CODES',
  'DIRECTIONS',
  'FILE_BLACKLIST_KINDS',
  'FILE_BLACKLIST_MATCHES',
  'FILE_TARGET_ROLES',
  'GAME_ARCHIVE_KINDS',
  'GAME_CATALOG_AVAILABILITIES',
  'GAME_CATALOG_SOURCES',
  'GAME_DEPLOY_KINDS',
  'GAME_LAUNCH_KINDS',
  'GAME_PLUGIN_KINDS',
  'GAME_SAVE_KINDS',
  'GAME_SETTINGS_KINDS',
  'GROUP_ROW_STATUSES',
  'INSTALLER_CARDINALITIES',
  'INSTALLER_FORMATS',
  'INSTALLER_OPTION_STATES',
  'INSTALLER_PREVIEW_REASONS',
  'LIMIT_KINDS',
  'OPERATION_KINDS',
  'PROFILE_KINDS',
  'PROFILE_MOVE_METHODS',
  'PROFILE_ROW_KINDS',
  'REASONS',
  'RECONFIGURE_KINDS',
  'RETAINED_SLOTS',
  'SAVE_AVAILABILITIES',
  'SAVE_CHANGE_KINDS',
  'SAVE_CLEANUP_REASONS',
  'SAVE_CLEANUP_STATUSES',
  'SAVE_LOCATION_KINDS',
  'SAVE_STORES',
  'SCAN_ISSUE_KINDS',
  'SUPPORT_EXPORT_STATES',
] as const;

describe('generated wire enum arrays', () => {
  it('re-exports every generated array unchanged', () => {
    for (const name of GENERATED) {
      expect(wire[name]).toBe(enums[name]);
    }
  });

  it('keeps the preview roles inside the generated role union', () => {
    for (const role of wire.PREVIEW_ROLES) {
      expect(wire.FILE_TARGET_ROLES).toContain(role);
    }
  });

  // `QuarantineReason` is a storage enum carried as a plain string, so the
  // schema cannot emit its array. The Rust fixture remains its witness.
  it('matches the Rust quarantine reason fixture', () => {
    expect(Array.from(wire.QUARANTINE_REASONS)).toEqual(fixture.quarantineReasons);
  });
});
