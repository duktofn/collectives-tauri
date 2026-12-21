# GPUI Known Issues & Handoff Diagnostic Notes

**Recorded:** 2026-12-21
**Branch:** `GPUI`
**Status:** Issue 1 RESOLVED in `TASK-152` (2026-12-21). Remaining stabilization/verification items tracked in `TASK-153`..`TASK-155`.

---

## Issue 1 — Hiển thị khung skeleton, không bấm được và tự thoát do Stack Overflow (`TASK-152` — RESOLVED 2026-12-21)

### Kết luận điều tra & Khắc phục (2026-12-21)
- **Nguyên nhân gốc rễ Stack Overflow (`0xC00000FD`)**: Đã thu stack trace native 472 frame bằng Win32 Debug API + `dbghelp.dll` (`StackWalk64`) khi mở `orbital-mission-showcase.md` trong collection thật `heheh`. Không phải đệ quy vô hạn; tổng stack đạt **1,019,088 B (~995.2 KiB)** vượt quá giới hạn mặc định 1 MiB của Windows MSVC trong lần `open_window` -> `Window::draw` đồng bộ đầu tiên (`gpui` layout 398 KiB + `gpui_base` Markdown AST 140 KiB + `syntect` lazy grammar compile qua `fancy_regex` 288 KiB và `regex_automata` 137 KiB).
  - **Đã sửa**: Thêm `crates/collectives-gpui/build.rs` cấu hình `/STACK:8388608` (8 MiB, tương đương Linux) riêng cho `windows + msvc` (`DEC-027`), đồng thời tách các hàm `render` lớn bằng `#[inline(never)]` (`app_shell.rs`, `editor/view.rs`, `app.rs`) và cache `synced_wikilink_statuses`.
- **Nguyên nhân skeleton / không mở collection sẵn có**: `AppStore::run_startup_critical_path` bỏ qua việc mở collection khi `lastActiveCollectionId` là `None`, và thoát sớm trước `release_shell_and_schedule_waves()` nếu có lỗi load/open.
  - **Đã sửa**: Thêm `pick_fallback_collection_id` tự chọn collection hiện có (ưu tiên có entry, mới cập nhật nhất) và luôn nhả `blocking_shell` kể cả khi load lỗi.
- **Nguyên nhân crash khi click tương tác**: `ShellCallbacks` và `EditorViewEvent` gọi `sync_all_views` -> `entity.update(...)` đồng bộ ngay trong `cx.listener(...)` gây panic double-lease của GPUI; đồng thời `app-window-frame` `on_mouse_down` nuốt click vào `CollectionPicker`.
  - **Đã sửa**: Defer toàn bộ 36 `ShellCallbacks` và `EditorViewEvent` qua `Window::defer` (`DEC-027`); chặn propagation trên `sidebar-collection-trigger` và `sidebar-collection-dropdown`.
- **Lỗi phụ phát hiện khi tái hiện trên `orbital-mission-showcase.md`**: Regex code fence (`FENCE_OPEN_RE`/`FENCE_CLOSE_RE`) thiếu `\r?$` khiến file CRLF Windows không đóng code block đầu tiên và nuốt cả 5 chart YAML phía sau. Đã sửa trong `editor/markdown.rs` và `editor/commands.rs`.
- **Lưu ý khi copy `%APPDATA%` ra thư mục tạm để test**: Cần xóa cả `.collections\.collectives-transactions` và `.collections\.collectives-metadata` trong **bản copy tạm** (tuyệt đối không chạm `%APPDATA%` thật) vì cả hai nhúng đường dẫn tuyệt đối.
- **Kiểm chứng**: Windows `rustc 1.99.0` MSVC — `cargo fmt`, `cargo clippy -D warnings`, `cargo test --workspace` (271/271 pass), PE `SizeOfStackReserve=8388608`, và 4 kịch bản live smoke-test (empty `%APPDATA%`, bản sao `%APPDATA%` thật với `lastActiveCollectionId: null` + click Win32, `orbital-mission-showcase.md`, `orbital-mission-dashboard.html`) đều chạy ổn định không crash.

---

### 1. Triệu chứng người dùng gặp
- Khi mở `cargo run -p collectives-gpui` (`target\debug\collectives-gpui.exe`) trên máy người dùng (với dữ liệu `%APPDATA%\com.collection.note` thật):
  1. Cửa sổ mở lên chỉ thấy khung giao diện kiểu skeleton, **không bấm được vào bất kỳ nút/vùng nào**.
  2. Sau một lúc ngắn ứng dụng tự thoát.

### 2. Bằng chứng tái hiện đã xác nhận
- Chạy `target\debug\collectives-gpui.exe` với `%APPDATA%` thật (`RUST_BACKTRACE=1`):
  - Tiến trình crash với lỗi:
    ```text
    thread 'main' (10864) has overflowed its stack
    ```
- Chạy cùng binary với `%APPDATA%` **rỗng tạm thời**:
  - Không crash trong 5 giây đầu (`EMPTY_APPDATA_EXITED=False`).
  - Đây là lý do smoke test ở cuối `TASK-150` (vốn dùng `%APPDATA%` rỗng cô lập) không phát hiện ra lỗi này.

### 3. Dữ liệu thực tế trong `%APPDATA%\com.collection.note` (đã khảo sát read-only)
1. **`ui-state/ui-state.json` mới được tạo bởi GPUI**:
   - `lastActiveCollectionId: null`, `lastSelectedEntryId: null` (vì bản WebView cũ lưu lựa chọn cuối trong `localStorage` của WebView, chưa có trong `ui-state.json`).
   - Trong khi đó `metadata-v1.sqlite` **đã có sẵn 2 collections**:
     - `heheh` (`645eaf90-9e33-442a-9172-ee727c8a7284`, 10 entries: các file `.md`, `.json`, `.cs`, group `ukiki`, 2 entry trỏ tới `D:/Projects/Collectives/docs/samples/orbital-mission-showcase.md`, và 1 entry trỏ tới `D:/Projects/Collectives/docs/samples/orbital-mission-dashboard.html`).
     - `Gear` (`a25496e0-a377-4e76-9634-212b948ac9dc`).
   - **Hệ quả cần sửa**: Trong `AppStore::run_startup_critical_path` (`crates/collectives-gpui/src/state/app_state.rs:506-530`), khi `last_active_collection_id` là `None` nhưng `self.collections.collections` không rỗng, app hiện **không tự mở collection đầu tiên / mới cập nhật nhất**, khiến người dùng có sẵn dữ liệu lại rơi vào trạng thái chưa chọn collection.
2. **Lưu ý cực kỳ quan trọng khi copy `%APPDATA%\com.collection.note` ra thư mục tạm để debug**:
   - Thư mục `.collections/.collectives-transactions/` chứa các file journal nhúng đường dẫn tuyệt đối của `%APPDATA%` gốc. Nếu copy nguyên xi sang `$env:TEMP\...` mà không xóa `.collections/.collectives-transactions/` trong **bản copy tạm**, `BackendRuntime::initialize` sẽ panic ngay tại `import_transaction::recover` với lỗi `recoverable_transaction: transaction ownership/path validation failed` trước khi vào tới GPUI!
   - Vì vậy khi tạo bản copy `%APPDATA%` tạm để tái hiện lỗi stack overflow: **tuyệt đối không đụng vào `%APPDATA%` thật**, và trong bản copy tạm hãy xóa các file journal cũ trong `.collections/.collectives-transactions/` (hoặc chỉ copy `settings.json`, `ui-state/`, `custom-templates.sqlite`, `quick-notes.sqlite*`, `.collections/metadata-v1.sqlite*`, `.collections/metadata-v1.state`, `.collections/*.json`).

### 4. Các nguyên nhân kỹ thuật cần kiểm tra & xử lý triệt để trong `TASK-152`
1. **Stack size mặc định 1 MB của Windows MSVC trên `main` thread + độ sâu stack của GPUI `debug` build**:
   - Trên Linux, main thread có stack mặc định **8 MB**, nhưng trên Windows MSVC linker mặc định chỉ cấp **1 MB** (`1,048,576` bytes).
   - Trong Rust `debug` profile (`opt-level = 0`), các chuỗi builder lồng nhau sâu của GPUI / `gpui-component` (`CollectivesShellView::render`, `EditorView::render` với >20 `.on_action(cx.listener(...))`, `TextView::markdown`, `Table`, `Chart`) tạo stack frame rất lớn hoặc đệ quy sâu khi layout/paint.
   - Cần kiểm tra **cả hai mặt**:
     - **(a) Kiểm tra xem có vòng lặp đệ quy vô hạn không**: ví dụ `render` / callback gọi `sync_from_store` / `sync_editor_from_store` / `cx.notify()` hoặc `EditorState` phát `InputEvent` ngược lại gây re-entrant loop. Dùng `rust-lldb` / `gdb` hoặc test tái hiện để bắt chính xác backtrace của `thread 'main' has overflowed its stack`.
     - **(b) Thiết lập stack size 8 MB cho Windows binary** (tương tự Zed GPUI trên Windows: thêm `crates/collectives-gpui/build.rs` phát `println!("cargo:rustc-link-arg-bins=/STACK:8388608");` trên `target_env = "msvc"` / Windows) **đồng thời** tách nhỏ / `.into_any_element()` các hàm `render` quá lớn để giảm kích thước stack frame ở chế độ debug.
2. **Hiện tượng "chỉ thấy skeleton và không bấm được vào đâu"**:
   - Kiểm tra `startup_progress.blocking_shell`, lớp phủ `ModalLayerView` / `HoverRevealState` edge sensor / `TitlebarOptions { appears_transparent: true }` trên Windows xem có phần tử `absolute().inset_0()` hoặc vùng drag titlebar nào chặn hit-test chuột của toàn cửa sổ không, hoặc do main thread bị đơ trước khi nổ stack.

---

## Các hạng mục hoàn thiện tiếp theo sau `TASK-152` (`TASK-153`..`TASK-155`)
1. **`TASK-153` (`Gemini Neon (High)`)**: Kiểm chứng & sửa lỗi tương tác thực tế trên cửa sổ GPUI sống với dữ liệu thật (`orbital-mission-showcase.md` & `orbital-mission-dashboard.html`) — click hit-testing toàn bộ topbar/sidebar/file-tree/tabs, chế độ **Write (`EditRender`) live-render real-time** (`TextView::markdown`, `InteractiveTableWidget` 1–4 cột vs 5+ cột, `ChartBlockView` bar/line/area/pie/doughnut, `DEC-001` & `DEC-002`), chế độ **Read** HTML độc lập (`TextView::html`), và **Source** 94 ngôn ngữ.
2. **`TASK-154` (`Gemini Helium (High)`)**: Rà soát theo spec (`docs/gpui-spec/03..04.md`) và kiểm chứng toàn bộ 8 Modal Dialogs, `SettingsView` (21 themes + WCAG + custom font/JSON + `tab_width`), `TemplateManagerView` (revision-CAS), và cửa sổ rời `QuickNotesCompanionView` (200ms WAL/CAS, pin, drag, safe-close).
3. **`TASK-155` (`Gemini Helium (High)`)**: Kiểm chứng bản `cargo build --release -p collectives-gpui`, nhúng icon Windows (`src-tauri/icons/icon.ico` cho `collectives-gpui.exe`), rà soát cross-platform Windows + Linux (`cfg`), dọn file thừa/rác sau các task, và đồng bộ `CHANGELOG.md` + `codebase.md`.
