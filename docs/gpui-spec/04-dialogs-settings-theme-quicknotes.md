# 04 — Dialogs, Settings, Theme Engine & Quick Notes Specification

> **Wave 1 Audit** for rewriting the Collectives desktop frontend in **Rust GPUI** (Windows and Linux targets) on branch `GPUI`.
> Every hex/RGBA color, CSS token, setting bound, JSON schema field, keyboard rule, and lifecycle invariant below is verified directly against the current Tauri + SolidJS codebase (`src/` and `src-tauri/src/`).

---

## 1. Theme Engine & Design Tokens

### 1.1 Source Files Audited
- `src/styles/variables.css` — authoritative dark/light product colors, typography, radii, shadows, transitions.
- `src/styles/design-tokens.css` — primitive spacing, font-size, line-height, z-index, layout dimensions, motion tokens (`--ds-*`).
- `src/styles/design-aliases.css` — semantic aliases mapping `--ds-*` to legacy variables owned by `variables.css`.
- `src/styles/design-system.css` — base controls (`.ds-button`, `.ds-icon-button`), reduced-motion, forced-colors rules.
- `src/styles/workspace-polish.css` — island layout shell tokens, density overrides, Settings slide-in animation.
- `src/App.css` — global reset, scrollbars, `.app-notice`, `.cm-wikilink-preview`, `.btn` variants, welcome/info screens.
- `src/lib/themeEngine.ts` — runtime CSS variable application, `@font-face` registration, `getDefaultThemeValues`.
- `src/lib/themeColors.ts` — hex accent normalization & derived hover/bg/on-accent contrast computation.
- `src/lib/appearanceColors.ts` — 15 code syntax color fields + 7 interface palette fields (dark/light defaults).
- `src/lib/builtinThemes.ts` — 18 inspired built-in theme seeds + WCAG 4.5:1 contrast adjustment generator.
- `src/lib/customThemes.ts` — `captureTheme`, `useTheme`, `useDefaultTheme`, `themeColorKey`, `defaultThemes`.
- `src/lib/startupThemeCache.ts` — synchronous pre-bundle theme snapshot (`collectives:startup-theme:v1`).
- `src-tauri/src/settings.rs`, `src-tauri/src/theme_io.rs`, `src-tauri/src/font_manager.rs` — backend persistence, schema, export/import, and font storage.

---

### 1.2 Exact Color Palettes (Dark & Light)

#### Core Product Tokens (`src/styles/variables.css`)

| Token | GPUI Role | Dark (default) | Light (`data-theme="light"` / `prefers-color-scheme: light`) |
|---|---|---|---|
| `--bg-primary` | Main canvas / editor / dialog bg | `#191816` | `#fbfaf8` |
| `--bg-secondary` | Sidebar, cards, panels, inputs | `#22201e` | `#f4f1ea` |
| `--bg-active` | Active/selected surface | `#2d2b27` | `#eae6db` |
| `--bg-hover` | Hovered row / control overlay | `rgba(255, 255, 255, 0.05)` | `rgba(0, 0, 0, 0.04)` |
| `--bg-modal` | Raised modal/toast/preview surface | `rgba(25, 24, 22, 0.95)` | `rgba(251, 250, 248, 0.95)` |
| `--color-text-primary` | Primary UI text | `#e6e3dd` | `#191919` |
| `--color-text-secondary` | Secondary labels / hints | `#a39f96` | `#706b64` |
| `--color-text-muted` | Muted text (same as secondary) | `#a39f96` | `#706b64` |
| `--color-note-text` | Note body text | `#e6e3dd` | `#191919` |
| `--color-h1` / `h2` / `h3` | Heading 1–3 | `var(--color-note-text)` (`#e6e3dd`) | `var(--color-note-text)` (`#191919`) |
| `--color-h4` | Heading 4 | `var(--color-text-secondary)` (`#a39f96`) | `var(--color-text-secondary)` (`#706b64`) |
| `--color-accent` | Brand / primary accent | `#e57e54` | `#c44e24` |
| `--accent-hover-target` | Color-mix hover target | `#ffffff` | `#000000` |
| `--color-accent-hover` | Accent hover state | `#ee9570` | `#b8441e` |
| `--color-accent-bg` | Subtle accent tint / selection bg | `rgba(229, 126, 84, 0.12)` | `rgba(217, 98, 54, 0.08)` |
| `--color-on-accent` | Text/icon on solid accent | `#191816` | `#ffffff` |
| `--color-border` | Standard dividers & borders | `#33312e` | `#e6e2d8` |
| `--color-border-hover` | Strong / hovered border | `#484541` | `#d2cdc0` |
| `--color-border-subtle` | Subtle hairline divider | `rgba(255, 255, 255, 0.02)` | `rgba(0, 0, 0, 0.03)` |
| `--color-arrow-hover-bg` | Tree chevron hover fill | `rgba(255, 255, 255, 0.06)` | `rgba(0, 0, 0, 0.05)` |
| `--color-danger` | Error / destructive text & border | `#e8654c` | `#b8441e` |
| `--color-danger-bg` | Error / destructive tint | `rgba(232, 101, 76, 0.12)` | `rgba(207, 75, 48, 0.08)` |
| `--color-warning` | Warning text | `#e0ac2b` | `#8a5a00` |
| `--color-warning-bg` | Warning tint / conflict box | `rgba(224, 172, 43, 0.12)` | `rgba(194, 136, 0, 0.08)` |
| `--color-success` | Success indicator / local dot | `#5bb37d` | `#2d6f4b` |
| `--color-code-bg` | Inline code background | `var(--bg-secondary)` (`#22201e`) | `var(--bg-secondary)` (`#f4f1ea`) |
| `--color-code-text` | Inline code text | `var(--color-accent)` (`#e57e54`) | `var(--color-accent)` (`#c44e24`) |
| `--color-selection` | Text selection highlight | `#d7d4f0` | `#d7d4f0` |
| `--color-link` | Hyperlink / WikiLink | `#7278f0` | `#4f46e5` |
| `--color-link-hover` | Hyperlink hover | `#6366f1` | `#4338ca` |

> **Audit Note — Subtle Discrepancies to Resolve in GPUI:**
> 1. `getDefaultThemeValues(false).colorCodeText` in `src/lib/themeEngine.ts` returns `#d96236` for light mode, whereas `variables.css` resolves `--color-code-text` via `var(--color-accent)` to `#c44e24`.
> 2. `themeColorFields` in `src/lib/appearanceColors.ts` lists solid hex defaults for `hover` (`#252422` dark, `#f1f0ee` light), while `variables.css` and `captureTheme()` fall back to translucent overlays (`rgba(255, 255, 255, 0.05)` dark, `rgba(0, 0, 0, 0.04)` light).
> 3. **Caret color**: Quick Notes editor explicitly sets `caret-color: var(--color-text-primary)` and cursor border `1.5px solid var(--color-text-primary)`.
> 4. **Modal backdrop overlay**: `.modal-layer-overlay` uses `rgba(0, 0, 0, 0.48)` (`color-mix(in srgb, #000000 48%, transparent)`); `.dialog-overlay` overrides to `rgba(0, 0, 0, 0.4)` with `backdrop-filter: blur(4px)`.
> 5. **System theme resolution**: When `theme === "system"`, remove explicit `data-theme` and follow OS `prefers-color-scheme: light | dark`.

#### Syntax Highlighting Tokens (`codeColorFields` in `src/lib/appearanceColors.ts`)

| Key (`CodeColors`) | CSS Variable | UI Label | Example | Dark Default | Light Default |
|---|---|---|---|---|---|
| `text` | `--syntax-text` | Code text | Punctuation and operators | `#e6e3dd` | `#191919` |
| `background` | `--syntax-background` | Code background | Code blocks and source files | `#22201e` | `#f4f1ea` |
| `keyword` | `--syntax-keyword` | Keywords | `if, return, class, match, def` | `#d798c6` | `#8a286b` |
| `modifier` | `--syntax-modifier` | Modifiers | `public, private, static, const, mut` | `#e891bd` | `#813994` |
| `type` | `--syntax-type` | Types | `int, String, Vec, class and struct names` | `#7fbfdf` | `#185c88` |
| `function` | `--syntax-function` | Functions / Methods | `main(), Awake(), validate()` | `#e5c07b` | `#795514` |
| `variable` | `--syntax-variable` | Variables / Parameters | `count, value, arguments` | `#c2a7ec` | `#6b3999` |
| `property` | `--syntax-property` | Fields / Properties | `self.name, this.count, JSON keys` | `#b5c5ec` | `#355b96` |
| `string` | `--syntax-string` | Strings / Characters | `"Hello", 'a', multiline strings` | `#a8c97b` | `#3b6622` |
| `number` | `--syntax-number` | Numbers / Constants | `42, 3.14, true, null, None` | `#e8b86e` | `#8f540f` |
| `comment` | `--syntax-comment` | Comments | `// comment, # comment, documentation` | `#a4a098` | `#6d6a65` |
| `annotation` | `--syntax-annotation` | Annotations / Attributes | `@Override, [SerializeField], #[derive], @staticmethod` | `#d6bc80` | `#806015` |
| `macro` | `--syntax-macro` | Macros / Preprocessor | `#include, #define, println!` | `#76c7ba` | `#17695e` |
| `lineNumber` | `--syntax-line-number` | Line numbers | Gutter text | `#a39f96` | `#706b64` |
| `activeLineNumber` | `--syntax-active-line-number` | Active line number | Uses Accent when left at default | `#e57e54` | `#c44e24` |

#### Accent Derivation Rules (`src/lib/themeColors.ts`)
- Valid custom accent format: 3-digit or 6-digit hex matching `/^#(?:[\da-f]{3}|[\da-f]{6})$/i`. Short 3-digit hex is expanded to 6-digit lowercase.
- Relative WCAG luminance $L = 0.2126 R' + 0.7152 G' + 0.0722 B'$ where $c' = c/12.92$ if $c \le 0.04045$ else $((c + 0.055)/1.055)^{2.4}$.
- Derived variables when custom accent is set:
  - `--color-accent`: normalized `#rrggbb`
  - `--color-accent-hover`: `mix(accent 88%, hover_target 12%)` (`#ffffff` in dark, `#000000` in light)
  - `--color-accent-bg`: `rgba(r, g, b, 0.12)`
  - `--color-on-accent`: `#000000` if $L > 0.179$, else `#ffffff`

#### Derived Theme Variables (`src/lib/themeEngine.ts`)
When `themeColors` overrides are present:
- `--bg-modal`: `mix(bg_primary 95%, transparent 5%)` (if `themeColors.background` is set)
- `--color-text-muted`: `themeColors.secondaryText`
- `--color-border-hover`: `mix(border 80%, text_primary 20%)` (if `themeColors.border` is set)
- `--color-border-subtle`: `mix(border 55%, transparent 45%)` (if `themeColors.border` is set)

#### Built-in Presets (`src/lib/customThemes.ts` & `src/lib/builtinThemes.ts`)
Total **21** picker entries under `Built-in themes` (`default:*`):
- `default:dark` — **Default Dark**
- `default:light` — **Default Light**
- `default:system` — **Follow system** (`Auto`)
- **18 inspired presets** (seeds run through `readable(color, surfaces, dark)` which linearly mixes toward `#ffffff` (dark) or `#000000` (light) in 1% steps until WCAG contrast $\ge 4.5$ against target background(s); `selection = mix(surface, accent, 0.3)`):

| ID | Name | Mode | Background | Surface | Border | Accent | Text | Muted | Code Bg |
|---|---|---|---|---|---|---|---|---|---|
| `default:pastel-dark` | Pastel Dark | dark | `#202127` | `#2d2e38` | `#43424d` | `#edbca4` | `#e2e0dc` | `#a6a3ad` | `#1b1c23` |
| `default:pastel-light` | Pastel Light | light | `#f0ece8` | `#e2dce9` | `#d0c6d2` | `#895c73` | `#3d3944` | `#716573` | `#e9e5e9` |
| `default:cerulean` | Cerulean | light | `#e8ecef` | `#c4d8e5` | `#b7c8d7` | `#385e87` | `#1c2b48` | `#4d6278` | `#e1e8ef` |
| `default:blues` | Blues | dark | `#14212c` | `#223746` | `#324b59` | `#8bb9cc` | `#e3e0d5` | `#8fa8b4` | `#101b24` |
| `default:sicily` | Sicily | dark | `#121b25` | `#302b22` | `#4b4436` | `#febd19` | `#f4ead5` | `#afa58f` | `#0c1520` |
| `default:ice-and-butter` | Ice & Butter | light | `#f5f1e3` | `#dce5eb` | `#c7cec9` | `#806632` | `#39434b` | `#626b70` | `#ece8da` |
| `default:desert-nights` | Desert Nights | dark | `#1b192b` | `#2b2741` | `#423b57` | `#f3957b` | `#e4dce8` | `#a398b4` | `#161422` |
| `default:viola` | Viola | dark | `#211e23` | `#352b2c` | `#50403e` | `#ffca73` | `#f5e5cd` | `#bba58f` | `#1c191d` |
| `default:luigi` | Luigi | dark | `#141c17` | `#223126` | `#354b38` | `#79ce67` | `#e0e5ce` | `#92a28b` | `#101611` |
| `default:cove` | Cove | dark | `#172028` | `#342d25` | `#4e4438` | `#ffc973` | `#f2e5cf` | `#b5a18c` | `#12191f` |
| `default:pinheiro` | Pinheiro | dark | `#101a16` | `#1b2b23` | `#385343` | `#62bc92` | `#cedcd2` | `#789783` | `#0c1410` |
| `default:holst` | Holst | light | `#c3d1cb` | `#aebfb7` | `#758f85` | `#285f61` | `#233a32` | `#3d5b4d` | `#cedad3` |
| `default:embers` | Embers | dark | `#141722` | `#202433` | `#3f435a` | `#e18171` | `#d9d5da` | `#8a8b9d` | `#10131c` |
| `default:luna` | Luna | dark | `#08131f` | `#112336` | `#2e485e` | `#70bfcb` | `#d0dfe5` | `#7894a5` | `#060f19` |
| `default:sunset` | Sunset | dark | `#261c14` | `#38291c` | `#705038` | `#f88f22` | `#ffe3b3` | `#c6aa88` | `#211810` |
| `default:violet-dusk` | Violet Dusk | dark | `#17121b` | `#261e2d` | `#49364f` | `#c2a0bc` | `#dad1db` | `#9b839f` | `#120e16` |
| `default:ocean` | Ocean | dark | `#0e1822` | `#1b2d3d` | `#355066` | `#69b0cd` | `#d1dee4` | `#7e99aa` | `#0b131b` |
| `default:marple` | Marple | dark | `#242021` | `#34282c` | `#70424c` | `#ff6766` | `#ffe3b3` | `#cdb4ab` | `#1e1b1d` |

*(Full per-token syntax colors and optional `hover`/`active`/`heading1..3` overrides for all 18 seeds live verbatim in `src/lib/builtinThemes.ts:69–546` and should be converted directly to a Rust `const` table.)*

---

### 1.3 Typography, Spacing, Radius, Shadow, Z-Index & Layout Scales

#### Typography Variables
| Variable | Default | Notes |
|---|---|---|
| `--font-body` (`fontBody`) | `system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif` | Custom value appends fallback `, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif` |
| `--font-mono` (`fontMono`) | `'Cascadia Code', 'SFMono-Regular', Consolas, monospace` | Custom value appends fallback `, Consolas, monospace` |
| `--font-scale` (`fontScale`) | `1.0` | Multiplier applied to `--size-body` |
| `--size-body` | `15px * fontScale` | Editor/note body size |
| `--size-h1` (`sizeH1`) | `2.2em` | Multiplied by `fontScale` in UI placeholder |
| `--size-h2` (`sizeH2`) | `1.65em` | Multiplied by `fontScale` in UI placeholder |
| `--size-h3` (`sizeH3`) | `1.35em` | Multiplied by `fontScale` in UI placeholder |
| `--size-h4` (`sizeH4`) | `1.15em` | Multiplied by `fontScale` in UI placeholder |
| `--line-height` (`lineHeight`) | `1.6` | Note/editor line-height multiplier |
| `--ds-font-size-xs/sm/md/lg/xl` | `11px / 12px / 14px / 16px / 20px` | Chrome UI font sizes |
| `--ds-line-height-tight/normal/relaxed` | `1.25 / 1.45 / 1.6` | Chrome line heights |
| `--ds-label-letter-spacing` | `0.04em` | Uppercase section headers |

#### Spacing, Radii, Shadows, Layout & Motion
- **Spacing (`--ds-space-1..8`)**: `4px, 8px, 12px, 16px, 20px, 24px, 28px, 32px`.
- **Radii**: `--radius-sm: 5px`, `--radius-md: 8px`, `--radius-lg: 12px` (island cards use `10px`; activity pill uses `999px`; quick notes launch/buttons use `6px`/`5px`).
- **Shadows (Dark)**:
  - `--shadow-sm`: `0 1px 2px 0 rgba(0, 0, 0, 0.20)`
  - `--shadow-md`: `0 8px 24px -4px rgba(0, 0, 0, 0.30), 0 4px 12px -2px rgba(0, 0, 0, 0.20)`
  - `--shadow-lg`: `0 20px 32px -8px rgba(0, 0, 0, 0.40), 0 8px 16px -4px rgba(0, 0, 0, 0.30)`
  - `--island-shadow`: `0 8px 24px -12px rgba(0, 0, 0, 0.48), 0 1px 3px rgba(0, 0, 0, 0.12)`
- **Shadows (Light)**:
  - `--shadow-sm`: `0 1px 2px 0 rgba(0, 0, 0, 0.03)`
  - `--shadow-md`: `0 8px 24px -4px rgba(0, 0, 0, 0.06), 0 4px 12px -2px rgba(0, 0, 0, 0.03)`
  - `--shadow-lg`: `0 20px 32px -8px rgba(0, 0, 0, 0.08), 0 8px 16px -4px rgba(0, 0, 0, 0.04)`
  - `--island-shadow`: `0 8px 26px -14px rgba(25, 25, 25, 0.28), 0 1px 3px rgba(0, 0, 0, 0.04)`
- **Layout Dimensions**:
  - `--sidebar-width: 280px` (max `min(480px, 48vw)`), `--ds-sidebar-collapsed-gutter: 36px`
  - `--note-column-width`: clamped `480px..1200px`, default `760px` (`data-note-layout="centered" | "wide"`)
  - `--tab-width`: clamped `100px..280px`, default `160px`
  - `--island-gap: 12px` (`8px` when viewport ≤ 900px)
  - `--ds-shell-header-height: 44px`, `--ds-status-height: 32px`, `--ds-expand-control-size: 40px`
  - `--ds-modal-max-width: 640px`, `--ds-panel-width: 380px`, `--ds-notice-max-width: 420px`
  - `--ds-empty-copy-max-width: 440px`, `--ds-selected-copy-max-width: 720px`, `--ds-error-details-max-height: 150px`
  - Focus ring tokens: `--ds-focus-width: 2px`, `--ds-focus-offset: 2px` (suppressed visually in standard mode, enabled in `forced-colors: active` using `ButtonText`).
- **Z-Index Stacking**:
  - Base `0`, Shell `10`, Floating header `25`, Editor copy toast `35`, Notice `100`, ModalLayer `1000`, Search dialogs `1300`, Recovery dialog `1400`, Standard Dialog `2000`, Fixed app notice toast `2200`, WikiLink hover preview `2400`.
- **Motion**:
  - `--transition-fast: 120ms cubic-bezier(0.4, 0, 0.2, 1)`
  - `--transition-normal: 220ms cubic-bezier(0.4, 0, 0.2, 1)`
  - Settings drawer: open `260ms cubic-bezier(0.22, 1, 0.36, 1)` (`translateX(28px -> 0)`), close `180ms ease-in` (`translateX(0 -> 24px)`); backdrop open `220ms ease-out`, close `180ms ease-in`.
  - Section/tab enter: `180ms ease-out` (`translateY(6px -> 0)`).
  - Dialog pop-in: `200ms cubic-bezier(0.34, 1.56, 0.64, 1)` (`translateY(20px) scale(0.96) -> 0, 1`).
  - Reduced motion: disable animations/transitions (1ms / none).

---

### 1.4 Settings & Custom Theme JSON Schema, Validation & Persistence

#### `settings.json` Schema (`src-tauri/src/settings.rs`, `camelCase`, `schemaVersion: 1`)
```jsonc
{
  "schemaVersion": 1,
  "theme": "dark",                     // "dark" | "light" | "system"
  "activeThemeId": "default:dark",     // optional; "default:*" or UUID
  "fontBody": null,                    // optional String
  "fontMono": null,                    // optional String
  "fontScale": 1.0,                    // f32, > 0
  "lineHeight": null,                  // optional f32, > 0 (UI default 1.6)
  "sizeH1": null,                      // optional f32, > 0 (em)
  "sizeH2": null,                      // optional f32, > 0 (em)
  "sizeH3": null,                      // optional f32, > 0 (em)
  "sizeH4": null,                      // optional f32, > 0 (em)
  "colorBody": null,                   // optional CSS color string
  "colorAccent": null,                 // optional hex (#rgb / #rrggbb)
  "colorH1": null, "colorH2": null, "colorH3": null, "colorH4": null,
  "colorCodeBg": null, "colorCodeText": null,
  "colorSelection": null,
  "colorLink": null, "colorLinkHover": null,
  "codeColors": { /* CodeColors (15 optional strings) */ },
  "themeColors": { /* ThemeColors (7 optional strings) */ },
  "customThemes": [
    {
      "id": "uuid",
      "name": "string (max 64 chars in UI)",
      "palette": {
        "mode": "dark",                // "dark" | "light"
        "accent": "#e57e54",
        "selection": "#d7d4f0",
        "note": { "colorBody": "...", "colorH1": "...", "colorH2": "...", "colorH3": "...", "colorH4": "...", "colorCodeText": "...", "colorCodeBg": "...", "colorLink": "...", "colorLinkHover": "..." },
        "code": { /* CodeColors */ },
        "interface": { /* ThemeColors */ }
      }
    }
  ],
  "customFonts": [
    { "family": "Fira Sans", "fileName": "Fira_Sans_400_normal.woff2", "weight": "400", "style": "normal" }
  ],
  "sidebarHoverReveal": null,          // optional bool (UI default true)
  "noteLayout": null,                  // optional "centered" | "wide" (default "centered")
  "noteWidth": null,                   // optional f32 (clamped 480..1200, default 760)
  "tabWidth": null,                    // optional f32 (clamped 100..280, default 160)
  "highlightCodeOccurrences": null,    // optional bool (default true)
  "highlightMarkdownOccurrences": null // optional bool (default true)
}
```

#### Atomic Persistence & Recovery (`src-tauri/src/settings.rs`)
- Missing `settings.json` returns `Settings::default()`.
- Missing `schemaVersion` defaults to `1`; `0` or non-integer returns `settings_invalid_file`; `> 1` returns `settings_future_version`.
- `save_settings_to_path` refuses to overwrite a corrupt/future-version file — requires explicit recovery first. Writes to `.settings-{uuid}.tmp`, calls `sync_all()`, then atomically renames.
- `recover_settings_to_path` preserves exact corrupt bytes to `settings.json.corrupt-{uuid}.bak` (`create_new`, `sync_all`) before writing defaults.

#### Exported / Imported Theme JSON Schema (`src-tauri/src/theme_io.rs`)
```jsonc
{
  "settings": { /* full Settings object */ },
  "fonts": [
    {
      "family": "string",
      "fileName": "string",
      "weight": "string",
      "style": "string",
      "base64Data": "standard-base64-encoded font bytes"
    }
  ]
}
```
- **Export flow**: Exports `props.settings` (last applied baseline, NOT unsaved draft) plus base64-encoded contents of each existing file in `<app_data_dir>/fonts/`. Shows native save dialog (`Export Theme JSON`), runs under operation lease `'Export theme'`, shows success/error message dialog.
- **Import flow**: Picks `.json` via native open dialog (`Select Theme JSON to Import`), runs under operation lease `'Import theme'`. Backend validates base64 decoding and rejects directory traversal (`file_name` containing `/`, `\`, or equal to `..`). **Does NOT write font files or settings on import** — stages fonts in `pendingThemeFonts` map, clears `pendingFontSources`, merges new `customThemes` by `id` (existing IDs win), and updates `draft` so the user must click **Apply** to commit.

#### Client Validation Rules (`validateSettings` in `ThemePanel.tsx`)
1. `theme` must be `"dark"`, `"light"`, or `"system"`.
2. `colorAccent` (if non-empty) must pass `normalizeAccentColor` (3- or 6-digit hex).
3. Positive finite numbers (`!= null => Number.isFinite(v) && v > 0`): `fontScale`, `lineHeight`, `sizeH1`, `sizeH2`, `sizeH3`, `sizeH4`, `noteWidth`. *(Note: `null` and `undefined` both mean "use default".)*
4. Every non-empty color in `colorBody`, `colorH1..H4`, `colorCodeBg`, `colorCodeText`, `colorSelection`, `colorLink`, `colorLinkHover`, `codeColors.*`, `themeColors.*` must be a valid color string.
5. Every item in `customFonts` must have non-empty trimmed `family` and `fileName`.

#### Custom Font Management (`src-tauri/src/font_manager.rs`)
- Storage directory: `<app_data_dir>/fonts/`.
- Supported extensions (case-insensitive): `.ttf`, `.otf`, `.woff`, `.woff2`.
- Filename sanitization: non-alphanumeric chars in `family_name` replaced with `_`, producing `{sanitized}_{weight}_{style}.{ext}`.
- Collision handling: never overwrites existing files; appends `_2`, `_3`, … using `OpenOptions::create_new(true)`.
- Deletion: rejects `/`, `\`, or `..` traversal; silently succeeds if already deleted.
- In GPUI: call `cx.text_system().add_fonts(...)` (or equivalent platform font loader) to register custom fonts from `<app_data_dir>/fonts/` instead of injecting `@font-face` CSS.

---

## 2. Settings Panel (`ThemePanel`) & Custom Templates (`TemplateManager`)

### 2.1 Drawer Container & Layout
- Anchored right edge inside `ModalLayer`, width `min(480px, 100vw)` (polished override over base `540px`), full height, padding `12px` from viewport edge, `10px` border radius, `shadow-lg`.
- Header: `Settings` (`16px`, semibold) + close icon button (`aria-label="Close settings"`, `32×32px`).
- Category tab bar (`role="tablist"`, `aria-label="Settings categories"`): **3 tabs** (`Appearance`, `Behavior`, `Templates`). Active tab has border, `--bg-primary`, bold `700` weight, min height `36px`.
- *(Note: The **Shortcuts** tab/section was removed and must NOT be recreated.)*
- Footer (outside scrolling content and disabled fieldset): shows `applyError` (`role="alert"`) and `validationError && isDirty` (`role="status"`), plus **Cancel** (`btn-secondary`) and **Apply** (`btn-primary`, label `"Applying…"` while saving).
- `Reset to default settings` button sits at the bottom of the scroll area on `Appearance` and `Behavior` tabs (hidden on `Templates`).

### 2.2 Draft State, Persistence Rules & Operation Leases
- `ThemePanel` maintains `baseline` (last applied `Settings`) and `draft` (mutable working copy).
- **No live mutation on edit**: edits to `Appearance` or `Behavior` update `draft` only; `onSettingsChange`, `saveSettings`, `applyThemeSettings`, and font disk I/O do **not** run until **Apply** is clicked.
- **Dirty detection**: `stableSettingsKey(draft) !== stableSettingsKey(baseline)` (deep JSON serialization stripping `null`/`undefined` values and sorting object keys). Resetting when already at defaults keeps **Apply** disabled.
- **Reset to default settings**: clears all fields back to defaults (`theme: 'dark'`, `fontScale: 1.0`, everything else `undefined`) **while preserving** `customThemes` and `customFonts`.
- **Apply commit sequence**:
  1. Guard: abort if `isClosing || !isDirty || validationError || isApplying || isLongOperationPending`.
  2. Stage any pending local fonts (`pendingFontSources`) via `import_font` and any imported theme fonts (`pendingThemeFonts`) via `import_font_base64`. Track `stagedFonts` for rollback.
  3. Re-validate `savedSettings`.
  4. Persist via `save_settings(savedSettings)`. Mark `committed = true`.
  5. Notify app (`onSettingsChange`), update `baseline` and `draft`, clear pending font maps, apply theme tokens & register fonts.
  6. Best-effort delete removed font files from previous `baseline.customFonts` (warnings only, never rolls back).
  7. On failure before commit: delete newly staged font files; preserve `draft` and keep panel open with error message.
  8. On failure after commit: show `"Settings were saved, but the app could not finish refreshing them: ..."`.
  9. **Note**: Panel remains **open** after successful Apply.
- **Pending operation lease & close locking**:
  - Export theme, Import theme, and Template saves acquire a lease on `operationLeaseRegistry`.
  - While `isApplying || isLongOperationPending || isClosing`: entire `<fieldset>`, close `×`, **Cancel**, **Apply**, Escape, and backdrop clicks are all disabled/ignored.
- **Cancel / Close / Escape / Backdrop**: discards `draft` and closes without saving.
- **Templates exception**: Changes in the `Templates` tab **save immediately** to the backend (do NOT wait for Settings Apply).

### 2.3 Reusable Controls

#### `SettingsSelect` (`src/components/theme/SettingsSelect.tsx` + `ThemePicker.css`)
- Accessible custom combobox (`role="combobox"` trigger + `role="listbox"` popover menu).
- Trigger: `min-height: 42px`, `padding: 10px 42px 10px 14px`, displays selected label, optional circular color swatches (`13px` circles, `3px` gap), and chevron (rotates `180°` when open).
- Popover positioning: flips upward (`opens-above`) if space below `< 220px` and space above `> below`. Max height clamped to `48px..320px`.
- Grouping: renders options grouped by `group` string with header label (`11px`, semibold) and top divider between groups.
- Option row: `min-height: 38px`, leading `✓` check column (`14px`), label (`flex: 1`), optional `detail` (`11px` muted, e.g. `Dark`/`Light`/`Auto`), optional swatches.
- Keyboard rules:
  - `ArrowDown` / `ArrowUp`: open if closed; wrap active index modulo `options.length`.
  - `Home` / `End`: jump to first/last option.
  - `Enter` / `Space`: open if closed; choose active option if open.
  - `Escape`: close popover (stops propagation so modal does not close).
  - `Tab` / blur / window resize / outside pointerdown / scroll outside menu: close popover.
  - Printable single char (no Ctrl/Meta/Alt): typeahead search with **700ms** accumulation window matching `option.label.toLowerCase().startsWith(search)`.

#### `SettingsNumberInput` (`src/components/theme/SettingsNumberInput.tsx`)
- Horizontal wrapper containing numeric text input (`height: 42px`, `tabular-nums`, native spin buttons hidden) + `−` and `+` buttons (`30×30px`, `4px` gap).
- Step calculation: `Math.max(min, Number((current + direction * step).toFixed(10)))` (falls back to `defaultValue` when current is non-finite).
- `−` button disabled when `Number.isFinite(value) && value <= min`. No upper `max` bound enforced by the component.

### 2.4 Tab Contents & Exact Bounds

#### Tab 1: `Appearance`
Sub-navigation pills (`aria-pressed`, sticky top): **`Theme`** | **`Typography`**.

1. **`Theme` sub-section (`ThemeManager` + `ThemePicker` + `AppearanceColors`):**
   - **Theme selector** (`SettingsSelect`, groups: `Built-in themes` [21 entries], `Your themes` [custom UUID themes]).
   - **Selected theme preview card**: displays theme name, `Dark`/`Light`, and 5 circular `20px` swatches (`background`, `surface`, `accent`, `code.type`, `code.string`).
   - Action row: **Edit colors** / **Hide colors** toggle (default collapsed; auto-expands when selecting a theme), plus **Reset preset** button (shown only when `activeThemeId` starts with `default:`).
   - When `Edit colors` is expanded:
     - **Theme mode** segmented toggle: `Light` (`sun`), `Dark` (`moon`), `System` (`monitor`).
     - **Accent color**: color swatch picker + hex text input + **Use theme default** button (disabled if unset).
     - **Interface colors** (`ThemePaletteControls`): live preview card (`Collectives` / `Your notes, your space.` / `New note` pill), 2-column grid of 7 `themeColorFields` + `Text selection` (each with native color picker, text input, and `↺` reset button), plus **Reset interface colors** button.
     - **Note and code colors** (`ContentColorControls`): sub-tabs **`Note`** (9 fields: Normal text, H1–H4, Inline code text/bg, Link, Link hover + **Reset note colors**) and **`Code`** (live read-only `CodeThemePreview` with 5 language tabs: Java, C# [default], C++, Rust, Python; height `210px`, `12px` mono; 15 `codeColorFields` + **Reset code colors**).
   - **Save custom theme controls**:
     - `Theme name` text input (`maxlength=64`, placeholder `"My theme"`).
     - **Save new**: checks for duplicate effective colors across all built-in and custom themes via `themeColorKey`. If matching, opens **Matching colors** dialog (shows matching names; allows **Save anyway** or selecting a matching custom theme to **Replace existing**; notes built-ins cannot be replaced).
     - **Replace**: disabled when no custom themes or validation error; opens **Replace theme** dialog with `SettingsSelect` to pick target custom theme.
     - Status message (`role="status"`): `"Theme added."` / `"Theme replaced."` / `"Enter a theme name."`.
   - **Import / Export**: **Export theme** and **Import theme** buttons.

2. **`Typography` sub-section:**
   - **Body font** (`SettingsSelect`): `System default` (`""`), `system-ui`, `Georgia`, `Arial`, unique custom font families, plus currently selected `fontBody`.
   - **Code font** (`SettingsSelect`): `System monospace` (`""`), `monospace`, `Consolas`, `Courier New`, unique custom font families, plus currently selected `fontMono`.
   - **Line height** (`SettingsNumberInput`): `min=0.1`, `step=0.1`, `default=1.6` (no max).
   - **Font scale** (`SettingsNumberInput`): `min=0.1`, `step=0.05`, `default=1.0` (no max).
   - **Heading sizes grid** (4-column text inputs, accepts `,` or `.` decimal separator, placeholder shows `base * fontScale` to 2 decimals): `H1 (2.2)`, `H2 (1.65)`, `H3 (1.35)`, `H4 (1.15)`.
   - **Custom fonts**:
     - Header with **Add font** / **Cancel** toggle button.
     - Inline import form: readonly filename + **Browse** (`pickFontFile`), `Family name` input (auto-populated from first word of title-cased filename stem), `Weight` `SettingsSelect` (`300 Light`, `400 Regular`, `700 Bold`, `900 Black`), `Style` `SettingsSelect` (`normal`, `italic`), **Import font** primary button (validates file selected and family non-empty; stages into `draft.customFonts` with `pending-{uuid}.{ext}`).
     - Registered list (`max-height: 180px`): shows `family` and `{weight} / {style}` + trash delete button (triggers native `ask()` warning confirmation before removing from draft).

#### Tab 2: `Behavior`
- **Note layout**:
  - `Layout` (`SettingsSelect`): `Centered column` (`centered`, default) | `Full width` (`wide`).
  - `Column width · {val}px` slider (shown only when `centered`): `min=480`, `max=1200`, `step=40`, default `760`.
  - `Tab width · {val}px` slider: `min=100`, `max=280`, `step=10`, default `160`.
- **Sidebar**:
  - Checkbox: `Reveal hidden sidebar on hover` (default `true`).
- **Word highlights**:
  - Checkbox: `Code` (default `true`) — highlight matching whole words on cursor.
  - Checkbox: `Markdown` (default `true`) — highlight matching whole words on cursor.
- *(Note: There are currently **no** autosave interval controls in `ThemePanel.tsx`; editor and Quick Notes autosave intervals are fixed in application logic.)*

#### Tab 3: `Templates` (`TemplateManager`, `src/components/theme/TemplateManager.tsx`)
- Description: `"Global templates, available in every collection. Changes save immediately. Insert with /name or /template:name."`
- Operation lease label: `'Save custom template'`. Sets parent `onPending(true)` while busy, locking the Settings drawer.
- Status banners: `error` (`role="alert"`), `notice` (`role="status"`).
- **Library list** (hidden in selection-save mode):
  - **New template** button (clears `selected`, `name`, `content`).
  - Scrollable list (`max-height: 180px`) of templates with `aria-pressed` active state.
  - **Refresh library** button.
- **Form**:
  - `Template name` input.
  - `Template source` monospace textarea (`min-height: 180px`, vertically resizable) — or readonly `<pre class="template-preview">` when in `SaveSelectionTemplateDialog`.
- **Actions**:
  - When creating (`!selected`): **Save template** (primary, disabled when `!name.trim()`). On `conflict`, opens overwrite confirmation capturing `{ target: existing, content }`.
  - When editing (`selected`):
    - **Save content** (primary) — CAS update using `(id, revision, content)`.
    - **Rename template** (secondary, disabled when `!name.trim()`) — CAS rename; on `conflict`, opens rename-replacement confirmation capturing `{ source, target }`.
    - **Delete template** (secondary) — opens permanent delete confirmation capturing `{ target, delete: true }`.
- **Revision-CAS Confirmation Modal** (`template-dialog`, `max-width: min(640px, 90vw)`):
  - **Overwrite / Rename-replace**: Title `"Replace existing template?"`, body describes replacing `target.name` with either `source.name` (and removing original) or the selected Markdown source; shows preview `<pre>` of `target.content`. Buttons: `Cancel`, `Confirm replacement`.
  - **Delete**: Title `"Delete template permanently?"`, body warns cannot be undone; shows preview `<pre>` of `target.content`. Buttons: `Cancel`, `Delete permanently`.
  - Confirmation is **consumed immediately** before executing the IPC call; retries require a fresh review.
  - **Stale handling**: If backend reports revision mismatch or missing template, clears confirmation, refreshes list, keeps user's draft intact, and displays: `"This template changed or was deleted. Review the latest version before trying again. Your draft is kept."`.
- **Variant: `SaveSelectionTemplateDialog`**: Modal wrapper (`width: min(640px, 90vw)`) titled `"Save selection as new template"`, embeds `TemplateManager` with `selectionContent`, auto-closes on successful save, includes `Close` button (disabled while pending).

#### `SettingsRecoveryDialog` (`src/components/theme/ThemePanel.tsx:40–55`)
- Uses standard `Dialog` (`type="confirm"`).
- Title: `"Settings need recovery"`.
- Body: `"{message}\n\nThe existing file has not been changed. Resetting settings first saves an exact copy of that file for diagnosis."`
- Buttons: `Keep existing file` (cancel), `Back up and reset` / `Backing up…` (confirm).

---

## 3. Modal Layer & Complete Dialog Specifications

### 3.1 Shared Modal Layer & Focus Scope
Files: `src/components/common/ModalLayer.tsx`, `ModalLayer.css`, `ModalFocusScope.ts`, `Dialog.tsx`, `Common.css`.

- **Stacking**: Global `activeModalCount` counter tracks nested open modals. When transitioning `0 -> 1`, sets `inert` and `aria-hidden="true"` on the app shell root (`[data-app-shell-root]` / `#root`), remembering previous values. Restores them only when count returns to `0`.
- **Backdrop click guard**: On `pointerdown`, records `pointerStartedInside = event.target !== event.currentTarget`. On `click`, closes **only** if `event.target === event.currentTarget && !pointerStartedInside`. Resets flag after click. (Prevents accidental dismissal when dragging text selection from inside dialog to backdrop.)
- **Pending lock**: When `pending === true`, backdrop clicks and `Escape` do NOT close the modal.
- **Initial focus**: On open (next microtask), focuses `[data-modal-initial-focus]`, else `[autofocus]`, else first focusable element, else the dialog container itself (`tabIndex={-1}`).
- **Focus trap**: `Tab` on last focusable element wraps to first; `Shift+Tab` on first wraps to last. If no focusable elements exist, keeps focus on dialog container.
- **Focus restoration**: On close/unmount, restores focus to the element that was focused when the modal opened (if still connected and not disabled); otherwise focuses the first enabled focusable element in app root.
- **Standard `Dialog` component (`Common.css`)**:
  - Max width `440px`, border radius `var(--radius-lg)` (`12px`), `shadow-lg`, overlay `rgba(0,0,0,0.4)` + blur `4px`.
  - Header (`24px 24px 16px`), Body (`0 24px 24px`), Footer (`16px 24px 24px`, `--bg-secondary`, top border).
  - Supports `type="confirm" | "input"`. Input mode auto-selects default text on open; `Enter` confirms (trimmed), `Escape` closes. `errorMessage` triggers `announcer.alert(...)`.
  - Default buttons: `Cancel` (`btn-text`), `Confirm` (`btn-primary`, `aria-busy` when pending).

### 3.2 `QuickOpenDialog` (`src/components/search/QuickOpenDialog.tsx`)
- **Shortcut**: `Ctrl/⌘ P` (badge shown in header).
- **Dimensions**: `width: min(680px, calc(100vw - 28px))`, `height: min(540px, 78vh)`, top-aligned at `padding-top: min(12vh, 96px)`, `z-index: 1300`.
- **Header**: Title `"Quick Open"`, subtitle `"Find a note by its name in this collection."`, shortcut pill, close `×` button.
- **Query input**: Search icon, `role="combobox"`, placeholder `"Search note names…"`, `data-modal-initial-focus="true"`, inline Clear (`×`) button when non-empty.
- **Search behavior**: Calls `searchLinkIndex(collectionId, query.trim(), 40)` with **140ms debounce** and request-generation cancellation (stale responses discarded). Runs immediately on open with empty query to list notes in the collection. Hard-capped at **40** results.
- **Results row**: `min-height: 58px`, `12px` Seti `FileTypeIcon` (`src/components/common/FileTypeIcon.tsx`, rendered at `1.5×` font-size glyph scaling, dark/light color & glyph variants), `displayName` (`14px` semibold), full `path` subtitle (`12px` muted, ellipsis, tooltip), trailing `↵` glyph visible only on active row.
- **Count label**: `"Matching notes"` or `"Notes in this collection"` + `"{N} notes"` / `"Searching…"`.
- **Keyboard**: `ArrowDown`/`ArrowUp` (clamped, scrolls active into view), `Enter` (opens active), `Escape` (closes immediately, stops propagation).
- **Selection/save wait state**: Sets `opening = true`, disables input/options/close/backdrop/Escape, displays `"Saving current draft and opening note…"`. Closes only if `onOpen(candidate)` returns `true`; otherwise shows error `"The current draft could not be saved, so this note stayed closed."`.
- **Keyboard hint bar**: `↑ ↓ Navigate`, `Enter Open note`, `Esc Close`.

### 3.3 `ContentSearchDialog` (`src/components/search/ContentSearchDialog.tsx`)
- **Shortcut**: `Ctrl/⌘ Shift F`.
- **Dimensions**: `width: min(820px, calc(100vw - 28px))`, `height: min(720px, 78vh)`, top-aligned at `min(12vh, 96px)`, `z-index: 1300`.
- **Header**: Title `"Search note contents"`, subtitle `"Find a word or phrase across notes in this collection."`, shortcut pill, close `×` button.
- **Query input**: Pre-populated from `initialQuery` on open; placeholder `"Search note contents…"`, inline Clear button.
- **Search behavior**: Calls `searchNoteContent(collectionId, query.trim(), offset, 20)` with **300ms debounce** and request-generation cancellation. Page size is **20** results. Empty trimmed query clears results immediately without searching.
- **Result item**: `displayName` + muted `line {lineNumber}`, `path` subtitle, and highlighted `snippet` using UTF-16 slice offsets (`matchStartUtf16..matchEndUtf16`) wrapped in accent tint (`mix(accent 26%, transparent)`).
- **Footer & pagination**: Status text `"Searched {scannedFiles} Markdown files[; {skippedFiles} unavailable or too large][; the scan reached its safety limit]. {total} matches."` + `Previous` and `Next` buttons (`offset ± 20`).
- **Keyboard & open queue**: `ArrowDown`/`ArrowUp` (clamped), `Enter` (opens result at matched line/UTF-16 column), `Escape` (closes). Same `opening` save-draft wait state as Quick Open.

### 3.4 `NoteLinkCandidates` (`src/components/editor/NoteLinkCandidates.tsx`)
- Triggered when clicking/following an ambiguous `[[noteName]]` WikiLink.
- **Header**: Title `"Choose a note for [[{noteName}]]"`, description `"More than one note has this name. Choose the path you want to open."`.
- **List**: `role="listbox"`, roving `tabIndex`, each option shows `<strong>displayName</strong>` + `<small>path</small>` (`title={candidate.path}`). First item receives initial focus.
- **Keyboard**: `ArrowDown`/`ArrowUp` (clamped), `Home`/`End`, `Enter` (selects active candidate), `Escape` (cancels via `ModalLayer`).
- **Pending state**: Sets `aria-busy`, disables options, shows `"Opening the selected note…"`.
- **Footer**: `Cancel` button.

### 3.5 `RecoveryDialog` (`src/components/editor/RecoveryDialog.tsx`) & Editor Conflict Banner
- **RecoveryDialog** (`z-index: 1400`, `width: min(720px, calc(100vw - 28px))`, `max-height: min(86vh, 800px)`, `--bg-modal`):
  - Title `"Recovered drafts"`, subtitle `"Collectives found local drafts that were not confirmed as saved. Review before continuing."`. Top-right `Later` button.
  - Draft picker `<select>` shown when `drafts.length > 1` (lists `draft.path`).
  - Metadata: monospace `draft.path` + `"Saved locally {localeString}"`.
  - Readonly preview `<textarea>` (`min-height: 220px`, `max-height: 44vh`, monospace `12px`), truncated at **12,000 characters** with notice `"Preview shortened. Restoring brings back the full draft."`.
  - Actions:
    - `Later` (`btn-text`) — closes modal without discarding drafts.
    - `Discard draft` (`btn-outline`) — removes the recovery draft permanently.
    - `Restore draft` (`btn-primary`) — restores full draft; catches errors into `.recovery-error` (`role="alert"`).
- **In-Editor Disk vs. Draft Conflict Banner** (`src/components/editor/Editor.tsx:638–668`):
  - Shown when `conflictKind === "file"` or `editorStore.state.error` is set.
  - Buttons on file conflict: `Save a copy` (saves draft copy & optionally links to collection), `Compare versions` (opens wide compare dialog `max-width: min(1180px, calc(100vw - 32px))`), `Keep editing` (dismisses banner, keeps draft), `Reload disk version and discard this draft`.
  - Button on generic save error: `Retry save`.

### 3.6 `ZipConflictDialog` (`src/components/common/ZipConflictDialog.tsx`)
- **Dimensions**: `max-width: 650px`, `width: 90%`, body `max-height: 400px` scrollable, `z-index: 2000`.
- **Header**: `"Resolve ZIP Import Conflicts"` + close `×`.
- **Bulk actions bar**: `"Set all to:"` with buttons `Overwrite`, `Rename (Auto Suffix)`, `Skip` (applies only to conflicts whose `allowedResolutions` includes that choice).
- **Conflict table**: Columns `Item Name` (`displayName`, `targetPath · kind`, and each `Origin: {origin}`) and `Resolution Action` (3-button segmented toggle: `Overwrite`, `Rename`, `Skip`; each button disabled if not in `conflict.allowedResolutions`).
- **Validation**: Initializes with **no** default selections. Clicking `Confirm Import` validates every conflict has an allowed resolution; otherwise displays `"Choose a resolution for every conflict before continuing."`.
- **Footer**: `Cancel`, `Confirm Import` (`btn-primary`, `aria-busy` when pending).

### 3.7 `ChartEditorDialog` (`src/components/editor/ChartEditorDialog.tsx`)
- **Dimensions**: `width: min(740px, calc(100vw - 32px))`, border radius `10px`, 2-column grid body (`minmax(180px, 0.8fr)` sticky live preview | `minmax(0, 1.5fr)` controls; collapses to stacked below `700px`).
- **Header**: `"Edit chart"`, subtitle `"Changes save automatically when you close this window."`, close `×`.
- **Tabs** (`role="tablist"`, `ArrowLeft`/`ArrowRight`/`Home`/`End` navigation): **`Chart settings`** (`visual`) | **`YAML`** (`yaml`). Switching tabs validates/serializes across formats; if source YAML is unparseable or uses unsupported/mixed chart types, opens directly in `YAML` tab with error shown.
- **Supported chart kinds** (`src/lib/charts/chartModel.ts`): `bar`, `line`, `area` (mapped to `line` with `fill: true`), `pie`, `doughnut`. Default palette: `['#4f8ef7', '#f59e0b', '#10b981', '#ec4899', '#8b5cf6', '#06b6d4', '#ef4444']`.
- **Visual tab fields**:
  - `Chart type` `<select>` (`data-modal-initial-focus`), `Title` text input.
  - Toggles: `Show legend` (always), `Show percentages` (only for `pie`/`doughnut`).
  - **Series section**: `Add series` button; per-series row with `name` input, `color` picker (shown for `line`/`area` only), `Remove` trash button (disabled when `series.length <= 1`).
  - **Data table**: `Add row` button; columns `Label`, per-series value (`type="number" step="any"`), per-slice `Color` picker (shown for `bar`/`pie`/`doughnut` only), `Remove row` trash button (disabled when `labels.length <= 1`).
- **YAML tab**: Monospace `<textarea>` (`min-height: 210px`, `spellcheck={false}`).
- **Live preview**: Debounced **120ms** render (`height: 180px`, `animation: false`) with percentage legend for pie/doughnut.
- **Validation rules**: Requires $\ge 1$ row & $\ge 1$ series, non-empty label for every row, finite numeric value for every cell, non-negative values for `pie`/`doughnut`. Errors shown in `.chart-config-error` (`role="alert"`).
- **Save behavior**: Clicking `Done`, `×`, backdrop, or `Escape` calls `saveAndClose()` — saves automatically if configuration is valid **and** changed from initial source/draft.

### 3.8 `MoveTargetRadioGroup`, `FolderRefReadinessNotice` & Move/Relink Prompt
- **`MoveTargetRadioGroup`** (`src/components/common/MoveTargetRadioGroup.tsx`): Embedded inside standard `Dialog` (`"Move File"`, `"Move Group"`, `"Move Folder Reference"`). `<fieldset>` with legend `"Destination"` and `role="radiogroup"` listing Root + all valid groups (`{ id, name, path }`). Pressing `Enter` confirms immediately (stops propagation).
- **`FolderRefReadinessNotice`** (`src/components/common/FolderRefReadinessNotice.tsx`): Non-modal inline notice (`data-a11y-error-notice="true"`) rendered only when `record.status === "broken"`. Triggers `announcer.alert(...)`. Shows formatted IPC error + optional `Retry` button when `record.retryable === true`.
- **Moved/Renamed File Relink Dialog** (`src/App.tsx:1285–1338`): Standard `Dialog` (`confirmLabel="Update path"`, `cancelLabel="Later"`). Displays moved filename, monospace `newPath` in `--color-code-bg`/`--color-code-text`, explanatory copy, and inline `Remove from collection` text button (does not delete file from disk).

---

## 4. Quick Notes Companion Window (`QuickNotesCompanion` / `QuickNotesPanel`)

Source files: `src/platform/quickNotesWindow.ts`, `src/components/quickNotes/QuickNotesCompanion.tsx`, `QuickNotesPanel.tsx`, `QuickNoteEditor.tsx`, `QuickNotes.css`, `src/features/quickNotes/application.ts`.

### 4.1 Native Window Geometry & Lifecycle
- **Singleton window** labeled `"quick-notes"`. Re-opening while alive calls `unminimize()`, `show()`, `setFocus()`. Concurrent launch calls share an in-flight promise.
- **Window flags**: `title: "Quick Notes — Collectives"`, `decorations: false` (custom frameless), `resizable: true`, initially `visible: false, focus: false` (shown & focused after theme, pin state, and workspace load complete).
- **Default dimensions** (logical px relative to selected monitor `workArea`):
  - `width = min(max(280, availWidth / 4), availWidth - 32)`
  - `height = min(max(260, availHeight / 2), availHeight - 64)`
  - `minWidth = min(280, width)`, `minHeight = min(260, height)`
- **Persisted position** (`collectives:quick-notes:position:v1`):
  - Saved on `onMoved` and on `close` as `{ x: outerPos.x / scale, y: outerPos.y / scale }` (logical px).
  - On open, finds the monitor containing stored `(x, y)` inside its `workArea`; falls back to `currentMonitor()`.
  - Clamped inside monitor work area with **8px** margin: `left + 8 <= x <= left + availW - width - 8`, `top + 8 <= y <= top + availH - height - 8`. Centers on monitor if no valid stored position exists.
- **Persisted Always-on-top** (`collectives:quick-notes:always-on-top:v1`):
  - Checkbox in bottom-right footer. Calls `setAlwaysOnTop(value)` then persists to storage; **rolls back** native pin state if storage write fails.
- **Theme sync**: Loads persisted app `Settings` and calls `applyThemeSettings` on mount.

### 4.2 Seamless UI Layout & Interactions
- Root `.quick-notes-panel`: `1px solid --color-border`, `--bg-primary`, `100%` viewport height, flex column.
- **Custom Header** (`padding: 4px 8px`):
  - Left: **New** icon button (`+`, `aria-label="New Quick Note"`).
  - Center: blank flexible drag region (`.quick-notes-drag-title`, `min-width: 48px`, `cursor: grab / grabbing`) — primary left mouse down invokes native `startDragging()`.
  - Right: **Notes library** toggle (`list` icon, `aria-expanded`, shows accent-colored count badge when `recoveries.length > 0`) and **Close** button (`×`, hover fills `--color-danger-bg` / `--color-danger`).
- **Error Banners** (below header): window error, workspace global error, and `recoveryErrors` alert box (`"Some recovery data needs attention. Original data has been kept."`).
- **Inline Editable Title** (inside editor heading, `padding: 4px 14px 6px`, `15px` semibold):
  - Displays `quickNoteDisplayTitle(title, content)`: uses trimmed explicit `title` if non-empty, else first non-empty line of `content`, else `"Untitled"`.
  - Click activates inline `<input>` (auto-focused & selected, bottom border `1px solid --color-accent`). Tooltip: `"Leave empty to use the first line"`.
  - `Enter` or `blur` commits rename (and flushes immediately); `Escape` cancels rename and returns focus to editor. Guards against IME composition (`isComposing`).
- **Toggleable Full-Width Library Overlay**:
  - Absolutely positioned (`inset: 0`, `z-index: 2`, `--bg-primary`) covering editor while keeping editor **mounted, `inert`, `aria-hidden="true"`, and `visibility: hidden`**.
  - Clicking a note or `New` closes library and returns focus to editor. Active note shows left `2px` `--color-accent` inset bar.
  - Empty message: `"No notes yet. Capture your first thought."`.
  - **Recovered drafts** section (separated by border when `recoveries.length > 0`): lists journal entries with subtitle `"Review recovered text"`.
- **Source Editor (`QuickNoteEditor`)**:
  - Plain/Markdown source editing with line wrapping, placeholder `"Write a quick note…"`, `caret-color: --color-text-primary`.
  - **Autosave**: records every edit to recovery journal synchronously, then debounces native write by **200ms**. Failed writes stop retrying automatically to prevent error loops; **`Ctrl/⌘ + S`** triggers explicit retry (`flush()`).
  - `Escape` inside an active autocomplete popup closes the popup without closing the Quick Notes window (`completionEscape` guard).
- **Empty & Orphan States**:
  - Empty (no active note/orphan): centered icon + `"Keep a thought close"`.
  - Orphan (journal draft whose native note was deleted): readonly textarea preview + **Save as a new Quick Note** (primary, creates new ID & removes old journal entry) + **Discard recovered draft…** (opens discard confirmation modal).
- **Bottom Footer** (`padding: 4px 10px 6px`):
  - Left: **Delete** trash button (disabled when busy/modal/no active note; hover danger). Flushes and reads latest native revision before opening confirmation modal (`Delete Quick Note permanently?` with full content `<pre>`, `Cancel`, `Delete permanently`).
  - Center: **`QuickNoteSaveStatus`** (`10px`, single-line ellipsis, `role="status"`):
    | Condition | Label | Color |
    |---|---|---|
    | `status === 'conflict'` | `Save conflict` | `--color-danger` |
    | `status === 'missing'` | `Saved note missing` | `--color-danger` |
    | `!journalSafe && dirty` | `Not yet safe — save needed` | `--color-text-secondary` |
    | `status === 'error'` | `Save failed` | `--color-danger` |
    | `saving` | `Saving…` | `--color-text-secondary` |
    | `dirty` | `Pending save` | `--color-text-secondary` |
    | otherwise | `Saved` | `--color-text-secondary` |
  - Right: **Always on top** checkbox (`11px` secondary text).
- **Panel Keyboard**: `Tab`/`Shift+Tab` wraps focus inside panel when no modal is open; `Escape` closes library first if open, otherwise initiates safe close.

### 4.3 Conflict Review & Safe-Close Barrier
- **Conflict/Missing Review Box** (inline above editor, `--color-warning-bg`, `max-height: 210px`):
  - Heading `"Review before continuing"`, shows latest saved `note.content` in `<pre>`.
  - On `conflict`: **Replace saved version with my draft** (`keepDraft()` — CAS rebase strictly against the reviewed revision; a later external change causes another conflict rather than blind overwrite).
  - On `conflict` or `missing`: **Discard local draft…** (opens `"Discard this local draft?"` confirmation modal; removes recovery entry and reloads saved note if present).
- **Safe-Close Barrier** (`workspace.close()` / `nativeWindow.onCloseRequested`):
  - Intercepts native close event (`event.preventDefault()`).
  - Persists outer window position.
  - Loops `await flush()` while `dirty || inFlight` to catch edits queued during flush.
  - **Blocks window destruction** if save fails, conflict is unresolved, or note is missing — keeps window open and displays `"Save needs attention. Your note is kept open."`.
  - Destroys window only after `session.close()` returns `true`.

---

## 5. Accessibility Live Announcer & Status Notices

### 5.1 Screen Reader Live Announcer (`src/a11y/announcer.ts`)
- Mounts two visually hidden regions on `document.body`:
  - `polite` region (`aria-live="polite"`, `aria-atomic="true"`, `data-a11y-announcer="polite"`).
  - `assertive` region (`role="alert"`, `aria-live="assertive"`, `aria-atomic="true"`, `data-a11y-announcer="assertive"`).
- API: `polite(msg, key, initial?)`, `alert(msg, key, initial?)`, `transition(operation, entry, cursor, msg, priority?)`.
- `announcementKey(operation, entry = "", cursor = "")` joins with `"|"`.
- **Filtering rules**:
  - Skips empty/whitespace-only messages and `initial === true` calls.
  - Suppresses noisy automatic lifecycle messages matching `/^(saving|saved|unsaved changes|collection ready|no collection selected|keystroke|autosave)/i`.
  - Deduplicates consecutive identical `(key, message)` pairs.
- **GPUI mapping**: Windows UI Automation (`UIA_NotificationEvent` / LiveRegion) and Linux AT-SPI2 announcement queue preserving polite vs assertive priority, key+message deduplication, and the noise filter regex.

### 5.2 Visual Banner Notices & Toast Surfaces
| Surface | Location | Style & Dismissal | Triggered By |
|---|---|---|---|
| **App Error Notice** (`.app-notice`) | Fixed top-right (`top: 16px; right: 16px; z-index: 2200`; `24px` in island layout) | `width: min(420px, calc(100vw - 32px))`, `--bg-modal`, `1px solid --color-danger`, `--radius-md`, `--shadow-lg`, warning icon + bold title + wrapping message + `Dismiss notification` icon button | Format failure, close blocked, file switch blocked, import failures, WikiLink error, Quick Notes launch failure, settings reset confirmation; calls `announcer.alert(...)` |
| **Editor Save Notice** (`editorStore.state.saveNotice`) | Top of editor container (`.editor-copy-message`, `role="status"`) | Message + explicit `Dismiss` button | Save notifications / status messages |
| **Editor Copy Feedback** (`copyMessage`) | Top of editor container (`.editor-copy-message`, `role="status"`) | Inline banner (save-a-copy success/failure message, also `.editor-copy-toast` floating style at `right: 20px; top: calc(100% + 8px); z-index: 35`) | Saving a draft copy |
| **Editor Error / Conflict Banner** (`.editor-error-banner`) | Top of editor container | Action buttons for conflict (`Save a copy`, `Compare versions`, `Keep editing`, `Reload disk version and discard this draft`) or `Retry save` | Disk conflict or save failure |
| **FolderRef Readiness Notice** | Inline inside workspace/panel (`data-a11y-error-notice="true"`) | Formatted IPC error + optional `Retry` button | `record.status === "broken"`; calls `announcer.alert(...)` |
| **Inline Form Errors / Status** | Inside `ThemePanel`, `TemplateManager`, `Dialog`, `QuickNotesPanel`, Search dialogs | `--color-danger` (`--color-danger-bg` fill where boxed), `role="alert"` for errors, `role="status"` for non-urgent validation/confirmations | Settings validation/apply errors, template CAS results, dialog errors (`announcer.alert`), search errors |
