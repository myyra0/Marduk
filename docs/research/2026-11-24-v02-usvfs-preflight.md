# V02 USVFS native gate: environment preflight, 2026-11-24

Preflight only. No USVFS source was built, no upstream test ran, no Marduk Windows test ran and no artifact was packaged. This document exists so a missing environment is recorded rather than inferred as a pass.

## Observed VM

| Item | Observed |
|---|---|
| Libvirt domain | `win10-ltsc`, started for this check and shut down afterwards |
| OS | Microsoft Windows 10 IoT Enterprise LTSC |
| Host access | `admin@192.168.122.50` over the documented SSH route |
| Checkout | `C:\marduk` exists |
| Free space on `C:` | 7,489,916,928 bytes (about 7.0 GiB) |
| `cmake` | absent from `PATH` |
| `git` | absent from `PATH` |
| Visual Studio 2022 Build Tools | `C:\Program Files\Microsoft Visual Studio\2022\BuildTools\Common7\Tools\VsDevCmd.bat` absent |
| `VCPKG_ROOT` | unset |

## Consequence

The V02 build/test gate in [the packet brief](../superpowers/plans/m2/v02-windows-usvfs.md) is `not run`:

- `cmake --preset vs2022-windows-x64` and the `ctest` filters were not executed.
- No upstream result, packaged DLL/proxy hash or installed USVFS launch exists.
- Windows USVFS product integration therefore cannot be claimed available. The connector/storage work may still be authored behind the frozen contract once V01 fixes the shared launch seam, but its acceptance remains open.
- The VM also lacks the Rust/Node toolchain for `cargo test`/`npm` Windows checks; those stay `not run` for the same reason.

Re-entry: install VS2022 Build Tools (v143), CMake, Git and vcpkg on the VM (or a disposable successor), keep at least the documented free space for the x64/x86 builds, then run the exact preset commands and record named `ctest` result lines.
