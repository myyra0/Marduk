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
| `dataRoot`, `marker` | The reviewed installation Data root, spelled as it exists on disk (see [Data root spelling](#data-root-spelling)), and the one input marker it reads. |
| `stagingData` | The app-owned Data view the tool receives through `-d:`; it does not exist until Apply. |
| `outputRoot`, `artifact` | The reviewed generated destination and the one promoted name, `xedit-output.esp`. |
| `collision` | `clear`, or `replace` when the destination holds a file and that choice was reviewed. |

Preview performs reads only: no directory, file, reservation or process. A
`refuse` review of an occupied destination fails with `TargetCollision`; the
`replace` form names the existing object in the plan and is still rechecked at
publication.

The artifact name `xedit-output.esp` is reserved for the tool's result. A
reviewed marker with that name is refused at Preview: publishing the staged
input as output would let a tool that writes nothing pass as if it produced the
artifact. The whole Data-relative marker spelling is compared case-insensitively
with the reserved name, so only the artifact name at the Data root is refused; a
marker in a subdirectory is a different file.

## Data root spelling

The game layout supplies a case-insensitive Data name hint (for example `Data`),
not a pathname to concatenate. Preview and Apply both reopen the recorded
installation/data pair through the platform binding and then list the bound
installation directory, accepting only the entry whose name equals the hint
case-insensitively and whose directory identity equals the verified `data`
identity from that binding. The resolved on-disk spelling is what `dataRoot`
reports and what the marker and staging paths are built from, so an installation
whose direct Data directory is named `data` on a case-sensitive volume works
without renaming it. A pair the binding refuses, or no matching entry, is
`MissingPrerequisite` at Preview and `StalePlan` at Apply. Two case-insensitive
cognates are ambiguous even when only one carries the verified identity, because
the binding refuses the pair; they are refused the same way.

## Staging limits publication, not the trusted tool

The tool runs as an ordinary child process with the user's filesystem
permissions. The private staging Data view limits what Marduk copies into the
view and what Marduk may publish from it; it is not a sandbox. A trusted tool
can still read or write any file the user can, including the installation Data
root and files outside the view. Only the named artifact is promoted, so the
review and the staging view bound Marduk's own effects, not the tool's.

`tool_apply` takes `installationId` and `planId`, consumes the one in-memory
plan, and returns the executed `argv`, `workingDirectory`, `environment`, the
promoted `artifact` with its `sha256` and `len`, and `stagingRemoved`.

## External file observation

The executable and the Data marker are files the application does not own, so
neither is observed through the app-owned effect gate. A narrow platform
observation applies instead, and Apply repeats it:

- The executable spelling is absolute; the marker is Data-relative and resolved
  under the installation Data root. Every component is opened without following
  a symbolic link. The leaf must be a regular file.
- The file is read once. Its filesystem identity, length and SHA-256 are
  reported only when the open object is unchanged across the read, so a file
  that grew, shrank or was modified in place during the read is refused.
- Ownership, group and link count are not constrained: an installed executable
  under a system directory may be root-owned and may be hard-linked, and both
  are accepted. Ordinary installed files are expected to be outside the user's
  ownership.
- A setuid or setgid mode is refused. The app-owned checks on effective-user
  ownership, exactly one link, filesystem flags and extended attributes do not
  apply here; they exist to prove objects the app itself created.

At preview, an absent, non-regular, non-executable or refused-mode executable
is `MissingPrerequisite`; a marker that cannot be observed is also
`MissingPrerequisite`. At apply, a change to the executable's identity, length
or digest, or to the marker's length or digest, is `StalePlan`.

## Process supervision

The direct child runs in its own process group and with null standard input,
output and error. Apply waits for the direct child without a timeout and has no
Stop or cancel operation: a tool that does not exit keeps the reviewed run
open. After the direct child exits, the route observes the process group. A
group that is not empty is `ToolFailed`, whether the direct child exited zero
or not, and the private staging view is retained.

The route observes only the direct child and its process group. A descendant
that calls `setsid`, changes its own process group, or is reparented out of the
group cannot be observed by this route; what the picked tool starts and how it
behaves is trusted. The refusal above detects a remaining group member; it does
not prove that the whole tree has exited.

## Command rules

The reviewed command is the executable plus one positional `-d:` argument for
the staging Data view. QuickAutoClean prepends `-quickautoclean` and appends
`-autoload -autoexit`, in that order. There is no script directory, user
argument, download, automatic install, PATH search, remote lookup or shell.
A relative executable spelling is refused, and the marker is resolved only
under the installation Data root.

## Apply order

1. The recorded installation is still selected, the recorded profile is still
   selected and its revision token still matches `at`.
2. The executable path is still absolute and a regular file; a setuid or setgid
   mode is still refused; its observed identity, length and SHA-256 still match
   the plan.
3. The reviewed marker still resolves under the installation Data root, whose
   on-disk spelling is re-resolved and must still equal the plan, and the marker
   still matches its recorded length and SHA-256 under the same observation.
4. A fresh app-owned staging directory is created. The marker is copied into the
   staging Data view as a new app-owned file with mode 0600: only its bytes are
   copied, source ownership and mode are not reproduced, and the copy must match
   the reviewed length and digest or it is removed and the run is `StalePlan`. No
   other Data file is exposed.
5. The tool runs once with the planned argv, working directory and environment
   in its own process group.
6. The direct child's process group must be empty, and then its exit code must
   be `0`. A live group is `ToolFailed` with the staging view retained; a
   nonzero or signalled exit with a quiescent group is `ToolFailed`.
7. The named artifact must exist as a regular file in the staging Data view.
8. Only that artifact is published to `outputRoot` through the checked effect
   path: copy to a unique staging name, verify the copied length and digest,
   then publish without replacing an existing name unless `replace` was
   reviewed, and reread the destination. Marduk copies and publishes no other
   file; anything else in the staging view is discarded with it. The trusted
   tool can still write outside the view, including when the run succeeds.
9. The staging directory is removed. A failure to remove it after a verified
   publication is reported as `stagingRemoved: false`; it does not turn a
   complete publication into a failure.

On a successful run, Marduk's own effects leave the reviewed executable, the
installation Data root and every other generated destination unchanged. The
trusted tool runs with the user's permissions and may write those or any other
file the user can, even when it exits zero and the artifact is published.

## Collision at review and at publication

A `refuse` review of an occupied destination fails before a plan exists
(`TargetCollision`). A `replace` review records `collision: replace` and remains
a live decision at Apply: the review reserves no name, so publication replaces
whatever regular file holds the reviewed artifact name at that moment, through
the displacement-preserving exchange, and rereads it. A destination reviewed as
clear but occupied when Apply publishes is `TargetCollision`; no name is
overwritten without the reviewed replace choice.

## Failure cleanup

No child was started (a relative program, a missing program or a refused spawn)
or the direct child exited nonzero with an empty process group: the private
staging view is removed. A failed observation, a process group that is still
not empty (after a zero or nonzero exit) and any unknown run error retain the
view, because removing it could pull a directory out from under a started tree.
A missing or non-regular artifact, a failure while staging the marker, or a
failure while publishing the artifact after a quiescent exit also removes the
view. When publication fails after the app-owned generated destination
directory was created, that directory may remain, empty; an empty destination
is not a published artifact.

## Refusals

| Condition | Code | Effect |
|---|---|---|
| Executable absent, not a regular file, not executable, or setuid/setgid; marker absent, non-regular or unobservable; Data root entry missing or ambiguous | `MissingPrerequisite` | No plan, no process, no download or substitution. |
| Executable spelling not absolute, or a malformed marker path | `InvalidPath` | No plan. |
| Reviewed marker names the reserved artifact `xedit-output.esp` | `InvalidName` | No plan. |
| Unknown mode token | `InvalidRequest` | No plan. |
| Destination name invalid | `InvalidName` | No plan. |
| Destination artifact occupied on a `refuse` review | `TargetCollision` | No plan. |
| Plan, selection, profile token, executable identity/length/digest or marker length/digest changed | `StalePlan` | No process, no promotion. |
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
