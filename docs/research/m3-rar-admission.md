# M3-I02.4 — RAR admission evidence

2026-11-27 · baseline `d08213818ae9f989fded6b6901ed6aa6c9c69eb3`

**[D-12](../backlog-deferred.md) stays open.** Libarchive 3.8.11 refused the second member of two solid RAR4-family archives on Linux, and both Linux builds accepted corrupted stored payloads. Apache-2.0 `rars` 0.13.1 decoded all four required variants on Linux, including the dependent solid RAR4 member. No Windows run, release artifact, or Marduk integration was qualified for either reader. No decoder or dependency change shipped.

## Candidates and artifacts

| Candidate | License and configuration | Coverage verdict |
| --- | --- | --- |
| [libarchive 3.8.11](https://github.com/libarchive/libarchive/tree/03036ffa409a2aa1c5bbad35be2202641a040fda), direct C API | RAR reader files BSD-2-Clause; [`COPYING`](https://github.com/libarchive/libarchive/blob/03036ffa409a2aa1c5bbad35be2202641a040fda/COPYING) records other components, including UC Regents terms and a BLAKE2 license choice (CC0 available). Review notices and link closure for any proposed distribution. No Rust binding tested or needed to measure coverage. | Linux: non-solid RAR4, non-solid RAR5 and solid RAR5 decoded; solid RAR4 fails at the dependent member. Stored CRC and RAR5 truncation gaps below. Windows **not run**. |
| [`rars` 0.13.1](https://github.com/bitplane/rars/tree/b7b3ba2d1492b0c5fc68d01678a476184de1e9e1) | Apache-2.0; crates.io SHA-256 `3acb6933c3c4c46ca3700c8073c1e99e6af5615430eadfcba84847ec83c184b5`. `default-features = false`: no `write`, `parallel`, `recovery` or `encryption`. PPMd source identifies public-domain 7-Zip code; no UnRAR restriction in the published license. Artifact provenance and dependency/notice review still required under [G-LICENSE](../architecture.md). | Linux: all four decode, with matching payloads on the primary fixtures. Metadata exposes policy inputs but the library does not enforce all Marduk refusals. Windows **not run**. Promising, not qualified. |
| [`rar4` 0.1.1](https://docs.rs/crate/rar4/0.1.1/source/src/rar.rs) | GPL-3.0-or-later, no features; upstream attributes its reader to libarchive and its PPMd to public-domain code. | Source review only: retains the `FHD_SOLID` refusal; no RAR5 reader. |
| [RARLAB UnRAR 7.3.2](https://www.rarlab.com/rar/unrarsrc-7.3.2.tar.gz); [`unrar_sys` 0.5.8](https://docs.rs/crate/unrar_sys/0.5.8/source/vendor/unrar/version.hpp) and [`unrar-rs` 0.16.8](https://docs.rs/crate/unrar-rs/0.16.8/source/LICENSE) | RARLAB source license bars use to recreate the compression algorithm. `unrar_sys` (default `std`) advertises MIT OR Apache-2.0 for its wrapper but bundles UnRAR 7.1.0. `unrar-rs` defaults to `crypto-aws-lc`, and its Apache-2.0 license text expressly retains the UnRAR restriction. No features built. | Upstream offers RAR4/5 solid decoding; not run. The wrapper license or disabling features does not remove the restriction. Not suitable for in-process adoption under the current gate. |
| [7-Zip 26.06 source](https://github.com/ip7z/7zip/blob/d3296e39e1f1f92c7b41c0c3848e65640428d42d/DOC/License.txt) | RAR codec files LGPL-2.1-or-later **plus** the UnRAR restriction. No features built. | RAR4/5 decoding is not a license pass; no native run. `p7zip`/`7z` on `PATH` is not a candidate. |

Linux x86-64 (CachyOS): system `libarchive 3.8.11-2.1` (`/usr/lib/libarchive.so.13.8.11`, SHA-256 `ed486afea964a1c29793db9d49da86a5bf2b6d2e2e9d1c2e8f479b5cbb8579bd`). A separate build from the upstream commit above reproduced every matrix observation: GCC 16.2.1, CMake 4.5.1, Ninja, `Release`, `ENABLE_TEST`, `ENABLE_TAR`, `ENABLE_CPIO`, `ENABLE_CAT`, `ENABLE_UNZIP`, `DONT_FAIL_ON_CRC_ERROR` all `OFF`; other options at defaults. Shared-object SHA-256 `3971f382cc1a592e56054f3b777d89308f603718b089af393a9e8aa683083b58`. The system build reported bundled libb2 and the source build system libb2; neither difference changed the results.

The `rars` probe built in release mode with Rust 1.100.0 (`0ef1bc386`), target `x86_64-unknown-linux-gnu`, then ran with `cargo run --release --offline --locked -- rows/*.rar`. Direct Linux dependency versions: `aho-corasick 1.1.5`, `blake2s_simd 1.0.5`, `crc32fast 1.5.6`, `libc 0.2.191`, `memchr 2.8.3`, `memmap2 0.9.12`, `rustix 1.1.6`. Cargo metadata identified permissive SPDX choices throughout the Linux dependency graph. This was a scratch build, not a Marduk lock or a distributed artifact.

Windows: `win10-ltsc` was reserved for another evidence run. No probe was run there and no Windows artifact was built. The pinned libarchive CMake source list compiles `archive_read_support_format_rar.c` on both OSes, and its [`FHD_SOLID` refusal](https://github.com/libarchive/libarchive/blob/03036ffa409a2aa1c5bbad35be2202641a040fda/libarchive/archive_read_support_format_rar.c#L1413-L1437) is unconditional; upstream development commit `c0fe087135011f7020a1126e80ba47714ca2572a` still has it. That explains why a Windows build of this source is not a proposed fix, not a Windows result.

## Reader matrix

RAR4 here means the legacy `52 61 72 21 1a 07 00` signature family, including the RAR 3.x Unpack29 fixtures used to exercise carried state. RAR5 uses `52 61 72 21 1a 07 01 00`. These are decoder observations, not Marduk admission results.

| Probe | Libarchive 3.8.11, Linux (both builds) | `rars` 0.13.1, Linux | Windows (both readers) |
| --- | --- | --- | --- |
| Non-solid RAR4 | Stored `winner.dds` and compressed `text.txt` matched byte-for-byte. | Both matched. | Not run |
| Solid RAR4 | First member decoded in each of two independent fixtures; second header returned `ARCHIVE_FATAL` (`-30`), `RAR solid archive support unavailable`. | Both files matched the synthetic oracle on `solid_simple_rar300.rar`; both 2,048-byte members in the ISC fixture also decoded with integrity checks. | Not run |
| Non-solid RAR5 | Stored `winner.dds` and all four compressed `test*.bin` matched. | Same. | Not run |
| Solid RAR5 | All four compressed `test*.bin` matched in order. | Same. | Not run |
| Malformed / incomplete | RAR4 23-byte prefix: `-30` at next header. RAR5 23-byte prefix: clean EOF with no member; removing the RAR5 end block after the full payload also returned clean EOF. | RAR4 short prefix and RAR5 missing end block: parse result carried `truncation`, but extraction returned `Ok`; a caller must reject that metadata. RAR5 short prefix: `TooShort` at offset 16. | Not run |
| Payload CRC, both families | One flipped stored payload byte `b\n` → `c\n`: returned changed bytes and clean EOF at both member and archive, with unchanged header checksum. Compressed members with wrong recorded payload CRC and corrected header CRC returned `ARCHIVE_FAILED` (`-25`). | Both stored and compressed mismatches returned `Crc32Mismatch`. The stored mismatches had already emitted two bytes; RAR4 compressed emitted all 2,400 before the error. A successful writer call is not an integrity verdict. | Not run |
| Case conflict, both families | Exposed `A.txt` and `a.txt` as distinct ordered entries; did not reject. | Same. Existing [`validate_conflicts`](../../crates/archive/src/names.rs) would own the refusal; not integrated. | Not run |
| Links | RAR4 Unix symlink and RAR5 symlinks exposed link type/target. RAR5 hardlink appeared as a regular type with a nonempty hardlink target. | RAR4 Unix link carried mode `0120777`; RAR5 symlink and hardlink carried redirection metadata. Probe stopped on either before extraction. | Not run |
| Encryption | Visible headers identify the encrypted member in both families; encrypted headers returned `-30`. A diagnostic payload read of the flagged entry failed in both. | Per-member encryption flag exposed in both; probe stopped before extraction. Encrypted headers returned `FeatureDisabled { feature: "encryption" }`. | Not run |
| Multi-volume, first volume only | RAR4 stored split emitted 771 of 3,360 bytes then `-25` (`Truncated RAR file data`); RAR5 split failed `-30` after a complete earlier member. Neither result establishes rejection at admission. | `is_volume()` true in both; probe stopped before extraction and did not look for siblings. | Not run |
| Lower resource caps | Probe imposed fixture payload bounds, not a decoder memory bound. | In both families the 2-byte stored file opened no writer at a 1-byte member cap and passed at 2; 3-byte total on two 2-byte files failed before opening the second writer. A one-header ceiling rejected both stored fixtures at parse. Workspace/dictionary ceilings were set, not exhaustively qualified. | Not run |

### Fixture and probe reproduction

Only synthetic or upstream redistributable test data was used. No fixture was unpacked to a filesystem path; the libarchive probe read the payload into memory, and the Rust probe collected it in caller-owned `Write` sinks. No archive executable or fallback decoder was invoked. All inputs used in the matrix can be reconstructed from these pinned sources and transformations:

| Row | Input (decoded `.rar`, SHA-256) |
| --- | --- |
| RAR4 non-solid compressed | `rars` tag above, `crates/rars/tests/fixtures/rar15_40/rar300/compressed_text_rar300.rar` · `bff978fb61b9db31635ce6b31a56afe98d1dcc5e922a60df63f47ec77e326f34` |
| RAR4 solid | Same directory, `solid_simple_rar300.rar` · `45a8f0825901b19df6e3bbe9d18f69d3f044b38d856176698f34ee0dbb52a980`. Independently, [rarfile `d2f7df6`](https://github.com/markokr/rarfile/tree/d2f7df6fc843dae356fd6b0a85971dc36fd6e757), `test/files/rar3-solid.rar` (ISC) · `0944932546b994f282cdb3ac724112c312d406b4c1aecfe1eaf9e734e8f96aa2`. |
| RAR5 non-solid / solid | Libarchive `libarchive/test/test_read_format_rar5_multiple_files{,_solid}.rar.uu` · `65305723965a55a89b7e120d54807c6ae30b69532712aa20d3934296799e923b` / `0aa2c652c06304dedd93019663c1d52d5e85055d5fdb8045bfcc4345b90b4a0f`. |
| RAR5 links | Libarchive `libarchive/test/test_read_format_rar5_{symlink,hardlink}.rar.uu` · `a7336968564786ea5ff106fff2f6ef8dfd8ad5ecca86fbd1db3d63ba42bcd29a` / `2a0494afad63dcf7a5522afd593bde0cb42f53744888397febf112c00853f3d0`. RAR4 link is synthetic below. |
| Encrypted | Libarchive `libarchive/test/test_read_format_rar{4,5}_encrypted{,_filenames}.rar.uu`, in family order then filename mode: `c30dc6d10e59aaab1c863afa469d188c644a22d67d6e50ac7ca887e520f5fc8b`, `0201a8cd86c15c117c7541d841c36c0dbabb4824396f19889db5f7d5364e7ef9`, `72b69a1d5f5757511e683a9207166c60e91ce0846ae446b8b332b085f9e0ba48`, `b2b98004c9cbf4f2a4000380ad47a16dea99f2d50835b1602c40d724eb82c300`. |
| Multi-volume | `rars` fixture root above, `rar15_40/rar300/stored_multivol_rar300.rar` · `4f3f6a7d3ac34b979cc661dfdf78bfce9476b99d39bd4872cd168c45545f8469`; `rar50/solid_multivol.part01.rar` · `0ec8ee1b0d854361aeb3455ddf6e463ead86646728e8e13bd406bd85b845545e`. |

The [`rars` fixture license manifest](https://github.com/bitplane/rars/blob/b7b3ba2d1492b0c5fc68d01678a476184de1e9e1/crates/rars/tests/fixtures/LICENSES.md) gives Apache-2.0 for its synthetic rows. Libarchive rows are BSD-2-Clause upstream tests; uudecode the data lines between `begin …` and `end` (Python `binascii.a2b_uu` works). The RAR4 byte oracles are `b"Hello, RAR 3.x fixture world.\n" * 80` and `b"shared prefix shared prefix shared prefix alpha\n"` / the same prefix with `beta\n`. The RAR5 oracle for `test{m}.bin` is 1,024 little-endian 32-bit words `max(0, k*k - 3*k + 1 + m)` with `k = 1..1024` for each `m = 1..4` (libarchive's `test_read_format_rar5.c`).

Synthetic rows, hex (one file per line):

```text
r4-store 526172211a0700cf907300000d00000000000000234c7400803300020000000200000003c4f2c7f60000000014301300a481000074657874757265732f77696e6e65722e646473620a04b07b00000700
r5-store 526172211a070100c51a333203010000e8ee1dca220202020402a48302c4f2c7f600011374657874757265732f77696e6e65722e646473620a19b23a3503050000
r4-case 526172211a0700cf907300000d000000000000003bed7400802500020000000200000003a5856e480000000014300500a4810000412e747874410aa7ce740080250002000000020000000307a1eadd0000000014300500a4810000612e747874610a04b07b00000700
r5-case 526172211a070100c51a33320301000017645af8140202020402a48302a5856e48000105412e747874410acb33fff4140202020402a4830207a1eadd000105612e747874610a19b23a3503050000
r4-link 526172211a0700cf907300000d000000000000004e0374008024000a0000000a0000000349baa4000000000014300400ffa100006c696e6b7461726765742e74787404b07b00000700
```

Malformed = first 23 bytes of each `store` file; missing RAR5 end = drop last eight bytes of `r5-store`. Stored CRC negatives flip bit 0 at offset 71 (RAR4) or 55 (RAR5). Compressed CRC negatives flip bit 0 at offset 36 (RAR4) or 40 (RAR5); recalculate the enclosing header checksum using `crc32(raw[22:20+u16le(raw[25:27])]) & 0xffff` at offset 20 for RAR4, and `crc32(raw[28:68])` at offset 24 for RAR5, little-endian.

For the C API run, create a fresh `archive_read_new()` per row, register **just** `archive_read_support_format_rar` or `archive_read_support_format_rar5`, and call `archive_read_open_memory`. Loop `archive_read_next_header` while `ARCHIVE_OK`; inspect filetype, declared size, name, encryption, symlink and hardlink. Drain regular non-hardlink members with 257-byte `archive_read_data` calls until zero or negative. Compare ordered names and bytes and record terminal statuses. Positive rows used 1 MiB/file and 2 MiB/total ceilings plus exact declared-length checks. For the source build, point `LD_LIBRARY_PATH` to its `libarchive` build subdirectory and repeat. Libarchive's RAR4 path can return EOF at declared size before reaching the stored CRC comparison, and its RAR5 base-block reader can return EOF on incomplete header input; the matrix, not a successful return code alone, is the evidence.

For `rars`, open the exact row with `ArchiveReader::read_reader_with_options(File, options)`. Use `ArchiveReadOptions::new()` with 64 headers, 64 KiB header bytes, 32 MiB reader workspace, 1 MiB member/2 MiB total output, 2 MiB solid-skip budget, 16 MiB RAR5 dictionary limit, strict member sizes enabled, RAR3 custom VM programs disabled, no password, scratch, salvage or continuation handlers. Inspect `members()`, `is_volume()`, `truncation()` and `header_damage()`, then call `extract_to_with_options` using the same options and bounded captured writers. The probe stopped on volume/link/encryption metadata but deliberately recorded extraction results for the truncated rows to distinguish parser signals from automatic refusals.

## Qualification follow-up

2026-11-27 · baseline `250ef314b661c6e32d4e4ff139a5b9139bbaff18` · Linux x86-64, Rust 1.100.0 (`0ef1bc386`)

**D-12 stays open: the pinned reader loses refusal evidence.** With salvage off and strict member sizes on, RAR4 returned a shortened name for a non-Unicode file field containing NUL. RAR5 returned an ordinary file for a header with an incomplete redirection extra record. Both opened a writer, produced the expected two payload bytes, and reported no truncation, header damage or extraction error. Checking the returned name, redirection flag and archive damage alone would admit both. The [local archive contract](../contracts/m2-local-archives.md) inherits raw-name validation and requires malformed inputs to be refused.

Context7 had no entry for this version. The checksum and `.cargo_vcs_info.json` from the crates.io package matched the candidate above; source reviewed at `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/rars-0.13.1/`. `src/rar15_40.rs` keeps the wire name only for Unicode-flagged headers; `decode_file_name` otherwise takes the part before NUL. `src/rar50.rs` stops the extra-record walk at an incomplete record and records that in private rewrite metadata, not `header_damage()`. Its public `rewrite_preservation_issues` is behind the disabled `write` feature and is not a strict-read API. The bridge cannot recover either signal. No separate RAR header validator was built or qualified. Seek a pinned reader that exposes raw RAR4 names and strict RAR5 metadata validation with the read-only feature set before revisiting integration.

### Reproduction and Linux outcomes

Use the fixtures and options above in a standalone crate with `rars = { version = "=0.13.1", default-features = false }`. Lock the probe and use `cargo run --release --locked --offline`. For the two blocker rows, assert that `ArchiveReader::read_reader_with_options(File, options)` reports no `truncation()` or `header_damage()`, that `members()` reports one unencrypted, non-redirection file, and that `extract_to_with_options` returns `Ok(())` after writing `b\n` to one bounded sink:

- RAR4: from `r4-store`, set byte 66 to zero. Replace `[20:22]` with little-endian `crc32(raw[22:71]) & 0xffff`. Reported name: `textures/winne`. SHA-256 `1e43a0ab16249fd99b1143331a5b23e8b41a425aeb2e53285828b84f0e921959`.
- RAR5: from `r5-store`, take file header `[16:55]`. Within that header increment byte 4 by 3, OR byte 6 with 1, insert byte 2 at offset 7, then append bytes `04 05` (record size four, redirection type five, no body). Replace its first four bytes with little-endian CRC32 over the rest of the new header and splice it back. Reported name: `textures/winner.dds`. SHA-256 `2f1c770f90caa71041d41049a8cd0baa9dc5c7a3c51b96e5852e3b424d3ac740`.
- Unsupported solid codec control: in `solid_simple_rar300.rar`, set offset 125 (second member's unpack version) to 28 and replace `[101:103]` with little-endian `crc32(raw[103:140]) & 0xffff`. Linux emitted the first 48 bytes, opened the second writer without emitting bytes to it, then returned `UnsupportedCompression`. SHA-256 `97480707982cc7d26ef9c396ce8e0ec0fd1d9f45aa04df7e6d5e3fbb8e7fea72`.

All four compressed positive rows matched ordered names and bytes again (1/2/4/4 members). CRC failures, truncation signals, case-pair preservation, link and encryption metadata, encrypted-header refusal and volume flags matched the earlier matrix. A one-header or one-header-byte limit refused both stored archives; a one-byte member cap opened no writer; a three-byte total cap opened the first two-byte writer but not the second. A one-byte workspace cap failed on each solid fixture; a one-byte RAR5 dictionary cap rejected its 1 MiB requirement before opening a writer. A controlled `Skip` at a one-byte solid-skip limit failed with `SolidSkipBudgetExceeded` for both solid fixtures. These are decoder observations, not Marduk refusal or publication tests.

**Bridge decision:** a single bounded bridge is feasible for the tested stream shapes. A scoped worker owned a channel-backed `Read + Seek + Send + 'static` proxy and pushed sequential writes; the calling thread serviced source reads/seeks and exposed the active member as `Read`. Zero-capacity channels and 64 KiB transfer chunks bounded copied bytes in flight, and the indexed visitor stayed on its original thread. A borrowed, non-`Send` cursor matched all four positive payloads by index, including when the visitor read one byte and the caller drained the rest. Both corrupted stored rows delivered two bytes to the pull visitor before the decoder returned its CRC error; only the final stream result could authorize publication. The probe did not exercise mixed directory/file index mapping, cancellation or callback unwind. No archive/member spool, decoder-chosen path or fallback was used.

### Artifact and remaining gates

The probe lock was seeded from the baseline workspace lock. New or different registry packages in the pinned probe closure (besides `rars`, checksum above):

| Package | SHA-256 |
| --- | --- |
| `aho-corasick 1.1.5` | `c982642fa9e8606056828ee9a8505737230110bb1099153c79efe865c59d12ba` |
| `arrayvec 0.7.8` | `d3fb67a6e08acf24fdeccbac2cb6ac4305825bd1f117462e0e6f2f193345ad56` |
| `blake2s_simd 1.0.5` | `2380c0236432f7b22a70229df30f218f5293870c056beb76f5ca068e3273a366` |
| `constant_time_eq 0.4.2` | `3d52eff69cd5e647efe296129160853a42795992097e8af39800e1060caeea9b` |
| `memmap2 0.9.12` | `6b0ca1155a9ecc25aa12e8313a119f32edf0255fea2f44839c4ac0a12b2ac157` |

Both target graphs also used the baseline lock's `cfg-if`, `crc32fast` and `memchr`; Linux added baseline `bitflags`, `errno`, `libc`, `linux-raw-sys` and `rustix`. `cargo metadata --locked --offline --filter-platform` reported no `rars` features for either target. All closure licenses have permissive choices. Retain `rars`'s `COPYING` and public-domain PPMd attribution (`src/codec/ppmd.rs`), MIT notices from the locked sources, or the CC0 dedication for `constant_time_eq`. In particular the `blake2s_simd` crate omits the [MIT notice at its package VCS revision](https://github.com/oconnor663/blake2_simd/blob/47714dc3c424e82213d7f2eb4a833e3843017be5/LICENSE). No UnRAR code or helper was found in the runtime closure. Do not assume the published crate tarball itself is cleared for redistribution: its fixture manifest marks `rar13/SFXSRC.EXE` as containing the DOS RAR self-extractor, outside the probe/runtime and selected fixtures. No product dependency, notices bundle or fixture was added.

Windows x86-64 MSVC: dependency metadata only; build and native runs **not run**. After the strict-reader gap is closed, run the four variants, refusal/limit matrix and native publication/no-partial-publication oracle on the exact locked Linux and Windows builds, then review release notices and artifacts. No availability claim.

Regression: `cargo test -p marduk-archive --locked --test rar_admission --test m2_archive` reported no `rar_admission` target because no adapter was added. `cargo test -p marduk-archive --locked --test m2_archive` passed six tests. `cargo test --workspace --locked --no-fail-fast` passed (684 passed, 87 ignored); `cargo fmt --all -- --check` passed.

## Reference-reader recheck

- MO2 `4ba22f0d` includes `rar` in `src/installationmanager.cpp` and installs the 7-Zip DLL through `src/CMakeLists.txt`. This is source evidence, not an MO2 runtime run.
- Legacy `08fe1a481` normally lists RAR with 7-Zip and falls back to `rarfile` when listing fails with a format error or 7-Zip is absent. Its extraction order for RAR is 7-Zip, `unrar`, then `bsdtar`.
- On Linux, `7z t` with 7-Zip 26.06 returned 0 and `Everything is Ok` for both `r5-store` and the checksummed incomplete-extra-record fixture above. Legacy's normal `list_archive` returned the same regular two-byte member for both. Its direct `rarfile` fallback listed the valid fixture and refused the malformed one. This tested listing and archive integrity reporting, not legacy installation or the Windows DLL.
- The installed 7-Zip license (`/usr/share/licenses/7zip/License.txt`) identifies the UnRAR restriction on its RAR codec; `/usr/share/licenses/unrar/LICENSE` separately permits redistribution of the standalone utility. The two distribution cases are distinct. Calling an installed tool would still need independent admission and resource checks.
- In `rars` 0.13.3, `crates/rars/src/rar50.rs::parse_extra_records` reports incomplete framing to its caller, which keeps the result as rewrite metadata.

### `rars` 0.13.4 (2026-12-13)

The published 0.13.4 crate (SHA-256 `463f90a07f4283c4e186dd001ff4b6f93a544538fd52903746a9ac3237624e18`) still accepts the incomplete record. A two-case Linux probe with default features disabled passed the valid stored RAR5 fixture and failed its malformed counterpart before patching. Returning `InvalidHeader` from the existing `parse_extra_records` when it stops short outside salvage made both cases pass. The valid case read the member to EOF and verified `b\n`. The patched reader also passed all 490 library tests with default features disabled.

The broader upstream integration target does not compile with default features disabled because it imports a write-only API. With `write` enabled, it reported 829 passed, 7 failed and 14 ignored. Two tests expect ordinary reading to tolerate an incomplete record, and failed after this patch; the other five require encryption or recovery features that were disabled in this run. A correction that preserves the library's default behavior should let Marduk opt into strict checks.

The revised patch preserves default behavior and exposes `with_strict_rar5_extra_records(true)`. A Linux read-only probe confirmed that default reading still opens the damaged fixture, strict reading rejects it, and the valid fixture decodes in strict mode.

That check was withdrawn on 2026-12-13. On the same corrupt-payload fixture used by `rar_admission`, `7z t` returned 2 with one sub-item error and `unrar t` returned 3 with `checksum error`; the incomplete-metadata fixture is accepted by both. Data damage is therefore caught independently of the optional-record rule, and the rule only refused archives that MO2, legacy, 7-Zip and UnRAR all install.

Those runs were reader-only evidence, before Marduk integration.

## Marduk import

The [ADR](../adr/0015-rar-reader.md) pins the published 0.13.4 crate; no fork or private patch is used. RAR files reuse the existing checked archive manifest, staging and publication flow. Solid members stream through the reader in order with 64 KiB transfer chunks; archive/member bounds come from the common limits, with a 256 MiB reader workspace and dictionary ceiling.

The new fixtures live in `crates/archive/tests/fixtures/rar`. `rar_admission` exercises stored RAR4/RAR5, solid RAR4/RAR5, a tolerated incomplete optional record, a truncated header, checksum failure when the visitor skips the file, and stopping the decoder when the visitor fails. `m2_install::rar_import_publishes_only_after_review_and_keeps_old_bytes_on_crc_failure` installs a valid RAR under a wrong extension, then verifies a corrupt replacement preserves the current mod and profile.

Linux: 1,668 workspace tests and 36 Tauri tests passed, with 102 workspace tests ignored. The Tauri selection-broker test reviews valid RARs, refuses malformed metadata and commits only after Apply. All 669 frontend tests passed on rerun and the frontend build succeeded.

The Windows 10 NTFS VM ran `cargo test --locked -p marduk-archive -p marduk-workspace --test rar_admission --test m2_install`: 5 archive cases and 9 workspace cases passed. The native OS picker/drop gestures were not run.
