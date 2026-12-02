# ADR 0020: Catalogue import layout

**Date:** 2026-12-02

**Status:** Superseded by [ADR 0021](0021-game-behaviour-socket-and-plug.md). Previously accepted, superseding the import-policy form and roster decisions in
[ADR 0019](0019-reframework-lua-import-policy.md); ADR 0019's recorded RE evidence remains valid at its commit.
The [program plan](../superpowers/plans/2026-12-01-family-policy-program.md) owns the sequence and
[the results](../research/catalogue-import-layout-results.md) record what was run.

## Context

The generic archive layout already decides Data, wrapper and refusal cases. Family knowledge — where a
standalone RE Lua script belongs, which Unity package is an explicit plugin subtree — was separate. ADR 0019
connected one boolean (`loose_lua`) to review for four RE titles. Expanding the roster to twelve showed the
limit: the values lived in Rust, so each new RE-shaped title needed code, and Unity's rule needs to inspect the
whole admitted package before retargeting anything rather than match a suffix.

Two forms must therefore coexist: values a reviewed title owns, and an operation a family module owns. The
program's requirement is also an expansion rule: a new title using an existing route should be JSON only, and a
new family should be one function plus one registration.

## Decision

A bundled title may carry one strict JSON `import_layout` object. Omission keeps the generic layout. The object
is refused for user catalogue documents, and it accepts exactly one of two forms:

- **Data rule** — values on the title:
  `{"rule":"root_suffix","suffix":".lua","directory":"reframework/autorun","lowercase":true,"label":"reframework_lua"}`.
  All five fields are required; `rule` is the fixed `root_suffix`; `label` is `reframework_lua` or
  `family_layout`.
- **Named transform** —
  `{"transform":"bepinex_plugins"}`. The name resolves to one registered function that declares the preset,
  the effective Data root and the review label it admits.

Catalogue validation runs once at load. Unknown fields, unknown rules or labels, unknown transform names, mixed
forms, absent required fields, non-string/non-boolean values, nulls, arrays and positional forms refuse. The
data rule's strings are interned into the catalogue interner, so `Title` stores a frozen `Option<ImportLayout>`
and stays `Copy`. There is no family enum, no `Transform` enum, no family token on the title and no per-title
branch in the mapper.

`Title::map_import_layout` runs the generic layout first. A declared policy applies only when that result is
`LayoutMapping::None`; generic wins and refusals are preserved. The policy changes destination indexes only —
entries are not filtered, reordered or read — and the shared mapper rejects a repeated source index, an absent
index, an exact duplicate target and a case-folded portable collision before setting the review label. A policy
that changes nothing leaves the original label.

A named transform is a function plus its registration: `token`, `preset`, `required_data`, `label` and a
retarget function returning source indexes and destinations. Resolution requires an exact token, a bundled
title, the registered preset and the registered effective Data root. The token alone grants nothing.

The registered routes today:

| Token | Preset | Required Data root | Label | Operation |
|---|---|---|---|---|
| `bepinex_plugins` | `unity-bepinex@1` | `install` | `family_layout` | `unity_bepinex::route_explicit_plugins` |

`route_explicit_plugins` acts only when every admitted entry is a loose `plugins/<subtree>`, an authored
`BepInEx/plugins/<subtree>`, or top-level metadata; any other member keeps the complete generic result. It
retargets loose plugin subtrees to `BepInEx/plugins/<subtree>`, preserving the subtree and all admitted sources.

Expansion follows from that shape. A new reviewed title on an existing route is one
`crates/games/catalogue/<id>.json` document; `build.rs` already compiles it. A new family is one function plus
one `TRANSFORMS` registration, with a catalogue row that selects it. Neither needs a dispatcher arm.

## Migration

- The twelve bundled `re-engine@1` rows replace the old boolean with the same data rule: `.lua` at the archive
  root to `reframework/autorun/<stem>`, label `reframework_lua`. The eight rows added by `782cdd3` were JSON-only.
- A routed extension is lowercased (`Start.LuA` → `Start.lua`) while the stem keeps its spelling, because the
  tagged REFramework `ScriptRunner` compares the extension to `.lua` case-sensitively. Refusing mixed-case
  archives would force repacking, so canonical placement is preferred. See the
  [verified sources](../superpowers/plans/2026-12-01-family-policy-program.md#re-opt-in-evidence).
- `reframework_lua` is reserved for exactly the RE shape: effective Data root `install`, suffix `.lua`,
  directory `reframework/autorun`, `lowercase: true`. Any other data rule uses `family_layout`. This keeps a
  typo in a different title from reproducing the RE label.
- Exactly two Unity rows, `riskofrain2` and `Lethal_Company`, select `bepinex_plugins`; the other twelve
  `unity-bepinex@1` rows remain generic. The desktop decoder already accepted both labels; no wire token,
  schema or parser was added.

## Existing imports, pins and cost if wrong

Recorded `Prepared` files, published revisions, selected definitions and deployment intents are unchanged; this
decision does not rewrite stored targets. Deleting and re-importing an archive uses the current policy. An
explicit Reinstall re-reviews the recorded source digest and shows any changed destination in a new preview
before Apply. Restore always follows its journal, independent of current catalogue values.

Definition pins stay as they were: `bundled_definition_digest` covers title identity, admitted layout and
engine capabilities, not the import policy. The twelve RE pins and both Unity pins are unchanged and covered by
`bundled_re_engine_definition_pins_stay_stable` and `bundled_unity_definition_pins_stay_stable`.

If a rule is wrong for a title, new imports of that shape route to the wrong place; a bad data rule can also
refuse a package its generic layout accepted. Existing imports and earlier deployments are not moved, and
nothing is written before Apply. If this migration is wrong, a fresh preview or Reinstall may differ from an
older recorded layout; users can refuse the preview and no game bytes change.

## Residual

- The transform vocabulary is shallow: one archive-root basename suffix and one destination directory per
  title. FromSoftware's three binder suffixes and two shared destinations cannot be expressed yet; adding a
  shape is a separate reviewed packet, not a rule language.
- Data rules are not restricted by preset or Data root beyond the `reframework_lua` reservation. Bundled review
  is what keeps a `family_layout` rule on a semantically plausible title; the validator alone does not.
- Unity covers explicit plugin subtrees only. It does not add standalone DLL recognition, config seeding,
  patcher or core lanes, bootstrap files, loader provisioning or readiness.
- No loader, game or script executed. Placement does not prove pickup or compatibility. DD2 documents a
  `%APPDATA%/REFramework/<exe-stem>` fallback; Marduk still writes only the install root and does not detect the
  user root. SF6 disables Lua in online matches; placement does not change that.
- Unreal, Larian and named local strategies stay unwired. Unreal needs cross-mod unit arbitration and an
  evidence-backed per-title Pak destination; Larian has no bundled `larian@1` row and needs bounded LSPK
  inspection plus a selected user Mods root; local strategies need a selected consumer and exact reviewed
  scope. Each blocker and re-entry gate is recorded in the
  [deferred backlog](../backlog-deferred.md#deferred-features).
