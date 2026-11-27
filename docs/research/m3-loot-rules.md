# B01.1 — Local LOOT rule qualification

**Recommendation, 2026-11-27:** Keep Skyrim SE sorting rule-input-only. The
pinned upstream game data and shared prelude are CC0-1.0 and a reviewed subset
may ship alongside GPL-3.0-only Marduk. The full files are not suitable inputs
to the proposed adapter, and a mechanically filtered list is not a verified
game preset. Ship no corpus, LOOT application or libloot dependency in this
slice. This is a scope recommendation for the [B01 brief][brief], not parity
or a ruling to remove the remaining metadata workflows from B01.

## Sources and licences

| Source | Version and immutable evidence | Licence and disposition |
| --- | --- | --- |
| LOOT desktop application | [0.29.2, `0402143e211ee20352c10965fa1a36df5edc63d5`][app]; [source grant][app-source], [GPL text][app-license], [documentation notice][app-notice] | Application source is GPL-3.0-or-later (explicit source grant; the `LICENSE` text and short notice identify v3). GPLv3 can be chosen for compatible reuse. Software redistribution under v3 entails retaining applicable notices and the licence, marking changes, and providing Corresponding Source with object-code distribution as GPLv3 permits. The documentation notice is GFDL-1.3-or-later, no invariant sections or cover texts; reference it, do not import it under GPL. No application code, assets or binary selected. |
| libloot sorting library | [0.29.7 release, `c242698ea86a382998cd8d1c5329f26aea666867`][lib-release]; [metadata/sorting reference, `34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1`][lib], whose [manifest][lib-manifest] also declares 0.29.7 | GPL-3.0-or-later per manifest. Reference only; no binding, version or features selected as a dependency. Software compatibility does not qualify its dependency tree, ambient inputs or game-specific runtime behaviour. |
| Shared masterlist data | [LOOT prelude, `v0.29` at `3ae09f060500468d937f38bf23ffc40b2c950d13`][prelude]; [`LICENSE`][prelude-license] | CC0-1.0, as for the game data below. Common metadata, not a standalone game's list. |
| Skyrim SE game-specific data | [LOOT Skyrim SE, `v0.29` at `8374f45853188f9fcb2e45c5059ac93386ec5466`][sse]; [`LICENSE`][sse-license] | CC0-1.0. Candidate source for this title only; the branch is a metadata syntax version, not an installation/release identifier. |
| Other game-specific data (cross-checks, not substitutes) | [`loot/skyrim` `v0.29` at `2d65f851150a155998765446e8c7dc607eb4bd73`][tes5-license]; [`loot/oblivion` `v0.29` at `b3ffc84f6d730f6efb5083448d78611df16e8d78`][tes4-license]; [`loot/fallout4` `v0.29` at `4c7858a84bc65b34904b53c5e6252d3f6f9b1247`][fo4-license]; [`loot/falloutnv` `v0.29` at `79b2bb6db4ce560e8ecd80f66b375618d3e33405`][fnv-license]; [`loot/skyrimvr` `v0.21` at `f4840b450a39494f3c97489157e8ce8ac42d5686`][vr-license] | CC0-1.0 at the linked per-repository licence files. None qualifies as the Skyrim SE source or inherits its metadata syntax or applicability. No verdict for unreviewed games, old revisions or mirrors. |

[LOOT's versioning guide][versioning] explains syntax branches; the commits,
not moving branch tips, identify the audited data. CC0 waives the affirmer's
copyright and related rights to the extent possible, with an unconditional
public licence fallback, including commercial redistribution and adaptation.
It imposes no attribution or copyleft condition; retain exact provenance and
CC0 identification in a future bundle rather than claiming the upstream data
is GPL-only. CC0 does not license trademark or patent rights or clear
third-party rights. It covers the pinned rule data, not the linked mods,
downloads, plugins or executables. The app's request to avoid distributing
unofficial masterlists is an appeal, not a CC0 condition.

Raw upstream files inspected for this report (SHA-256 of bytes as served,
not hashes of Marduk inputs):

| Repository at the pins above | File | Bytes | SHA-256 |
| --- | --- | ---: | --- |
| `loot/skyrimse` | [`masterlist.yaml`][sse-data] | 1,122,169 | `567e3cc3aff2d596b37f67dbdac61f10031821f0fdd303f4cd38622d76cefbe2` |
| `loot/prelude` | [`prelude.yaml`][prelude-data] | 173,654 | `d766b2d98565c2147bfeedf8df8385aae1c32731fc0b14b1bdb1ee54d1729711` |
| Both | `LICENSE` (identical bytes) | 7,048 | `a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499` |

## Metadata boundary

LOOT's [YAML format][yaml] uses `plugins`, `groups`, `globals`, `bash_tags`
and optional `prelude` substitution. Plugin selectors can be literal names
or case-insensitive whole-name regexes; matching entries merge. Shared YAML
anchors and aliases and the external prelude can carry rule semantics. The
pinned Skyrim SE file contains these constructs as well as group memberships,
conditions, requirements and message/cleaning metadata; the pinned prelude
itself has conditional data. Stripping conditions can reverse an intended
decision; dropping group membership or dropping conditional rules can lose
ordering decisions with no visible error.

| Feature | LOOT meaning | Fit for explicit local data |
| --- | --- | --- |
| [`after` / load-after][plugin] | A plugin's `after: [A]` puts `A` first if it participates; it is not required to be present. File entries are exact and can be scalars or mappings. No plugin `before` or `load-after` YAML key in the pinned schema: “load after” describes `after`. | Start with unconditional exact plugin pairs only. Normalize `B` with `after: [A]` to `OrderRule { before: A, after: B }`; a Marduk “A before B” entry is the same pair. Use typed pairs as the input contract; if accepting a narrow YAML input, allow only `plugins[].name` and `plugins[].after` with literal scalar names, and reject the whole document on unsupported syntax. Do not advertise raw LOOT masterlist/userlist import. |
| [`groups`][group] and plugin `group` | Case-sensitive group names; one group per plugin, with `default` if omitted. Group `after` is a transitive relation; unknown groups and group cycles are errors. LOOT expands group ordering to applicable plugin edges with cycle avoidance, not simply unconditional pairwise hard edges. | Not in the first slice. A separately reviewed explicit group DAG over known plugins is possible, but needs defined conflict rules and tests. Do not flatten groups into hard edges and call the result equivalent. |
| [`req` requirements][plugin] | File presence check plus ordering edge for a participating required plugin. Missing requirements generate errors; they are not the same as TES4 `MAST` declarations. | A later exact-plugin-only subset can check reviewed presence and add a pair when both endpoints participate. Missing requirement needs a separate diagnostic and a reviewed Apply policy, not a fake header master, silent `after` or auto-enable. Define presence separately from activation. |
| [`inc` incompatibilities][plugin] | A present listed file generates an error; no order edge. | A later exact-plugin-only subset can diagnose presence using the same snapshot. No disable, removal or edge implied. |
| [`msg` and `globals`][msg] | Ordered diagnostic text, with `say`, `warn` or `error`, optional conditions, CommonMark, localized content and substitutions. | Unconditional plain text and severity can be inert diagnostics later; no order effect or permission to act. No raw markup, substitutions, active links or image loads in this slice. |
| [`condition` and `constraint`][file] | A [boolean condition][conditions] uses `not`, `and`, `or` and predicates. `condition` selects whether metadata applies; a file `constraint` further qualifies whether presence counts. Predicates can test installed/active state, regex paths, readability, file size, checksums, master flags, versions and executable properties. | No condition evaluator initially. If needed later, exact installed/active plugin predicates can use reviewed snapshot facts only; reject unsupported expressions, not treat them as always true or false. No arbitrary paths, regex scanning, version probing, checksums, prelude resolution, Bash tags, cleaning data or URLs in the accepted subset. |

For any external input, validate the title/variant and bound bytes, records,
nesting and expanded edges before sorting. Require unique definitions and
literal top-level plugin basenames under Skyrim SE naming rules; reject
ambiguous canonical plugin identities, self-edges, duplicate YAML keys,
tags, merge keys, anchors and aliases if YAML is offered. Deduplicate
normalized pairs. Resolve names against the reviewed inventory rather than
constructing paths from them. Metadata does not launch a shell, execute
plugin code, probe for executables, or fetch remote rules, prelude, links or
assets. No discovery (`PATH`, registry or another install), refresh, or
background replacement of a selected rule source.

## Determinism and publication

- **Inputs.** Use the exact selected installation and profile revision,
  its order bytes, inspected eligible winners and header facts, mounted
  vanilla/DLC records, and that installation's implicit five base masters
  plus `Skyrim.ccc`. Supply the selected rule bytes/digest and resolved
  source explicitly. A profile rule overlay can add normalized pairs;
  opposite pairs report a cycle, not an implicit last-writer override.
  If game-level fallback is offered, an explicitly empty profile override
  and resetting to the selected fallback remain distinct.
- **Edge admission.** [Current `propose_order`][order] uses ASCII
  case-insensitive identities and admits pairs only when both endpoints are
  eligible candidate rows: disabled rows participate with their existing bits
  preserved, while absent, stale, ineligible and fixed rows are excluded. A
  self-pair between candidates is reported as `Cycle`. The adapter should
  reject malformed/self rules before sorting and admit edges only between
  known eligible mod rows. Absent, stale or ineligible endpoints make optional
  `after` rules inapplicable, not missing-master errors. Implicit and mounted
  entries are fixed: a fixed predecessor for a mod needs no edge; a rule
  requiring a mod to precede a fixed entry is unsupported. Rules between
  fixed entries are outside this adapter.
  Keep TES4 header prerequisites separate. Missing/disabled header
  masters and actual cycles are proposal errors; rules grant no permission
  to auto-enable an explicitly disabled plugin.
- **Tie-break.** Current topological sort chooses among ready candidates by
  `(rank, supplied index, ASCII-folded name)`: full masters, light plugins,
  then regular plugins; only eligible rows take part, so no stale rank exists.
  Edges win over rank. Newly eligible candidates take the next supplied
  indices in inventory order and default enabled under existing inventory
  policy, not because of a rule; the proposal should show that change. Same
  reviewed inputs give the same proposal, independent of pair input order.
  This is not [LOOT's sorting algorithm][sort]: it does not recreate LOOT's
  separate graphs, record/archive overlap, group-cycle avoidance or
  position-pinning tie-break.
- **Missing data.** With no selected rules, show “header/variant rules only”
  and pass an empty slice. A missing, stale, unreadable or unsupported
  *selected* source fails preview visibly; do not silently substitute empty
  rules or a different profile's data. An accepted file containing no
  matching pairs is a valid no-metadata-edge result, not proof of mod
  compatibility.
- **Checked Apply.** Preview does not publish order or edit the rule file.
  Recheck the same profile, inventory, variant, current order and rule
  fingerprint at Apply. Verify admitted constraints against both the
  proposed order and the effective Skyrim output; refuse a rule the writer
  cannot represent. [`validate_order`][order] checks header edges, not local
  pairs, and [`generate_plugins_txt`][skyrim-rules] regroups managed masters
  ahead of non-masters. A regular-before-master pair can therefore look valid
  in preview and be lost on serialization if the adapter does not check it.
  Publish through [checked Workspace settings][settings]; do not change
  profile loose-file priority/winners. Diagnostics are distinct from Apply
  and do not authorize a rewrite of selected rule data.

## Corpus disposition and remaining gates

No derived corpus or corpus hash is proposed. The hashes above identify
upstream research inputs only. Official implicit order and header master
relationships already have Marduk inputs and would be redundant corpus
entries. A useful curated preset needs independently reviewed named mod
pairs for the exact Skyrim variant and evidence that no omitted condition
or group changes each pair's meaning. If a preset is commissioned, record
the source revisions and source rules, selection rationale, canonical
shipped bytes and digest, CC0 provenance, and exact-game witnesses. For
now users supply explicit local rule data of their choosing; raw LOOT
files are not a supported drop-in.

On Linux,
`cargo test --locked --offline -p marduk-games --test bethesda_content --test skyrim_se`
passed (12 Bethesda content and 2 Skyrim SE tests). The [synthetic content
tests][tests] witness pair order, flag ranking, missing/disabled masters,
cycles and unchanged loose-file winners. To qualify an adapter, freeze
additional witnesses for input permutation
and new-name ties; missing/stale/fixed/disabled endpoints; malformed,
unsupported and wrong-variant data; opposing pairs; a pair invalidated by
native serialization; preview/failed Apply preserving order bytes;
source replacement after preview; profile isolation and, if offered,
empty-override versus reset. Full LOOT parity (conditional metadata,
groups, overlap and complete diagnostics) and native Skyrim SE
publication remain unverified; this report is not runtime availability
evidence.

[app]: https://github.com/loot/loot/releases/tag/0.29.2
[app-source]: https://github.com/loot/loot/blob/0402143e211ee20352c10965fa1a36df5edc63d5/src/gui/qt/main.cpp#L1-L19
[app-license]: https://github.com/loot/loot/blob/0402143e211ee20352c10965fa1a36df5edc63d5/LICENSE
[app-notice]: https://github.com/loot/loot/blob/0402143e211ee20352c10965fa1a36df5edc63d5/docs/licenses/notice.rst
[lib-release]: https://github.com/loot/libloot/releases/tag/0.29.7
[lib]: https://github.com/loot/libloot/tree/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1
[lib-manifest]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/Cargo.toml
[prelude]: https://github.com/loot/prelude/tree/3ae09f060500468d937f38bf23ffc40b2c950d13
[prelude-license]: https://github.com/loot/prelude/blob/3ae09f060500468d937f38bf23ffc40b2c950d13/LICENSE
[prelude-data]: https://github.com/loot/prelude/blob/3ae09f060500468d937f38bf23ffc40b2c950d13/prelude.yaml
[sse]: https://github.com/loot/skyrimse/tree/8374f45853188f9fcb2e45c5059ac93386ec5466
[sse-license]: https://github.com/loot/skyrimse/blob/8374f45853188f9fcb2e45c5059ac93386ec5466/LICENSE
[sse-data]: https://github.com/loot/skyrimse/blob/8374f45853188f9fcb2e45c5059ac93386ec5466/masterlist.yaml
[tes5-license]: https://github.com/loot/skyrim/blob/2d65f851150a155998765446e8c7dc607eb4bd73/LICENSE
[tes4-license]: https://github.com/loot/oblivion/blob/b3ffc84f6d730f6efb5083448d78611df16e8d78/LICENSE
[fo4-license]: https://github.com/loot/fallout4/blob/4c7858a84bc65b34904b53c5e6252d3f6f9b1247/LICENSE
[fnv-license]: https://github.com/loot/falloutnv/blob/79b2bb6db4ce560e8ecd80f66b375618d3e33405/LICENSE
[vr-license]: https://github.com/loot/skyrimvr/blob/f4840b450a39494f3c97489157e8ce8ac42d5686/LICENSE
[versioning]: https://loot.github.io/docs/contributing/masterlist-versioning/
[yaml]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/file_structure.rst
[plugin]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/data_structures/plugin.rst
[group]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/data_structures/group.rst
[msg]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/data_structures/message.rst
[file]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/data_structures/file.rst
[conditions]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/metadata/conditions.rst
[sort]: https://github.com/loot/libloot/blob/34bd01dbd55eb2ba4c0d3976a95a4ab01c1cf2f1/docs/api/sorting.rst
[brief]: ../superpowers/plans/m3/platform-and-games.md#b01--bethesda-content-order-and-game-archives
[order]: ../../crates/games/src/bethesda/order.rs
[skyrim-rules]: ../../crates/games/src/skyrim_se/plugins.rs
[settings]: ../../crates/workspace/src/settings.rs
[tests]: ../../crates/games/tests/bethesda_content.rs
