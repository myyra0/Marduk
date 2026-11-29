import { describe, expect, it } from 'vitest';
import fixture from './fixtures/wire-enums.json';
import {
  CODES,
  GAME_ARCHIVE_KINDS,
  GAME_CATALOG_AVAILABILITIES,
  GAME_DEPLOY_KINDS,
  GAME_LAUNCH_KINDS,
  GAME_PLUGIN_KINDS,
  GAME_SAVE_KINDS,
  GAME_SETTINGS_KINDS,
  LIMIT_KINDS,
  QUARANTINE_REASONS,
  REASONS,
} from './wire';

// The fixture is generated from the Rust enums by
// `UPDATE_WIRE_ENUMS=1 cargo test -p marduk-workspace --test wire_enums`.
describe('wire enum mirrors', () => {
  it('matches the Rust fixture in declaration order', () => {
    expect(Array.from(CODES)).toEqual(fixture.codes);
    expect(Array.from(REASONS)).toEqual(fixture.reasons);
    expect(Array.from(LIMIT_KINDS)).toEqual(fixture.limitKinds);
    expect(Array.from(QUARANTINE_REASONS)).toEqual(fixture.quarantineReasons);
    expect(Array.from(GAME_DEPLOY_KINDS)).toEqual(fixture.gameDeployKinds);
    expect(Array.from(GAME_LAUNCH_KINDS)).toEqual(fixture.gameLaunchKinds);
    expect(Array.from(GAME_PLUGIN_KINDS)).toEqual(fixture.gamePluginKinds);
    expect(Array.from(GAME_SETTINGS_KINDS)).toEqual(fixture.gameSettingsKinds);
    expect(Array.from(GAME_SAVE_KINDS)).toEqual(fixture.gameSaveKinds);
    expect(Array.from(GAME_ARCHIVE_KINDS)).toEqual(fixture.gameArchiveKinds);
    expect(Array.from(GAME_CATALOG_AVAILABILITIES)).toEqual(
      fixture.gameCatalogAvailabilities,
    );
  });
});
