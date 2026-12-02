import { describe, expect, it } from 'vitest';

import errorInvalidPath from './fixtures/error-invalid-path.json';
import errorLimit from './fixtures/error-limit.json';
import errorStalePlan from './fixtures/error-stale-plan.json';
import gamesFixture from './fixtures/games.json';
import installationScanFixture from './fixtures/installation-scan.json';
import installationsFixture from './fixtures/installations.json';
import launchDiscardFixture from './fixtures/launch-discard.json';
import launchIntentFixture from './fixtures/launch-intent.json';
import launchRecordFixture from './fixtures/launch-record.json';
import operationFixture from './fixtures/operation.json';
import preparedFixture from './fixtures/prepared.json';
import pluginViewFixture from './fixtures/plugin-view.json';
import previewFixture from './fixtures/preview.json';
import previewFullFixture from './fixtures/preview-full.json';
import mixedRootPreviewFixture from './fixtures/preview-mixed-root.json';
import profileHeadersFixture from './fixtures/profile-headers.json';
import profileViewFixture from './fixtures/profile-view.json';
import progressFixture from './fixtures/progress.json';
import restoreFixture from './fixtures/restore-no-active.json';
import snapshotFixture from './fixtures/snapshot.json';
import statusFixture from './fixtures/status.json';
import schema from './fixtures/wire.schema.json';
import {
  CLEANUP_STATES,
  LAUNCH_STATES,
  MANAGED_MODES,
  parseEnvelope,
  parseGameCapabilities,
  parseFileTarget,
  parseGameCatalog,
  parseGroupPreview,
  parseInstallationScan,
  parseInstallerPreview,
  parseLaunchDiscard,
  parseLaunchIntent,
  parseLaunchRecord,
  parseListedInstallation,
  parseOperation,
  parsePrepared,
  parsePluginView,
  parsePreview,
  parseProfileHeader,
  parseProfileView,
  parseProgress,
  parseRestoreResult,
  parseSnapshot,
  parseWorkspaceStatus,
  WireFormatError,
} from './wire';

const MAX_SAFE = BigInt(Number.MAX_SAFE_INTEGER);

function draft(raw: unknown, mutate: (value: any) => void): unknown {
  const copy = JSON.parse(JSON.stringify(raw)) as any;
  mutate(copy);
  return copy;
}

function installerPreview(target: { role: string; path: string }) {
  return {
    planId: '1',
    sessionId: '2',
    profileId: preparedFixture.result.profileId,
    at: '1',
    expectedRevision: preparedFixture.result.expectedRevision,
    children: [{
      index: 0,
      target: { kind: 'append', name: 'Fixture' },
      files: [{
        source: target.path,
        target,
        sha256: preparedFixture.result.archiveSha256,
        len: 1,
      }],
    }],
  };
}

describe('Rust-generated wire fixtures', () => {
  it('keeps IDs and revisions above 2^53 as exact decimal strings', () => {
    const envelope = parseEnvelope(statusFixture, parseWorkspaceStatus);
    expect(envelope.ok).toBe(true);
    if (!envelope.ok) return;

    const status = envelope.result;
    expect(status.profile!.revision).toBe('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');
    expect(status.profile!.members[0].id).toBe('9007199254740997');
    expect(BigInt(status.profile!.members[0].id)).toBeGreaterThan(MAX_SAFE);
    expect(status.installation?.id).toBe('9007199254740993');
    expect(status.activeGenerationId).toBe('9223372036854775804');
    expect(status.deployment?.owner).toBe(
      '/home/user/.local/share/com.marduk.desktop',
    );

    // A JSON round trip must not turn the decimal text into a number.
    const roundTripped = JSON.parse(JSON.stringify(status)) as typeof status;
    expect(roundTripped.profile!.revision).toBe('0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef');
    expect(typeof roundTripped.profile!.members[0].id).toBe('string');
  });

  it('parses every success DTO shape', () => {
    const snapshot = parseEnvelope(snapshotFixture, parseSnapshot);
    expect(snapshot.ok && snapshot.result.members).toHaveLength(2);

    const operation = parseEnvelope(operationFixture, parseOperation);
    expect(operation.ok && operation.result.phase).toBe('completed');

    const prepared = parseEnvelope(preparedFixture, parsePrepared);
    expect(prepared.ok && prepared.result.archiveSha256).toHaveLength(64);

    const preview = parseEnvelope(previewFixture, parsePreview);
    expect(preview.ok && preview.result.blockers).toHaveLength(2);

    const restore = parseEnvelope(restoreFixture, parseRestoreResult);
    expect(restore).toEqual({
      ok: true,
      result: { outcome: 'noActiveDeployment', code: 'NoActiveDeployment' },
    });
  });

  it('decodes the REFramework Lua import mapping', () => {
    const accepted = draft(preparedFixture, (value) => {
      value.result.mapping = 'reframework_lua';
      value.result.files[0].path = 'reframework/autorun/start.lua';
    });
    const parsed = parseEnvelope(accepted, parsePrepared);
    expect(parsed.ok && parsed.result.mapping).toBe('reframework_lua');
    expect(parsed.ok && parsed.result.files[0]?.role).toBe('data');
    expect(parsed.ok && parsed.result.files[0]?.path).toBe('reframework/autorun/start.lua');

    const rejected = draft(preparedFixture, (value) => {
      value.result.mapping = 'not_a_prepared_mapping';
    });
    expect(() => parseEnvelope(rejected, parsePrepared)).toThrow(/result\.mapping/);
  });

  it('decodes the family layout import mapping', () => {
    const accepted = draft(preparedFixture, (value) => {
      value.result.mapping = 'family_layout';
      value.result.files[0].path = 'BepInEx/plugins/Fixture/Example.dll';
    });
    const parsed = parseEnvelope(accepted, parsePrepared);
    expect(parsed.ok && parsed.result.mapping).toBe('family_layout');
    expect(parsed.ok && parsed.result.files[0]?.role).toBe('data');
    expect(parsed.ok && parsed.result.files[0]?.path).toBe(
      'BepInEx/plugins/Fixture/Example.dll',
    );

    const rejected = draft(preparedFixture, (value) => {
      value.result.mapping = 'not_a_prepared_mapping';
    });
    expect(() => parseEnvelope(rejected, parsePrepared)).toThrow(/result\.mapping/);
  });

  it('parses a plugin view and refuses a malformed one', () => {
    const view = parseEnvelope(pluginViewFixture, parsePluginView);
    expect(view.ok && view.result.at).toBe(
      'cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc',
    );
    expect(view.ok && view.result.profile.map((entry) => entry.name)).toEqual([
      'Skyrim.esm',
      'Update.esm',
      'One.esp',
      'Two.esp',
    ]);
    expect(view.ok && view.result.profile[0]?.implicit).toBe(true);
    expect(view.ok && view.result.live.absent).toBe(false);
    expect(view.ok && view.result.live.entries[3]?.enabled).toBe(false);

    const shortHash = draft(pluginViewFixture, (value) => {
      value.result.at = 'abc';
    });
    expect(() => parseEnvelope(shortHash, parsePluginView)).toThrow(WireFormatError);

    const nonBoolean = draft(pluginViewFixture, (value) => {
      value.result.profile[0].enabled = 'yes';
    });
    expect(() => parseEnvelope(nonBoolean, parsePluginView)).toThrow(WireFormatError);
  });

  it('parses full preview settings and still accepts the old preview shape', () => {
    const full = parseEnvelope(previewFullFixture, parsePreview);
    expect(full.ok && full.result.settings).toBe('full');
    expect(full.ok && full.result.plugins).toMatchObject({
      role: 'plugin_settings',
      len: 42,
    });
    expect(full.ok && full.result.ini?.map((entry) => entry.role)).toEqual([
      'game_ini',
    ]);
    expect(full.ok && full.result.ignoredLiveEntries).toEqual(['# manual']);

    const old = parseEnvelope(previewFixture, parsePreview);
    expect(old.ok && old.result.settings).toBe('assets_only');
    expect(old.ok && old.result.plugins).toBeUndefined();
    expect(old.ok && old.result.ini).toBeUndefined();
    expect(old.ok && old.result.ignoredLiveEntries).toBeUndefined();
  });

  it('accepts the GameRoot target in review and installer previews', () => {
    const gameRoot = mixedRootPreviewFixture.result.files[1].target;
    const prepared = draft(preparedFixture, (value) => {
      value.result.files[0] = gameRoot;
    });
    const reviewed = parseEnvelope(prepared, parsePrepared);
    expect(reviewed.ok && reviewed.result.files[0]?.role).toBe('game_root');

    const installer = installerPreview(gameRoot);
    const preview = parseInstallerPreview(installer);
    expect(preview.children[0]?.files[0]?.target.role).toBe('game_root');
  });

  it('refuses a plugin_settings target in review and installer previews', () => {
    const target = { role: 'plugin_settings', path: 'config/plugin.toml' };
    const prepared = draft(preparedFixture, (value) => {
      value.result.files[0] = target;
    });
    expect(() => parseEnvelope(prepared, parsePrepared)).toThrow(WireFormatError);
    expect(() => parseInstallerPreview(installerPreview(target))).toThrow(WireFormatError);
  });

  it('refuses a game_ini target in review and installer previews', () => {
    const target = { role: 'game_ini', path: 'config/game.ini' };
    const prepared = draft(preparedFixture, (value) => {
      value.result.files[0] = target;
    });
    expect(() => parseEnvelope(prepared, parsePrepared)).toThrow(WireFormatError);
    expect(() => parseInstallerPreview(installerPreview(target))).toThrow(WireFormatError);
  });

  it('parses installation and profile workspace DTOs', () => {
    const scan = parseEnvelope(installationScanFixture, parseInstallationScan);
    expect(scan.ok && scan.result.candidates[0]?.selectionId).toBe('9007199254741015');
    expect(scan.ok && scan.result.issues.map((issue) => issue.kind)).toEqual([
      'unreadable',
      'invalid_metadata',
    ]);

    const installations = parseEnvelope(installationsFixture, (value, field) => {
      expect(Array.isArray(value)).toBe(true);
      return (value as unknown[]).map((entry, index) =>
        parseListedInstallation(entry, `${field}[${index}]`),
      );
    });
    expect(installations.ok && installations.result[0]).toMatchObject({
      id: '9007199254740993',
      gameKey: 'skyrim_se',
      selected: true,
    });
    expect(installations.ok && installations.result[1]?.target.available).toBe(false);

    const headers = parseEnvelope(profileHeadersFixture, (value, field) =>
      (value as unknown[]).map((entry, index) =>
        parseProfileHeader(entry, `${field}[${index}]`),
      ),
    );
    expect(headers.ok && headers.result[0]?.at).toBe(
      'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
    );

    const view = parseEnvelope(profileViewFixture, parseProfileView);
    expect(view.ok && view.result.modlistAt).toBe(
      'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
    );
    expect(view.ok && view.result.rows.map((row) => row.kind)).toEqual([
      'mod',
      'separator',
      'mod',
    ]);
    expect(view.ok && view.result.rows[0]?.notes).toBe(
      'Installed from a reviewed archive.',
    );
  });

  it('refuses a profile view whose modlist token is not the scoped shape', () => {
    const broken = draft(profileViewFixture, (value) => {
      value.result.modlistAt = 'short';
    });
    expect(() => parseEnvelope(broken, parseProfileView)).toThrow(WireFormatError);

    const unknownRow = draft(profileViewFixture, (value) => {
      value.result.rows[0].kind = 'folder';
    });
    expect(() => parseEnvelope(unknownRow, parseProfileView)).toThrow(WireFormatError);
  });

  it('parses a reported stage displacement without relabeling the slot', () => {
    const reported = draft(statusFixture, (value) => {
      value.result.pending.retained[0].slot = 'stage';
    });
    const envelope = parseEnvelope(reported, parseWorkspaceStatus);
    expect(envelope.ok && envelope.result.pending?.retained[0].slot).toBe('stage');
  });

  it('parses pending transfer receipts from status and refuses malformed ones', () => {
    const receipt = {
      sourceProfileId: '9007199254740995',
      sourceMemberId: '9007199254740997',
      sourceRevision:
        '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef',
      targetProfileId: '9007199254740996',
      targetMemberId: '9007199254741001',
      targetModId: '9007199254741003',
    };
    const withReceipt = draft(statusFixture, (value) => {
      value.result.pendingTransfers = [receipt];
    });
    const envelope = parseEnvelope(withReceipt, parseWorkspaceStatus);
    expect(envelope.ok && envelope.result.pendingTransfers).toEqual([receipt]);

    const missing = draft(statusFixture, (value) => {
      delete value.result.pendingTransfers;
    });
    expect(() => parseEnvelope(missing, parseWorkspaceStatus)).toThrow(WireFormatError);

    const malformed = draft(statusFixture, (value) => {
      value.result.pendingTransfers = [{ ...receipt, sourceRevision: 'short' }];
    });
    expect(() => parseEnvelope(malformed, parseWorkspaceStatus)).toThrow(WireFormatError);
  });

  it('parses optional operation details and progress counts', () => {
    const operation = parseOperation({
      id: '1',
      kind: 'restore',
      phase: 'completed',
      generationId: null,
      blocker: null,
      retained: [],
      retainedFiles: [
        {
          operationId: '2',
          ordinal: 0,
          direction: 'forward',
          slot: 'original',
          role: 'game_root',
          path: '/game/retained',
        },
      ],
      captures: [
        {
          role: 'game_ini',
          path: '/game/plugin.ini',
          phase: 'capturing',
          retained: '/game/retained-capture',
        },
      ],
    });
    expect(operation.retainedFiles?.[0]?.role).toBe('game_root');
    expect(operation.captures?.[0]?.retained).toBe('/game/retained-capture');
    expect(parseFileTarget({ role: 'game_root', path: '/game/Data' }).role).toBe(
      'game_root',
    );

    const bare = parseOperation({
      id: '1',
      kind: 'deploy',
      phase: 'preparing',
      generationId: null,
      blocker: null,
      retained: [],
    });
    expect(bare.retainedFiles).toBeUndefined();
    expect(bare.captures).toBeUndefined();

    expect(() =>
      parseOperation({
        ...bare,
        retainedFiles: [
          {
            operationId: '2',
            ordinal: 0,
            direction: 'forward',
            slot: 'original',
            role: 'game_root',
          },
        ],
      }),
    ).toThrow(/retainedFiles\[0\]\.path/);

    expect(
      parseProgress({
        operationId: '3',
        sequence: '4',
        phase: 'applying',
        completed: 5,
        total: 8,
      }),
    ).toMatchObject({ completed: 5, total: 8 });

    const bareProgress = parseProgress({
      operationId: '3',
      sequence: '4',
      phase: 'applying',
    });
    expect(bareProgress.completed).toBeUndefined();
    expect(bareProgress.total).toBeUndefined();
  });

  it('parses every group winner role and refuses an unknown one', () => {
    const group = {
      planId: '1',
      spec: { members: [], exclusions: [] },
      rows: [],
      counts: { effectiveRows: 0, excludedRows: 0, missingOwners: 0 },
      winners: [
        {
          role: 'game_root',
          path: '/game/Data/plugin.ini',
          owner: { profileId: '2', memberId: '3' },
        },
      ],
    };
    expect(parseGroupPreview(group).winners[0]?.role).toBe('game_root');

    expect(() =>
      parseGroupPreview({
        ...group,
        winners: [{ ...group.winners[0], role: 'unknown_role' }],
      }),
    ).toThrow(/winners\[0\]\.role/);
  });

  it('parses the bare progress channel payload', () => {
    expect(progressFixture).toEqual({
      operationId: '9223372036854775801',
      sequence: '9007199254741009',
      phase: 'applying',
    });
    expect(parseProgress(progressFixture)).toEqual({
      operationId: '9223372036854775801',
      sequence: '9007199254741009',
      phase: 'applying',
    });
  });

  it('keeps the stable code and detail while carrying message as context', () => {
    const original = parseEnvelope(errorInvalidPath, () => null);
    expect(original).toEqual({
      ok: false,
      error: { code: 'InvalidPath', detail: { reason: 'MissingParent' } },
    });

    const withWording = draft(errorInvalidPath, (value) => {
      value.error.message = 'The selected folder is not usable on this device.';
    });
    expect(parseEnvelope(withWording, () => null)).toEqual({
      ok: false,
      error: {
        code: 'InvalidPath',
        detail: { reason: 'MissingParent' },
        message: 'The selected folder is not usable on this device.',
      },
    });
  });

  it('treats null error detail and message as absent', () => {
    const nulled = draft(errorInvalidPath, (value) => {
      value.error.detail = null;
      value.error.message = null;
    });
    expect(parseEnvelope(nulled, () => null)).toEqual({
      ok: false,
      error: { code: 'InvalidPath' },
    });
  });

  it('parses limit details and detail-free blockers', () => {
    expect(parseEnvelope(errorLimit, () => null)).toEqual({
      ok: false,
      error: { code: 'LimitExceeded', detail: { kind: 'Entries' } },
    });
    expect(parseEnvelope(errorStalePlan, () => null)).toEqual({
      ok: false,
      error: { code: 'StalePlan' },
    });
  });

  it('refuses invalid DTOs instead of coercing them', () => {
    type Parser = (value: unknown, field: string) => unknown;
    const cases: Array<[string, unknown, Parser]> = [
      [
        'numeric member id',
        draft(statusFixture, (value) => {
          value.result.profile.members[0].id = 9007199254740993;
        }),
        parseWorkspaceStatus,
      ],
      [
        'leading zero',
        draft(statusFixture, (value) => {
          value.result.profile.members[0].id = '09007199254740993';
        }),
        parseWorkspaceStatus,
      ],
      [
        'above i64::MAX',
        draft(statusFixture, (value) => {
          value.result.profile.revision = '9223372036854775808';
        }),
        parseWorkspaceStatus,
      ],
      [
        'negative revision',
        draft(statusFixture, (value) => {
          value.result.profile.revision = '-1';
        }),
        parseWorkspaceStatus,
      ],
      [
        'missing modId',
        draft(statusFixture, (value) => {
          delete value.result.profile.members[0].modId;
        }),
        parseWorkspaceStatus,
      ],
      [
        'blocked without a blocker',
        draft(statusFixture, (value) => {
          delete value.result.availability.deploy.blocker;
        }),
        parseWorkspaceStatus,
      ],
      [
        'available with a blocker',
        draft(statusFixture, (value) => {
          value.result.availability.target.blocker = { code: 'Busy' };
        }),
        parseWorkspaceStatus,
      ],
      [
        'missing activeGenerationId',
        draft(statusFixture, (value) => {
          delete value.result.activeGenerationId;
        }),
        parseWorkspaceStatus,
      ],
      [
        'missing deployment',
        draft(statusFixture, (value) => {
          delete value.result.deployment;
        }),
        parseWorkspaceStatus,
      ],
      [
        'deployment without an owner',
        draft(statusFixture, (value) => {
          delete value.result.deployment.owner;
        }),
        parseWorkspaceStatus,
      ],
      [
        'unknown operation phase',
        draft(operationFixture, (value) => {
          value.result.phase = 'sideways';
        }),
        parseOperation,
      ],
      [
        'unknown pending phase',
        draft(statusFixture, (value) => {
          value.result.pending.phase = 'sideways';
        }),
        parseWorkspaceStatus,
      ],
      [
        'fractional ordinal',
        draft(statusFixture, (value) => {
          value.result.pending.retained[0].ordinal = 1.5;
        }),
        parseWorkspaceStatus,
      ],
      [
        'unknown error code',
        draft(errorStalePlan, (value) => {
          value.error.code = 'SomethingElse';
        }),
        () => null,
      ],
      [
        'unknown detail shape',
        draft(errorInvalidPath, (value) => {
          value.error.detail = { path: '/home/user/secret' };
        }),
        () => null,
      ],
      [
        'success envelope carrying an error',
        draft(statusFixture, (value) => {
          value.error = { code: 'Busy' };
        }),
        parseWorkspaceStatus,
      ],
    ];

    for (const [name, value, parse] of cases) {
      expect(() => parseEnvelope(value, parse), name).toThrow(WireFormatError);
    }
  });
});

describe('game catalogue wire', () => {
  const catalog = gamesFixture.result;

  it('parses the complete built-in catalogue fixture', () => {
    expect(catalog).toHaveLength(150);
    expect(parseGameCatalog(catalog)).toEqual(catalog);
    expect(parseGameCapabilities(catalog[0])).toEqual(catalog[0]);
  });

  it('preserves user provenance without treating it as availability', () => {
    const user = { ...catalog[0], key: 'daffy', source: 'user' };
    expect(parseGameCatalog([user])).toEqual([user]);
  });

  it.each([
    ['deploy', 'archive'],
    ['launch', 'in_process'],
    ['plugin', 'load_order'],
    ['settings', 'registry'],
    ['save', 'cloud'],
    ['archive', 'pak'],
    ['source', 'installed'],
    ['availability', 'available'],
  ])('refuses an unknown %s kind', (field, value) => {
    expect(() =>
      parseGameCapabilities(draft(catalog[0], (entry) => {
        entry[field] = value;
      })),
    ).toThrow(WireFormatError);
  });

  it('refuses a missing field or an unknown field', () => {
    expect(() =>
      parseGameCapabilities(draft(catalog[0], (entry) => {
        delete entry.displayName;
      })),
    ).toThrow(WireFormatError);
    expect(() =>
      parseGameCapabilities(draft(catalog[0], (entry) => {
        entry.extra = true;
      })),
    ).toThrow(WireFormatError);
  });
});

describe('launch response wire', () => {
  /** The generated `LaunchExecutable.kind` union, read from the schema. */
  const EXECUTABLE_KINDS = (
    schema.$defs.LaunchExecutable.properties.kind as { enum: readonly string[] }
  ).enum;

  /** A token the closed set cannot contain, derived from the set itself. */
  function outside(allowed: readonly string[]): string {
    const token = `${allowed.join('_')}_unknown`;
    expect(allowed).not.toContain(token);
    return token;
  }

  it('parses the launch fixtures', () => {
    expect(parseEnvelope(launchIntentFixture, parseLaunchIntent)).toEqual(launchIntentFixture);
    expect(parseEnvelope(launchRecordFixture, parseLaunchRecord)).toEqual(launchRecordFixture);
    expect(parseEnvelope(launchDiscardFixture, parseLaunchDiscard)).toEqual(launchDiscardFixture);
  });

  it('refuses a launch token outside its generated set', () => {
    const cases: Array<[string, unknown, (value: unknown, field: string) => unknown]> = [
      [
        'mode',
        draft(launchIntentFixture, (value) => {
          value.result.mode = outside(MANAGED_MODES);
        }),
        parseLaunchIntent,
      ],
      [
        'executable kind',
        draft(launchIntentFixture, (value) => {
          value.result.executable.kind = outside(EXECUTABLE_KINDS);
        }),
        parseLaunchIntent,
      ],
      [
        'launch state',
        draft(launchRecordFixture, (value) => {
          value.result.launch.state = outside(LAUNCH_STATES);
        }),
        parseLaunchRecord,
      ],
      [
        'cleanup state',
        draft(launchRecordFixture, (value) => {
          value.result.cleanup.state = outside(CLEANUP_STATES);
        }),
        parseLaunchRecord,
      ],
    ];

    for (const [name, value, parse] of cases) {
      expect(() => parseEnvelope(value, parse), name).toThrow(WireFormatError);
    }
  });

  it('refuses a malformed launch id or revision', () => {
    const cases: Array<[string, unknown, (value: unknown, field: string) => unknown]> = [
      [
        'launchId',
        draft(launchIntentFixture, (value) => {
          value.result.launchId = '1.5';
        }),
        parseLaunchIntent,
      ],
      [
        'profileId',
        draft(launchIntentFixture, (value) => {
          value.result.profileId = '0x10';
        }),
        parseLaunchIntent,
      ],
      [
        'revision',
        draft(launchIntentFixture, (value) => {
          value.result.revision = 'a'.repeat(63);
        }),
        parseLaunchIntent,
      ],
    ];

    for (const [name, value, parse] of cases) {
      expect(() => parseEnvelope(value, parse), name).toThrow(WireFormatError);
    }
  });
});
