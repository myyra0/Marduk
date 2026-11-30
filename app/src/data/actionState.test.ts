import { describe, expect, it } from 'vitest';

import { deriveActionState } from './actionState';
import fixture from '../transport/fixtures/games.json';
import { parseGameCatalog, type Availability, type GameCapabilities } from '../transport/wire';

const available: Availability = { available: true };
const unavailable: Availability = {
  available: false,
  blocker: { code: 'TargetUnavailable' },
};

const fileGame: GameCapabilities = {
  key: 'file-entry',
  displayName: 'File entry',
  deploy: 'files',
  launch: 'in_root',
  plugin: 'plugins_txt',
  settings: 'ini',
  save: 'documents',
  archive: 'bsa',
  availability: 'not_evaluated',
};

const configGame: GameCapabilities = {
  key: 'config-entry',
  displayName: 'Config entry',
  deploy: 'config',
  launch: 'external_program',
  plugin: 'content_list',
  settings: 'config_file',
  save: 'none',
  archive: 'bsa',
  availability: 'not_evaluated',
};

const bareGame: GameCapabilities = {
  key: 'bare-entry',
  displayName: 'Bare entry',
  deploy: 'none',
  launch: 'none',
  plugin: 'none',
  settings: 'none',
  save: 'none',
  archive: 'none',
  availability: 'not_evaluated',
};

describe('derived action state', () => {
  it('shows file deploy as Deploy and managed play from declared capabilities', () => {
    const state = deriveActionState(fileGame, available);
    expect(state.installation).toEqual({ available: true, blocker: null });
    expect(state.deploy).toEqual({ label: 'Deploy', enabled: true, blocker: null });
    expect(state.play).toEqual({
      label: 'Play',
      mode: 'managed',
      enabled: true,
      blocker: null,
    });
    expect(state.plugins).toEqual({ label: 'Plugins', enabled: true, blocker: null });
    expect(state.saves).toEqual({ label: 'Saves', enabled: true, blocker: null });
    expect(state.archives).toEqual({ label: 'Archives', enabled: true, blocker: null });
  });

  it('shows config deploy as Write config and external play', () => {
    const state = deriveActionState(configGame, available);
    expect(state.deploy).toEqual({ label: 'Write config', enabled: true, blocker: null });
    expect(state.play).toEqual({
      label: 'Play',
      mode: 'external',
      enabled: true,
      blocker: null,
    });
    // OpenMW declares no save provider; the action is absent, not empty.
    expect(state.saves).toBeNull();
    expect(state.plugins).toEqual({ label: 'Plugins', enabled: true, blocker: null });
    expect(state.archives).toEqual({ label: 'Archives', enabled: true, blocker: null });
  });

  it('hides every action for a title that declares no capability', () => {
    expect(deriveActionState(bareGame, available)).toEqual({
      installation: { available: true, blocker: null },
      deploy: null,
      play: null,
      plugins: null,
      saves: null,
      archives: null,
    });
  });

  it.each([
    ['nehrim', ['play', 'plugins', 'saves', 'archives']],
    ['enderalse', ['play', 'plugins', 'saves']],
    ['skyrimvr', ['plugins']],
    ['fallout76', ['deploy', 'play', 'plugins', 'saves', 'archives']],
    ['starfield', ['deploy', 'play', 'plugins', 'saves', 'archives']],
  ] as const)('hides the blocked actions for %s', (key, actions) => {
    const game = parseGameCatalog(fixture.result).find((entry) => entry.key === key);
    expect(game).toBeDefined();
    const state = deriveActionState(game!, available);
    for (const action of actions) expect(state[action]).toBeNull();
  });

  it('keeps available actions visible but blocked when the installation is absent', () => {
    const state = deriveActionState(fileGame, unavailable);
    expect(state.installation).toEqual({
      available: false,
      blocker: { code: 'TargetUnavailable' },
    });
    for (const action of [state.deploy, state.play, state.plugins, state.saves, state.archives]) {
      expect(action?.enabled).toBe(false);
      expect(action?.blocker).toEqual({ code: 'TargetUnavailable' });
    }
  });

  it('derives from kinds only, never from a key or display title', () => {
    const renamed: GameCapabilities = {
      ...fileGame,
      key: 'another-key',
      displayName: 'Another display title',
    };
    expect(deriveActionState(renamed, available)).toEqual(
      deriveActionState(fileGame, available),
    );
  });
});
