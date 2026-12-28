#![allow(clippy::type_complexity)]

//! Editor & Markdown Engine subsystem (`TASK-147`):
//! - Markdown real-time live render while editing (`EditRender`), Read (`View`), and Source (`EditSource`)
//! - Built-in `gpui-component` rendering (`TextView::markdown`, `TextView::html`,
//!   `BarChart`/`LineChart`/`AreaChart`/`PieChart`, `Table`, `Editor`, `NativeMenu`, `Scrollbar`)
//! - Syntax highlighting for all 94 canonical extensions + 17 custom stream grammars
//! - Interactive GFM tables (`DEC-018`), YAML/JSON charts, standalone HTML preview,
//!   slash commands & custom templates (`DEC-022`), WikiLinks & block references (`DEC-004`, `DEC-019`)

pub mod chart;
pub mod commands;
pub mod highlight;
pub mod hscroll;
pub mod html_preview;
pub mod markdown;
pub mod media;
pub mod media_paste;
pub mod media_playback;
pub mod pdf_view;
pub mod slash_menu;
pub mod table;
pub mod view;
pub mod wikilink;

pub use chart::{
    CHART_COLORS, ChartAxisLayout, ChartBlockView, ChartKind, ChartMarkdownPlugin, ChartSeries,
    ChartSpec, ChartWidgetEvent, compute_chart_axis_layout, format_percentage, parse_chart_spec,
    pie_shares, render_chart_plot, serialize_chart_spec, wcag_prefers_dark_text,
};
pub use commands::{
    DelimiterEdit, LinePrefixKind, TextEditResult, can_format_document, code_bracket_edit,
    code_symmetric_backspace, duplicate_lines, format_document_source, handle_smart_enter,
    in_fenced_code_body, indent_code_selection, indent_list_item, insert_markdown_link,
    insert_soft_continuation_newline, is_http_url, is_inside_fenced_code, is_inside_markdown_code,
    markdown_asymmetric_backspace, markdown_asymmetric_delete, markdown_delimiter_edit, move_lines,
    smart_url_paste, toggle_code_block, toggle_heading_level, toggle_line_prefix, toggle_task_list,
    toggle_wrap,
};
pub use highlight::{
    CustomGrammarKind, CustomStreamInputHighlighter, MarkdownInputHighlighter, TokenKind,
    collectives_highlighter_factory, custom_grammar_for_language, format_code_language_label,
    highlight_markdown_source, resolve_language_for_fence, resolve_language_for_path,
    syntect_language_token, tokenize_custom_grammar, uses_custom_highlighter,
};
pub use hscroll::{
    DEFAULT_HORIZONTAL_FADE_WIDTH_PX, HORIZONTAL_FADE_THRESHOLD_PX, HorizontalFadeState,
    HorizontalWheelAction, classify_horizontal_wheel, handle_gated_horizontal_wheel,
    horizontal_fade_overlay,
};
pub use html_preview::{
    HtmlPreviewDocument, HtmlSelectionState, HtmlTextPos, HtmlTextSegment,
    extract_html_selection_text, html_word_range, parse_css_color, render_standalone_html_preview,
    sanitize_html_for_sandbox,
};
pub use markdown::{
    InlineFormattingSpan, InlineSpanKind, MarkdownBlock, MarkdownBlockKind, MarkdownTextViewHooks,
    build_live_markdown_decorations, build_markdown_text_view, extract_outline_headings,
    finish_inline_formatting_on_enter, inline_formatting_at, is_active_empty_formatting_run,
    is_span_active, normalize_draft_on_exit, parse_markdown_blocks,
};
pub use media::{InlineMediaEmbedEvent, InlineMediaEmbedView, MediaViewerView};
pub use media_paste::{
    ClipboardMediaPayload, MediaEmbedKind, MediaEmbedSpec, PastedMediaFile,
    extract_clipboard_media, extract_inline_media_embeds, generate_pasted_image_filename,
    generate_unique_filename, parse_standalone_media_embed_line, resolve_media_embed_path,
    save_pasted_media,
};
pub use media_playback::{
    AudioMetadata, AudioPlayerEngine, DecodedImageAsset, ImageZoomMode, PlaybackSnapshot,
    VideoFrameSnapshot, VideoPlayerEngine, decode_image_file, format_media_duration,
    probe_audio_metadata,
};
pub use pdf_view::{
    PdfErrorKind, PdfPageTextLayer, PdfParsedMetadata, PdfRect, PdfSelection, PdfTextPos, PdfView,
    PdfViewEvent, extract_pdf_page_text_layer, parse_pdf_metadata, rasterize_pdf_page_rgba,
    rgba_to_render_image,
};
pub use slash_menu::{
    BuiltinSlashCommand, CustomTemplateEntry, SlashMenuItem, SlashMenuItemKind, SlashQuery,
    apply_builtin_slash_command, apply_custom_template_insertion, can_insert_template_at,
    detect_slash_query, filter_slash_items, validate_custom_template_revision,
};
pub use table::{
    InteractiveTableWidget, TableAlignment, TableCellModel, TableLayoutMode, TableModel,
    TableSourceDraft, TableWidgetEvent, normalize_table_cell, parse_tables,
};
pub use view::{
    EditorView, EditorViewEvent, ModeButtonSpec, available_modes_for, initial_mode_for_document,
    is_render_refresh_visible,
};
pub use wikilink::{
    NoteLinkCandidateInfo, WIKILINK_URI_PREFIX, WikiLinkCache, WikiLinkPreviewData, WikiLinkSpan,
    WikiLinkStatus, WikiLinkToken, decode_wikilink_href, detect_wikilink_autocomplete,
    encode_wikilink_href, ensure_block_link, extract_line_block_id, find_fragment_line,
    find_wikilinks_outside_code, format_preview_snippet, generate_block_id, parse_wikilink,
    preprocess_markdown_for_text_view, serialize_wikilink,
};
