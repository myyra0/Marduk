# ADR 0009: Bundle the pinned USVFS runtime for Windows private views

**Date:** 2026-11-24

**Status:** Accepted for V02, following [ADR 0008](0008-hardlink-and-private-view-deployment.md) and the owner's packaging choice.

Windows private views use the native USVFS runtime. The pinned upstream build output ships under `app/src-tauri/resources/usvfs/`:

| File | SHA-256 |
|---|---|
| `x64/usvfs_x64.dll` | `1736d7ff7ff902fdf5b679094747f44a3dbc9084465281e66e52a16809fe9d21` |
| `x64/usvfs_proxy_x64.exe` | `5fa405548933c3f63f741278c07ff6d81f5a81b23bf332502415a8feea34fab9` |
| `x86/usvfs_x86.dll` | `47105d7bbe9e718ccdddd0d24e55016f275ac86b340226291e04e2478182aa5e` |
| `x86/usvfs_proxy_x86.exe` | `739360b0d8cfd3c91f6619c772d4a5f366bf74abf8c44fb60549d0423175dc69` |

Source pin: [`ModOrganizer2/usvfs@57f1ea5e6ad13f7435a7af184748e6c1312c5637`](https://github.com/ModOrganizer2/usvfs/tree/57f1ea5e6ad13f7435a7af184748e6c1312c5637). The build is unmodified upstream source, produced with the presets in that tree:

- Visual Studio Build Tools 2022 `17.14.37906.3`, MSVC `14.44.35207`
- Windows SDK `10.0.22621.0` / `10.0.26100.0`
- CMake 4.4.4, vcpkg 2026-10-29, `VCPKG_ROOT` with the manifest in `vcpkg.json`
- `cmake --preset vs2022-windows-x64` / `vs2022-windows-x86`, Release

The upstream build and test result is recorded in [the V02 evidence](../research/2026-11-24-v02-usvfs.md): 12/12 ctest on both configurations.

Licensing: USVFS is GPL-3.0-or-later; Marduk is GPL-3.0-only. The combined work is distributed under GPL-3.0 and all upstream and third-party notices ship in `app/src-tauri/resources/usvfs/licenses/` with the upstream `LICENSE`. The build links vcpkg static inputs (`asmjit`, `spdlog`, `libudis86`, Boost components, `gtest` for tests); the corresponding notices are included. The exact source is available at the pin above; the artifact is unmodified, so no separate source diff is required.

Do not hand-edit the binaries. Rebuild from the pin and update `SHA256SUMS` together with this ADR when the pin changes. The runtime is loaded only through the reviewed connector; no alternate hook, proxy rename or unvirtualized launch is authorized by this decision.

**Cost if wrong:** the bundled binaries do not update themselves, so an upstream security or compatibility fix requires a rebuild and a new hash row. Antivirus products may flag process injection; a false positive is a support cost, not permission to bypass it. The package grows about 3.8 MB. If the connector cannot prove read/write isolation on an ordinary launch path, that path stays unsupported rather than falling back to Copy or a plain launch.
