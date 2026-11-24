# M2 desktop essentials design

**Status:** Approved direction. This supersedes older M2 scope and fixtures. See the [implementation plan](../plans/2026-11-23-m2-desktop-essentials.md) for handoff gates.

## Release outcome

On Linux/Btrfs and Windows/native NTFS, a user can register and switch between Skyrim Special Edition installs, manage independent profiles in readable files, install and edit mods, Deploy, start the actual deployed game through Steam, then Restore. Verify that Steam can also start the deployed game with Marduk closed. Use the existing single-client catalog gate and installation ownership marker. No background service, concurrent client, or multi-writer protocol.

Copy is temporary until links and private views replace it. M2 does not build delta redeploy, hardlinks, symlinks, VFS, link fallback, arbitrary destination rules, automatic Deploy, or Restore on Close. Restore and Deploy are separate actions. Defer ext4, Linux-mounted NTFS, Btrfs cross-subvolume qualification, and power-cut claims. Match the useful MO2 behavior for workflows M2 includes; keep omitted non-VFS workflows explicit in the later parity plan. M2 is not full parity.

## Approaches

- Keep SQLite as the profile authority and export editable-looking files. Rejected: users could edit a file the app does not actually use, or the app would have to reconcile two authorities.
- Use [editable profile files and mod folders](../../adr/0007-editable-profiles-and-mod-folders.md) with SQLite for bindings and recovery. Selected: the app reads the files users edit.
- Replace the whole store or bring in VFS first. Rejected for M2: editable profiles do not require rewriting the journal, and the release must prove direct Steam launch using the temporary copy route.

## Module boundaries

`games` owns Skyrim's layout, Steam app ID, plugin rules and named settings files. Persist a game key on installations; `workspace` resolves it through `games` registration instead of hardcoding Skyrim in every operation. `platform` resolves OS paths and observes processes; it takes the layout and route as inputs, without a Skyrim branch. `core` owns profile priority, file resolution and the operation protocol, not Bethesda formats or paths. `storage` owns profile documents and the journal; `archive` supplies checked entries; desktop and CLI call `workspace` rather than operating on the game directly.

This is one built-in handler, not a plugin framework. An extra title with the same operations should need a handler and registration. A title with a new kind of effect may extend the interface when that effect is required. Do not build a rule language, runtime loader, or general settings engine to prepare for it.

## Installations, profiles, and library

Discover Skyrim SE through installed Steam libraries, or Browse for an installation. Review before registering. A catalog may remember several verified installations and keep multiple installations deployed at once. Select one workspace at a time; switching changes selection only. Persist the selected installation and each installation's selected profile. Bind effects to installation ID and verified roots. A missing drive retains its registration, profiles, and recovery state. Browse supports loose assets if the settings route is unknown. No manual settings-folder picker or rebinding existing installations or staging roots in M2.

Each installation has a protected Default plus independent profiles. Capture an installation's starting INIs once, when its live settings binding is first verified and not owned by an existing deployment; use that baseline for Default and New. Copy clones the source profile's configuration and reuses its mod folder references. No verified settings binding means no starting INIs to copy and no settings deployment. Default cannot be removed or hidden; user lock and default protection are separate. Hide/show, lock/unlock, create, copy, rename and remove are retained. An active or pending deployment blocks deleting its referenced profile; Restore is a separate action. Keep stable IDs and registered locations in the catalog. A display-name edit never renames a managed directory.

One shared mod library with editable folders. **Open Mod Folder** and **Open Profile Folder** expose the actual files. Copying a profile shares mod folders; replacing or removing a membership changes only that profile. In-place payload edits affect any profile that uses the folder on its next Deploy. Read actual mod files for preview and stage the winners on Apply. If inputs changed, ask for a new preview. No revision history for manual edits, watcher, or automatic payload garbage collection.

Use a small documented file layout under each profile directory:

- `profile.toml`: display name and user-facing profile options.
- `modlist.toml`: ordered membership and separators, enabled state, labels, notes, URLs and mod properties. Early entries have lower file priority. Stable member IDs survive reorder and rename. Use named, validated fields; no editable filesystem paths in membership references.
- `loadorder.txt`: one plugin per line in profile order; `*` means enabled. This is the single profile authority for both plugin order and activation; no second mirrored profile `plugins.txt`.
- `Skyrim.ini`, `SkyrimPrefs.ini`, `SkyrimCustom.ini`: ordinary Skyrim files, not parsed into app preferences. Seed files that exist; do not synthesize empty settings or borrow from a currently deployed profile. See [copy deployment](#copy-deployment-and-skyrim-settings) for where to edit them.

Presentation preferences, including saved views, are separate from priority. Keep the draft modlist controls: grouping, lockable separators, notes, URLs, properties and applicable flags, sorting/filtering, saved views, empty mods, batch enable/remove and keyboard moves. Do not invent extra mod properties or richer conflict/Data views now. View changes do not rewrite priority. Batch changes bind reviewed membership IDs and apply together; independent archive installs report results individually.

Read the files on workspace open and Refresh. If a registered document is malformed or missing, show its path and error; do not recreate it over the user's state. App writes reject stale input. An import stages the new folder before a single checked update to `modlist.toml`. That update makes the install visible. No paired write to plugin settings: discover new plugins from the mod list and keep explicit settings in `loadorder.txt`. After an interrupted import, reopen the mod list; do not replay edits into it. No MO2-format or Wabbajack importer in M2.

M2 starts with a fresh catalog. No M1 conversion or compatibility layer. Leave old developer data alone. If a reused test installation has M1 deployment or recovery work, use M1 to finish recovery and Restore before testing M2.

## Archives

Keep M1 ZIP support. Add ordinary unencrypted single-volume 7z (solid/non-solid LZMA/LZMA2 and ordinary x86 filters) and plain, gzip, bzip2 and xz TAR. One installation flow and one path/publication boundary; maintained readers decode entries into current checked staging, not directly into the library or game. No command-line extractor dependency, format fallback after a reader fails, interactive installer, or matrix of uncommon variants. A pinned reader and two-OS list/stream/install witnesses decide what is advertised. RAR remains a tracked parity gap, not a new installer: current candidates either miss solid RAR4 or require a separate license decision. Picker and drop use the same review. Multiple archives are independent; cancel and failed replacement preserve the existing membership and bytes. Exact-source reinstall uses a matching recorded digest, not a filename match.

## Deployment modes, settings and Skyrim settings

**Superseded for mode selection (2026-11-24).** [ADR 0010](../../adr/0010-deployment-modes.md) and the [deployment backend design](2026-11-24-deployment-backends-design.md) replace selectable Copy with Linux Hardlink, Linux private view and Windows USVFS. The journal and [M1 recovery](../../contracts/m1-recovery.md) rules below still apply to the physical Linux Hardlink route. Settings behavior is unchanged and is carried by H01 for physical deployment and by V01/V02 for a managed private view.

Physical Linux Hardlink publishes assets into `Data` as hardlinks to the approved library file, directly from the shared mod folder as [ADR 0008](../../adr/0008-direct-mod-linking.md) now requires. A write through the deployed name changes the mod; vanilla pre-images and Restore retain their behavior. For a verified settings route, Deploy also installs Skyrim SE's `plugins.txt` and the profile INIs that exist to Skyrim's normal paths. Missing profile INIs cause no writes to those filenames. Use native Steam/Proton settings paths on Linux and Windows Known Folders on Windows. Journal the fixed destinations in one operation; add no generic root configuration. Create missing parent directories as needed and leave them on Restore. Reject a second full deployment if the same catalog already has an active or pending operation owning either settings directory. Do not silently switch that deployment to assets-only. No cross-catalog settings coordination.

Keep a Plugins list for basic enablement and ordering. Recognize top-level ESP/ESM/ESL, respect Skyrim's official entries and master order, and report missing prerequisites. New eligible plugins default on; explicit disables survive a mod toggle or replacement. Build the live `plugins.txt` from the profile and existing unrelated entries, preserving their relative order. Do not silently reorder unrelated entries to resolve an invalid order. Show the current live list on Refresh; no import, sync, or merge. On Restore, put back the original `plugins.txt`; if the live list changed, retain the displaced whole file through the existing recovery path and report its location. No separate merge screen, LOOT, or plugin patching.

Skyrim writes its INIs normally. **Open Skyrim Settings** opens the live folder for a deployed profile and the profile folder otherwise. On Restore, transfer the INIs this deployment installed back into that profile as whole files, then restore the pre-Deploy live files. If Skyrim removed one, transfer the absence for that file too. The live state wins for these files while deployed. No merge, second version, prompt, or sync. If the transfer fails, leave the live files in place and report it. Files the deployment did not touch are outside Restore.

## Play and Stop

A physical mode Play opens the Steam route for the selected installation where Steam points to that exact root; on the qualified Linux Hardlink route this includes direct launch with Marduk closed. A private mode Play launches the selected profile through the managed route and never deploys physically; outside that route the clean install stays visible. Otherwise explain that Steam is configured for another installation or its route is unverified. Play never deploys. Show which profile will run if selection differs.

Detect the running game on either launch path and recheck before changing game or settings files. Refuse writes to paths in use. While a Play request is pending in the open app, block those writes for up to 90 seconds. If no game was observed, report that and return to Play after a fresh check. A later Steam start can fall outside this check; do not claim synchronization with Steam. No persisted dispatch record, process supervisor, or attempt to attribute an external Steam launch to a UI click. For a private view, spawn is reserved before launch, an uncertain spawn is not replayed, and cleanup follows the observed child, not a timer. Test whether the route hands back a reliably owned game process. Show Stop only on a proven route with that handle; otherwise the user quits in Skyrim or Steam. No Stop by process name or whole prefix. Automatic observation, not Stop, is the release requirement.

## Verification, evidence and handoff

- Freeze workflow witnesses for editable-file refresh, failed replacement, two installs with shared or distinct live settings, interrupted Deploy/Restore, plugin order, INI transfer and Steam running/exit. Preserve the M1 backup-before-write and displaced-byte checks. No migration cut matrix or same-user race simulation.
- Check real destination paths and effect primitives early, using scratch files. For ordinary Windows `C:` settings and `D:` game layouts, qualify destination-local staging on the named volumes; no filesystem Cartesian product. An unproven layout stays unsupported. Timebox the optional Stop check; do not block Play on it.
- Implement and exercise functional behavior against the existing app shell. Do not open or use Figma in this planning session. Visual implementation must use the owner-supplied, approved Figma design; mark that step blocked until supplied. No invented final layout or polish as a substitute.
- Run real-game acceptance last, from installed Windows and Linux builds. Verify setup, import, profile edit, a visible loose asset, an enabled test plugin, profile INIs, Steam launch with and without Marduk, observed running/exit, and Restore. Verify Stop only if advertised. Record native configurations and process-cut results separately; an installed shell starting is not proof of real game playback.
- Before designing novel behavior, read the pinned upstream implementation. Use GitHub MCP or shallow clones under `/tmp/opencode`; record revision, path and what was reused. Reference code is not permission to copy or bundle it: verify compatibility before adapting code or adding dependencies. Prefer reuse that fits the contract; do not import MO2's VFS or a weaker file replacement mechanism into M2.

| Reference | Pin and starting point |
|---|---|
| MO2 | [`4ba22f0`](https://github.com/ModOrganizer2/modorganizer/tree/4ba22f0d8b6f9e08e44008b8395cd774551b4ebe): `src/profile.cpp` for ordinary profile files and local INI paths; `src/organizercore.cpp` for virtual mappings; `src/processrunner.cpp` for process handles and job observation, not Steam handoff on Proton. |
| MO2 Skyrim SE handler | [`af9b50b`](https://github.com/ModOrganizer2/modorganizer-game_skyrimSE/tree/af9b50be81a9f6e91e817b5bc7792e2ae9aec55c): `src/gameskyrimse.cpp` for Steam ID, settings path resolution and mapping, INI names and implicit entries. |
| MO2 Gamebryo handler | [`8b1f5fe`](https://github.com/ModOrganizer2/modorganizer-game_gamebryo/tree/8b1f5fed80f7d8399e32947e2d2dec6db609f6ad): `src/creation/creationgameplugins.cpp` for the asterisk file and order. |
| libloadorder | [`c9ea87f`](https://github.com/Ortham/libloadorder/tree/c9ea87f9ce22095a4bc593c89a7c4ea2eb5e72ad): `src/game_settings.rs` and `src/load_order/asterisk_based.rs`; study the pure rules. Do not call its direct file writer on live Skyrim settings around the journal. |
| Legacy | Local `$LEGACY_PATH`, `08fe1a481`: `src/Utils/processes/game.py` for Steam observation and the 90-second timeout; `src/Utils/mods/modlist.py` for editable list behavior; `src/Games/Bethesda/{bethesda_base,skyrim_se}.py` and `src/Utils/plugins/{__init__,sync}.py` for direct plugin-list deployment and order. Do not copy broad termination or delete-then-write. |
