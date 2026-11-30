import { describe, expect, it } from 'vitest';

import catalog from '../transport/fixtures/games.json';
import { parseGameCatalog, type GameCapabilities } from '../transport/wire';
import { deriveActionState } from './actionState';
import { gameCapability } from './model';

const builtin = parseGameCatalog(catalog.result).find((game) => game.key === 'skyrim_se')!;
const userRow: GameCapabilities = {
  ...builtin,
  source: 'user',
  deploy: 'none',
  launch: 'none',
  plugin: 'none',
  settings: 'none',
  save: 'none',
  archive: 'none',
};

describe('installation catalogue lookup', () => {
  it('keeps a user row sharing a built-in key out of that installation’s actions', () => {
    const capability = gameCapability([userRow, builtin], builtin.key);
    expect(capability).toEqual(builtin);

    const state = deriveActionState(capability!, { available: true });
    expect(state.deploy).toEqual({ label: 'Deploy', enabled: true, blocker: null });
    expect(state.play).toEqual({
      label: 'Play',
      mode: 'managed',
      enabled: true,
      blocker: null,
    });
    expect(state.saves).not.toBeNull();
  });

  it('does not resolve a user-only row as an installation capability', () => {
    expect(gameCapability([userRow], userRow.key)).toBeUndefined();
  });
});
