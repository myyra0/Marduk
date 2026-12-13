# Desktop archive audit — 2026-12-10

## Confirmed at baseline

- `app/src-tauri/src/commands.rs` filters the native picker to ZIP. `app/src/data/transportSession.ts::importArchive` goes directly from prepare to apply. The ModTable drag handlers only reorder existing entries; no native drop is routed into archive selection.
- `app/src/data/{transportApi,transportSession}.ts` produce `archives: []`. The desktop `setArchiveEnabled` rejects as unsupported. `crates/workspace/src/file_index.rs::file_index` supplies no packed sources. The BSA/BA2 per-file preview has a reader; the Archives list need not use it.
- `crates/workspace/src/content_edits.rs` implements checked ESL flag edits and profile groundcover classification. Neither is registered in the desktop transport. Ordinary plugin enable/order is a separate, wired operation.

## Reference behavior

MO2 `src/modlistviewactions.cpp:87–106` builds the picker filter from supported extensions. `src/modlistdropinfo.cpp:5–35`, `src/modlist.cpp:1150–1164` and `src/modlistview.cpp:837–852` recognize one external local archive, derive a priority from the drop and pass it to the installer. `src/mainwindow.cpp:1922–2007` lists resolved BSA/BA2 names with owning origin; the checkboxes are read-only and reflect core/active-plugin rules. Its plugin list reports the ESL flag; the inspected UI does not offer flag mutation.

MO2 delegates decoding: `src/CMakeLists.txt:7–19,39–44,70–75` links `mo2-archive`, `mo2-bsatk` and `mo2-libbsarch`, and installs the 7-Zip DLL. `src/organizercore.cpp:1112–1122` uses `libbsarch` for packed-file preview. Adapt its picker, priority placement, and archive list behavior. Importing those dependencies and Windows integration into Marduk would add packaging and binding work to code that already uses decoder libraries.

Legacy’s `src/gui_qt/app.py:16584–16611,18605–18617` routes user-provided drops to the common installer, supports independent files and preserves their source and priority. `src/gui_qt/plugins/menu.py:266–314,344–421` provides batch ESL eligibility and groundcover actions. Adopt those actions with Marduk’s checked write flow. No reference code was transplanted.

## What to simplify

- Delete the demo-only archive toggle when the real tab lands. List package name, origin and activation from resolved files and game configuration. Reading every BSA/BA2 to populate that list would add I/O and make a basic inventory fail on irrelevant member-format limitations.
- ZIP, 7z and TAR already use `zip`, `sevenz-rust2` and `tar` plus compression crates. Marduk checks paths, collisions, resource budgets, stream completion and exact entry identity. Remove the ZIP entry-vector copy and consolidate the TAR admission branches without touching those checks.
- [`ba2` 3.0.1](https://docs.rs/ba2/3.0.1/ba2/) is 0BSD, but a direct swap fails the record-identity gate. The [FO4 reader](https://github.com/Ryan-rsm-McKenzie/bsa-rs/blob/33aa70cc7b1c7176bf393430af4adb1319faa843/src/fo4/archive.rs#L388-L397) and [TES4 reader](https://github.com/Ryan-rsm-McKenzie/bsa-rs/blob/33aa70cc7b1c7176bf393430af4adb1319faa843/src/tes4/archive.rs#L704-L752) ignore `insert`'s replaced value. The [map keys compare by on-disk hash](https://github.com/Ryan-rsm-McKenzie/bsa-rs/blob/33aa70cc7b1c7176bf393430af4adb1319faa843/src/derive.rs#L262-L328), so the caller cannot inspect both records after the reader collapses them. A second metadata parser would undo the simplification. Revisit a reader that preserves raw records and can pass the frozen BSA/BA2 witnesses, independent game specimens, resource bounds, corrupt extents and DDS output checks. This is a published-source review, not a crate runtime test.
- [D-12](../backlog-deferred.md) remains open. The crates.io index lists `rars` 0.13.3 (2026-12-07). [Its tagged RAR5 source](https://github.com/bitplane/rars/blob/v0.13.3/crates/rars/src/rar50.rs#L2093-L2218) still returns success after folding the extra-area completeness bit into private rewrite metadata. This source check does not qualify the release under [ADR 0015](../adr/0015-rar-reader.md). No 0.13.3 runtime matrix was run.

## Baseline runs

- Linux: `cargo test --locked -p marduk-archive --test m2_archive -p marduk-workspace --test m3_archive_inventory --test m3_content_edits` — 21 passed.
- Desktop: `npm test -- src/data/transportApi.test.ts src/desktop/DesktopApp.capabilities.test.tsx` from `app/` — 52 passed. These tests include acceptance of the existing archive tab and unsupported-toggle stub.
- Plan review baseline: `cargo test --locked -p marduk-archive -p marduk-workspace --test admission --test local_extents --test m2_archive --test installer_formats --test game_archives --test m2_install` — 77 passed. `cargo test --locked -p marduk-workspace --test preview_limits` — 31 passed.
- Installed native picker, drop, and Windows: not run. Context7 did not provide the candidate crate docs; the crate manifest, published docs and tag were checked directly.

## Implementation verification

- Linux Rust workspace: 1,662 passed, 102 ignored. New cases cover stable-ID drop placement, interrupted publication, stale ESL review after a profile round trip, archive ownership, plugin-driven activation and OpenMW fallback changes across profiles. The OpenMW archive view tests use a synthetic config and verify it stays untouched.
- The seven archive, install and preview regression suites passed all 108 cases after the cleanup, matching the baseline.
- Linux Tauri command suite: 36 passed. The archive witnesses exercise Rust path selection, supported-format review, RAR refusal and the Linux drop coordinate conversion at 2× scaling.
- Desktop renderer: 669 tests passed and the production frontend build succeeded. Desktop tests cover explicit picker review, drop placement and filtering, unreadable and malformed batch items, cancellation, read-only archive rows, ESL review and groundcover scope. Playwright opened the demo Archives tab and found five labeled rows and zero checkboxes. The demo browser logged a missing favicon.
- Actual OS picker/drop gestures and packaged smoke: not run. `tauri-driver` and `WebKitWebDriver` are absent on this host; the Windows VM remained off. The locked Tauri window-content event, label-targeted delivery, and Wry coordinate handling were checked from source.
- `cargo fmt --all -- --check` also fails on the baseline checkout. Formatting-only changes outside the packet were removed.
- The insert-before target extends the initial import table schema. The placement tests use a catalog created by this build. No migration for an earlier unreleased catalog is included.
