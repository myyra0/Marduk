# Game support refactor: packet ledger

Progress and rulings only. Proof lives in the frozen tests, contracts and
`docs/research/` records.

| Packet | Status | Evidence |
|---|---|---|
| P1 — Stage 2 audit | Complete | Read-only audit at `68094f9`: `title_capabilities` 4/4, `games_catalog` 2/2, `m2_settings` 35/35, `m3_openmw_route` 5/5, `m3_openmw_route_safety` 6/6. Port is faithful for the two built-ins; deltas below. |
| P2 — Independent typed engine routes | Dispatched | Closes: managed mode derived from deploy instead of launch; settings availability keyed on deploy; `plugin_file` empty-string panic path; no injectable matrix oracle. `m3_openmw_route` oracle sha256 `bbd7ca1c…`, strengthened (not weakened) so the OpenMW settings blocker code is pinned to `UnsupportedTarget`; `plugin_file` now keys on the plugin capability alone, the INI prerequisite staying with `selected_settings_paths`, and the generic settings blocker message no longer names Steam or one title. |
| P3 — Checked layout, marker and Steam identity | Pending | Marker groups/alternatives, nested vs install-as-data, multiple Steam IDs/libraries. |

## P1 findings carried forward

- `deploy.rs` derives `physical`/`managed` from the deploy capability, not each
  capability independently; `config_only_game` conflates `Config` with `None`.
- `installations.rs` gates settings availability on deploy kind and embeds an
  OpenMW-specific blocker in generic code.
- `settings.rs` treats an empty `plugin_file` as a path and can panic for a
  title pairing INI settings with a content list.
- The low-level config writer still validates against a title-named constant
  rather than the descriptor filename.
- The dispatch guard omits `app/src-tauri`, matches quoted literals only and
  hardcodes keys; it does not yet enforce the claim it documents.
- `MORROWIND_OPENMW_KEY` is public only to serve one workspace module.
- No injectable title means the capability matrix is tested only through the
  two real titles.
- First-Steam-ID-only narrows `stores()` without a two-ID witness.
- The INI-less profile baseline change has no test pinning either outcome.
