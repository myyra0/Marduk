# ADR 0015: RAR import

**Status:** RAR imports through the published `rars` reader. No fork pin.

**Amended 2026-12-13:** the incomplete-extra-record refusal is withdrawn. The file data and its checksum are intact in that case, and MO2, legacy, 7-Zip and UnRAR all read it. Requiring that check was stricter than both reference applications and had no safety effect. It is recorded as a tolerated residual in the [M3 limitations](../m3/limitations.md) register.

## What to keep

RAR should install like any other local mod archive. Follow MO2 for picking it or dropping it at a priority in the mod list. Retain legacy's ability to drop several archives and handle each separately. Reuse Marduk's existing review and Apply.

## Why this reader

[`rars` decoded old and new RAR formats in Linux and Windows tests](../research/m3-rar-admission.md#reader-matrix), including solid archives. It is Apache-2.0 and builds without encryption, writing or parallel features.

Neither reference app's decoder setup is the decision here. libarchive failed the solid RAR4 tests and accepted some corrupt payloads. Embedding the 7-Zip or UnRAR RAR code would bring the additional restrictions described in the [license evidence](../research/m3-rar-admission.md#candidates-and-artifacts). Calling a separately installed utility is a different option, but still leaves the archive checks to Marduk.

## Decision

- **2026-12-13:** Pin the published `rars` 0.13.4 crate with `default-features = false`. No Git dependency, fork or private patch.
- Accept an incomplete optional RAR5 extra record when the member data matches its checksum or hash. This matches the reference readers. Refuse truncated headers, missing integrity records, unsupported entries and checksum failures.
- Accept single-volume unencrypted RAR through the [local archive contract](../contracts/m2-local-archives.md). The reader supplies the manifest and decoded bytes; Marduk supplies naming, limits, staging and publication. In RAR4, the first NUL ends the stored name. RAR5 file data needs a supported integrity checksum or hash.
- Keep the reader's Apache licence and public-domain decoder attribution, plus the MIT notice for `blake2s_simd`, in the desktop bundle. Record actual Linux and Windows results in the [qualification report](../research/m3-rar-admission.md).

The earlier pinned patch is dropped. A second parser or a private fork has to track upstream on every header and name; tolerating one optional-metadata shape is the smaller rule.
