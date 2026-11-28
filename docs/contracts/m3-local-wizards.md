# M3-Y04: one exact named local wizard

**Status:** Frozen by Y04 for the `skse64` supplied-artifact wizard. The pinned
Linux filesystem is the witness. Native Windows and an installed game are not
qualified in this slice: on a platform without a qualified physical
game-root effect, Preview refuses with `UnsupportedTarget` and nothing is
written or started.

The packet and its oracle are [Y04](../superpowers/plans/m3/platform-and-games.md#y03y04y05--local-tool-slices)
and `crates/workspace/tests/m3_local_wizard.rs`. The exact release table lives in
`crates/games/src/tools/skse64.rs`; this contract states the rules and does not
restate the declared file names.

## Operations

`local_wizard_preview` takes `installationId`, `atRevision`, the exact `wizard`
token, an absolute supplied `artifact` directory, and the declared `version` and
`distribution`. It returns:

| Field | Meaning |
|---|---|
| `planId`, `profileId`, `at` | The one-shot review and the profile revision Apply rechecks. |
| `wizard`, `version`, `distribution` | The exact named wizard and declared release. |
| `runtime` | The game build the declared release is pinned to. |
| `gameKey` | The detected title of the bound installation. |
| `artifact` | The absolute supplied directory. |
| `artifactEntries` | Every declared supplied file, in release order, with its observed length and SHA-256. |
| `files` | The reviewed map, in release order: `role`, artifact-relative `source`, role-relative `target`, length and digest. |
| `state` | `absent`, `partial` or `complete` as observed at the destinations. |

Preview performs reads only: no directory, file or stage, no process, no
download and no substitution. The supplied artifact is the user's directory;
Marduk never removes it.

`local_wizard_apply` takes `installationId` and `planId`, consumes the one
in-memory plan, and returns the published `files`, `noOp`, `artifactKept` and
`stageRemoved`.

## Supplied artifact admission

The artifact must be an absolute directory. Exactly the regular files declared
by the reviewed release must exist at the declared artifact-relative paths. An
extra subdirectory is ignored and its contents are never installed; every other
regular file and every symbolic link is refused. Declared names are compared as
operating-system strings and unmatched entries are classified by file type, so
an extra non-UTF-8 directory is ignored too. A declared path that is a symbolic
link or another non-regular object is not a supplied file. One absent declared
file is `MissingPrerequisite`; an unreviewed regular file or symbolic link, or a
non-regular declared path, is `InvalidRequest`. A version or distribution
outside the reviewed table is `InvalidRequest`, never inferred from the supplied
names. A supplied file is read with external-file observation: exactly one read,
and its length and digest are reported only if the object is stable across that
read.

This is an artifact map, not a package identity claim. A same-version artifact
for another store is a different declared set and is refused; the supplied file
names and digests select nothing outside the declared release. Store detection
is not proven: the bound installation identity and the declared distribution
are recorded, and the exact declared set is what gates the write.

## Apply order

1. The recorded installation is still selected with the recorded binding
   revision and installation/data identities, the recorded profile is still
   selected and its revision token still matches `at`.
2. The game root is re-proved through the recorded installation identity, and
   the Data root through the bound installation/data pair. An active or pending
   deployment, or a binding whose ownership marker is not vacant, refuses before
   any stage or write; a deployment-owned target is never treated as installed.
3. The supplied directory still contains exactly the declared regular files,
   and every declared entry still matches its reviewed length and digest. A
   missing, extra or changed entry is `StalePlan`.
4. Every declared destination is observed against the presence the plan reviewed
   for that target. A reviewed-absent target is a create, a reviewed-identical
   regular file is skipped, and any other object or a changed presence is
   `StalePlan`. A destination may not change after review.
5. When every target is skipped, Apply returns `noOp: true` with no files, no
   stage and no write.
6. Otherwise an app-owned stage is created under the application data root. Each
   pending file is copied into it as a new app-owned file with mode 0600 and the
   copy is verified against the reviewed length and digest. A failed copy
   removes the stage and publishes nothing.
7. Only the pending targets are published, in reviewed map order, through the
   checked effect path: copy to a unique name in the destination directory,
   verify the copy, publish without replacing an existing name, and reread the
   destination. A created target is journaled immediately after its rename and
   before the directory sync and reread.
8. The stage is removed. A no-op reports `stageRemoved: true` because no stage
   was created. A failure to remove the stage after a verified result is
   `stageRemoved: false`; it does not turn a complete publication into a
   failure.

Marduk writes only the reviewed targets. The supplied artifact, the installation
Data root, the profile and every other game-root file are unchanged.

## Rollback

Apply maintains an in-process journal of the effects it published: role,
role-relative path, published length and digest, in publication order. A created
target is recorded immediately after its rename succeeds, before the directory
sync and destination reread, so a failure in either later check still has that
create in the journal. When a publication fails, every recorded effect is undone
in reverse order. A target this Apply created is removed only when it still
holds exactly the recorded bytes; a target that no longer matches is left in
place and reported, because it is not this operation's object to delete. Every
provable undo is attempted; the original failure is returned, and Apply never
reports partial success.

The witness forces the second publication to fail through the proof seam and
observes that the first published file is gone, the remaining map is untouched,
the supplied artifact is byte-identical, and a later review publishes the
complete map. A second witness fails immediately after the second rename and
observes that the just-created target is undone too. Undoing any effect that
cannot prove the recorded bytes is `RecoveryConflict` and retains the verified
stage, so the exact bytes remain available; this slice does not claim a
crash-recovery record for a process that dies between two effects.

## Rerun identity

Applying a release whose declared targets all hold exactly the reviewed bytes
is a no-op: it creates no stage, writes no file and does not replace a name. The
witness also pins a partial install: only missing files are published, and an
already-identical sibling keeps its inode and modification time. A destination
that holds different bytes, or a non-regular object, refuses: `TargetCollision`
at Preview, `StalePlan` when it changed after review.

## Refusals

| Condition | Code | Effect |
|---|---|---|
| Artifact spelling relative, or a malformed path | `InvalidPath` | No plan. |
| Artifact absent, not a directory, or a declared file absent; game root or Data pair not re-provable | `MissingPrerequisite` | No plan, no download, no substitution. |
| Unreviewed regular file or symbolic link, non-regular declared entry, a version/distribution outside the reviewed table, or an unknown wizard token | `InvalidRequest` | No plan. |
| Detected title is not the wizard's reviewed title | `InvalidRequest` | No plan. |
| Destination occupied by different bytes or a non-regular object at review | `TargetCollision` | No plan, no overwrite. |
| Plan, selection, profile token, installation binding revision or identity pair, supplied entry or reviewed destination presence changed | `StalePlan` | No publish. |
| Active deployment, pending recovery or a non-vacant ownership marker on the bound root | `ActiveDeployment` / `Busy` | No publish. |
| A publication fails | `Io` | Every recorded effect, including one created after its rename, is rolled back; no partial success. |
| A rollback step cannot prove the published bytes | `RecoveryConflict` | Stage retained with the exact bytes. |
| No qualified physical game-root effect for this platform | `UnsupportedTarget` | No plan, no write. |

## Adapted behavior

The route follows the legacy archive-payload strategy: an accepted local
artifact is inspected before any destination changes, extracted or copied into
an app-owned working directory, published file by file, and rolled back when a
file fails. Y04 adapts it to a declared release with exact files, sizes and
digests, an explicit role map, a no-op rerun, and destination publication through
the checked effect path. Fetching, running an installer, deleting the supplied
artifact, Root Folder staging and managed-mod destinations are not part of this
slice.

## Availability

Linux is the frozen witness for the pinned inert artifact. No runtime result is
recorded for Windows or for a real installed game, so the capability is not
claimed there. A Windows implementation needs its own participant observation
and a native row before this route is `available`; the persistent physical
placement workaround is prohibited.
