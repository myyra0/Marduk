import { describe, expect, it } from 'vitest';
import fixture from './fixtures/wire-enums.json';
import { CODES, LIMIT_KINDS, QUARANTINE_REASONS, REASONS } from './wire';

// The fixture is generated from the Rust enums by
// `UPDATE_WIRE_ENUMS=1 cargo test -p marduk-workspace --test wire_enums`.
describe('wire enum mirrors', () => {
  it('matches the Rust fixture in declaration order', () => {
    expect(Array.from(CODES)).toEqual(fixture.codes);
    expect(Array.from(REASONS)).toEqual(fixture.reasons);
    expect(Array.from(LIMIT_KINDS)).toEqual(fixture.limitKinds);
    expect(Array.from(QUARANTINE_REASONS)).toEqual(fixture.quarantineReasons);
  });
});
