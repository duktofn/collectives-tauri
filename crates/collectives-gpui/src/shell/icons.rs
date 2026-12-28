//! File-type icons (VS Code Seti metadata), UI icon catalog (Lucide SVGs via `gpui-kit`),
//! Collectives brand logo, and resolved shell color palette.

use crate::assets::VSCODE_SETI_JSON;
use crate::types::ThemeTokens;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnyElement, FontWeight, IntoElement, ParentElement, Styled, div, px, rgb, rgba, svg,
};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Exact CSS baseline default Seti icon box size (`12×12px`).
pub const FILE_TYPE_ICON_SIZE: f32 = 12.0;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetiAssociations {
    file: String,
    #[serde(default)]
    file_names: HashMap<String, String>,
    #[serde(default)]
    file_extensions: HashMap<String, String>,
    #[serde(default)]
    language_ids: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetiDefinition {
    font_character: String,
    font_color: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetiTheme {
    file: String,
    #[serde(default)]
    file_names: HashMap<String, String>,
    #[serde(default)]
    file_extensions: HashMap<String, String>,
    #[serde(default)]
    language_ids: HashMap<String, String>,
    light: SetiAssociations,
    icon_definitions: HashMap<String, SetiDefinition>,
}

impl SetiTheme {
    fn resolve<'a>(
        &self,
        associations: &'a SetiAssociations,
        name: &str,
        language: Option<&str>,
    ) -> Option<&'a str> {
        if let Some(id) = associations.file_names.get(name) {
            return Some(id.as_str());
        }
        for (idx, ch) in name.char_indices() {
            if ch == '.' {
                let ext = &name[idx + 1..];
                if let Some(id) = associations.file_extensions.get(ext) {
                    return Some(id.as_str());
                }
            }
        }
        language.and_then(|lang| associations.language_ids.get(lang).map(String::as_str))
    }

    fn resolve_dark(&self, name: &str, language: Option<&str>) -> Option<&str> {
        if let Some(id) = self.file_names.get(name) {
            return Some(id.as_str());
        }
        for (idx, ch) in name.char_indices() {
            if ch == '.' {
                let ext = &name[idx + 1..];
                if let Some(id) = self.file_extensions.get(ext) {
                    return Some(id.as_str());
                }
            }
        }
        language.and_then(|lang| self.language_ids.get(lang).map(String::as_str))
    }
}

fn seti_theme() -> &'static SetiTheme {
    static THEME: OnceLock<SetiTheme> = OnceLock::new();
    THEME.get_or_init(|| {
        serde_json::from_str::<SetiTheme>(VSCODE_SETI_JSON)
            .expect("embedded vscode-seti.json must be valid")
    })
}

/// Complete extension-to-label/language table matching `src/shared/fileTypePresentation.ts`.
fn file_type_metadata(extension: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match extension {
        "md" | "markdown" => ("Markdown", Some("markdown")),
        "txt" => ("Plain text", None),
        "cs" => ("C#", Some("csharp")),
        "js" | "mjs" | "cjs" => ("JavaScript", Some("javascript")),
        "jsx" => ("JavaScript JSX", Some("javascriptreact")),
        "ts" | "mts" | "cts" => ("TypeScript", Some("typescript")),
        "tsx" => ("TypeScript TSX", Some("typescriptreact")),
        "c" => ("C source", Some("c")),
        "h" => ("C header", Some("c")),
        "cpp" | "cc" | "cxx" => ("C++ source", Some("cpp")),
        "hpp" | "hh" | "hxx" => ("C++ header", Some("cpp")),
        "rs" => ("Rust", Some("rust")),
        "py" | "pyw" => ("Python", Some("python")),
        "java" => ("Java", Some("java")),
        "kt" | "kts" => ("Kotlin", Some("kotlin")),
        "swift" => ("Swift", Some("swift")),
        "dart" => ("Dart", Some("dart")),
        "go" => ("Go", Some("go")),
        "rb" => ("Ruby", Some("ruby")),
        "php" => ("PHP", Some("php")),
        "lua" => ("Lua", Some("lua")),
        "r" => ("R", Some("r")),
        "scala" => ("Scala", Some("scala")),
        "hs" => ("Haskell", Some("haskell")),
        "ex" | "exs" => ("Elixir", Some("elixir")),
        "zig" => ("Zig", Some("zig")),
        "gd" => ("GDScript", Some("python")),
        "hlsl" | "hlsli" | "shader" | "cginc" => ("HLSL shader", Some("hlsl")),
        "glsl" | "vert" | "frag" | "comp" => ("GLSL shader", Some("glsl")),
        "wgsl" => ("WGSL shader", Some("rust")),
        "svelte" => ("Svelte", Some("svelte")),
        "vue" => ("Vue", Some("vue")),
        "astro" => ("Astro", Some("html")),
        "graphql" | "gql" => ("GraphQL", Some("graphql")),
        "tf" | "tfvars" | "hcl" => ("Terraform", Some("terraform")),
        "nix" => ("Nix", Some("nix")),
        "prisma" => ("Prisma", Some("prisma")),
        "sol" => ("Solidity", Some("solidity")),
        "json" | "jsonc" | "asmdef" => ("JSON", Some("json")),
        "yaml" | "yml" => ("YAML", Some("yaml")),
        "toml" => ("TOML", Some("properties")),
        "xml" | "csproj" | "xaml" | "uxml" => ("XML", Some("xml")),
        "html" | "htm" => ("HTML", Some("html")),
        "css" | "uss" => ("CSS", Some("css")),
        "scss" => ("SCSS", Some("scss")),
        "sass" => ("Sass", Some("sass")),
        "less" => ("Less", Some("less")),
        "sh" | "bash" | "zsh" | "fish" => ("Shell script", Some("shellscript")),
        "ps1" | "psm1" | "psd1" => ("PowerShell", Some("powershell")),
        "bat" | "cmd" => ("Batch script", Some("bat")),
        "sql" => ("SQL", Some("sql")),
        "diff" | "patch" => ("Diff patch", Some("diff")),
        "proto" => ("Protocol Buffers", Some("proto3")),
        "cmake" => ("CMake", Some("cmake")),
        "mk" => ("Makefile", Some("makefile")),
        "env" | "ini" | "cfg" | "conf" | "config" => ("Configuration", Some("properties")),
        "log" => ("Log", None),
        "csv" | "tsv" => ("Delimited data", None),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" => ("Image", None),
        "mp3" | "wav" => ("Audio", None),
        "mp4" => ("Video", None),
        "zip" | "rar" | "7z" | "tar" | "gz" => ("Archive", None),
        "pdf" => ("PDF document", None),
        _ => return None,
    })
}

/// Extract lowercased file extension matching `fileExtension` in `fileCapabilities.generated.ts`.
pub fn file_extension(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    let name = normalized.rsplit('/').next().unwrap_or("");
    match name.rfind('.') {
        Some(dot) if dot > 0 => name[dot + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Resolved file-type presentation matching `src/shared/fileTypePresentation.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTypePresentation {
    pub label: String,
    pub icon_id: String,
    pub extension: String,
    pub codepoint: u32,
    pub character: char,
    pub color_hex: String,
    pub color_rgb: u32,
    pub light_codepoint: u32,
    pub light_character: char,
    pub light_color_hex: String,
    pub light_color_rgb: u32,
}

impl FileTypePresentation {
    pub fn color_for_theme(&self, is_dark: bool) -> u32 {
        if is_dark {
            self.color_rgb
        } else {
            self.light_color_rgb
        }
    }

    pub fn color_hex_for_theme(&self, is_dark: bool) -> &str {
        if is_dark {
            &self.color_hex
        } else {
            &self.light_color_hex
        }
    }

    pub fn character_for_theme(&self, is_dark: bool) -> char {
        if is_dark {
            self.character
        } else {
            self.light_character
        }
    }

    /// Compact crisp 1–2 character glyph badge for cross-platform rendering without WOFF1 font registration.
    pub fn badge_text(&self) -> &'static str {
        match self.icon_id.as_str() {
            "markdown" => "M",
            "info" => "T",
            "c-sharp" => "C#",
            "javascript" => "JS",
            "typescript" => "TS",
            "react" => "Rx",
            "c" | "c_1" => "C",
            "cpp" | "cpp_1" => "C+",
            "rust" => "RS",
            "python" => "PY",
            "java" => "J",
            "kotlin" => "KT",
            "swift" => "SW",
            "dart" => "DT",
            "go" | "go2" => "GO",
            "ruby" => "RB",
            "php" => "PH",
            "lua" => "LU",
            "R" => "R",
            "scala" => "SC",
            "haskell" => "HS",
            "elixir" => "EX",
            "zig" => "ZG",
            "godot" => "GD",
            "svelte" => "SV",
            "vue" => "V",
            "html" | "html_3" => "<>",
            "graphql" => "GQ",
            "terraform" => "TF",
            "prisma" => "PR",
            "ethereum" => "SL",
            "json" => "{}",
            "yml" => "YM",
            "config" => "CF",
            "xml" => "XM",
            "css" => "#",
            "sass" => "SA",
            "less" => "LS",
            "shell" => "$_",
            "powershell" => "PS",
            "windows" => "BT",
            "db" => "DB",
            "makefile" | "makefile_3" => "MK",
            "csv" => "CS",
            "image" | "svg" => match self.extension.as_str() {
                "gif" => "GF",
                _ => "IM",
            },
            "audio" => "AU",
            "video" => "VD",
            "zip" | "zip_1" => "ZP",
            "pdf" => "PF",
            "docker" => "DK",
            "git" | "git_folder" => "GT",
            "npm" => "NP",
            _ => match self.extension.as_str() {
                "md" | "markdown" => "M",
                "rs" => "RS",
                "ts" | "mts" | "cts" => "TS",
                "js" | "mjs" | "cjs" => "JS",
                "py" | "pyw" => "PY",
                "toml" => "TM",
                "nix" => "NX",
                "sql" => "DB",
                "diff" | "patch" => "±",
                "proto" => "PB",
                "cmake" => "CM",
                "log" => "LG",
                "gif" => "GF",
                "png" | "jpg" | "jpeg" | "webp" => "IM",
                "mp3" | "wav" => "AU",
                "mp4" => "VD",
                _ => "•",
            },
        }
    }
}

fn parse_seti_codepoint(raw: &str) -> u32 {
    let trimmed = raw.trim_start_matches('\\');
    u32::from_str_radix(trimmed, 16).unwrap_or(0xE023)
}

/// Parse a `#rgb`, `#rrggbb`, or `#rrggbbaa` color string into `0xRRGGBB`.
pub fn parse_hex_rgb(value: &str) -> Option<u32> {
    let hex = value.trim().trim_start_matches('#');
    match hex.len() {
        3 => {
            let mut out = 0u32;
            for ch in hex.bytes() {
                let nibble = (ch as char).to_digit(16)?;
                out = (out << 8) | (nibble * 0x11);
            }
            Some(out)
        }
        6 => u32::from_str_radix(hex, 16).ok(),
        8 => u32::from_str_radix(&hex[..6], 16).ok(),
        _ => None,
    }
}

/// Linear RGB mix matching CSS `color-mix(in srgb, a pct%, b)`.
pub fn mix_rgb(a: u32, b: u32, a_weight: f32) -> u32 {
    let w = a_weight.clamp(0.0, 1.0);
    let inv = 1.0 - w;
    let ar = ((a >> 16) & 0xFF) as f32;
    let ag = ((a >> 8) & 0xFF) as f32;
    let ab = (a & 0xFF) as f32;
    let br = ((b >> 16) & 0xFF) as f32;
    let bg = ((b >> 8) & 0xFF) as f32;
    let bb = (b & 0xFF) as f32;
    let r = (ar * w + br * inv).round().clamp(0.0, 255.0) as u32;
    let g = (ag * w + bg * inv).round().clamp(0.0, 255.0) as u32;
    let bl = (ab * w + bb * inv).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | bl
}

/// Resolve file-type presentation (label, Seti codepoints, dark & light hex colors) for a path or filename.
pub fn file_type_presentation(path: &str, is_dark: bool) -> FileTypePresentation {
    let theme = seti_theme();
    let extension = file_extension(path);
    let normalized = path.replace('\\', "/");
    let name = normalized
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let (label, language) = match file_type_metadata(&extension).or_else(|| {
        if extension.is_empty() && name.starts_with('.') && name.len() > 1 {
            file_type_metadata(&name[1..])
        } else {
            None
        }
    }) {
        Some((label, lang)) => (label.to_string(), lang),
        None => {
            let label = if extension.is_empty() {
                "File".to_string()
            } else {
                format!("{} file", extension.to_ascii_uppercase())
            };
            (label, None)
        }
    };

    let custom_name_id = match name.as_str() {
        "dockerfile" | "containerfile" => Some("_docker"),
        "makefile" | "gnumakefile" => Some("_makefile"),
        "package.json" => Some("_npm"),
        "cmakelists.txt" => Some("_makefile_3"),
        _ => None,
    };

    let dark_id = custom_name_id
        .or_else(|| theme.resolve_dark(&name, language))
        .unwrap_or(&theme.file);
    let light_id = custom_name_id
        .and_then(|id| {
            let candidate = format!("{id}_light");
            theme
                .icon_definitions
                .contains_key(&candidate)
                .then_some(candidate)
        })
        .or_else(|| {
            theme
                .resolve(&theme.light, &name, language)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            if dark_id == theme.file {
                theme.light.file.clone()
            } else {
                dark_id.to_string()
            }
        });

    let dark_def = theme
        .icon_definitions
        .get(dark_id)
        .or_else(|| theme.icon_definitions.get(&theme.file))
        .expect("default Seti icon definition must exist");
    let light_def = theme.icon_definitions.get(&light_id).unwrap_or(dark_def);

    let codepoint = parse_seti_codepoint(&dark_def.font_character);
    let light_codepoint = parse_seti_codepoint(&light_def.font_character);
    let fallback_hex = if is_dark { "#d4d7d6" } else { "#498ba7" };

    let color_hex = match extension.as_str() {
        "gif" => "#c678dd".to_string(),
        "mp3" | "wav" => "#e5c07b".to_string(),
        "mp4" => "#e06c75".to_string(),
        _ => dark_def
            .font_color
            .clone()
            .unwrap_or_else(|| fallback_hex.to_string()),
    };
    let light_color_hex = match extension.as_str() {
        "gif" => "#9b4dca".to_string(),
        "mp3" | "wav" => "#b07d2b".to_string(),
        "mp4" => "#c23b45".to_string(),
        _ => light_def
            .font_color
            .clone()
            .unwrap_or_else(|| color_hex.clone()),
    };
    let color_rgb = parse_hex_rgb(&color_hex).unwrap_or(0xd4d7d6);
    let light_color_rgb = parse_hex_rgb(&light_color_hex).unwrap_or(color_rgb);

    FileTypePresentation {
        label,
        icon_id: dark_id.trim_start_matches('_').to_string(),
        extension,
        codepoint,
        character: char::from_u32(codepoint).unwrap_or('\u{E023}'),
        color_hex,
        color_rgb,
        light_codepoint,
        light_character: char::from_u32(light_codepoint).unwrap_or('\u{E023}'),
        light_color_hex,
        light_color_rgb,
    }
}

/// Render a crisp `size×size` (default `12×12px`) color-matched Seti file-type icon.
///
/// Uses reliable cross-platform GPUI vector/glyph primitives colored with the exact
/// VS Code Seti dark/light palette so icons render crisply on both Windows DirectWrite
/// and Linux font-kit without requiring WOFF1 font registration.
pub fn render_file_type_icon(path: &str, size_px: f32, is_dark: bool) -> AnyElement {
    let pres = file_type_presentation(path, is_dark);
    let fg = pres.color_for_theme(is_dark);
    let bg_rgba = (fg << 8) | if is_dark { 0x2a } else { 0x22 };
    let border_rgba = (fg << 8) | if is_dark { 0x55 } else { 0x44 };
    let badge = pres.badge_text();
    let font_size = if badge.len() >= 2 {
        (size_px * 0.56).max(6.5)
    } else {
        (size_px * 0.68).max(7.5)
    };

    div()
        .flex_shrink_0()
        .w(px(size_px))
        .h(px(size_px))
        .rounded(px(2.5))
        .bg(rgba(bg_rgba))
        .border_1()
        .border_color(rgba(border_rgba))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(font_size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(fg))
        .line_height(px(size_px))
        .child(badge)
        .into_any_element()
}

/// Complete catalog of UI icons used across the Collectives shell, sidebar, tree, and menus.
/// Maps directly onto `gpui-kit`'s bundled Lucide SVG icons (`icons/<name>.svg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiIcon {
    File,
    Folder,
    FolderOpen,
    VirtualFolder,
    Warning,
    Plus,
    Trash,
    Edit,
    Settings,
    ChevronRight,
    ChevronDown,
    ChevronLeft,
    Close,
    FolderPlus,
    FilePlus,
    Search,
    FileSearch,
    Menu,
    Sun,
    Moon,
    Monitor,
    Download,
    Upload,
    Bookmark,
    List,
    More,
    Clock,
    Copy,
    PanelLeft,
    PanelRight,
    RefreshCw,
    Pin,
    StickyNote,
    Archive,
    Eye,
    PenLine,
    CodeXml,
    RowInsert,
    RowDelete,
    ColInsert,
    ColDelete,
    AlignLeft,
    AlignCenter,
    AlignRight,
    WindowMinimize,
    WindowMaximize,
    WindowRestore,
    Play,
    Pause,
    Volume2,
    VolumeX,
    ZoomIn,
    ZoomOut,
    Maximize,
    ExternalLink,
    Image,
    Film,
    Music,
}

impl UiIcon {
    /// Asset path inside `CollectivesAssets` (backed by `gpui-kit-assets` Lucide SVGs).
    pub const fn asset_path(self) -> &'static str {
        match self {
            Self::File => "icons/file.svg",
            Self::Folder => "icons/folder.svg",
            Self::FolderOpen => "icons/folder-open.svg",
            Self::VirtualFolder => "icons/folder-closed.svg",
            Self::Warning => "icons/triangle-alert.svg",
            Self::Plus => "icons/plus.svg",
            Self::Trash => "icons/delete.svg",
            Self::Edit => "icons/pencil.svg",
            Self::Settings => "icons/settings.svg",
            Self::ChevronRight => "icons/chevron-right.svg",
            Self::ChevronDown => "icons/chevron-down.svg",
            Self::ChevronLeft => "icons/chevron-left.svg",
            Self::Close => "icons/close.svg",
            Self::FolderPlus => "icons/folder-plus.svg",
            Self::FilePlus => "icons/file-plus.svg",
            Self::Search => "icons/search.svg",
            Self::FileSearch => "icons/file-search.svg",
            Self::Menu => "icons/menu.svg",
            Self::Sun => "icons/sun.svg",
            Self::Moon => "icons/moon.svg",
            Self::Monitor => "icons/frame.svg",
            Self::Download => "icons/arrow-down.svg",
            Self::Upload => "icons/arrow-up.svg",
            Self::Bookmark => "icons/star.svg",
            Self::List => "icons/gallery-vertical-end.svg",
            Self::More => "icons/ellipsis.svg",
            Self::Clock => "icons/calendar.svg",
            Self::Copy => "icons/copy.svg",
            Self::PanelLeft => "icons/panel-left.svg",
            Self::PanelRight => "icons/panel-right.svg",
            Self::RefreshCw => "icons/refresh-cw.svg",
            Self::Pin => "icons/pin.svg",
            Self::StickyNote => "icons/pen-line.svg",
            Self::Archive => "icons/inbox.svg",
            Self::Eye => "icons/eye.svg",
            Self::PenLine => "icons/pen-line.svg",
            Self::CodeXml => "icons/code-xml.svg",
            Self::RowInsert => "icons/between-horizontal-start.svg",
            Self::RowDelete => "icons/list-x.svg",
            Self::ColInsert => "icons/between-vertical-start.svg",
            Self::ColDelete => "icons/square-minus.svg",
            Self::AlignLeft => "icons/text-align-start.svg",
            Self::AlignCenter => "icons/text-align-center.svg",
            Self::AlignRight => "icons/text-align-end.svg",
            Self::WindowMinimize => "icons/window-minimize.svg",
            Self::WindowMaximize => "icons/window-maximize.svg",
            Self::WindowRestore => "icons/window-restore.svg",
            Self::Play => "icons/play.svg",
            Self::Pause => "icons/pause.svg",
            Self::Volume2 => "icons/volume-2.svg",
            Self::VolumeX => "icons/volume-x.svg",
            Self::ZoomIn => "icons/zoom-in.svg",
            Self::ZoomOut => "icons/zoom-out.svg",
            Self::Maximize => "icons/maximize.svg",
            Self::ExternalLink => "icons/external-link.svg",
            Self::Image => "icons/image.svg",
            Self::Film => "icons/film.svg",
            Self::Music => "icons/music.svg",
        }
    }

    pub const fn all() -> &'static [UiIcon] {
        &[
            Self::File,
            Self::Folder,
            Self::FolderOpen,
            Self::VirtualFolder,
            Self::Warning,
            Self::Plus,
            Self::Trash,
            Self::Edit,
            Self::Settings,
            Self::ChevronRight,
            Self::ChevronDown,
            Self::ChevronLeft,
            Self::Close,
            Self::FolderPlus,
            Self::FilePlus,
            Self::Search,
            Self::FileSearch,
            Self::Menu,
            Self::Sun,
            Self::Moon,
            Self::Monitor,
            Self::Download,
            Self::Upload,
            Self::Bookmark,
            Self::List,
            Self::More,
            Self::Clock,
            Self::Copy,
            Self::PanelLeft,
            Self::PanelRight,
            Self::RefreshCw,
            Self::Pin,
            Self::StickyNote,
            Self::Archive,
            Self::Eye,
            Self::PenLine,
            Self::CodeXml,
            Self::RowInsert,
            Self::RowDelete,
            Self::ColInsert,
            Self::ColDelete,
            Self::AlignLeft,
            Self::AlignCenter,
            Self::AlignRight,
            Self::WindowMinimize,
            Self::WindowMaximize,
            Self::WindowRestore,
            Self::Play,
            Self::Pause,
            Self::Volume2,
            Self::VolumeX,
            Self::ZoomIn,
            Self::ZoomOut,
            Self::Maximize,
            Self::ExternalLink,
            Self::Image,
            Self::Film,
            Self::Music,
        ]
    }
}

/// Render a `UiIcon` via `gpui_kit::component::Icon` at an exact pixel size and RGB tint.
pub fn ui_icon(icon: UiIcon, size_px: f32, color_rgb: u32) -> Icon {
    Icon::default()
        .path(icon.asset_path())
        .size(px(size_px))
        .text_color(rgb(color_rgb))
}

/// Render the embedded Collectives brand mark (`brand/logo.svg`).
pub fn brand_logo(size_px: f32) -> AnyElement {
    svg()
        .path("brand/logo.svg")
        .w(px(size_px))
        .h(px(size_px))
        .flex_shrink_0()
        .into_any_element()
}

/// Resolved RGB palette derived from `ThemeTokens` and Collectives `variables.css` defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellPalette {
    pub is_dark: bool,
    pub outer_bg: u32,
    pub bg_primary: u32,
    pub bg_secondary: u32,
    pub bg_active: u32,
    pub bg_hover: u32,
    pub bg_modal: u32,
    pub text_primary: u32,
    pub text_secondary: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub accent_subtle_bg: u32,
    pub accent_border: u32,
    pub accent_pill_bg: u32,
    pub accent_pill_hover_bg: u32,
    pub accent_pill_border: u32,
    pub on_accent: u32,
    pub border: u32,
    pub border_hover: u32,
    pub island_edge: u32,
    pub island_surface_edge: u32,
    pub danger: u32,
    pub danger_bg: u32,
    pub warning: u32,
    pub warning_bg: u32,
    pub success: u32,
    pub window_close_hover: u32,
}

impl ShellPalette {
    pub fn from_tokens(tokens: &ThemeTokens) -> Self {
        let is_dark = tokens.is_dark;
        let bg_primary = tokens
            .interface
            .background
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0x191816 } else { 0xfbfaf8 });
        let bg_secondary = tokens
            .interface
            .surface
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0x22201e } else { 0xf4f1ea });
        let bg_active = tokens
            .interface
            .active
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0x2d2b27 } else { 0xeae6db });
        let bg_hover = tokens
            .interface
            .hover
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0x2c2a27 } else { 0xeae6de });
        let text_primary = tokens
            .interface
            .text
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0xe6e3dd } else { 0x191919 });
        let text_secondary = tokens
            .interface
            .secondary_text
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0xa39f96 } else { 0x706b64 });
        let accent =
            parse_hex_rgb(&tokens.accent).unwrap_or(if is_dark { 0xe57e54 } else { 0xc44e24 });
        let accent_hover = mix_rgb(accent, if is_dark { 0xffffff } else { 0x000000 }, 0.85);
        let on_accent = if is_dark { 0x191816 } else { 0xffffff };
        let border = tokens
            .interface
            .border
            .as_deref()
            .and_then(parse_hex_rgb)
            .unwrap_or(if is_dark { 0x33312e } else { 0xe6e2d8 });
        let border_hover = mix_rgb(border, text_primary, 0.80);
        let outer_bg = if is_dark {
            mix_rgb(bg_primary, 0x000000, 0.86)
        } else {
            mix_rgb(bg_secondary, bg_primary, 0.70)
        };
        let island_edge = mix_rgb(border, bg_primary, 0.35);
        let island_surface_edge = mix_rgb(border, bg_secondary, 0.30);
        let accent_subtle_bg = mix_rgb(accent, bg_secondary, if is_dark { 0.14 } else { 0.10 });
        let accent_border = mix_rgb(accent, border, 0.34);
        let accent_pill_bg = mix_rgb(accent, bg_primary, 0.11);
        let accent_pill_hover_bg = mix_rgb(accent, bg_primary, 0.18);
        let accent_pill_border = mix_rgb(accent, border, 0.52);

        Self {
            is_dark,
            outer_bg,
            bg_primary,
            bg_secondary,
            bg_active,
            bg_hover,
            bg_modal: bg_secondary,
            text_primary,
            text_secondary,
            text_muted: text_secondary,
            accent,
            accent_hover,
            accent_subtle_bg,
            accent_border,
            accent_pill_bg,
            accent_pill_hover_bg,
            accent_pill_border,
            on_accent,
            border,
            border_hover,
            island_edge,
            island_surface_edge,
            danger: if is_dark { 0xe8654c } else { 0xb8441e },
            danger_bg: if is_dark { 0x33201b } else { 0xf9eae6 },
            warning: if is_dark { 0xe0ac2b } else { 0x8a5a00 },
            warning_bg: if is_dark { 0x332b16 } else { 0xf9f1dc },
            success: if is_dark { 0x5bb37d } else { 0x2d6f4b },
            window_close_hover: 0xc42b1c,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::CollectivesAssets;
    use gpui_kit::AssetSource;

    #[test]
    fn resolves_all_94_plus_extensions_and_filenames_with_dark_and_light_colors() {
        let md = file_type_presentation("notes/Guide.md", true);
        assert_eq!(md.label, "Markdown");
        assert_eq!(md.icon_id, "markdown");
        assert_eq!(md.codepoint, 0xE060);
        assert_eq!(md.color_hex, "#519aba");
        assert_eq!(md.light_color_hex, "#498ba7");
        assert_eq!(md.color_rgb, 0x519aba);
        assert_eq!(md.light_color_rgb, 0x498ba7);

        let rs = file_type_presentation("crates/app/src/lib.rs", true);
        assert_eq!(rs.label, "Rust");
        assert_eq!(rs.icon_id, "rust");
        assert_eq!(rs.codepoint, 0xE082);
        assert_eq!(rs.color_hex, "#6d8086");

        let cs = file_type_presentation("Assets\\Scripts\\Player.cs", true);
        assert_eq!(cs.label, "C#");
        assert_eq!(cs.icon_id, "c-sharp");
        assert_eq!(cs.codepoint, 0xE00B);

        let js = file_type_presentation("index.js", true);
        assert_eq!(js.label, "JavaScript");
        assert_eq!(js.color_hex, "#cbcb41");
        assert_eq!(js.light_color_hex, "#b7b73b");

        let tsx = file_type_presentation("App.tsx", true);
        assert_eq!(tsx.label, "TypeScript TSX");
        assert_eq!(tsx.icon_id, "react");

        let cmake = file_type_presentation("build/CMakeLists.txt", true);
        assert_eq!(cmake.icon_id, "makefile_3");
        assert_eq!(cmake.label, "Plain text");

        let env = file_type_presentation(".env", true);
        assert_eq!(env.icon_id, "config");

        let dockerfile = file_type_presentation("Dockerfile", true);
        assert_eq!(dockerfile.icon_id, "docker");

        let makefile = file_type_presentation("Makefile", true);
        assert_eq!(makefile.icon_id, "makefile");

        let cargo_toml = file_type_presentation("Cargo.toml", true);
        assert_eq!(cargo_toml.icon_id, "config");

        let pkg_json = file_type_presentation("package.json", true);
        assert_eq!(pkg_json.icon_id, "npm");

        let unknown = file_type_presentation("mystery.xyz", true);
        assert_eq!(unknown.label, "XYZ file");
        assert_eq!(unknown.icon_id, "default");
        assert_eq!(unknown.color_hex, "#d4d7d6");
        assert_eq!(unknown.light_color_hex, "#bfc2c1");

        let no_ext = file_type_presentation("README", true);
        assert_eq!(no_ext.label, "File");
    }

    #[test]
    fn covers_every_defined_extension_without_panicking() {
        let extensions = [
            "md", "markdown", "txt", "cs", "js", "mjs", "cjs", "jsx", "ts", "mts", "cts", "tsx",
            "c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx", "rs", "py", "pyw", "java", "kt",
            "kts", "swift", "dart", "go", "rb", "php", "lua", "r", "scala", "hs", "ex", "exs",
            "zig", "gd", "hlsl", "hlsli", "shader", "cginc", "glsl", "vert", "frag", "comp",
            "wgsl", "svelte", "vue", "astro", "graphql", "gql", "tf", "tfvars", "hcl", "nix",
            "prisma", "sol", "json", "jsonc", "asmdef", "yaml", "yml", "toml", "xml", "csproj",
            "xaml", "uxml", "html", "htm", "css", "uss", "scss", "sass", "less", "sh", "bash",
            "zsh", "fish", "ps1", "psm1", "psd1", "bat", "cmd", "sql", "diff", "patch", "proto",
            "cmake", "mk", "env", "ini", "cfg", "conf", "config", "log", "csv", "tsv", "png",
            "jpg", "jpeg", "gif", "webp", "bmp", "ico", "svg", "mp3", "wav", "mp4", "zip", "rar",
            "7z", "tar", "gz", "pdf",
        ];
        assert!(extensions.len() >= 94);
        for ext in extensions {
            let dark = file_type_presentation(&format!("sample.{ext}"), true);
            let light = file_type_presentation(&format!("sample.{ext}"), false);
            assert!(!dark.label.is_empty());
            assert!(dark.codepoint > 0);
            assert!(!dark.badge_text().is_empty());
            assert_eq!(dark.icon_id, light.icon_id);
        }
        assert_eq!(file_type_presentation("anim.gif", true).badge_text(), "GF");
        assert_eq!(file_type_presentation("photo.png", true).badge_text(), "IM");
        assert_eq!(file_type_presentation("track.mp3", true).badge_text(), "AU");
        assert_eq!(file_type_presentation("voice.wav", true).badge_text(), "AU");
        assert_eq!(file_type_presentation("clip.mp4", true).badge_text(), "VD");
    }

    #[test]
    fn all_ui_icon_assets_exist_in_collectives_assets() {
        let assets = CollectivesAssets;
        for icon in UiIcon::all() {
            let bytes = assets
                .load(icon.asset_path())
                .unwrap_or_else(|e| panic!("failed loading {}: {e}", icon.asset_path()))
                .unwrap_or_else(|| panic!("missing icon asset {}", icon.asset_path()));
            assert!(
                !bytes.is_empty(),
                "icon asset {} must not be empty",
                icon.asset_path()
            );
        }
    }

    #[test]
    fn parse_hex_and_mix_rgb_helpers_work() {
        assert_eq!(parse_hex_rgb("#e57e54"), Some(0xe57e54));
        assert_eq!(parse_hex_rgb("#abc"), Some(0xaabbcc));
        assert_eq!(parse_hex_rgb("#112233ff"), Some(0x112233));
        assert_eq!(parse_hex_rgb("invalid"), None);
        assert_eq!(mix_rgb(0xffffff, 0x000000, 0.5), 0x808080);
    }
}
