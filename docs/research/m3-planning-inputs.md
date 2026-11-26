# M3 planning inputs (2026-11-26)

Read-only source observations, not product or native runtime qualification.

| Input | Pin | Useful observations |
|---|---|---|
| Marduk | `51be00758e6da7b129cf970bf0b3d278b46f5334` | [M2 limitations](../m2/limitations.md) and [recorded native evidence](m2-native-results.md). `Workspace::dispatch` integration and wire, `Catalog::prepare_import_mapped`, `NativeStage::stage_mapped`, `resolve_files`, `discover_proton_route` and `windows_usvfs::observe` are the starting seams. Do not treat dirty planning files as a product revision. |
| Legacy (`$LEGACY_PATH`) | `08fe1a481747d64278d75a0e1bb36449d158f584` | `src/Utils/launchers/steam.py:1478–1594` resolves named tools and refuses arbitrary alternates, but hardcodes Valve aliases. `src/Utils/profiles/groups.py:151–225,286–388` separates ordered group membership and entry owner. `src/Utils/fomod/{parser.py,session.py}`, `src/Utils/mods/bain.py:195–265`, `src/Utils/filegraph/archives.py`, and `native/*/src/incremental_graph.rs` inform installer and filegraph contracts. Read pins using `git show`/`git grep HEAD`; the working tree lacks `LICENSE` but `HEAD:LICENSE` exists. |
| MO2 (`/home/parth/.cache/modorganizer/`) | `4ba22f0d8b6f9e08e44008b8395cd774551b4ebe` | `src/profile.cpp:684–718` treats priority separately from index; `src/directoryrefresher.cpp:207–301,390–455` supplies archive ordering separately from loose candidates; `src/organizercore.cpp:1690–1815` supplies scoped mappings; `src/usvfsconnector.cpp:196–240` processes mappings and refuses mapping failure. Windows behavioral/connector comparator, not a second parity denominator. |

Both reference pins contain GPLv3 license text. That is not a blanket clearance of copied files or bundled artifacts; inspect the file/dependency terms and record the selection in the owning report.

## Steam-supplied Proton lookup (D-16)

Read the current user's local Steam cache **without modifying Steam**. The observed `appcache/appinfo.vdf` is version 41 (`29 44 56 07`, universe `1`), 3,394,689 bytes, with its string table at `0x330670`. Independent read-only field inspection found `appinfo/extended/compat_tools/proton_experimental/appid` = unsigned `1493710` in app record `891390`, with `from_oslist=windows`, `to_oslist=linux`. The corresponding tool record's `config/installdir` was `Proton - Experimental`. Use the installed app manifest as the path authority, not the display name or a hardcoded Proton alias table.

[SteamDB format notes](https://github.com/SteamDatabase/SteamAppInfo#appinfovdf) document v41's offset/string table and v42's local shards; [SteamKit KeyValue reader](https://github.com/SteamRE/SteamKit/blob/master/SteamKit2/SteamKit2/Types/KeyValue.cs) is a structural comparator for binary KeyValues. No cache or access tokens are test fixtures; construct inert synthetic buffers. No v42 cache, real launch, new native behavior, RAR decoder qualification or packaging run was observed during planning.

## Group materialization

Legacy `src/Utils/profiles/groups.py:567–706` merges cross-member identity with OR-enabled state and assigns an owning slot, while preserving same-profile duplicates. Provider-backed version matching is a distinct input, not local identity. `:782–831,1622–1634` seed plugin order once; `:1443–1498,1610–1619` select/copy group-owned settings and runtime files and retain prior adoption. M3 uses registered identities instead of guessing equality from folder names; see [P02](../superpowers/plans/m3/local-library.md#p02--profile-groups-and-shared-references-three-writer-tasks).

## Narrow baseline checks during planning

Linux, product code at the M2 pin above, no product edits: `cargo test --locked --offline -p marduk-platform --test proton_discovery` (8 passed); `cargo test --locked --offline -p marduk-workspace --test client_modes --test private_linux --test private_windows` (7 mode + 17 Linux passed, 6 Linux ignored, 0 Windows tests on Linux); `npm test -- src/transport/modes.test.ts` from `app/` (6 passed). No native Windows run, installed game run, or new M3 product check. Execution Task 0 still runs its own baseline on the execution checkout.
