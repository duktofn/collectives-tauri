# Decisions

## Index
| ID | Title | Status | Gist | Date |
|---|---|---|---|---|
| DEC-001 | Reveal active inline Markdown syntax in Write mode | Accepted | Reveal only intersected inline spans; keep rendered styles and inactive syntax hidden. | 2026-10-18 |
| DEC-002 | Keep whitespace drafts styled and commit valid Markdown on exit | Accepted | Recover active drafts with a same-length parser projection; normalize whitespace on exit and finish closers before Enter. | 2026-10-18 |
| DEC-003 | Hỗ trợ Windows, Linux và macOS ngay trong rebuild | Superseded by DEC-013 | CI và baseline phải bao phủ cả ba hệ điều hành. | 2026-10-18 |
| DEC-004 | Xếp hạng wikilink trùng tên và giữ cờ ambiguous | Accepted | Ưu tiên cùng thư mục, sau đó đường dẫn ngắn nhất; vẫn trả ứng viên và ambiguous. | 2026-10-18 |
| DEC-005 | Đặt mục tiêu collection ở 10.000 file | Accepted | 10k là quy mô mục tiêu; 1k và 5k là mốc đối chiếu, không phải giới hạn cứng. | 2026-10-18 |
| DEC-006 | Giải quyết conflict bằng so sánh và lựa chọn, giữ recovery draft | Accepted | Không tự merge ba chiều trong phạm vi rebuild này; giữ bản nháp để khôi phục. | 2026-10-18 |
| DEC-007 | Cho phép fast-check và dependency-cruiser trong devDependencies | Accepted | Dùng fast-check cho model-based tests và dependency-cruiser cho boundary checks. | 2026-10-18 |
| DEC-008 | Nghiệm thu Windows trước, tách kiểm chứng Linux/macOS | Superseded by DEC-013 | Task đạt checks Windows được Done; native Linux/macOS và đối chiếu toolchain theo TASK-086. | 2026-10-18 |
| DEC-009 | Chỉ định profile native zlib-ng dùng CRT tương thích Rust | Accepted | opt-level=1 riêng libz-ng-sys ở dev/test tránh CMake Debug chọn MSVCRTD; không suppress linker. | 2026-10-18 |
| DEC-010 | Quick Open chờ selection queue trước fallback open | Accepted | Giữ một đường mở file cho intent đã chọn; tránh duplicate request khôi phục note cũ. | 2026-10-18 |
| DEC-011 | Native Git pre-push hooks với Node runner | Accepted | Version hook/installer, configure local hooksPath, chạy typecheck/lint và giữ hooks riêng. | 2026-10-19 |
| DEC-012 | Version policy main với status checks trực tiếp | Superseded by DEC-013 | Sáu check canonical từ GitHub Actions app được bắt buộc; validator giữ policy khớp workflow. | 2026-10-19 |

| DEC-013 | Focus current rebuild on Windows | Accepted | All CI gates run Windows; Linux/macOS work paused. | 2026-10-19 |

| DEC-014 | Require explicit document write preconditions | Accepted | Version/CreateNew/Overwrite cross IPC and repository ports; no omitted-token write. | 2026-10-19 |

| DEC-015 | Report post-commit failures as receipt warnings | Accepted | A published document remains successful; token and warnings let callers advance safely. | 2026-10-19 |

| DEC-016 | Lifecycle and navigation workflow ownership | Accepted | App wires UI; workflows own startup subscriptions, close barriers and serialized navigation. | 2026-10-21 |

| DEC-017 | Document session owns coordination | Accepted | A session factory owns state/save/recovery; the store injects selection and the view owns CodeMirror only. | 2026-10-21 |
| DEC-018 | Reuse parser-owned table models | Accepted | Weak state/tree caches reuse verified table source and map nested offsets; mutation drafts own their arrays. | 2026-10-22 |
| DEC-019 | Resolve ambiguous note links with explicit candidates | Accepted | Return every bounded valid match in stable order; use a cancellable keyboard picker for duplicates and reject partial traversal results. | 2026-10-23 |
| DEC-020 | Install trusted editor contributions statically | Accepted | Assemble built-in extensions and view actions from an internal static registry with an explicit per-view cleanup boundary. | 2026-10-25 |
| DEC-021 | Quick Notes journal and acknowledgement recovery | Accepted | WAL CAS and operation IDs; replay only proven lineage, bounded draft journal and safe-close barrier. | 2026-10-26 |
| DEC-022 | Share literal slash templates across Markdown and code files | Accepted | File-kind context preserves Markdown fence guards; named shorthand and namespace coexist with explicit builtin commands. | 2026-10-26 |
| DEC-023 | Own Quick Notes separately from the main document | Superseded by DEC-025 | An app-owned workspace uses isolated source EditorViews, safe transition barriers and explicit recovery/delete review. | 2026-10-27 |

| DEC-024 | Compact resizable Quick Notes geometry | Superseded by DEC-025 | Quarter-width/half-height defaults; collapsible library; native companion uses monitor work area when implemented. | 2026-10-27 |

| DEC-025 | Always open Quick Notes in a native companion | Accepted | Dedicated singleton window with safe close, custom drag bar and persisted pin/position preferences. | 2026-10-27 |
| DEC-026 | Rewrite frontend in Rust GPUI with Tauri-decoupled Windows/Linux backend | Accepted | Use `gpui-kit` 0.10 (`gpui-pre` 0.3.12, Rust 1.99 compatible) in `crates/collectives-gpui` over in-process `AppServices` + `EventSink` supporting Windows and Linux without WebView dependencies. | 2026-12-20 |
| DEC-027 | Match Linux 8 MiB main-thread stack on Windows MSVC and defer GPUI child-to-root callbacks | Accepted | Reserve 8 MiB stack via `build.rs` (`/STACK:8388608`) on Windows MSVC and dispatch child view callbacks/events through `Window::defer` to prevent debug stack overflow and GPUI entity double-lease panics. | 2026-12-21 |

## DEC-001 — Reveal active inline Markdown syntax in Write mode
Date: 2026-10-18 · Status: Accepted · Related: `RenderPlugin`, TASK-001

**Problem** — Hidden atomic delimiters prevent users from seeing and editing the boundaries of bold, italic, and similar inline formatting. Empty bold pairs are parsed as horizontal rules.

**Options**
- A — Reveal all syntax on the selected line. Simple, but also changes headings, links, and unrelated inline spans as the caret moves.
- B — Reveal delimiters only for inline spans intersecting the selection. Requires selection-driven decoration refresh, but retains styled contents and limits layout changes to the formatting being edited.

**Decision** — Use B for bold, italic, strikethrough, and inline code in editable Write mode. Derive delimiter extents from parser marker nodes. Show active empty star/underscore formatting runs instead of a horizontal rule. Keep Read mode fully rendered.

**Reason** — The user explicitly requests visible Markdown delimiters within active formatting. Selection-local changes preserve other rendered blocks while making each delimiter character reachable with ordinary cursor movement.

**Consequences** — Inline geometry can change on entering/leaving a formatted span. Selection changes must rebuild both decorations and atomic ranges; keyboard and pointer regression coverage must exercise the transitions.

## DEC-002 — Keep whitespace drafts styled and commit valid Markdown on exit
Date: 2026-10-18 · Status: Accepted · Related: `inline-formatting.ts`, `RenderPlugin`, `formatting-keymap.ts`, TASK-002; extends DEC-001

**Problem** — Typing a space before an emphasis closer produces `**text **`, which the standard Markdown parser no longer recognizes. Enter before a closer moves it into the next paragraph/list item.

**Options**
- A — Relax the shared Markdown grammar to accept whitespace-padded emphasis. Simple rendering, but makes saved Markdown nonstandard and changes Read/Source interpretation.
- B — Recover only active drafts with the standard parser over a same-length projection. Commit trailing whitespace outside the closing markers when leaving, and compose existing newline commands after closing formatting. More editor logic, but preserves standard saved Markdown and ordinary code/Source behavior.

**Decision** — Use B. `inlineFormattingAt` validates candidate trailing-space drafts using Lezer and retains source offsets. Rendering does not modify the source. A Write-only selection transaction filter moves trailing whitespace outside closing markers when leaving a nonempty draft. The Write Enter command finishes terminal emphasis/strike markers, then invokes the existing Markdown newline/list command or normal newline command as one undoable transaction. Empty emphasis is removed before normal Enter handling; mid-content Enter and code/Source use their existing behavior.

**Reason** — The requested editing experience needs stable formatting while typing incomplete Markdown and valid output when the user finishes it. Reusing the standard parser and newline commands preserves delimiter escaping, code exclusions, list continuation, and history behavior without replacing the grammar.

**Consequences** — Leaving an invalid trailing-space draft changes delimiter placement while preserving whitespace and textual content. Enter inherits the standard Markdown command's trailing-whitespace cleanup in lists. Read mode remains strict Markdown; unfinished drafts are only recovered in Write mode.

## DEC-003 — Hỗ trợ Windows, Linux và macOS ngay trong rebuild
Date: 2026-10-18 · Status: Superseded by DEC-013 · Related: TASK-005

**Problem** — Phạm vi nền tảng quyết định matrix CI và bằng chứng an toàn dữ liệu/hiệu năng của rebuild.

**Options**
- A — Windows và Linux trước, bổ sung macOS sau. Ít runner hơn nhưng chưa chứng minh hành vi trên macOS.
- B — Windows, Linux và macOS ngay từ đầu. Có bằng chứng đủ ba nền tảng nhưng tăng thời gian CI và lượng baseline cần thu.

**Decision** — Hỗ trợ Windows, Linux và macOS ngay từ kế hoạch hiện tại. Matrix backend dùng ubuntu-latest, windows-latest, macos-latest; baseline release thu trên cả ba. Các phép kiểm tra đặc thù nền tảng chạy trên runner phù hợp.

**Reason** — Người dùng yêu cầu bổ sung macOS ngay khi chấp thuận TASK-005; đây là phạm vi sản phẩm được chọn, không phải kết luận rằng Linux và macOS có hành vi giống nhau.

**Consequences** — Cập nhật TASK-007, TASK-008, TASK-014, TASK-015, TASK-019, TASK-033, TASK-036, TASK-041 và TASK-083. Giữ test ReplaceFileW trên Windows; kiểm chứng riêng nhánh unix và filesystem semantics trên Linux/macOS. Chưa thay workflow hay chạy baseline trong task quyết định này.

## DEC-004 — Xếp hạng wikilink trùng tên và giữ cờ ambiguous
Date: 2026-10-18 · Status: Accepted · Related: TASK-005

**Problem** — Resolve theo tên có thể gặp nhiều note cùng tên; kết quả cần ổn định và UI phải biết sự mơ hồ.

**Options**
- A — Lấy kết quả đầu tiên từ DB. Ít logic nhưng phụ thuộc thứ tự truy vấn và không thể hiện sự mơ hồ.
- B — Xếp hạng cùng thư mục rồi đường dẫn ngắn nhất, kèm ứng viên và ambiguous. Có quy tắc dễ dự đoán nhưng cần DTO và UI tương ứng.
- C — Luôn bắt người dùng chọn. Rõ ý định nhưng tăng thao tác cho mọi trùng tên.

**Decision** — Ưu tiên note cùng thư mục với note nguồn; sau đó ưu tiên đường dẫn ngắn nhất. Khi có nhiều ứng viên hợp lệ, trả danh sách ứng viên và cờ ambiguous kể cả khi có ứng viên đứng đầu. Batch resolve và UI dùng cùng thứ tự.

**Reason** — Người dùng chấp thuận đề xuất số 2 của TASK-005. Quy tắc giúp kết quả có thứ tự dự đoán được, đồng thời giữ thông tin để UI thể hiện và cho chọn khi mơ hồ.

**Consequences** — TASK-053 đặc tả cách đo độ ngắn và tie-break ổn định trước khi triển khai; không dựa vào thứ tự DB. TASK-054 và TASK-075 dùng kết quả/định danh tương ứng. Đây chưa phải thay đổi runtime.

## DEC-005 — Đặt mục tiêu collection ở 10.000 file
Date: 2026-10-18 · Status: Accepted · Related: TASK-005

**Problem** — Cần quy mô cụ thể để chọn fixture và đánh giá watcher, metadata cache, tree render.

**Options**
- A — Mục tiêu 1k file. Chi phí kiểm chứng thấp nhưng phạm vi nhỏ.
- B — Mục tiêu 10k file. Bao phủ quy mô đã đề xuất với fixture 1k/5k đối chiếu.
- C — Mục tiêu 100k file. Phạm vi rộng hơn nhưng đòi hỏi thêm fixture và ngân sách chưa được đo.

**Decision** — Lấy 10.000 file làm quy mô collection mục tiêu; baseline vẫn đo 1k, 5k và 10k. Đây là mục tiêu nghiệm thu, không thêm giới hạn từ chối collection lớn hơn.

**Reason** — Người dùng chấp thuận đề xuất số 3 của TASK-005. Mục tiêu này xác định khối lượng kiểm chứng trước khi thay watcher/cache.

**Consequences** — TASK-038 đo đủ ba kích thước. Ngân sách thời gian/bộ nhớ chỉ chốt tại TASK-041 sau số đo trên ba OS; chưa coi mục tiêu quy mô là bằng chứng hiệu năng đạt.

## DEC-006 — Giải quyết conflict bằng so sánh và lựa chọn, giữ recovery draft
Date: 2026-10-18 · Status: Accepted · Related: TASK-005

**Problem** — External change, rename/delete hoặc lỗi trong save có thể khiến bản đang sửa khác bản trên đĩa.

**Options**
- A — So sánh và để người dùng chọn bản, giữ recovery draft. Phù hợp các nhánh conflict đã yêu cầu nhưng cần thao tác của người dùng.
- B — Merge ba chiều tự động. Có thể giảm thao tác khi merge được nhưng cần quản lý bản gốc và thêm quy tắc/xử lý xung đột.

**Decision** — Trong phạm vi này, cung cấp so sánh và lựa chọn bản của mình/bản ngoài; giữ recovery draft trước nhánh có thể loại bỏ nội dung. Không triển khai merge ba chiều tự động. Ghi đè vẫn phải qua precondition/token hợp lệ.

**Reason** — Người dùng chấp thuận đề xuất số 4 của TASK-005; phạm vi ưu tiên bảo toàn nội dung và quyền lựa chọn khi xử lý conflict.

**Consequences** — TASK-063 bao phủ giữ bản mình, lấy bản ngoài, file ngoài bị xóa/đổi tên và thay đổi trong lúc save; không bỏ recovery ở bất kỳ nhánh có nguy cơ mất dữ liệu nào. CAS và receipt đã lên kế hoạch vẫn giữ.

## DEC-007 — Cho phép fast-check và dependency-cruiser trong devDependencies
Date: 2026-10-18 · Status: Accepted · Related: TASK-005

**Problem** — Save state machine cần kiểm tra nhiều thứ tự sự kiện; quy tắc phụ thuộc frontend cần kiểm tra tự động.

**Options**
- A — Tự viết generator chuỗi sự kiện và rule kiểm phụ thuộc. Ít package nhưng phải tự duy trì generator và phân tích dependency.
- B — fast-check và dependency-cruiser ở devDependencies. Có công cụ chuyên dụng nhưng tăng dependency phục vụ phát triển.

**Decision** — Cho phép thêm fast-check và dependency-cruiser vào devDependencies khi triển khai task tương ứng: fast-check ở TASK-061, dependency-cruiser ở TASK-071. Không đưa hai package vào dependencies runtime.

**Reason** — Người dùng chấp thuận đề xuất số 5 của TASK-005. Hai công cụ phục vụ model-based tests và kiểm tra boundary theo kế hoạch.

**Consequences** — Chưa cài package trong TASK-005. Task triển khai cập nhật lockfile, chọn phiên bản tương thích lúc thực hiện và ghi bằng chứng sử dụng; các gate cycle/boundary hiện có vẫn cần được đáp ứng.

## DEC-008 — Nghiệm thu Windows trước, tách kiểm chứng Linux/macOS
Date: 2026-10-18 · Status: Superseded by DEC-013 · Related: TASK-086, TASK-007, TASK-008, DEC-003

**Problem** — Máy dev Windows không thể cung cấp bằng chứng native Linux/macOS; chờ đủ ba OS đang chặn đóng task dù phần sửa và checks Windows đã đạt.

**Options**
- A — Chỉ Done khi đủ ba OS trên từng task. Bằng chứng gắn từng task nhưng chặn tiến độ khi thiếu runner.
- B — Done theo acceptance Windows, chuyển kiểm chứng Linux/macOS sang một task riêng. Tiếp tục triển khai được nhưng phải giữ phần kiểm chứng nền tảng trong nghiệm thu tổng thể.

**Decision** — Theo yêu cầu trực tiếp của người dùng, nghiệm thu task trên Windows trước; Done khi checks Windows pass. TASK-086 quản lý phần native Linux/macOS và đối chiếu toolchain CI ghim. Không đổi phạm vi hỗ trợ Windows/Linux/macOS tại DEC-003.

**Reason** — Người dùng chọn tách công việc nền tảng để tiến hành tuần tự trên môi trường hiện có.

**Consequences** — TASK-007 được Done từ kết quả Windows đã có; TASK-008 chạy fmt/clippy/test Windows. Các task tiếp theo phải ghi bằng chứng Windows và chuyển checks ngoài Windows về TASK-086 khi áp dụng. Gate nghiệm thu tổng thể vẫn phải có bằng chứng native Linux/macOS; không suy ra pass từ Windows.

## DEC-009 — Chỉ định profile native zlib-ng dùng CRT tương thích Rust
Date: 2026-10-18 · Status: Accepted · Related: TASK-087

**Problem** — Linker Windows báo LNK4098. dumpbin xác nhận libz-ng-sys 1.1.29 tạo zlibstatic-ngd.lib yêu cầu MSVCRTD; các native libraries sqlite3, bzip2, zstd và vswhom yêu cầu MSVCRT.

**Context** — Chuỗi dependency là zip → flate2 → libz-ng-sys. Build script libz-ng-sys dùng CMake; cmake 0.1.58 chọn Debug khi OPT_LEVEL=0, RelWithDebInfo khi OPT_LEVEL=1 và DEBUG=true. CMake project chọn runtime Debug trong cấu hình Debug.

**Options**
- A — Thêm NODEFAULTLIB để bỏ thư viện xung đột. Ít thay đổi nhưng không sửa native library đã được build cho runtime khác.
- B — Đặt opt-level=1 riêng cho libz-ng-sys trong profile.dev.package; test kế thừa. CMake chuyển sang RelWithDebInfo, dùng CRT không Debug tương thích Rust. Không thay version, feature hoặc compression backend.
- C — Vendor/patch build script dependency để ép CMAKE_MSVC_RUNTIME_LIBRARY. Điều khiển trực tiếp nhưng thêm nguồn vendor và chi phí duy trì cho thay đổi nhỏ này.

**Decision** — Dùng B: [profile.dev.package.libz-ng-sys], opt-level=1 trong src-tauri/Cargo.toml. Xác minh directives của library mới và kết quả link không còn LNK4098, rồi chạy đầy đủ gate backend Windows.

**Reason** — Bằng chứng native chỉ ra đúng dependency và nguồn chọn profile. Package override sửa cấu hình tạo thư viện mà không che cảnh báo hoặc đổi implementation ZIP. Cargo hỗ trợ package profile overrides và test kế thừa dev.

**Consequences** — Chỉ native zlib-ng trong dev/test được tối ưu mức 1; release giữ profile cũ, code app vẫn giữ debug. Cấu hình áp dụng portable, Linux/macOS kiểm chứng riêng TASK-086. Không sửa Cargo cache, không thêm linker suppression. Nguồn tham khảo: https://doc.rust-lang.org/cargo/reference/profiles.html.

## DEC-010 — Quick Open chờ selection queue trước fallback open
Date: 2026-10-18 · Status: Accepted · Related: TASK-011, TASK-067

**Problem** — Quick Open vừa selectEntry (kích hoạt selection effect trong App), vừa openFile trực tiếp. Hai open request cạnh tranh; request bị thay thế có thể restoreDisplayedSelection về note cũ. Regression ghi Third.md, Third.md, First.md.

**Options**
- A — Tiếp tục mở trực tiếp và điều chỉnh thời gian bằng delay. Không giải quyết ownership hoặc bảo đảm hết race.
- B — Chờ selectionTransition hiện có, kiểm tra selection/collection vẫn là intent ban đầu, chỉ fallback open nếu file chưa đúng. Sửa hẹp, giữ các contract và đường save.
- C — Viết lại toàn bộ selection coordinator ngay. Bao quát hơn nhưng thuộc TASK-067 và tăng phạm vi Phase 0.

**Decision** — Dùng B. App.openQuickCandidate await selectionTransition sau selectEntry; bỏ qua fallback khi selection/collection đã đổi. Giữ fallback để tương thích các candidate chưa được selection effect mở.

**Reason** — Bằng chứng đỏ/IPC chỉ rõ hai đường mở cùng cạnh tranh. Dùng một queue hiện có loại race mà không đưa rebuild Phase 5 vào bản vá.

**Consequences** — Quick Open, collection overview và content search dùng cùng điều phối. Regression phải giữ một read cho intent thường, đúng path/content. TASK-067 sau này vẫn phải bảo toàn quy tắc này khi thêm cancellation tổng quát.

## DEC-011 — Native Git pre-push hooks với Node runner
Date: 2026-10-19 · Status: Accepted · Related: TASK-013

**Problem** — Repo cần chặn type/lint failures trước push và cài hook tái lập trên Windows/fresh clone.

**Options**
- A — Husky hoặc framework hook tương tự. Có lifecycle hỗ trợ nhưng thêm dependency cho một hook.
- B — Git core.hooksPath local và .githooks versioned, Node runner/installer. Dùng Git/Node hiện có; cần tự kiểm tra newline/mode và preserve hooks hiện hữu.

**Decision** — Dùng B. prepare và hooks:install chạy installer local; pre-push gọi Node runner chạy typecheck rồi lint, propagate exit code. .gitattributes giữ hook LF và Git index giữ executable. Installer giữ cấu hình/custom hooks khác, skip source archive không Git.

**Reason** — Phạm vi chỉ một gate trước push, không cần dependency mới. Git fixture kiểm chứng chính hook bằng push fail/pass; direct Node/npm-cli invocation tránh shell .cmd fallback trên Windows.

**Consequences** — Maintainer cài dependencies hoặc chạy hooks:install sau clone. Custom-hook users tích hợp runner vào hook riêng. test:hooks dùng TypeScript/ESLint thật, local bare remote, fresh clone và không ghi remote production. Nguồn: https://git-scm.com/docs/githooks, https://docs.npmjs.com/misc/scripts/.

## DEC-012 — Version policy main với status checks trực tiếp
Date: 2026-10-19 · Status: Superseded by DEC-013 · Related: TASK-014, TASK-015

**Problem** — Main chưa protected và năm CI push gần nhất fail. Cần yêu cầu các job canonical và ba backend OS đạt trước merge.

**Options**
- A — Thêm aggregate job rồi chỉ bắt buộc aggregate. Giữ một context ổn định nhưng thêm job phụ thuộc và logic xác minh trạng thái/skipped.
- B — Bắt buộc sáu contexts hiện hữu trực tiếp, version policy và validate mapping với YAML. Không thêm runner nhưng phải cập nhật mapping khi đổi tên job/matrix.

**Decision** — Dùng B: frontend, browser, phase0-smoke và backend ba OS từ app 15368 đã được xác minh qua API. strict=true, enforce_admins=true; không cho force push/delete main. Script verify-policy kiểm tra mapping/ba OS/fail-fast. Áp dụng policy bằng admin API ngoài workflow CI.

**Reason** — Các check names/App ID đã được xác minh trên repo thực. Validator chặn drift, còn GitHub enforce check nguồn đúng app mà không thêm token admin vào CI.

**Consequences** — CI chạy hook/policy regressions; policy áp dụng cho admin. PR lỗi type phải blocked. Ba main push xanh vẫn cần lịch sử thực; không được suy từ local hoặc tạo push giả để đủ số lần.


## DEC-013 — Focus current rebuild on Windows
Date: 2026-10-19 · Status: Accepted · Related: TASK-089; supersedes DEC-003, DEC-008 and the platform scope of DEC-012.

**Problem** — The user now requests work only on Windows.

**Options**
- A — Keep three OS gates: continues native coverage but requires work outside the requested scope.
- B — Run all gates on Windows and pause native follow-ups: matches current scope but leaves other platforms unverified.

**Decision** — Use B. Require frontend, browser, phase0-smoke and backend (windows-latest); pause TASK-086. Preserve existing non-Windows implementations.

**Reason** — Explicit user direction supersedes the earlier three-platform acceptance scope.

**Consequences** — Linux/macOS failures are retained as historical evidence, with no fixes or verification scheduled. TASK-014 still needs three genuine green main push runs under Windows scope.

## DEC-014 — Require explicit document write preconditions
Date: 2026-10-19 · Status: Accepted · Related: TASK-018.

**Problem** — Optional tokens allow callers to bypass conflict checks.

**Options**
- A — Keep optional tokens and validate callers: compatible but leaves a blind-write path.
- B — Require a tagged Version/CreateNew/Overwrite union: changes contracts and ports but makes every write intent explicit.

**Decision** — Use B. Existing and overwrite writes recheck the observed disk token immediately before publication; CreateNew delegates to exclusive create_file. Only the IPC boundary accepts an omitted value to return precondition_required.

**Reason** — This implements the approved task requirement and preserves external changes across ordinary and explicit-overwrite saves.

## DEC-015 — Report post-commit failures as receipt warnings
Date: 2026-10-19 · Status: Accepted · Related: TASK-019, TASK-020.

**Problem** — Returning an error after the new bytes are published causes callers to retain an old token and retry an already committed save.

**Options**
- A — Return an error for backup cleanup: reports maintenance failure but misrepresents the disk version.
- B — Return the committed token with warnings: preserves save truth while surfacing maintenance failure separately.

**Decision** — Use B. Precommit errors remain errors; cleanup/durability failures after publication become receipt warnings. Frontend shows a dismissible save notice and advances the token/clean state without retrying.

**Reason** — Disk publication is the save boundary. A real Windows locked-backup regression confirms the new bytes/token exist even when backup deletion fails.

## DEC-016 — Lifecycle and navigation workflow ownership
Date: 2026-10-21 · Status: Accepted · Related: TASK-108 (plan TASK-008)

**Problem** — App mixes startup subscriptions, close/save barriers, selection queues and rendering, making lifetime and navigation regressions difficult to isolate.

**Options**
- A — Keep all orchestration in App; fewer modules but unrelated rendering and subscription lifetimes remain coupled.
- B — Extract narrowly owned workflows with explicit UI callbacks; adds wiring but retains existing store/API boundaries and testable close behavior.

**Decision** — Use AppLifecycleWorkflow for startup/subscription/close ownership and NavigationWorkflow for serialized selection and search/history navigation. Keep rendering and modal signals in App. Register cleanup synchronously and dispose subscriptions even if their asynchronous registration finishes after unmount.

**Reason** — This moves existing behavior without introducing an event bus or changing save ordering, keyboard shortcuts or modal timing.

## DEC-017 — Document session owns coordination
Date: 2026-10-21 · Status: Accepted · Related: TASK-109 (plan TASK-009), DEC-014, DEC-015

**Problem** — Module-global editor coordination mixes the view facade with document identity, request generations, serialized saves and recovery ownership.

**Options**
- A — Keep the singleton store as the coordination implementation; existing callers remain simple but sessions cannot be instantiated or tested independently.
- B — Move coordination into a session factory and keep the singleton facade; selection becomes an injected port and the existing persistence/state machine remains intact.

**Decision** — createDocumentSession owns the existing reactive state, save queue/barriers, document generations and recovery lifecycle. editorStore instantiates one session with the UI selection port. Editor owns CodeMirror state and uses the session identity to reset history on actual document switches.

**Reason** — This creates an isolated test boundary without changing saved formats, write preconditions, receipt warnings, save ordering or undo behavior.

## DEC-018 — Reuse parser-owned table models
Date: 2026-10-22 · Status: Accepted · Related: TASK-114 (plan TASK-013)

**Problem** — Profiling the fixed mixed-widget document shows unchanged table cell/inline models being rebuilt on every edit and repeated lookup.

**Options** — Reparse all tables on every request (simple, but repeats dominant allocation); maintain a separate changed-range parser/index (more invalidation machinery); reuse parser subtree models with source verification and weak ownership (keeps the existing parser authoritative).

**Decision** — Use weak EditorState/tree keys, checking the current syntax tree on every lookup and the full table source before subtree reuse. Map all nested UTF-16 offsets when a reused table moves. Structural edit drafts copy alignment arrays. Skip table inline descendants in the fenced-code scan.

**Reason** — This removes measured repeated model work while preserving background parser refresh, source fidelity and parser-defined table boundaries. Weak keys avoid retaining document history in a global cache; no new index, public API or editor mode is introduced.

## DEC-019 — Resolve ambiguous note links with explicit candidates
Date: 2026-10-23 · Status: Accepted · Related: TASK-115, DEC-CORE-01

**Problem** — A single-row exact-name lookup can choose an arbitrary duplicate and misses Markdown files reachable through FolderRefs when those folders are collapsed or unwatched.

**Decision** — Resolve a note name to the complete bounded candidate set across collection files, nested groups and FolderRef contents. Keep deterministic ranking, open a sole candidate directly, and require an accessible keyboard choice for duplicates. Cancellation is distinct from a missing link, and a traversal that hits its cap fails closed instead of presenting partial results. Inject the note-link collection/navigation/cache context so collection state does not import its CodeMirror extension.

**Reason** — This records the approved DEC-CORE-01 behavior while preserving FolderRef read safety, source Markdown, and explicit user choice.

## DEC-020 — Install trusted editor contributions statically
Date: 2026-10-25 · Status: Accepted · Related: TASK-116, DEC-017, DEC-019

**Problem** — Editor extensions, chart behavior, fixed template actions, and note-link services are assembled through separate imports and singleton handler registrations. Each new built-in action must otherwise create another registration, cleanup path, and view-state guard.

**Options**
- A — Keep the scattered imports and singleton registration functions. This minimizes refactoring, but lifecycle ownership and stale-view checks remain distributed across call sites.
- B — Define trusted built-in contributions in one static registry and install them with an explicit per-EditorView context that returns cleanup functions. This centralizes lifecycle and guards while keeping every provider in reviewed application source.
- C — Add a runtime plugin manifest and registration system. This permits dynamic providers but adds loading, trust, compatibility, and disposal behavior outside the current requirement.

**Decision** — Use B. The editor contribution list remains static and internal. Each installation receives the current view/session services, and its disposer is called with that view's lifecycle. Contributions that mutate a document must check that the view is current and writable before dispatching.

**Reason** — The requested additions are trusted application features. A static registry provides one lifecycle boundary without creating runtime extension or provider APIs, while retaining the document-session and injected note-link boundaries from DEC-017 and DEC-019.

**Consequences** — `Editor` owns the registry installation for each view. Mode reconfiguration may select extensions but does not register duplicate global handlers. Chart.js remains lazily imported, and existing chart, template, formatting, and note-link contracts remain covered by focused tests.

## DEC-021 — Quick Notes journal and acknowledgement recovery
Date: 2026-10-26 · Status: Accepted · Related: TASK-121, plan DEC-QN-01–02

**Problem** — A process may terminate before debounce, or after SQLite commit before the frontend receives the receipt. Edits can also arrive while a write is in flight; blind replay could overwrite another session's newer revision.

**Decision** — Use a dedicated SQLite WAL database with FULL synchronous commits and revision-CAS operations. Persist each write's unique operation ID with the note; replay of that same operation is idempotent. Before native dispatch, journal the pending write ID alongside the latest draft and its durable base revision. A draft may replay automatically only against its exact base revision, or the immediately following revision bearing its own pending write ID. Otherwise expose conflict and retain both native and local text. Recovery never creates a missing note; update-only replay cannot resurrect deleted identities. Keep one localStorage snapshot per active coordinator (bounded note count, no body-size truncation); quota failures retain drafts in memory and block safe-close until successful flush. UI and lifecycle consumers must use the exposed state/flush barrier in tasks 019–021.

**Alternatives** — Debounce alone loses pre-commit input; blind journal replay can roll back another writer; per-keystroke native fsync adds blocking work to the input path.

**Consequences** — Only journal writes successfully accepted by the storage API are recoverable after a crash. No instantaneous-power-failure guarantee. An unavailable/failed journal is explicitly unsafe; no automatic eviction of unsaved drafts.


## DEC-022 — Share literal slash templates across Markdown and code files
Date: 2026-10-26 · Status: Accepted · Related: TASK-122, user request

**Decision** — Supply the file kind through an EditorState facet. Template insertion is literal in code files and keeps Markdown code-context guards in Markdown files. Offer builtin commands and saved template names in the same slash menu. Direct /name matches saved names case-insensitively; /template and its colon/space namespace list/filter saved templates. Builtin/template name collisions remain separate visible choices; builtin commands sort first, and the template namespace disambiguates reserved names. Chart commands insert their explicit Markdown source when selected in a code file. No command expands without selection/acceptance. Code mode uses the same revision/session/range revalidation and history boundary as Markdown.

**Reason** — The user asks for templates in code mode, direct named slash suggestions, and /chart discovery. File-kind context distinguishes a code file from a Markdown literal fence without relying on grammar node names from unrelated languages.


## DEC-023 — Own Quick Notes separately from the main document
Date: 2026-10-27 · Status: Superseded by DEC-025 · Related: TASK-125, plan DEC-QN-03/05

**Decision** — The App owns a Quick Notes workspace/controller that opens a modal panel independent of collection selection. Each active note has its own source EditorView and task-018 session; the main editor remains mounted with its content/history/selection. Serialize create/open/rename/delete actions, flush before transitions, and check explicit delete receipts before retiring the session and cleaning matching journals. Preserve recovery entries and expose conflicts or missing-native drafts for explicit review. Summary display titles are derived natively without loading all note bodies into a frontend cache. Extend the existing generic app-close barrier with an additional editor flush callback; tray/hide/global-hotkey behavior remains the separately planned task 021.

**Reason** — Reusing editorStore would mix disk-file and SQLite ownership, while holding a permanent operation lease could deadlock native close. The existing persistence session and explicit close callback keep the newly exposed UI safe without altering the main document lifecycle.

## DEC-024 — Compact resizable Quick Notes geometry
Date: 2026-10-27 · Status: Superseded by DEC-025 · Related: TASK-127, future plan TASK-021

**Problem** — The Quick Notes panel occupies too much of the screen; the user requests a small capture window with grow/shrink controls for both in-app and future companion surfaces.

**Options** — An always-visible sidebar makes browsing immediate but forces a large minimum width; an on-demand library gives typing more room at the cost of one extra click. Fixed pixels are predictable but do not follow screen size; proportional defaults adapt to available space and need minimum/maximum bounds.

**Decision** — Default the in-app panel to 25% of its viewport width and 50% height, bounded by a usable 280×260 minimum and viewport margins. Allow browser-native bottom-right resizing in both directions within those bounds. Show the library on demand and keep New Note/close directly accessible. Each new panel opening starts from the compact default. For the future native companion, use 25% of the current monitor work-area width and 50% height in logical units, with native window resizing and on-screen minimum/bounds. This records the companion requirement; no companion/hotkey is created by TASK-127.

**Reason** — A hidden library preserves typing space at the requested width. Native resize avoids an extra pointer-drag subsystem for an in-app modal; native window resize fits the eventual companion surface. Viewport bounds keep controls reachable when the main app is smaller than the monitor.

## DEC-025 — Always open Quick Notes in a native companion
Date: 2026-10-27 · Status: Accepted · Related: TASK-128; supersedes DEC-023/024 surface and geometry choices

**Problem** — The user requires Quick Notes always be a movable companion, with a polished titlebar, persistent Always on top and prior-position restore.

**Options** — Keep a modal for main-window capture and introduce a second companion surface (simpler migration, two user flows), or use one dedicated native window for every launch (one user flow, explicit native lifecycle). Add companion preferences to whole-file app settings (central schema, competing stale saves between windows), or store two versioned surface-specific localStorage keys (isolated updates, WebView persistence scope).

**Decision** — The main header launches/focuses a single `quick-notes` WebviewWindow through the platform gateway. A dedicated entry owns its workspace and source view; no Quick Notes modal or editor state remains in App. Native default size is one-quarter monitor work-area width and one-half height in logical units, with bounded minimums and native resizing. Use a custom branded titlebar for native dragging/minimize/close. Opening an already-present window focuses its current note; closing and creating a new window starts a fresh note. Its own native close listener vetoes default destruction until journal/native flush succeeds. The main window may close while the companion continues.

Persist pin and logical outer position under versioned companion-only localStorage keys; restore/clamp position to available monitor work areas, falling back to the current monitor. Generation checks prevent stale movement reads from overwriting later positions. A pending/failed native pin update is visible and rolls back its checkbox/preference. The dedicated capability exposes only required window actions; window creation is granted to main. Global shortcut/tray/autostart and port are still separate future work.

**Reason** — A native window supports real OS z-order, free movement and independent lifetime. Dedicated preference keys avoid overwriting theme/settings snapshots across windows. Existing SQLite/recovery ownership and data-safety rules from DEC-021/023 remain unchanged; only the surface and close owner move.

## DEC-026 — Rewrite frontend in Rust GPUI with Tauri-decoupled Windows/Linux backend
Date: 2026-12-20 · Status: Accepted · Related: `docs/gpui-frontend-spec.md`, `src-tauri`, `crates/collectives-gpui`, TASK-144..TASK-150

**Problem** — On branch `GPUI`, the entire SolidJS/CodeMirror/Tauri-WebView frontend must be rewritten in Rust using Zed's GPUI framework with full feature parity, while ensuring any backend changes run cleanly on both Windows and Linux without requiring WebView runtimes (`WebView2` / `webkit2gtk`).

**Options**
- A — Build raw custom widgets directly on bare `gpui = "0.3.0"` while keeping `tauri` unconditionally linked in `src-tauri`. Pros: direct low-level GPUI API. Cons: requires rebuilding basic scrollbars, virtual trees, text/rope inputs, syntax highlighting, menus, and dialogs from scratch; unconditional `tauri` dependency pulls `webkit2gtk` sys crates on Linux even when no WebView is used.
- B — Introduce a Cargo workspace with `crates/collectives-gpui` built on `gpui-kit = "0.10.0"` (`gpui-pre` 0.3.12 + `gpui-component` 0.10 + `gpui-base` 0.10 + `syntect`, X11 + Wayland on Linux, DirectX 11 + DirectWrite on Windows; chosen over `gpui-kit` 1.0.0 because 1.0.0 uses unstable Rust 1.100+ stdlib items `str::trim_prefix` and `std::mem::DropGuard` that fail `E0658` on `rustc 1.99.0`) calling `tauri_app_lib::application::services::AppServices` directly in-process, with `tauri` gated behind an optional `tauri-runtime` feature and replaced at the service boundary by cross-platform `AppPaths` (`%APPDATA%` / `$XDG_DATA_HOME`) and a pure-Rust `EventSink` channel. Pros: zero IPC serialization overhead, zero Linux WebKitGTK build coupling, battle-tested GPUI text/rope/virtual-list/dialog primitives alongside custom Collectives Markdown live-preview/table/chart views, and 100% reuse of existing SQLite/document/watcher repositories and tests. Cons: requires a clean feature boundary in `src-tauri`.

**Decision** — Use B. Gate `tauri` and `ipc/` behind an optional `tauri-runtime` feature in `src-tauri`, add cross-platform `AppPaths` and `EventSink` constructors to `AppServices` and `WatchManager` for Windows and Linux, and implement the full Collectives UI in `crates/collectives-gpui` using `gpui-kit = "0.10.0"`, `rfd`, and `open` per `docs/gpui-frontend-spec.md`.

**Reason** — Calling `AppServices` in-process eliminates WebView IPC latency and JSON serialization while preserving every existing data-safety invariant (`DEC-001`..`DEC-025`). Feature-gating `tauri` guarantees Linux builds only need standard Rust + Wayland/X11 libraries, and `gpui-kit` provides verified GPUI 0.3 primitives and headless test support on Rust 1.99.0.

**Consequences** — `rust-toolchain.toml` advances to `1.99.0` on branch `GPUI` for Rust 2024 edition support in GPUI 0.3. WebView `localStorage` keys move to atomic JSON files under `<app_data_dir>/ui-state/`. Existing backend tests continue running against `tauri_app_lib`.

## DEC-027 — Match Linux 8 MiB main-thread stack on Windows MSVC and defer GPUI child-to-root callbacks
Date: 2026-12-21 · Status: Accepted · Related: `crates/collectives-gpui/build.rs`, `crates/collectives-gpui/src/app.rs`, `crates/collectives-gpui/src/shell/app_shell.rs`, `docs/gpui-known-issues.md`, TASK-152

**Problem** — On Windows MSVC debug builds, opening a real Markdown document with syntax-highlighted fenced code blocks overflowed the default 1 MiB main-thread stack during synchronous `open_window` -> `Window::draw` -> `gpui_base::TextView` -> `syntect`/`fancy_regex`/`regex_automata` lazy grammar compilation (~995 KiB measured across 472 native frames). Additionally, synchronous `ShellCallbacks` and `EditorViewEvent` handlers triggered from inside `CollectivesShellView` / `EditorView` `cx.listener(...)` closures re-entered `CollectivesApp::sync_all_views` -> `entity.update(...)`, panicking with GPUI's entity double-lease guard (`cannot update ... while it is already being updated`).

**Options**
- A — Increase `opt-level` for all dependencies in dev builds and keep synchronous child-to-parent entity updates. Slower debug builds, brittle against GPUI entity re-entrancy whenever any callback syncs views.
- B — Reserve an 8 MiB main-thread stack on Windows MSVC (`cargo:rustc-link-arg-bins=/STACK:8388608` in `crates/collectives-gpui/build.rs`, no-op on Linux/macOS), split large `render` methods with `#[inline(never)]` helpers, and defer all child view callbacks (`ShellCallbacks`) and `EditorViewEvent` subscriptions via `Window::defer`.

**Decision** — Use B. Match Linux's 8 MiB default stack size on Windows MSVC binaries, keep GPUI `render` stack frames compact via `#[inline(never)]` helpers, and schedule cross-entity root synchronization from child view callbacks/events through `Window::defer`.

**Reason** — Native Win32 stack walking (`StackWalk64`) proved the overflow was deep non-recursive layout + `syntect`/`fancy_regex` regex compilation in unoptimized debug builds (~1.0 MiB), not infinite recursion; matching Linux's 8 MiB stack eliminates the OS discrepancy without penalizing dev compile times, while `Window::defer` enforces a clean single-lease boundary between child views and `CollectivesApp`.

**Consequences** — Windows MSVC binaries reserve 8 MiB main-thread stack (`SizeOfStackReserve=8388608`); Linux builds are unaffected. All new child-to-coordinator GPUI callbacks that may update sibling or source entities must dispatch through `Window::defer` rather than re-entering `entity.update(...)` synchronously inside a listener.
