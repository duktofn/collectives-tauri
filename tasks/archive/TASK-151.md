## TASK-151 — Clean up unused legacy WebView, test-harness, artifact, and superseded files across GPUI tasks

**State:** Done
**Current Step:** Done

### Description
Use `Gemini Helium (High)` janitor subagents to purge unused build artifacts, obsolete Playwright/Vitest harnesses, old WebView configs, and superseded `src/` modules after each GPUI task completes.

### Scope
- Remaining legacy WebView/Node files (`src/App.tsx`, `src/App.css`, `src/index.tsx`, `src/vite-env.d.ts`, `src/platform/`, `src/lib/releaseGuards.ts`, `src/assets/` after relocation, `public/`, `dist/`, `package.json`, `package-lock.json`, `node_modules/`, `scripts/feature42/`, `scripts/ipc/`, `test-fixtures/`, `.githooks/pre-push`, `scripts/git/`, `scripts/build-release.mjs`)

### Related
- `TASK-146..TASK-150`, `decisions.md → DEC-026`

### Requirements
- [x] Sweep 1 & Wave 2 sweeps remove obsolete build outputs (`~23 GiB` freed), Playwright/Vitest harnesses, historical rebuild dumps, Vite/TS configs, and all Wave 2 superseded `src/` modules (`374` tracked files / `47,178` lines deleted in `2509cf5`)
- [x] Step 2 removes remaining `src/` files once `src/assets/` is relocated in `TASK-150`, updates `.githooks/pre-push` and `scripts/build-release.mjs` for pure Cargo/GPUI builds, and deletes `node_modules/` & obsolete Node scripts

### Steps
- [x] Step 1 — Sweep 1 & Wave 2 removal of unused artifacts, old target dir, Playwright/Vitest harnesses, WebView configs, and Wave 2 superseded `src/` directories → verify: committed in `2509cf5`, `cargo check -p collectives-gpui` passes
- [x] Step 2 — Final post-`TASK-150` sweep deleting remaining `src/`, `node_modules/`, and obsolete JS scripts + updating git hooks/release tooling → verify: `cargo test --workspace` and `cargo clippy --workspace --all-targets -- -D warnings` pass on a clean pure-Rust tree

### Handoff
- Branch: `GPUI`
- Base commit: `c1bbd85`
- Uncommitted files: none
- Next action: Completed and archived.
- Blockers: none

### Verification
Verified on Windows (`rustc 1.99.0` MSVC, Node.js):
- Step 1 (`2509cf5`): ~23.0 GiB of untracked artifacts/`src-tauri/target` deleted and 374 tracked WebView/test files (47,178 lines) deleted.
- Step 2 (`c1bbd85`): 11,565 files (~179.5 MB) deleted across `src/`, `public/`, `test-fixtures/`, `dist/`, `node_modules/`, `package-lock.json`, `scripts/feature42/`, and `scripts/ipc/`; `package.json` reduced to zero npm dependencies; `node scripts/git/verify-pre-push.mjs` passed (`formatErrorBlocked`, `lintErrorBlocked`, `cleanPushPassed`, `freshCloneInstalled`, LF + executable hook); `node scripts/git/pre-push.mjs` passed (`cargo fmt --all -- --check` + `cargo clippy --workspace --all-targets -- -D warnings`).

### Log
- 2026-12-21 — Created; Step 1 & Wave 2 post-task sweeps executed via 2 `Gemini Helium (High)` janitor subagents and committed in `2509cf5`. Paused for `TASK-150`.
- 2026-12-21 — Resumed (`On-Going`) at `2b8c310` to execute Step 2 final legacy WebView/Node cleanup and Cargo script updates.
- 2026-12-21 — Step 2 completed via both `Gemini Helium (High)` janitor subagents (`63a88248` & `0008ff8a`); verified with `verify-pre-push.mjs`, `pre-push.mjs`, and 270/270 Cargo workspace tests. Commit `c1bbd85`. Marked `Done`.
