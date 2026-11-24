# Deployment backend reuse: pinned sources

Source inspection only, 2026-11-24. No upstream test, native build, game run or artifact qualification was performed. Marduk inspected at `480bac3`; its current Copy path and recovery tests are the safety baseline, not candidates for wholesale removal.

## References and reuse cuts

| Reference | Pin | Local checkout |
|---|---|---|
| Legacy | `08fe1a481747d64278d75a0e1bb36449d158f584` | `$LEGACY_PATH`; read committed files with `git show <pin>:<path>` |
| MO2 | [`4ba22f0d8b6f9e08e44008b8395cd774551b4ebe`](https://github.com/ModOrganizer2/modorganizer/tree/4ba22f0d8b6f9e08e44008b8395cd774551b4ebe) | `/tmp/opencode/marduk-mo2.ERIo7Y/modorganizer` |
| USVFS | [`57f1ea5e6ad13f7435a7af184748e6c1312c5637`](https://github.com/ModOrganizer2/usvfs/tree/57f1ea5e6ad13f7435a7af184748e6c1312c5637) | `/tmp/opencode/marduk-mo2.ERIo7Y/usvfs` |

The clones are shallow, outside Marduk, and disposable. They are independent research pins, not evidence that MO2 built against exactly this USVFS commit. If the clones are unavailable, fetch and check out the pins rather than substituting a moving branch:

```bash
ref=$(mktemp -d /tmp/opencode/marduk-mo2.XXXXXX)
git init -q "$ref/modorganizer"
git -C "$ref/modorganizer" fetch --depth=1 https://github.com/ModOrganizer2/modorganizer.git 4ba22f0d8b6f9e08e44008b8395cd774551b4ebe
git -C "$ref/modorganizer" checkout --detach FETCH_HEAD
git init -q "$ref/usvfs"
git -C "$ref/usvfs" fetch --depth=1 https://github.com/ModOrganizer2/usvfs.git 57f1ea5e6ad13f7435a7af184748e6c1312c5637
git -C "$ref/usvfs" checkout --detach FETCH_HEAD
```

| Slice | Source and what to take | Leave behind |
|---|---|---|
| Linux Hardlink | Legacy `src/Utils/deployment/shared.py:1083` (`_transfer`), `src/Utils/filegraph/link_changes.py:151` (`link` wraps `os.link` and tracks link-count changes), `src/Utils/deployment/standard.py:561` (`deploy_filemap`), `src/Utils/deployment/pipeline.py:702,1434` (deploy/restore orchestration). Take capability classification, reviewed sources and restore-from-recorded-state behavior. | Directly writable links into shared mods, automatic symlink/Copy fallback, snapshot or delete/rename routines in place of Marduk's checked effects. No Python dependency for this logic. |
| Linux private VFS | Legacy `src/Utils/vfs/overlay.py`: file docstring, `_validated_shadow_paths` (`:913`), `_capture_shadow_runtime` (`:1040`), `_direct_shadow_umu_command` (`:2175`), bound/direct Steam Runtime (`:2248,2287`), `wrap_command` (`:2462`). Also `src/Utils/vfs/{game.py,runtime.sh}`. Take shadow layout, path/argument translation and capture/cleanup behavior. | Legacy manifest compatibility, Python application imports, all launcher branches at once, link-to-original shortcuts and alternate OverlayFS/FUSE paths without a measured need. |
| Rust filegraph | Find the sole crate via `git -C "$LEGACY_PATH" ls-tree --name-only <pin>:native`. Its `src/incremental_graph.rs` has in-source unit tests starting near line 4243; `src/{catalog,lib}.rs` implement storage and PyO3 glue. Review isolated pure routines only if they address a measured gap in `crates/core/src/resolve.rs`. | PyO3, second database/catalog, new resolver on the critical path, and claims that hardlink placement or Linux VFS lives in the Rust crate. |
| Windows mappings and launch | MO2 [`src/organizercore.cpp`](https://github.com/ModOrganizer2/modorganizer/blob/4ba22f0d8b6f9e08e44008b8395cd774551b4ebe/src/organizercore.cpp) (`fileMapping`, `:2070,2158`), [`src/usvfsconnector.cpp`](https://github.com/ModOrganizer2/modorganizer/blob/4ba22f0d8b6f9e08e44008b8395cd774551b4ebe/src/usvfsconnector.cpp) (`updateMapping`, `:196`), `src/spawn.cpp:461`, `src/processrunner.cpp` (`runBinary`, all-USVFS process wait), `src/CMakeLists.txt:77–90` (paired DLLs/proxies). Take mapping order, writable output mapping, launch/process ownership and matching artifact layout as reference. | Qt dependencies, forced libraries and broad tool/launch exceptions. The inspected connector ignores the per-file and per-directory mapping BOOLs. Do not use those calls unchecked. |
| Native Windows runtime | USVFS `include/usvfs/usvfs.h` (public ABI), `src/usvfs_dll/usvfs.cpp:817` (launch behavior), `CMakePresets.json`, `vcpkg*.json`, `test/`. Reuse native source/runtime rather than translating it. | Treating `TRUE`, a DLL load, or a CTest run as equivalent to the intended game seeing its mappings. The pinned implementation can return `TRUE` for a blacklisted executable it did not hook. Upstream also documents early DLL load and antivirus limitations. |

At the pinned MO2 revision the tree contains no physical deployment implementation: searches for `hardlink`, `IDeployer`, `deployment method` and `CreateHardLink` find nothing, and `src/organizercore.cpp` builds USVFS mappings only. The peer project is virtual-only on Windows. Windows physical-placement alternatives are compared in [windows-placement-alternatives](windows-placement-alternatives.md).

## Test crosswalk

| Upstream witness | Marduk use |
|---|---|
| Legacy `src/Utils/deployment/_selftest.py`: `test_standard_transfer_errors_fail_without_success_commit`, `test_enospc_remains_fatal`, `test_hardlink_capability_failure_can_fall_back_successfully` | Keep fatal-error assertions and recognizable fixtures. Invert the fallback case: unsupported domain refuses before public writes, with no alternative publication. |
| Legacy `src/Utils/vfs/_builtin_phase1_selftest.py`: `test_pending_restore`, `test_standard_physical_vfs_coexistence`; `src/Utils/vfs/_selftest.py`: `test_shadow_capture_survives_configured_path_change`, `test_failed_post_view_hook_never_promotes_partial_output`, `test_vfs_cleanup_failure_remains_discoverable`, `test_symlinked_vfs_state_root_is_never_followed` | Port pinned-path, failed-output and retryable-cleanup fixtures; test physical/private conflict for the **same** Marduk install and independent views for different installs. Do not inherit implicit same-root coexistence. Keep hybrid tests in the later hybrid packet. |
| USVFS `test/usvfs_global_test_runner` (`BasicTest`, `BoostFilesystemTest`, `RedFileSystemTest`, `SkipFilesTest`); `test/usvfs_test_runner` (basic and Win32/NT file operations); `test/fixtures` | Run upstream intact first. Then use Marduk-owned fixtures for mapping failure, child coverage, settings/output isolation, launch refusal and ownership after restart. Tests are grouped by executable architecture in `test/CMakeLists.txt`. A passing upstream result is a separate evidence row. |

## License preflight

- Legacy pin has GPLv3 `LICENSE`, and `meson.build` and the Rust crate manifest declare `GPL-3.0-or-later`. The local working tree had an unstaged `LICENSE` deletion during inspection; it was not touched. Use the committed pin as evidence.
- MO2 pin includes GPLv3 `LICENSE`; `src/{spawn,usvfsconnector}.cpp` carry GPL statements. USVFS `LICENSE` declares GPLv3-or-later; its `licenses/` and `vcpkg*.json` expose third-party obligations to check.
- These are candidate-compatible at GPLv3, not blanket clearance. Before taking code/tests, record the exact file/range/fixture and terms. Before distributing a runtime, inspect the exact built DLLs/proxies and linked dependencies, record corresponding source/build inputs and notices, and keep required notices. If those conflict with project branding or comment rules, resolve it before adoption. Record what was taken and why in the owning packet report.
