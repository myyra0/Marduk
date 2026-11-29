# OpenMW Desktop Exposure Implementation Plan

> **For agentic workers:** Use `subagent-driven-development` for this packet. The Rust and Vitest oracles are frozen; do not edit them without a separate ruling.

**Goal:** Register, bind, project, and launch OpenMW from Settings without passing renderer-selected paths to Rust.

**Architecture:** The renderer uses `WorkspaceApi` → `WorkspaceTransport` → local-main Tauri commands → the existing typed `Workspace` methods. Keep native paths and opaque Workspace previews in Rust. No new `Request` ops: these operations have no CLI caller in this packet; adding JSON dispatch or adapting the generic deploy/launch routes would create a second path or change the accepted behavior. Existing `Request::Setup` and its Skyrim picker remain unchanged; the trusted OpenMW registration wrapper calls the same `Workspace::setup` with a purpose-scoped handle bound to `morrowind_openmw`.

**Spec:** [`m3-openmw-config.md`](../../contracts/m3-openmw-config.md) owns backend behavior. This packet freezes the desktop adapter only.

## Rust command boundary

- [ ] Implement the three picker completions in `app/src-tauri/src/commands.rs`, shared with the frozen `openmw_commands_tests.rs`. `pick_openmw_installation` uses the native folder picker and binds the OpenMW layout at pick time. `pick_openmw_config` and `pick_openmw_program` use existing-file native pickers (not save dialogs) and retain absolute native `PathBuf`s. Reuse the existing selection store (`crates/workspace/src/selection.rs`) with separate purposes. Return only basename labels and one-use decimal selection IDs, or `null` on cancellation. Workspace setup must revalidate the root pair and reject a handle from another picker; ordinary setup must reject OpenMW registration handles. Do not make a renderer game key or path authoritative.
- [ ] Under the existing workspace mutex, expose path-free state for the currently selected OpenMW installation, its catalog-selected profile (not the deployed profile), and the recorded config. Registration selects the installation via setup; selection of existing installations uses the existing workspace UI. Do not infer a config path or offer fallback to a different installation. `configLabel` describes an association, not a runtime availability claim.
- [ ] Bind preview consumes only an OpenMW config selection and calls `Workspace::openmw_config_bind_preview`; use the reviewed token length via a read-only accessor on `OpenMwConfigBindPreview`, not separate filesystem metadata. Bind apply consumes the exact preview via `Workspace::openmw_config_bind_apply`. No config bytes are changed by either bind command.
- [ ] Project preview calls `Workspace::openmw_config_project_bound_preview` with the explicit selected installation/profile IDs and `fallback_archives: None`; apply calls `Workspace::openmw_config_project_apply` with that opaque review. Return managed counts from review, not data paths, plugin names, or the retained path. Preserve typed refusals. If publication is uncertain, send `Io` and distinguish “could not confirm write; a backup was retained next to openmw.cfg; check before retrying” via path-free text. No automatic retry or rollback.
- [ ] Launch preview consumes only an OpenMW program selection and calls `Workspace::openmw_launch_preview`. Projecting config is not part of Play. Apply calls `Workspace::openmw_launch_apply` with that exact preview; the PID is a spawn result, not engine readiness. Normally return literal UTF-8 argv entries and cwd. If any native string is not UTF-8, encode all fields losslessly: lower-case hex of Unix bytes (`unixHex`) or fixed-width four-digit lower-case hex per Windows UTF-16 code unit (`windowsUtf16Hex`). No lossy substitutions or reparsing any review display back into a launch request.
- [ ] Store the opaque reviews by purpose and one-use ID, under the same lock as preview/apply. Bound storage; replacing an unconsumed review of the same kind is enough for Settings. Bad/noncanonical IDs are `InvalidRequest`; unknown, wrong-kind, consumed or out-of-scope review IDs are `StalePlan`. A wrong-kind apply must not consume the legitimate review. Consume a matched review before backend apply even if the backend refuses. Bind, project and launch target the selected installation; recheck the scope during apply. The backend handles profile/config/executable drift through the existing previews. The UI must not rely on “Cancel” removing Rust authorization: it discards the displayed handle and sends no apply. Native picker state and reviews are process-local.
- [ ] Run `cargo test --manifest-path app/src-tauri/Cargo.toml --locked` and `cargo test -p marduk-workspace --locked --test m3_openmw_route`. The new witnesses check real catalog/config changes and the Linux fake's actual argv, cwd and pid. The only injected native input is a real Rust `PathBuf` at the shared picker-completion boundary.

### IPC

| Command | Renderer arguments | Success result |
|---|---|---|
| `pick_openmw_installation`, `pick_openmw_config`, `pick_openmw_program` | none | `{selectionId,label}` or `null` |
| `openmw_status` | none | `{installationId,profileId,configLabel}`; all `null` when no OpenMW installation is selected |
| `openmw_register` | `{selectionId}` | `null` |
| `openmw_bind_preview` | `{installationId,selectionId}` | `{planId,label,bytes}` |
| `openmw_bind_apply` | `{planId}` | `null` |
| `openmw_project_preview` | `{installationId,profileId}` | `{planId,counts}` |
| `openmw_project_apply` | `{planId}` | `{data,content,groundcover,fallbackArchives}` |
| `openmw_launch_preview` | `{installationId,selectionId}` | `{planId,argv,cwd,encoding}` |
| `openmw_launch_apply` | `{planId}` | `{pid}` |

## Settings and typed transport

- [ ] In `app/src/transport/{client,wire}.ts`, use the existing typed `request`/envelope decoders, canonical ID checks, and range checks for counts, byte size and PID. Send the exact IPC payloads above. In `app/src/data/{api,transportApi}.ts`, preserve typed `WorkspaceRequestError`; after registration reload the authoritative workspace for `WorkspaceProvider`. Do not route this through onboarding or the generic transport launch session.
- [ ] In `SettingsDialog.tsx`, use the `openmw` Settings tab and an `OpenMW` fieldset, following Support's local review/status pattern. The browser demo has no native methods and must not fabricate a successful pick, write or launch. Show `No OpenMW installation selected.`, `No openmw.cfg bound.`, or `Bound config: openmw.cfg` as appropriate. On entry and installation change, read `openmw_status`; refresh after registration and binding without duplicating the status request.
- [ ] Use exact button names `Add Morrowind (OpenMW)`, `Choose openmw.cfg`, `Write profile config`, `Choose OpenMW program`, `Play`. Registration pick leads to review; choosing config picks then previews; writing previews the selected profile; choosing program only picks; Play consumes that program pick to preview. Only `Apply` submits a write or launch. `Cancel` clears the review with no operation. Clear stale reviews/handles when scope changes, the section closes, or a new action replaces them. Program selection is consumed on launch preview, so another Play requires another pick.
- [ ] Use named regions `OpenMW registration review`, `OpenMW config binding review`, `OpenMW profile config review`, `OpenMW launch review`. Expose launch `Arguments` as a named list with one item per argument and show `Working directory: …` separately. No editable paths or remote route. Distinguish encoded launch strings from UTF-8 display.
- [ ] Disable competing actions while a picker, preview or apply is pending. Without a selected OpenMW installation only Add is enabled. Profile writes require a binding and selected profile; Play needs a binding and a program pick, not a selected profile. An Apply refusal clears the review, shows an alert with the typed code and a path-free remedy, and leaves a fresh review available when its prerequisites still hold.
- [ ] Run `cd app && npx tsc --noEmit && npm test -- --run src/desktop/dialogs/SettingsDialog.test.tsx src/security.test.ts src/desktop/dialogs/SettingsOpenMw.test.tsx`. The named `SettingsDialog.test.tsx` is absent at the parent; separately run the three existing `SettingsSupport*.test.tsx` files. Keep those suites unchanged. Verify Settings in a browser and native file/folder dialogs in the desktop shell; do not claim native results from jsdom.

## Review focus and residuals

- Command tests cover purpose confusion, direct renderer paths, a replaced installation data directory, stale or consumed reviews, exact profile bytes and preservation, and launch arguments including native non-UTF-8. Vitest covers ordered payloads, picker/review cancellation, disabled/busy state, and typed refusal without a second apply.
- First-run OpenMW onboarding is separate. The current custom flow takes a display name/path form and does not provide a native picker in that branch; redesigning the flow would exceed this slice. Settings is reachable in the initial empty workspace.
- No discovery, automatic config/program resolution, new CLI ops, stop/exit tracking, or journal/Restore integration. Windows and real-engine native results remain unrecorded.
