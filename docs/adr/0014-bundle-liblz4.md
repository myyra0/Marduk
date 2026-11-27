# ADR 0014: Bundle liblz4 for BSA v105 frames

**Date:** 2026-11-27

**Status:** Accepted.

BSA v105 payloads use LZ4 frames. The archive reader pins `lz4 = "=1.28.1"`, which resolves
`lz4-sys 1.11.1+lz4-1.10.0` and compiles the bundled upstream liblz4 1.10.0. The binding exposes
no feature that disables the C build.

Licences: the `lz4` crate and the `lz4-sys` binding are MIT (Copyright (c) 2015 Artem V.
Navrotskiy); that notice ships as `app/src-tauri/resources/licenses/lz4-mit.txt`. The compiled
sources under `liblz4/lib/` are BSD-2-Clause; that notice ships as
`app/src-tauri/resources/licenses/liblz4.txt`. Other files in the vendored `liblz4` tree outside
`lib/` are GPL-2.0-or-later; the build neither compiles nor ships them. The MIT terms require the
copyright and permission notice to accompany every copy, so both files are listed in the Tauri
bundle resources. Packaged output is not yet inspected (see `docs/m3/limitations.md`); any
distributed CLI artifact must carry the same two files.

Bundled C is acceptable here because this workspace already compiles C on both first-class
platforms: `rusqlite` is built with its `bundled` feature, which requires `cc` on Windows and
Linux. The archive reader adds no new toolchain requirement.

A pure-Rust decoder was rejected. `lz4_flex`'s frame decoder returns `Ok(0)` both for a clean end
marker and for EOF at the next block header. The frozen BSA v105 test removes the four-byte end
mark and still expects `CorruptEntry`, so completion must be provable after the declared output
length is reached. The C frame decoder reports that distinction through `finish()` and the
remaining input limit; `lz4_flex` cannot without a separate frame parser.

**Cost if wrong:** if the licence analysis is wrong, distribution must stop and the dependency be
replaced before the next release. If an upstream liblz4 security or correctness fix is needed, the
pinned versions must be bumped together and both platforms re-run; the binary does not update
itself. A platform without a C toolchain cannot build the archive crate until a pure-Rust decoder
that proves frame completion is accepted, which would also require revisiting the frozen
truncation oracle. Dropping either notice from a distributed artifact is a licence defect, not a
cosmetic one.
