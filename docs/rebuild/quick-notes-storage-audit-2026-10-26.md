# Quick Notes persistence and recovery — 2026-10-26

Plan TASK-018 is repository TASK-121. This implements the persistence/recovery foundation; the Quick Notes panel/editor and actual app hide/tray/Quit integration remain the separately planned tasks 019–021.

## Implemented contract

- Dedicated application-global `quick-notes.sqlite`, opened lazily through AppServices. A corrupt/unavailable Quick Notes file does not prevent unrelated collection startup. SQLite WAL, synchronous FULL, immediate transactions, one mutex-owned connection and cross-connection CAS protect mutations. Stable UUID identities, optional manual title, literal content, revision, timestamp and last write operation ID are persisted.
- Typed generated list/read/create/write/delete IPC. Summaries omit bodies; read fetches a specific note. Blocking workers execute SQLite operations. Delete requires confirmation/current revision, and recovery only updates existing identities.
- `createQuickNoteSession` synchronously records each accepted edit in a session-specific localStorage recovery key. It debounces native work for 200 ms and exposes status, the retained draft, native conflict content, `journalSafe`, `canClose`, `flush()` and `close()`.
- Before dispatch, the journal captures the pending native operation ID. Recovery can replay only against its exact base revision or the immediately following proven own commit; an already committed matching operation clears the journal without another mutation. Newer/unrelated native revisions and deleted notes block automatic replay and retain recovery text. Explicit review can rebase a draft, followed by another native CAS.
- At most 32 journal slots are accepted. No unsaved journal is evicted and no body is truncated. Quota/unavailable storage retains editable memory and exposes unsafe status; successful native persistence can make close safe. Malformed journals retain their original bytes and report errors.

## Validation

- Windows compiler: rustc 1.99.0 (b940084d7 2026-09-28), x86_64-pc-windows-msvc.
- Frontend unit suite: 59 files / 376 tests passed, including 16 recovery/coordinator tests. Typecheck, lint, generated contracts and boundary checks passed. Production/native builds passed with the existing Vite large-chunk advisory.
- Storage tests cover WAL/restart, Unicode and multi-megabyte CRLF bodies, idempotent lost receipts, stale/concurrent revisions, rollback on failure, confirmed deletion with no recovery resurrection, corrupt/future/malformed schemas preserving bytes/settings, and committed WAL recovery after a child process exits without destructors. A private repository test injects SQLite `SQLITE_FULL` with `max_page_count`, verifies rollback and the absence of a false save receipt; it does not fill the physical disk.
- Focused existing Custom Templates/workspace browser regressions: 14/14 passed. No user-visible Quick Notes UI is claimed by this task. The seven known heading browser assertion failures from TASK-120 remain a pre-existing full-browser gate limitation; no heading code/assertions were changed.

## Native evidence

Local harnesses and frozen provenance are retained under `artifacts/task121/`: `native.mjs`, `coordinator.js`, `native-report.json`, `startup.mjs`, `startup-report.json`, `source-manifest.json`, and frozen candidate/baseline executables. The baseline is exported from commit `38f10f8`; its unmodified logo source was copied with working-tree line endings so emitted frontend assets match the candidate. Both variants use dedicated identifiers/AppData and WebView2 profiles. Production data was not used. The Tauri invoke bridge was not replaced; the test injects the bundled production coordinator into the native WebView for the foundation-level tests.

Two actual candidate process launches each passed 1, 10 and 100 sequences of ten immediate edits followed by a close barrier. Every close persisted the exact latest content at one incremented revision. Real IPC also confirmed stale-journal conflict refusal and visible quota failure followed by successful native flush. Journals were empty after the completed workloads.

The final crash test killed the native app process **77 ms** after accepted input, before the 200 ms debounce. On restart SQLite still contained revision 1/original content, the journal contained the latest accepted text, and recovery committed that exact text at revision 2. This measures native app process termination; it does not promise preservation through instantaneous power failure or simultaneous hard termination of every Chromium storage process.

For each of two fresh process sessions, a fixed 1 MiB body used five warmups and 50 samples. Acceptance-to-two-RAF p95 was **33.7 / 33.6 ms**. All 55 edits produced zero native calls before the flush and one read plus one write at flush. This is coordinator/localStorage input-to-frame latency, **not an integrated Quick Notes editor typing result**. The panel/editor does not yet exist.

Whole Tauri/WebView2 process-tree RSS growth after 50 additional session open/edit/close cycles was **610,304 / 1,220,608 bytes**, below the 30 MiB scoped budget. Measurements collected garbage before both endpoints and retain process IDs/raw samples. They do not establish general editor or tray resource behavior.

Final Windows fmt, Clippy with warnings denied and `cargo test --locked --all-targets -j 1` passed. The final storage integration suite passed 9/9, including malformed/foreign schemas rejected before journal-mode mutation, plus the separate SQLITE_FULL unit test. The final close-barrier audit also added a queued-input microtask regression; both unit and actual native IPC checks verify that this input drains before close returns.

Startup used two paired runs, each with five samples per variant after one warmup per variant, a fresh WebView2 directory for every launch, the same empty-workspace fixture and alternating launch order. No OS cache purge is claimed. Native median startup was **860.9 → 866.9 ms** and **842.8 → 842.9 ms**. Median whole-process-tree idle RSS was **426,082,304 → 428,830,720 bytes** and **425,144,320 → 425,799,680 bytes**. Both runs pass the ≤1.20× startup and ≤1.15×+10 MiB idle-RSS bounds. Quick Notes SQLite was not created during startup, verifying lazy initialization. All 122 emitted frontend assets match the baseline byte-for-byte; identifier/profile ownership and absence of the production identifier in both audit binaries were checked (`asset-profile-audit.json`). These are development-build empty-workspace measurements, not release/full-editor claims.

Candidate binary SHA-256: `82b80269b299ae0ac23e9eea701146f22e7ba513068a7316b9fe204218faf866`. Baseline binary SHA-256: `87cccc292a35a63ff207780988967f27f588bd8c45d403e69e5f101a0bc2f4cb`. Production coordinator bundle SHA-256: `18d62403dfe0ae38b7d3027ff9a5e7aa35e77ec3684c10ac932f4bce100d448b`.

An intermediate harness rerun reused an old WebView profile with a fresh native database and correctly encountered retained journals; no replay was attempted. That failed fixture is retained in `native-attempt-stale-fixture.json`. The final harness creates a fresh paired native/WebView profile per run and reuses that same pair only for its intentional crash/restart. Earlier passing reports before the final close-barrier change are also retained separately. Profile archives contain only task-owned test data.

Phase 0 smoke, deterministic dual-fixture verification and artifact validation passed: `artifacts/phase0/task121-smoke/phase0-20261026070340507-38f10f8-7bbc974f`. Native measurement was explicitly skipped only in that smoke harness; the separate native tests above provide the scoped native evidence. Final source/binary/bundle hashes, queued-close results and native/startup reports were cross-checked by `audit-evidence.mjs`. No push, merge, remote CI or non-Windows validation was performed.

## Integration handoff

Task 019 must own a single active editor session, render its draft/status, review recovery records/errors and conflicts, and await a successful close barrier before switching notes or deleting. Confirmed native deletion must precede explicit cleanup of matching journals. Task 021 must connect actual hide/close/Quit hooks to the same flush barrier and keep the editable view resident if persistence fails. Neither lifecycle hook is silently claimed to be wired by this foundation task. No PDF/export behavior was added.
