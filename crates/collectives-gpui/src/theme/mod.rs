#![allow(clippy::type_complexity)]

//! Theme Engine (21 built-in themes, WCAG contrast derivation, custom JSON import/export)
//! and Settings modal (`Appearance`, `Behavior`, `Templates`) (Wave 2).

pub mod engine;
pub mod settings_view;

pub use engine::{
    AccentColors, BUILTIN_THEME_COUNT, BuiltinTheme, CODE_COLOR_FIELDS, ColorFieldMeta,
    DEFAULT_FONT_SCALE, DEFAULT_LINE_HEIGHT, DEFAULT_NOTE_WIDTH, DEFAULT_TAB_WIDTH, MAX_NOTE_WIDTH,
    MAX_TAB_WIDTH, MIN_FONT_SCALE, MIN_LINE_HEIGHT, MIN_NOTE_WIDTH, MIN_TAB_WIDTH, STEP_FONT_SCALE,
    STEP_LINE_HEIGHT, STEP_NOTE_WIDTH, STEP_TAB_WIDTH, THEME_COLOR_FIELDS, ThemeEngine,
    accent_color_variables, apply_palette, apply_theme_to_gpui, builtin_themes, capture_theme,
    clamp_note_width, clamp_tab_width, contrast_ratio, default_code_colors,
    default_interface_colors, effective_is_dark, export_theme_to_file, find_duplicate_themes,
    hsla_from_css, import_theme_from_file, load_custom_fonts_into_gpui, mix_hex,
    normalize_accent_color, parse_css_color, readable, relative_luminance,
    reset_settings_preserving_library, resolve_theme_tokens, stable_settings_key,
    startup_theme_snapshot, step_setting_value, theme_color_key, use_default_theme,
    validate_settings, validate_theme_export_json,
};
pub use settings_view::{
    AppearanceSection, CustomTemplateRecord, SettingsCallbacks, SettingsTab, SettingsView,
    SimpleOption, TemplateCallbacks, TemplateConfirmation, TemplateManagerState,
    TemplateManagerView, TemplateOpOutcome, ThemeOptionItem,
};
