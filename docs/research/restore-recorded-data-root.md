# Restore after a custom data-root edit

`crates/workspace/tests/p10_definitions.rs` runs the
`edited_custom_data_root_does_not_redirect_restore_or_recover` regression on
Linux. Before the fix, editing the custom definition and reopening the
workspace made Restore return `TargetUnavailable`. After the fix, Restore
and Recover both put the original bytes back in the original directory and
leave the newly configured directory untouched. Restore also refuses an
unrelated directory substituted at the original path and succeeds once the
original directory is returned.

Behavioral references: legacy's `src/Utils/deployment/standard.py`
(`restore_data_core`) and `src/Utils/deployment/shared.py` (`_restore_from_log`)
use committed deployment evidence to undo physical placements. MO2's
`src/organizercore.cpp` (`fileMapping`) and `src/usvfsconnector.cpp`
(`updateMapping`) build and clear virtual mappings. Neither implementation was
copied.

The Windows GNU check stopped before compiling the platform adapter because
`x86_64-w64-mingw32-gcc` is missing. Native Windows was not run.
