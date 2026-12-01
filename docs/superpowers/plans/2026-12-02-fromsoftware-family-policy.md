# FromSoftware import policy implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `superpowers:subagent-driven-development`. Freeze the oracle before product changes; steps use checkboxes.

**Status:** Accepted by owner 2026-12-02; execute with `subagent-driven-development`.

**Goal:** Let bundled Elden Ring and Nightreign review archive-root Parts/Chr/Anim binders at their reviewed `mod/` destinations, using one ordered data rule and no family dispatch.

**Architecture:** Extend the existing `root_suffix` data rule from one mapping to an ordered list of suffix/directory/lowercase entries in one `import_layout` object. `Title::map_import_layout` still applies the frozen policy after a generic `LayoutMapping::None`; the shared mapper validates destinations, collisions and the label. Workspace, deployment and Restore remain family-blind.

**Tech stack:** Rust workspace, bundled JSON, existing TypeScript wire decoder; synthetic classic ZIP, Linux tmpfs, Windows NTFS staging.

**Spec:** [Family import policy program](2026-12-01-family-policy-program.md#reachability-and-sequence) step 2, [ADR 0020](../../adr/0020-catalogue-import-layout.md), [P14](../../research/game-family-fromsoftware.md#freeze-boundary), [P23](../../research/p23-fromsoftware-catalogue.md), [M2 local archive contract](../../contracts/m2-local-archives.md).

## Global constraints

- Elden Ring and Nightreign only. PTDE and Sekiro remain generic controls and do not opt in. No package-root inference, no `regulation.bin` move, no DLL/proxy routing, no loader, Play, save, tool or merge behavior.
- Keep the bundled-only, map-only `import_layout` validation: no nulls, arrays at the top level, positional forms, duplicate keys, unknown keys, mixed `rule`/`transform`, or user declarations. New rule entries follow the same strictness.
- Keep `family_layout` as the label. It is already decoded; no wire, schema, generated parser or client change. Do not modify ADR 0020; Task 4 records the extension in a new ADR.
- One commit per completed task; no push, amend or branch switch. Sol authors the risk-intensive oracle and final review; DeepSeek implements the parser and RE migration; a simple worker adds the two data rows. Read-only reviews commit nothing.
- Linux and Windows are separate evidence lanes. Windows NTFS staging is not Windows physical deployment or CI. No game, loader or executable runs.

## Rule-shape decision

**Use ordered data rules.** A data `import_layout` becomes:

```json
{
  "rule": "root_suffix",
  "label": "family_layout",
  "rules": [
    { "suffix": ".partsbnd.dcx", "directory": "mod/parts", "lowercase": false },
    { "suffix": ".chrbnd.dcx", "directory": "mod/chr", "lowercase": false },
    { "suffix": ".anibnd.dcx", "directory": "mod/chr", "lowercase": false }
  ]
}
```

- `rules` is a nonempty ordered array; the first matching suffix wins. Each entry is one strict map with exactly `suffix`, `directory`, `lowercase`. `label` and `rule` stay on the outer object. Suffix matching remains ASCII-insensitive and root-only; the basename spelling is preserved when `lowercase` is false.
- The existing single-rule fields (`suffix`, `directory`, `lowercase` beside `rule`) are removed, not kept as a second form. Migrate all twelve RE rows in the same implementation task that changes the parser. RE keeps `.lua` → `reframework/autorun`, `lowercase: true`, `label: reframework_lua`.
- Validation: nonempty rules; no case-folded duplicate suffix; each suffix one dot-prefixed portable component; each directory a relative portable path; each entry rejects unknown/duplicate/null fields; `rules` cannot combine with `transform`; `reframework_lua` remains reserved for a single `.lua`/`reframework/autorun`/lowercase rule under an `install` Data root. A repeated directory is allowed (`.chrbnd.dcx` and `.anibnd.dcx` share `mod/chr`).
- `ImportLayoutSpec::RootSuffix` and `ImportLayout::RootSuffix` carry a rule list; the interner stores each rule's strings. `RootSuffix::retarget` becomes first-match over the list. The shared mapper still rejects repeated source indexes, absent indexes, exact duplicate targets and case-folded collisions before setting the label.

**Rejected: a named `fromsoftware_binders` transform.** It would keep the parser unchanged, but puts reviewed suffixes and destinations in Rust, so a third title with the same convention still works while any new suffix needs code — the failure this program already fixed for RE. It also adds a family function whose entire body is data matching. **Rejected: keep the single fields and add `rules`.** Two accepted shapes double the validation surface and leave two sources of truth. **Rejected: array of full `import_layout` objects.** It breaks the map-only descriptor and per-value label ownership. The chosen extension costs one parser shape, one RE data migration and test-oracle updates; it adds no family dispatch or effect.

## Test matrix

| Witness | Inputs and required result | Lane |
|---|---|---|
| `root_suffix_rules_are_ordered_data` | Synthetic `plain-files@1` document with `rules` ordered `.dcx`→`wrong`, `.partsbnd.dcx`→`mod/parts`; `Example.PARTSBND.DCX` goes to `wrong/Example.PARTSBND.DCX` because the first rule wins. Reverse the order and it goes to `mod/parts/...`. A three-rule Parts/Chr/Anim document preserves `c0000.chrbnd.dcx` spelling and labels `family_layout`. | Games |
| `bundled_fromsoftware_rows_carry_the_reviewed_rules` | Exactly `elden_ring` and `nightreign` carry the three-rule object above. They map `Example.PARTSBND.DCX` → `mod/parts/Example.PARTSBND.DCX`, `c0000.chrbnd.dcx` → `mod/chr/c0000.chrbnd.dcx`, `x.anibnd.dcx` → `mod/chr/x.anibnd.dcx`. `darksouls` and `sekiro` omit `import_layout` and stay `none`. | Games |
| `root_suffix_rule_declarations_are_strict` | Refuse: empty `rules`; a rule that is not a map; unknown/duplicate/null rule fields; duplicate case-folded suffix; suffix without leading dot or with `/`, `..`, trailing space/control; non-portable or absolute directory; `rules` with `transform`; outer `suffix`/`directory`/`lowercase`; missing `label`; `reframework_lua` with more than one rule or any non-RE value. Raw JSON also covers duplicate keys inside a rule and an array/positional rule. | Games |
| `bundled_re_engine_definition_pins_stay_stable` / `bundled_unity_definition_pins_stay_stable` / `bundled_fromsoftware_definition_pins_stay_stable` | RE twelve and Unity two keep their frozen hashes. FromSoftware baseline pins: `elden_ring` `8949faaf1e34c768eda46f99fe3c7b8de04256f9cea6c63c5a19db664d8476d5`, `nightreign` `a2642b3775cf87b1b3f78e7023aaa79bef368e66c57688bc8f712603be099f8c`. `import_layout` is excluded from the digest. | Games |
| `declared_fromsoftware_route_changes_targets_and_preserves_bytes` | Same ZIP for Elden Ring and Nightreign: `Example.PARTSBND.DCX`, `c0000.chrbnd.dcx`, `README.txt`. Both preview `family_layout`, the three exact targets, no profile/game write; Apply pairs each path with its own bytes in the library. PTDE (`211420`, `DATA/DARKSOULS.exe`) and Sekiro (`814380`, `sekiro.exe`) review the same ZIP as `none` with authored paths and do not apply. | Workspace, Linux + Windows NTFS |
| `root_route_does_not_infer_a_package_root` | Separate ZIPs: `Download/Example.PARTSBND.DCX`; explicit `mod/parts/Example.PARTSBND.DCX`; explicit `mod/chr/c0000.chrbnd.dcx`; `regulation.bin`; `mod/other/x.partsbnd.dcx`; `foo.dll`; `Root.PARTSBND.DCX` with `fomod/ModuleConfig.xml`; `00 Base/textures/base.dds` + `01 Optional/textures/bonus.dds`. Preserve generic paths/labels; FOMOD/BAIN refuse `UnsupportedInstaller`. | Workspace, both OS |
| `mapped_suffix_claims_refuse_before_publication` | Valid source pairs: root `Example.PARTSBND.DCX` plus one of `mod/parts/EXAMPLE.partsbnd.dcx`, `mod/parts/Example.PARTSBND.DCX`, `mod/parts` (file), `mod/chr/C0000.CHRBND.DCX`; separately root `c0000.chrbnd.dcx` plus `mod/chr/C0000.CHRBND.DCX`. Each expects post-map `InvalidPath`, no `Prepared`, and unchanged profile/revision/published payload/game. The same archives prepare on PTDE or Sekiro. A subsequent valid route works. | Workspace, both OS |
| `routed_fromsoftware_reinstall_keeps_exact_source_binding` | Publish the routed ZIP; reinstall identical bytes → same targets/label, new mod revision, same member/position/enabled state. Change `Example.PARTSBND.DCX` bytes at the same length → `StageChanged`; prior revision, bytes and archive remain. | Workspace, both OS |
| `routed_fromsoftware_deploys_and_restores` | Linux only, Elden Ring. Preseed `mod/parts/Example.PARTSBND.DCX = b"vanilla parts\n"`, `mod/chr/c0000.chrbnd.dcx = b"vanilla chr\n"`, the executable and an unrelated `Game/regulation.bin`. Low-priority explicit `mod/...` files, higher-priority root `Example.PARTSBND.DCX = b"mod parts\n"` and `c0000.chrbnd.dcx = b"mod chr\n"`. Preview exactly two `data` targets, higher-priority winner, backup true; Apply; reopen; Restore recovers both vanilla bytes, clears marker/generation, leaves executable and `regulation.bin` untouched. | Linux tmpfs |
| `routed_import_does_not_enable_play` | After a routed import, `launch_preview` still refuses Elden Ring and Nightreign with `MissingPrerequisite`; no launch record, no argv, no runtime. Run after the existing P23 Play witness, not instead of it. | Workspace, Linux + Windows NTFS |
| Existing `fromsoftware_family` | All pure classifier tests stay green, including flat suffix routing, DLL selection, colliding aliases, loader/regulation refusals. No production behavior changes in the family module. | Games |

## Execution tasks

### Task 1: Freeze the rule oracle and native witnesses — Sol

**Files:** `crates/games/src/titles/catalogue_tests.rs`; `crates/games/tests/fromsoftware_family.rs` only if a new pure assertion is needed; create `crates/workspace/tests/fromsoftware_family_policy.rs`. Do not edit product code or catalogue JSON.

- [ ] Replace the existing single-rule fixtures and the twelve-row RE assertion with the `rules` array shape, preserving their current expected paths, labels and pins. Add the four new games witnesses above. Keep all existing RE behavior and pin expectations; this migration changes syntax only.
- [ ] Create the workspace suite from the native `Fixture` pattern in `family_policy_wiring.rs`, `ClassicZip` and `support`. Five portable cases are `#[ignore]` with the native-volume message; the deploy case is also `#[cfg(target_os = "linux")]`. Use real Steam scan/setup and actual payload bytes, never private mapper calls.
- [ ] Run `cargo test --locked -p marduk-games --lib`, `cargo test --locked -p marduk-games --test fromsoftware_family`, and `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test fromsoftware_family_policy -- --ignored --test-threads=1` before product changes. Expected reds: `rules` shape rejected, ER/Nightreign generic (not `family_layout`), collisions prepare instead of refusing. No fixture, selection, staging or installer red. RE tests red only on the deliberately changed syntax fixture; record exact output.
- [ ] Run `cargo fmt --all -- --check`; commit the oracle alone. Do not later edit these expectations without a separately approved correction.

### Task 2: Extend the data rule and migrate RE — DeepSeek; independent review

**Files:** `crates/games/src/features/import_layout.rs`, `crates/games/src/titles/catalogue.rs`, `crates/games/catalogue/README.md`; the twelve `crates/games/catalogue/{devil_may_cry_5,dragons_dogma_2,monster_hunter_rise,monster_hunter_wilds,pragmata,resident_evil_2,resident_evil_3,resident_evil_4,resident_evil_7,resident_evil_requiem,resident_evil_village,street_fighter_6}.json`.

**Interfaces:**
- Consumes the frozen parser/validation oracle from Task 1.
- Produces `root_rule_spec(suffix, directory, lowercase) -> Result<RootRuleSpec, String>` and `root_suffix_rules_spec(rules: &[RootRuleDocument], label, effective_data) -> Result<ImportLayoutSpec, String>`; `ImportLayoutSpec::RootSuffix { rules: Vec<RootRuleSpec>, label }`; `ImportLayout::RootSuffix { rules: &'static [RootSuffix], label }`; `RootSuffix::target_name` unchanged.
- `Title::map_import_layout`, `ImportLayout::apply`, `LayoutMapping` and the wire label remain unchanged.

- [ ] Make the outer `ImportLayoutDocument` accept `rule`, `rules`, `transform`, `label` only. Parse each rule through a strict map visitor with duplicate/null/unknown refusal. Remove the outer `suffix`, `directory`, `lowercase` fields. Validate nonempty rules, unique case-folded suffixes, portable suffix/directory values, the transform exclusivity and the existing `reframework_lua` reservation.
- [ ] Change `ImportLayout::RootSuffix` to an ordered list and retarget each original entry with the first matching rule. Intern each rule's strings in `Document::expand`; keep `Title` `Copy`. Do not add a registration, token, family match or new label.
- [ ] Migrate all twelve RE rows to `"rules": [{"suffix":".lua","directory":"reframework/autorun","lowercase":true}]`; keep `label: "reframework_lua"`. Update `catalogue/README.md` with the list shape and first-match rule. Do not touch ER/Nightreign rows in this task.
- [ ] Run `cargo test --locked -p marduk-games`; all games suites except the still-unwired bundled FromSoftware expectation must pass. Run `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test family_policy_wiring --test unity_family_policy -- --ignored --test-threads=1`; both suites must stay green. Commit only assigned files.

### Task 3: Opt in the two FromSoftware rows — worker-simple

**Files:** `crates/games/catalogue/elden_ring.json`, `crates/games/catalogue/nightreign.json`.

- [ ] Add the three-rule `import_layout` object above to exactly those two documents. No Rust, parser, README or other catalogue row change.
- [ ] Run `cargo test --locked -p marduk-games`, the explicit `fromsoftware_family_policy` suite from Task 1, and the RE/Unity explicit suites. Expect every games suite green, six native FromSoftware outcomes on Linux, both FromSoftware pins unchanged, twelve RE rows and both Unity rows unchanged.
- [ ] Commit the two JSON files alone.

### Task 4: Record evidence and review — orchestration, independent Sol final review

**Files:** create `docs/adr/0021-ordered-root-suffix-rules.md` (confirm the next free number) and `docs/research/fromsoftware-import-layout-results.md`. Do not modify ADR 0020. Record any new deferral only if this packet exposes one; loader/regulation/Play gaps stay with D-03/D-07.

- [ ] Linux: `cargo fmt --all -- --check`, `cargo build --workspace --locked`, `TMPDIR=/dev/shm cargo test --workspace --locked`, `TMPDIR=/dev/shm cargo test --locked -p marduk-workspace --test fromsoftware_family_policy --test family_policy_wiring --test unity_family_policy -- --ignored --test-threads=1`, `cargo test --locked -p marduk-workspace --test fromsoftware_adapter --test title_dispatch --test m2_install`, and `npm --prefix app test -- src/transport/wire.test.ts`. Record named outcomes, not ignored counts.
- [ ] Windows NTFS VM: sync the exact product commit, run `cargo test --locked -p marduk-games`, `title_dispatch`, and the explicit FromSoftware suite with `TEMP`/`TMP` on verified NTFS. Expect five native cases (no Linux deploy); confirm no game write before Apply, exact paths/bytes and the Play refusal. Report hosted CI `not run` without a push. No Windows physical mode.
- [ ] ADR 0021: record the ordered-list extension, its strict validation, the RE migration, first-match semantics, `family_layout`, unchanged pins, and the cost if wrong (a bundled row with the old single-rule shape is refused at load; no user or stored target is affected). State why a named transform was rejected. Results file records actual commits, commands, outcomes, environment and gaps.
- [ ] Final Sol review: exact destinations and bytes; root-only behavior; both collision classes; generic PTDE/Sekiro controls; unchanged RE/Unity pins and suites; no family dispatch; loader/regulation/Play residuals untouched. Hand back task SHAs, parents and verification gaps.

## Review Focus

- **A root binder with an uppercase suffix** — a user expects placement under `mod/parts` or `mod/chr`; the witness pins preserved spelling, not lowercasing.
- **A binder inside a downloaded wrapper or nested folder** — a user expects the reviewed `mod/` destination, but root-only rules must leave it generic. The witness pins `Download/` and `mod/other/`.
- **Two rules matching one basename** — a user expects deterministic placement. First-match order is pinned; duplicate exact suffixes refuse.
- **A routed destination already claimed with different case** — a user expects a refusal before publication, not a silent winner or a late staging failure. The collision witness pins `InvalidPath` and unchanged state.
- **`regulation.bin` or a DLL in the same archive** — a user may expect a merge or proxy route. Both stay untouched; no merge or DLL behavior is added.

## Acceptance and residual

All frozen tests pass at the reported Linux and Windows NTFS configurations. The data-only diff in Task 3 proves a reviewed title opts into this route without Rust. Elden Ring and Nightreign still have no managed Play, no loader readiness, no regulation merge, no DLL/proxy routing and no runtime qualification. `regulation.bin` remains an ordinary file; no package root is inferred. PTDE and Sekiro remain generic. Restore is file-level and journal-driven; previously prepared or published imports are not rewritten. Loader/regulation/Play work remains with D-03/D-07, not this packet.
