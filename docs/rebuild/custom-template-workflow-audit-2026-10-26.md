# Custom Templates workflow audit — 2026-10-26

## Scope and result

Plan TASK-016 maps to repository TASK-118. TASK-119 re-audited its repository, application service and typed IPC without finding a corrective backend change. Plan TASK-017 is implemented by TASK-120.

The editor context menu captures the primary nonempty Markdown selection as literal source. Saving/cancelling does not dispatch a document edit. Settings → Templates manages the application-global library with immediate persistence. Content saves and renames have separate controls. Duplicate saves and rename collisions show the existing target name/content before revision-bound replacement; delete has an explicit permanent-delete confirmation. Stale outcomes consume the confirmation, preserve the draft and require review again.

Custom slash suggestions use `/template:name`, match case-insensitively, and remain separate from builtin commands. Acceptance rereads the library and rejects missing or changed identities/revisions, changed documents/selections, disposed views and different sessions. Literal insertion uses one history-isolated transaction and a writable/code-context guard that ensures parsing reaches the insertion point within a bounded 30 ms budget, refusing insertion if context is unavailable. A late fenced-code regression covers incomplete parse trees. There is no placeholder expansion or script execution.

## Windows validation

- Compiler: rustc 1.99.0 (b940084d7 2026-09-28), x86_64-pc-windows-msvc.
- Typecheck, zero-warning ESLint, production build and generated IPC/boundary checks passed. Vite retains its existing large-chunk advisory.
- Unit tests: 58 files, 360 tests passed, including eleven new template workflow/history/race tests.
- Backend: fmt, Clippy with warnings denied, and `cargo test --locked --all-targets -j 1` passed, including all 13 template-store rollback/corruption/restart/concurrency tests.
- Final Custom Templates + chart browser run: 23/23 passed. Focused Custom Templates + workspace browser run: 14/14 passed. Updated context-menu and Settings tab-list expectations: 10/10 passed. Phase 6 browser suite: 5/5 passed.
- Phase 0 smoke harness and artifact validation passed at `artifacts/phase0/task120-smoke/phase0-20261025170950871-7802758-8f26a530`; native benchmark measurement was explicitly skipped in that smoke run. This is no performance-improvement claim.

## Native integration and restart

Built with `npm run tauri -- build --debug --no-bundle --config artifacts/task120/tauri-audit.json`, using identifier `com.collectives.task120.audit`, its own AppData repository and separate WebView2 profile. The native invoke bridge was not patched. Native binary SHA-256: `437ab8720cc965132e27dbc7c1fd9ef88c0662356501770e4833d4141106ebc8`.

Two actual Windows/WebView2 launches passed selection capture, shared library across two collections, edit/rename, mixed-case suggestion acceptance, multiline literal insertion, Undo/Redo, physical file save and reopening in another collection, process restart with stable template ID/content, and permanent-delete cancel/confirm. No page errors occurred. Processes were stopped after acknowledged operations and verified file persistence. The isolated validation profile is retained; production user data was not used. The restart check does not claim unsaved-input or power-failure guarantees.

Local reproducibility/evidence: `artifacts/task120/native.mjs`, `native-report.json`, `native-insert.png`, `native-restart-settings.png`, and the frozen `task120-native.exe`. The first harness attempt connected before application navigation completed; the final harness waits for the application URL and Settings control, then passed. The earlier harness failure is retained in `native-attempt1.json`.

## Full browser gate limitation

The initial full default run executed 135 tests: 125 passed, three failed because the expected context-menu/tab lists did not yet include the newly requested template action/tab, and seven existing heading tests failed. The three changed-list expectations were updated and their complete test files reran successfully (10/10).

All seven heading failures were reproduced on an independently exported pre-implementation snapshot at `7802758` using `artifacts/task120/baseline.config.mjs`: H1–H6 typing and first-open/file-switch headings. They expect heading markers to be hidden while the cursor intersects the heading, conflicting with the current active-heading behavior. The exported baseline source was subsequently moved to `%TEMP%/collectives-task120-baseline-7802758` to prevent nested test discovery; `artifacts/task120/baseline.tar` retains the original export for replay. No heading implementation or assertion was changed by TASK-120. The full browser gate is therefore **not green**; the task's template acceptance checks passed, with this demonstrated pre-existing gate limitation retained explicitly.

No remote CI, push or merge was performed. Linux/macOS were not validated.
