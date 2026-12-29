## TASK-183 — Release build 0.0.2 with synced manifests and changelog

**State:** Done
**Current Step:** Done — committed `9baceb8`

### Description
Bump Collectives version to `0.0.2` across `package.json`, `crates/collectives-gpui/Cargo.toml`, and `src-tauri/Cargo.toml`, populate `## [0.0.2]` in `CHANGELOG.md`, and build the Windows release artifacts into `release/0.0.2/`.

### Scope
- `package.json`
- `crates/collectives-gpui/Cargo.toml`
- `src-tauri/Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `release/0.0.2/` (generated release output)

### Related
- `TASK-182`, `scripts/build-release.mjs`

### Requirements
- [x] Version `0.0.2` is synced across `package.json`, `crates/collectives-gpui/Cargo.toml`, and `src-tauri/Cargo.toml`
- [x] `CHANGELOG.md` has `## [0.0.2]` in the required format with all `0.0.2` user-visible fixes
- [x] `npm run release:build` succeeds and writes `release/0.0.2/Collective-0.0.2.exe` and `release/0.0.2/changelog.md`

### Steps
- [x] Step 1 — Sync version manifests and `CHANGELOG.md` for `0.0.2` → verify: versions match and `## [0.0.2]` is formatted per rules
- [x] Step 2 — Run `npm run release:build` and verify `release/0.0.2/Collective-0.0.2.exe` and `release/0.0.2/changelog.md` → verify: files exist (`Collective-0.0.2.exe` 62,443,008 bytes, `changelog.md` 1,423 bytes containing only `0.0.2`)
- [x] Step 3 — Commit `TASK-183` and archive → verify: commit `9baceb8` recorded

### Handoff
- Branch: `GPUI`
- Base commit: `9baceb8`
- Uncommitted files: none for `TASK-183`
- Next action: User to test `release/0.0.2/Collective-0.0.2.exe`.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0` x86_64 MSVC.
- `npm run release:build` (`cargo build --release -p collectives-gpui`): PASS (finished in 1m 51s).
- Verified `release/0.0.2/Collective-0.0.2.exe` (62,443,008 bytes) and `release/0.0.2/changelog.md` (1,423 bytes, strictly scoped to `## [0.0.2]`).

### Log
- 2026-12-29 — Created alongside `TASK-182`.
- 2026-12-29 — Synced version `0.0.2` across manifests and `CHANGELOG.md`, built Windows release artifacts via `npm run release:build`, committed `9baceb8`, marked Done and archived.
