# M2-I01 worker brief: local install

**Status:** Accepted 2026-11-25 (`9489a6f`). Reader gate recorded in
[M2 native results](../../../research/m2-native-results.md#i01-reader-gate); final runs in
[the I01 section](../../../research/m2-native-results.md#i01--local-archives-and-installation).

**Dispatch gate:** P01 accepted. The planner records pinned versions/features, Linux/Windows build results, license compatibility, and the 7z memory-bound witness before dispatch. Candidate readers are `sevenz-rust2`, `tar`, the existing `flate2`, and maintained Rust bzip2/xz decoders. A failed reader gate stops only its dependent work; the worker does not pick a replacement or silently drop a required format. No RAR, shell extractor, fallback chain, or FOMOD/BAIN engine.

**Frozen acceptance tests:** `crates/archive/tests/m2_archive.rs`, the mapping and wire cases in
`crates/workspace/tests/m2_install.rs`, and the checked-in fixtures under
`crates/archive/tests/fixtures/m2/`. These files are frozen; a needed correction stops the packet
and is returned to the planner. Existing files (including `crates/workspace/tests/m2_profiles.rs`,
`crates/workspace/tests/workflow.rs`, CLI tests, and app fixtures) may be migrated only where the
wire field names or the `archive` snapshot name change, preserving their assertions.

**Wire ruling (2026-11-25):** keep the existing result field names `id` and `expectedRevision`
(the brief's `importId`/bound token already round-trip there); add `mapping` with the stable values
`none`, `data`, `wrapper`, `wrapper_data`. Preview request fields are `archive` or `selectionId`,
`profileId`, `at`, and `target: {kind:"append", name} | {kind:"replace", memberId}`; reinstall uses
`{archive|selectionId, profileId, at, memberId}`. Add `import_discard` → `{discarded:true}` and the
stable codes `UnsupportedInstaller` and `LimitKind::DecoderMemory`. The CLI exposes `--archive`,
`--profile`, `--at`, `--name`/`--replace-member`, `reinstall`, and `discard`; no path may stand in
for a desktop selection handle.


## Files and reader interface

Modify `crates/archive/{Cargo.toml,src/lib.rs}`, add `src/{sevenz.rs,tar.rs}` there, and keep the existing ZIP parser. Add `crates/archive/tests/m2_archive.rs`. Modify `crates/games/src/skyrim_se.rs`, `crates/platform/src/library_stage.rs`, `crates/storage/src/library.rs`, `crates/workspace/src/lib.rs`, and add `crates/workspace/tests/m2_install.rs`. Own format-neutral input snapshot handling and import publication; no profile CRUD or game effects.

```rust
pub fn admit_archive<R: Read + Seek>(
    reader: R, limits: ZipLimits,
) -> Result<AdmittedArchive<R>, ArchiveError>;

impl<R: Read + Seek> AdmittedArchive<R> {
    pub fn entries(&self) -> &[ZipEntry];
    pub fn stream_entries(
        &mut self,
        visit: impl FnMut(usize, &mut dyn Read) -> Result<(), ArchiveError>,
    ) -> Result<(), ArchiveError>;
}
```

Use an enum for ZIP/7z/TAR, not a reader registry. `ZipEntry` is the existing logical path/size shape; no new metadata format. The visit index belongs to the admitted list. Each reader supplies one bounded stream, in that order; read through end and verify actual size/checksum before publication. For solid 7z/TAR stream in one pass following admission; no per-entry rescan or promise of random access. Reader selection uses signature or a verified TAR header after the selected decoder, not suffix. A recognized format failing parse does not try another reader.

Use `M1_ZIP_LIMITS` for input size, metadata bytes, entry count, per-file and total output. Set the 7z decoder memory ceiling at 256 MiB before decoder allocation; require an over-ceiling fixture that fails without staging a payload. Accept ordinary unencrypted single-volume 7z (LZMA/LZMA2, solid and non-solid, ordinary x86/BCJ filters), and plain/gzip/bzip2/xz TAR. Reject special entries, links, malformed or ambiguous paths, case-fold collisions and oversize/truncated content. Reuse `RelativePath`, not a second path validator. Private source snapshot is `archive`, no extension. No decoder writes to a filesystem path.

## Mapping and publication

Keep admission in `archive`, Skyrim-specific mapping rules in `games`, and checked mapping/staging composition in workspace/storage. The installed payload is relative to Skyrim `Data`, with one selected mapping for the archive:

1. If the leading component is `Data` (ASCII case-insensitive), strip it.
2. Otherwise strip one outer directory only if every admitted file is below that same directory and the resulting tree has a top-level `Data`, a known Data directory, or a top-level `.esp`/`.esm`/`.esl`. Known directories: `textures`, `meshes`, `scripts`, `sound`, `music`, `interface`, `skse`, `strings`, `seq`, `video`, `shadersfx`. Never strip a leading known Data directory. After the one wrapper strip, apply rule 1.
3. Keep meaningful relative subtrees. If both a `Data` wrapper and independent top-level payload compete for mapping, refuse with `InvalidPath` rather than silently dropping files. Reject an archive containing `fomod/ModuleConfig.xml` after an optional wrapper or `Data`; return `UnsupportedInstaller` instead of installing all alternatives as loose files. An unknown archive format is an explicit unsupported-format result, not an attempted script or command.

Validate path and collisions again after mapping. Preview reports final file paths and the selected mapping. It cannot modify `modlist.toml` or Skyrim. Bind to `profileId`, the current modlist token, and Append or Replace. Wire fields:

- `import_preview {selectionId, profileId, at, target}` or the same request with CLI `archive` instead of `selectionId`. `target` is `{kind:"append", name}` or `{kind:"replace", memberId}`. Result `{importId, profileId, archiveSha256, files}`; `files` use the existing target shape.
- `import_apply {importId}` → P01 `ProfileView`. Reject stale token, missing/locked profile, changed stage, or a Replace targeting a non-mod row. Append creates a new highest-priority enabled member. Replace changes only that member's `modId` and preserves its other fields and row index.
- `import_discard {importId}` → `{discarded:true}` if unreleased; does not remove a visible mod. Cancellation before Apply abandons the stage, not the chosen source. Reinstall uses the same Replace path with the supplied source checked against the previous import's stored digest. Use `reinstall_preview {selectionId, profileId, at, memberId}` and CLI `archive` in the same position; mismatch is `StageChanged`.

Publish protected staged payload to the new registered mod folder first; update only `modlist.toml` as the visibility point. Record the existing private import receipt only after successful visibility. Return a recorded success for an already committed ID without republishing. If the app stops after the document write but before the receipt, do not replay the document write: fail the uncertain retry with `ImportNotPrepared`, reload the profile, and preserve the registered folder. An orphan folder or receipt is not permission to overwrite a member or delete a referenced mod. No coordinating write to `loadorder.txt`; D01 derives defaults.

## Tests and verification

- [ ] Reader fixtures `each_supported_container_streams_same_payload`: classic ZIP, solid and non-solid 7z, plain/gzip/bzip2/xz TAR, each with `Data/textures/winner.dds = mod\n`. Put one 7z behind a `.zip` name. Assert admitted order, emitted bytes, and imported payload. Fixtures should be checked-in bytes built by independent tooling, not by the reader under test.
- [ ] `failed_entry_cannot_publish_replacement`: one good file followed by invalid path, duplicate normalized path, unsupported special entry or truncated bytes in each new reader family. Keep the old `winner.dds = old\n` and the entire modlist. Also test 7z memory limit, and gzip data whose decoded bytes are not TAR.
- [ ] `mapping_preserves_internal_layout`: `Wrapper/Data/textures/sub/a.dds` becomes `textures/sub/a.dds`; `textures/sub/a.dds` remains unchanged. `Data/textures/a.dds` plus `textures/a.dds` is refused; FOMOD is reported rather than applied.
- [ ] `replace_and_reinstall_are_bound_to_exact_member`: two equal display names, distinct members; replace only the chosen second ID, persist its position and enabled state, reject same-name/same-size archive with different digest. Cancel leaves source and membership intact. A cut after document publication and one before it never repeats or undoes an already visible install.
- [ ] Run on Linux and Windows: `cargo test --locked -p marduk-archive`, `cargo test --locked -p marduk-workspace --test m2_install`, and `cargo test --locked -p marduk-platform --test library_staging_witnesses`. Record installed bytes and supported variant results; a header match is not evidence of import.

## Frozen-test corrections (2026-11-25, planner)

The initial freeze had four oracle mistakes that the first implementation correctly exposed; correcting
them removed product widening rather than requiring it:

- `edit_modlist` is bound to the `modlist.toml` token (`ProfileView.modlistAt`), not `profile.at`;
  the frozen install test now passes `modlistAt`. The product no longer accepts two document tokens.
- Profile rows carry `name`; only snapshot members carry `displayName`. The test now asserts the
  documented field and no duplicate row field was added to the wire.
- `Role` remains lowercase (`"data"`); the test and app fixtures assert that spelling.
- A 7z zero-length member has no stream and the reader reports it after streamed members. The test
  asserts the admitted index/bytes, not callback order, and now covers an empty member. A
  multi-member gzip fixture was added; both gzip and bzip2 use their multi-stream decoders.
- Reinstall is also witnessed for a member created by Append, so the digest owner is the import that
  wrote the member's current modId, not a later receipt that merely snapshotted it.

An independent review then added the missing ordinary cases: a `.`-rooted TAR, a PAX global
header, a 7z symlink, wire-level FOMOD/competing/wrapper/plain mapping, and reinstall through a copied
profile. Those additions are assertions, not relaxations.

The fix-confirmation review then added the 7z-symlink row to the archive matrix and an exact index
assertion at the wire, and replaced a quadratic `./` normalization with one slice pass plus a
PAX long-path witness.

Final frozen hashes: `crates/archive/tests/m2_archive.rs`
`26f2fac7604b29766d8e7c053fcfec593b46b4ba2321bfddd7df9f8fdb39ac43`;
`crates/workspace/tests/m2_install.rs`
`5a0ab0fdba4cb45877c43257f5522672075a6b8b6b4e7d20765d8fffcf4c18da`;
`crates/workspace/tests/m2_profiles.rs`
`460c4c7b6bbce057cc76552b4171b17a7d9a189d23ebec0d31a709d001fe87a4` (wire-fields migration only).

Recorded residual: `tar` 0.4.46 decodes PAX/GNU long-name extension bodies before this packet's
admitted-entry metadata cap. The decoded stream is still bounded by the archive/total limits and the
XZ decoder ceiling, but a single crafted extension body can allocate up to those bytes. Replacing that
decode needs a parser/design ruling, not a per-entry patch.
