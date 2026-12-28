//! Native pure-Rust PDF viewer (`TASK-179`) using `hayro` for high-DPI page rasterization
//! and `pdf_oxide` for accurate text + bounding-box extraction, selection highlighting, and copy.
//!
//! Features:
//! - Asynchronous / lazy page rasterization and text-layer extraction with bounded bitmap cache
//! - Zoom controls (`-`, `100%`, `+`, `Fit width`, 50%–300%) and page navigation (`Page X / N`, jump)
//! - Interactive text selection across words, lines, and multiple pages with semi-transparent theme highlights
//! - Double-click word selection, triple-click line selection, `Ctrl+A`, `Ctrl+C`, right-click `Copy`/`Search`
//! - Graceful error state for corrupt, unreadable, or password-protected PDFs

use crate::shell::icons::{UiIcon, ui_icon};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context, Element, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, FontWeight, GlobalElementId, Hsla, ImageSource,
    InspectorElementId, InteractiveElement as _, IntoElement, KeyDownEvent, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _, Pixels, Point,
    Render, RenderImage, ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Subscription, Task, WeakEntity, Window, div, fill, img, point,
    prelude::FluentBuilder as _, px, rgb, size,
};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::kurbo::{Affine, Point as KurboPoint};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};
use image::{Frame, RgbaImage};
use pdf_oxide::PdfDocument;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};

pub const PDF_MIN_ZOOM: f32 = 0.5;
pub const PDF_MAX_ZOOM: f32 = 3.0;
pub const PDF_ZOOM_STEP: f32 = 0.25;
const PDF_PAGE_GAP_PX: f32 = 20.0;
const PDF_VIEWPORT_PAD_Y_PX: f32 = 24.0;
const PDF_VIEWPORT_PAD_X_PX: f32 = 32.0;
const PDF_MAX_RENDER_CACHE_ENTRIES: usize = 24;
const PDF_MAX_TEXTURE_DIM: f32 = 2800.0;
const PDF_WORKER_STACK_BYTES: usize = 8 * 1024 * 1024;

/// Events emitted by `PdfView` to its parent `EditorView`.
#[derive(Debug, Clone)]
pub enum PdfViewEvent {
    SearchInNotesRequested { query: String },
    Notice { message: String },
}

/// Structured load error so encrypted and corrupt PDFs display clean messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfErrorKind {
    Encrypted,
    Invalid(String),
    Io(String),
}

impl PdfErrorKind {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Encrypted => "Encrypted PDF",
            Self::Invalid(_) => "Unable to render PDF",
            Self::Io(_) => "Could not open PDF file",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::Encrypted => {
                "This PDF is password-protected or uses unsupported encryption and cannot be opened."
                    .into()
            }
            Self::Invalid(msg) => {
                if msg.is_empty() {
                    "The PDF file appears to be corrupted or malformed.".into()
                } else {
                    format!("The PDF file could not be parsed ({msg}).")
                }
            }
            Self::Io(msg) => msg.clone(),
        }
    }
}

/// Rectangle in unscaled rendered PDF page coordinates (top-left origin, y downwards, PDF points).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl PdfRect {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width: width.max(0.0),
            height: height.max(0.0),
        }
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.width * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.height * 0.5
    }

    pub fn union(&self, other: &PdfRect) -> PdfRect {
        let min_x = self.x.min(other.x);
        let min_y = self.y.min(other.y);
        let max_x = self.right().max(other.right());
        let max_y = self.bottom().max(other.bottom());
        PdfRect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Transform a PDF page-space rectangle (lower-left origin, y upwards) via `hayro`'s
    /// `page.initial_transform(true)` into rendered top-left page points.
    pub fn from_pdf_space(
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        initial_transform: Affine,
    ) -> Self {
        let corners = [
            KurboPoint::new(x as f64, y as f64),
            KurboPoint::new((x + width) as f64, y as f64),
            KurboPoint::new(x as f64, (y + height) as f64),
            KurboPoint::new((x + width) as f64, (y + height) as f64),
        ];
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for pt in corners {
            let t = initial_transform * pt;
            min_x = min_x.min(t.x);
            min_y = min_y.min(t.y);
            max_x = max_x.max(t.x);
            max_y = max_y.max(t.y);
        }
        if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
            return PdfRect::new(0.0, 0.0, 0.0, 0.0);
        }
        PdfRect::new(
            min_x as f32,
            min_y as f32,
            (max_x - min_x).max(0.0) as f32,
            (max_y - min_y).max(0.0) as f32,
        )
    }
}

/// One selectable character/glyph entry inside a `PdfPageTextLayer`.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfGlyphBox {
    pub byte_start: usize,
    pub byte_end: usize,
    pub rect: Option<PdfRect>,
    pub word_start: usize,
    pub word_end: usize,
    pub line_index: usize,
}

/// Line metadata for fast vertical hit-testing and triple-click line selection.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfTextLineMeta {
    pub line_index: usize,
    pub rect: PdfRect,
    pub glyph_start: usize,
    pub glyph_end: usize,
    pub byte_start: usize,
    pub byte_end: usize,
}

/// Extracted selectable text layer for one PDF page in rendered top-left page points.
#[derive(Debug, Clone, PartialEq)]
pub struct PdfPageTextLayer {
    pub page_index: usize,
    pub page_width: f32,
    pub page_height: f32,
    pub text: String,
    pub glyphs: Vec<PdfGlyphBox>,
    pub lines: Vec<PdfTextLineMeta>,
}

impl PdfPageTextLayer {
    pub fn empty(page_index: usize, page_width: f32, page_height: f32) -> Self {
        Self {
            page_index,
            page_width,
            page_height,
            text: String::new(),
            glyphs: Vec::new(),
            lines: Vec::new(),
        }
    }

    /// Hit-test a point in unscaled top-left page points to the closest UTF-8 byte offset in `self.text`.
    pub fn hit_test(&self, x_pt: f32, y_pt: f32) -> Option<usize> {
        if self.lines.is_empty() || self.glyphs.is_empty() {
            return None;
        }
        let line = self.closest_line(y_pt, x_pt)?;
        let line_glyphs = &self.glyphs[line.glyph_start..line.glyph_end];
        let mut best: Option<(f32, usize)> = None;

        for g in line_glyphs {
            let Some(rect) = g.rect else {
                continue;
            };
            if x_pt < rect.x {
                let dist = rect.x - x_pt;
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, g.byte_start));
                }
            } else if x_pt <= rect.right() {
                let offset = if x_pt <= rect.center_x() {
                    g.byte_start
                } else {
                    g.byte_end
                };
                return Some(offset);
            } else {
                let dist = x_pt - rect.right();
                if best.is_none_or(|(d, _)| dist < d) {
                    best = Some((dist, g.byte_end));
                }
            }
        }

        best.map(|(_, off)| off).or(Some(line.byte_start))
    }

    /// Find the word byte range under `(x_pt, y_pt)` for double-click selection.
    pub fn word_range_at(&self, x_pt: f32, y_pt: f32) -> Option<Range<usize>> {
        if self.lines.is_empty() || self.glyphs.is_empty() {
            return None;
        }
        let line = self.closest_line(y_pt, x_pt)?;
        let line_glyphs = &self.glyphs[line.glyph_start..line.glyph_end];
        let mut best: Option<(f32, &PdfGlyphBox)> = None;
        for g in line_glyphs {
            let Some(rect) = g.rect else {
                continue;
            };
            let dx = if x_pt < rect.x {
                rect.x - x_pt
            } else if x_pt > rect.right() {
                x_pt - rect.right()
            } else {
                0.0
            };
            if best.is_none_or(|(d, _)| dx < d) {
                best = Some((dx, g));
            }
        }
        let g = best?.1;
        if g.word_start < g.word_end {
            Some(g.word_start..g.word_end)
        } else {
            Some(g.byte_start..g.byte_end)
        }
    }

    /// Find the line byte range under `(x_pt, y_pt)` for triple-click selection.
    pub fn line_range_at(&self, x_pt: f32, y_pt: f32) -> Option<Range<usize>> {
        let line = self.closest_line(y_pt, x_pt)?;
        (line.byte_start < line.byte_end).then_some(line.byte_start..line.byte_end)
    }

    fn closest_line(&self, y_pt: f32, x_pt: f32) -> Option<&PdfTextLineMeta> {
        self.lines.iter().min_by(|a, b| {
            let a_out = y_pt < a.rect.y - 2.0 || y_pt > a.rect.bottom() + 2.0;
            let b_out = y_pt < b.rect.y - 2.0 || y_pt > b.rect.bottom() + 2.0;
            a_out
                .cmp(&b_out)
                .then_with(|| {
                    let ady = if y_pt < a.rect.y {
                        a.rect.y - y_pt
                    } else if y_pt > a.rect.bottom() {
                        y_pt - a.rect.bottom()
                    } else {
                        (y_pt - a.rect.center_y()).abs() * 0.25
                    };
                    let bdy = if y_pt < b.rect.y {
                        b.rect.y - y_pt
                    } else if y_pt > b.rect.bottom() {
                        y_pt - b.rect.bottom()
                    } else {
                        (y_pt - b.rect.center_y()).abs() * 0.25
                    };
                    ady.total_cmp(&bdy)
                })
                .then_with(|| {
                    let adx = if x_pt < a.rect.x {
                        a.rect.x - x_pt
                    } else if x_pt > a.rect.right() {
                        x_pt - a.rect.right()
                    } else {
                        0.0
                    };
                    let bdx = if x_pt < b.rect.x {
                        b.rect.x - x_pt
                    } else if x_pt > b.rect.right() {
                        x_pt - b.rect.right()
                    } else {
                        0.0
                    };
                    adx.total_cmp(&bdx)
                })
        })
    }

    /// Compute merged highlight rectangles (one contiguous rect per selected line run) in page points.
    pub fn selection_rects(&self, range: Range<usize>) -> Vec<PdfRect> {
        if range.start >= range.end || self.glyphs.is_empty() {
            return Vec::new();
        }
        let mut rects: Vec<PdfRect> = Vec::new();
        let mut current: Option<(usize, PdfRect)> = None;

        for g in &self.glyphs {
            if g.byte_end <= range.start || g.byte_start >= range.end {
                continue;
            }
            let Some(rect) = g.rect else {
                continue;
            };
            if rect.width <= 0.0 && rect.height <= 0.0 {
                continue;
            }
            match current {
                Some((line_ix, acc)) if line_ix == g.line_index => {
                    current = Some((line_ix, acc.union(&rect)));
                }
                Some((_, acc)) => {
                    rects.push(pad_highlight_rect(acc));
                    current = Some((g.line_index, rect));
                }
                None => {
                    current = Some((g.line_index, rect));
                }
            }
        }
        if let Some((_, acc)) = current {
            rects.push(pad_highlight_rect(acc));
        }
        rects
    }
}

fn pad_highlight_rect(r: PdfRect) -> PdfRect {
    let pad_y = (r.height * 0.1).clamp(1.0, 2.5);
    PdfRect::new(
        (r.x - 0.5).max(0.0),
        (r.y - pad_y).max(0.0),
        r.width + 1.0,
        r.height + pad_y * 2.0,
    )
}

/// Ordered position inside a PDF document's selectable text layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PdfTextPos {
    pub page: usize,
    pub offset: usize,
}

/// Active PDF text selection (may span words, lines, or multiple pages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdfSelection {
    pub anchor: PdfTextPos,
    pub head: PdfTextPos,
}

impl PdfSelection {
    pub fn new(anchor: PdfTextPos, head: PdfTextPos) -> Self {
        Self { anchor, head }
    }

    pub fn ordered(&self) -> (PdfTextPos, PdfTextPos) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Return the selected byte range on `page_index`, clamped to `page_len`.
    pub fn page_byte_range(&self, page_index: usize, page_len: usize) -> Option<Range<usize>> {
        if self.is_empty() || page_len == 0 {
            return None;
        }
        let (start, end) = self.ordered();
        if page_index < start.page || page_index > end.page {
            return None;
        }
        let s = if page_index == start.page {
            start.offset.min(page_len)
        } else {
            0
        };
        let e = if page_index == end.page {
            end.offset.min(page_len)
        } else {
            page_len
        };
        (s < e).then_some(s..e)
    }

    /// Reconstruct selected text across one or more pages with clean line/page breaks.
    pub fn extract_text(&self, pages: &[Option<PdfPageTextLayer>]) -> String {
        if self.is_empty() {
            return String::new();
        }
        let (start, end) = self.ordered();
        let mut parts = Vec::new();
        for page_idx in start.page..=end.page.min(pages.len().saturating_sub(1)) {
            let Some(layer) = pages.get(page_idx).and_then(|p| p.as_ref()) else {
                continue;
            };
            let Some(range) = self.page_byte_range(page_idx, layer.text.len()) else {
                continue;
            };
            let s = floor_char_boundary(&layer.text, range.start);
            let e = ceil_char_boundary(&layer.text, range.end);
            if s < e {
                parts.push(&layer.text[s..e]);
            }
        }
        parts.join("\n\n")
    }
}

fn floor_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    idx
}

fn ceil_char_boundary(s: &str, mut idx: usize) -> usize {
    idx = idx.min(s.len());
    while idx < s.len() && !s.is_char_boundary(idx) {
        idx += 1;
    }
    idx
}

/// Basic document metadata parsed via `hayro`.
#[derive(Debug, Clone)]
pub struct PdfParsedMetadata {
    pub page_dimensions: Vec<(f32, f32)>,
}

/// Parse PDF page count and per-page dimensions (in PDF points) via `hayro`.
pub fn parse_pdf_metadata(bytes: Arc<Vec<u8>>) -> Result<PdfParsedMetadata, PdfErrorKind> {
    let parsed = catch_unwind(AssertUnwindSafe(|| {
        let pdf = Pdf::new(bytes).map_err(|err| match err {
            LoadPdfError::Decryption(_) => PdfErrorKind::Encrypted,
            LoadPdfError::Invalid => PdfErrorKind::Invalid("invalid PDF structure".into()),
        })?;
        let pages = pdf.pages();
        if pages.is_empty() {
            return Err(PdfErrorKind::Invalid("PDF contains no pages".into()));
        }
        let page_dimensions = pages
            .iter()
            .map(|page| {
                let (w, h) = page.render_dimensions();
                (w.max(1.0), h.max(1.0))
            })
            .collect();
        Ok(PdfParsedMetadata { page_dimensions })
    }));
    match parsed {
        Ok(res) => res,
        Err(_) => Err(PdfErrorKind::Invalid(
            "PDF parser panicked on malformed content".into(),
        )),
    }
}

fn rasterize_page_with_parsed_pdf<'a>(
    pdf: &'a Pdf,
    cache: &RenderCache<'a>,
    page_index: usize,
    scale: f32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let pages = pdf.pages();
    let page = pages
        .get(page_index)
        .ok_or_else(|| format!("page index {page_index} out of bounds"))?;
    let (base_w, base_h) = page.render_dimensions();
    let base_w = base_w.max(1.0);
    let base_h = base_h.max(1.0);
    let max_dim = base_w.max(base_h);
    let clamped_scale = if max_dim * scale > PDF_MAX_TEXTURE_DIM {
        (PDF_MAX_TEXTURE_DIM / max_dim).max(0.25)
    } else {
        scale.clamp(0.25, 4.0)
    };

    let res = catch_unwind(AssertUnwindSafe(|| {
        let pixmap = hayro::render(
            page,
            cache,
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: clamped_scale,
                y_scale: clamped_scale,
                bg_color: WHITE,
            },
        );
        let width = u32::from(pixmap.width());
        let height = u32::from(pixmap.height());
        if width == 0 || height == 0 {
            return Err("rendered PDF page has zero dimensions".into());
        }
        let rgba = pixmap.data_as_u8_slice().to_vec();
        Ok((width, height, rgba))
    }));
    match res {
        Ok(inner) => inner,
        Err(_) => Err("PDF rasterizer encountered unsupported page content".into()),
    }
}

/// Rasterize a single PDF page to RGBA8 pixels using `hayro`.
pub fn rasterize_pdf_page_rgba(
    bytes: Arc<Vec<u8>>,
    page_index: usize,
    scale: f32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let pdf = Pdf::new(bytes).map_err(|err| err.to_string())?;
    let cache = RenderCache::new();
    rasterize_page_with_parsed_pdf(&pdf, &cache, page_index, scale)
}

/// Convert RGBA8 pixels (from `hayro`) into GPUI's BGRA `Arc<RenderImage>`.
pub fn rgba_to_render_image(
    width: u32,
    height: u32,
    mut rgba: Vec<u8>,
) -> Option<Arc<RenderImage>> {
    if width == 0 || height == 0 || rgba.len() != (width as usize) * (height as usize) * 4 {
        return None;
    }
    // GPUI `RenderImage` expects BGRA channel order; swap R and B and unpremultiply if alpha < 255.
    for px_bytes in rgba.as_chunks_mut::<4>().0 {
        let a = px_bytes[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px_bytes[0] = (f32::from(px_bytes[0]) / af).round().clamp(0.0, 255.0) as u8;
            px_bytes[1] = (f32::from(px_bytes[1]) / af).round().clamp(0.0, 255.0) as u8;
            px_bytes[2] = (f32::from(px_bytes[2]) / af).round().clamp(0.0, 255.0) as u8;
        }
        px_bytes.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(width, height, rgba)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}

/// Extract a page's selectable text layer using `pdf_oxide` aligned with `hayro`'s exact page transform.
pub fn extract_pdf_page_text_layer(
    bytes: Arc<Vec<u8>>,
    page_index: usize,
) -> Result<PdfPageTextLayer, String> {
    let hayro_pdf = Pdf::new(bytes.clone()).map_err(|err| err.to_string())?;
    let doc = PdfDocument::from_bytes(bytes).map_err(|err| err.to_string())?;
    extract_page_text_with_parsed_docs(&hayro_pdf, &doc, page_index)
}

fn extract_page_text_with_parsed_docs(
    hayro_pdf: &Pdf,
    doc: &PdfDocument,
    page_index: usize,
) -> Result<PdfPageTextLayer, String> {
    let hayro_page = hayro_pdf
        .pages()
        .get(page_index)
        .ok_or_else(|| format!("page index {page_index} out of bounds"))?;
    let (page_width, page_height) = hayro_page.render_dimensions();
    let initial_transform = hayro_page.initial_transform(true);
    let kurbo_transform = Affine::new(initial_transform.as_coeffs());

    let text_lines = match catch_unwind(AssertUnwindSafe(|| doc.extract_text_lines(page_index))) {
        Ok(Ok(lines)) => lines,
        _ => Vec::new(),
    };

    let mut text = String::new();
    let mut glyphs = Vec::new();
    let mut lines = Vec::new();

    if !text_lines.is_empty() {
        // Build lines ordered visually top-to-bottom in rendered page space.
        let mut transformed_lines: Vec<(f32, f32, pdf_oxide::layout::TextLine)> = text_lines
            .into_iter()
            .filter(|l| !l.words.is_empty())
            .map(|l| {
                let r = PdfRect::from_pdf_space(
                    l.bbox.x,
                    l.bbox.y,
                    l.bbox.width,
                    l.bbox.height,
                    kurbo_transform,
                );
                (r.y, r.x, l)
            })
            .collect();
        transformed_lines.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));

        for (line_index, (_, _, line)) in transformed_lines.into_iter().enumerate() {
            if line_index > 0 {
                let sep_start = text.len();
                text.push('\n');
                let sep_end = text.len();
                glyphs.push(PdfGlyphBox {
                    byte_start: sep_start,
                    byte_end: sep_end,
                    rect: None,
                    word_start: sep_start,
                    word_end: sep_end,
                    line_index: line_index.saturating_sub(1),
                });
            }

            let line_glyph_start = glyphs.len();
            let line_byte_start = text.len();
            let mut line_rect: Option<PdfRect> = None;
            let mut prev_word_rect: Option<PdfRect> = None;

            for (word_idx, word) in line.words.iter().enumerate() {
                let word_rect = PdfRect::from_pdf_space(
                    word.bbox.x,
                    word.bbox.y,
                    word.bbox.width,
                    word.bbox.height,
                    kurbo_transform,
                );

                if word_idx > 0 {
                    let space_start = text.len();
                    text.push(' ');
                    let space_end = text.len();
                    let space_rect = prev_word_rect.map(|pr| {
                        let sx = pr.right().min(word_rect.x);
                        let sw = (word_rect.x - pr.right()).max(1.0);
                        PdfRect::new(
                            sx,
                            pr.y.min(word_rect.y),
                            sw,
                            pr.height.max(word_rect.height),
                        )
                    });
                    glyphs.push(PdfGlyphBox {
                        byte_start: space_start,
                        byte_end: space_end,
                        rect: space_rect,
                        word_start: space_start,
                        word_end: space_end,
                        line_index,
                    });
                }

                let word_byte_start = text.len();
                let mut char_entries: Vec<(char, PdfRect)> = Vec::new();
                if !word.chars.is_empty() {
                    for ch in &word.chars {
                        let r = PdfRect::from_pdf_space(
                            ch.bbox.x,
                            ch.bbox.y,
                            ch.bbox.width,
                            ch.bbox.height,
                            kurbo_transform,
                        );
                        char_entries.push((ch.char, r));
                    }
                } else {
                    let count = word.text.chars().count().max(1);
                    let step = word_rect.width / count as f32;
                    for (ci, ch) in word.text.chars().enumerate() {
                        let r = PdfRect::new(
                            word_rect.x + step * ci as f32,
                            word_rect.y,
                            step,
                            word_rect.height,
                        );
                        char_entries.push((ch, r));
                    }
                }

                let glyph_batch_start = glyphs.len();
                for (ch, r) in char_entries {
                    let bs = text.len();
                    text.push(ch);
                    let be = text.len();
                    line_rect = Some(match line_rect {
                        Some(acc) => acc.union(&r),
                        None => r,
                    });
                    glyphs.push(PdfGlyphBox {
                        byte_start: bs,
                        byte_end: be,
                        rect: Some(r),
                        word_start: word_byte_start,
                        word_end: be,
                        line_index,
                    });
                }
                let word_byte_end = text.len();
                for g in &mut glyphs[glyph_batch_start..] {
                    g.word_start = word_byte_start;
                    g.word_end = word_byte_end;
                }
                prev_word_rect = Some(word_rect);
            }

            let line_byte_end = text.len();
            let line_glyph_end = glyphs.len();
            if let Some(rect) = line_rect {
                lines.push(PdfTextLineMeta {
                    line_index,
                    rect,
                    glyph_start: line_glyph_start,
                    glyph_end: line_glyph_end,
                    byte_start: line_byte_start,
                    byte_end: line_byte_end,
                });
            }
        }
    } else if let Ok(Ok(spans)) = catch_unwind(AssertUnwindSafe(|| doc.extract_spans(page_index))) {
        // Fallback: use span boxes directly if line clustering returned empty.
        let mut items: Vec<(PdfRect, String)> = spans
            .into_iter()
            .filter(|s| !s.text.trim().is_empty())
            .map(|s| {
                let r = PdfRect::from_pdf_space(
                    s.bbox.x,
                    s.bbox.y,
                    s.bbox.width,
                    s.bbox.height,
                    kurbo_transform,
                );
                (r, s.text)
            })
            .collect();
        items.sort_by(|a, b| {
            a.0.y
                .total_cmp(&b.0.y)
                .then_with(|| a.0.x.total_cmp(&b.0.x))
        });

        for (line_index, (span_rect, span_text)) in items.into_iter().enumerate() {
            if line_index > 0 {
                let bs = text.len();
                text.push('\n');
                let be = text.len();
                glyphs.push(PdfGlyphBox {
                    byte_start: bs,
                    byte_end: be,
                    rect: None,
                    word_start: bs,
                    word_end: be,
                    line_index: line_index - 1,
                });
            }
            let line_glyph_start = glyphs.len();
            let line_byte_start = text.len();
            let count = span_text.chars().count().max(1);
            let step = span_rect.width / count as f32;
            for (ci, ch) in span_text.chars().enumerate() {
                let bs = text.len();
                text.push(ch);
                let be = text.len();
                let r = PdfRect::new(
                    span_rect.x + step * ci as f32,
                    span_rect.y,
                    step,
                    span_rect.height,
                );
                glyphs.push(PdfGlyphBox {
                    byte_start: bs,
                    byte_end: be,
                    rect: Some(r),
                    word_start: line_byte_start,
                    word_end: be,
                    line_index,
                });
            }
            let line_byte_end = text.len();
            for g in &mut glyphs[line_glyph_start..] {
                g.word_end = line_byte_end;
            }
            lines.push(PdfTextLineMeta {
                line_index,
                rect: span_rect,
                glyph_start: line_glyph_start,
                glyph_end: glyphs.len(),
                byte_start: line_byte_start,
                byte_end: line_byte_end,
            });
        }
    }

    Ok(PdfPageTextLayer {
        page_index,
        page_width: page_width.max(1.0),
        page_height: page_height.max(1.0),
        text,
        glyphs,
        lines,
    })
}

/// Custom GPUI overlay element painted atop each PDF page to capture exact screen bounds
/// and draw semi-transparent theme selection rectangles directly over selected text boxes.
struct PdfPageSelectionOverlay {
    page_index: usize,
    page_width_pt: f32,
    page_height_pt: f32,
    selection_rects_pt: Vec<PdfRect>,
    selection_color: Hsla,
    page_bounds: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
}

impl IntoElement for PdfPageSelectionOverlay {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for PdfPageSelectionOverlay {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::NamedInteger(
            "pdf-page-overlay".into(),
            self.page_index as u64,
        ))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = gpui_kit::Style {
            position: gpui_kit::Position::Absolute,
            inset: gpui_kit::Edges::all(px(0.0).into()),
            size: gpui_kit::Size::full(),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
        self.page_bounds
            .borrow_mut()
            .insert(self.page_index, bounds);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _req: &mut (),
        _pre: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) {
        if self.selection_rects_pt.is_empty()
            || self.page_width_pt <= 0.0
            || self.page_height_pt <= 0.0
        {
            return;
        }
        let bw: f32 = bounds.size.width.into();
        let bh: f32 = bounds.size.height.into();
        let scale_x = bw / self.page_width_pt;
        let scale_y = bh / self.page_height_pt;

        for r in &self.selection_rects_pt {
            let quad_bounds = Bounds {
                origin: point(
                    bounds.origin.x + px(r.x * scale_x),
                    bounds.origin.y + px(r.y * scale_y),
                ),
                size: size(
                    px((r.width * scale_x).max(2.0)),
                    px((r.height * scale_y).max(4.0)),
                ),
            };
            window.paint_quad(fill(quad_bounds, self.selection_color).corner_radii(px(2.0)));
        }
    }
}

/// Zero-overhead GPUI element observing `ScrollHandle` offset & viewport bounds changes
/// (from wheel, trackpad, scrollbar drag, or window resize) and notifying `PdfView` once per
/// change so newly visible pages are scheduled and the page counter stays live.
struct PdfScrollObserver {
    scroll_handle: ScrollHandle,
    last_observed: Rc<Cell<(f32, f32, f32, f32)>>,
    view: WeakEntity<PdfView>,
}

impl IntoElement for PdfScrollObserver {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for PdfScrollObserver {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(ElementId::Name("pdf-scroll-observer".into()))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = gpui_kit::Style {
            position: gpui_kit::Position::Absolute,
            ..Default::default()
        };
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let off = self.scroll_handle.offset();
        let b = self.scroll_handle.bounds();
        let cur = (
            f32::from(off.x),
            f32::from(off.y),
            f32::from(b.size.width),
            f32::from(b.size.height),
        );
        let prev = self.last_observed.get();
        if (cur.0 - prev.0).abs() > 0.5
            || (cur.1 - prev.1).abs() > 0.5
            || (cur.2 - prev.2).abs() > 0.5
            || (cur.3 - prev.3).abs() > 0.5
        {
            self.last_observed.set(cur);
            let weak = self.view.clone();
            window.defer(cx, move |_window, cx| {
                let _ = weak.update(cx, |_, cx| cx.notify());
            });
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _req: &mut (),
        _pre: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

/// Requests sent from `PdfView` to its dedicated single-parse background PDF worker thread.
#[derive(Debug, Clone)]
enum PdfWorkerRequest {
    RenderPage {
        page_index: usize,
        bucket: u16,
        scale: f32,
    },
    ExtractText {
        page_index: usize,
        urgent: bool,
    },
    UpdateActiveBucket {
        bucket: u16,
        visible_start: usize,
        visible_end: usize,
    },
    ExtractAllText {
        pages: Vec<usize>,
    },
}

/// Responses sent from the background PDF worker thread back to `PdfView`.
enum PdfWorkerResponse {
    Loaded {
        generation: u64,
        result: Result<PdfParsedMetadata, PdfErrorKind>,
    },
    PageRendered {
        generation: u64,
        page_index: usize,
        bucket: u16,
        result: Result<(u32, u32, Vec<u8>), String>,
    },
    TextExtracted {
        generation: u64,
        page_index: usize,
        layer: PdfPageTextLayer,
    },
    SelectAllReady {
        generation: u64,
    },
}

enum PdfWorkSource {
    Path(String),
    #[cfg(test)]
    Bytes(Arc<Vec<u8>>),
}

/// Spawn a dedicated background worker thread with an 8 MiB stack that parses `hayro::Pdf`
/// and `pdf_oxide::PdfDocument` ONCE per document, prioritizes visible page rasterization
/// over background text extraction, and wraps every parser/renderer call in `catch_unwind`.
fn spawn_pdf_worker(
    generation: u64,
    source: PdfWorkSource,
) -> (
    mpsc::Sender<PdfWorkerRequest>,
    mpsc::Receiver<PdfWorkerResponse>,
) {
    let (req_tx, req_rx) = mpsc::channel::<PdfWorkerRequest>();
    let (res_tx, res_rx) = mpsc::channel::<PdfWorkerResponse>();
    let res_tx_err = res_tx.clone();

    let builder = std::thread::Builder::new()
        .name(format!("pdf-worker-{generation}"))
        .stack_size(PDF_WORKER_STACK_BYTES);
    let spawn_res = builder.spawn(move || {
        let bytes = match source {
            PdfWorkSource::Path(path) => match std::fs::read(&path) {
                Ok(b) => Arc::new(b),
                Err(e) => {
                    let _ = res_tx.send(PdfWorkerResponse::Loaded {
                        generation,
                        result: Err(PdfErrorKind::Io(format!("Failed to read PDF: {e}"))),
                    });
                    return;
                }
            },
            #[cfg(test)]
            PdfWorkSource::Bytes(b) => b,
        };

        let parsed = catch_unwind(AssertUnwindSafe(|| {
            let pdf = Pdf::new(bytes.clone()).map_err(|err| match err {
                LoadPdfError::Decryption(_) => PdfErrorKind::Encrypted,
                LoadPdfError::Invalid => PdfErrorKind::Invalid("invalid PDF structure".into()),
            })?;
            let pages = pdf.pages();
            if pages.is_empty() {
                return Err(PdfErrorKind::Invalid("PDF contains no pages".into()));
            }
            let page_dimensions: Vec<(f32, f32)> = pages
                .iter()
                .map(|page| {
                    let (w, h) = page.render_dimensions();
                    (w.max(1.0), h.max(1.0))
                })
                .collect();
            Ok((pdf, page_dimensions))
        }));

        let (hayro_pdf, page_dimensions) = match parsed {
            Ok(Ok(ok)) => ok,
            Ok(Err(err)) => {
                let _ = res_tx.send(PdfWorkerResponse::Loaded {
                    generation,
                    result: Err(err),
                });
                return;
            }
            Err(_) => {
                let _ = res_tx.send(PdfWorkerResponse::Loaded {
                    generation,
                    result: Err(PdfErrorKind::Invalid(
                        "PDF parser panicked on malformed content".into(),
                    )),
                });
                return;
            }
        };

        if res_tx
            .send(PdfWorkerResponse::Loaded {
                generation,
                result: Ok(PdfParsedMetadata {
                    page_dimensions: page_dimensions.clone(),
                }),
            })
            .is_err()
        {
            return;
        }

        let render_cache = RenderCache::new();
        let mut oxide_doc: Option<Option<PdfDocument>> = None;
        let mut render_queue: VecDeque<(usize, u16, f32)> = VecDeque::new();
        let mut urgent_text_queue: VecDeque<usize> = VecDeque::new();
        let mut lazy_text_queue: VecDeque<usize> = VecDeque::new();
        let mut select_all_remaining: usize = 0;
        let mut active_bucket: Option<u16> = None;
        let mut visible_range: Range<usize> = 0..page_dimensions.len().min(3);

        let enqueue_req = |req: PdfWorkerRequest,
                           render_queue: &mut VecDeque<(usize, u16, f32)>,
                           urgent_text_queue: &mut VecDeque<usize>,
                           lazy_text_queue: &mut VecDeque<usize>,
                           select_all_remaining: &mut usize,
                           active_bucket: &mut Option<u16>,
                           visible_range: &mut Range<usize>| {
            match req {
                PdfWorkerRequest::RenderPage {
                    page_index,
                    bucket,
                    scale,
                } => {
                    if active_bucket.is_some_and(|ab| ab != bucket) {
                        return;
                    }
                    if !render_queue
                        .iter()
                        .any(|&(p, b, _)| p == page_index && b == bucket)
                    {
                        render_queue.push_back((page_index, bucket, scale));
                    }
                }
                PdfWorkerRequest::ExtractText { page_index, urgent } => {
                    if urgent {
                        if !urgent_text_queue.contains(&page_index) {
                            urgent_text_queue.push_back(page_index);
                        }
                    } else if !lazy_text_queue.contains(&page_index)
                        && !urgent_text_queue.contains(&page_index)
                    {
                        lazy_text_queue.push_back(page_index);
                    }
                }
                PdfWorkerRequest::UpdateActiveBucket {
                    bucket,
                    visible_start,
                    visible_end,
                } => {
                    *active_bucket = Some(bucket);
                    *visible_range = visible_start..visible_end;
                    // Drop stale zoom-bucket render jobs immediately so zoom feels snappy.
                    render_queue.retain(|&(_, b, _)| b == bucket);
                }
                PdfWorkerRequest::ExtractAllText { pages } => {
                    for p in pages {
                        if !lazy_text_queue.contains(&p) && !urgent_text_queue.contains(&p) {
                            lazy_text_queue.push_back(p);
                            *select_all_remaining += 1;
                        }
                    }
                    if *select_all_remaining == 0 {
                        *select_all_remaining = 1;
                    }
                }
            }
        };

        loop {
            // Drain any immediately queued requests first to keep viewport priority fresh.
            let mut disconnected = false;
            while let Ok(req) = req_rx.try_recv() {
                enqueue_req(
                    req,
                    &mut render_queue,
                    &mut urgent_text_queue,
                    &mut lazy_text_queue,
                    &mut select_all_remaining,
                    &mut active_bucket,
                    &mut visible_range,
                );
            }

            if render_queue.is_empty() && urgent_text_queue.is_empty() && lazy_text_queue.is_empty()
            {
                if select_all_remaining > 0 {
                    select_all_remaining = 0;
                    if res_tx
                        .send(PdfWorkerResponse::SelectAllReady { generation })
                        .is_err()
                    {
                        break;
                    }
                }
                match req_rx.recv() {
                    Ok(req) => {
                        enqueue_req(
                            req,
                            &mut render_queue,
                            &mut urgent_text_queue,
                            &mut lazy_text_queue,
                            &mut select_all_remaining,
                            &mut active_bucket,
                            &mut visible_range,
                        );
                        while let Ok(more) = req_rx.try_recv() {
                            enqueue_req(
                                more,
                                &mut render_queue,
                                &mut urgent_text_queue,
                                &mut lazy_text_queue,
                                &mut select_all_remaining,
                                &mut active_bucket,
                                &mut visible_range,
                            );
                        }
                    }
                    Err(_) => disconnected = true,
                }
            }

            if disconnected {
                break;
            }

            // Priority 1: Urgent text extraction (user clicked a page before text finished)
            if let Some(page_index) = urgent_text_queue.pop_front() {
                let doc_ref = oxide_doc.get_or_insert_with(|| {
                    catch_unwind(AssertUnwindSafe(|| {
                        PdfDocument::from_bytes(bytes.clone()).ok()
                    }))
                    .ok()
                    .flatten()
                });
                let (w, h) = page_dimensions
                    .get(page_index)
                    .copied()
                    .unwrap_or((612.0, 792.0));
                let layer = match doc_ref {
                    Some(doc) => extract_page_text_with_parsed_docs(&hayro_pdf, doc, page_index)
                        .unwrap_or_else(|_| PdfPageTextLayer::empty(page_index, w, h)),
                    None => PdfPageTextLayer::empty(page_index, w, h),
                };
                if res_tx
                    .send(PdfWorkerResponse::TextExtracted {
                        generation,
                        page_index,
                        layer,
                    })
                    .is_err()
                {
                    break;
                }
                continue;
            }

            // Priority 2: Visible page bitmaps FIRST (nearest visible page first)
            if !render_queue.is_empty() {
                let best_pos = render_queue
                    .iter()
                    .enumerate()
                    .min_by_key(|&(_, &(p, _, _))| {
                        let in_vis = p >= visible_range.start && p < visible_range.end;
                        let dist = p.abs_diff(visible_range.start);
                        (!in_vis, dist)
                    })
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                if let Some((page_index, bucket, scale)) = render_queue.remove(best_pos) {
                    let result = rasterize_page_with_parsed_pdf(
                        &hayro_pdf,
                        &render_cache,
                        page_index,
                        scale,
                    );
                    if res_tx
                        .send(PdfWorkerResponse::PageRendered {
                            generation,
                            page_index,
                            bucket,
                            result,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
                continue;
            }

            // Priority 3: Background text extraction (only after visible page bitmaps are ready)
            if let Some(page_index) = lazy_text_queue.pop_front() {
                let doc_ref = oxide_doc.get_or_insert_with(|| {
                    catch_unwind(AssertUnwindSafe(|| {
                        PdfDocument::from_bytes(bytes.clone()).ok()
                    }))
                    .ok()
                    .flatten()
                });
                let (w, h) = page_dimensions
                    .get(page_index)
                    .copied()
                    .unwrap_or((612.0, 792.0));
                let layer = match doc_ref {
                    Some(doc) => extract_page_text_with_parsed_docs(&hayro_pdf, doc, page_index)
                        .unwrap_or_else(|_| PdfPageTextLayer::empty(page_index, w, h)),
                    None => PdfPageTextLayer::empty(page_index, w, h),
                };
                if res_tx
                    .send(PdfWorkerResponse::TextExtracted {
                        generation,
                        page_index,
                        layer,
                    })
                    .is_err()
                {
                    break;
                }
                if select_all_remaining > 0 {
                    select_all_remaining -= 1;
                    if select_all_remaining == 0
                        && res_tx
                            .send(PdfWorkerResponse::SelectAllReady { generation })
                            .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    if let Err(err) = spawn_res {
        let _ = res_tx_err.send(PdfWorkerResponse::Loaded {
            generation,
            result: Err(PdfErrorKind::Io(format!(
                "Failed to spawn PDF worker thread: {err}"
            ))),
        });
    }

    (req_tx, res_rx)
}

/// Compute the `[start..end)` page range overlapping `[scroll_top, scroll_top + viewport_height]`
/// plus a small prefetch margin (`1` page above, `2` pages below).
pub fn visible_page_range_for_scroll(
    page_dimensions: &[(f32, f32)],
    zoom: f32,
    scroll_top: f32,
    viewport_height: f32,
    fallback_page: usize,
) -> Range<usize> {
    if page_dimensions.is_empty() {
        return 0..0;
    }
    let scroll_top = scroll_top.max(0.0);
    let scroll_bottom = scroll_top + viewport_height.max(400.0);
    let mut y = PDF_VIEWPORT_PAD_Y_PX;
    let mut first = None;
    let mut last = 0usize;
    for (idx, &(_, h)) in page_dimensions.iter().enumerate() {
        let top = y;
        let bottom = y + h * zoom;
        if bottom >= scroll_top && top <= scroll_bottom {
            if first.is_none() {
                first = Some(idx);
            }
            last = idx;
        }
        y = bottom + PDF_PAGE_GAP_PX;
    }
    let first_vis = first.unwrap_or_else(|| fallback_page.min(page_dimensions.len() - 1));
    let last_vis = if first.is_some() { last } else { first_vis };
    let start = first_vis.saturating_sub(1);
    let end = (last_vis + 3).min(page_dimensions.len());
    start..end
}

/// Interactive multi-page native PDF viewer with single-parse background worker,
/// zoom & page controls, text selection, clipboard copy, and right-click context menu.
pub struct PdfView {
    focus_handle: FocusHandle,
    scroll_handle: ScrollHandle,
    last_observed_scroll: Rc<Cell<(f32, f32, f32, f32)>>,
    file_path: Option<String>,
    load_generation: u64,
    loading: bool,
    error: Option<PdfErrorKind>,

    page_dimensions: Vec<(f32, f32)>,
    text_layers: Vec<Option<PdfPageTextLayer>>,
    text_extracting: HashSet<usize>,
    rendered_pages: HashMap<(usize, u16), Arc<RenderImage>>,
    rendering_pages: HashSet<(usize, u16)>,
    failed_pages: HashMap<(usize, u16), String>,
    render_access_seq: HashMap<(usize, u16), u64>,
    access_counter: u64,

    zoom: f32,
    fit_width: bool,
    last_viewport_width: f32,
    last_viewport_height: f32,
    current_page: usize,
    page_jump_input: Entity<InputState>,
    suppress_jump_sync: bool,
    _jump_input_sub: Subscription,

    selection: Option<PdfSelection>,
    is_selecting: bool,
    page_bounds: Rc<RefCell<HashMap<usize, Bounds<Pixels>>>>,
    worker_tx: Option<mpsc::Sender<PdfWorkerRequest>>,
    worker_task: Option<Task<()>>,
}

impl EventEmitter<PdfViewEvent> for PdfView {}

impl Focusable for PdfView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl PdfView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        let page_jump_input = cx.new(|cx| InputState::new(window, cx).default_value("1"));
        let jump_sub = cx.subscribe_in(
            &page_jump_input,
            window,
            |this, input, event: &InputEvent, window, cx| {
                if this.suppress_jump_sync {
                    return;
                }
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let raw = input.read(cx).value().trim().to_string();
                    if let Ok(page_1based) = raw.parse::<usize>() {
                        this.jump_to_page(page_1based.saturating_sub(1), cx);
                        window.focus(&this.focus_handle, cx);
                    } else {
                        this.sync_jump_input(window, cx);
                    }
                }
            },
        );

        Self {
            focus_handle,
            scroll_handle: ScrollHandle::new(),
            last_observed_scroll: Rc::new(Cell::new((0.0, 0.0, 0.0, 0.0))),
            file_path: None,
            load_generation: 0,
            loading: false,
            error: None,
            page_dimensions: Vec::new(),
            text_layers: Vec::new(),
            text_extracting: HashSet::new(),
            rendered_pages: HashMap::new(),
            rendering_pages: HashSet::new(),
            failed_pages: HashMap::new(),
            render_access_seq: HashMap::new(),
            access_counter: 0,
            zoom: 1.0,
            fit_width: false,
            last_viewport_width: 900.0,
            last_viewport_height: 700.0,
            current_page: 0,
            page_jump_input,
            suppress_jump_sync: false,
            _jump_input_sub: jump_sub,
            selection: None,
            is_selecting: false,
            page_bounds: Rc::new(RefCell::new(HashMap::new())),
            worker_tx: None,
            worker_task: None,
        }
    }

    pub fn file_path(&self) -> Option<&str> {
        self.file_path.as_deref()
    }

    pub fn page_count(&self) -> usize {
        self.page_dimensions.len()
    }

    pub fn current_page(&self) -> usize {
        self.current_page
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Open a PDF file from disk asynchronously so large PDFs never block the UI thread.
    pub fn open_path(&mut self, path: String, cx: &mut Context<Self>) {
        if self.file_path.as_deref() == Some(path.as_str())
            && (self.loading || !self.page_dimensions.is_empty())
        {
            return;
        }
        self.load_path_internal(path, cx);
    }

    /// Force reload the active PDF from disk (used by Refresh Render).
    pub fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = self.file_path.clone() {
            self.load_path_internal(path, cx);
        }
    }

    fn load_path_internal(&mut self, path: String, cx: &mut Context<Self>) {
        self.load_generation = self.load_generation.wrapping_add(1);
        let generation = self.load_generation;

        // Drop any previous worker channel/task immediately so old work aborts cleanly.
        self.worker_tx = None;
        self.worker_task = None;

        self.file_path = Some(path.clone());
        self.loading = true;
        self.error = None;
        self.page_dimensions.clear();
        self.text_layers.clear();
        self.text_extracting.clear();
        self.rendered_pages.clear();
        self.rendering_pages.clear();
        self.failed_pages.clear();
        self.render_access_seq.clear();
        self.current_page = 0;
        self.selection = None;
        self.is_selecting = false;
        self.page_bounds.borrow_mut().clear();
        self.scroll_handle = ScrollHandle::new();
        self.last_observed_scroll.set((0.0, 0.0, 0.0, 0.0));

        let (req_tx, res_rx) = spawn_pdf_worker(generation, PdfWorkSource::Path(path));
        self.worker_tx = Some(req_tx);

        let rx_shared = Arc::new(Mutex::new(res_rx));
        let task = cx.spawn(async move |weak, cx| {
            loop {
                let rx_bg = rx_shared.clone();
                let next_msg = cx
                    .background_executor()
                    .spawn(async move { rx_bg.lock().ok().and_then(|guard| guard.recv().ok()) })
                    .await;
                let Some(msg) = next_msg else {
                    break;
                };

                let keep_going = weak
                    .update(cx, |this, cx| {
                        this.handle_worker_response(msg, cx);
                        this.load_generation == generation
                    })
                    .unwrap_or(false);
                if !keep_going {
                    break;
                }
            }
        });
        self.worker_task = Some(task);
        cx.notify();
    }

    fn handle_worker_response(&mut self, msg: PdfWorkerResponse, cx: &mut Context<Self>) {
        match msg {
            PdfWorkerResponse::Loaded { generation, result } => {
                if self.load_generation != generation {
                    return;
                }
                self.loading = false;
                match result {
                    Ok(meta) => {
                        let count = meta.page_dimensions.len();
                        self.page_dimensions = meta.page_dimensions;
                        self.text_layers = vec![None; count];
                        self.error = None;
                    }
                    Err(err) => {
                        self.error = Some(err);
                        self.worker_tx = None;
                    }
                }
                cx.notify();
            }
            PdfWorkerResponse::PageRendered {
                generation,
                page_index,
                bucket,
                result,
            } => {
                if self.load_generation != generation {
                    return;
                }
                let key = (page_index, bucket);
                self.rendering_pages.remove(&key);
                match result {
                    Ok((w, h, rgba)) => {
                        if let Some(image) = rgba_to_render_image(w, h, rgba) {
                            self.failed_pages.remove(&key);
                            self.access_counter = self.access_counter.wrapping_add(1);
                            self.rendered_pages.insert(key, image);
                            self.render_access_seq.insert(key, self.access_counter);
                            self.evict_render_cache_if_needed();
                        } else {
                            self.failed_pages
                                .insert(key, "Failed to upload rendered page image.".into());
                        }
                    }
                    Err(err) => {
                        self.failed_pages.insert(key, err);
                    }
                }
                cx.notify();
            }
            PdfWorkerResponse::TextExtracted {
                generation,
                page_index,
                layer,
            } => {
                if self.load_generation != generation {
                    return;
                }
                self.text_extracting.remove(&page_index);
                if let Some(slot) = self.text_layers.get_mut(page_index) {
                    *slot = Some(layer);
                }
                cx.notify();
            }
            PdfWorkerResponse::SelectAllReady { generation } => {
                if self.load_generation != generation {
                    return;
                }
                self.apply_select_all_loaded(cx);
            }
        }
    }

    fn sync_jump_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let display = (self.current_page + 1).to_string();
        if self.page_jump_input.read(cx).value().as_ref() == display {
            return;
        }
        self.suppress_jump_sync = true;
        self.page_jump_input.update(cx, |state, cx| {
            state.set_value(display, window, cx);
        });
        self.suppress_jump_sync = false;
    }

    fn effective_zoom(&self, viewport_w: f32) -> f32 {
        if self.fit_width
            && let Some(&(page_w, _)) = self
                .page_dimensions
                .get(self.current_page)
                .or_else(|| self.page_dimensions.first())
        {
            let avail = (viewport_w - PDF_VIEWPORT_PAD_X_PX * 2.0 - 24.0).max(240.0);
            return (avail / page_w.max(1.0)).clamp(PDF_MIN_ZOOM, PDF_MAX_ZOOM);
        }
        self.zoom.clamp(PDF_MIN_ZOOM, PDF_MAX_ZOOM)
    }

    fn zoom_bucket(zoom: f32, hidpi: f32) -> u16 {
        ((zoom * hidpi * 100.0).round() as u16).max(25)
    }

    pub fn set_zoom(&mut self, next_zoom: f32, cx: &mut Context<Self>) {
        self.fit_width = false;
        let clamped = (next_zoom * 100.0).round() / 100.0;
        let clamped = clamped.clamp(PDF_MIN_ZOOM, PDF_MAX_ZOOM);
        if (self.zoom - clamped).abs() > 0.001 {
            self.zoom = clamped;
            cx.notify();
        }
    }

    pub fn zoom_in(&mut self, cx: &mut Context<Self>) {
        let cur = self.effective_zoom(self.last_viewport_width);
        self.set_zoom(cur + PDF_ZOOM_STEP, cx);
    }

    pub fn zoom_out(&mut self, cx: &mut Context<Self>) {
        let cur = self.effective_zoom(self.last_viewport_width);
        self.set_zoom(cur - PDF_ZOOM_STEP, cx);
    }

    pub fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        self.fit_width = false;
        self.zoom = 1.0;
        cx.notify();
    }

    pub fn toggle_fit_width(&mut self, cx: &mut Context<Self>) {
        self.fit_width = !self.fit_width;
        if !self.fit_width {
            self.zoom = self.effective_zoom(self.last_viewport_width);
        }
        cx.notify();
    }

    pub fn jump_to_page(&mut self, page_index: usize, cx: &mut Context<Self>) {
        if self.page_dimensions.is_empty() {
            return;
        }
        let target = page_index.min(self.page_dimensions.len() - 1);
        let zoom = self.effective_zoom(self.last_viewport_width);
        let mut y = PDF_VIEWPORT_PAD_Y_PX;
        for &(_, h) in &self.page_dimensions[..target] {
            y += h * zoom + PDF_PAGE_GAP_PX;
        }
        self.current_page = target;
        self.scroll_handle
            .set_offset(point(self.scroll_handle.offset().x, px(-y.max(0.0))));
        cx.notify();
    }

    fn update_current_page_from_scroll(&mut self, zoom: f32) {
        if self.page_dimensions.is_empty() {
            return;
        }
        let scroll_y: f32 = (-f32::from(self.scroll_handle.offset().y)).max(0.0);
        let mid_y = scroll_y + self.last_viewport_height * 0.35;
        let mut y = PDF_VIEWPORT_PAD_Y_PX;
        let mut active = 0usize;
        for (idx, &(_, h)) in self.page_dimensions.iter().enumerate() {
            let page_h = h * zoom;
            if mid_y >= y {
                active = idx;
            }
            if mid_y < y + page_h + PDF_PAGE_GAP_PX {
                break;
            }
            y += page_h + PDF_PAGE_GAP_PX;
        }
        self.current_page = active;
    }

    fn visible_page_range(&self, zoom: f32) -> Range<usize> {
        let scroll_top: f32 = (-f32::from(self.scroll_handle.offset().y)).max(0.0);
        visible_page_range_for_scroll(
            &self.page_dimensions,
            zoom,
            scroll_top,
            self.last_viewport_height,
            self.current_page,
        )
    }

    fn ensure_pages_scheduled(&mut self, range: Range<usize>, zoom: f32, hidpi: f32) {
        let Some(tx) = self.worker_tx.clone() else {
            return;
        };
        if range.is_empty() {
            return;
        }
        let bucket = Self::zoom_bucket(zoom, hidpi);
        let render_scale = (zoom * hidpi).clamp(0.5, 4.0);

        let _ = tx.send(PdfWorkerRequest::UpdateActiveBucket {
            bucket,
            visible_start: range.start,
            visible_end: range.end,
        });

        // Drop stale in-flight markers from previous zoom buckets (worker dropped them too).
        self.rendering_pages.retain(|&(_, b)| b == bucket);

        for page_index in range {
            let key = (page_index, bucket);
            if self.rendered_pages.contains_key(&key) {
                self.access_counter = self.access_counter.wrapping_add(1);
                self.render_access_seq.insert(key, self.access_counter);
            } else if !self.rendering_pages.contains(&key) && !self.failed_pages.contains_key(&key)
            {
                self.rendering_pages.insert(key);
                let _ = tx.send(PdfWorkerRequest::RenderPage {
                    page_index,
                    bucket,
                    scale: render_scale,
                });
            }

            if self
                .text_layers
                .get(page_index)
                .is_some_and(Option::is_none)
                && !self.text_extracting.contains(&page_index)
            {
                self.text_extracting.insert(page_index);
                let _ = tx.send(PdfWorkerRequest::ExtractText {
                    page_index,
                    urgent: false,
                });
            }
        }
    }

    fn retry_failed_page(&mut self, page_index: usize, bucket: u16, cx: &mut Context<Self>) {
        self.failed_pages.remove(&(page_index, bucket));
        cx.notify();
    }

    fn evict_render_cache_if_needed(&mut self) {
        while self.rendered_pages.len() > PDF_MAX_RENDER_CACHE_ENTRIES {
            let oldest = self
                .render_access_seq
                .iter()
                .min_by_key(|(_, seq)| **seq)
                .map(|(k, _)| *k);
            let Some(key) = oldest else {
                break;
            };
            self.rendered_pages.remove(&key);
            self.render_access_seq.remove(&key);
        }
    }

    fn best_cached_image(
        &self,
        page_index: usize,
        preferred_bucket: u16,
    ) -> Option<Arc<RenderImage>> {
        if let Some(img) = self.rendered_pages.get(&(page_index, preferred_bucket)) {
            return Some(img.clone());
        }
        // Fallback to nearest zoom bucket for this page while high-res zoom re-renders.
        self.rendered_pages
            .iter()
            .filter(|((p, _), _)| *p == page_index)
            .min_by_key(|((_, b), _)| b.abs_diff(preferred_bucket))
            .map(|(_, img)| img.clone())
    }

    fn hit_test_screen_point(&self, pos: Point<Pixels>) -> Option<(usize, f32, f32)> {
        let bounds_map = self.page_bounds.borrow();
        let mut best: Option<(f32, usize, Bounds<Pixels>)> = None;
        for (&page_idx, &b) in bounds_map.iter() {
            if b.contains(&pos) {
                let (pw, ph) = self.page_dimensions.get(page_idx).copied()?;
                let bw: f32 = b.size.width.into();
                let bh: f32 = b.size.height.into();
                if bw <= 0.0 || bh <= 0.0 {
                    return None;
                }
                let lx: f32 = (pos.x - b.origin.x).into();
                let ly: f32 = (pos.y - b.origin.y).into();
                return Some((page_idx, (lx / bw) * pw, (ly / bh) * ph));
            }
            let dx: f32 = if pos.x < b.left() {
                (b.left() - pos.x).into()
            } else if pos.x > b.right() {
                (pos.x - b.right()).into()
            } else {
                0.0
            };
            let dy: f32 = if pos.y < b.top() {
                (b.top() - pos.y).into()
            } else if pos.y > b.bottom() {
                (pos.y - b.bottom()).into()
            } else {
                0.0
            };
            let dist = dx * dx + dy * dy;
            if best.is_none_or(|(d, _, _)| dist < d) {
                best = Some((dist, page_idx, b));
            }
        }
        let (_, page_idx, b) = best?;
        let (pw, ph) = self.page_dimensions.get(page_idx).copied()?;
        let bw: f32 = b.size.width.into();
        let bh: f32 = b.size.height.into();
        if bw <= 0.0 || bh <= 0.0 {
            return None;
        }
        let lx: f32 = (pos.x - b.origin.x).into();
        let ly: f32 = (pos.y - b.origin.y).into();
        Some((
            page_idx,
            ((lx / bw) * pw).clamp(0.0, pw),
            ((ly / bh) * ph).clamp(0.0, ph),
        ))
    }

    pub fn selected_text(&self) -> String {
        self.selection
            .map(|sel| sel.extract_text(&self.text_layers))
            .unwrap_or_default()
    }

    pub fn has_selection(&self) -> bool {
        self.selection.is_some_and(|s| !s.is_empty())
    }

    pub fn copy_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let text = self.selected_text();
        if text.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        true
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.page_dimensions.is_empty() {
            return;
        }
        let missing: Vec<usize> = self
            .text_layers
            .iter()
            .enumerate()
            .filter_map(|(i, l)| l.is_none().then_some(i))
            .collect();

        if !missing.is_empty()
            && let Some(tx) = &self.worker_tx
        {
            for &idx in &missing {
                self.text_extracting.insert(idx);
            }
            let _ = tx.send(PdfWorkerRequest::ExtractAllText { pages: missing });
        }

        self.apply_select_all_loaded(cx);
    }

    fn apply_select_all_loaded(&mut self, cx: &mut Context<Self>) {
        let first = self
            .text_layers
            .iter()
            .enumerate()
            .find_map(|(i, l)| l.as_ref().filter(|t| !t.text.is_empty()).map(|_| i));
        let last = self
            .text_layers
            .iter()
            .enumerate()
            .rev()
            .find_map(|(i, l)| {
                l.as_ref()
                    .filter(|t| !t.text.is_empty())
                    .map(|t| (i, t.text.len()))
            });
        if let (Some(first_page), Some((last_page, last_len))) = (first, last) {
            self.selection = Some(PdfSelection::new(
                PdfTextPos {
                    page: first_page,
                    offset: 0,
                },
                PdfTextPos {
                    page: last_page,
                    offset: last_len,
                },
            ));
            cx.notify();
        }
    }

    fn handle_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle, cx);
        let Some((page_idx, x_pt, y_pt)) = self.hit_test_screen_point(event.position) else {
            self.selection = None;
            self.is_selecting = false;
            cx.notify();
            return;
        };
        let Some(layer) = self.text_layers.get(page_idx).and_then(|l| l.as_ref()) else {
            if let Some(tx) = &self.worker_tx {
                self.text_extracting.insert(page_idx);
                let _ = tx.send(PdfWorkerRequest::ExtractText {
                    page_index: page_idx,
                    urgent: true,
                });
            }
            self.selection = None;
            self.is_selecting = false;
            cx.notify();
            return;
        };

        if event.click_count >= 3 {
            if let Some(range) = layer.line_range_at(x_pt, y_pt) {
                self.selection = Some(PdfSelection::new(
                    PdfTextPos {
                        page: page_idx,
                        offset: range.start,
                    },
                    PdfTextPos {
                        page: page_idx,
                        offset: range.end,
                    },
                ));
                self.is_selecting = false;
                cx.notify();
            }
            return;
        }
        if event.click_count == 2 {
            if let Some(range) = layer.word_range_at(x_pt, y_pt) {
                self.selection = Some(PdfSelection::new(
                    PdfTextPos {
                        page: page_idx,
                        offset: range.start,
                    },
                    PdfTextPos {
                        page: page_idx,
                        offset: range.end,
                    },
                ));
                self.is_selecting = false;
                cx.notify();
            }
            return;
        }

        if let Some(offset) = layer.hit_test(x_pt, y_pt) {
            let pos = PdfTextPos {
                page: page_idx,
                offset,
            };
            self.selection = Some(PdfSelection::new(pos, pos));
            self.is_selecting = true;
            cx.notify();
        } else {
            self.selection = None;
            self.is_selecting = false;
            cx.notify();
        }
    }

    fn handle_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_selecting {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.is_selecting = false;
            return;
        }
        let Some((page_idx, x_pt, y_pt)) = self.hit_test_screen_point(event.position) else {
            return;
        };
        let Some(layer) = self.text_layers.get(page_idx).and_then(|l| l.as_ref()) else {
            return;
        };
        if let Some(offset) = layer.hit_test(x_pt, y_pt)
            && let Some(sel) = &mut self.selection
        {
            let next_head = PdfTextPos {
                page: page_idx,
                offset,
            };
            if sel.head != next_head {
                sel.head = next_head;
                cx.notify();
            }
        }
    }

    fn handle_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.is_selecting = false;
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let mods = &event.keystroke.modifiers;
        let primary = mods.control || mods.platform;

        if primary && !mods.alt {
            match key {
                "c" => {
                    if self.copy_selection(cx) {
                        cx.stop_propagation();
                    }
                    return;
                }
                "a" => {
                    self.select_all(cx);
                    cx.stop_propagation();
                    return;
                }
                "=" | "+" => {
                    self.zoom_in(cx);
                    cx.stop_propagation();
                    return;
                }
                "-" => {
                    self.zoom_out(cx);
                    cx.stop_propagation();
                    return;
                }
                "0" => {
                    self.reset_zoom(cx);
                    cx.stop_propagation();
                    return;
                }
                _ => {}
            }
        }

        match key {
            "escape" if self.selection.is_some() => {
                self.selection = None;
                self.is_selecting = false;
                cx.notify();
                cx.stop_propagation();
            }
            "pageup" => {
                self.jump_to_page(self.current_page.saturating_sub(1), cx);
                cx.stop_propagation();
            }
            "pagedown" => {
                self.jump_to_page(self.current_page.saturating_add(1), cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn render_toolbar(&self, zoom: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let page_count = self.page_dimensions.len();
        let can_prev = self.current_page > 0;
        let can_next = page_count > 0 && self.current_page + 1 < page_count;
        let zoom_pct = format!("{}%", (zoom * 100.0).round() as u32);
        let fit_active = self.fit_width;

        h_flex()
            .id("pdf-viewer-toolbar")
            .w_full()
            .h(px(40.0))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .items_center()
            .justify_between()
            .bg(theme.secondary)
            .border_b_1()
            .border_color(theme.border)
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("pdf-prev-page")
                            .ghost()
                            .xsmall()
                            .disabled(!can_prev)
                            .label("Prev")
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.jump_to_page(this.current_page.saturating_sub(1), cx);
                            })),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("Page")
                            .child(
                                div()
                                    .w(px(52.0))
                                    .child(Input::new(&self.page_jump_input).xsmall()),
                            )
                            .child(SharedString::from(format!("/ {}", page_count.max(1)))),
                    )
                    .child(
                        Button::new("pdf-next-page")
                            .ghost()
                            .xsmall()
                            .disabled(!can_next)
                            .label("Next")
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.jump_to_page(this.current_page.saturating_add(1), cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .items_center()
                    .gap_1()
                    .child(
                        Button::new("pdf-zoom-out")
                            .ghost()
                            .xsmall()
                            .disabled(zoom <= PDF_MIN_ZOOM + 0.01)
                            .label("-")
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.zoom_out(cx);
                            })),
                    )
                    .child(
                        Button::new("pdf-zoom-reset")
                            .ghost()
                            .xsmall()
                            .label(zoom_pct)
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.reset_zoom(cx);
                            })),
                    )
                    .child(
                        Button::new("pdf-zoom-in")
                            .ghost()
                            .xsmall()
                            .disabled(zoom >= PDF_MAX_ZOOM - 0.01)
                            .label("+")
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.zoom_in(cx);
                            })),
                    )
                    .child(
                        Button::new("pdf-fit-width")
                            .xsmall()
                            .map(|btn| {
                                if fit_active {
                                    btn.primary()
                                } else {
                                    btn.ghost()
                                }
                            })
                            .label("Fit width")
                            .on_click(cx.listener(|this, _, _win, cx| {
                                this.toggle_fit_width(cx);
                            })),
                    ),
            )
            .into_any_element()
    }

    fn render_error_state(&self, err: &PdfErrorKind, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                v_flex()
                    .max_w(px(440.0))
                    .p_5()
                    .gap_2()
                    .rounded(px(10.0))
                    .bg(theme.secondary)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_md()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(ui_icon(UiIcon::Warning, 18.0, 0xe0ac2b))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(theme.foreground)
                                    .child(err.title()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(err.detail()),
                    ),
            )
            .into_any_element()
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let sb = self.scroll_handle.bounds();
        let measured_w: f32 = sb.size.width.into();
        let measured_h: f32 = sb.size.height.into();
        self.last_viewport_width = if measured_w > 120.0 {
            measured_w
        } else {
            f32::from(vp.width).max(360.0)
        };
        self.last_viewport_height = if measured_h > 120.0 {
            measured_h
        } else {
            (f32::from(vp.height) - 80.0).max(240.0)
        };
        let hidpi = window.scale_factor().clamp(1.0, 2.5);
        let zoom = self.effective_zoom(self.last_viewport_width);
        let bucket = Self::zoom_bucket(zoom, hidpi);

        self.update_current_page_from_scroll(zoom);
        if !self
            .page_jump_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window)
        {
            self.sync_jump_input(window, cx);
        }

        let visible_range = self.visible_page_range(zoom);
        self.ensure_pages_scheduled(visible_range, zoom, hidpi);

        let theme = cx.theme();
        let bg = theme.background;
        let border = theme.border;
        let muted = theme.muted_foreground;
        let selection_color = theme.selection;

        self.page_bounds.borrow_mut().clear();

        let body: AnyElement = if let Some(err) = &self.error {
            self.render_error_state(err, cx)
        } else if self.loading {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(muted)
                .child("Loading PDF…")
                .into_any_element()
        } else {
            let mut pages_col = v_flex()
                .min_w_full()
                .items_center()
                .py(px(PDF_VIEWPORT_PAD_Y_PX))
                .px(px(PDF_VIEWPORT_PAD_X_PX))
                .gap(px(PDF_PAGE_GAP_PX));

            for (page_idx, &(w_pt, h_pt)) in self.page_dimensions.iter().enumerate() {
                let disp_w = (w_pt * zoom).max(1.0);
                let disp_h = (h_pt * zoom).max(1.0);
                let cached_img = self.best_cached_image(page_idx, bucket);
                let page_error = self.failed_pages.get(&(page_idx, bucket)).cloned();

                let sel_rects = self
                    .selection
                    .and_then(|sel| {
                        let layer = self.text_layers.get(page_idx)?.as_ref()?;
                        let range = sel.page_byte_range(page_idx, layer.text.len())?;
                        Some(layer.selection_rects(range))
                    })
                    .unwrap_or_default();

                let mut page_box = div()
                    .id(("pdf-page-frame", page_idx))
                    .relative()
                    .flex_shrink_0()
                    .w(px(disp_w))
                    .h(px(disp_h))
                    .bg(rgb(0xffffff))
                    .border_1()
                    .border_color(border)
                    .rounded(px(4.0))
                    .shadow_md()
                    .overflow_hidden()
                    .cursor_text();

                if let Some(render_img) = cached_img {
                    page_box = page_box.child(
                        img(ImageSource::Render(render_img))
                            .size_full()
                            .object_fit(ObjectFit::Fill),
                    );
                } else if let Some(err_msg) = page_error {
                    page_box = page_box.child(
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .gap_2()
                            .p_4()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0x991b1b))
                                    .child(SharedString::from(format!(
                                        "Failed to render page {}",
                                        page_idx + 1
                                    ))),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x6b7280))
                                    .child(SharedString::from(err_msg)),
                            )
                            .child(
                                Button::new(("pdf-retry-page", page_idx))
                                    .ghost()
                                    .xsmall()
                                    .label("Retry")
                                    .on_click(cx.listener(move |this, _, _win, cx| {
                                        this.retry_failed_page(page_idx, bucket, cx);
                                    })),
                            ),
                    );
                } else {
                    page_box = page_box.child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(rgb(0x6b7280))
                            .child(SharedString::from(format!("Page {}", page_idx + 1))),
                    );
                }

                page_box = page_box.child(PdfPageSelectionOverlay {
                    page_index: page_idx,
                    page_width_pt: w_pt,
                    page_height_pt: h_pt,
                    selection_rects_pt: sel_rects,
                    selection_color,
                    page_bounds: self.page_bounds.clone(),
                });

                pages_col = pages_col.child(page_box);
            }

            let weak_menu = cx.entity().downgrade();
            let weak_scroll = cx.entity().downgrade();
            let scroll_viewport = div()
                .id("pdf-viewer-scroll-surface")
                .absolute()
                .inset_0()
                .overflow_scroll()
                .track_scroll(&self.scroll_handle)
                .on_scroll(cx.listener(|_this, _ev, _win, cx| {
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::handle_mouse_down))
                .on_mouse_move(cx.listener(Self::handle_mouse_move))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::handle_mouse_up))
                .child(pages_col);

            div()
                .id("pdf-viewer-viewport-host")
                .relative()
                .size_full()
                .min_h_0()
                .overflow_hidden()
                .child(scroll_viewport)
                .child(PdfScrollObserver {
                    scroll_handle: self.scroll_handle.clone(),
                    last_observed: self.last_observed_scroll.clone(),
                    view: weak_scroll,
                })
                .child(
                    div()
                        .absolute()
                        .top(px(8.0))
                        .bottom(px(8.0))
                        .right(px(4.0))
                        .w(px(12.0))
                        .child(Scrollbar::vertical(&self.scroll_handle)),
                )
                .context_menu(move |menu, _win, cx| {
                    let (has_sel, selected_text) = weak_menu
                        .read_with(cx, |this, _| (this.has_selection(), this.selected_text()))
                        .unwrap_or((false, String::new()));

                    let weak_copy = weak_menu.clone();
                    let weak_search = weak_menu.clone();
                    let weak_all = weak_menu.clone();
                    let query = selected_text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");

                    menu.item(PopupMenuItem::new("Copy").disabled(!has_sel).on_click(
                        move |_ev, _win, cx| {
                            let _ = weak_copy.update(cx, |this, cx| {
                                this.copy_selection(cx);
                            });
                        },
                    ))
                    .item(
                        PopupMenuItem::new("Search")
                            .disabled(query.is_empty())
                            .on_click(move |_ev, win, cx| {
                                let q = query.clone();
                                let weak = weak_search.clone();
                                win.defer(cx, move |_win, cx| {
                                    let _ = weak.update(cx, |_this, cx| {
                                        cx.emit(PdfViewEvent::SearchInNotesRequested { query: q });
                                    });
                                });
                            }),
                    )
                    .separator()
                    .item(
                        PopupMenuItem::new("Select All").on_click(move |_ev, _win, cx| {
                            let _ = weak_all.update(cx, |this, cx| {
                                this.select_all(cx);
                            });
                        }),
                    )
                })
                .into_any_element()
        };

        v_flex()
            .id("pdf-viewer-root")
            .key_context("PdfViewer")
            .track_focus(&self.focus_handle)
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .bg(bg)
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(self.render_toolbar(zoom, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a valid minimal multi-page PDF 1.4 byte buffer with real Helvetica text streams.
    pub(crate) fn build_minimal_test_pdf(page_lines: &[&[&str]]) -> Vec<u8> {
        let mut out = Vec::<u8>::new();
        out.extend_from_slice(b"%PDF-1.4\n");

        let mut offsets: Vec<usize> = vec![0]; // object 0 is free

        let num_pages = page_lines.len();
        // Object layout:
        // 1: Catalog
        // 2: Pages
        // 3: Font /F1 (Helvetica)
        // For each page i in 0..num_pages:
        //   page_obj_id = 4 + i * 2
        //   content_obj_id = 5 + i * 2
        let mut kids = String::new();
        for i in 0..num_pages {
            kids.push_str(&format!("{} 0 R ", 4 + i * 2));
        }

        let push_obj = |buf: &mut Vec<u8>, offs: &mut Vec<usize>, id: usize, body: &[u8]| {
            offs.push(buf.len());
            buf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
            buf.extend_from_slice(body);
            buf.extend_from_slice(b"\nendobj\n");
        };

        push_obj(
            &mut out,
            &mut offsets,
            1,
            b"<< /Type /Catalog /Pages 2 0 R >>",
        );
        push_obj(
            &mut out,
            &mut offsets,
            2,
            format!("<< /Type /Pages /Kids [ {kids}] /Count {num_pages} >>").as_bytes(),
        );
        push_obj(
            &mut out,
            &mut offsets,
            3,
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
        );

        for (i, lines) in page_lines.iter().enumerate() {
            let page_id = 4 + i * 2;
            let content_id = 5 + i * 2;
            let page_dict = format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            );
            push_obj(&mut out, &mut offsets, page_id, page_dict.as_bytes());

            let mut stream = String::new();
            let mut y = 720.0_f32;
            for line in *lines {
                let escaped = line
                    .replace('\\', "\\\\")
                    .replace('(', "\\(")
                    .replace(')', "\\)");
                stream.push_str(&format!("BT /F1 16 Tf 72 {y:.1} Td ({escaped}) Tj ET\n"));
                y -= 28.0;
            }
            let content_body = format!(
                "<< /Length {} >>\nstream\n{}endstream",
                stream.len(),
                stream
            );
            push_obj(&mut out, &mut offsets, content_id, content_body.as_bytes());
        }

        let xref_offset = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", offsets.len()).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for off in &offsets[1..] {
            out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
                offsets.len()
            )
            .as_bytes(),
        );
        out
    }

    #[test]
    fn hayro_rasterizes_and_pdf_oxide_extracts_text_with_valid_top_left_boxes() {
        let bytes = Arc::new(build_minimal_test_pdf(&[
            &["Hello Collectives PDF", "Second line on page one"],
            &["Page two summary text"],
        ]));

        let meta = parse_pdf_metadata(bytes.clone()).expect("minimal PDF must parse");
        assert_eq!(meta.page_dimensions.len(), 2);
        assert!((meta.page_dimensions[0].0 - 612.0).abs() < 1.0);
        assert!((meta.page_dimensions[0].1 - 792.0).abs() < 1.0);

        let (w, h, rgba) =
            rasterize_pdf_page_rgba(bytes.clone(), 0, 1.0).expect("page 0 must rasterize");
        assert!(w >= 600 && h >= 780);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
        // Verify non-white text pixels were actually drawn onto the white page canvas!
        let dark_pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 200 || px[1] < 200 || px[2] < 200)
            .count();
        assert!(
            dark_pixels > 50,
            "expected rasterized glyph pixels on page 0, got {dark_pixels}"
        );

        let render_img = rgba_to_render_image(w, h, rgba);
        assert!(render_img.is_some());

        let layer0 =
            extract_pdf_page_text_layer(bytes.clone(), 0).expect("page 0 text layer must extract");
        assert!(
            layer0.text.contains("Hello Collectives PDF"),
            "extracted text was: {:?}",
            layer0.text
        );
        assert!(
            layer0.text.contains("Second line on page one"),
            "extracted text was: {:?}",
            layer0.text
        );
        assert!(!layer0.lines.is_empty());

        // Verify coordinate transform flipped Y from bottom-left (~720) to top-left (~55..90).
        let first_line = &layer0.lines[0];
        assert!(
            first_line.rect.y < 150.0,
            "expected first line near top of page (y < 150), got {:?}",
            first_line.rect
        );
        assert!(
            first_line.rect.x >= 60.0 && first_line.rect.x <= 90.0,
            "expected x near 72pt, got {:?}",
            first_line.rect
        );
        assert!(first_line.rect.width > 50.0 && first_line.rect.height > 5.0);

        if layer0.lines.len() >= 2 {
            assert!(
                layer0.lines[1].rect.y > layer0.lines[0].rect.y,
                "second line should be below first line in top-left screen coords"
            );
        }

        let layer1 = extract_pdf_page_text_layer(bytes, 1).expect("page 1 text layer must extract");
        assert!(
            layer1.text.contains("Page two summary text"),
            "page 1 extracted text was: {:?}",
            layer1.text
        );
    }

    #[test]
    fn pdf_selection_hit_testing_highlight_rects_and_multipage_copy() {
        let bytes = Arc::new(build_minimal_test_pdf(&[
            &["Hello Collectives PDF"],
            &["Second Page Content"],
        ]));
        let layer0 = extract_pdf_page_text_layer(bytes.clone(), 0).unwrap();
        let layer1 = extract_pdf_page_text_layer(bytes, 1).unwrap();

        let first_line = &layer0.lines[0];
        // Hit-test near left start and right end of the first line.
        let start_off = layer0
            .hit_test(first_line.rect.x + 1.0, first_line.rect.center_y())
            .expect("hit_test start");
        let end_off = layer0
            .hit_test(first_line.rect.right() + 5.0, first_line.rect.center_y())
            .expect("hit_test end");
        assert!(start_off < end_off);

        let sel_single = PdfSelection::new(
            PdfTextPos {
                page: 0,
                offset: start_off,
            },
            PdfTextPos {
                page: 0,
                offset: end_off,
            },
        );
        let pages = vec![Some(layer0.clone()), Some(layer1.clone())];
        let copied_single = sel_single.extract_text(&pages);
        assert!(
            copied_single.contains("Collectives"),
            "copied single-page text: {copied_single:?}"
        );

        // Double-click word selection on "Hello"
        let word_range = layer0
            .word_range_at(first_line.rect.x + 5.0, first_line.rect.center_y())
            .expect("word_range_at");
        let word_str = &layer0.text[word_range.clone()];
        assert!(
            word_str.contains("Hello"),
            "double-click word was: {word_str:?}"
        );

        // Selection highlight rects are merged cleanly per line
        let rects = layer0.selection_rects(start_off..end_off);
        assert_eq!(rects.len(), 1);
        assert!(rects[0].width > 50.0);

        // Multi-page selection (also verifying reversed anchor > head works)
        let sel_multi = PdfSelection::new(
            PdfTextPos {
                page: 1,
                offset: layer1.text.len(),
            },
            PdfTextPos { page: 0, offset: 0 },
        );
        let copied_multi = sel_multi.extract_text(&pages);
        assert!(copied_multi.contains("Hello Collectives PDF"));
        assert!(copied_multi.contains("Second Page Content"));
        assert!(copied_multi.contains("\n\n"));
    }

    #[test]
    fn corrupt_pdf_returns_graceful_error() {
        let bad = Arc::new(b"not a real pdf document".to_vec());
        let err = parse_pdf_metadata(bad).expect_err("corrupt PDF must return Err");
        assert!(matches!(err, PdfErrorKind::Invalid(_)));
        assert!(!err.title().is_empty());
        assert!(!err.detail().is_empty());
    }

    #[test]
    fn visible_page_range_advances_smoothly_as_scroll_offset_moves() {
        let dims = vec![(612.0, 792.0); 10];
        let r0 = visible_page_range_for_scroll(&dims, 1.0, 0.0, 700.0, 0);
        assert_eq!(r0, 0..3);

        // Scroll down to page 4 (index 4 starts around 24 + 4 * 812 = 3272)
        let r4 = visible_page_range_for_scroll(&dims, 1.0, 3272.0, 700.0, 0);
        assert!(r4.contains(&4));
        assert!(r4.contains(&3));
        assert!(r4.contains(&5));
        assert!(!r4.contains(&0));
    }

    #[test]
    fn single_parse_pdf_worker_prioritizes_visible_renders_and_extracts_text() {
        let bytes = Arc::new(build_minimal_test_pdf(&[
            &["Page One Alpha"],
            &["Page Two Beta"],
            &["Page Three Gamma"],
        ]));
        let (tx, rx) = spawn_pdf_worker(7, PdfWorkSource::Bytes(bytes));

        let loaded = rx.recv().expect("worker must emit Loaded");
        match loaded {
            PdfWorkerResponse::Loaded { generation, result } => {
                assert_eq!(generation, 7);
                let meta = result.expect("valid PDF metadata");
                assert_eq!(meta.page_dimensions.len(), 3);
            }
            _ => panic!("expected Loaded first"),
        }

        // Queue lazy text BEFORE page rasterization to confirm bitmaps still take priority!
        tx.send(PdfWorkerRequest::UpdateActiveBucket {
            bucket: 100,
            visible_start: 0,
            visible_end: 2,
        })
        .unwrap();
        tx.send(PdfWorkerRequest::ExtractText {
            page_index: 0,
            urgent: false,
        })
        .unwrap();
        tx.send(PdfWorkerRequest::RenderPage {
            page_index: 0,
            bucket: 100,
            scale: 1.0,
        })
        .unwrap();

        let first = rx.recv().expect("first work item");
        assert!(
            matches!(
                first,
                PdfWorkerResponse::PageRendered {
                    page_index: 0,
                    bucket: 100,
                    result: Ok(_),
                    ..
                }
            ),
            "visible page bitmap must complete ahead of lazy text extraction"
        );

        let second = rx.recv().expect("second work item");
        match second {
            PdfWorkerResponse::TextExtracted {
                page_index: 0,
                layer,
                ..
            } => {
                assert!(layer.text.contains("Page One Alpha"));
            }
            _ => panic!("expected TextExtracted for page 0"),
        }

        // Dropping tx must shut the worker thread down cleanly
        drop(tx);
        assert!(rx.recv().is_err());
    }
}
