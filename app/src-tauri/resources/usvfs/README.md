# Pinned USVFS runtime

These are unmodified build outputs of
[`ModOrganizer2/usvfs@57f1ea5e6ad13f7435a7af184748e6c1312c5637`](https://github.com/ModOrganizer2/usvfs/tree/57f1ea5e6ad13f7435a7af184748e6c1312c5637),
bundled for the Windows private-view connector. See [ADR 0009](../../../../docs/adr/0009-bundle-pinned-usvfs.md).

```
x64/usvfs_x64.dll            + x64/usvfs_proxy_x64.exe
x86/usvfs_x86.dll            + x86/usvfs_proxy_x86.exe
```

`SHA256SUMS` covers every file in this directory. `LICENSE` is the upstream
GPL-3.0 text; `licenses/` carries the third-party notices from the same pin.

## Rebuild

Use the upstream presets in the pinned tree, then copy the four outputs and the
notices here. Update `SHA256SUMS` and the ADR hashes in the same change.

```bat
cmake --preset vs2022-windows-x64
cmake --build --preset vs2022-windows-x64 --config Release
cmake --preset vs2022-windows-x86
cmake --build --preset vs2022-windows-x86 --config Release
```

Expected upstream test result at this pin: 12/12 ctest on each configuration.
Do not edit these binaries by hand and do not add an alternate injection path.
