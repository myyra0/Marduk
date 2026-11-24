# Deployment backends: packet ledger

Owner-approved plan [6b1658c](../superpowers/plans/2026-11-24-deployment-backends.md). This ledger records progress and rulings; proof lives in the linked `docs/research/` rows.

| Packet | Status | Predecessors | Model | Evidence |
|---|---|---|---|---|
| B00 | Accepted `136cbc5` | Owner approval | Controller | [baseline](2026-11-24-deployment-baseline.md), [ADR 0008](../adr/0008-hardlink-and-private-view-deployment.md), [contract](../contracts/m2-deployment-and-launch.md) |
| H01 | Accepted `8d8ff32`; review fixes `ea228c0`, `8d78ad8`, `363874e` | B00; G01 code; P01/I01 open | `opencode-go/deepseek-v4.1-flash#high` | [H01 evidence](2026-11-24-h01-hardlink.md) |
| V01 | Implemented `6573c60`; synthetic bound route accepted; real Skyrim/Proton/tool rows open | H01 accepted | `opencode-go/deepseek-v4.1-flash#high` | [V01 evidence](2026-11-24-v01-linux-view.md) |
| V02 | Upstream gate passed; runtime bundled `306c8bb`; connector dispatched | B00; V01 contract | `opencode-go/deepseek-v4.1-flash#high` | [USVFS build/tests](2026-11-24-v02-usvfs.md), [connector brief](../superpowers/plans/m2/v02-connector.md) |
| A01 | Not dispatched | H01, V01, V02; G01/P01/I01; visual gate | Not dispatched | — |

## Rulings

- Copy is not a selectable mode and never a fallback ([ADR 0008](../adr/0008-hardlink-and-private-view-deployment.md)). It stays an internal primitive.
- Windows Hardlink is deferred; no code or stub ([backlog](../backlog-deferred.md), D-13).
- H01 keeps the deploy stage as the recorded working source (frozen oracle), so the public name stays `nlink == 2` while the generation is active. Restore reclaims its undo link after finalize, returning the target to `nlink == 1`. A crash between restore finalize and reclaim leaves `nlink == 2`; the next preview refuses and does not auto-repair. Reclaim failure is a residual, never a rollback.
- H01's generic checked route keeps the `nlink == 1` guard; link-aware observation is only used with a proved sealed stage alias.
- H01 was reviewed by the controller as an independent pass (not the writer). Findings: pre-existing two-link originals were accepted; restored targets kept two links; Windows gating was missing. All three were fixed and re-verified.
- V02's upstream build/test gate is recorded separately from Marduk activation. A built DLL or `TRUE` return is not activation evidence.

## Open inputs and residuals

- P01 (editable profile folders) and I01 (archive installation) are not accepted in this checkout, so H01's settings/Steam rows, V01's profile output role (currently `app_data/runtime/<profileId>/`) and A01's installed acceptance remain open. This is recorded, not claimed.
- No real Skyrim SE installation, Steam/Proton launch or Flatpak route was exercised.
- The Windows VM ran `cargo test --workspace --locked` at `8d8ff32` with `TEST_EXIT_0`. This is a VM run, not the MSVC CI matrix row; ignored native-effect cases and a Windows hardlink route do not exist.
- `git push` was not possible from this session (no credentials). CI rows are therefore unrun; the local Linux and Windows runs above are the evidence.
- A transient H01 composed-cut failure during concurrent packet edits is recorded as an unexplained residual, not fixed.

## V01 review notes

- Frozen checks: 6 non-native (`private_linux`) and 4 native bwrap/bind checks pass on the Btrfs scratch. `private_launch_refuses_foreign_marker` was added after review; H01 files were untouched.
- Residuals recorded in [V01 evidence](../../research/2026-11-24-v01-linux-view.md): no real Skyrim/Proton/UMU/Flatpak run; `tool` executable unsupported (no tool registry); output role is `app_data/runtime/<profileId>/` pending P01; capture uses length+mtime against the prepared manifest; a child that creates its own session escapes the process-group proof; the local `flock` transient is serialized only in the test file; a post-finalize capture/remove failure is `blocked`, not retried automatically.
- The "profile A -> B" frozen case moves the installation selection because M1 has one profile; the record retains the launching profile/installation/revision. P01 must replace this with a real second profile.

## Next gate

- **V02 connector is the next packet.** The upstream USVFS build/tests pass, but no connector, storage mode, mapping proof or package exists. The remaining decision is where the pinned `usvfs_x64.dll`/`usvfs_x86.dll` and proxies live in the shipped package and whether those binaries are committed with the `licenses/` notices or produced by a documented build step. That is a distribution decision, not a code detail; do not add the DLLs to the repository before it is recorded.
- **A01 is blocked** on V02 (for the Windows route), P01/I01, and the owner-supplied visual gate. It cannot honestly remove Copy selection while Windows would have no supported mode.
