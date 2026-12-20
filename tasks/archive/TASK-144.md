## TASK-144 — Exhaustive frontend specification for GPUI rewrite

**State:** Done
**Current Step:** Complete

### Description
Audit every module, state store, workflow, IPC contract, editor extension, keyboard shortcut, UI component, dialog, theme token, and companion window of the current SolidJS/CodeMirror frontend and persist a complete LLM-friendly specification (`docs/gpui-frontend-spec.md` and `docs/gpui-spec/*.md`) to drive the full GPUI rewrite on branch `GPUI`.

### Scope
- `docs/gpui-frontend-spec.md`
- `docs/gpui-spec/`
- `decisions.md`

### Related
- `codebase.md`, `decisions.md → DEC-001..DEC-026`

### Requirements
- [x] Every frontend feature, state machine, IPC command/event, keyboard shortcut, UI surface, and edge case in `src/` and `contracts/` is documented in structured Markdown
- [x] Master specification `docs/gpui-frontend-spec.md` indexes all domain specs and maps each capability to its target GPUI architecture (Windows + Linux compatible)

### Steps
- [x] Step 1 — Audit all frontend layers in parallel into structured GPUI spec files → verify: all 4 domain spec files exist under `docs/gpui-spec/` covering 100% of `src/` modules
- [x] Step 2 — Synthesize master spec `docs/gpui-frontend-spec.md` and record architectural decision in `decisions.md` → verify: spec cross-checked against `src/` and `contracts/`

### Handoff
- Branch: `GPUI`
- Base commit: `2727dbb`
- Uncommitted files: none
- Next action: Completed. Proceed to TASK-145 (backend Tauri decoupling for Windows & Linux + Cargo workspace & `collectives-gpui` scaffold).
- Blockers: none

### Verification
Verified on Windows:
- `docs/gpui-spec/01-state-workflows-ipc.md` (870 lines, 81,414 bytes): covers all 57 IPC commands, 6 backend events, 9 persisted UI storage keys, progressive <1000ms startup, `DocumentSession`, metadata/watcher v2, archive flows, `QuickNotes` WAL/CAS journal, and Windows/Linux `AppPaths` + `EventSink` decoupling.
- `docs/gpui-spec/02-editor-engine.md` (748 lines, 83,568 bytes): covers all 94 file extensions, 17 custom syntax grammars, Write/Read/Source + HTML preview modes, `DEC-001`/`DEC-002` active inline reveal & whitespace draft projection, full shortcut/pairing matrix, GFM tables, YAML charts, slash/template autocomplete, and WikiLinks.
- `docs/gpui-spec/03-shell-sidebar-navigation.md` (664 lines, 61,099 bytes): covers custom 40px `WindowFrame`, fixed-width scrollable tabs, hover-reveal left sidebar (`65ms`/`200ms`), right Outline/Backlinks, recursive `FileTree`, sticky `FILES` bar, footer `CollectionPicker`, and 12px Seti + Lucide icons.
- `docs/gpui-spec/04-dialogs-settings-theme-quicknotes.md` (595 lines, 56,285 bytes): covers 21 built-in themes, WCAG contrast engine, Settings/Templates CRUD, shared `ModalLayer`, all 8 dialog workflows, singleton `QuickNotesCompanion` window, and live announcer.
- `docs/gpui-frontend-spec.md` and `DEC-026` in `decisions.md` committed in `2727dbb`.

### Log
- 2026-12-20 — Created on branch `GPUI`; started Step 1 with 4 parallel subagents.
- 2026-12-20 — Step 1 and Step 2 verified and committed in `2727dbb`. Marked Done.
