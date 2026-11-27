# M3 limitations and unproven claims

**Status:** live register for the M3 offline-parity milestone. A row here is an accepted limitation or an
unproven configuration, not a claim of support. Close a row only with the named evidence recorded in
`docs/research/`. Rows move here from the execution ledger; the ledger is not proof.

| Item | Kind | Impact | Closure |
|---|---|---|---|
| Native Steam/Skyrim under a Valve Proton alias (D-16) | not run | appinfo/route logic is synthetic-tested; no packaged Skyrim SE launch under a Valve-supplied Proton runtime or live Steam handoff | installed run on the recorded Linux Steam/Proton configuration |
| USVFS diagnostic `live_child_is_listed_as_a_participant` | crash / candidate runtime issue | the packaged private-view route passes 11/11, but the standalone diagnostic crashes `0xc0000005` while listing x64/x86 `cmd`/`ping` children; it is excluded from the gates | X05 root-cause and a fixed or retired diagnostic |
| RAR admission (D-12) | blocked | no decoder ships. Libarchive 3.8.11 fails solid RAR4 and accepts some corrupt stored payloads; `rars` 0.13.1 decodes all four Linux variants but silently shortens a RAR4 name at NUL and accepts a malformed RAR5 redirection. Windows not run for either | strict reader/API or an approved dependency; then Linux+Windows matrix and publication oracle |
| Undeclared bundle and multi-mod archives | blocked variant | I02 refuses archives with `variant-` or Data-root multi-folder shapes rather than synthesizing children; only FOMOD/BAIN are recognized. Plain import owns undeclared archives | approved title/layout declaration marker (Y01) plus the frozen witnesses |
| Requirements view in File Index | deferred | the DTO/UI has no checked local-requirements feed; the desktop shows none rather than an empty “complete” claim | B01 produces local requirement metadata and the desktop consumes it |
| Profile-group settings and outputs (P02.4) | accepted | accepted on Linux synthetic evidence; group settings, adoption receipts, recovery and plugin seeding pass the frozen suite. See the two residuals below | closed for P02.4 |
| P02.4 interrupted nested copies | accepted residual | rollback restores file bytes but can leave empty directories it cannot prove it owns | none planned |
| P02.4 Windows verification | unverified | group settings suites are Linux synthetic evidence; no Windows run exists | Windows evidence before platform qualification |
| Installer preview plans survive only the workspace session | residual | a previewed installer plan cannot be applied after a workspace reopen; a fresh review is required | not planned for M3; pending moves remain durable in storage |
| Installer header-only profile edits after restart | residual | storage binds the modlist token/files seal, not the profile header; a restart hides a name/hidden/locked-only edit from resume. Apply still revalidates the recorded token/seal | not planned unless header fields become installer-relevant |
| FOMOD open saves then immediately resumes | residual | two document writes to obtain the initial evaluated view; a failed resume closes the draft but leaves its archive sibling | not planned; cleanup is explicit |
| `installer_get` does not re-evaluate | residual | returns the evaluated session view; update/preview perform visibility and header checks | not planned; apply revalidates storage bindings |
| BAIN option labels are rewrapped from folder names | residual | numeric prefixes are stripped by the adapter and re-added for display | accepted presentation detail |
| FOMOD parser: duplicate flags later-wins; XML 1.1 refused; exotic predicate decorators fall back to plain import | residual | ordinary archives install; the listed shapes are refused or normalized conservatively | widen only with a source-backed witness |
| P02 pending-Move edges | residual | a Copy INSERT failure after publish can leave an unregistered folder (never adopted/deleted); a crash between intent and copy leaves a receipt that Finish reconciles as stale; Finish locks only the source; the plan fingerprint refuses tampering but is not adversarial | accepted ordinary-use boundary; no stronger claim |
| P02 transfer `kind` marking on Complete/Finish | unreachable | storage refuses group transfer targets, so the branch cannot run today | retained defensively |
| Same-privilege directory swaps | accepted limitation | C01 cleanup verifies identity/containment but a same-privilege rename between final syscalls is outside the guarantee | out of review scope |
| C01 exclusion undo is session-local | residual | the index DTO has no excluded-sources field; Include works across tabs but is lost on restart/profile switch while the exclusion rule persists | add an authoritative excluded-sources read when the DTO changes |
| C01 same-profile non-order revisions require explicit Reread | residual | reinstall/manifest-only changes do not change the order/enablement fingerprint; writes remain protected by scope/index IDs | accepted display behavior; explicit reread |
| C01 desktop override block is process-local | residual | a restart loses the client-side Deploy/Play disable; the backend still refuses the action | client cache only; backend is authority |
| C01 edit dialog unmounts on detail-tab switch | residual | switching away from Data closes an open edit dialog; no write is lost | accepted for M3 |
| C01 duplicate `profileFingerprint` helper | quality debt | `DetailPanel` and `ModInfoDialog` carry identical copies; one can drift | extract to `data/model.ts` when next touched |
| C01 edit-dialog parent-error test gap | test gap | the dialog’s parent-index error path is not tested; the self-read error is | add with the next dialog change |
| Native Windows real-game rows for M3 local-library paths | not run | Windows workspace/file-edit/Tauri/packaged-view suites pass; no real installed game, Steam library or tool | installed native run |
| Output promotion is data-only | implemented boundary | settings captures are listed but refused for mod publication; only `data` can be promoted | widen only with a role-specific publication rule |
| Promotion does not take the deployment lease | residual | promoting into a currently deployed mod swaps the library inode; the installed copy keeps old bytes until redeploy | accepted; explicit `replace` |
| Promotion plan is one-shot | residual | Apply consumes the plan even on refusal; a retry needs a fresh Preview | accepted |
| Output success classification after a Windows post-move failure | untested | the branch is only reachable on Windows after a successful move; no fault seam exists, so no run | native Windows run |
| Windows native capture/promotion | not run | frozen promotion tests use the inert wrapper; USVFS capture rows are gated | native Windows run |
| X03.1 deep-tail collision scan | quality debt | the preview collision scan is quadratic in path depth; no ordinary failure | optimize when the root code is next touched |
| X03.1 extra negative root table | test gap | missing-only, wrong-reason and duplicate-route cases are not separately pinned | add with the next root-contract change |
| B01 plugin sorting is rule-input-only | implemented boundary | no LOOT masterlist corpus ships; sorting consumes explicit local unconditional plugin pairs. The pinned Skyrim SE masterlist is CC0-1.0 if a subset is later approved | corpus evidence/`docs/research/m3-loot-rules.md` |
| B01 duplicate eligible plugin records | residual | a later eligible record with a duplicate canonical name wins the eligible map; only the slice’s first occurrence seeds a new row. Same-name mod collisions are outside the reviewed-winner contract | separate identity-collision rule |
| B01 enabled ineligible plugin row | residual | an already-enabled ineligible row neither joins the graph nor satisfies masters; it is preserved as supplied | accepted input preservation |
| B01 `validate_order` tolerates an absent-name row | residual | checking a supplied sequence does not prove every row has facts; checked Apply (B01.3) is the write gate | B01.3 publication |
| B01 sort tie input order | documented precondition | new candidates take tie indices from the caller’s inventory order; a different order yields a different proposal | caller contract in `propose_order` |
| B01.3 cross-group sort rules | intended behavior | [MO2-style clamping](../research/m3-loot-rules.md#determinism-and-publication) is silent; regular-before-master rules do not produce a warning or refusal | none planned |
| B01.3 sort seals | residual | the seals do not fingerprint `Skyrim.ccc`, plugin header bytes or `file_rules.json`; Apply recomputes from current inputs and can proceed after edits that still yield the same rows and seals | accepted for the checked local sort |
| B01.3 sort verification | Linux only | sort suite results are Linux synthetic evidence; `m3_settings_sort` is Linux-gated and native Skyrim SE publication has not been exercised | Windows verification and an installed-game run |
| Game archive variants accepted | implemented boundary | indexing covers BSA v104 and v105 (stored/zlib; v105 LZ4 frame) and BA2 v1 GNRL (stored/zlib) and DX10 (stored/zlib). Other BSA/BA2 versions return `UnsupportedVersion`; other BA2 containers `UnsupportedContainer` | widen only with independent frozen specimens |
| BA2 DX10 texture formats | implemented boundary | only BC1_UNORM (DXT1) with width and height ≤ 16384 is reconstructed as DDS; other header-field variants return `UnsupportedEntry`; non-contiguous or incorrect mip ranges return `CorruptEntry` | per-format frozen specimens and DDS reconstruction rules |
| Game archive packing | out of scope | B01.2 is read-only; no BSA/BA2 writer, so local pack/unpack is not offered | only with an independent golden parse plus round-trip fixture |
| Game archive entries feed the index only | implemented boundary | indexing never synthesizes loose-file effect plans from a packed index; deployment still uses loose files or a future adapter | separate packed-source deploy method |
| B01.3 packed inventory attribution | caller precondition | archive sources are expected under `Data`; flat `PackedEntry` rows have no member/mod attribution, which is retained in `archives`. Rejected sources carry an [`ArchiveDiagnosticReason`][archive-diagnostic] | discovery must supply Data sources and preserve attribution |
| B01.2 Windows native run | unverified | the LZ4 path uses the `lz4` crate 1.28.1 wrapping liblz4 1.10.0; Linux passed, Windows native build/run is not yet recorded | Windows CI/test-VM evidence |
| BSA folder-block layout | implemented boundary | folder blocks must be contiguous and in record order; third-party repackers that only honour offsets are refused as `InvalidContainer` | independent repacked specimen that passes the contiguity check |
| BSA embedded names | implemented boundary | an embedded name must agree with its folder and file records, otherwise the entry is `CorruptEntry` | none planned; disagreement is corruption |
| BSA flag bits | implemented boundary | unsupported flag bits are refused as `UnsupportedContainer` | widen only with a frozen specimen that exercises the bit |
| Game archive specimens | unverified | every BSA/BA2 specimen is synthetic; no independently game-produced archive has been verified | inspect and freeze game-produced archives, then record the result in `docs/research/` |
| LZ4 I/O error classification | tested by shape only | frame errors map to `CorruptEntry` and other I/O kinds to `ArchiveError::Io`, but no fault-injection test exists because the reader has no injectable disk-error seam | add a seam only if a real misreport is observed |
| BA2 DX10 tile mode | implemented boundary | only tile mode `8` (PC) is accepted; mode `0` and every other Xbox-tiled value return `UnsupportedEntry`, because a PC DDS must not be reconstructed over swizzled data | widen only with a frozen swizzle-aware reconstruction rule |
| Game archive limits | documented precondition | `ArchiveLimits = ZipLimits` is caller-supplied and has no game-archive default; the M1 limit of 10 000 entries is below what real archives can contain, so the future consumer must supply per-title limits before wiring archive discovery | per-title limits in the archive discovery consumer |
| liblz4 and lz4 notices in packaged builds | unverified | both notices are present and listed in the Tauri bundle resources, but no packaged build has been inspected | packaged-build inspection before distribution |
| P02 `group.toml` stat failure | residual | a stat failure reads as “not a group” (`InvalidRequest`); schema/document read failures propagate. A temporarily unreadable marker can classify a group as an ordinary profile | harden when the marker read is next touched |
| Desktop pending-transfer receipt delivery | deferred | workspace status JSON/CLI expose `pendingTransfers`; the typed desktop projection does not, because no desktop Finish flow exists | desktop Finish flow |
| X03.3 publication error keeps the member row | residual | any publication error on a `new` destination keeps its member row because the destination may already hold the reviewed bytes; the client reviews the failure | accepted one-shot design |
| X03.3 explicit `replace` discards destination bytes | residual | a `replace` promotion overwrites a destination edited after Preview; the pre-image is not retained by the promotion itself | documented in the contract; explicit user choice |
| X03.2 pre-v12 settings locator | compatibility boundary | a settings operation recorded before v12 can use the current locator only when it matches the recorded identities; otherwise it refuses | supported upgrade boundary |
| X03.2 GameRoot existing parents | scope boundary | GameRoot effects require already checked parents; the packet does not create game-root directory trees | future named-role packet if required |
| D-15 empty created `Data` parents | accepted residual | preview/Restore can leave empty directories; X03.2 did not implement directory cleanup | revised ADR 0012 and a Sol crash-cut oracle |

Windows packaged private-view route and the M3 file-edit/group/conflict suites are recorded in
`docs/research/m3-start-results.md`; they are not repeated here as claims.

[archive-diagnostic]: ../../crates/workspace/src/file_index.rs#L63
