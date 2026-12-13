# ADR 0015: RAR import

**Status:** RAR import is off. `rars` is the reader candidate; a published release must pass qualification before it ships.

## What to keep

RAR should install like any other local mod archive. Follow MO2 for picking it or dropping it at a priority in the mod list. Retain legacy's ability to drop several archives and handle each separately. Reuse Marduk's existing review and Apply.

## Why the reader is blocked

[`rars` decoded old and new RAR formats in Linux tests](../research/m3-rar-admission.md#reader-matrix), including solid archives. But the [published 0.13.4 reader](../research/m3-rar-admission.md#rars-0134-2026-12-13) still accepts an incomplete RAR5 metadata record. The [upstream fix](https://github.com/bitplane/rars/pull/1144) adds an opt-in check at the point the reader detects it. The [reference-reader recheck](../research/m3-rar-admission.md#reference-reader-recheck) found that 7-Zip and legacy's normal listing path also accepted that same fixture.

Neither reference app's decoder setup is the decision here. libarchive failed the solid RAR4 tests and accepted some corrupt payloads. Embedding the 7-Zip or UnRAR RAR code would bring the additional restrictions described in the [license evidence](../research/m3-rar-admission.md#candidates-and-artifacts). Calling a separately installed utility is a different option, but still leaves the archive checks to Marduk.

## Decision

- Pin a published `rars` release that reports the malformed record to callers. Record the version, features and checksum. The current decision does not cover carrying a private patch or adding another parser.
- Use `default-features = false`. List and extract files; leave encryption, PPMd, writing and parallel decoding out of scope. In RAR4, the first NUL ends the stored name; validate the resulting name under the [local archive contract](../contracts/m2-local-archives.md).
- Before offering the format, include the required dependency notices and run the [RAR fixture matrix](../research/m3-rar-admission.md#reader-matrix) and import publication checks on Linux and Windows.

Waiting for a release can delay RAR support. Shipping the current reader without a correction would let this malformed input pass Marduk's checks.
