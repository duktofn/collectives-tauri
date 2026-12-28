## TASK-180 — Preserve single-newline line breaks in rendered Markdown paragraphs and embeds

**State:** Done
**Current Step:** Completed — committed as `ba67448`

### Description
User screenshot review showed that single newlines (`\n`) inside Markdown paragraphs (e.g., `**Mô tả:** ...\n**Giải quyết:** ...`) collapsed into a single space in rendered Write/Read mode instead of rendering on separate lines (Obsidian-style soft breaks), and `![[...]]` embeds between lines should render cleanly on their own line without merging adjacent text lines.

### Scope
- `crates/collectives-gpui/src/editor/wikilink.rs`
- `crates/collectives-gpui/src/editor/markdown.rs`

### Related
- `TASK-175`, `TASK-178`

### Requirements
- [x] Single newlines (`\n`) inside rendered Markdown paragraphs and blockquotes render as visible line breaks in both Write (inactive blocks) and Read modes
- [x] Inline media embeds (`![[image.png]]`) placed on their own line between paragraph lines render cleanly without collapsing surrounding lines together
- [x] First-click caret mapping (`VisualMarkdownMap`) stays aligned with rendered line breaks

### Steps
- [x] Step 1 — Update `preprocess_markdown_for_text_view` to emit CommonMark hard breaks (`  \n`) for single newlines between consecutive prose/blockquote lines while skipping frontmatter, fenced code, headings, setext underlines, tables, HTML tags, HRs, and list boundaries → verify: new unit tests in `wikilink.rs` and `markdown.rs` pass
- [x] Step 2 — Run `fmt`, `clippy -D warnings`, and `collectives-gpui --lib` tests; commit and archive → verify: commit hash recorded

### Handoff
- Branch: `GPUI`
- Base commit: recorded in `task.md`
- Uncommitted files: none
- Next action: Completed.
- Blockers: none

### Verification
- Compiler: Windows `rustc 1.99.0 (b940084d7 2026-09-28)` x86_64 MSVC.
- `cargo fmt --all -- --check`: PASS.
- `cargo clippy --workspace --all-targets -- -D warnings`: PASS (0 warnings).
- `cargo test -p collectives-gpui --lib`: PASS (`169` passed, `0` failed, including 2 new unit tests for single-newline hard-break preservation and adjacent media embed block separation).

### Log
- 2026-12-28 — Created from user screenshot report showing collapsed single newlines (`**Mô tả:** ... **Giải quyết:** ...`) and inline embed spacing.
- 2026-12-28 — Implemented Obsidian-style soft-break preservation in `preprocess_markdown_for_text_view` and added block-separation test; verified `fmt`/`clippy`/`test`, committed, and archived.
