# D02.1 bounded offline file previews: packet ledger

Progress, rulings and residuals only. Proof lives in the frozen test.

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| D02.1 | Accepted (`24eb687`; DeepSeek part review accept) | D01 accepted | `5fe5b20` oracle sha256 `a1153e11…`; `crates/workspace/tests/preview_limits.rs` | `opencode-go/deepseek-v4.1-flash#high` | `preview_limits` 9 assertion-red; `file_workspace` 22, `m2_discovery` 9, `m2_install` 8, `m2_profiles` 11, `m2_settings` 35, `m3_archive_inventory` 6 green; `cargo fmt --all -- --check` clean |

## Frozen interface

```rust
// wire
pub struct FilePreviewRequest { scope: FileIndexScope, generation: u64, origin: FileOriginDto }
pub struct FilePreview { scope: FileIndexScope, generation: u64, origin: FileOriginDto, content: PreviewContent }
pub enum PreviewContent { Text{text}, Archive{archive}, Unavailable{reason} }
pub enum PreviewUnavailable {
    UnsupportedFormat, WrongMember, Missing, Corrupt,
    TextTooLarge{limit, observed}, LimitExceeded{kind: LimitKindDto},
}
pub struct ArchivePreview { archive: Target, format, version: Option<u32>, entries, total_bytes, selected }
pub struct ArchivePreviewEntry { entry: String, len: u64 }
pub enum ArchivePreviewFormat { Bsa, Ba2General, Ba2Texture, Zip, SevenZ, Tar, TarGz, TarBz2, TarXz }

// handler
impl Workspace {
    pub(crate) fn file_preview(&mut self, args: FilePreviewRequest) -> Result<FilePreview, WireError>;
}
```

Wire op `file_preview`; constructor `Request::file_preview(&FilePreviewRequest)`.
Ceiling constants are public: `TEXT_PREVIEW_BYTES = 1 MiB`; archive admission
`ARCHIVE_PREVIEW_ENTRIES = 4096`, archive/member `256 MiB`, total `1 GiB`,
directory `16 MiB`.

`FileOriginDto` is the origin ID. `Mod` is validated with
`file_index::checked_origin` (enabled member, reviewed manifest path) and read
from that mod folder. `Archive` needs the member/mod enabled and a `data` target;
the archive path resolves under the recorded installation's Data root, never a
client path. `CapturedOutput` is unsupported for now.

## Frozen semantics

- Scope is checked first (`scoped_inputs` + `current_scope`): a changed
  revision/rules/index refuses `StalePlan`.
- `generation` is monotonic per `index_id`; `0` is `InvalidRequest` and any
  generation at or below the last accepted one is `StalePlan`. Both refusals
  happen before the origin is opened, so a vanished archive stays `Missing` only
  for a fresh generation.
- Text: length is checked against `TEXT_PREVIEW_BYTES`, the read is bounded by
  `take(limit + 1)`, and only strict UTF-8 becomes `Text`. Over-limit is
  `TextTooLarge { limit, observed }`; non-UTF-8 is `UnsupportedFormat`.
- Archive: `index_game_archive` (BSA/BA2) then `admit_archive` (ZIP/7z/TAR) under
  the constants above; no payload is extracted. The named `entry` must be in the
  admitted index (`WrongMember` otherwise) and the response names the exact
  archive+entry, never a loose file with the same spelling.
- Preview is read-only. A text edit goes through C01 `file_mutation_preview` /
  `file_mutation_apply`; the preview has no plan ID and grants no save.

## Red oracle at freeze

All nine `crates/workspace/tests/preview_limits.rs` cases are assertion-red
because `Workspace::file_preview` is a skeleton that echoes the request with an
empty `Text` payload:

- `text_preview_returns_exact_utf8_and_touches_nothing_outside_it`
- `text_preview_is_capped_at_one_mib_without_reading_the_rest`
- `non_utf8_origin_is_unsupported_instead_of_lossy_text`
- `archive_metadata_lists_admitted_members_and_refuses_a_foreign_selection`
- `packed_member_never_resolves_the_loose_file_of_the_same_name`
- `disappeared_archive_reports_missing_instead_of_substituting_loose_bytes`
- `stale_generation_refuses_before_the_archive_is_read`
- `stale_scope_refuses_after_the_reviewed_inventory_changes`
- `text_preview_hands_edits_to_the_reviewed_mutation_route`

## Residuals

- No image, texture, audio/video, mesh or NPC route in D02.1; those stay with the
  later per-family tasks and the frozen DTO can add variants without reshaping
  the request.
- No desktop `FilePreviewDialog` in this freeze; the wire contract is the
  boundary the UI task consumes.
- Preview does not verify archive bytes against the origin's reviewed digest;
  the archive is re-admitted under the fixed budgets on each request, so a
  swapped same-path archive is a fresh preview, not a stale one. The scope and
  member/mod binding are still enforced.
- Supersession is server-side per `index_id`; a client that loses a reply must
  advance its generation. A cancelled reply is dropped client-side and never
  recorded here.

# D02.2 image and DDS previews: frozen oracle

| Task | Status | Predecessor | Oracle | Worker | Verification |
|---|---|---|---|---|---|
| D02.2 freeze | Frozen, not dispatched | D02.1 accepted | `crates/workspace/tests/preview_limits.rs` (6 image cases) + `app/src/desktop/dialogs/FilePreviewDialog.test.tsx` (8 assertions) | planned `opencode-go/deepseek-v4.1-flash#high` | `preview_limits` 9 green / 6 red, `file_workspace` 22, `m3_archive_inventory` 6, `wire_enums` 1 green; `tsc --noEmit` clean; dialog 8 red; `cargo fmt --all -- --check` clean |

## Frozen interface

```rust
// wire (additive to D02.1)
pub enum PreviewContent {
    Text { text: String },
    Archive { archive: ArchivePreview },
    Image { mime: String, width: u32, height: u32, bytes: String }, // bytes = base64 PNG
    Unavailable { reason: PreviewUnavailable },
}
pub enum PreviewUnavailable {
    // D02.1 variants unchanged: UnsupportedFormat, WrongMember, Missing, Corrupt,
    // TextTooLarge{limit, observed}, LimitExceeded{kind}
    ImageTooLarge { width: u32, height: u32 },
}
pub enum LimitKindDto { /* D02.1 six */ ImageBytes, PreviewBytes }
```

Frozen ceiling constants (public, `marduk_workspace`):

| Constant | Value | Applies to |
|---|---|---|
| `IMAGE_PREVIEW_SOURCE_BYTES` | 16 MiB | one loose source file or one admitted archive member |
| `IMAGE_PREVIEW_MAX_DIMENSION` | 8192 | declared/decoded edge, checked from the header |
| `IMAGE_PREVIEW_MAX_PIXELS` | 16 Mi px (64 MiB RGBA) | declared/decoded area |
| `IMAGE_PREVIEW_ENCODED_BYTES` | 8 MiB | normalized PNG payload before base64 |
| `ARCHIVE_PREVIEW_*` (D02.1) | 256 MiB archive/member, 4096 entries, 16 MiB directory, 1 GiB total | archive admission before a member is read |

`file_preview`/`FilePreviewRequest` are unchanged: scope, generation, origin. The
desktop dialog consumes `{ scope, generation, origin } -> ImagePreviewContent`
through one injected `load` seam; `ImagePreviewContent` and `LimitKind` are
declared once in `app/src/transport/wire.ts`.

`bytes` is base64. Hoist the existing installer preview encoder
(`crates/workspace/src/installers.rs`) into one shared helper instead of adding
a second copy.

## Frozen semantics

- Recognition is by content, never an extension: PNG (signature + full IHDR),
  JPEG (SOI and first marker), DDS (`DDS ` + 128-byte header). A shorter stub is
  not that container and stays on the text route, so the D02.1 `binary.dds`
  case remains `UnsupportedFormat`.
- Declared dimensions are read from the container header and checked against
  the edge and pixel budgets before any decode buffer exists; over budget is
  `ImageTooLarge { width, height }` even when the payload is empty.
- One source or member over the byte budget is `LimitExceeded { ImageBytes }`
  before it is read; a normalized PNG over the output budget is
  `LimitExceeded { PreviewBytes }`; malformed headers and truncated data are
  `Corrupt`. `LimitExceeded { kind }` remains the only byte-budget reason.
- DDS family: legacy `DXT1` and DX10 `BC1_UNORM`/`BC1_UNORM_SRGB` (71/72) only.
  BC2/BC3, uncompressed, DXGI others, cubemap/volume/array, a non-linear or
  short declared mip chain, and edges not divisible by 4 are `UnsupportedFormat`
  or `Corrupt`; nothing is guessed. Top mip only is decoded; mips are validated
  as a contiguous chain.
- Images are decoded to RGBA/RGB and re-encoded as PNG at their natural size;
  no resize, no client path, no write. The origin's bytes are unchanged.
- Packed origins: the selected member must be in the admitted index
  (`WrongMember` otherwise), is sniffed by prefix, and is read only when its
  declared length fits the source budget; other members keep the D02.1 metadata
  view. A vanished archive is `Missing`.
- Supersession is the D02.1 rule, unchanged: scope first, then monotonic
  generation per `index_id`, both before any read or decode. A replayed or
  superseded image generation is `StalePlan`; generation `0` is
  `InvalidRequest`.

## Skeleton at freeze

`Workspace::read_mod` routes a recognised image family to `read_image`, which
returns `UnsupportedFormat` and names the bounded decode as the implementation
task. The archive branch is unchanged. The dialog is a `Modal` stub that states
nothing has been read or changed.

## Red oracle at freeze

Rust, `crates/workspace/tests/preview_limits.rs` (9 D02.1 cases stay green):

- `image_previews_normalize_png_and_jpeg_to_bounded_png`
- `dds_bc1_previews_normalize_and_every_other_layout_is_unsupported`
- `image_previews_fail_visibly_beyond_their_frozen_budgets`
- `packed_image_previews_bind_the_admitted_archive_member`
- `superseded_image_preview_refuses_before_any_decode`
- `image_preview_reports_missing_and_never_writes_the_source`

UI, `FilePreviewDialog.test.tsx`: 5 cases / 8 assertions
(`asks for the exact bound origin…`, `drops a superseded reply…`,
`shows the typed … reason` ×4, `offers no write or export action`,
`closes without letting a pending read land`).

## Decoder dependency

`image = "=0.25.10"`, `default-features = false`, features `["png", "jpeg", "dds"]`;
licence MIT OR Apache-2.0 (crates.io metadata + `LICENSE-MIT`/`LICENSE-APACHE`
in the crate). Current API verified against
`~/.cargo/registry/src/*/image-0.25.10` and Context7 `/image-rs/image`:
`ImageFormat::Dds` and `codecs::dds::DdsDecoder` are gated by `dds`;
`Limits::max_image_width/height` are strict while `max_alloc` is non-strict, so
the header/pixel pre-check above is the hard bound; `Limits` is
`#[non_exhaustive]` and must be built from `Limits::default()`. The DDS decoder
accepts DXT1/3/5 and DXGI 70..=72 but the family gate refuses everything except
BC1/DXT1 before decode. Lock additions: `png` 0.18.1, `fdeflate` 0.3.7,
`miniz_oxide` 0.8.9, `zune-core` 0.5.3, `zune-jpeg` 0.5.15, `byteorder-lite`
0.1.0, `moxcms` 0.8.1, `pxfm` 0.1.30, `num-traits` 0.2.19, `autocfg` 1.5.1,
`bytemuck` 1.25.2; all MIT / Apache-2.0 / BSD-3-Clause / Zlib / Unlicense
compatible, pure Rust, no C toolchain, no network and no `rayon`.

## Fixtures (synthetic, no game asset)

`crates/workspace/tests/fixtures/previews/` — sha256:

| File | Bytes | sha256 |
|---|---|---|
| `pixel.png` (4×3 RGBA) | 105 | `e2f5a1188ffa28da6736a8c04491dd3c3244d0440f514c4aa62a48720a773e2c` |
| `pixel.jpg` (8×8) | 664 | `e32915f42593edc22bbdce98ae6bd586fd861e4783800a8f9d2316753e27b621` |
| `bc1.dds` (8×8, 4 mips) | 184 | `3396b6a8a0eeeaf85208f9d2e7953f878c9445b8bd8901ba4bd9ce23e73aaa28` |
| `bc1-dx10.dds` (4×4, DXGI 71, 1 mip) | 156 | `0280fd70f53537e4c4f89cbad018be479e022a3b113c0e2f86be638c548c94e3` |
| `bc3.dds` (8×8 DXT5) | 192 | `d00661cf2243836c6cae7c9702fc91d2e484cec88e8c17e18a42ae24be324ee4` |
| `bc1-cubemap.dds` (8×8, caps2 `0xFE00`) | 160 | `20bd2ca5a6383f0ef877464671d2bc5fdc4dbc7d4cacc5c9485eeb44549110e9` |
| `bc1-truncated.dds` | 144 | `2bc63e43dbf1d6e30fb9e234a1f7e8897c34993aa83195378e634d84a705d55f` |
| `bc1-odd.dds` (10×10) | 200 | `33d35ed5ba2f966020606033c5731d0d992132e43a79af424d7254086d836a56` |
| `oversized.png` (100000²) | 57 | `4334ce7b385b65f2337bf5cf56f0cdfba442cb8704ee14b29c3d906740392ad0` |
| `truncated.png` | 53 | `26e7bee45da9edea7b9101e39643c756da34f16efebdb2b757802e9d1333e99f` |

Every fixture uses the standard `DDS_HEADER` layout: `DDS_PIXELFORMAT` at 76
(`dwFourCC` at 84), `dwCaps` at 108 and `dwCaps2` at 112. `dwCaps` carries
`0x1000` (plus `0x400008` when mipped); `dwCaps2` is zero except the cubemap
witness (`0xFE00`). The earlier fixtures and the runtime BC1 header put those
words at 104/108, which made a real standard-header texture `Corrupt`; the
header check and every fixture now use 108/112.

Runtime rows: `over-budget.png` is `pixel.png` zero-padded to 16 MiB + 1;
`noisy.dds` is a 2048×2048 DXT1 header plus a deterministic LCG byte stream.

## Final-review corrections

The D02.2 freeze review found four reachable defects. Each has a frozen
assertion in `crates/workspace/tests/preview_limits.rs` or
`app/src/security.test.ts`.

- Scope: an index/scope mismatch is `StalePlan`, even when the profile
  revision and rule bytes are unchanged. The review that populates the cache is
  `file_index` itself, so a selected loose file removed before the first preview
  still reports `Missing`. `Missing` is served only when removing that exact
  loose row from the remembered manifests leaves exactly the live manifests; an
  added, removed or renamed path anywhere else is `StalePlan`.
- Packed reads: only the selected member is opened. `AdmittedArchive::copy_entry`
  gives ZIP/7z/TAR the same one-member route the game-archive index already
  had, so an unrelated corrupt ZIP or 7z payload cannot fail the selected image
  or the metadata listing. A non-solid 7z abandons every unrelated block without
  decoding or validating it and stops after the selected member; a solid 7z
  still decodes the entries that precede the selected one, then stops. An
  over-budget selected member is sniffed from a 148-byte header prefix, and the
  prefix writer refuses further output, so the reader stops instead of copying
  the member to EOF.
- DDS: declared width, height and pixel area are checked before the mip chain
  length, so a header-only oversized BC1 file is `ImageTooLarge`, not `Corrupt`.
- 16-bit PNG: every 16-bit source is budgeted as RGBA16 (8 bytes per pixel)
  whatever its channel count, because the decoder may expand it and no safe
  channel parse exists. An over-budget source is `LimitExceeded { ImageBytes }`
  before decode; an in-budget source decodes and is normalized to 8-bit RGBA
  PNG, never `Corrupt`.
- CSP: `img-src` is `'self' data:` in both policies for the preview dialog's
  `data:` image; no remote image source is allowed.

## D02.2 follow-up blockers

- Cache-first previews: when `index_id` has a remembered review, `file_preview`
  compares the live manifests before deriving a live scope with `current_scope`.
  An unrelated addition that makes the live targets conflict is `StalePlan`; it
  can no longer surface `InvalidPath`. Exact reviewed-file removal stays
  `Missing`, a revision/rule change stays `StalePlan`, and only an uncached
  review runs the normal `current_scope` then remember route.
  Witness: `unrelated_conflict_after_cache_is_stale_not_invalid`.
- 7z one-member reads: `SevenZState` keeps the parsed archive and source, and
  `copy_entry_within` resolves the selected member's block from the metadata and
  opens only that block with `BlockDecoder`. A damaged earlier independent block
  is never decoded. Inside a solid block only the preceding entries in that
  block are decoded, then the read stops after the selected member. The block
  decoder for this selected-member path runs one thread: a multi-threaded LZMA2
  decode returns whole work units and would decode or buffer chunks after the
  selected member, while the full-archive `stream_entries` pass keeps the
  available thread count. The declared
  size of those preceding entries is checked against the caller's prefix budget
  before the decoder opens; over budget is `LimitExceeded { FileBytes }`, which
  the image route reports as `LimitExceeded { ImageBytes }`. The selected
  member's declared-size and CRC checks are unchanged.
  Witnesses: `solid_sevenz_selected_image_skips_damaged_earlier_block`,
  `solid_sevenz_decodes_preceding_entries_in_the_selected_block`,
  `solid_sevenz_mt_selected_image_ignores_large_trailing_member`,
  `solid_sevenz_prefix_over_budget_refuses_before_decode`, plus the existing
  non-solid witness `non_solid_sevenz_selected_image_skips_corrupt_unrelated_block`.

## Residuals

- Packed image rows use a ZIP container and a BA2 v1 DX10 texture member.
  `ba2_texture_member_image_preview` is the BA2 witness: the archive
  normalizer's synthesized standard header (dwCaps at 108, dwCaps2 at 112)
  decodes to an 8×4 PNG, so the offset check no longer rejects a valid
  standard-header texture member; malformed or truncated members are still
  `Corrupt`. BSA texture members are still not exercised.
- The single-member packed route is asserted for ZIP and for a non-solid 7z
  with a corrupt unrelated block. TAR uses the same `copy_entry` seam but has no
  corrupt-unrelated-block witness. The non-solid 7z witness damages a stored
  earlier block's payload, which the previous skip path also never read; the
  witness that an earlier block is not opened at all is the multi-block solid
  archive `solid_sevenz_selected_image_skips_damaged_earlier_block`. A synthetic
  non-solid archive whose earlier block fails decoder construction was not
  built: it needs malformed block metadata that admission still accepts, and no
  generator for that shape is available. The solid LZMA2 witness
  `solid_sevenz_mt_selected_image_ignores_large_trailing_member` encodes
  independent multi-threaded chunks and puts a 24 MiB trailing member after the
  selected PNG; it asserts the selected 4×3 preview, but it cannot observe the
  old read-ahead by itself, because multi-threaded decoding of the trailing
  chunk does not fail that preview. The one-thread decoder is the contract, not
  an assertion that the trailer was left unread.
- The 16-bit budget is conservative rather than channel-aware: RGB16, gray16
  and a 16-bit source with a tRNS chunk are all charged 8 bytes per pixel even
  where the decoder would allocate less. A generator that emits RGB16+tRNS is
  not available, so the budget fix, not a tRNS-specific fixture, is the witness.
  In-budget 16-bit sources still normalize to 8-bit RGBA PNG.
- The `image` DXT1 path is RGB-only: DXT1 1-bit alpha decodes opaque, and edges
  not divisible by 4 are refused rather than padded.
- Not opened from Data/Conflict yet; the preview route has no entry point in
  those views.
- Zoom/pan/fit are untested presentation; the frozen contract is the rendered
  image, its accessible label, dimensions and typed reasons.
- An incompressible 4K BC1 texture can exceed the 8 MiB encoded budget and is
  refused rather than downscaled.
- A preview does not verify the source against the reviewed digest; a same-path
  byte swap is a fresh read (D02.1 residual, unchanged).
