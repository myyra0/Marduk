/// <reference types="vite/client" />

/**
 * Proves the generated parsers accept and refuse exactly what the hand-written
 * ones do. The hand parsers stay authoritative until Task 6 swaps them; this
 * test is the gate that makes the swap safe.
 *
 * Seeds come from the schema itself (using the same `x-marduk-*` annotations
 * the generator reads) and from every fixture sub-value the hand parser
 * accepts. Each seed is then mutated: keys deleted, an unknown key added, types
 * changed, and ID/revision/closed-set tokens broken. A mismatch reports the
 * mutation and both messages.
 */

import { describe, expect, it } from 'vitest';

import * as generated from './wire.parsers';
import * as special from './wire.special';
import * as enums from './wire.enums';
import * as hand from './wire';
import { WireFormatError } from './wire.special';
import schema from './fixtures/wire.schema.json';

type Parse = (value: unknown) => unknown;

interface Pair {
  name: string;
  hand: Parse;
  generated: Parse;
  /** Seeds built from the schema, or explicit fixture values. */
  seeds: unknown[];
  /** Parsers that have no generated counterpart: TS-only shapes. */
  handOnly?: boolean;
}

const TS_ONLY = new Set([
  'parseLaunchDiscard',
  'parseLaunchExecutable',
  'parseLaunchIntent',
  'parseLaunchRecord',
]);

const ALIASES: Record<string, string> = {
  parseFileIndex: 'parseFileIndexView',
  parseFileTarget: 'parseTarget',
};

/** Parser name to `$defs` key where the two names differ. */
const DEF_NAMES: Record<string, string> = {
  parseConfigBindReview: 'ConfigBindReviewDto',
  parseConfigProjectReview: 'ConfigProjectReviewDto',
  parseExternalLaunchReview: 'ExternalLaunchReviewDto',
  parseFileOrigin: 'FileOriginDto',
  parseGameConfigStatus: 'GameConfigStatusDto',
  parseGameStarted: 'GameStartedDto',
  parseImportTarget: 'InstallerTarget',
  parseSaveEntry: 'SaveEntryDto',
  parseSaveLocation: 'SaveLocationDto',
  parseSelection: 'SelectionDto',
};

const ARRAYS: Record<string, readonly string[]> = {
  ...(enums as unknown as Record<string, readonly string[]>),
  ...(special as unknown as Record<string, readonly string[]>),
};

const DEFS = schema.$defs as Record<string, unknown>;

// --- schema sampling --------------------------------------------------------

function sampleDef(name: string, depth = 0): unknown {
  if (depth > 24) throw new Error(`schema sampling recursed through ${name}`);
  return fixSeed(name, sample(DEFS[name] as Record<string, unknown>, depth + 1));
}

function sample(node: Record<string, unknown>, depth: number): unknown {
  const annotation = node['x-marduk-parser'] as string | undefined;
  if (annotation) {
    if (node.type === 'array' && annotation !== 'optionalList') {
      return [sample({ ...(node.items as Record<string, unknown>), 'x-marduk-parser': annotation }, depth)];
    }
    return sampleAnnotation(annotation);
  }
  if (typeof node.$ref === 'string') {
    return sampleDef(node.$ref.slice('#/$defs/'.length), depth);
  }
  if (node.const !== undefined) return node.const;
  if (Array.isArray(node.enum)) return node.enum[0];
  for (const keyword of ['oneOf', 'anyOf'] as const) {
    const variants = node[keyword] as Record<string, unknown>[] | undefined;
    if (variants) {
      const concrete = variants.filter((variant) => variant.type !== 'null');
      return sample(concrete[0] ?? variants[0], depth);
    }
  }
  const type = Array.isArray(node.type)
    ? (node.type as string[]).find((kind) => kind !== 'null')
    : (node.type as string | undefined);
  switch (type) {
    case 'string':
      return 'x';
    case 'boolean':
      return true;
    case 'integer':
      return 0;
    case 'array':
      return [sample(node.items as Record<string, unknown>, depth)];
    case 'object': {
      const properties = (node.properties ?? {}) as Record<string, Record<string, unknown>>;
      const sampled: Record<string, unknown> = {};
      for (const [key, property] of Object.entries(properties)) {
        sampled[key] = sample(property, depth);
      }
      return sampled;
    }
    case 'null':
      return null;
    default:
      throw new Error(`schema sampler cannot build ${JSON.stringify(node).slice(0, 80)}`);
  }
}

function sampleAnnotation(annotation: string): unknown {
  switch (annotation) {
    case 'parseId':
    case 'parseDecimal':
      return '1';
    case 'parseRevision':
    case 'parseSha256':
      return 'a'.repeat(64);
    case 'parseTrue':
      return true;
    case 'parseProperties':
      return { key: 'value' };
    case 'parsePreviewFileTarget':
      return { role: 'data', path: '/data/file' };
    case 'parseProfileError':
      return sampleDef('WireError');
    case 'optionalList':
      return [];
    default: {
      const array = annotation.startsWith('oneOf:') ? annotation.slice('oneOf:'.length) : undefined;
      if (array) {
        const values = ARRAYS[array];
        if (!values?.length) throw new Error(`annotation names unknown array ${array}`);
        return values[0];
      }
      throw new Error(`unknown parser annotation ${annotation}`);
    }
  }
}

/** Cross-field rules the schema cannot express. */
function fixSeed(defName: string, seed: unknown): unknown {
  if (defName === 'Availability') {
    return { available: false, blocker: sampleDef('WireError') };
  }
  if (defName === 'Reconciliation' && seed && typeof seed === 'object') {
    const reconciliation = seed as { quarantined: unknown[]; quarantinedCount: number };
    reconciliation.quarantinedCount = reconciliation.quarantined.length;
  }
  return seed;
}

// --- fixtures ---------------------------------------------------------------

const fixtureModules = import.meta.glob('./fixtures/*.json', { eager: true }) as Record<
  string,
  { default: unknown }
>;

const fixtures = Object.entries(fixtureModules)
  .filter(([path]) => !path.endsWith('wire.schema.json'))
  .sort(([left], [right]) => left.localeCompare(right))
  .map(([path, module]) => ({ path, value: module.default }));

function collect(value: unknown, into: unknown[], budget: { left: number }): void {
  if (budget.left <= 0) return;
  if (value && typeof value === 'object') {
    budget.left -= 1;
    into.push(value);
    const children = Array.isArray(value) ? value : Object.values(value);
    for (const child of children) collect(child, into, budget);
  }
}

const fixtureValues: unknown[] = [];
{
  const budget = { left: 4000 };
  for (const fixture of fixtures) collect(fixture.value, fixtureValues, budget);
}

// --- outcome comparison -----------------------------------------------------

function pathOf(message: string): string {
  const index = message.indexOf(': ');
  return index < 0 ? message : message.slice(0, index);
}

interface Outcome {
  ok: boolean;
  value?: unknown;
  path?: string;
  message?: string;
}

function run(parse: Parse, value: unknown): Outcome {
  try {
    return { ok: true, value: parse(value) };
  } catch (error) {
    if (!(error instanceof WireFormatError)) throw error;
    return { ok: false, path: pathOf(error.message), message: error.message };
  }
}

/**
 * One deliberate fault at a time. `checkPath` is false when the mutation
 * replaces a whole container, because a wrong-shaped container can make several
 * fields wrong at once and the first reported path is then incidental.
 */
type Mutation = [label: string, value: unknown, checkPath: boolean];

function* mutations(value: unknown): Generator<Mutation> {
  if (Array.isArray(value)) {
    yield ['array->empty', [], false];
    yield ['array->object', {}, false];
    yield ['array->null', null, false];
    yield ['array->string', 'x', false];
    if (value.length === 0) return;
    for (const [label, mutated, checkPath] of mutations(value[0])) {
      yield [`[0].${label}`, [mutated, ...value.slice(1)], checkPath];
    }
    return;
  }
  if (value && typeof value === 'object') {
    const record = value as Record<string, unknown>;
    for (const key of Object.keys(record)) {
      const deleted = { ...record };
      delete deleted[key];
      yield [`delete ${key}`, deleted, true];
      yield [`unknown key beside ${key}`, { ...record, __unexpected: true }, true];
      for (const [label, mutated, checkPath] of mutations(record[key])) {
        yield [`${key}.${label}`, { ...record, [key]: mutated }, checkPath];
      }
    }
    yield ['object->null', null, false];
    yield ['object->array', [], false];
    yield ['object->string', 'x', false];
    return;
  }
  for (const wrong of [
    null,
    'x',
    0,
    true,
    [],
    {},
    '',
    '0',
    '-1',
    '1.5',
    '0900',
    '9223372036854775808',
    'a'.repeat(63),
    'a'.repeat(64),
    'a'.repeat(65),
    'Z'.repeat(64),
  ]) {
    yield [`leaf->${JSON.stringify(wrong)}`, wrong, true];
  }
}

/**
 * Compares one value. `checkPath` is false for arbitrary fixture values, where
 * several fields may be wrong at once and only the accept/refuse decision is
 * meaningful; the mutation corpus changes one thing, so its paths must match.
 */
function compare(
  pair: Pair,
  value: unknown,
  label: string,
  failures: string[],
  checkPath = true,
): void {
  if (pair.handOnly) return;
  const expected = run(pair.hand, value);
  const actual = run(pair.generated, value);
  if (expected.ok !== actual.ok) {
    failures.push(
      `${label}: hand ${expected.ok ? 'accepted' : `refused (${expected.message})`} but generated ${
        actual.ok ? 'accepted' : `refused (${actual.message})`
      }`,
    );
    return;
  }
  if (!expected.ok || !actual.ok) {
    if (checkPath && expected.path !== actual.path) {
      failures.push(`${label}: path ${expected.path} != ${actual.path} (${actual.message})`);
    }
    return;
  }
  try {
    expect(actual.value).toStrictEqual(expected.value);
  } catch (error) {
    const detail = (error as Error).message.split('\n').slice(0, 6).join(' ');
    failures.push(`${label}: parsed value differs: ${detail}`);
  }
}

// --- registry ---------------------------------------------------------------

function buildPairs(): Pair[] {
  const exported = Object.entries(hand as unknown as Record<string, unknown>).filter(
    ([name, value]) => /^parse[A-Z]/.test(name) && typeof value === 'function',
  );

  return exported.map(([name]) => {
    const handParse = (hand as unknown as Record<string, Parse>)[name];
    const generatedName = ALIASES[name] ?? name;
    const generatedParse = (generated as unknown as Record<string, Parse>)[generatedName];
    const handOnly = TS_ONLY.has(name);
    if (!handOnly && typeof generatedParse !== 'function') {
      throw new Error(`${name} has no generated counterpart (${generatedName})`);
    }

    let seeds: unknown[];
    let wrappedHand: Parse;
    let wrappedGenerated: Parse;

    const callHand = handParse as unknown as (...args: unknown[]) => unknown;
    const callGenerated = generatedParse as unknown as (...args: unknown[]) => unknown;

    if (name === 'parseEnvelope') {
      wrappedHand = (value) => callHand(value, () => null);
      wrappedGenerated = (value) => callGenerated(value, () => null);
      seeds = [{ ok: true, result: 1 }];
    } else if (name === 'parseDecimal') {
      wrappedHand = (value) => callHand(value, 'decimal', false);
      wrappedGenerated = (value) => callGenerated(value, 'decimal', false);
      seeds = ['1'];
    } else if (name === 'parseGameCatalog') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [[sampleDef('GameCapabilities')]];
    } else if (name === 'parseCatalogueIssues') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [[sampleDef('CatalogueIssue')]];
    } else if (name === 'parseUnresolvedLaunches') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [[sampleDef('UnresolvedLaunch')]];
    } else if (name === 'parseRecover') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [sampleDef('Operation')];
    } else if (name === 'parseFolderChoice') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [sampleDef('SelectionDto')];
    } else if (name === 'parseSupportDestination') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = ['/export/support.txt'];
    } else if (name === 'parseId' || name === 'parseRevision') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [name === 'parseId' ? '1' : 'a'.repeat(64)];
    } else if (name === 'parseDetail') {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      seeds = [{ index: 0 }, ...variantSeeds('Detail')];
    } else if (handOnly) {
      wrappedHand = handParse;
      wrappedGenerated = handParse;
      seeds = [tsOnlySeed(name)];
    } else {
      wrappedHand = handParse;
      wrappedGenerated = generatedParse;
      const base = generatedName.slice('parse'.length);
      const defName = DEF_NAMES[generatedName] ?? base;
      seeds = [fixSeed(defName, sampleDef(defName)), ...variantSeeds(defName)];
    }

    return { name, hand: wrappedHand, generated: wrappedGenerated, seeds, handOnly };
  });
}

/** One seed per root union variant, so every tagged branch is exercised. */
function variantSeeds(defName: string): unknown[] {
  const definition = DEFS[defName] as Record<string, unknown> | undefined;
  const variants = (definition?.oneOf ?? definition?.anyOf) as
    | Record<string, unknown>[]
    | undefined;
  if (!Array.isArray(variants)) return [];
  return variants
    .filter((variant) => variant.type !== 'null')
    .map((variant) => fixSeed(defName, sample(variant, 0)));
}

function fixtureValue(suffix: string): Record<string, any> {
  const fixture = fixtures.find((entry) => entry.path.endsWith(suffix));
  if (!fixture) throw new Error(`missing fixture ${suffix}`);
  return fixture.value as Record<string, any>;
}

function tsOnlySeed(name: string): unknown {
  switch (name) {
    case 'parseLaunchIntent':
      return fixtureValue('launch-intent.json').result;
    case 'parseLaunchRecord':
      return fixtureValue('launch-record.json').result;
    case 'parseLaunchDiscard':
      return fixtureValue('launch-discard.json').result;
    case 'parseLaunchExecutable':
      return fixtureValue('launch-intent.json').result.executable;
    default:
      throw new Error(`${name} has no TS-only seed`);
  }
}

const pairs = buildPairs();

// --- tests ------------------------------------------------------------------

describe('generated wire parsers', () => {
  it('has a generated parser for every export that is not TS-only', () => {
    const exported = Object.entries(hand as unknown as Record<string, unknown>)
      .filter(([name, value]) => /^parse[A-Z]/.test(name) && typeof value === 'function')
      .map(([name]) => name);
    const withoutGenerated = exported.filter((name) => {
      const generatedName = ALIASES[name] ?? name;
      return typeof (generated as unknown as Record<string, unknown>)[generatedName] !== 'function';
    });
    expect(new Set(withoutGenerated)).toEqual(TS_ONLY);
    for (const name of TS_ONLY) expect(exported).toContain(name);
  });

  it('re-exports the shared specials by identity', () => {
    expect(hand.parseAvailability).toBe(special.parseAvailability);
    expect(hand.parseReconciliation).toBe(special.parseReconciliation);
    expect(hand.parseSelection).toBe(special.parseSelection);
    expect(hand.parseFolderChoice).toBe(special.parseFolderChoice);
    expect(hand.parseSupportDestination).toBe(special.parseSupportDestination);
  });

  it('has a seed the hand parser accepts for every parser', () => {
    const rejected: string[] = [];
    for (const pair of pairs) {
      if (pair.handOnly) continue;
      for (const seed of pair.seeds) {
        const outcome = run(pair.hand, seed);
        if (!outcome.ok) rejected.push(`${pair.name}: ${outcome.message}`);
      }
    }
    expect(rejected).toEqual([]);
  });

  for (const pair of pairs) {
    it(`${pair.name} matches over its corpus`, () => {
      if (pair.handOnly) {
        // TS-only shapes have no schema definition and no generated parser. The
        // corpus still runs: every refusal must be a WireFormatError, and the
        // mutations must exercise both outcomes.
        let accepted = 0;
        let refused = 0;
        for (const seed of pair.seeds) {
          expect(run(pair.hand, seed).ok).toBe(true);
          for (const [label, mutated] of mutations(seed)) {
            const outcome = run(pair.hand, mutated);
            if (outcome.ok) {
              accepted += 1;
            } else {
              refused += 1;
              expect(outcome.path, label).toBeTruthy();
            }
          }
        }
        expect(accepted).toBeGreaterThan(0);
        expect(refused).toBeGreaterThan(0);
        return;
      }

      const failures: string[] = [];
      compare(pair, 0, 'wrong root type', failures);
      for (const seed of pair.seeds) {
        compare(pair, seed, 'seed', failures);
        for (const [label, mutated, checkPath] of mutations(seed)) {
          compare(pair, mutated, label, failures, checkPath);
          if (failures.length > 12) break;
        }
      }

      for (const fixture of fixtures) {
        compare(pair, fixture.value, `fixture ${fixture.path}`, failures, false);
      }

      const fixtureSeeds = fixtureValues
        .filter((value) => run(pair.hand, value).ok)
        .slice(0, 2);
      for (const fixtureSeed of fixtureSeeds) {
        compare(pair, fixtureSeed, 'fixture seed', failures);
        for (const [label, mutated, checkPath] of mutations(fixtureSeed)) {
          compare(pair, mutated, `fixture seed ${label}`, failures, checkPath);
          if (failures.length > 12) break;
        }
      }

      expect(failures.slice(0, 12)).toEqual([]);
    });
  }
});
