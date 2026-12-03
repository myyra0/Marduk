# 0022 — Bind BG3 deployment to a distinct user-data directory

Date: 2026-12-03. Status: accepted.

BG3 routes authored PAKs and generated Public profile bytes to runtime-owned user data, separate from the game installation and INI directory. Extend the reviewed target role and the existing operation journal with `UserData`. Record its locator, native identity and runtime on the installation; do not repurpose `GameIni` or add a BG3-specific restore journal. See the [deployment and launch contract](../contracts/m2-deployment-and-launch.md#bg3-user-data-and-managed-tools).

Cost if wrong: a misbound runtime could modify a different profile; a parallel journal could commit PAKs without the matching profile or lose displaced bytes on restart. Binding refusal is preferable to guessing. The same-directory hardlink domain remains required for physical deployment; this decision does not qualify Windows physical deployment or any real Proton configuration.

The catalog also records which installation owns each verified user-data identity and refuses a second installation that names the same directory or identity. That guard is catalog-local; two independent catalogs pointing at one user root remain unguarded, which the single-catalog ownership rule keeps out of ordinary use. Do not add a cross-catalog marker unless a supported configuration needs two catalogs to share one installation.
