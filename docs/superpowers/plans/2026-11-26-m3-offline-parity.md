# M3 Offline Parity Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use `subagent-driven-development` to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax. This is an execution handoff, not permission to start.

**Goal:** Deliver and prove the offline workflows in the M3 packet catalog, starting from the accepted M2 product.

**Architecture:** Extend the existing workspace, profile/library documents and native adapters in vertical, independently reviewed packets. Keep one authoritative effect path, resolver and client contract.

**Tech Stack:** Existing locked Rust workspace, SQLite, Rust/Tauri 2 and React/Vite. New dependencies are packet decisions, not permission to replace the stack.

**Spec:** [M3 design](../specs/2026-11-26-m3-offline-parity-design.md) · [scope and packet catalog](2026-11-20-m2-m4-parity-packets.md#m3--offline-parity) · [reference pins](../../research/m3-planning-inputs.md).

Game support architecture and the legacy/MO2 title catalogue are tracked in
[2026-11-29-game-support](2026-11-29-game-support.md); that plan and its required
evidence gate M3 completion.

## Global constraints

- Use the [deployment matrix](../../adr/0013-windows-deployment-is-usvfs-only.md) unchanged. Windows has USVFS only. Linux has Hardlink and private view. No physical Windows fixing, Copy fallback, or new selectable deployment modes.
- M3 cannot require network access for a local workflow. No provider/auth/download, Collections, Wabbajack, user backup/restore, telemetry or update checks. Keep deployment Restore and recovery.
- Preserve the M2 data root, registered identities, editable documents, original bytes and pending recovery. Do not import or mutate either reference checkout. Use synthetic redistributable fixtures, not extracted proprietary game or personal cache bytes.
- Shell/CLI input is typed data. No arbitrary commands derived from archives, filenames, third-party manifests, tool output, or appinfo. Preserve separately confirmed user executable picks.
- Exact qualification is based on native results, not mocked checks or compiled code. Do not deploy or mutate a real game, test updates, or start a VM outside its documented purpose without appropriate authorization.
- Apply the roles, frozen-oracle ownership, promotion rules and task-commit rule in [AGENTS.md](../../../AGENTS.md#agent-roles). Do not hand a lower-tier orchestrator an unresolved product decision.

## Review focus

- Wrong Proton by display-name match, older cache, ambiguous library, or edited metadata after Play preview: [Y02.1/2](m3/start.md).
- Uninjected/unobserved participant and destructive private cleanup: [X04/X05](m3/platform-and-games.md).
- Publish a selected FOMOD option using another input or a reopened review: [I02](m3/local-library.md).
- Report a successful group transfer merely because its first side effect happened: [P02](m3/local-library.md).
- Treat a package smoke, a show-only UI mock, or a print-only headless call as proof of approved domain effects: [A01/A02/A03](m3/clients-and-acceptance.md).

## Execution control

### Task 0: Make an independently reproducible starting checkout

**Files:** No product edits. Orchestrator task writes `docs/research/m3-start-results.md`; put live progress in the existing packet ledger, not in docs marked as evidence before running.

- [ ] Confirm product base `51be00758e6da7b129cf970bf0b3d278b46f5334` is an ancestor of the execution checkout. Use one clean, isolated execution checkout with the approved M3 planning diff present. Inspect `git status --porcelain=v1`, `git log --oneline -8`, and `git diff --check`. Do not discard or stage unrelated changes; do not assume untracked planning files travel with Git history.
- [ ] Run `cargo test --workspace --locked`; `cargo fmt --all -- --check`; from `app/`, `npm ci` then `npm test` and `npm run build`; `cargo test --manifest-path app/src-tauri/Cargo.toml --locked` in the installed-shell lane. Record native Windows tests from the disposable native lane with exact HEAD and each named `test result:`. Check M2 limitations before attributing an existing refusal to M3. No active prod deployment may be used as a test fixture.
- [ ] Run preflight selectors: `cargo test -p marduk-platform --locked --test proton_discovery`; `cargo test -p marduk-workspace --locked --test client_modes --test private_linux --test private_windows`; `cd app && npm test -- src/transport/modes.test.ts`. Some native cases have their own environment/ignored route; `0 tests`, skips and filtered tests do not close a gate. Route proof is separate from baseline build.
- [ ] Record exact command, exit/test counts, native configuration, blockers, and the paths carrying evidence. Commit only the completed evidence task, e.g. `docs: record M3 start baseline`. A baseline failure blocks its dependent step, not unrelated fixture preparation; do not edit tests to green the baseline.

### Start order and handoff map

| Order | Brief | Dispatch rule |
|---|---|---|
| 0 | Baseline above | Orchestrator only. Owner authorizes run and local task commits by approving execution. |
| 1 | [Initial Steam/Proton route and Windows qualification](m3/start.md) | First product work is the Linux-only D-16 slice of Y02. Y02.1 then Y02.2; no overlapping `steam.rs` writer. Windows X05 evidence-only preflight may run independently after Task 0. Neither closes the full Y02/X05 packet. |
| 2 | [Local installers, profiles and conflict workspace](m3/local-library.md) | Independent semantic work: I02 and P02; C01 core can start on M2 loose fixtures. Serialize storage/publication/schema and `workspace`/wire writers. Introduce shared schema only when the first owning packet needs it. |
| 3 | [Platform/game and tool packets](m3/platform-and-games.md) | X03 path/effect contract before native effects, X04/X05 prove supported view routes, B01 local content/archive work, Y01–Y05 one title/tool slice at a time. G02 uses X03 checked roots. |
| 4 | [Offline clients and checkpoint](m3/clients-and-acceptance.md) | D01/D02 with stated predecessors; A02 establishes local headless, A03 installed desktop work. A01 is last and includes native/full-branch review. |

Per packet, dispatch the earliest dependency-ready owned slice instead of waiting for an entire table row. An unrelated missing RAR reader, Windows game fixture or codec does not suspend deterministic work. No remaining packet is implicitly `ready`: the [catalog freeze inputs](2026-11-20-m2-m4-parity-packets.md#packet-freeze-template) and owner execution approval are required. This index decides sequencing; the packet decides effect semantics.

X01/X02 are evidence gates, not alternative product implementations. Reuse evidence in the [M2 backend ledger](2026-11-24-deployment-backends-ledger.md) where the exact route, artifact and configuration match. Fill only the identified missing rows when qualifying X04/X05; no second connector, driver or filesystem spike because old packet IDs exist.

### Worker task protocol

1. Orchestrator commits the accepted test oracle/skeleton as one **planner** task, before the product writer: minimum compiling skeleton if needed; record assertion-level red. A native-fixture/environment failure isn't a red oracle. High-risk tests (root effects, import publication, migration/ownership, native launch/recovery) need Sol, not the worker. Implementers cannot edit frozen tests.
2. Dispatch with exactly `task/packet ID`, base SHA, expected parent, editable paths, frozen test SHA and test commands, fixtures, expected red/green, design links and stop reasons. Review jobs get brief, exact diff and tests, not writer discussion. Run and record allowed model and `#high` variant per AGENTS.md. On model/resource failure do not improvise an alternate tier or skip required review.
3. A completed writer task ends in one local commit: `git diff --check`, then `git add -- <only assigned path(s)>`, `git diff --cached --check`, `git diff --cached --name-only`, `git commit -m '<task message>'`, `git rev-parse HEAD HEAD^`. Never `git add -A`. Return SHA/parent, exact tests and residuals. Unchanged, blocked and read-only checks produce no empty commits. Fix independent review findings in a separate task commit; do not amend a reviewed commit.
4. Verify ancestry, assigned paths (`git show --stat <sha>`), unmodified frozen tests, passing acceptance and independent review. Integrate in dependency order; for isolated workflows integrate the exact reviewed commit(s) without squashing and recheck if application changes the diff. If a rejected commit already exists, do not publish it as accepted; handle under the existing escalation rules.
5. Record `packet/task | predecessor | oracle SHA | worker SHA and model | review model/verdict | exact test results | blockers | next task` in the ledger. Record native/evidence results at the linked docs path. Resume from commits, ledger and observed outputs, not chat. Whole-branch review: Sol, independent, against the exact integrated checkout.

### Stop conditions requiring owner input

Only ask if a retained ordinary workflow needs a weaker guarantee or would be lost, data/schema cannot be retained safely, an artifact license/distribution or private environment is unapproved, or a native result contradicts the selected product scope. Record the minimal reproduction, changed user outcome and one recommended ruling. Proceed on independent work. No question to the owner for naming, parser implementation, routine tool syntax or already ruled deployment mode.
