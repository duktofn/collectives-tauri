# Quick Notes in-app UI — 2026-10-27

Plan TASK-019 is repository TASK-125. Each opening creates a fresh durable blank note and focuses its source editor. Notes are global and independent of collections; old notes remain in the list. Summary titles use the first nonempty line or Untitled, with persistent manual overrides. Main document content, selection and undo history remain in their separate view.

The app-owned workspace serializes actions and flushes before changing notes or closing. A failed save retains the view and journal. Delete previews a native snapshot and requires explicit confirmation with its revision; matching journals are removed only after a committed delete. Orphan recovery requires an explicit save under a new identity. Conflicting saved content is shown for review; replacing it uses exactly the displayed revision and can conflict again.

## Windows evidence

- Rust 1.99.0, x86_64-pc-windows-msvc; Node 24.20.0, TypeScript 5.6.3.
- Full frontend unit suite: 63 files / 412 tests. Focused workspace/core: 29 tests.
- Full Cargo all-targets suite and Clippy with warnings denied pass. Quick Notes storage: 10 tests, including summary serialization and Unicode/CRLF/manual-title behavior.
- Typecheck, zero-warning lint, generated contracts/boundaries, production frontend and isolated native debug build pass. Existing Vite large-chunk warning remains.
- Browser: Quick Notes dark/light, new-note focus, rename, body changes, reopen, no collection, main draft/undo, stale/cancelled delete, recovery after failed save/reload, compact keyboard trap and completion Escape. Existing workspace UI 11 tests also pass.
- Isolated native identifier com.collectives.task125.audit and paired WebView directory; production profile was not used. Original Tauri bridge, no invoke replacement. Unicode/title/rename/reopen/list and persistence across actual process restart pass.
- Injected SQLite BEFORE UPDATE failure in the owned audit store: actual native window close was vetoed, text remained in the editor; removing the fault and retrying close persisted the draft across restart.
- Accepted CodeMirror input transaction was synchronously journaled, then only the owned native process was terminated 123ms later, before the 200ms debounce. Native body remained blank at revision 1; restarting the paired profile exposed the recovered draft and saved the exact text. This does not establish instantaneous power-loss or all-process termination durability.
- Native candidate SHA-256: 05bb1d490f62e51deb85b012b287815c46bab7f8128cf377cf5ef24f8f6c53a8. Local scripts, report, build log and screenshots are under artifacts/task125 (ignored evidence).

Seven existing heading browser assertion failures remain a known full-browser limitation from earlier tasks. No hosted CI or other platform result is claimed. Port and Windows tray/hotkey/autostart behavior remain separate plan tasks 020–021.
