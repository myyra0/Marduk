# M3-Y03: reviewed local tool runs

**Status:** Frozen by Y03 for the first inert positional xEdit-style tool. The
pinned Linux run is the witness. Native Windows participant observation is not
qualified in this slice: on a platform without a qualified tool-run route,
Preview refuses with `UnsupportedTarget` and no process is started.

The packet and its oracle are [Y03](../superpowers/plans/m3/platform-and-games.md#y03y04y05--local-tool-slices)
and `crates/workspace/tests/m3_tools.rs`. The tool family's pure command line
lives in `crates/games/src/tools/xedit.rs`; the process seam is
`crates/platform/src/process.rs`.

## Operations

`tool_preview` takes `installationId`, `atRevision`, an absolute picked
`executable`, `mode` (`interactive` or `quickautoclean_all`), a Data-relative
`marker`, an approved generated-output `destination` name and a `conflict`
choice (`refuse` or `replace`). It returns the reviewed plan:

| Field | Meaning |
|---|---|
| `planId`, `profileId`, `at` | The one-shot review and the profile revision Apply rechecks. |
| `executable`, `executableSha256` | The exact absolute file and its reviewed bytes. |
| `argv` | `argv[0]` is the executable; every other element is positional. No element is re-parsed by a shell. |
| `workingDirectory` | The executable's own directory. |
| `environment` | The complete environment: exactly `PATH=/usr/local/bin:/usr/bin:/bin`. Nothing is inherited and the client cannot add variables. |
| `dataRoot`, `marker` | The reviewed installation Data root and the one input marker it reads. |
| `stagingData` | The app-owned Data view the tool receives through `-d:`; it does not exist until Apply. |
| `outputRoot`, `artifact` | The reviewed generated destination and the one promoted name, `xedit-output.esp`. |
| `collision` | `clear`, or `replace` when the destination holds a file and that choice was reviewed. |

Preview performs reads only: no directory, file, reservation or process. A
`refuse` review of an occupied destination fails with `TargetCollision`; the
`replace` form names the existing object in the plan and is still rechecked at
publication.

`tool_apply` takes `installationId` and `planId`, consumes the one in-memory
plan, and returns the executed `argv`, `workingDirectory`, `environment`, the
promoted `artifact` with its `sha256` and `len`, and `stagingRemoved`.

## Command rules

The reviewed command is the executable plus one positional `-d:` argument for
the staging Data view. QuickAutoClean prepends `-quickautoclean` and appends
`-autoload -autoexit`, in that order. There is no script directory, user
argument, download, automatic install, PATH search, remote lookup or shell.
A relative executable or Data path is never resolved.

## Apply order

1. The recorded installation is still selected, the recorded profile is still
   selected and its revision token still matches `at`.
2. The executable path is still absolute and a regular file; its identity,
   length and SHA-256 still match the plan.
3. The reviewed marker still resolves under the installation Data root and
   still matches its recorded length and SHA-256.
4. A fresh app-owned staging directory is created. The marker is copied into
   `staging/Data` through the checked copy helper and must match the reviewed
   length and digest. No other Data file is exposed.
5. The tool runs once with the planned argv, working directory and environment
   in its own process group.
6. The direct child's exit code must be `0`, and no process may remain in its
   process group.
7. The named artifact must exist as a regular file in the staging Data view.
8. Only that artifact is published to `outputRoot` through the checked effect
   path: copy to a unique staging name, verify the copied length and digest,
   then publish without replacing an existing name unless `replace` was
   reviewed, and reread the destination. Every other file the tool wrote stays
   in the discarded staging view.
9. The staging directory is removed. A failure to remove it after a verified
   publication is reported as `stagingRemoved: false`; it does not turn a
   complete publication into a failure.

The reviewed executable, the installation Data root and every other generated
destination are unchanged by a successful run.

## Refusals

| Condition | Code | Effect |
|---|---|---|
| Executable absent, not a regular file, or not executable | `MissingPrerequisite` | No plan, no process, no download or substitution. |
| Executable or marker path relative or malformed | `InvalidPath` | No plan. |
| Unknown mode token | `InvalidRequest` | No plan. |
| Destination name invalid | `InvalidName` | No plan. |
| Destination artifact occupied on a `refuse` review | `TargetCollision` | No plan. |
| Plan, selection, profile token, executable identity/digest or marker digest changed | `StalePlan` | No process, no promotion. |
| Direct child exits nonzero or on a signal | `ToolFailed` | No promotion. |
| Direct child exits 0 but the artifact is missing or not a regular file | `ToolFailed` | No promotion; exit code is not artifact evidence. |
| A process remains in the child's process group after the direct child exits | `ToolFailed` | No promotion; staging is retained so the live tree is not pulled out from under. |
| Publication fails or the destination holds different bytes | `Io` / `TargetCollision` | The reviewed bytes are never reported as published without a reread that matches. |
| No qualified native tool-run route for this platform | `UnsupportedTarget` | No process. |

A missing binary is a prerequisite, never a download, an auto-install or a
same-named substitute from another directory. Only an explicitly picked
absolute local file is accepted; a tool registry and lookalike tool profiles are
not part of this slice.

## Adapted behavior

The argument shape follows the legacy xEdit route: the Data path as a positional
`-d:` argument, QuickAutoClean's `-quickautoclean` and batch `-autoload
-autoexit` switches, and the tool's own directory as the working directory.
Legacy saved changed plugins back to their owning staging mod and new or
vanilla-owned plugins to `[Overwrite]`; this route instead gives the tool a
private app-owned Data view and promotes only the one named artifact to the
reviewed generated destination. Prefix translation, script directories, extra
launch arguments and per-plugin persistence are not part of Y03.

## Availability

Linux is the frozen witness for the pinned inert run. The Windows route has no
recorded runtime result and is not claimed; a Windows implementation needs its
own participant observation and a native run row before the capability is
`available` there.
