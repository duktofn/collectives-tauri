# TASK-143 — Equal configurable tab width in Settings and expanded programming language syntax highlighting

**State:** Done
**Completed:** 2026-12-20
**Commit:** `54c8bf5`

## Summary
1. **Equal fixed tab width (`--tab-width`)**: Updated `.editor-tab` in `src/styles/workspace-polish.css` to `flex: 0 0 var(--tab-width, 160px)` with fixed `width`/`min-width`/`max-width` so every open-file tab in the topbar has an identical width and scrolls horizontally without shrinking.
2. **Configurable `Tab width` setting**: Added persisted `tabWidth` (`100`–`280px`, step `10`, default `160px`) across `src/types/index.ts`, `src-tauri/src/settings.rs`, `src-tauri/src/ipc/dto.rs`, `src/lib/themeEngine.ts` (`--tab-width`), `src/lib/startupThemeCache.ts` (synchronous startup hydration), and `src/components/theme/ThemePanel.tsx` (Settings → Behavior slider + Reset).
3. **Expanded programming language syntax highlighting**:
   - Mapped previously unstyled Lezer and legacy StreamLanguage highlight tags (`atom`, `standard(variableName)`, `definition(variableName)`, `special(variableName)`, `local(variableName)`, `regexp`, `escape`, `special(string)`, `operatorKeyword`, `namespace`, `labelName`, `color`, `unit`, `inserted`, `deleted`, `changed`) in `src/lib/cm-extensions/code-presentation.ts` and `code-presentation.css`, plus special filename detection (`CMakeLists.txt`, `Dockerfile*`, `Gemfile`, `Rakefile`, `Podfile`, `Vagrantfile`, `Jenkinsfile`).
   - Added 17 custom `LanguageDescription` grammars and aliases in `src/lib/cm-extensions/code-languages.ts` alongside all `@codemirror/language-data` languages: Zig, HLSL/ShaderLab/CG, GLSL, WGSL, GDScript, Elixir, GraphQL, Terraform/HCL, Nix, Prisma, Solidity, Makefile, Windows Batch, Dotenv, Svelte, Astro, JSONC, and extended Shell/PowerShell/XML/CSS/YAML aliases (covering Unity `.shader`, `.cginc`, `.uss`, `.uxml`, `.asmdef`, `.csproj`, `.meta`, `.asset`, etc.).
   - Expanded `contracts/file-capabilities.v1.json` to 94 declared extensions, regenerated `src/shared/fileCapabilities.generated.ts` and `src-tauri/src/file_capabilities_generated.rs`, and added readable labels and Seti icon mappings in `src/shared/fileTypePresentation.ts`.

## Verification (Windows)
- Toolchain: Windows, Node `v24.20.0`, TypeScript `5.6.2`, ESLint `9.39.4`, Vitest `4.1.9`, Vite `6.4.3`, Playwright `1.62.1`, Rust `rustc 1.99.0` (Windows MSVC).
- `npm run typecheck` — passed (0 errors).
- `npm run lint` — passed (`eslint . --max-warnings 0`).
- `npm run check:contracts` — passed (39 commands, 4 events, 94 extensions, 0 boundary violations).
- `npm run test -- --run` — passed (68/68 suites, 504/504 tests, including 42 new tests in `src/lib/cm-extensions/code-languages.test.ts` and `fileTypePresentation.test.ts`).
- `cargo test --manifest-path src-tauri/Cargo.toml settings` — passed (4 unit + 1 quick_notes_storage + 4 settings_integrity tests).
- `npm run build` — passed (`vite build` succeeded).
- `npx playwright test e2e/editor-tabs-and-sidebar.spec.ts e2e/workspace-ux.spec.ts` — passed (19/19 tests, verifying equal default `[160, 160, 160]` tab widths, live Settings → Behavior update to `[220, 220, 220]`, and highlighted syntax tokens rendered in `Code.zig`).
- Note: Linux/macOS validation remains Paused under `TASK-086` (`DEC-013`).
