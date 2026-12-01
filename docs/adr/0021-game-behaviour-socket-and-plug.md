# ADR 0021: Game behaviour socket and plug

**Date:** 2026-12-02

**Status:** Accepted. Supersedes [ADR 0020](0020-catalogue-import-layout.md).

## Context

The codebase previously carried two separate JSON schemas and two separate capability paths:

1. Built-in and user catalogue files in `crates/games/src/titles/catalogue.rs` used `Preset` plus per-title JSON capability overrides and `import_layout` rules (`ADR 0020`).
2. Reviewed local definitions in `crates/games/src/definitions.rs` used `GameDefinitionDocument` (`schema`, `target`, `stores`, `roles`, `routing`, `blacklist`), which dropped into a separate plain-files route and could not reuse family import or engine capabilities.
3. Valid user `<app-data>/games/*.json` files were restricted to read-only catalogue metadata and refused during installation selection.

Maintaining two schemas duplicated validation and prevented user-defined titles from reusing engine and family behaviour without Rust edits.

## Decision

Unify built-in titles, `<app-data>/games/*.json` user titles, and pinned local definitions onto one slim JSON **Socket** schema paired with a static Rust **`GameBehaviour` Plug** registry:

- **Socket (`SocketDocument`):** Each `<id>.json` declares only title-identifying data (`id`, `name`, `behaviour`, `folder`, optional `exe`, `alt_exes`, `markers`, `steam`, `alt_steam_ids`, `stores`, `data`, `saves`). Unknown fields, `null` optional fields, and unknown `behaviour` tags are refused.
- **Plug (`GameBehaviour`):** All engine, deploy, launch, plugin, settings, archive, tool, installer, and import-layout behaviour lives in stateless `'static` Rust plugs registered in `BEHAVIOURS` (`crates/games/src/behaviour.rs`). `Title` retains a `&'static dyn GameBehaviour` reference and delegates `map_import_layout` through `SocketMeta`.
- **Unified `definitions.rs`:** `load_definition` and `DefinitionRegistry` parse `SocketDocument` via `catalogue::parse_socket_document` and expand via `catalogue::title_from_socket` keyed by `(DefinitionSource, key, sha256)`. Pre-refactor `GameDefinitionDocument` blobs (`schema`/`roles`/`routing`/`blacklist`) are rejected as `DefinitionError::InvalidDocument`, and reopening a stored legacy blob in `Workspace::open` returns a typed `TargetUnavailable` (or `InvalidPath`) refusal.
- **User `<app-data>/games/*.json` admission:** `Workspace::open` loads valid user socket files into the active title table without shadowing built-in IDs (case-insensitively). User rows without an explicit `stores` lockout admit `StoreSpec::Manual` alongside any declared `steam` IDs, allowing `setup`, `remember_selection_for`, import routing, deploy, and launch through their selected `behaviour` plug. Out-of-band `setup_with_definition` pins still enforce per-installation SHA-256 drift checks and remain ineligible for ordinary `setup`.

## Cost if wrong

- **Legacy `StoredDefinition` breakage:** Pre-refactor `GameDefinitionDocument` blobs stored in `catalog.sqlite3` are no longer accepted; affected installations fail `Workspace::open` with a typed refusal rather than silently reinterpreting stale `roles`/`routing` rules, requiring re-registration with a socket JSON.
- **Wrong plug mapping or `SocketMeta` expansion:** If a `behaviour` tag or `SocketMeta` expansion is wrong for a title, new import previews may route files to the wrong destination or expose wrong capabilities; users still see the planned targets in `import_preview` / `deploy_preview` before `Apply`, and existing deployments and `Restore` remain governed by the operation journal.
- **User catalogue drift vs. pinned definitions:** `<app-data>/games/*.json` titles load fresh on `Workspace::open` without a per-installation SHA-256 pin check (unlike `setup_with_definition`). A user editing a file under `<app-data>/games/` changes its layout on next open; installation binding still verifies the live root and data identities before deploying.
- **Plugs remain compiled in Rust:** Adding a new behaviour plug still requires a Rust release; only titles using an existing `behaviour` tag are JSON-only.
