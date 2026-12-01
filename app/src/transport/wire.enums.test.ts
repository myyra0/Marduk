import { describe, expect, it } from 'vitest';
import fixture from './fixtures/wire-enums.json';
import * as enums from './wire.enums';
import * as wire from './wire';

describe('generated wire enum arrays', () => {
  it('re-exports every generated array unchanged', () => {
    const wireExports: Record<string, unknown> = wire;
    for (const [name, value] of Object.entries(enums)) {
      expect(wireExports[name]).toBe(value);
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
