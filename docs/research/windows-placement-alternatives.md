# Windows placement alternatives

**Scope:** source and vendor-document inspection, 2026-11-24. No build, install, game launch or game-folder test was run. Pins: MO2 `4ba22f0`, USVFS `57f1ea5`, Marduk `480bac3`; Windows facts from the linked Microsoft and WinFsp documentation.

## What "hardlink alternative" has to mean

There are two different questions, and mixing them produces the wrong answer:

| Requirement | Competes with |
|---|---|
| Put real files in the game folder, visible to every program, using no extra disk | Hardlink |
| Show mods at the game's real path to the game only, while the folder stays clean | USVFS |

ProjFS, Cloud Files and WinFsp answer the second and worse than USVFS does. Only block cloning is a true near-zero-copy alternative to a hardlink. Answer each question separately.

## Mechanisms

| Mechanism | Cost in extra disk | What must keep running | Where mods appear | Install / licence |
|---|---|---|---|---|
| NTFS hardlink (`CreateHardLinkW`) | None; same file, second name | Nothing | Real game folder, visible to everything | Built into NTFS; no admin; files only, same volume |
| ReFS block clone (`FSCTL_DUPLICATE_EXTENTS_TO_FILE`) | None until a file is written, then per cluster copied | Nothing | Real game folder, visible to everything | ReFS only, same volume; Windows Server 2016+ / Windows 11 ReFS volumes; Game/Dev Drive setups are the practical case |
| USVFS | None | Marduk's process, for the game's lifetime | Game's real path, only the launched game sees mods | In-process hooking; GPLv3 runtime shipped with the app |
| ProjFS | None up front; fetched files are cached on disk | A file-provider process | One folder, visible to everything | Optional Windows feature `Client-ProjFS`, enabled by admin PowerShell |
| Cloud Files API (`cFAPI`) | None up front; hydrated files are real | A sync engine plus registered sync root | One folder, visible to everything; placeholders hidden from most apps | Desktop apps only; sync-root registration through the shell |
| WinFsp | None up front | A user-mode filesystem process and its kernel driver | A new drive or mount point | Separate kernel driver install; GPLv3 with a FLOSS exception |
| Symbolic link / junction | None | Nothing | Real game folder | May need Developer Mode or elevation; junction is directories only, so no merged per-file view |

Sources: [hard links and junctions](https://learn.microsoft.com/en-us/windows/win32/fileio/hard-links-and-junctions), [block cloning](https://learn.microsoft.com/en-us/windows/win32/fileio/block-cloning), [block cloning on ReFS](https://learn.microsoft.com/en-us/windows-server/storage/refs/block-cloning), [ProjFS](https://learn.microsoft.com/en-us/windows/win32/projfs/projected-file-system), [enabling ProjFS](https://learn.microsoft.com/en-us/windows/win32/projfs/enabling-windows-projected-file-system), [cloud sync engines](https://learn.microsoft.com/en-us/windows/win32/cfapi/build-a-cloud-file-sync-engine), [WinFsp](https://github.com/winfsp/winfsp).

## Findings that decide it

- **ProjFS is not a hardlink alternative.** It is a folder projection, and the vendor describes it for high-speed backing stores, not for overlaying an existing game install. It becomes a virtual-folder route with the same trade as USVFS plus an optional-feature dependency; it does not give zero-extra-byte physical placement.
- **Block cloning is the real alternative, but only on ReFS.** It requires source and destination on the same ReFS volume, cluster-aligned offsets, and less than 4 GB per operation, and it copies whole clusters on the first write. Most players keep games and mods on NTFS, where block cloning does not exist. Against hardlinks it saves nothing there.
- **Everything else needs a helper or a driver.** ProjFS, Cloud Files, WinFsp and USVFS all add a process or driver that must be present while the game runs. Hardlinks and block clones have no such dependency.
- **MO2 dropped physical deployment.** At the pinned revision, `git grep -niE 'hardlink|ideployer|deployment method|CreateHardLink'` over the tree returns no implementation; the only deployment path is USVFS mapping in `src/organizercore.cpp` and `src/usvfsconnector.cpp`. The peer project's answer on Windows was virtual-only, not "hardlink plus VFS".
- **USVFS remains the only route that satisfies both "real path" and "clean folder"** for an ordinary game. Its cost is the hook, not the filesystem.

## Verdict for Marduk

1. **Do not add ProjFS.** It does not replace USVFS for the private view and does not replace hardlinks for physical placement. It would add a third mode that solves neither requirement.
2. **If Windows physical deployment returns, use `CreateHardLinkW`.** It is the best option for "real files, no extra disk, works with Steam outside Marduk". Block cloning is not worth implementing: it is ReFS-only, same-volume, and the benefit over a hardlink is nil for a game folder.
3. **Keep USVFS for the private view.** No native Windows facility is a like-for-like replacement at the pinned evidence level.
4. **Reuse the legacy staging rule, not the legacy link rule.** Windows hardlinks must still be published from Marduk-owned staging, not from the mod library, so a game edit cannot corrupt the mod. That is the cost documented in the Linux plan and it applies here unchanged.

## Should we add more backends later?

Not as a menu. Each backend is a licence, packaging, test and support contract, and a new antivirus and anti-cheat surface; a user-facing choice multiplies configurations that bug reports cannot be grouped by. The peer projects converged the same way: MO2 keeps one Windows route and dropped the rest; the reference Linux tree keeps one working backend and treats overlay/FUSE as diagnostics.

Add a challenger only when a specific game, launcher or packaging route fails on the default and the challenger is measured on that route. Ship it as an explicit experimental option with its own evidence row, never as a silent fallback. "Let users test stability" is acceptable only in that form; exposing untested backends to everyone buys unactionable reports.
