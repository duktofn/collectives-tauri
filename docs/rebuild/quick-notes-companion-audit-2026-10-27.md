# Quick Notes companion — 2026-10-27

TASK-128 replaces the in-app modal surface with a singleton native companion, as requested. Main launches/focuses `quick-notes`; `?surface=quick-notes` mounts its separate workspace, journal/session and source editor. No main editor state is replaced. The companion can remain open after main closes.

The custom branded titlebar supports native movement, minimize and safe close. The companion defaults to one-quarter monitor work-area width and half height in logical units, with native resizing. Pin and logical outer position use dedicated versioned localStorage keys. Position restores within available monitor work-area bounds; the launcher focuses an existing companion without creating another note. A new window starts a focused blank note. The native close listener prevents destruction until the workspace closes safely; failed native saves retain text and journals. Always on top is applied to the actual native window, acknowledged before persisting, and its checkbox rolls back on failure.

## Verification

- Windows Rust 1.99.0 x86_64-pc-windows-msvc, Node 24.20.0, TypeScript 5.6.3.
- Typecheck, zero-warning lint, IPC generation/handler/boundary checks and frontend production build pass. Existing large-chunk warning remains.
- Full frontend unit suite: 63 files / 418 tests pass. Browser: 30 scoped cases pass (11 companion/Quick Notes, 8 templates, 11 workspace), including failed native pin rollback, note safety, keyboard behavior and main-editor preservation at the launcher boundary. Default Playwright discovery retains the companion spec.
- Native audit identifier `com.collectives.task128.audit`, owned AppData store and paired WebView profile; original Tauri invoke was never replaced. Independent main and companion labels, no in-main Quick Notes region, focused blank note and singleton focus pass.
- 125% DPI monitor work area 1920×1020 physical pixels produced companion client size 480×510 physical pixels. Native resize enlarged the actual window.
- Real Windows mouse drag on the custom titlebar moved the owned window from physical (720,255) to (840,327). Reopen restored (840,327), including after complete app exit/restart. The OS helper selected the exact owned PID/window and used per-monitor DPI awareness; initial harness failures from title matching and helper DPI virtualization were corrected without weakening movement checks.
- Always on top was checked through both original native IPC and the real Windows WS_EX_TOPMOST bit. On/off and preference persistence across full process restart pass.
- Injected owned SQLite BEFORE UPDATE failure: native companion close was vetoed, text remained; removing the fault and retrying close persisted it. Reopening created a fresh blank note with the prior note in the list. Main could close while the companion stayed editable; last-window close exited cleanly after saving.
- Native candidate SHA-256: `5c309ec36e27f0ef851a347bafc88bb18decd2a8589fc3ff029330d50a619f95`. Local report, scripts, build logs and screenshots are under ignored `artifacts/task128/`.

The user's running debug executable was left running. Native verification linked an isolated candidate via `cargo rustc --features tauri/custom-protocol --bin tauri-app -- -o ...`; output-path adaptation warnings are harness-specific. A stale 82-byte generated msvcrt.lib from an older build was renamed within target output after diagnosis; no source/link policy was changed. No Rust source or data schema changed.

No mixed-DPI/multi-monitor hardware, hosted CI or other-platform pass is claimed. Seven pre-existing heading browser failures remain outside this scoped run. Global hotkey/tray/autostart and port remain separate future work.
