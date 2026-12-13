# ADR 0015: RAR import

**Status:** A pinned reader patch is used for RAR imports while [rars PR #1144](https://github.com/bitplane/rars/pull/1144) is pending.

## What to keep

RAR should install like any other local mod archive. Follow MO2 for picking it or dropping it at a priority in the mod list. Retain legacy's ability to drop several archives and handle each separately. Reuse Marduk's existing review and Apply.

## Why the reader is blocked

[`rars` decoded old and new RAR formats in Linux tests](../research/m3-rar-admission.md#reader-matrix), including solid archives. But the [published 0.13.4 reader](../research/m3-rar-admission.md#rars-0134-2026-12-13) still accepts an incomplete RAR5 metadata record. The [upstream fix](https://github.com/bitplane/rars/pull/1144) adds an opt-in check at the point the reader detects it. The [reference-reader recheck](../research/m3-rar-admission.md#reference-reader-recheck) found that 7-Zip and legacy's normal listing path also accepted that same fixture.

Neither reference app's decoder setup is the decision here. libarchive failed the solid RAR4 tests and accepted some corrupt payloads. Embedding the 7-Zip or UnRAR RAR code would bring the additional restrictions described in the [license evidence](../research/m3-rar-admission.md#candidates-and-artifacts). Calling a separately installed utility is a different option, but still leaves the archive checks to Marduk.

## Decision

- **2026-12-13:** Pin `rars` revision `20ccadb5e25a0bc2aaf9465fb3bb619f588104e8` with `default-features = false`. Replace the fork pin with a published release after it contains the strict check and passes the same tests. A fork pin requires Git access during dependency resolution and takes an explicit upgrade when upstream releases the fix.
- Accept single-volume unencrypted RAR through the [local archive contract](../contracts/m2-local-archives.md). The reader supplies the manifest and decoded bytes; Marduk supplies naming, limits, staging and publication. In RAR4, the first NUL ends the stored name. RAR5 file data needs a supported integrity checksum or hash.
- Keep the reader's Apache licence and public-domain decoder attribution, plus the MIT notice for `blake2s_simd`, in the desktop bundle. Record actual Linux and Windows results in the [qualification report](../research/m3-rar-admission.md).

The patch keeps metadata checks in the existing parser. A second parser would have to agree with that parser on every header and name before publication.
