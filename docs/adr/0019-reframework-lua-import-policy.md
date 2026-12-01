# ADR 0019: REFramework Lua import policy

**Date:** 2026-12-01

**Status:** Accepted.

## Context

The bundled RE Engine catalogue already carried four loose-loading titles whose family module knows that a
standalone Lua script belongs under `reframework/autorun`. That knowledge was not connected to archive review: an
admitted archive-root `start.LUA` was staged as an ordinary Data file at the game root. The
[family policy plan](../superpowers/plans/2026-12-01-family-policy-wiring.md) scopes the first reviewed slice of that
knowledge to a review-time transform, with the existing file deployment, profile priority and journaled restore
unchanged. Family evidence lives in [P13](../research/game-family-re-engine.md#frozen-decisions) and
[P22](../research/p22-re-engine-catalogue.md#capability-boundaries).

## Decision

A bundled `re-engine@1` document with an effective `install` data root may declare `"loose_lua": true`. The four
bundled titles Monster Hunter Rise, Monster Hunter Wilds, Pragmata and Resident Evil Requiem declare it; the other
eight RE titles and every other preset keep the generic mapping. User documents, child data roots and non-boolean
values are refused. The value becomes a crate-private `Title` policy; there is no public getter, title-key dispatch,
handler registry or per-destination JSON field.

For an opted-in title, archive admission and the ordinary FOMOD/BAIN refusal run first, then the existing generic
layout. Only an original admitted archive-root file with a case-insensitive `.lua` suffix is retargeted to
`reframework/autorun/<basename>`, preserving the basename spelling. The transform does not infer a package root,
strip a wrapper for Lua, remap a path that became root-level after generic stripping, move an explicit
`reframework/**` entry, change other entries or drop one. A transformed import is labelled `reframework_lua`; an
import with nothing to transform keeps its original label.

Before publication the new claims are checked against the output tree: the shared `reframework/autorun` spelling
must be canonical, neither component may be occupied by a file or spelled differently, and no case-folded routed
basename may already be claimed as a file or as an ancestor of another output. A conflict is
`LayoutError::InvalidPath` through the existing error conversion; it is not retried untransformed. The desktop
decoder accepts the new mapping token and still refuses unknown ones.

### Scope and pins

Definition pins stay as they were. `bundled_definition_digest` hashes the expanded definition, and this change
neither edits install identity, catalogue metadata, the data-root layout nor authority over an existing target;
the four pinned digests are unchanged and covered by `bundled_re_engine_definition_pins_stay_stable`. The
destination rule stays in the RE family module and is reused from the existing standalone-Lua placement, not
copied into callers.

The transform is generic only in the sense that the same rule applies to every opted-in title; the other eight RE
titles keep the generic layout until their own evidence is reviewed, and the Unity/BepInEx, Unreal, FromSoftware,
Larian and local-strategy families are untouched — their owning evidence is
[P23](../research/p23-fromsoftware-catalogue.md), [P24](../research/p24-unity-catalogue.md),
[P25](../research/p25-unreal-catalogue.md), [Larian](../research/game-family-larian.md) and the
[M2 local-archive contract](../contracts/m2-local-archives.md).
Wrapper selection, proxies and native plugins, PAK and metadata
routing or ordering, RT/TEX conversion, invalidation, quest routing, loader provisioning and readiness, saves and
user configuration stay unwired. `PluginCapability::None` remains correct because an autorun script is not a
managed plugin list. Unresolved RE effects stay tracked by [D-03](../backlog-deferred.md#deferred-features), not a
second rule list.

### Existing imports

Already prepared imports, published revisions and reviewed or recorded deployment intents keep their recorded
paths; there is no in-place migration of earlier Data targets. Deleting and re-importing the same archive uses
the current mapping. An explicit Reinstall of the same recorded archive digest uses the current mapping and
presents changed destinations in a new preview before Apply. Restore always follows its journal, independent of
the current family policy.

## Consequences

The reviewed destination is visible in `Prepared.files` before Apply, and placement requires normal Apply. Across
separate enabled mods the existing profile resolver still chooses the higher-priority member; within one package a
same-destination collision is a typed refusal, not last-wins. No new deployment, recovery, platform or
qualification behaviour is added.

## Cost if wrong

A pin consumer that expects reproduction of an older import layout would see a different *new* preview rather than
the previous root path; restoring an earlier deployment remains journal-driven and is not affected. If the
destination itself is wrong for a title, users can refuse the preview and no game bytes have changed.

## Residual

- No loader, game or script execution, and no claim that a user's REFramework build is present, enabled or
  compatible. Autorun pickup depends on the user's loader configuration.
- The transform is review-time only. It does not convert packages already published, and deployment or recovery
  never repeats the family policy.
- An explicit Reinstall whose destinations changed is reasoned from code, not witnessed; the recorded witness only
  reinstalls identical bytes.
- Windows/NTFS physical deployment and restore, native Proton and real game-build behaviour are unverified; see the
  [results](../research/reframework-lua-import-results.md#platform-gaps).
