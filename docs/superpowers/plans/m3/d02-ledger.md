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
