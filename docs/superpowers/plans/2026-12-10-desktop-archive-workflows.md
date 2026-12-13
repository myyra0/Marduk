# Desktop archive workflows implementation plan

> **Execution:** Continue inline at the owner’s request. Steps use `- [ ]` syntax.

**Status:** Implemented inline in `fix/desktop-archive-workflows`. Automated and browser verification is recorded in the [audit](../../research/2026-12-10-desktop-archive-audit.md#implementation-verification). Native picker/drop gestures and Windows runs remain open.

**Goal:** Install all supported local archive formats from the picker or by dropping them on the mod list. Show where the selected profile’s game archives come from, wire the missing plugin actions, and remove duplicate archive code.

**Architecture:** Follow MO2 for the picker, drop placement and read-only Archives tab; retain multiple-file drop and plugin actions from the parity baseline. Reuse Marduk’s import, file-resolution, plugin and config code. The Archives tab shows packages without reading their contents. The current readers remain in place; the [audit](../../research/2026-12-10-desktop-archive-audit.md#what-to-simplify) explains why copying MO2’s decoder stack or swapping in `ba2` would not simplify this change.

**Tech stack:** Rust workspace and Tauri 2, generated TypeScript transport, React desktop.

**Spec:** [Desktop archive workflows](../specs/2026-12-10-desktop-archive-workflows-design.md).

## Global constraints

- Keep the [local archive](../../contracts/m2-local-archives.md), [client](../../contracts/m1-clients.md) and [RAR](../../adr/0015-rar-reader.md) contracts. Use existing dependencies. New desktop commands take IDs, reviewed scopes or plan IDs; native selection is the only path input. Regenerate the wire schema and bindings per the client contract.
- Keep existing frozen tests and fixtures as oracles. Record adapted behavior and native outcomes in `docs/research/`; Linux and Windows are separate evidence rows.
- One session owns the shared wire, command and detail-panel code. The publication and scope tests run before the author’s final review.

## Review focus

- Mixed drop with a broken middle item: review the next valid item independently, retain the successful item and original files, and release unused selections on cancel or scope change.
- Profile or mod-list changes after review: refuse stale import placement and stale plugin mutation before publication; no reorder after import.
- Higher-priority archive masks a same-name base archive: show one winner; refresh after switching profile, enabling a mod or changing applicable plugins, and do not relabel deployed app-owned bytes as base files.
- Archive activation is ambiguous: show Unknown with a reason. Never infer “loaded” from package presence, an unsupported title rule, or a stale config.
- An ESL target is shared or changed: report the typed skip or refusal; never apply a batch item that preview did not approve.

## Tasks

### Task 1: One checked archive install flow for picker and native drop

**Files:** `app/src-tauri/src/{lib,commands}.rs`, `app/src-tauri/{build.rs,capabilities/main.json}`, `app/src/{transport/client.ts,data/transportSession.ts,data/transportApi.ts,desktop/DesktopApp.tsx,desktop/ModTable.tsx,desktop/dialogs/AddModDialog.tsx}`; `crates/core/src/import.rs`, `crates/storage/src/library.rs` and the import record schema, `crates/workspace/src/{lib,installations,wire,requests}.rs`.

- [ ] Freeze `local_archive_drop_shares_picker_review` in the native command tests and `desktop_reviews_picked_and_dropped_archives` in `DesktopApp.test.tsx`. Check supported extensions (including multi-part TAR), disguised supported content, RAR refusal, and case-insensitive names. Before Apply, assert no published mod. On Skip, assert discard and advance; on Cancel, discard the current import and remaining batch. Mixed drop: valid ZIP, corrupt file, valid 7z; check two independent reviews and only explicitly applied mods. Assert app-defined IPC accepts and returns no source paths. Run new cases and see failures with the current picker and transport.
- [ ] Freeze `import_places_new_member_at_reviewed_anchor` in a new workspace integration test. Insert before a member and a separator; a later batch item at the same anchor follows the earlier item. Cover stale revision, missing anchor, selection switch, replay, and an interrupted publication, with prior order and bytes checked. Run against the existing append path and see the placement test fail.
- [ ] Rename the active desktop picker command to `pick_archive`; one extension list for its native filter, plus an all-files option for misnamed inputs. Use a platform drop event on the main window and the same archive selection broker. Use native coordinates to accept only a drop on the mod list and choose its insertion point. Keep one bounded Rust-owned batch at a time; issue one `SelectionDto` at a time with a display name, clear the rest on cancel or scope change, and keep internal reorder distinct. Verify the locked Tauri event and capability exposure; consume native paths in Rust, and forward only the position and an opaque batch ID through app-defined IPC.
- [ ] Add optional `beforeMemberId` to the append wire target, mapping it to a plain-import insertion target bound to that exact member or separator ID. Store insert-before using the existing `imports.target`, `display_name` and `member_id` columns in `crates/storage/migrations/0001_library.sql`; use the existing publication write to place the row. Resolve the anchor against the checked mod-list before moving bytes. Preserve ordinary Append, Replace and Reinstall; reject placement in installer draft operations. In Desktop, use the next natural-order row as anchor, append at the end or when the visible order is filtered, and show the placement in review. Picker and drop use the same prepare/apply/discard flow; reuse the existing proof screen’s review fields and keep its picker caller building.
- [ ] Run `cargo test --locked -p marduk-workspace --test m2_install --test m2_profiles --test wire_schema --test wire_bindings`, plus the new workspace test, Tauri command tests, desktop transport and desktop app tests. Check the shipped main entry on Linux and Windows with native picker/drop, internal reorder, cancel and a mixed batch. Record native and synthetic results separately and commit assigned changes after review.

### Task 2: Read-only Archives tab

**Files:** `crates/workspace/src/{file_index,settings,config_deploy,lib,wire,requests}.rs`, `crates/games/src/features/{bethesda.rs,openmw/mod.rs}` where a title rule is needed; desktop command registration, transport and `app/src/desktop/DetailPanel.tsx`; archive fields in `app/src/data/{model,api,demoApi,transportApi,transportSession}.ts`.

- [ ] Freeze `archive_view_reports_winning_owner_and_derived_state` in `crates/workspace/tests/desktop_archive_view.rs` and `archives_tab_shows_current_read_only_rows` in the desktop capability suite. Test base Data, a mod winner and lower-priority same-name source, plugin toggle, profile switch, OpenMW fallback, and a title with no archive support. Use a package with no parseable members to show the list is not coupled to a decoder. Assert empty, unavailable and unknown states render distinctly and that no toggle command is reachable. Run new cases and see failures against the empty transport projection.
- [ ] Provide `archive_view(installation_id, profile_id) -> ArchiveView` with profile scope and `{name, owner, state, reason}` rows; state is `active`, `inactive` or `unknown`. Reuse resolved root-level Data winners and validated base Data; respect the title’s case and format rule. Associate a plugin under the applicable game rule and use the selected profile’s state. On OpenMW share the existing config projection’s effective fallback names; do not rely on the last live deployment. If a title’s activation rule is not established, report Unknown and leave activation untouched. Do not add packed-file discovery to the file index for this list.
- [ ] Load on opening Archives and refresh on workspace/profile generation change. Drop stale replies. Delete `setArchiveEnabled` and its demo-only mutation, and render status as read-only text. Keep the tab gated to the existing archive-capable titles. Leave existing per-file BSA/BA2 preview available.
- [ ] Run the new archive-view integration test, `cargo test --locked -p marduk-workspace --test m3_archive_inventory --test m3_openmw_project --test wire_schema --test wire_bindings`, and the desktop capability and transport tests. Verify an installed Bethesda profile and OpenMW profile where available; record absent specimens as not run. Commit assigned changes after review.

### Task 3: Checked content actions under Plugins

**Files:** `crates/workspace/src/{content_edits,file_index,lib,requests,wire}.rs`; desktop command registration, permissions and transport; `app/src/desktop/DetailPanel.tsx` and targeted desktop tests.

- [ ] Freeze `desktop_reviews_light_flag_batch_before_apply` and `desktop_groundcover_is_profile_scoped` in the desktop app suite, plus command tests for stale selection and foreign target refusal. Assert that one eligible row and one shared row return their exact dispositions, Apply carries just `{installationId, planId}`, no Apply occurs for cancel or all-skipped, and a profile switch invalidates the dialog. For groundcover, assert inherited versus explicitly empty state, a stale token refusal, and separate `content=` and `groundcover=` after projection. Run the cases against the current desktop surface and see failures.
- [ ] Expose the existing ESL preview/apply against the current `FileIndexScope`. Desktop preview takes selected plugin names and the desired light state, not paths, digests or raw flag bits. In Rust resolve exact loose winners and derive their digests for the existing checked review; reuse the bytes read by that review rather than hashing a second independent read. Preserve existing digest-bound callers and the typed skips. Under Plugins expose **Mark as Light (ESL)** and **Remove ESL flag** only for the existing supported title policies and show batch outcomes before Apply.
- [ ] Expose scoped `groundcover_view` and `groundcover_edit` under Plugins for the supported content-list route. Use the existing `at` token and selected-profile check, show inherited versus explicit selection, and refresh the profile view after editing. Let the existing config projection own changes to `openmw.cfg`.
- [ ] Run `cargo test --locked -p marduk-workspace --test m3_content_edits --test m3_openmw_project --test wire_schema --test wire_bindings`, Tauri command tests and targeted desktop tests. Commit assigned changes after review.

### Task 4: Remove duplicate ZIP and TAR work

**Files:** `crates/archive/src/lib.rs`. Independent of the desktop work. No public interface or dependency changes.

- [x] Run `cargo test --locked -p marduk-archive -p marduk-workspace --test admission --test local_extents --test m2_archive --test installer_formats --test game_archives --test m2_install --test preview_limits` before the refactor. Keep the current test fixtures and expected outcomes.
- [x] Have `AdmittedArchive::entries()` borrow the ZIP list from `AdmittedZip`. Store metadata for TAR and 7z with their enum variants so ZIP cannot own a second list. Select and verify the TAR kind, then call `TarState::admit` once for plain and compressed TAR. Preserve content detection, refusal order, limits and stream checks; add no common reader trait.
- [x] Run the same suites again. Review the diff for deletion of the metadata copy and duplicate admission branches. All 108 cases passed before and after.

### Integration gate

- [ ] Run `cargo fmt --all -- --check`, `cargo test --workspace --locked`, the desktop `npm test` and `npm run build`, Tauri tests and packaged smoke on both platforms where available. Independently review the branch and compare the tested behavior with the [parity inventory](../../inventory.md). Record platform/format evidence and any deferred cases; report RAR separately.
