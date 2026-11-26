# Deployment backends: packet ledger

Owner-approved plan [6b1658c](../superpowers/plans/2026-11-24-deployment-backends.md). This ledger records progress and rulings; proof lives in the linked `docs/research/` rows. **The owner accepted M2 with limitations on 2026-11-26 at `ca54df9`; rows below remain as recorded, not retroactively passed.**

| Packet | Status | Predecessors | Model | Evidence |
|---|---|---|---|---|
| B00 | Accepted `136cbc5` | Owner approval | Controller | [baseline](2026-11-24-deployment-baseline.md), [ADR 0010](../adr/0010-deployment-modes.md), [contract](../contracts/m2-deployment-and-launch.md) |
| H01 | Accepted `8d8ff32`; **direct-link correction accepted `7a611dd`**; **missing-parent correction `958dd59`** (14/14 `physical_hardlink`, real Skyrim deploy/restore row) | B00; G01; P01 accepted; I01 accepted | `opencode-go/deepseek-v4.1-flash#high` | [H01 evidence](2026-11-24-h01-hardlink.md) |
| H01-settings | **Accepted `5961b28`**; DeepSeek PASS, Sol risk PASS; Linux/Btrfs+tmpfs executed; Windows deploy/restore + native INI read/profile-write `431969b`; composed capture not run | H01 accepted; P01 accepted; G01 settings paths | `opencode-go/deepseek-v4.1-flash#high` | [settings oracle](../superpowers/plans/m2/h01-settings.md), [native results](../research/m2-native-results.md#m2-h01-settingsplugin-transfer) |
| V01 | Implemented `6573c60`; direct-link correction `8ca06d1`; **Steam/Proton route implemented `93a8392`**, frozen synthetic tests + Sol PASS; real installed launch remains `not run` | H01 correction | `opencode-go/deepseek-v4.1-flash#high` | [V01 evidence](2026-11-24-v01-linux-view.md), [route design](../superpowers/plans/m2/v01-proton-route.md) |
| V02 | **Direct-route connector accepted `e318d5b`**; 8/8 native x64/x86, full Windows workspace, Linux workspace. Real Skyrim/Steam/installed package open | B00; V01 | `opencode-go/deepseek-v4.1-flash#high` | [USVFS evidence](2026-11-24-v02-usvfs.md), [connector brief](../superpowers/plans/m2/v02-connector.md) |
| A01 | Functional harness/CLI/import controls and real desktop transport wired (`77288f1`); plugin/full-settings wiring `69631fe` (functional+security PASS); installed shell/plugin panel smoke `6256986`, plugin panel capture `0152da0`; visual acceptance open | H01, V01, V02; P01 accepted; I01 accepted; visual gate | `opencode-go/deepseek-v4.1-flash#high` | [A01 evidence](2026-11-24-a01-clients.md), [A01 brief](../superpowers/plans/m2/a01-retirement.md) |

## Rulings

- Copy is not a selectable mode and never a fallback ([ADR 0010](../adr/0010-deployment-modes.md)). It stays an internal primitive for vanilla pre-images, settings, archive import and recovery.
- **Direct mod linking (owner, `b790def`):** [ADR 0008](../adr/0008-direct-mod-linking.md) supersedes the per-generation staging copy. H01 links the library file directly; V01 hardlinks winners into the shadow; V02 maps library files directly. A game write to a mod file changes the library in place and is expected. Vanilla originals, journal slots and Restore stay. No modlist-sized deploy delta.
- Windows Hardlink is deferred; no code or stub ([backlog](../backlog-deferred.md), D-13).
- **(Superseded by the direct-link correction, `7a611dd`.)** The first H01 slice kept a per-generation stage and a fixed `nlink == 2`; that ruling is historical only. Current H01 links the library inode directly; see the correction section below.
- H01 was reviewed by the controller as an independent pass (not the writer). Findings: pre-existing two-link originals were accepted; restored targets kept two links; Windows gating was missing. All three were fixed and re-verified.
- V02's upstream build/test gate is recorded separately from Marduk activation. A built DLL or `TRUE` return is not activation evidence.
- **A01 client surface (2026-11-24):** `deploy_preview` requires `mode`; `status.modes` is the only mode matrix; Windows offers no physical mode and no Hardlink token; managed launch is exposed through `launch_*` in the CLI and Tauri app. Copy remains only an internal primitive and in the `#[doc(hidden)]` proof lane. The bundle glob was corrected from `resources/usvfs/**` to `resources/usvfs/**/*`; the `glob` crate matched only the directory with the old spelling, so the desktop crate had not built since the artifact was added.

## Open inputs and residuals

- P01 (editable profile folders) is accepted at `ce37672`; I01 (archive installation) is accepted at `9489a6f` for ZIP, 7z and plain/gzip/bzip2/xz TAR, including Replace/Reinstall/Discard. RAR remains [D-12](../backlog-deferred.md). H01's settings/Steam rows, the installed real-game rows and A01's installed acceptance remain open. The private-view output role is now `profiles/<profileId>/output`; recorded V01 research rows remain historical evidence. This is recorded, not claimed.
- A01's managed Play panel is functional only; the owner visual gate and every installed row (real Skyrim SE, Steam/Proton, Windows USVFS package) remain open in [A01 evidence](../../research/2026-11-24-a01-clients.md).
- Real Skyrim SE hardlink deploy/restore was exercised at `958dd59` ([row](../../research/2026-11-25-a01-installed.md)): a missing `Data/textures` parent was created, the asset deployed as one hardlink, Steam started the official launcher with Marduk closed, and Restore removed the file leaving 34 vanilla files. Actual `SkyrimSE.exe`, the private-view game/tool route, Windows USVFS installed rows and package rows remain `not run`.
- The Windows VM ran `cargo test --workspace --locked` at `8d8ff32` with `TEST_EXIT_0`. This is a VM run, not the MSVC CI matrix row; ignored native-effect cases and a Windows hardlink route do not exist.
- `git push` was not possible from this session (no credentials). CI rows are therefore unrun; the local Linux and Windows runs above are the evidence.
- A transient H01 composed-cut failure during concurrent packet edits is recorded as an unexplained residual, not fixed.

## V01 review notes

- Frozen checks: 6 non-native (`private_linux`) and 4 native bwrap/bind checks pass on the Btrfs scratch. `private_launch_refuses_foreign_marker` was added after review; H01 files were untouched.
- Residuals recorded in [V01 evidence](../../research/2026-11-24-v01-linux-view.md): no real Skyrim/Proton/UMU/Flatpak run; `tool` executable unsupported (no tool registry); output role is `app_data/runtime/<profileId>/` pending P01; capture uses length+mtime against the prepared manifest; a child that creates its own session escapes the process-group proof; the local `flock` transient is serialized only in the test file; a post-finalize capture/remove failure is `blocked`, not retried automatically.
- The "profile A -> B" frozen case moves the installation selection because M1 has one profile; the record retains the launching profile/installation/revision. P01 must replace this with a real second profile.

## Next gate

- **V02 connector is accepted.** The owner chose to bundle the pinned runtime. [ADR 0009](../adr/0009-bundle-pinned-usvfs.md) records the artifacts, hashes, build inputs and notices under `app/src-tauri/resources/usvfs/` (flat layout), included by `bundle.resources`.
- **A01 is implemented for clients.** The five frozen cases pass at the dispatcher, CLI and transport layers; the Windows workspace lane is green. Installed acceptance against a real Skyrim SE/Steam install, the Linux native isolation rows, the Windows USVFS installed rows and the owner visual gate remain open, so no support claim is made.

## V02 probe result (2026-11-24)

The pinned runtime was exercised on the VM with an injected child, not inferred from a BOOL:

- **(Superseded by ADR 0008.)** The pre-correction probe showed that mapping a library file and editing it changed the library. That is now the required behavior: mod payload is mapped directly and an edit changes the mod.
- A complete writable view copy mapped with `LINKFLAG_RECURSIVE | LINKFLAG_CREATETARGET` over the real `Data` and settings kept reads, in-place edits, renames and new files in the view; the clean install and library stayed unchanged. The child was injected (`usvfs dll 0.5.7.2 initialized`) and the mapping table showed `Data -> view/data`.
- Without `CREATETARGET`, new files landed in the real install. A partial view (winners only) still needs a witness for a write to a vanilla-only file before it can replace the full copy.

- **(Superseded by ADR 0008.)** The pre-correction V02 constraint was a full view copy; the accepted route maps library winners directly plus a vanilla-only copy with `RECURSIVE | CREATETARGET` (`e318d5b`).


## Direct-link correction (2026-11-24)

- H01 correction accepted at `7a611dd`: library inode linked directly, sealed fingerprint canonicalized, restart resolves `StepOutput::Source`, no stage reclaim for Source. 10/10 frozen tests and 25 storage native tests pass; the cut now keys on the winner library link, not planned order.
- V01 correction accepted at `8ca06d1`: winners hardlinked from the library, mod-link names recorded and skipped by capture, `view_writes_follow_reference_policy` passes on the real bwrap route.
- V02 correction accepted at `e318d5b`: vanilla-only view copy, direct library winner mappings, create-target output, settings copies, mod edits in place, no per-mod copy. 8/8 native `private_windows` cases pass on the VM (x64 managed + x86 child), full Windows workspace `RUN_EXIT_0`, Linux workspace green. The Windows compile break from the H01 change is fixed by a typed non-Linux fallback. The d42c68f copy-in-view connector is historical only.


## A01 result

- Copy is not a selectable or default mode: `deploy_preview` requires an explicit token, Linux accepts only `linux_hardlink`, Windows has no physical mode, and private-route tokens are refused for physical work. `status.modes` is the client matrix.
- CLI and Tauri expose the five launch ops; the app has a functional managed Play panel using existing styles. Final visual design remains the owner gate.
- The installed shell and plugin panel were rendered at `ba0c31e` from the `6256986` record; the committed plugin-panel image is `0152da0` (`docs/research/2026-11-26-a01-plugins.png`). Shell rendering is not visual acceptance.
- Frozen cases `copy_is_not_selectable_or_a_fallback`, `windows_hardlink_is_not_offered`, `unqualified_route_is_explained_without_spawn`, `managed_launch_uses_selected_profile_without_physical_deploy`, `restore_stays_reachable_for_active_state` pass.
- Linux workspace 62 suites, app 89 tests/build, Tauri 5 tests, Windows workspace `RUN_EXIT_0` all pass. Installed real Skyrim/Steam and package activation remain `not run`; P01/I01 remain open predecessors.

## Final Sol review (2026-11-24)

**Verdict: block.** 2 Critical, 7 Important, plus evidence cleanup. Sol ran the Linux workspace, app tests, Tauri tests, native hardlink/recovery/private Linux cases, `git diff --check` and the USVFS hash manifest; it did not reuse a Windows installer or rerun the VM native lane.

Critical:
- Windows child starts before activation is proven; an early write can reach the clean install.
- Cleanup treats `Gone`/failed participant proof as permission to delete a view that may still be in use.

Important:
- Direct-linked hardlink Restore still copies every deployed mod file into a step backup, so Restore needs another modlist of free space.
- A private launch binds import-time hashes, so an approved in-place mod edit makes the next launch refuse; Apply also reopens the old installation after a selection change.
- Linux capture skips a mod path by name, so a rename-over loses the new bytes; Windows capture truncates and may follow a reparse destination.
- CLI managed launch is not functional: bwrap `--die-with-parent` kills the game when the CLI exits, and the Windows CLI never configures the runtime directory.
- Windows runtime verification trusts the adjacent `SHA256SUMS`, checks only the controller DLL and uses unrestricted `LoadLibraryW` resolution.
- The physical wire contract is missing `settings`, and Restore/Recover still route by current selection rather than the requested installation.

Evidence cleanup: ledger/architecture/inventory still describe the superseded stage/`nlink == 2`/immutable-library rules.

**Owner ruling (2026-11-24):** there are no deployed users or pre-existing Copy catalogs; this is still being built. The "pre-upgrade Copy plan still deploys" finding is rejected as out of scope: no migration or backward-compatibility obligation, and no requirement to remove the schema defaults. `DeploymentMode::Copy` stays an internal/proof primitive; no public path creates a Copy plan.

Remediation order: (1) Windows activation/cleanup and runtime pin; (2) direct-link Restore pre-image, live winner binding, capture by inode/atomic replacement; (3) physical wire settings/restore routing and CLI refusal or supervisor; (4) docs/evidence cleanup; then re-review the exact diff.

## Review remediation scope (owner, 2026-11-24)

Fix every blocking finding except the ones with no ordinary trigger or that would add machinery without a real user path:

- **Skipped:** pre-upgrade Copy-plan migration/back-compat (no deployed catalogs; owner ruling above).
- **Skipped as overengineering:** a CLI process supervisor. The CLI cannot own a managed child after it exits; make managed `launch apply` a typed refusal in the CLI and keep the long-lived desktop client as the supported route.
- **Kept, minimal:** embedded artifact hashes and a restricted DLL load path (already in the first fix pass; it is a few constants, not a new trust service).
- **Kept:** Windows activation-before-resume, cleanup only with recorded exit + empty-participant proof, direct-link Restore without a modlist copy, live winner binding at Preview, capture by inode/atomic replacement, physical `settings` field and installation-ID routing.

Order is sequential, one writer: (1) Windows activation/cleanup/pin; (2) direct-link Restore + live bindings + capture; (3) physical wire/restore routing + CLI refusal; (4) docs; then a focused re-review of the fixes.

## Review remediation 1: Windows activation, cleanup evidence, runtime pin (2026-11-24)

Scope: the two Critical findings and the Important runtime-pin finding only. Pre-upgrade Copy plans stay out (owner ruling above). Linux hardlink/private-view behaviour untouched.

**Activation (Critical).** The prescribed suspend → prove registration → resume gate cannot be implemented against the pinned runtime, and the code now records why. `usvfsCreateProcessHooked` forces `CREATE_SUSPENDED`, patches the suspended thread's entry point with `InjectDLLEIP`, and resumes the thread itself (`usvfs.cpp:817-856`); the injected stub is what loads the hook and calls `InitHooks`, which is where the pid is registered (`injectlib.cpp:342-401`, `hookmanager.cpp:52`). Asking for `CREATE_SUSPENDED` therefore leaves the stub unrun: no registration can ever be observed and the launch would deadlock into a refusal. The implementable guarantee is the ordering the runtime does provide — user code cannot run before `InitHooks` registers — plus a controller that stays connected until that registration. `Session::spawn` now retains the process handle, polls the participant list (2 ms) to a bounded deadline, refuses a child that exits or disappears before it is observed as a participant, and terminates a live child that never registers. `Gone`/`Exited` are no longer accepted as attach proof. Evidence and the residual (a blacklisted executable runs before it can be refused; the shipped route never blacklists) are in `docs/research/2026-11-24-v02-usvfs.md`.

**Cleanup (Critical).** `launch_status` now treats exit evidence and participant proof independently: `Exited` from a retained handle (or Linux `waitpid`) is the only exit evidence, and a fresh successful process-list read with zero pids is the only empty proof. `Gone` without recorded exit, an unreadable list (`participants_unproven`) and a live participant (`live_child`) all leave cleanup `blocked` and preserve the view. `launch_cleanup` re-observes immediately before capture/deletion and refuses a record without recorded exit evidence; the previous `Gone` → `Exited` + empty-list → delete path is gone. Windows had no real exit evidence before this change (a process object dies with its last handle), so the connector now keeps the spawn handle for the client's lifetime.

**Runtime pin (Important).** The four ADR 0009 digests are embedded (`PINNED_RUNTIME`), all four files are verified, and the adjacent `SHA256SUMS` is no longer trusted or read. The controller loads with `LoadLibraryExW(LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32)`, so the current directory, application directory and `PATH` are not searched. The hash/load pair still has a swap window for a same-privilege racer; recorded as a limitation, not a guarantee.

**Verification.** `cargo test --workspace --locked` on Windows `RUN_EXIT_0`; `cargo test -p marduk-workspace --test private_windows -- --ignored --test-threads=1 --nocapture` `10 passed; 0 failed` (21.43 s), including the new `attach_gate_refuses_a_child_the_runtime_never_registers` and `cut_before_exit_observation_blocks_cleanup`. `cargo test --locked --workspace` on Linux all `ok`, including the new Linux cut row. Native logs: `/tmp/opencode/i02-ws2.log` (workspace), `/tmp/opencode/i02-native5.log` (native lane). These logs are local evidence only; the committed record is the research doc's native-results section.

**Residuals handed forward.** (a) A child excluded from injection runs unhooked before the refusal; the product path never excludes one. (b) A stub whose `InitHooks` fails after `LoadLibrary` can run unhooked and cannot be distinguished from a fast exit. (c) A participant that attaches between the cleanup proof and `remove_dir_all` is not fenced. (d) A Windows client restarted before observing an exit records `exit_unobserved` and stays blocked, as the contract requires; the native cut row writes that durable state rather than restarting a client because the controller process still holds a runtime-opened thread handle. Findings (2)–(7) of the review are untouched by this pass.

## Review remediation pass 1 accepted (`55bd422`)

- Windows activation: the pinned runtime forces `CREATE_SUSPENDED`, injects by rewriting the entry point, and only registers the pid from `InitHooks` when the stub runs. A caller-suspended gate would deadlock. The shipped gate keeps the controller connected, polls `usvfsGetVFSProcessList2` at 2 ms to 10 s, refuses `Gone`/`Exited` before registration and terminates a live unregistered child at the deadline. Proof: a blacklisted child never registers and is refused; a normal child's first write lands in the view.
- Cleanup: `Participants::{Live,Empty,Unproven}`; `Exited` requires recorded exit evidence **and** `Empty`. `Gone` and unreadable lists stay `blocked`; the Windows connector retains the process handle because a process object dies with its last handle. Cut tests on both platforms assert preserved views.
- Runtime pin: all four ADR 0009 digests embedded, adjacent `SHA256SUMS` no longer trusted, controller loaded with `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32`.
- Controller rerun: Linux workspace green; Windows workspace `RUN_EXIT_0`; Windows native `private_windows` 10/10 in 21.34 s at `55bd422`.
- Residuals: blacklisted executable refusal is proven, not prevention (the shipped route never blacklists); a stub-init failure after LoadLibrary can return to an unhooked entry; a participant attaching between the cleanup proof and deletion is not fenced; Windows restart-before-exit stays blocked; a same-privilege hash/load swap is not prevented.

## Review remediation 2: direct-link Restore and live winner binding (2026-11-24)

Writer `opencode-go/deepseek-v4.1-flash#high`. Scope: findings 1 and 2 from the
final review only. Windows activation/cleanup, capture atomics/inode work,
physical wire settings, CLI refusal and the bundled artifacts are untouched.

- **Restore pre-image (finding 1).** `NativeEffects::prepare` links the current
  target into the `step` slot for every hardlink `StepDirection::Forward` step
  (deploy or restore) instead of copying it; the vanilla `original` slot stays a
  copy and undo steps keep their byte-exact copy. The slot is a new
  `effects::link_file` name (`EEXIST` refused, cross-domain typed). Validation
  accepts the copy by length/digest/metadata and the linked name by
  identity/bytes while a second link exists; the link-count field itself is
  canonicalized out of the comparison. `hardlink_restore_adds_no_modlist_delta`
  measures 112 KiB delta for a 1 MiB payload and asserts the restore step
  pre-image shares the library inode.
- **Live winner binding (finding 2).** `launch_overlay` reads each winner's live
  library fingerprint (identity, length, SHA-256; link-aware on Linux) and
  Preview records it in `private_views.binding` (migration
  `0006_launch_binding.sql`). Apply re-reads and compares it before preparing,
  and rechecks the current installation selection; either difference is
  `StalePlan`. Import-time `recorded_source` is no longer consulted.
  Cases: `launch_binds_the_live_library_bytes`,
  `launch_refuses_a_library_change_after_preview`,
  `launch_refuses_a_selection_change_after_preview`.

**Verification (Linux, this checkout).** `cargo test --locked -p marduk-core -p
marduk-platform -p marduk-storage` green (25/25 storage native). `cargo test
--locked -p marduk-workspace --test physical_hardlink --test recovery_route
--test private_linux` green. `TMPDIR=/home/parth/.cache/marduk-fix2 cargo test
--locked -p marduk-workspace --test physical_hardlink --test private_linux --
--ignored --test-threads=1` green (11/11 hardlink, 4/4 private native).
`cargo test --locked --workspace` green. On the disposable Windows VM the same
uncommitted tree ran `cargo test --workspace --locked` to `RUN_EXIT_0`
(`C:\marduk-fix2.log`); that is a VM run, not the MSVC CI matrix row.

**Residuals.** Every forward hardlink step adds one link to the inode it
pre-images, so operation directories still accumulate links until pruned
(pruning is not implemented). A pre-binding private view row is `StalePlan` at
Apply; there is no pre-release data migration. The three binding cases use the
probe-only wrapper and do not spawn a real game.

## Review remediation pass 2 accepted (`5e55ecc`)

- Hardlink Restore: a forward Source step's `step` pre-image is a hardlink to the current target (same inode, no data blocks); undo steps keep the byte-exact copy; the vanilla `original` slot remains a copy. `hardlink_restore_adds_no_modlist_delta` restores a 1 MiB payload with a 114688-byte delta and asserts the step backup shares the library inode.
- Live winner binding: Preview reads each winner's live identity/length/SHA-256 (multi-link allowed on Linux) and persists the `LaunchBinding` (migration `0006`, schema v6); Apply recomputes it and returns `StalePlan` on a library or selection change before preparing a view. An approved in-game mod edit is now a reviewed payload.
- Controller re-run: Linux workspace green; hardlink native 11/11; private Linux native 4/4; Windows workspace `RUN_EXIT_0` at `5e55ecc`.
- Residuals: forward step links accumulate in operation directories until pruning; pre-release private-view rows without a binding are `StalePlan`; the three binding cases use the injectable proof wrapper.

## Review remediation 3: capture identity and atomic output (2026-11-24)

Writer `opencode-go/deepseek-v4.1-flash#high`. Scope: the capture finding from
the final review only. Restore routing, physical wire settings, CLI refusal and
the Windows activation/cleanup/runtime-pin work are untouched.

- **Linux capture (finding 3).** `prepare` records each hardlinked winner's
  `(dev, ino)` in its `linked/` manifest entry. `capture` skips that name only
  while the view file still has the recorded identity; a different inode (a tool
  writing a temporary file and renaming it over the path) is copied to the
  output role, and a deleted link is not visited. `private_views` encodes and
  decodes both fields, so a restarted client compares the same identity.
  `capture_keeps_a_rename_over_inode` proves skip, replacement capture, deletion
  skip and preserved output after view removal.
- **Windows capture (finding 3).** Output files are written to an exclusive
  temporary name in the output directory, flushed, then installed with
  `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`; the source
  and temporary are opened with `FILE_FLAG_OPEN_REPARSE_POINT`, and a reparse
  destination or ancestor up to the output root is `UnsupportedObject` before a
  missing parent is created. A `linked/` entry is skipped by volume serial plus
  file index (`GetFileInformationByHandle`); the Windows route writes no such
  entry, so the skip is dormant there. `capture_keeps_a_rename_over_inode` and
  `capture_replaces_atomically_and_refuses_a_reparse_output_parent` cover the
  rename-over and the atomic/junction behaviour.

**Verification.** Linux `TMPDIR=/home/parth/.cache/marduk-fix3 cargo test
--locked --workspace` green; native `private_linux` 4/4 (the new row plus the
existing bound, write-policy, restart and child-lifetime rows). Windows
`cargo test --workspace --locked` `RUN_EXIT_0`; native `private_windows` 10/10 in
21.38 s (the new rows are non-ignored and ran in the workspace suite). Native
logs: `/tmp/opencode/fix3-*.log` on this host are local only; the committed
record is the two research-doc sections.

**Residuals.** A same-privilege process that swaps the destination between the
Windows reparse check and `MoveFileExW` is not fenced. `MoveFileExW` replacement
is atomic on one volume for ordinary use, not a claimed power-cut guarantee. The
Windows `linked/` skip has no product writer; only the proof test exercises it.
The manifest encoding gained two fields per entry, so a private-view row written
by an older checkout does not decode; there is no pre-release data migration
(there are no deployed catalogs).

## Review remediation pass 3 accepted (`b4ba360`, format `a4a6c4c`)

- Linux capture records the linked view inode in the durable manifest and skips a mod path only while that identity still occupies it; a rename-over is captured, a deleted link is skipped. `capture_keeps_a_rename_over_inode` proves unchanged/temp-rename/deleted cases and that cleanup keeps the captured bytes.
- Windows capture writes an exclusive temp in the output dir, flushes/syncs, then `MoveFileExW(REPLACE_EXISTING|WRITE_THROUGH)`; a reparse destination/ancestor is refused before parents are created. `capture_replaces_atomically_and_refuses_a_reparse_output_parent` covers a 512 KiB replacement, no surviving temp and a junction refusal.
- Controller re-run: Linux workspace green; native private 4/4; Windows workspace `RUN_EXIT_0`; Windows native `private_windows` 10/10 in 21.44 s.
- Residuals: same-privilege swap between proof and replace is not fenced; manifest encoding gained two fields and has no pre-release migration (no deployed catalogs).

## Review remediation pass 4 accepted (physical wire and routing)

Writer `opencode-go/deepseek-v4.1-flash#high`. Scope: the physical `settings`
wire, Restore/Recover by requested installation, and the CLI managed-apply
refusal from the final review. Windows activation/cleanup, capture and the
USVFS artifacts are untouched.

- `deploy_preview` requires `settings` (`full`/`assets_only`) and records it with
  the plan (`0007_plan_settings.sql`, schema v7); the preview echoes it. `full`
  is `UnsupportedTarget`/`Configuration` naming the unqualified plugins/INI
  route and is never downgraded. CLI, Tauri and the TS transport send
  `assets_only`; the TS transport refuses `full` before IPC.
- `restore {installationId}` and `recover {installationId}` reopen the requested
  installation's recorded locator/roots. `Claim` and `verify_pending_pair` are no
  longer gated on the `selected` bit, so recorded work remains executable after
  another installation is selected. Unknown IDs are `TargetUnavailable` before
  writes.
- CLI `launch apply` returns `UnsupportedTarget`/`Configuration` naming the
  desktop lifecycle owner before a spawn; preview/status/cleanup/discard stay
  usable. No supervisor was added.
- Verification: Linux workspace 62 binaries green, `client_modes` 7/7; CLI 4+11;
  app 90 tests and build; Tauri 5; Windows workspace `RUN_EXIT_0`. Committed
  evidence: [wire/routing results](../../research/2026-11-24-m2-wire-routing.md).
- Residuals: full settings transfer remains unimplemented; the desktop UI has
  one selected installation and no switcher, so restoring a non-selected record
  is reachable through the wire/CLI but not exposed in that UI; ignored native
  rows and real-game rows stay open.

## Review remediation pass 4 accepted (`f22cb70`, docs `fcd62db`)

- Physical wire `settings` is required; `assets_only` is recorded on the plan/preview (migration `0007`, schema v7), and `full` is refused with a typed configuration reason naming the unqualified plugins/INI route. CLI/Tauri/TS send `assets_only` and refuse `full` before IPC.
- Restore/Recover take the requested `installationId`, look up the recorded locator/roots, and reopen that installation; unknown IDs are `TargetUnavailable` before writes. The selection-bit gate was removed from the claim locator/pending pair so recorded work remains reachable after another selection.
- CLI `launch apply` is a typed route/requirement refusal before spawn; preview/status/cleanup/discard remain.
- Controller re-run: Linux workspace green; CLI 4+11; app 90/build 0; Tauri 5; Windows workspace `RUN_EXIT_0` at `f22cb70`.
- Residuals: full settings transfer remains unimplemented; the desktop UI has one selected installation and no switcher (wire/CLI can address others); no CLI supervisor; native ignored rows and real-game/package rows not rerun.


## Focused re-review accepted (2026-11-24)

A read-only reviewer verified the six blockers from the code and accepted the remediation. Its shell was denied, so it ran nothing; the controller closed that gap by re-running the Linux workspace, CLI, app, Tauri, fmt and the Windows native `private_windows` lane (10/10 in 21.52 s) at the final code (`f22cb70`, docs-only commits after).

Non-blocking residuals kept: the Windows `linked/` capture namespace is dormant on the product route (winners are excluded from the copy), the hardlink step pre-image is a linked name rather than a snapshot (a later in-place edit refuses rather than restores old bytes; no corruption), live binding hashes each winner three times, and no pruning of accumulated step links exists. None has an ordinary-use failure path.

Docs aligned after the review: the connector brief now names the embedded digests and restricted load (not `SHA256SUMS`/`LoadLibraryW`), and the contract distinguishes `TargetUnavailable` (root mismatch) from `StalePlan` (revision/source mismatch).
