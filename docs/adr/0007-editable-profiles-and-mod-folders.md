# ADR 0007: Editable profiles and mod folders

**Date:** 2026-11-23

**Status:** Accepted for M2.

M1 stores profile membership in SQLite and treats mod payloads as immutable installed revisions. That makes manual edits outside the app invisible or unsupported. MO2 and the reference workflow use readable profile files and ordinary mod folders.

Use profile files and mod folders as the authority for current profile and mod state. Keep registered locations, stable IDs and the private deployment/recovery journal in SQLite. Do not mirror editable state into SQLite or add a reconciliation service. Stage reviewed deployment inputs independently of editable library bytes. A new install becomes visible when its installed folder is ready and the profile modlist refers to it.

Do not migrate M1 catalogs. M1 is a development milestone without users to upgrade. Use a fresh M2 catalog; recover and restore any remaining M1 test deployments with M1. Do not discard M1 data or adopt its installation markers.

**Cost if wrong:** A manual edit to a shared mod folder affects every profile that references it on its next deployment. M2 does not provide per-edit history or compatible import of older formats. An unexpectedly needed M1 catalog requires a separate conversion decision; old data remains intact.
