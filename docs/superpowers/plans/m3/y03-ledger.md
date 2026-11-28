# Y03 first local tool: packet ledger

Progress and rulings only. Proof lives in the frozen tests and contracts, never
in this ledger.

| Task | Status | Oracle | Worker | Verification |
|---|---|---|---|---|
| Y03 xEdit-style inert tool | Accepted at `bcace31` | `2fb9a5f`; `m3_tools` sha256 `d732acee…` | `opencode-go/deepseek-v4.1-flash#high`; Sol final review | `m3_tools` 18/18, `m3_overwrite` 9/9, `m3_multi_root` 5/5; full Rust 951 passed |

## Adapted behaviour

Legacy xEdit execution used positional `-d:<Data>`/`-quickautoclean` argv,
executable-parent cwd, and saved generated plugins to an owning staging mod or
the overwrite folder. Y03 keeps the positional argv and executable-parent cwd,
but runs only an explicitly picked absolute executable, stages a private Data
view, and publishes only the named artifact to an app-owned generated
destination through the checked output promotion path.

## Residuals

- Windows tool execution is unqualified (`UnsupportedTarget`); no native
  participant observation or availability row.
- No timeout/Stop: a tool that never exits keeps Apply open; a descendant that
  leaves the process group is unobservable (trusted-tool assumption).
- Staging is retained while a child may be alive; abandoned staging roots are
  not reclaimed by this slice.
- A publish failure after opening the generated destination may leave an empty
  directory; the artifact is never reported published.
- External observation refuses any symlinked path component (merged-/usr `bin`
  aliases are `MissingPrerequisite`).
- Root-owned-marker and ambiguous-identity refusals are code-level only for the
  privileged fixtures not constructible in the test lane.
- The tool runs unsandboxed with the user's permissions; staging limits what
  Marduk copies/publishes, not what the trusted tool can write.
