# M2 orchestrator handoff

Start here when the owner asks to run M2. Read the [execution index](../2026-11-23-m2-desktop-essentials.md), [design](../../specs/2026-11-23-m2-desktop-essentials-design.md) and project `AGENTS.md`. The design and packet briefs override historical M2 proposals. This is one milestone run, not one large worker task.

## Run it end to end

1. Check the checkout, diff, G01 tests and [recorded red results](../../../research/m2-g01-test-first.md). Preserve the existing oracle edits and unrelated user files. Select an execution checkout per project rules. Do not assume untracked files follow: carry the frozen G01 tests and execution docs, not unrelated screenshots. The test VM may be used for its documented purpose; no unapproved real game writes or publishing.
2. Start at G01, or the first unaccepted packet if resuming. The controller owns order and handoff; each ready top-level packet has its own orchestrator session. Follow project model bindings and independent review. Keep predecessor, oracle diff, red/green results, reviewers and blockers in the packet ledger. Record runtime evidence in `docs/research/`, not just the ledger.
3. Write or confirm the acceptance tests from each brief before sending product work. Use the planner tier in `AGENTS.md`, Sol for transaction, native recovery and trust oracles. Obtain each pinned dependency and proof gate and include it in the handoff. Routine naming, API syntax and test setup are planner work, not questions for the owner. Send the worker the brief, allowed paths, frozen tests, predecessor and exact commands; not the conversation.
4. Run and review the packet, fix blocking findings, and escalate under project rules. Continue to the next ready packet after acceptance; no second owner approval is needed at each boundary. Do not schedule overlapping writers. Follow `AGENTS.md` for Git and worktree permission.
5. If a provider, design, environment, or proof is unavailable, finish whatever does not depend on it. Name the missing input or failed command, affected capability, and exact resume step. Do not silently narrow an agreed normal workflow, claim a failed gate passed, or delegate product decisions to a lower-tier worker. Ask the owner only for missing approvals/resources or a real behavior trade-off.
6. Finish A01 with installed real-game checks after product and synthetic checks. Run whole-branch Sol review over the exact diff and actual results. Mark M2 accepted only when required checks and the owner-supplied visual gate are closed. Otherwise report the exact remaining step. No release or push is implied.

## Evidence to carry through the run

| Gate | Where it closes |
|---|---|
| G01 frozen Linux baseline | Existing [red record](../../../research/m2-g01-test-first.md); verify it matches the carried tests. Discovery is not a write qualification. |
| P01 format dependency; I01 archive readers | Pin versions/features in the owning packet, then record named green cases from both OSes where applicable. Check license and reader bounds before product changes. |
| D01 native effects | **Superseded.** H01 closes Linux Hardlink primitives and process cuts; V01 closes the Linux private route; V02 closes USVFS. Record primitive and process-cut results separately with actual OS, volumes, commands, tested commit and test names. |
| L01 process checks | The running/dispatch observation guard is carried into H01/V01/A01. Record exact Steam route and tested observation cases; omit Stop if no owned handle. |
| A01 installed behavior | Record package/build, real game checks per OS, design reference and final review. A missing game or Figma reference stays a blocker for acceptance, not for prior backend work. |

Use `docs/research/m2-native-results.md` for new runtime evidence, with one row per named check/configuration. Use `not run`, `failed`, or `passed` only as warranted by the recorded result.

## Keep the implementation small

- **G01:** a built-in definition, one Steam scan, existing registration identity. No plugin framework or discovery service.
- **P01:** one editable modlist, one shared mod library, one starting INI set per installation. No SQL mirror, watchers, history or separate group tree.
- **I01:** one installer and one publication path. Existing ZIP plus two reader families. No helper chain or archive-variant project.
- **D01:** existing journal, fixed settings paths, whole-file INI transfer. No delta, link fallback, directory ownership, settings merge or generalized routing.
- **H01:** Linux Hardlink through the existing journal with an operation-owned working inode. No Copy fallback, directory ownership, per-mod modes or cross-domain link.
- **V01/V02:** one private-view mode per platform, one managed launch/capture route, USVFS native. No resident service, arbitrary hooks or plain-launch fallback.
- **L01:** one native Steam route with observation before writes. No supervisor; omit Stop without a verified owned handle.
- **A01:** extend the existing shell. Match useful MO2 behaviors in this slice; keep deferred non-VFS workflows explicit in the inventory.

Study MO2 and legacy for nontrivial rules: Skyrim plugin order, editable profiles, Steam libraries and Proton. Use the pinned sources in the spec and local `$LEGACY_PATH`; GitHub MCP or a shallow clone under `/tmp/opencode` are equivalent for reference. Verify license compatibility before adapting or bundling. Do not import an incompatible architecture or weaker write primitive. Deviate only when it helps a normal workflow or reduces complexity; name the difference and its check in the packet report.
