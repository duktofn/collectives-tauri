use std::collections::BTreeMap;
use std::path::Path;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Hsla, Rgba, SharedString, hsla, px};
use tauri_app_lib::font_manager;
use tauri_app_lib::settings::{
    CodeColors, CustomFont, CustomTheme, Settings, ThemeColors, ThemePalette,
};
use tauri_app_lib::theme_io::{self, ImportedTheme};

use crate::platform::StartupThemeSnapshot;
use crate::types::ThemeTokens;

pub const DEFAULT_DARK_BG: &str = "#191816";
pub const DEFAULT_DARK_SURFACE: &str = "#22201e";
pub const DEFAULT_DARK_ACTIVE: &str = "#2d2b27";
pub const DEFAULT_DARK_HOVER: &str = "rgba(255, 255, 255, 0.05)";
pub const DEFAULT_DARK_HOVER_SOLID: &str = "#252422";
pub const DEFAULT_DARK_TEXT: &str = "#e6e3dd";
pub const DEFAULT_DARK_SECONDARY: &str = "#a39f96";
pub const DEFAULT_DARK_ACCENT: &str = "#e57e54";
pub const DEFAULT_DARK_ACCENT_HOVER: &str = "#ee9570";
pub const DEFAULT_DARK_ON_ACCENT: &str = "#191816";
pub const DEFAULT_DARK_BORDER: &str = "#33312e";
pub const DEFAULT_DARK_BORDER_HOVER: &str = "#484541";
pub const DEFAULT_DARK_DANGER: &str = "#e8654c";
pub const DEFAULT_DARK_WARNING: &str = "#e0ac2b";
pub const DEFAULT_DARK_SUCCESS: &str = "#5bb37d";
pub const DEFAULT_DARK_LINK: &str = "#7278f0";
pub const DEFAULT_DARK_LINK_HOVER: &str = "#6366f1";

pub const DEFAULT_LIGHT_BG: &str = "#fbfaf8";
pub const DEFAULT_LIGHT_SURFACE: &str = "#f4f1ea";
pub const DEFAULT_LIGHT_ACTIVE: &str = "#eae6db";
pub const DEFAULT_LIGHT_HOVER: &str = "rgba(0, 0, 0, 0.04)";
pub const DEFAULT_LIGHT_HOVER_SOLID: &str = "#f1f0ee";
pub const DEFAULT_LIGHT_TEXT: &str = "#191919";
pub const DEFAULT_LIGHT_SECONDARY: &str = "#706b64";
pub const DEFAULT_LIGHT_ACCENT: &str = "#c44e24";
pub const DEFAULT_LIGHT_ACCENT_HOVER: &str = "#b8441e";
pub const DEFAULT_LIGHT_ON_ACCENT: &str = "#ffffff";
pub const DEFAULT_LIGHT_BORDER: &str = "#e6e2d8";
pub const DEFAULT_LIGHT_BORDER_HOVER: &str = "#d2cdc0";
pub const DEFAULT_LIGHT_DANGER: &str = "#b8441e";
pub const DEFAULT_LIGHT_WARNING: &str = "#8a5a00";
pub const DEFAULT_LIGHT_SUCCESS: &str = "#2d6f4b";
pub const DEFAULT_LIGHT_LINK: &str = "#4f46e5";
pub const DEFAULT_LIGHT_LINK_HOVER: &str = "#4338ca";

pub const DEFAULT_SELECTION: &str = "#d7d4f0";

pub const MIN_LINE_HEIGHT: f32 = 0.1;
pub const STEP_LINE_HEIGHT: f32 = 0.1;
pub const DEFAULT_LINE_HEIGHT: f32 = 1.6;

pub const MIN_FONT_SCALE: f32 = 0.1;
pub const STEP_FONT_SCALE: f32 = 0.05;
pub const DEFAULT_FONT_SCALE: f32 = 1.0;

pub const MIN_NOTE_WIDTH: f32 = 480.0;
pub const MAX_NOTE_WIDTH: f32 = 1200.0;
pub const STEP_NOTE_WIDTH: f32 = 40.0;
pub const DEFAULT_NOTE_WIDTH: f32 = 760.0;

pub const MIN_TAB_WIDTH: f32 = 100.0;
pub const MAX_TAB_WIDTH: f32 = 280.0;
pub const STEP_TAB_WIDTH: f32 = 10.0;
pub const DEFAULT_TAB_WIDTH: f32 = 160.0;

pub const DEFAULT_SIZE_H1: f32 = 2.2;
pub const DEFAULT_SIZE_H2: f32 = 1.65;
pub const DEFAULT_SIZE_H3: f32 = 1.35;
pub const DEFAULT_SIZE_H4: f32 = 1.15;

pub const BUILTIN_THEME_COUNT: usize = 21; // default:dark, default:light, default:system + 18 inspired

pub const DEFAULT_BODY_FONTS: &[&str] = &["system-ui", "Georgia", "Arial"];
pub const DEFAULT_MONO_FONTS: &[&str] = &["monospace", "Consolas", "Courier New"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorFieldMeta {
    pub key: &'static str,
    pub label: &'static str,
    pub example: &'static str,
    pub variable: &'static str,
    pub dark: &'static str,
    pub light: &'static str,
}

pub const CODE_COLOR_FIELDS: &[ColorFieldMeta] = &[
    ColorFieldMeta {
        key: "text",
        label: "Code text",
        example: "Punctuation and operators",
        variable: "--syntax-text",
        dark: "#e6e3dd",
        light: "#191919",
    },
    ColorFieldMeta {
        key: "background",
        label: "Code background",
        example: "Code blocks and source files",
        variable: "--syntax-background",
        dark: "#22201e",
        light: "#f4f1ea",
    },
    ColorFieldMeta {
        key: "keyword",
        label: "Keywords",
        example: "if, return, class, match, def",
        variable: "--syntax-keyword",
        dark: "#d798c6",
        light: "#8a286b",
    },
    ColorFieldMeta {
        key: "modifier",
        label: "Modifiers",
        example: "public, private, static, const, mut",
        variable: "--syntax-modifier",
        dark: "#e891bd",
        light: "#813994",
    },
    ColorFieldMeta {
        key: "type",
        label: "Types",
        example: "int, String, Vec, class and struct names",
        variable: "--syntax-type",
        dark: "#7fbfdf",
        light: "#185c88",
    },
    ColorFieldMeta {
        key: "function",
        label: "Functions / Methods",
        example: "main(), Awake(), validate()",
        variable: "--syntax-function",
        dark: "#e5c07b",
        light: "#795514",
    },
    ColorFieldMeta {
        key: "variable",
        label: "Variables / Parameters",
        example: "count, value, arguments",
        variable: "--syntax-variable",
        dark: "#c2a7ec",
        light: "#6b3999",
    },
    ColorFieldMeta {
        key: "property",
        label: "Fields / Properties",
        example: "self.name, this.count, JSON keys",
        variable: "--syntax-property",
        dark: "#b5c5ec",
        light: "#355b96",
    },
    ColorFieldMeta {
        key: "string",
        label: "Strings / Characters",
        example: "\"Hello\", 'a', multiline strings",
        variable: "--syntax-string",
        dark: "#a8c97b",
        light: "#3b6622",
    },
    ColorFieldMeta {
        key: "number",
        label: "Numbers / Constants",
        example: "42, 3.14, true, null, None",
        variable: "--syntax-number",
        dark: "#e8b86e",
        light: "#8f540f",
    },
    ColorFieldMeta {
        key: "comment",
        label: "Comments",
        example: "// comment, # comment, documentation",
        variable: "--syntax-comment",
        dark: "#a4a098",
        light: "#6d6a65",
    },
    ColorFieldMeta {
        key: "annotation",
        label: "Annotations / Attributes",
        example: "@Override, [SerializeField], #[derive], @staticmethod",
        variable: "--syntax-annotation",
        dark: "#d6bc80",
        light: "#806015",
    },
    ColorFieldMeta {
        key: "macro",
        label: "Macros / Preprocessor",
        example: "#include, #define, println!",
        variable: "--syntax-macro",
        dark: "#76c7ba",
        light: "#17695e",
    },
    ColorFieldMeta {
        key: "lineNumber",
        label: "Line numbers",
        example: "Gutter text",
        variable: "--syntax-line-number",
        dark: "#a39f96",
        light: "#706b64",
    },
    ColorFieldMeta {
        key: "activeLineNumber",
        label: "Active line number",
        example: "Uses Accent when left at default",
        variable: "--syntax-active-line-number",
        dark: "#e57e54",
        light: "#c44e24",
    },
];

pub const THEME_COLOR_FIELDS: &[ColorFieldMeta] = &[
    ColorFieldMeta {
        key: "background",
        label: "Background",
        example: "Main app canvas",
        variable: "--bg-primary",
        dark: DEFAULT_DARK_BG,
        light: DEFAULT_LIGHT_BG,
    },
    ColorFieldMeta {
        key: "surface",
        label: "Surface",
        example: "Sidebar, cards, panels",
        variable: "--bg-secondary",
        dark: DEFAULT_DARK_SURFACE,
        light: DEFAULT_LIGHT_SURFACE,
    },
    ColorFieldMeta {
        key: "border",
        label: "Border",
        example: "Dividers and control outlines",
        variable: "--color-border",
        dark: DEFAULT_DARK_BORDER,
        light: DEFAULT_LIGHT_BORDER,
    },
    ColorFieldMeta {
        key: "text",
        label: "Interface text",
        example: "Buttons, labels, menus",
        variable: "--color-text-primary",
        dark: DEFAULT_DARK_TEXT,
        light: DEFAULT_LIGHT_TEXT,
    },
    ColorFieldMeta {
        key: "secondaryText",
        label: "Secondary text",
        example: "Hints and secondary labels",
        variable: "--color-text-secondary",
        dark: DEFAULT_DARK_SECONDARY,
        light: DEFAULT_LIGHT_SECONDARY,
    },
    ColorFieldMeta {
        key: "hover",
        label: "Hover",
        example: "Hovered controls and rows",
        variable: "--bg-hover",
        dark: DEFAULT_DARK_HOVER_SOLID,
        light: DEFAULT_LIGHT_HOVER_SOLID,
    },
    ColorFieldMeta {
        key: "active",
        label: "Active surface",
        example: "Selected controls and rows",
        variable: "--bg-active",
        dark: DEFAULT_DARK_ACTIVE,
        light: DEFAULT_LIGHT_ACTIVE,
    },
];

#[derive(Debug, Clone, Copy)]
struct PaletteSeed {
    id: &'static str,
    name: &'static str,
    is_dark: bool,
    background: &'static str,
    surface: &'static str,
    border: &'static str,
    accent: &'static str,
    text: &'static str,
    muted: &'static str,
    code_background: &'static str,
    keyword: &'static str,
    modifier: &'static str,
    r#type: &'static str,
    function: &'static str,
    variable: &'static str,
    property: &'static str,
    string: &'static str,
    number: &'static str,
    annotation: &'static str,
    r#macro: &'static str,
    hover: Option<&'static str>,
    active: Option<&'static str>,
    heading1: Option<&'static str>,
    heading2: Option<&'static str>,
    heading3: Option<&'static str>,
}

const INSPIRED_SEEDS: &[PaletteSeed] = &[
    PaletteSeed {
        id: "pastel-dark",
        name: "Pastel Dark",
        is_dark: true,
        background: "#202127",
        surface: "#2d2e38",
        border: "#43424d",
        accent: "#edbca4",
        text: "#e2e0dc",
        muted: "#a6a3ad",
        code_background: "#1b1c23",
        keyword: "#bcb3de",
        modifier: "#dda9bd",
        r#type: "#a3c4da",
        function: "#e9ce96",
        variable: "#d2d7df",
        property: "#a5c9c9",
        string: "#b4c9a4",
        number: "#e7b395",
        annotation: "#d6b1ca",
        r#macro: "#9fc7b6",
        hover: Some("#373740"),
        active: Some("#493e44"),
        heading1: Some("#edddca"),
        heading2: Some("#bcb3de"),
        heading3: Some("#a3c4da"),
    },
    PaletteSeed {
        id: "pastel-light",
        name: "Pastel Light",
        is_dark: false,
        background: "#f0ece8",
        surface: "#e2dce9",
        border: "#d0c6d2",
        accent: "#895c73",
        text: "#3d3944",
        muted: "#716573",
        code_background: "#e9e5e9",
        keyword: "#735d94",
        modifier: "#92576e",
        r#type: "#4e7188",
        function: "#856737",
        variable: "#4c4c5c",
        property: "#4b7376",
        string: "#5c754f",
        number: "#9b6247",
        annotation: "#8b6087",
        r#macro: "#4c7868",
        hover: Some("#d8d1df"),
        active: Some("#cbbdce"),
        heading1: Some("#65516f"),
        heading2: Some("#7b6261"),
        heading3: Some("#526d7a"),
    },
    PaletteSeed {
        id: "cerulean",
        name: "Cerulean",
        is_dark: false,
        background: "#e8ecef",
        surface: "#c4d8e5",
        border: "#b7c8d7",
        accent: "#385e87",
        text: "#1c2b48",
        muted: "#4d6278",
        code_background: "#e1e8ef",
        keyword: "#385e87",
        modifier: "#79516f",
        r#type: "#266b78",
        function: "#805d30",
        variable: "#293d56",
        property: "#4b6585",
        string: "#426b4c",
        number: "#96513e",
        annotation: "#785c8a",
        r#macro: "#326c68",
        hover: Some("#b6cee0"),
        active: Some("#a7c7e7"),
        heading1: Some("#1c2b48"),
        heading2: Some("#385e87"),
        heading3: Some("#466c7e"),
    },
    PaletteSeed {
        id: "blues",
        name: "Blues",
        is_dark: true,
        background: "#14212c",
        surface: "#223746",
        border: "#324b59",
        accent: "#8bb9cc",
        text: "#e3e0d5",
        muted: "#8fa8b4",
        code_background: "#101b24",
        keyword: "#8bb9cc",
        modifier: "#b7a4cd",
        r#type: "#92c3c1",
        function: "#dcc39e",
        variable: "#d1dde0",
        property: "#a2b8ce",
        string: "#b4c49a",
        number: "#d9ad8e",
        annotation: "#c8a9be",
        r#macro: "#8fc4b4",
        hover: Some("#2c4555"),
        active: Some("#365466"),
        heading1: Some("#f5efeb"),
        heading2: Some("#9dbbca"),
        heading3: Some("#b4cbd6"),
    },
    PaletteSeed {
        id: "sicily",
        name: "Sicily",
        is_dark: true,
        background: "#121b25",
        surface: "#302b22",
        border: "#4b4436",
        accent: "#febd19",
        text: "#f4ead5",
        muted: "#afa58f",
        code_background: "#0c1520",
        keyword: "#76b9ff",
        modifier: "#f2b953",
        r#type: "#83b9ea",
        function: "#fef3b3",
        variable: "#e8dcc3",
        property: "#a9c7e3",
        string: "#d9cd91",
        number: "#febd19",
        annotation: "#e3b17f",
        r#macro: "#8cbdcf",
        hover: Some("#3b3327"),
        active: Some("#514126"),
        heading1: Some("#fef3b3"),
        heading2: Some("#76b9ff"),
        heading3: Some("#febd19"),
    },
    PaletteSeed {
        id: "ice-and-butter",
        name: "Ice & Butter",
        is_dark: false,
        background: "#f5f1e3",
        surface: "#dce5eb",
        border: "#c7cec9",
        accent: "#806632",
        text: "#39434b",
        muted: "#626b70",
        code_background: "#ece8da",
        keyword: "#4c6b8a",
        modifier: "#825f78",
        r#type: "#466c87",
        function: "#80662e",
        variable: "#41474f",
        property: "#526d7b",
        string: "#59714f",
        number: "#925f40",
        annotation: "#856b47",
        r#macro: "#477166",
        hover: Some("#e8e3cf"),
        active: Some("#eadca6"),
        heading1: Some("#344452"),
        heading2: Some("#456684"),
        heading3: Some("#6e6857"),
    },
    PaletteSeed {
        id: "desert-nights",
        name: "Desert Nights",
        is_dark: true,
        background: "#1b192b",
        surface: "#2b2741",
        border: "#423b57",
        accent: "#f3957b",
        text: "#e4dce8",
        muted: "#a398b4",
        code_background: "#161422",
        keyword: "#ed929c",
        modifier: "#c29bd5",
        r#type: "#8ebad3",
        function: "#f4c38e",
        variable: "#dcd4e2",
        property: "#b3aad7",
        string: "#b3c18e",
        number: "#f2a078",
        annotation: "#d8a6ca",
        r#macro: "#8dc8bb",
        hover: Some("#37304f"),
        active: Some("#49354f"),
        heading1: Some("#f6d8bc"),
        heading2: Some("#e79594"),
        heading3: Some("#b5a4d4"),
    },
    PaletteSeed {
        id: "viola",
        name: "Viola",
        is_dark: true,
        background: "#211e23",
        surface: "#352b2c",
        border: "#50403e",
        accent: "#ffca73",
        text: "#f5e5cd",
        muted: "#bba58f",
        code_background: "#1c191d",
        keyword: "#cc77c3",
        modifier: "#ad93d8",
        r#type: "#c19be2",
        function: "#ffca73",
        variable: "#e8d6bf",
        property: "#bf9dce",
        string: "#d7c08b",
        number: "#e9ad84",
        annotation: "#e1a1bb",
        r#macro: "#86c4b2",
        hover: Some("#403239"),
        active: Some("#4a3931"),
        heading1: Some("#ffe3b3"),
        heading2: Some("#d18ac8"),
        heading3: Some("#ffca73"),
    },
    PaletteSeed {
        id: "luigi",
        name: "Luigi",
        is_dark: true,
        background: "#141c17",
        surface: "#223126",
        border: "#354b38",
        accent: "#79ce67",
        text: "#e0e5ce",
        muted: "#92a28b",
        code_background: "#101611",
        keyword: "#79ce67",
        modifier: "#c2dd6c",
        r#type: "#81bfb7",
        function: "#e6c38c",
        variable: "#d7dfcf",
        property: "#a2bd9b",
        string: "#b9cd80",
        number: "#d8ad76",
        annotation: "#c4a4c9",
        r#macro: "#72c6a2",
        hover: Some("#2b402d"),
        active: Some("#365238"),
        heading1: Some("#ffe3b3"),
        heading2: Some("#c2dd6c"),
        heading3: Some("#79ce67"),
    },
    PaletteSeed {
        id: "cove",
        name: "Cove",
        is_dark: true,
        background: "#172028",
        surface: "#342d25",
        border: "#4e4438",
        accent: "#ffc973",
        text: "#f2e5cf",
        muted: "#b5a18c",
        code_background: "#12191f",
        keyword: "#59b4df",
        modifier: "#dfab85",
        r#type: "#76bddc",
        function: "#ffc973",
        variable: "#e6d8c1",
        property: "#b3c7cf",
        string: "#d3c397",
        number: "#e4b47d",
        annotation: "#d0a1bc",
        r#macro: "#78c3b4",
        hover: Some("#3e352a"),
        active: Some("#51412e"),
        heading1: Some("#ffe3b3"),
        heading2: Some("#59b4df"),
        heading3: Some("#ffc973"),
    },
    PaletteSeed {
        id: "pinheiro",
        name: "Pinheiro",
        is_dark: true,
        background: "#101a16",
        surface: "#1b2b23",
        border: "#385343",
        accent: "#62bc92",
        text: "#cedcd2",
        muted: "#789783",
        code_background: "#0c1410",
        keyword: "#55b58f",
        modifier: "#c99ab7",
        r#type: "#6cafbf",
        function: "#d6af76",
        variable: "#c9d5cf",
        property: "#80b7ae",
        string: "#a6b982",
        number: "#d89876",
        annotation: "#b396c6",
        r#macro: "#56b9ab",
        hover: Some("#23382c"),
        active: Some("#304f3d"),
        heading1: Some("#b2dcc2"),
        heading2: Some("#7eba9c"),
        heading3: Some("#a2b5aa"),
    },
    PaletteSeed {
        id: "holst",
        name: "Holst",
        is_dark: false,
        background: "#c3d1cb",
        surface: "#aebfb7",
        border: "#758f85",
        accent: "#285f61",
        text: "#233a32",
        muted: "#3d5b4d",
        code_background: "#cedad3",
        keyword: "#275b60",
        modifier: "#654c67",
        r#type: "#235d6b",
        function: "#704c2e",
        variable: "#293f41",
        property: "#3f6255",
        string: "#3d613a",
        number: "#7c4535",
        annotation: "#6d455e",
        r#macro: "#286352",
        hover: Some("#a1b6ab"),
        active: Some("#8ea99a"),
        heading1: Some("#234d43"),
        heading2: Some("#386253"),
        heading3: Some("#516d5d"),
    },
    PaletteSeed {
        id: "embers",
        name: "Embers",
        is_dark: true,
        background: "#141722",
        surface: "#202433",
        border: "#3f435a",
        accent: "#e18171",
        text: "#d9d5da",
        muted: "#8a8b9d",
        code_background: "#10131c",
        keyword: "#dd6b8b",
        modifier: "#bb92c9",
        r#type: "#78a9c9",
        function: "#ddb077",
        variable: "#d0cdd5",
        property: "#a2abc8",
        string: "#92b582",
        number: "#d99a77",
        annotation: "#c48fad",
        r#macro: "#79b6ad",
        hover: Some("#2a2e41"),
        active: Some("#3b3045"),
        heading1: Some("#e5d8d6"),
        heading2: Some("#d18491"),
        heading3: Some("#b4a7ba"),
    },
    PaletteSeed {
        id: "luna",
        name: "Luna",
        is_dark: true,
        background: "#08131f",
        surface: "#112336",
        border: "#2e485e",
        accent: "#70bfcb",
        text: "#d0dfe5",
        muted: "#7894a5",
        code_background: "#060f19",
        keyword: "#62abb9",
        modifier: "#a295c6",
        r#type: "#6caacf",
        function: "#d0b788",
        variable: "#cdd8e2",
        property: "#80abb7",
        string: "#93b68e",
        number: "#cda17d",
        annotation: "#bd9bbe",
        r#macro: "#70bda9",
        hover: Some("#193047"),
        active: Some("#24455d"),
        heading1: Some("#bcdce2"),
        heading2: Some("#75b1c2"),
        heading3: Some("#9cafbf"),
    },
    PaletteSeed {
        id: "sunset",
        name: "Sunset",
        is_dark: true,
        background: "#261c14",
        surface: "#38291c",
        border: "#705038",
        accent: "#f88f22",
        text: "#ffe3b3",
        muted: "#c6aa88",
        code_background: "#211810",
        keyword: "#fbb931",
        modifier: "#f6b67b",
        r#type: "#9acac5",
        function: "#ffe3b3",
        variable: "#e8d0b4",
        property: "#d9b8e1",
        string: "#b9d291",
        number: "#ea6113",
        annotation: "#f0be97",
        r#macro: "#93cdc3",
        hover: None,
        active: None,
        heading1: None,
        heading2: None,
        heading3: None,
    },
    PaletteSeed {
        id: "violet-dusk",
        name: "Violet Dusk",
        is_dark: true,
        background: "#17121b",
        surface: "#261e2d",
        border: "#49364f",
        accent: "#c2a0bc",
        text: "#dad1db",
        muted: "#9b839f",
        code_background: "#120e16",
        keyword: "#b681a6",
        modifier: "#cc9f89",
        r#type: "#9a9dc6",
        function: "#cfb78f",
        variable: "#d1c8d5",
        property: "#b39dbd",
        string: "#9caf8d",
        number: "#cca07c",
        annotation: "#bc91a8",
        r#macro: "#80b3a8",
        hover: Some("#312439"),
        active: Some("#45304b"),
        heading1: Some("#ddc9d8"),
        heading2: Some("#b991b2"),
        heading3: Some("#b1a1b5"),
    },
    PaletteSeed {
        id: "ocean",
        name: "Ocean",
        is_dark: true,
        background: "#0e1822",
        surface: "#1b2d3d",
        border: "#355066",
        accent: "#69b0cd",
        text: "#d1dee4",
        muted: "#7e99aa",
        code_background: "#0b131b",
        keyword: "#69adcc",
        modifier: "#b18dbd",
        r#type: "#80b0d4",
        function: "#d4b491",
        variable: "#cdd8df",
        property: "#8db3ba",
        string: "#9ebb98",
        number: "#d2a182",
        annotation: "#bca2c5",
        r#macro: "#79b8aa",
        hover: Some("#243b4d"),
        active: Some("#30516a"),
        heading1: Some("#ccdfe7"),
        heading2: Some("#80b4cf"),
        heading3: Some("#a2b8c7"),
    },
    PaletteSeed {
        id: "marple",
        name: "Marple",
        is_dark: true,
        background: "#242021",
        surface: "#34282c",
        border: "#70424c",
        accent: "#ff6766",
        text: "#ffe3b3",
        muted: "#cdb4ab",
        code_background: "#1e1b1d",
        keyword: "#ff6766",
        modifier: "#ca2851",
        r#type: "#9ec8d8",
        function: "#ffb173",
        variable: "#ead9d4",
        property: "#d3b6e6",
        string: "#b7d498",
        number: "#ffe3b3",
        annotation: "#f4bbc9",
        r#macro: "#a0d1c3",
        hover: None,
        active: None,
        heading1: None,
        heading2: None,
        heading3: None,
    },
];

/// Derived accent variables matching `src/lib/themeColors.ts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccentColors {
    pub accent: String,
    pub hover: String,
    pub subtle_bg: String,
    pub on_accent: String,
}

/// Metadata + resolved palette for a built-in theme preset.
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltinTheme {
    pub id: String,
    pub name: String,
    pub mode: String, // "dark" | "light" | "system"
    pub palette: Option<ThemePalette>,
}

/// Normalize `#rgb` or `#rrggbb` to lowercase `#rrggbb`.
pub fn normalize_accent_color(value: &str) -> Option<String> {
    let trimmed = value.trim().to_ascii_lowercase();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => {
            let mut out = String::with_capacity(7);
            out.push('#');
            for ch in hex.chars() {
                out.push(ch);
                out.push(ch);
            }
            Some(out)
        }
        6 => Some(format!("#{hex}")),
        _ => None,
    }
}

/// Parse `#rgb`, `#rrggbb`, `#rrggbbaa`, or `rgba(r, g, b, a)` into GPUI `Rgba`.
pub fn parse_css_color(value: &str) -> Option<Rgba> {
    let trimmed = value.trim();
    if let Some(hex) = trimmed.strip_prefix('#') {
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let (r, g, b, a) = match hex.len() {
            3 => (
                u8::from_str_radix(&hex[0..1], 16).ok()? * 17,
                u8::from_str_radix(&hex[1..2], 16).ok()? * 17,
                u8::from_str_radix(&hex[2..3], 16).ok()? * 17,
                255,
            ),
            6 => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
                255,
            ),
            8 => (
                u8::from_str_radix(&hex[0..2], 16).ok()?,
                u8::from_str_radix(&hex[2..4], 16).ok()?,
                u8::from_str_radix(&hex[4..6], 16).ok()?,
                u8::from_str_radix(&hex[6..8], 16).ok()?,
            ),
            _ => return None,
        };
        return Some(Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        });
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(inner) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        if parts.len() == 3 || parts.len() == 4 {
            let r = parts[0].parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
            let g = parts[1].parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
            let b = parts[2].parse::<f32>().ok()?.clamp(0.0, 255.0) / 255.0;
            let a = if parts.len() == 4 {
                parts[3].parse::<f32>().ok()?.clamp(0.0, 1.0)
            } else {
                1.0
            };
            return Some(Rgba { r, g, b, a });
        }
    }
    match lower.as_str() {
        "black" => Some(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        }),
        "white" => Some(Rgba {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        }),
        "transparent" => Some(Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        }),
        _ => None,
    }
}

pub fn hsla_from_css(value: &str, fallback: Hsla) -> Hsla {
    parse_css_color(value).map(Hsla::from).unwrap_or(fallback)
}

fn hex_channels(hex: &str) -> [u8; 3] {
    let norm = normalize_accent_color(hex).unwrap_or_else(|| "#000000".into());
    [
        u8::from_str_radix(&norm[1..3], 16).unwrap_or(0),
        u8::from_str_radix(&norm[3..5], 16).unwrap_or(0),
        u8::from_str_radix(&norm[5..7], 16).unwrap_or(0),
    ]
}

pub fn mix_hex(first: &str, second: &str, weight: f32) -> String {
    let a = hex_channels(first);
    let b = hex_channels(second);
    let w = weight.clamp(0.0, 1.0);
    let ch = |i: usize| {
        (a[i] as f32 + (b[i] as f32 - a[i] as f32) * w)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    format!("#{:02x}{:02x}{:02x}", ch(0), ch(1), ch(2))
}

pub fn relative_luminance(hex: &str) -> f32 {
    let [r, g, b] = hex_channels(hex);
    let lin = |channel: u8| -> f32 {
        let ratio = channel as f32 / 255.0;
        if ratio <= 0.04045 {
            ratio / 12.92
        } else {
            ((ratio + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

pub fn contrast_ratio(first: &str, second: &str) -> f32 {
    let a = relative_luminance(first);
    let b = relative_luminance(second);
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Adjust `color` toward white (dark mode) or black (light mode) in 1% steps until WCAG contrast >= 4.5.
pub fn readable(color: &str, backgrounds: &[&str], is_dark: bool) -> String {
    let target = if is_dark { "#ffffff" } else { "#000000" };
    for step in 0..=100 {
        let adjusted = mix_hex(color, target, step as f32 / 100.0);
        if backgrounds
            .iter()
            .all(|bg| contrast_ratio(&adjusted, bg) >= 4.5)
        {
            return adjusted;
        }
    }
    target.to_string()
}

pub fn accent_color_variables(value: Option<&str>, is_dark: bool) -> Option<AccentColors> {
    let hex = normalize_accent_color(value?)?;
    let [r, g, b] = hex_channels(&hex);
    let lum = relative_luminance(&hex);
    let hover_target = if is_dark { "#ffffff" } else { "#000000" };
    Some(AccentColors {
        accent: hex.clone(),
        hover: mix_hex(&hex, hover_target, 0.12),
        subtle_bg: format!("rgba({r}, {g}, {b}, 0.12)"),
        on_accent: if lum > 0.179 {
            "#000000".into()
        } else {
            "#ffffff".into()
        },
    })
}

pub fn default_code_colors(is_dark: bool) -> CodeColors {
    if is_dark {
        CodeColors {
            text: Some("#e6e3dd".into()),
            background: Some("#22201e".into()),
            keyword: Some("#d798c6".into()),
            modifier: Some("#e891bd".into()),
            r#type: Some("#7fbfdf".into()),
            function: Some("#e5c07b".into()),
            variable: Some("#c2a7ec".into()),
            property: Some("#b5c5ec".into()),
            string: Some("#a8c97b".into()),
            number: Some("#e8b86e".into()),
            comment: Some("#a4a098".into()),
            annotation: Some("#d6bc80".into()),
            r#macro: Some("#76c7ba".into()),
            line_number: Some("#a39f96".into()),
            active_line_number: Some(DEFAULT_DARK_ACCENT.into()),
        }
    } else {
        CodeColors {
            text: Some("#191919".into()),
            background: Some("#f4f1ea".into()),
            keyword: Some("#8a286b".into()),
            modifier: Some("#813994".into()),
            r#type: Some("#185c88".into()),
            function: Some("#795514".into()),
            variable: Some("#6b3999".into()),
            property: Some("#355b96".into()),
            string: Some("#3b6622".into()),
            number: Some("#8f540f".into()),
            comment: Some("#6d6a65".into()),
            annotation: Some("#806015".into()),
            r#macro: Some("#17695e".into()),
            line_number: Some("#706b64".into()),
            active_line_number: Some(DEFAULT_LIGHT_ACCENT.into()),
        }
    }
}

pub fn default_interface_colors(is_dark: bool) -> ThemeColors {
    if is_dark {
        ThemeColors {
            background: Some(DEFAULT_DARK_BG.into()),
            surface: Some(DEFAULT_DARK_SURFACE.into()),
            border: Some(DEFAULT_DARK_BORDER.into()),
            text: Some(DEFAULT_DARK_TEXT.into()),
            secondary_text: Some(DEFAULT_DARK_SECONDARY.into()),
            hover: Some(DEFAULT_DARK_HOVER_SOLID.into()),
            active: Some(DEFAULT_DARK_ACTIVE.into()),
        }
    } else {
        ThemeColors {
            background: Some(DEFAULT_LIGHT_BG.into()),
            surface: Some(DEFAULT_LIGHT_SURFACE.into()),
            border: Some(DEFAULT_LIGHT_BORDER.into()),
            text: Some(DEFAULT_LIGHT_TEXT.into()),
            secondary_text: Some(DEFAULT_LIGHT_SECONDARY.into()),
            hover: Some(DEFAULT_LIGHT_HOVER_SOLID.into()),
            active: Some(DEFAULT_LIGHT_ACTIVE.into()),
        }
    }
}

fn palette_from_seed(seed: &PaletteSeed) -> ThemePalette {
    let dark = seed.is_dark;
    let surfaces = [seed.background, seed.surface];
    let accent = readable(seed.accent, &surfaces, dark);
    let text = readable(seed.text, &surfaces, dark);
    let muted = readable(seed.muted, &surfaces, dark);
    let code_bg = [seed.code_background];
    let bg = [seed.background];
    let token = |v: &str| readable(v, &code_bg, dark);

    let mut note = BTreeMap::new();
    note.insert("colorBody".into(), text.clone());
    note.insert(
        "colorH1".into(),
        readable(seed.heading1.unwrap_or(seed.accent), &bg, dark),
    );
    note.insert(
        "colorH2".into(),
        readable(seed.heading2.unwrap_or(seed.r#type), &bg, dark),
    );
    note.insert(
        "colorH3".into(),
        readable(seed.heading3.unwrap_or(seed.function), &bg, dark),
    );
    note.insert("colorH4".into(), readable(seed.muted, &bg, dark));
    note.insert("colorCodeText".into(), token(seed.accent));
    note.insert("colorCodeBg".into(), seed.code_background.to_string());
    note.insert("colorLink".into(), readable(seed.r#type, &bg, dark));
    note.insert("colorLinkHover".into(), readable(seed.accent, &bg, dark));

    ThemePalette {
        mode: if dark { "dark".into() } else { "light".into() },
        accent: accent.clone(),
        selection: mix_hex(seed.surface, &accent, 0.3),
        note,
        code: CodeColors {
            text: Some(token(seed.text)),
            background: Some(seed.code_background.to_string()),
            keyword: Some(token(seed.keyword)),
            modifier: Some(token(seed.modifier)),
            r#type: Some(token(seed.r#type)),
            function: Some(token(seed.function)),
            variable: Some(token(seed.variable)),
            property: Some(token(seed.property)),
            string: Some(token(seed.string)),
            number: Some(token(seed.number)),
            comment: Some(token(seed.muted)),
            annotation: Some(token(seed.annotation)),
            r#macro: Some(token(seed.r#macro)),
            line_number: Some(token(seed.muted)),
            active_line_number: Some(token(seed.accent)),
        },
        interface: ThemeColors {
            background: Some(seed.background.to_string()),
            surface: Some(seed.surface.to_string()),
            border: Some(seed.border.to_string()),
            text: Some(text),
            secondary_text: Some(muted),
            hover: Some(
                seed.hover
                    .map(str::to_string)
                    .unwrap_or_else(|| mix_hex(seed.surface, &accent, 0.1)),
            ),
            active: Some(
                seed.active
                    .map(str::to_string)
                    .unwrap_or_else(|| mix_hex(seed.surface, &accent, 0.18)),
            ),
        },
    }
}

/// Returns all 21 built-in theme entries (`default:dark`, `default:light`, `default:system`, + 18 inspired presets).
pub fn builtin_themes() -> Vec<BuiltinTheme> {
    let mut themes = Vec::with_capacity(BUILTIN_THEME_COUNT);
    themes.push(BuiltinTheme {
        id: "default:dark".into(),
        name: "Default Dark".into(),
        mode: "dark".into(),
        palette: Some(capture_theme(
            &Settings {
                theme: "dark".into(),
                font_scale: 1.0,
                ..Default::default()
            },
            true,
        )),
    });
    themes.push(BuiltinTheme {
        id: "default:light".into(),
        name: "Default Light".into(),
        mode: "light".into(),
        palette: Some(capture_theme(
            &Settings {
                theme: "light".into(),
                font_scale: 1.0,
                ..Default::default()
            },
            false,
        )),
    });
    themes.push(BuiltinTheme {
        id: "default:system".into(),
        name: "Follow system".into(),
        mode: "system".into(),
        palette: None,
    });
    for seed in INSPIRED_SEEDS {
        themes.push(BuiltinTheme {
            id: format!("default:{}", seed.id),
            name: seed.name.into(),
            mode: if seed.is_dark {
                "dark".into()
            } else {
                "light".into()
            },
            palette: Some(palette_from_seed(seed)),
        });
    }
    themes
}

pub fn capture_theme(settings: &Settings, is_dark: bool) -> ThemePalette {
    let def_code = default_code_colors(is_dark);
    let def_ui = default_interface_colors(is_dark);
    let def_accent = if is_dark {
        DEFAULT_DARK_ACCENT
    } else {
        DEFAULT_LIGHT_ACCENT
    };
    let def_text = if is_dark {
        DEFAULT_DARK_TEXT
    } else {
        DEFAULT_LIGHT_TEXT
    };
    let def_sec = if is_dark {
        DEFAULT_DARK_SECONDARY
    } else {
        DEFAULT_LIGHT_SECONDARY
    };
    let def_link = if is_dark {
        DEFAULT_DARK_LINK
    } else {
        DEFAULT_LIGHT_LINK
    };
    let def_link_hover = if is_dark {
        DEFAULT_DARK_LINK_HOVER
    } else {
        DEFAULT_LIGHT_LINK_HOVER
    };
    let def_code_bg = if is_dark {
        DEFAULT_DARK_SURFACE
    } else {
        DEFAULT_LIGHT_SURFACE
    };
    let def_hover = if is_dark {
        DEFAULT_DARK_HOVER
    } else {
        DEFAULT_LIGHT_HOVER
    };

    let accent = settings
        .color_accent
        .clone()
        .unwrap_or_else(|| def_accent.into());
    let body = settings
        .color_body
        .clone()
        .unwrap_or_else(|| def_text.into());
    let ui = settings.theme_colors.as_ref();
    let code = settings.code_colors.as_ref();

    let mut note = BTreeMap::new();
    note.insert("colorBody".into(), body.clone());
    note.insert(
        "colorH1".into(),
        settings.color_h1.clone().unwrap_or_else(|| body.clone()),
    );
    note.insert(
        "colorH2".into(),
        settings.color_h2.clone().unwrap_or_else(|| body.clone()),
    );
    note.insert(
        "colorH3".into(),
        settings.color_h3.clone().unwrap_or_else(|| body.clone()),
    );
    note.insert(
        "colorH4".into(),
        settings
            .color_h4
            .clone()
            .or_else(|| ui.and_then(|u| u.secondary_text.clone()))
            .unwrap_or_else(|| def_sec.into()),
    );
    note.insert(
        "colorCodeText".into(),
        settings
            .color_code_text
            .clone()
            .unwrap_or_else(|| accent.clone()),
    );
    note.insert(
        "colorCodeBg".into(),
        settings
            .color_code_bg
            .clone()
            .or_else(|| ui.and_then(|u| u.surface.clone()))
            .unwrap_or_else(|| def_code_bg.into()),
    );
    note.insert(
        "colorLink".into(),
        settings
            .color_link
            .clone()
            .unwrap_or_else(|| def_link.into()),
    );
    note.insert(
        "colorLinkHover".into(),
        settings
            .color_link_hover
            .clone()
            .unwrap_or_else(|| def_link_hover.into()),
    );

    let pick = |a: Option<&String>, b: Option<&String>| a.cloned().or_else(|| b.cloned());
    ThemePalette {
        mode: if is_dark {
            "dark".into()
        } else {
            "light".into()
        },
        accent: accent.clone(),
        selection: settings
            .color_selection
            .clone()
            .unwrap_or_else(|| DEFAULT_SELECTION.into()),
        note,
        code: CodeColors {
            text: pick(code.and_then(|c| c.text.as_ref()), def_code.text.as_ref()),
            background: pick(
                code.and_then(|c| c.background.as_ref()),
                def_code.background.as_ref(),
            ),
            keyword: pick(
                code.and_then(|c| c.keyword.as_ref()),
                def_code.keyword.as_ref(),
            ),
            modifier: pick(
                code.and_then(|c| c.modifier.as_ref()),
                def_code.modifier.as_ref(),
            ),
            r#type: pick(
                code.and_then(|c| c.r#type.as_ref()),
                def_code.r#type.as_ref(),
            ),
            function: pick(
                code.and_then(|c| c.function.as_ref()),
                def_code.function.as_ref(),
            ),
            variable: pick(
                code.and_then(|c| c.variable.as_ref()),
                def_code.variable.as_ref(),
            ),
            property: pick(
                code.and_then(|c| c.property.as_ref()),
                def_code.property.as_ref(),
            ),
            string: pick(
                code.and_then(|c| c.string.as_ref()),
                def_code.string.as_ref(),
            ),
            number: pick(
                code.and_then(|c| c.number.as_ref()),
                def_code.number.as_ref(),
            ),
            comment: pick(
                code.and_then(|c| c.comment.as_ref()),
                def_code.comment.as_ref(),
            ),
            annotation: pick(
                code.and_then(|c| c.annotation.as_ref()),
                def_code.annotation.as_ref(),
            ),
            r#macro: pick(
                code.and_then(|c| c.r#macro.as_ref()),
                def_code.r#macro.as_ref(),
            ),
            line_number: pick(
                code.and_then(|c| c.line_number.as_ref()),
                def_code.line_number.as_ref(),
            ),
            active_line_number: code
                .and_then(|c| c.active_line_number.clone())
                .or(Some(accent)),
        },
        interface: ThemeColors {
            background: pick(
                ui.and_then(|u| u.background.as_ref()),
                def_ui.background.as_ref(),
            ),
            surface: pick(ui.and_then(|u| u.surface.as_ref()), def_ui.surface.as_ref()),
            border: pick(ui.and_then(|u| u.border.as_ref()), def_ui.border.as_ref()),
            text: pick(ui.and_then(|u| u.text.as_ref()), def_ui.text.as_ref()),
            secondary_text: pick(
                ui.and_then(|u| u.secondary_text.as_ref()),
                def_ui.secondary_text.as_ref(),
            ),
            hover: ui
                .and_then(|u| u.hover.clone())
                .or_else(|| Some(def_hover.into())),
            active: pick(ui.and_then(|u| u.active.as_ref()), def_ui.active.as_ref()),
        },
    }
}

pub fn apply_palette(settings: &Settings, palette: &ThemePalette, id: &str) -> Settings {
    let mut next = settings.clone();
    next.theme = palette.mode.clone();
    next.active_theme_id = Some(id.to_string());
    next.color_accent = Some(palette.accent.clone());
    next.color_selection = Some(palette.selection.clone());
    next.code_colors = Some(palette.code.clone());
    next.theme_colors = Some(palette.interface.clone());
    next.color_body = palette.note.get("colorBody").cloned();
    next.color_h1 = palette.note.get("colorH1").cloned();
    next.color_h2 = palette.note.get("colorH2").cloned();
    next.color_h3 = palette.note.get("colorH3").cloned();
    next.color_h4 = palette.note.get("colorH4").cloned();
    next.color_code_text = palette.note.get("colorCodeText").cloned();
    next.color_code_bg = palette.note.get("colorCodeBg").cloned();
    next.color_link = palette.note.get("colorLink").cloned();
    next.color_link_hover = palette.note.get("colorLinkHover").cloned();
    next
}

pub fn use_default_theme(settings: &Settings, mode: &str) -> Settings {
    let mut next = settings.clone();
    next.theme = mode.to_string();
    next.active_theme_id = Some(format!("default:{mode}"));
    next.color_accent = None;
    next.color_selection = None;
    next.code_colors = None;
    next.theme_colors = None;
    next.color_body = None;
    next.color_h1 = None;
    next.color_h2 = None;
    next.color_h3 = None;
    next.color_h4 = None;
    next.color_code_text = None;
    next.color_code_bg = None;
    next.color_link = None;
    next.color_link_hover = None;
    next
}

/// Reset settings to defaults while preserving user's `custom_themes` and `custom_fonts`.
pub fn reset_settings_preserving_library(current: &Settings) -> Settings {
    Settings {
        theme: "dark".into(),
        font_scale: DEFAULT_FONT_SCALE,
        custom_themes: current.custom_themes.clone(),
        custom_fonts: current.custom_fonts.clone(),
        ..Default::default()
    }
}

/// Canonical comparison key for effective palette colors (normalizing hex casing & shorthand).
pub fn theme_color_key(palette: &ThemePalette) -> String {
    let norm = |opt: Option<&str>| -> String {
        let Some(v) = opt else {
            return String::new();
        };
        normalize_accent_color(v).unwrap_or_else(|| v.trim().to_ascii_lowercase())
    };
    let entries = [
        ("accent", norm(Some(&palette.accent))),
        ("selection", norm(Some(&palette.selection))),
        (
            "note:colorBody",
            norm(palette.note.get("colorBody").map(String::as_str)),
        ),
        (
            "note:colorH1",
            norm(palette.note.get("colorH1").map(String::as_str)),
        ),
        (
            "note:colorH2",
            norm(palette.note.get("colorH2").map(String::as_str)),
        ),
        (
            "note:colorH3",
            norm(palette.note.get("colorH3").map(String::as_str)),
        ),
        (
            "note:colorH4",
            norm(palette.note.get("colorH4").map(String::as_str)),
        ),
        (
            "note:colorCodeText",
            norm(palette.note.get("colorCodeText").map(String::as_str)),
        ),
        (
            "note:colorCodeBg",
            norm(palette.note.get("colorCodeBg").map(String::as_str)),
        ),
        (
            "note:colorLink",
            norm(palette.note.get("colorLink").map(String::as_str)),
        ),
        (
            "note:colorLinkHover",
            norm(palette.note.get("colorLinkHover").map(String::as_str)),
        ),
        ("code:text", norm(palette.code.text.as_deref())),
        ("code:background", norm(palette.code.background.as_deref())),
        ("code:keyword", norm(palette.code.keyword.as_deref())),
        ("code:modifier", norm(palette.code.modifier.as_deref())),
        ("code:type", norm(palette.code.r#type.as_deref())),
        ("code:function", norm(palette.code.function.as_deref())),
        ("code:variable", norm(palette.code.variable.as_deref())),
        ("code:property", norm(palette.code.property.as_deref())),
        ("code:string", norm(palette.code.string.as_deref())),
        ("code:number", norm(palette.code.number.as_deref())),
        ("code:comment", norm(palette.code.comment.as_deref())),
        ("code:annotation", norm(palette.code.annotation.as_deref())),
        ("code:macro", norm(palette.code.r#macro.as_deref())),
        ("code:lineNumber", norm(palette.code.line_number.as_deref())),
        (
            "code:activeLineNumber",
            norm(palette.code.active_line_number.as_deref()),
        ),
        (
            "ui:background",
            norm(palette.interface.background.as_deref()),
        ),
        ("ui:surface", norm(palette.interface.surface.as_deref())),
        ("ui:border", norm(palette.interface.border.as_deref())),
        ("ui:text", norm(palette.interface.text.as_deref())),
        (
            "ui:secondaryText",
            norm(palette.interface.secondary_text.as_deref()),
        ),
        ("ui:hover", norm(palette.interface.hover.as_deref())),
        ("ui:active", norm(palette.interface.active.as_deref())),
    ];
    serde_json::to_string(&entries.as_slice()).unwrap_or_default()
}

/// Find built-in and custom themes whose normalized colors match `palette`.
pub fn find_duplicate_themes(
    palette: &ThemePalette,
    custom_themes: &[CustomTheme],
) -> Vec<(String, String)> {
    let key = theme_color_key(palette);
    let mut matches = Vec::new();
    for builtin in builtin_themes() {
        if let Some(p) = &builtin.palette
            && theme_color_key(p) == key
        {
            matches.push((builtin.id, builtin.name));
        }
    }
    for custom in custom_themes {
        if !custom.id.starts_with("default:") && theme_color_key(&custom.palette) == key {
            matches.push((custom.id.clone(), custom.name.clone()));
        }
    }
    matches
}

/// Stable sorted JSON key ignoring `null` fields (matching `stableSettingsKey` in `ThemePanel.tsx`).
pub fn stable_settings_key(settings: &Settings) -> String {
    fn canonical(value: serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.into_iter().map(canonical).collect())
            }
            serde_json::Value::Object(map) => {
                let sorted: serde_json::Map<String, serde_json::Value> = map
                    .into_iter()
                    .filter(|(_, v)| !v.is_null())
                    .map(|(k, v)| (k, canonical(v)))
                    .collect::<BTreeMap<_, _>>()
                    .into_iter()
                    .collect();
                serde_json::Value::Object(sorted)
            }
            other => other,
        }
    }
    let val = serde_json::to_value(settings).unwrap_or(serde_json::Value::Null);
    serde_json::to_string(&canonical(val)).unwrap_or_default()
}

pub fn clamp_note_width(value: Option<f32>) -> f32 {
    let v = value.unwrap_or(DEFAULT_NOTE_WIDTH);
    if !v.is_finite() || v <= 0.0 {
        DEFAULT_NOTE_WIDTH
    } else {
        v.clamp(MIN_NOTE_WIDTH, MAX_NOTE_WIDTH)
    }
}

pub fn clamp_tab_width(value: Option<f32>) -> f32 {
    let v = value.unwrap_or(DEFAULT_TAB_WIDTH);
    if !v.is_finite() || v <= 0.0 {
        DEFAULT_TAB_WIDTH
    } else {
        v.clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH)
    }
}

pub fn step_setting_value(
    current: f32,
    default_value: f32,
    min: f32,
    step: f32,
    direction: i32,
) -> f32 {
    let base = if current.is_finite() {
        current
    } else {
        default_value
    };
    let next = (base + direction as f32 * step).max(min);
    ((next as f64) * 1_000_000.0).round() as f32 / 1_000_000.0
}

pub fn effective_is_dark(settings: &Settings, system_is_dark: bool) -> bool {
    match settings.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_is_dark,
    }
}

pub fn resolve_theme_tokens(settings: &Settings, system_is_dark: bool) -> ThemeTokens {
    let is_dark = effective_is_dark(settings, system_is_dark);
    let def_ui = default_interface_colors(is_dark);
    let def_code = default_code_colors(is_dark);
    let def_accent = if is_dark {
        DEFAULT_DARK_ACCENT
    } else {
        DEFAULT_LIGHT_ACCENT
    };
    let accent = settings
        .color_accent
        .as_deref()
        .and_then(normalize_accent_color)
        .unwrap_or_else(|| def_accent.to_string());

    let ui = settings.theme_colors.as_ref();
    let code = settings.code_colors.as_ref();
    let merge = |override_val: Option<&String>, default_val: Option<&String>| {
        override_val.cloned().or_else(|| default_val.cloned())
    };

    ThemeTokens {
        is_dark,
        accent: accent.clone(),
        selection: settings
            .color_selection
            .clone()
            .unwrap_or_else(|| DEFAULT_SELECTION.into()),
        interface: ThemeColors {
            background: merge(
                ui.and_then(|u| u.background.as_ref()),
                def_ui.background.as_ref(),
            ),
            surface: merge(ui.and_then(|u| u.surface.as_ref()), def_ui.surface.as_ref()),
            border: merge(ui.and_then(|u| u.border.as_ref()), def_ui.border.as_ref()),
            text: merge(ui.and_then(|u| u.text.as_ref()), def_ui.text.as_ref()),
            secondary_text: merge(
                ui.and_then(|u| u.secondary_text.as_ref()),
                def_ui.secondary_text.as_ref(),
            ),
            hover: ui.and_then(|u| u.hover.clone()).or_else(|| {
                Some(
                    if is_dark {
                        DEFAULT_DARK_HOVER
                    } else {
                        DEFAULT_LIGHT_HOVER
                    }
                    .into(),
                )
            }),
            active: merge(ui.and_then(|u| u.active.as_ref()), def_ui.active.as_ref()),
        },
        code: CodeColors {
            text: merge(code.and_then(|c| c.text.as_ref()), def_code.text.as_ref()),
            background: merge(
                code.and_then(|c| c.background.as_ref()),
                def_code.background.as_ref(),
            ),
            keyword: merge(
                code.and_then(|c| c.keyword.as_ref()),
                def_code.keyword.as_ref(),
            ),
            modifier: merge(
                code.and_then(|c| c.modifier.as_ref()),
                def_code.modifier.as_ref(),
            ),
            r#type: merge(
                code.and_then(|c| c.r#type.as_ref()),
                def_code.r#type.as_ref(),
            ),
            function: merge(
                code.and_then(|c| c.function.as_ref()),
                def_code.function.as_ref(),
            ),
            variable: merge(
                code.and_then(|c| c.variable.as_ref()),
                def_code.variable.as_ref(),
            ),
            property: merge(
                code.and_then(|c| c.property.as_ref()),
                def_code.property.as_ref(),
            ),
            string: merge(
                code.and_then(|c| c.string.as_ref()),
                def_code.string.as_ref(),
            ),
            number: merge(
                code.and_then(|c| c.number.as_ref()),
                def_code.number.as_ref(),
            ),
            comment: merge(
                code.and_then(|c| c.comment.as_ref()),
                def_code.comment.as_ref(),
            ),
            annotation: merge(
                code.and_then(|c| c.annotation.as_ref()),
                def_code.annotation.as_ref(),
            ),
            r#macro: merge(
                code.and_then(|c| c.r#macro.as_ref()),
                def_code.r#macro.as_ref(),
            ),
            line_number: merge(
                code.and_then(|c| c.line_number.as_ref()),
                def_code.line_number.as_ref(),
            ),
            active_line_number: code
                .and_then(|c| c.active_line_number.clone())
                .or(Some(accent)),
        },
        font_body: settings.font_body.clone().filter(|s| !s.trim().is_empty()),
        font_mono: settings.font_mono.clone().filter(|s| !s.trim().is_empty()),
        font_scale: if settings.font_scale.is_finite() && settings.font_scale > 0.0 {
            settings.font_scale
        } else {
            DEFAULT_FONT_SCALE
        },
        line_height: settings
            .line_height
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(DEFAULT_LINE_HEIGHT),
        note_width: clamp_note_width(settings.note_width),
        tab_width: clamp_tab_width(settings.tab_width),
        note_layout_wide: settings.note_layout.as_deref() == Some("wide"),
    }
}

pub fn startup_theme_snapshot(settings: &Settings) -> StartupThemeSnapshot {
    StartupThemeSnapshot {
        theme: Some(settings.theme.clone()),
        background: settings
            .theme_colors
            .as_ref()
            .and_then(|c| c.background.clone()),
        surface: settings
            .theme_colors
            .as_ref()
            .and_then(|c| c.surface.clone()),
        text: settings.theme_colors.as_ref().and_then(|c| c.text.clone()),
        secondary_text: settings
            .theme_colors
            .as_ref()
            .and_then(|c| c.secondary_text.clone()),
        accent: settings.color_accent.clone(),
        font_scale: Some(settings.font_scale),
        note_layout: settings.note_layout.clone(),
        note_width: settings.note_width,
        tab_width: settings.tab_width,
    }
}

/// Resolved editor gutter/canvas and table surface colors derived from `ThemeTokens`.
/// Guarantees that the code editor line-number gutter seamlessly matches the editor canvas
/// and GFM tables inherit themed header/zebra/hover/border tokens across all dark & light themes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedEditorTableColors {
    pub editor_background: Hsla,
    pub editor_gutter_background: Hsla,
    pub editor_foreground: Hsla,
    pub editor_line_number: Hsla,
    pub editor_active_line_number: Hsla,
    pub editor_active_line: Hsla,
    pub table: Hsla,
    pub table_head: Hsla,
    pub table_head_foreground: Hsla,
    pub table_even: Hsla,
    pub table_hover: Hsla,
    pub table_active: Hsla,
    pub table_row_border: Hsla,
}

fn mix_hsla_opaque(base: Hsla, overlay: Hsla, weight: f32) -> Hsla {
    let t = weight.clamp(0.0, 1.0);
    let b: Rgba = base.into();
    let o: Rgba = overlay.into();
    Rgba {
        r: b.r + (o.r - b.r) * t,
        g: b.g + (o.g - b.g) * t,
        b: b.b + (o.b - b.b) * t,
        a: 1.0,
    }
    .into()
}

/// Compute WCAG 2.1 relative luminance (`0.0..=1.0`) from an `Rgba` color.
fn rgba_relative_luminance(rgba: Rgba) -> f32 {
    let lin = |c: f32| -> f32 {
        let ratio = c.clamp(0.0, 1.0);
        if ratio <= 0.04045 {
            ratio / 12.92
        } else {
            ((ratio + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgba.r) + 0.7152 * lin(rgba.g) + 0.0722 * lin(rgba.b)
}

/// Compute WCAG 2.1 contrast ratio (`1.0..=21.0`) between two opaque `Hsla` colors.
pub fn hsla_contrast_ratio(first: Hsla, second: Hsla) -> f32 {
    let a = rgba_relative_luminance(first.to_rgb());
    let b = rgba_relative_luminance(second.to_rgb());
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Resolve a selection highlight color that guarantees strong text readability (`>= 4.5:1`
/// WCAG contrast for `fg` over the composited selection) and clear visibility against `bg`
/// across all dark, light, built-in, and custom themes.
pub fn resolve_readable_selection_color(
    selection_css: &str,
    bg: Hsla,
    fg: Hsla,
    accent: Hsla,
    is_dark: bool,
) -> Hsla {
    const MIN_TEXT_CONTRAST: f32 = 4.5;
    const MIN_BG_CONTRAST: f32 = 1.18;

    let evaluate = |candidate: Hsla| -> (f32, f32) {
        let composited = mix_hsla_opaque(bg, candidate, candidate.a);
        (
            hsla_contrast_ratio(composited, fg),
            hsla_contrast_ratio(composited, bg),
        )
    };

    let tune_alpha = |base: Hsla, alphas: &[f32]| -> Option<Hsla> {
        for &alpha in alphas {
            let candidate = base.alpha(alpha);
            let (text_cr, bg_cr) = evaluate(candidate);
            if text_cr >= MIN_TEXT_CONTRAST && bg_cr >= MIN_BG_CONTRAST {
                return Some(candidate);
            }
        }
        None
    };

    let trimmed = selection_css.trim();
    // Legacy `DEFAULT_SELECTION` ("#d7d4f0") is an opaque light-mode pastel lavender;
    // on dark themes derive a crisp translucent accent tint instead so light text stays legible.
    if trimmed.eq_ignore_ascii_case(DEFAULT_SELECTION) {
        if is_dark {
            if let Some(sel) = tune_alpha(accent, &[0.36, 0.32, 0.42, 0.28, 0.24, 0.48]) {
                return sel;
            }
        } else {
            let raw = hsla_from_css(trimmed, accent.alpha(0.30));
            if let Some(sel) = tune_alpha(raw, &[0.72, 0.64, 0.56, 0.80, 0.46]) {
                return sel;
            }
        }
    }

    let raw = hsla_from_css(trimmed, accent.alpha(0.34));
    if raw.a < 0.99 {
        let (text_cr, bg_cr) = evaluate(raw);
        if text_cr >= MIN_TEXT_CONTRAST && bg_cr >= MIN_BG_CONTRAST {
            return raw;
        }
        if let Some(sel) = tune_alpha(raw, &[0.36, 0.30, 0.44, 0.24, 0.54, 0.20]) {
            return sel;
        }
    } else {
        // Opaque hex selection color (e.g., inspired themes' `mix_hex(surface, accent, 0.3)`
        // or user custom hex): distinguish pre-mixed subtle tints from high-contrast colors so
        // subtle tints stay clearly visible while bright colors become readable overlays.
        let raw_bg_contrast = hsla_contrast_ratio(raw, bg);
        let candidate_alphas: &[f32] = if raw_bg_contrast < 2.2 {
            &[0.82, 0.72, 0.62, 0.50, 0.40, 0.32]
        } else {
            &[0.36, 0.32, 0.28, 0.42, 0.24, 0.20, 0.50]
        };
        if let Some(sel) = tune_alpha(raw, candidate_alphas) {
            return sel;
        }
    }

    // Fallback: accent-tinted translucent selection guaranteed to stay readable and visible.
    let accent_alphas: &[f32] = if is_dark {
        &[0.36, 0.30, 0.44, 0.24, 0.52, 0.20]
    } else {
        &[0.28, 0.34, 0.22, 0.42, 0.18, 0.50]
    };
    if let Some(sel) = tune_alpha(accent, accent_alphas) {
        return sel;
    }

    // Ultimate neutral contrast fallback (handles pathological custom themes where fg/bg/accent collide).
    let neutral = if is_dark {
        hsla(0.60, 0.55, 0.55, 0.34)
    } else {
        hsla(0.60, 0.65, 0.55, 0.26)
    };
    tune_alpha(neutral, &[0.34, 0.28, 0.22, 0.42]).unwrap_or(neutral)
}

/// Resolve unified code-editor canvas/gutter colors and themed table colors from `ThemeTokens`.
pub fn resolve_editor_and_table_colors(tokens: &ThemeTokens) -> ResolvedEditorTableColors {
    let bg = tokens
        .interface
        .background
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_BG
        } else {
            DEFAULT_LIGHT_BG
        });
    let surface = tokens
        .interface
        .surface
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_SURFACE
        } else {
            DEFAULT_LIGHT_SURFACE
        });
    let border = tokens
        .interface
        .border
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_BORDER
        } else {
            DEFAULT_LIGHT_BORDER
        });
    let text = tokens
        .interface
        .text
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_TEXT
        } else {
            DEFAULT_LIGHT_TEXT
        });
    let muted = tokens
        .interface
        .secondary_text
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_SECONDARY
        } else {
            DEFAULT_LIGHT_SECONDARY
        });
    let active = tokens
        .interface
        .active
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_ACTIVE
        } else {
            DEFAULT_LIGHT_ACTIVE
        });
    let hover = tokens
        .interface
        .hover
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_HOVER_SOLID
        } else {
            DEFAULT_LIGHT_HOVER_SOLID
        });

    let bg_c = hsla_from_css(bg, hsla(0.0, 0.0, 0.1, 1.0));
    let surface_c = hsla_from_css(surface, bg_c);
    let border_c = hsla_from_css(border, surface_c);
    let text_c = hsla_from_css(text, hsla(0.0, 0.0, 0.9, 1.0));
    let muted_c = hsla_from_css(muted, text_c);
    let active_c = hsla_from_css(active, surface_c);
    let hover_raw = hsla_from_css(hover, active_c);
    let hover_opaque = if hover_raw.a < 0.99 {
        mix_hsla_opaque(bg_c, hover_raw, hover_raw.a)
    } else {
        hover_raw
    };
    let table_even = mix_hsla_opaque(bg_c, surface_c, if tokens.is_dark { 0.42 } else { 0.55 });
    let editor_active_line =
        mix_hsla_opaque(bg_c, surface_c, if tokens.is_dark { 0.48 } else { 0.52 });

    ResolvedEditorTableColors {
        editor_background: bg_c,
        editor_gutter_background: bg_c,
        editor_foreground: text_c,
        editor_line_number: muted_c,
        editor_active_line_number: text_c,
        editor_active_line,
        table: bg_c,
        table_head: surface_c,
        table_head_foreground: text_c,
        table_even,
        table_hover: hover_opaque,
        table_active: active_c,
        table_row_border: border_c,
    }
}

/// Synchronize resolved `ThemeTokens` directly into `gpui_kit::component::Theme`.
pub fn apply_theme_to_gpui(tokens: &ThemeTokens, cx: &mut App) {
    let mode = if tokens.is_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, None, cx);

    let resolved_surface = resolve_editor_and_table_colors(tokens);
    let bg = tokens
        .interface
        .background
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_BG
        } else {
            DEFAULT_LIGHT_BG
        });
    let surface = tokens
        .interface
        .surface
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_SURFACE
        } else {
            DEFAULT_LIGHT_SURFACE
        });
    let border = tokens
        .interface
        .border
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_BORDER
        } else {
            DEFAULT_LIGHT_BORDER
        });
    let text = tokens
        .interface
        .text
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_TEXT
        } else {
            DEFAULT_LIGHT_TEXT
        });
    let muted = tokens
        .interface
        .secondary_text
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_SECONDARY
        } else {
            DEFAULT_LIGHT_SECONDARY
        });
    let active = tokens
        .interface
        .active
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_ACTIVE
        } else {
            DEFAULT_LIGHT_ACTIVE
        });
    let hover = tokens
        .interface
        .hover
        .as_deref()
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_HOVER
        } else {
            DEFAULT_LIGHT_HOVER
        });

    let accent_vars = accent_color_variables(Some(&tokens.accent), tokens.is_dark);
    let accent_hex = accent_vars
        .as_ref()
        .map(|a| a.accent.as_str())
        .unwrap_or(&tokens.accent);
    let accent_hover_hex =
        accent_vars
            .as_ref()
            .map(|a| a.hover.as_str())
            .unwrap_or(if tokens.is_dark {
                DEFAULT_DARK_ACCENT_HOVER
            } else {
                DEFAULT_LIGHT_ACCENT_HOVER
            });
    let on_accent_hex = accent_vars
        .as_ref()
        .map(|a| a.on_accent.as_str())
        .unwrap_or(if tokens.is_dark {
            DEFAULT_DARK_ON_ACCENT
        } else {
            DEFAULT_LIGHT_ON_ACCENT
        });
    let danger_hex = if tokens.is_dark {
        DEFAULT_DARK_DANGER
    } else {
        DEFAULT_LIGHT_DANGER
    };
    let warning_hex = if tokens.is_dark {
        DEFAULT_DARK_WARNING
    } else {
        DEFAULT_LIGHT_WARNING
    };
    let success_hex = if tokens.is_dark {
        DEFAULT_DARK_SUCCESS
    } else {
        DEFAULT_LIGHT_SUCCESS
    };
    let link_hex = if tokens.is_dark {
        DEFAULT_DARK_LINK
    } else {
        DEFAULT_LIGHT_LINK
    };
    let link_hover_hex = if tokens.is_dark {
        DEFAULT_DARK_LINK_HOVER
    } else {
        DEFAULT_LIGHT_LINK_HOVER
    };

    let bg_c = hsla_from_css(bg, hsla(0.0, 0.0, 0.1, 1.0));
    let surface_c = hsla_from_css(surface, bg_c);
    let border_c = hsla_from_css(border, surface_c);
    let text_c = hsla_from_css(text, hsla(0.0, 0.0, 0.9, 1.0));
    let muted_c = hsla_from_css(muted, text_c);
    let active_c = hsla_from_css(active, surface_c);
    let hover_c = hsla_from_css(hover, active_c);
    let accent_c = hsla_from_css(accent_hex, hsla(0.05, 0.7, 0.6, 1.0));
    let accent_hover_c = hsla_from_css(accent_hover_hex, accent_c);
    let on_accent_c = hsla_from_css(on_accent_hex, bg_c);
    let selection_c =
        resolve_readable_selection_color(&tokens.selection, bg_c, text_c, accent_c, tokens.is_dark);
    let danger_c = hsla_from_css(danger_hex, hsla(0.02, 0.75, 0.58, 1.0));
    let warning_c = hsla_from_css(warning_hex, hsla(0.11, 0.75, 0.52, 1.0));
    let success_c = hsla_from_css(success_hex, hsla(0.4, 0.4, 0.52, 1.0));
    let link_c = hsla_from_css(link_hex, accent_c);
    let link_hover_c = hsla_from_css(link_hover_hex, link_c);

    Theme::update(cx, |theme| {
        theme.colors.background = bg_c;
        theme.colors.foreground = text_c;
        theme.colors.border = border_c;
        theme.colors.input = border_c;
        theme.colors.caret = text_c;
        theme.colors.ring = accent_c;
        theme.colors.accent = accent_c.alpha(0.14);
        theme.colors.accent_foreground = accent_c;
        theme.colors.primary = accent_c;
        theme.colors.primary_hover = accent_hover_c;
        theme.colors.primary_active = accent_hover_c;
        theme.colors.primary_foreground = on_accent_c;
        theme.colors.secondary = surface_c;
        theme.colors.secondary_hover = hover_c;
        theme.colors.secondary_active = active_c;
        theme.colors.secondary_foreground = text_c;
        theme.colors.muted = surface_c;
        theme.colors.muted_foreground = muted_c;
        theme.colors.popover = surface_c;
        theme.colors.popover_foreground = text_c;
        theme.colors.sidebar = surface_c;
        theme.colors.sidebar_border = border_c;
        theme.colors.sidebar_foreground = text_c;
        theme.colors.sidebar_accent = accent_c.alpha(0.14);
        theme.colors.sidebar_accent_foreground = accent_c;
        theme.colors.sidebar_primary = accent_c;
        theme.colors.sidebar_primary_foreground = on_accent_c;
        theme.colors.list = bg_c;
        theme.colors.list_hover = hover_c;
        theme.colors.list_active = active_c;
        theme.colors.list_active_border = accent_c;
        theme.colors.list_head = surface_c;
        theme.colors.table = resolved_surface.table;
        theme.colors.table_head = resolved_surface.table_head;
        theme.colors.table_head_foreground = resolved_surface.table_head_foreground;
        theme.colors.table_foot = resolved_surface.table_head;
        theme.colors.table_foot_foreground = muted_c;
        theme.colors.table_even = resolved_surface.table_even;
        theme.colors.table_hover = resolved_surface.table_hover;
        theme.colors.table_active = resolved_surface.table_active;
        theme.colors.table_active_border = accent_c;
        theme.colors.table_row_border = resolved_surface.table_row_border;
        theme.colors.selection = selection_c;
        theme.colors.danger = danger_c;
        theme.colors.danger_hover = danger_c;
        theme.colors.danger_active = danger_c;
        theme.colors.danger_foreground = on_accent_c;
        theme.colors.warning = warning_c;
        theme.colors.warning_hover = warning_c;
        theme.colors.warning_active = warning_c;
        theme.colors.warning_foreground = on_accent_c;
        theme.colors.success = success_c;
        theme.colors.success_hover = success_c;
        theme.colors.success_active = success_c;
        theme.colors.success_foreground = on_accent_c;
        theme.colors.link = link_c;
        theme.colors.link_hover = link_hover_c;
        theme.colors.link_active = link_hover_c;
        theme.colors.tab_bar = surface_c;
        theme.colors.tab_active = bg_c;
        theme.colors.tab_active_foreground = text_c;
        theme.colors.tab_foreground = muted_c;
        theme.colors.slider_bar = accent_c;
        theme.colors.slider_thumb = accent_c;
        theme.colors.switch = border_c;
        theme.colors.switch_thumb = text_c;
        theme.colors.overlay = hsla(0.0, 0.0, 0.0, 0.48);
        theme.colors.chart_1 = accent_c;
        theme.colors.chart_2 = link_c;
        theme.colors.chart_3 = success_c;
        theme.colors.chart_4 = warning_c;
        theme.colors.chart_5 = danger_c;
        theme.colors.chart_grid = border_c;
        theme.font_size = px((14.0 * tokens.font_scale).clamp(9.0, 40.0));
        if let Some(body) = &tokens.font_body {
            theme.font_family = SharedString::from(body.clone());
        }
        if let Some(mono) = &tokens.font_mono {
            theme.mono_font_family = SharedString::from(mono.clone());
        }

        // Unify code editor canvas & line-number gutter colors seamlessly with the active theme
        // so dark/light themes never show gpui-component's bluish-gray default gutter strip.
        let mut hl_theme = (*theme.highlight_theme).clone();
        hl_theme.style.editor_background = Some(resolved_surface.editor_background);
        hl_theme.style.editor_gutter_background = Some(resolved_surface.editor_gutter_background);
        hl_theme.style.editor_foreground = Some(resolved_surface.editor_foreground);
        hl_theme.style.editor_line_number = Some(resolved_surface.editor_line_number);
        hl_theme.style.editor_active_line_number = Some(resolved_surface.editor_active_line_number);
        hl_theme.style.editor_active_line = Some(resolved_surface.editor_active_line);
        hl_theme.style.editor_invisible = Some(muted_c.alpha(0.35));
        theme.highlight_theme = std::sync::Arc::new(hl_theme);
    });
}

/// Validate settings matching `validateSettings` in `ThemePanel.tsx`.
pub fn validate_settings(settings: &Settings) -> Result<(), String> {
    if !matches!(settings.theme.as_str(), "dark" | "light" | "system") {
        return Err("Choose a supported theme mode.".into());
    }
    if let Some(accent) = settings
        .color_accent
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        && normalize_accent_color(accent).is_none()
    {
        return Err("Accent color must be a hex color, such as #7c3aed.".into());
    }
    let numeric_values: [(&str, Option<f32>); 7] = [
        ("Font scale", Some(settings.font_scale)),
        ("Line height", settings.line_height),
        ("H1 size", settings.size_h1),
        ("H2 size", settings.size_h2),
        ("H3 size", settings.size_h3),
        ("H4 size", settings.size_h4),
        ("Note width", settings.note_width),
    ];
    for (label, value) in numeric_values {
        if let Some(v) = value
            && (!v.is_finite() || v <= 0.0)
        {
            return Err(format!("{label} must be a positive number."));
        }
    }
    let check_color = |opt: Option<&str>| -> Result<(), String> {
        let Some(c) = opt.filter(|s| !s.trim().is_empty()) else {
            return Ok(());
        };
        if parse_css_color(c).is_none() {
            return Err(format!("“{c}” is not a valid color."));
        }
        Ok(())
    };
    for c in [
        settings.color_body.as_deref(),
        settings.color_h1.as_deref(),
        settings.color_h2.as_deref(),
        settings.color_h3.as_deref(),
        settings.color_h4.as_deref(),
        settings.color_code_bg.as_deref(),
        settings.color_code_text.as_deref(),
        settings.color_selection.as_deref(),
        settings.color_link.as_deref(),
        settings.color_link_hover.as_deref(),
    ] {
        check_color(c)?;
    }
    if let Some(code) = &settings.code_colors {
        for c in [
            code.text.as_deref(),
            code.background.as_deref(),
            code.keyword.as_deref(),
            code.modifier.as_deref(),
            code.r#type.as_deref(),
            code.function.as_deref(),
            code.variable.as_deref(),
            code.property.as_deref(),
            code.string.as_deref(),
            code.number.as_deref(),
            code.comment.as_deref(),
            code.annotation.as_deref(),
            code.r#macro.as_deref(),
            code.line_number.as_deref(),
            code.active_line_number.as_deref(),
        ] {
            check_color(c)?;
        }
    }
    if let Some(ui) = &settings.theme_colors {
        for c in [
            ui.background.as_deref(),
            ui.surface.as_deref(),
            ui.border.as_deref(),
            ui.text.as_deref(),
            ui.secondary_text.as_deref(),
            ui.hover.as_deref(),
            ui.active.as_deref(),
        ] {
            check_color(c)?;
        }
    }
    if let Some(fonts) = &settings.custom_fonts {
        for font in fonts {
            if font.family.trim().is_empty() || font.file_name.trim().is_empty() {
                return Err("Each custom font needs a family name and file.".into());
            }
            if font.file_name.contains('/')
                || font.file_name.contains('\\')
                || font.file_name == ".."
            {
                return Err(format!("Invalid font file name: {}", font.file_name));
            }
        }
    }
    Ok(())
}

/// Validate and parse an exported theme JSON file string before staging it in settings draft.
pub fn validate_theme_export_json(raw_json: &str) -> Result<ImportedTheme, String> {
    let imported: ImportedTheme = serde_json::from_str(raw_json)
        .map_err(|error| format!("Failed to parse theme file: {error}"))?;
    validate_settings(&imported.settings)?;
    for font in &imported.fonts {
        if font.file_name.contains('/') || font.file_name.contains('\\') || font.file_name == ".." {
            return Err(format!(
                "Invalid font file name in theme: {}",
                font.file_name
            ));
        }
        let ext = Path::new(&font.file_name)
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        if !matches!(ext.as_str(), "ttf" | "otf" | "woff" | "woff2") {
            return Err(format!(
                "Unsupported font extension in theme: {}",
                font.file_name
            ));
        }
        if font.base64_data.trim().is_empty() {
            return Err(format!("Font '{}' is missing base64 data.", font.file_name));
        }
    }
    Ok(imported)
}

pub fn export_theme_to_file(
    app_data_dir: &Path,
    settings: &Settings,
    dest_path: &Path,
) -> Result<(), String> {
    theme_io::export_theme(app_data_dir, settings, dest_path)
}

pub fn import_theme_from_file(
    app_data_dir: &Path,
    theme_path: &Path,
) -> Result<ImportedTheme, String> {
    let imported = theme_io::import_theme(app_data_dir, theme_path)?;
    validate_settings(&imported.settings)?;
    Ok(imported)
}

/// Load custom fonts from `<app_data_dir>/fonts/` into GPUI's text system.
pub fn load_custom_fonts_into_gpui(
    fonts: &[CustomFont],
    app_data_dir: &Path,
    cx: &mut App,
) -> usize {
    let fonts_dir = font_manager::get_fonts_dir(app_data_dir);
    let mut buffers = Vec::new();
    for font in fonts {
        if font.file_name.contains('/') || font.file_name.contains('\\') || font.file_name == ".." {
            continue;
        }
        let path = fonts_dir.join(&font.file_name);
        if let Ok(bytes) = std::fs::read(path) {
            buffers.push(bytes.into());
        }
    }
    let count = buffers.len();
    if !buffers.is_empty() {
        let _ = cx.text_system().add_fonts(buffers);
    }
    count
}

/// High-level namespace struct providing ergonomic access to the Theme Engine helpers.
pub struct ThemeEngine;

impl ThemeEngine {
    pub fn builtin_themes() -> Vec<BuiltinTheme> {
        builtin_themes()
    }

    pub fn resolve(settings: &Settings, system_is_dark: bool) -> ThemeTokens {
        resolve_theme_tokens(settings, system_is_dark)
    }

    pub fn apply(tokens: &ThemeTokens, cx: &mut App) {
        apply_theme_to_gpui(tokens, cx);
    }

    pub fn validate(settings: &Settings) -> Result<(), String> {
        validate_settings(settings)
    }

    pub fn snapshot(settings: &Settings) -> StartupThemeSnapshot {
        startup_theme_snapshot(settings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_all_21_builtin_themes_with_wcag_contrast() {
        let themes = builtin_themes();
        assert_eq!(themes.len(), BUILTIN_THEME_COUNT);
        assert_eq!(themes[0].id, "default:dark");
        assert_eq!(themes[1].id, "default:light");
        assert_eq!(themes[2].id, "default:system");
        assert!(themes[2].palette.is_none());

        for theme in themes.iter().skip(3) {
            let palette = theme.palette.as_ref().expect("inspired theme has palette");
            let bg = palette.interface.background.as_deref().unwrap();
            let surface = palette.interface.surface.as_deref().unwrap();
            let text = palette.interface.text.as_deref().unwrap();
            let code_bg = palette.code.background.as_deref().unwrap();
            let keyword = palette.code.keyword.as_deref().unwrap();
            assert!(
                contrast_ratio(text, bg) >= 4.5,
                "{}: text/bg contrast {} < 4.5",
                theme.name,
                contrast_ratio(text, bg)
            );
            assert!(
                contrast_ratio(text, surface) >= 4.5,
                "{}: text/surface contrast {} < 4.5",
                theme.name,
                contrast_ratio(text, surface)
            );
            assert!(
                contrast_ratio(keyword, code_bg) >= 4.5,
                "{}: keyword/code_bg contrast {} < 4.5",
                theme.name,
                contrast_ratio(keyword, code_bg)
            );
        }
    }

    #[test]
    fn normalizes_accent_and_computes_on_accent_contrast() {
        assert_eq!(normalize_accent_color(" #ABC "), Some("#aabbcc".into()));
        assert_eq!(normalize_accent_color("#2563EB"), Some("#2563eb".into()));
        assert_eq!(normalize_accent_color("#nope"), None);
        assert_eq!(normalize_accent_color("2563eb"), None);

        let dark_accent = accent_color_variables(Some("#111827"), true).unwrap();
        assert_eq!(dark_accent.on_accent, "#ffffff");
        let light_accent = accent_color_variables(Some("#fde047"), false).unwrap();
        assert_eq!(light_accent.on_accent, "#000000");
        assert!(light_accent.subtle_bg.starts_with("rgba("));
    }

    #[test]
    fn validates_settings_and_theme_json_schema() {
        let mut s = Settings::default();
        assert!(validate_settings(&s).is_ok());

        s.color_accent = Some("#nope".into());
        assert!(validate_settings(&s).is_err());

        s.color_accent = Some("#2563eb".into());
        s.line_height = Some(0.0);
        assert!(validate_settings(&s).is_err());

        s.line_height = Some(1.6);
        s.theme = "neon".into();
        assert!(validate_settings(&s).is_err());

        s.theme = "dark".into();
        s.custom_fonts = Some(vec![CustomFont {
            family: "Bad".into(),
            file_name: "../evil.ttf".into(),
            weight: "400".into(),
            style: "normal".into(),
        }]);
        assert!(validate_settings(&s).is_err());

        let valid_export = serde_json::json!({
            "settings": { "theme": "light", "fontScale": 1.1 },
            "fonts": []
        })
        .to_string();
        assert!(validate_theme_export_json(&valid_export).is_ok());

        let traversal_export = serde_json::json!({
            "settings": { "theme": "dark", "fontScale": 1.0 },
            "fonts": [{
                "family": "X",
                "fileName": "../x.woff2",
                "weight": "400",
                "style": "normal",
                "base64Data": "YQ=="
            }]
        })
        .to_string();
        assert!(validate_theme_export_json(&traversal_export).is_err());
    }

    #[test]
    fn clamps_typography_and_layout_bounds() {
        assert_eq!(clamp_note_width(None), 760.0);
        assert_eq!(clamp_note_width(Some(100.0)), 480.0);
        assert_eq!(clamp_note_width(Some(2000.0)), 1200.0);
        assert_eq!(clamp_note_width(Some(f32::NAN)), 760.0);

        assert_eq!(clamp_tab_width(None), 160.0);
        assert_eq!(clamp_tab_width(Some(20.0)), 100.0);
        assert_eq!(clamp_tab_width(Some(999.0)), 280.0);

        assert_eq!(step_setting_value(1.6, 1.6, 0.1, 0.1, 1), 1.7);
        assert_eq!(step_setting_value(0.1, 1.6, 0.1, 0.1, -1), 0.1);
        assert_eq!(step_setting_value(1.0, 1.0, 0.1, 0.05, 1), 1.05);
    }

    #[test]
    fn detects_duplicate_theme_colors_and_stable_settings_key() {
        let dark_default = Settings {
            theme: "dark".into(),
            font_scale: 1.0,
            ..Default::default()
        };
        let palette = capture_theme(&dark_default, true);
        let dups = find_duplicate_themes(&palette, &[]);
        assert!(dups.iter().any(|(id, _)| id == "default:dark"));

        let reset = reset_settings_preserving_library(&Settings {
            theme: "light".into(),
            font_scale: 1.3,
            custom_themes: Some(vec![CustomTheme {
                id: "c1".into(),
                name: "Mine".into(),
                palette: palette.clone(),
            }]),
            ..Default::default()
        });
        assert_eq!(reset.theme, "dark");
        assert_eq!(reset.font_scale, 1.0);
        assert_eq!(reset.custom_themes.as_ref().map(Vec::len), Some(1));

        let a = Settings {
            theme: "dark".into(),
            font_scale: 1.0,
            line_height: None,
            ..Default::default()
        };
        let b = Settings::default();
        assert_eq!(stable_settings_key(&a), stable_settings_key(&b));
    }

    #[test]
    fn builds_startup_theme_snapshot_and_resolves_dark_light_tokens() {
        let light = Settings {
            theme: "light".into(),
            color_accent: Some("#2563eb".into()),
            font_scale: 1.15,
            note_width: Some(880.0),
            tab_width: Some(200.0),
            note_layout: Some("wide".into()),
            ..Default::default()
        };
        let tokens = resolve_theme_tokens(&light, true);
        assert!(!tokens.is_dark);
        assert_eq!(tokens.accent, "#2563eb");
        assert_eq!(
            tokens.interface.background.as_deref(),
            Some(DEFAULT_LIGHT_BG)
        );
        assert_eq!(tokens.note_width, 880.0);
        assert_eq!(tokens.tab_width, 200.0);
        assert!(tokens.note_layout_wide);

        let snap = startup_theme_snapshot(&light);
        assert_eq!(snap.theme.as_deref(), Some("light"));
        assert_eq!(snap.accent.as_deref(), Some("#2563eb"));
        assert_eq!(snap.tab_width, Some(200.0));
    }

    #[test]
    fn selection_color_preserves_wcag_readability_across_all_builtin_and_custom_themes() {
        // Default dark theme with legacy opaque lavender DEFAULT_SELECTION must NOT wash out light text
        let dark_bg = hsla_from_css(DEFAULT_DARK_BG, hsla(0.0, 0.0, 0.1, 1.0));
        let dark_fg = hsla_from_css(DEFAULT_DARK_TEXT, hsla(0.0, 0.0, 0.9, 1.0));
        let dark_accent = hsla_from_css(DEFAULT_DARK_ACCENT, hsla(0.05, 0.7, 0.6, 1.0));
        let dark_sel = resolve_readable_selection_color(
            DEFAULT_SELECTION,
            dark_bg,
            dark_fg,
            dark_accent,
            true,
        );
        assert!(
            dark_sel.a < 0.90,
            "dark selection must be translucent, got {}",
            dark_sel.a
        );
        let dark_comp = mix_hsla_opaque(dark_bg, dark_sel, dark_sel.a);
        assert!(
            hsla_contrast_ratio(dark_comp, dark_fg) >= 4.5,
            "default dark selection text contrast too low: {}",
            hsla_contrast_ratio(dark_comp, dark_fg)
        );
        assert!(
            hsla_contrast_ratio(dark_comp, dark_bg) >= 1.18,
            "default dark selection not visible against bg: {}",
            hsla_contrast_ratio(dark_comp, dark_bg)
        );

        // Default light theme with DEFAULT_SELECTION
        let light_bg = hsla_from_css(DEFAULT_LIGHT_BG, hsla(0.0, 0.0, 0.98, 1.0));
        let light_fg = hsla_from_css(DEFAULT_LIGHT_TEXT, hsla(0.0, 0.0, 0.1, 1.0));
        let light_accent = hsla_from_css(DEFAULT_LIGHT_ACCENT, hsla(0.05, 0.7, 0.45, 1.0));
        let light_sel = resolve_readable_selection_color(
            DEFAULT_SELECTION,
            light_bg,
            light_fg,
            light_accent,
            false,
        );
        assert!(light_sel.a < 0.90);
        let light_comp = mix_hsla_opaque(light_bg, light_sel, light_sel.a);
        assert!(hsla_contrast_ratio(light_comp, light_fg) >= 4.5);
        assert!(hsla_contrast_ratio(light_comp, light_bg) >= 1.18);

        // Extreme custom opaque selection colors (pure white on dark, pure black on light)
        let extreme_dark =
            resolve_readable_selection_color("#ffffff", dark_bg, dark_fg, dark_accent, true);
        let extreme_dark_comp = mix_hsla_opaque(dark_bg, extreme_dark, extreme_dark.a);
        assert!(hsla_contrast_ratio(extreme_dark_comp, dark_fg) >= 4.5);
        assert!(hsla_contrast_ratio(extreme_dark_comp, dark_bg) >= 1.18);

        let extreme_light =
            resolve_readable_selection_color("#000000", light_bg, light_fg, light_accent, false);
        let extreme_light_comp = mix_hsla_opaque(light_bg, extreme_light, extreme_light.a);
        assert!(hsla_contrast_ratio(extreme_light_comp, light_fg) >= 4.5);
        assert!(hsla_contrast_ratio(extreme_light_comp, light_bg) >= 1.18);

        // All 21 built-in themes (default dark, default light, + all 18 inspired presets)
        for theme in builtin_themes() {
            let Some(palette) = theme.palette.as_ref() else {
                continue;
            };
            let is_dark = palette.mode == "dark";
            let bg = hsla_from_css(
                palette
                    .interface
                    .background
                    .as_deref()
                    .unwrap_or(if is_dark {
                        DEFAULT_DARK_BG
                    } else {
                        DEFAULT_LIGHT_BG
                    }),
                dark_bg,
            );
            let fg = hsla_from_css(
                palette.interface.text.as_deref().unwrap_or(if is_dark {
                    DEFAULT_DARK_TEXT
                } else {
                    DEFAULT_LIGHT_TEXT
                }),
                dark_fg,
            );
            let accent = hsla_from_css(&palette.accent, dark_accent);
            let sel = resolve_readable_selection_color(&palette.selection, bg, fg, accent, is_dark);
            let comp = mix_hsla_opaque(bg, sel, sel.a);
            let fg_cr = hsla_contrast_ratio(comp, fg);
            let bg_cr = hsla_contrast_ratio(comp, bg);
            assert!(
                sel.a < 0.90,
                "{}: selection alpha {} should be < 0.90",
                theme.name,
                sel.a
            );
            assert!(
                fg_cr >= 4.5,
                "{}: selection text contrast {:.2} < 4.5",
                theme.name,
                fg_cr
            );
            assert!(
                bg_cr >= 1.18,
                "{}: selection bg visibility contrast {:.2} < 1.18",
                theme.name,
                bg_cr
            );
        }
    }
}
