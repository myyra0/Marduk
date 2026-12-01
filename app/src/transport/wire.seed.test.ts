/// <reference types="vite/client" />

/**
 * Pins the generated wire parsers against the schema they were generated from.
 *
 * The hand parsers are gone, so the schema is the oracle: every `$defs` type
 * that reaches the client is seeded from its own JSON Schema node, and that
 * seed must be accepted (a parser stricter than the schema is a defect). One
 * deliberate fault at a time must then be refused (a parser laxer than the
 * schema is a defect): a deleted required key, a value of the wrong type, an
 * unknown key on a `x-marduk-closed` object, a token outside a closed set, and
 * a malformed ID or revision.
 *
 * `additionalProperties: false` is not a refusal rule here. The generator
 * ignores it on purpose, so only `x-marduk-closed` marks an object whose extra
 * keys must be refused.
 */

import { describe, expect, it } from 'vitest';

import schema from './fixtures/wire.schema.json';
import * as enums from './wire.enums';
import * as generated from './wire.parsers';
import * as special from './wire.special';
import * as shim from './wire';
import { WireFormatError } from './wire.special';

type Parse = (value: unknown) => unknown;
type Node = Record<string, unknown>;
interface Defs {
  [name: string]: Node;
}

const DEFS = schema.$defs as unknown as Defs;

/** `$defs` whose parser is hand-written in `wire.special.ts`. */
const SPECIAL_PARSERS: Record<string, string> = {
  Availability: 'parseAvailability',
  Detail: 'parseDetail',
  Reconciliation: 'parseReconciliation',
  SelectionDto: 'parseSelection',
  WireError: 'parseWireError',
};

/** `$defs` whose TypeScript name is not the Rust name minus `Dto`. */
const RENAMED: Record<string, string> = {
  InstallerChildOutcomeView: 'InstallerChildOutcome',
  InstallerGroupView: 'InstallerGroup',
  InstallerOptionView: 'InstallerOption',
  InstallerPreviewUnavailable: 'InstallerPreviewReason',
  InstallerStepView: 'InstallerStep',
  InstallerTarget: 'ImportTarget',
  InstallerViolationView: 'InstallerViolation',
  PreviewContent: 'FilePreviewContent',
  PreviewUnavailable: 'FilePreviewReason',
  Role: 'FileTargetRole',
};

const ARRAYS = {
  ...(enums as unknown as Record<string, readonly string[]>),
  ...(special as unknown as Record<string, readonly string[]>),
};

const PARSERS = generated as unknown as Record<string, Parse>;

function parserName(defName: string): string {
  if (SPECIAL_PARSERS[defName]) return SPECIAL_PARSERS[defName];
  const typeName = RENAMED[defName] ?? defName.replace(/Dto$/, '');
  return `parse${typeName}`;
}

// --- schema sampling --------------------------------------------------------

function sampleDef(name: string, depth = 0): unknown {
  if (depth > 24) throw new Error(`schema sampling recursed through ${name}`);
  return fixSeed(name, sample(DEFS[name], depth + 1));
}

function sample(node: Node, depth: number): unknown {
  const annotation = node['x-marduk-parser'] as string | undefined;
  if (annotation) {
    if (node.type === 'array' && annotation !== 'optionalList') {
      return [sample({ ...(node.items as Node), 'x-marduk-parser': annotation }, depth)];
    }
    return sampleAnnotation(annotation);
  }
  if (typeof node.$ref === 'string') {
    return sampleDef(node.$ref.slice('#/$defs/'.length), depth);
  }
  if (node.const !== undefined) return node.const;
  if (Array.isArray(node.enum)) return node.enum[0];
  for (const keyword of ['oneOf', 'anyOf'] as const) {
    const variants = node[keyword] as Node[] | undefined;
    if (variants) {
      const concrete = variants.filter((variant) => variant.type !== 'null');
      return sample(concrete[0] ?? variants[0], depth);
    }
  }
  const type = nodeType(node);
  switch (type) {
    case 'string':
      return 'x';
    case 'boolean':
      return true;
    case 'integer':
    case 'number':
      return 0;
    case 'array':
      return [sample(node.items as Node, depth)];
    case 'object': {
      const properties = (node.properties ?? {}) as Record<string, Node>;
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

// --- fault building ---------------------------------------------------------

const SKIP = Symbol('skip');

/** Classifies a wrong-value fault so the suite can prove every kind is exercised. */
function faultKind(node: Node): FaultKind {
  const annotation = node['x-marduk-parser'] as string | undefined;
  if (annotation === 'parseId' || annotation === 'parseRevision') return 'id';
  if (
    annotation?.startsWith('oneOf:') ||
    Array.isArray(node.enum) ||
    node.const !== undefined
  ) {
    return 'token';
  }
  if (typeof node.$ref === 'string') return faultKind(DEFS[node.$ref.slice('#/$defs/'.length)]);
  return 'type';
}

function nodeType(node: Node): string | undefined {
  if (Array.isArray(node.type)) {
    return (node.type as string[]).find((kind) => kind !== 'null');
  }
  if (typeof node.type === 'string') return node.type;
  if (node.const !== undefined) return typeof node.const === 'string' ? 'string' : undefined;
  if (Array.isArray(node.enum)) return 'string';
  if (node.oneOf || node.anyOf) return undefined;
  return undefined;
}

/** The JSON type family of a value, as a schema would name it. */
function familyOf(value: unknown): string {
  if (Array.isArray(value)) return 'array';
  if (value === null) return 'null';
  switch (typeof value) {
    case 'number':
      return Number.isInteger(value) ? 'integer' : 'number';
    case 'string':
      return 'string';
    case 'boolean':
      return 'boolean';
    case 'object':
      return 'object';
    default:
      return 'other';
  }
}

/** Accepted JSON families of a schema node, following refs and unions. */
function acceptedFamilies(node: Node, seen = new Set<string>()): Set<string> {
  if (typeof node.$ref === 'string') {
    const target = node.$ref.slice('#/$defs/'.length);
    if (seen.has(target)) return new Set();
    seen.add(target);
    return acceptedFamilies(DEFS[target], seen);
  }
  const annotation = node['x-marduk-parser'] as string | undefined;
  if (annotation) {
    if (annotation === 'parseTrue') return new Set(['boolean']);
    if (annotation === 'optionalList') return new Set(['array', 'null']);
    if (annotation === 'parseProperties' || annotation === 'parsePreviewFileTarget') {
      return new Set(['object']);
    }
    if (annotation === 'parseProfileError') return new Set(['object', 'null']);
    return new Set(['string']);
  }
  if (node.const !== undefined) return new Set([familyOf(node.const)]);
  if (Array.isArray(node.enum)) {
    return new Set((node.enum as unknown[]).map(familyOf));
  }
  for (const keyword of ['oneOf', 'anyOf'] as const) {
    const variants = node[keyword] as Node[] | undefined;
    if (variants) {
      const families = new Set<string>();
      for (const variant of variants) {
        for (const family of acceptedFamilies(variant, seen)) families.add(family);
      }
      return families;
    }
  }
  const type = nodeType(node);
  if (type) return new Set([type]);
  if (Array.isArray(node.type)) return new Set(node.type as string[]);
  return new Set();
}

const WRONG_CANDIDATES: readonly unknown[] = [0, 'x', [], {}, true];

/** A value of a family this node does not accept, or `SKIP` if unclear. */
function wrongValue(node: Node): unknown {
  if (node.const !== undefined) {
    return typeof node.const === 'string' ? 0 : '__invalid__';
  }
  if (Array.isArray(node.enum)) {
    const values = node.enum as unknown[];
    return values.includes('__invalid__') ? 0 : '__invalid__';
  }
  const annotation = node['x-marduk-parser'] as string | undefined;
  if (annotation) {
    switch (annotation) {
      case 'parseId':
      case 'parseDecimal':
      case 'parseRevision':
      case 'parseSha256':
      case 'parseTrue':
      case 'parseProperties':
      case 'parsePreviewFileTarget':
      case 'parseProfileError':
      case 'optionalList':
        return '__invalid__';
      default: {
        const array = annotation.startsWith('oneOf:')
          ? annotation.slice('oneOf:'.length)
          : undefined;
        if (array) {
          const values = ARRAYS[array];
          return values?.includes('__invalid__') ? 0 : '__invalid__';
        }
        return SKIP;
      }
    }
  }
  if (typeof node.$ref === 'string') {
    return wrongValue(DEFS[node.$ref.slice('#/$defs/'.length)]);
  }
  const families = acceptedFamilies(node);
  if (families.size === 0) return SKIP;
  for (const candidate of WRONG_CANDIDATES) {
    if (!families.has(familyOf(candidate))) return candidate;
  }
  return SKIP;
}

type FaultKind = 'missing' | 'unknown-key' | 'type' | 'token' | 'id';

interface Fault {
  kind: FaultKind;
  label: string;
  value: unknown;
}

function isNullable(node: Node): boolean {
  if (Array.isArray(node.type) && (node.type as string[]).includes('null')) return true;
  for (const keyword of ['oneOf', 'anyOf'] as const) {
    const variants = node[keyword] as Node[] | undefined;
    if (variants?.some((variant) => variant.type === 'null')) return true;
  }
  return false;
}

/** Single-fault values that this node must refuse, given a seed it accepts. */
function faults(node: Node, seed: unknown): Fault[] {
  const out: Fault[] = [];
  if (!seed || typeof seed !== 'object' || Array.isArray(seed)) {
    const wrong = wrongValue(node);
    if (wrong !== SKIP) out.push({ kind: 'type', label: 'wrong root type', value: wrong });
    const families = acceptedFamilies(node);
    if (families.has('string') && !Array.isArray(node.enum)) {
      out.push({ kind: 'token', label: 'root string token', value: '__invalid__' });
    }
    return out;
  }

  const record = seed as Record<string, unknown>;
  const properties = (node.properties ?? {}) as Record<string, Node>;
  const required = (node.required ?? []) as string[];

  for (const [key, property] of Object.entries(properties)) {
    const requiredish =
      required.includes(key) ||
      property['x-marduk-required'] === true ||
      property['x-marduk-always'] === true;
    // An always-emitted nullable field is written as `null` when absent, so a
    // deleted key is the same wire value as an explicit null.
    const absenceAccepted = property['x-marduk-always'] === true && isNullable(property);
    const defaulted = property['x-marduk-default'] !== undefined;
    const annotation = property['x-marduk-parser'];
    if (
      requiredish &&
      !absenceAccepted &&
      !defaulted &&
      annotation !== 'optionalList' &&
      annotation !== 'parseProfileError'
    ) {
      const deleted = { ...record };
      delete deleted[key];
      out.push({ kind: 'missing', label: `delete ${key}`, value: deleted });
    }
    const wrong = wrongValue(property);
    if (wrong !== SKIP) {
      out.push({
        kind: faultKind(property),
        label: `${key} wrong type/token`,
        value: { ...record, [key]: wrong },
      });
    }
  }

  if (node['x-marduk-closed'] === true) {
    out.push({
      kind: 'unknown-key',
      label: 'unknown key',
      value: { ...record, __unexpected: true },
    });
  }

  return out;
}

// --- cases ------------------------------------------------------------------

interface Case {
  /** `$defs` name plus a variant index for unions. */
  label: string;
  /** `$defs` name, shared by all variants of a union. */
  def: string;
  parse: Parse;
  /** The full schema sample. */
  seed: unknown;
  /** The seed with every schema-optional key removed. */
  minimal: unknown;
  faults: Fault[];
}

interface Unseedable {
  label: string;
  reason: string;
}

const cases: Case[] = [];
const unseedable: Unseedable[] = [];

/**
 * Cross-field rules the schema cannot express, applied after optional keys are
 * stripped. `Availability` must carry a blocker exactly when unavailable, so
 * the minimal form is the available one.
 */
function fixMinimal(defName: string, seed: unknown): unknown {
  if (defName === 'Availability') return { available: true };
  return seed;
}

/** Keeps only the keys the schema and its annotations make mandatory. */
function minimalSeed(defName: string, node: Node, seed: unknown): unknown {
  if (!seed || typeof seed !== 'object' || Array.isArray(seed)) return seed;
  const properties = (node.properties ?? {}) as Record<string, Node>;
  const required = (node.required ?? []) as string[];
  const kept: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(seed as Record<string, unknown>)) {
    const property = properties[key];
    const mandatory =
      !property ||
      required.includes(key) ||
      property['x-marduk-required'] === true ||
      property['x-marduk-always'] === true;
    if (mandatory) kept[key] = value;
  }
  return fixMinimal(defName, kept);
}

function addCase(
  def: string,
  label: string,
  parse: Parse,
  node: Node,
  seedFn: () => unknown,
): void {
  const seed = seedFn();
  cases.push({
    def,
    label,
    parse,
    seed,
    minimal: minimalSeed(def, node, seed),
    faults: faults(node, seed),
  });
}

for (const defName of Object.keys(DEFS).sort()) {
  const name = parserName(defName);
  const parse = PARSERS[name];
  if (typeof parse !== 'function') {
    unseedable.push({ label: defName, reason: `no parser named ${name}` });
    continue;
  }
  const def = DEFS[defName];
  const variants = (def.oneOf ?? def.anyOf) as Node[] | undefined;
  try {
    if (Array.isArray(variants)) {
      const concrete = variants.filter((variant) => variant.type !== 'null');
      concrete.forEach((variant, index) => {
        addCase(defName, `${defName}#${index}`, parse, variant, () =>
          fixSeed(defName, sample(variant, 1)),
        );
      });
    } else {
      addCase(defName, defName, parse, def, () => sampleDef(defName));
    }
  } catch (error) {
    unseedable.push({ label: defName, reason: (error as Error).message });
  }
}

function run(parse: Parse, value: unknown): { ok: true } | { ok: false; message: string } {
  try {
    parse(value);
    return { ok: true };
  } catch (error) {
    if (!(error instanceof WireFormatError)) throw error;
    return { ok: false, message: error.message };
  }
}

// --- tests ------------------------------------------------------------------

describe('generated wire parsers', () => {
  it('seeds and parses every schema definition', () => {
    expect(unseedable).toEqual([]);
  });

  it('seeds a sample the schema allows and the parser accepts', () => {
    const rejected = cases
      .map(({ label, parse, seed }) => ({ label, outcome: run(parse, seed) }))
      .filter(({ outcome }) => !outcome.ok)
      .map(({ label, outcome }) => `${label}: ${(outcome as { message: string }).message}`);
    expect(rejected).toEqual([]);
  });

  it('covers every definition with at least one case', () => {
    const covered = new Set(cases.map((testCase) => testCase.def));
    const uncovered = Object.keys(DEFS).filter((defName) => !covered.has(defName));
    expect(uncovered).toEqual([]);
  });

  it('exercises every refusal kind', () => {
    const kinds = new Set(cases.flatMap((testCase) => testCase.faults.map((fault) => fault.kind)));
    expect([...kinds].sort()).toEqual(['id', 'missing', 'token', 'type', 'unknown-key']);
  });

  it('accepts a sample with every optional key removed', () => {
    const rejected = cases
      .map(({ label, parse, minimal }) => ({ label, outcome: run(parse, minimal) }))
      .filter(({ outcome }) => !outcome.ok)
      .map(({ label, outcome }) => `${label}: ${(outcome as { message: string }).message}`);
    expect(rejected).toEqual([]);
  });

  it('actually strips optional keys', () => {
    const stripped = cases.filter(
      ({ seed, minimal }) =>
        Object.keys(minimal as object).length < Object.keys(seed as object).length,
    );
    expect(stripped.length).toBeGreaterThan(0);
  });

  it('has at least one refusal fault per covered definition', () => {
    const withoutFaults = cases
      .filter(({ faults: list }) => list.length === 0)
      .map(({ label }) => label);
    expect(withoutFaults).toEqual([]);
  });

  for (const testCase of cases) {
    it(`refuses single faults on ${testCase.label}`, () => {
      const accepted: string[] = [];
      for (const fault of testCase.faults) {
        const outcome = run(testCase.parse, fault.value);
        if (outcome.ok) accepted.push(fault.label);
      }
      expect(accepted).toEqual([]);
    });
  }
});

describe('wire.ts re-exports', () => {
  it('aliases the file parsers to their generated counterparts', () => {
    expect(shim.parseFileIndex).toBe(PARSERS.parseFileIndexView);
    expect(shim.parseFileTarget).toBe(PARSERS.parseTarget);
  });

  it('re-exports the generated launch parsers by identity', () => {
    expect(shim.parseLaunchExecutable).toBe(PARSERS.parseLaunchExecutable);
    expect(shim.parseLaunchIntent).toBe(PARSERS.parseLaunchIntent);
    expect(shim.parseLaunchRecord).toBe(PARSERS.parseLaunchRecord);
    expect(shim.parseLaunchDiscard).toBe(PARSERS.parseLaunchDiscard);
  });
});
