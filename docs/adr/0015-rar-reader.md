# ADR 0015: RAR admission through `rars`

**Status:** Accepted for dependency direction; implementation blocked on a qualified release.

## Context

RAR archives are common for Morrowind-era mods and part of the legacy catalogue.
No RAR reader ships today: libarchive fails solid RAR4 and accepts some corrupt
stored payloads; the RARLAB `unrar` wrapper carries a licence restriction that is
not compatible with GPL-3.0-only in-process distribution; 7-Zip carries the same
UnRAR restriction.

The owner approved qualifying `rars` (Apache-2.0) as the reader direction.

## Decision

- Adopt `rars` when a release makes an incomplete RAR5 extra-record tail a
  strict-mode error (or exposes it through a public damage signal). Do not pin
  `master`; pin the first qualifying release and record its exact version,
  features and checksum.
- Build with `default-features = false`; no encryption, PPMd, write or parallel
  features. The reader is list/extract only.
- RAR4 raw names are C strings. The format ends a name at the first NUL; UnRAR,
  WinRAR and `rars` agree. Treat that as the format's name identity and record
  it; it is not a decoder defect and does not authorize path traversal.
- Marduk owns admission: validated decoded names, strict member sizes, CRC on
  completion, header/member/total/workspace/dictionary limits, cancellation,
  and no publication before full-stream verification. The extractor is never
  trusted for naming.
- Add the dependency ADR notice bundle (Apache-2.0, `NOTICE`, and the
  `blake2s_simd` MIT text) and run the RAR fixture matrix on Linux and Windows
  before any availability claim.

## Consequences

- Until a qualifying release exists, RAR stays explicitly refused. The current
  0.13.1 release is not qualified: an incomplete RAR5 extra-record tail is
  silently accepted.
- If the release never lands, the fallback is to keep RAR unsupported or to
  scope a separate header walker as a new decoder project; neither is assumed
  here.
- Cost if this decision is wrong: RAR is unavailable longer than necessary, not
  a weaker safety guarantee. Shipping a decoder with silent malformed-tail
  acceptance is the failure mode this decision avoids.
