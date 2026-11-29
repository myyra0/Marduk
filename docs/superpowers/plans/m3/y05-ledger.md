# Y05 content flag and groundcover edits: packet ledger

Progress and rulings only. Proof lives in the frozen tests and the linked
`docs/research/` rows, never in this ledger.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| Y05 Bethesda ESL flag | Accepted at `9dce99e` | `1f32b6d`; `bethesda_content` sha256 `a5e88d20…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | games 19 + 2; exact flag word only; recoverable publication; shared ModId skipped |
| Y05 OpenMW groundcover | Accepted at `9dce99e` (native config route residual) | `1f32b6d`; `m3_content_edits` sha256 `9e9206b1…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | content edits 9; explicit/inherited; `content=`/`groundcover=` separation; checked profile document; selected-profile binding |

## Adapted behaviour

- Legacy extended its plugin menu with an in-place ESL flag write and delegated
  FormID safety to libloot. Y05 keeps the byte-level rule but returns complete
  replacement bytes, skips ineligible/unproven plugins, and publishes through
  the recoverable C01 file-edit journal.
- Legacy persisted OpenMW groundcover as a profile classification separate from
  inherited config and emitted `groundcover=` outside `content=`. Y05 keeps that
  separation as a checked profile document plus a pure config emitter.

## Residuals

- Native `openmw.cfg` emission now exists as the accepted Y01 writer slice
  (`e6877bb`): managed-line rewrite plus checked publication to a caller-supplied
  config path. The OpenMW game root, variant gate, deploy route and UI remain
  Y01; Y05 still emits only the profile classification.
- ESL eligibility parses supported TES4/GRUP records and validates local object
  IDs against the master count; a record set outside that walk is
  `EligibilityUnavailable` rather than compacted or edited.
- Shared `ModId` origins (including copied profiles) are skipped as `Shared`;
  edits never change bytes another profile reads.
- No Y05 UI/wire operation; the typed Workspace API is the contract.
- Windows-native evidence was not run; the rules are pure byte logic.
