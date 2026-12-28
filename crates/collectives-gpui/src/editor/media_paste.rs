//! Obsidian-style media paste, embed parsing (`![[file.ext]]` & `![alt](path)`),
//! collision-free attachment filename generation, and relative/collection path resolution.

use crate::state::normalize_path_key;
use crate::types::is_media_extension;
use gpui_kit::{ClipboardEntry, ClipboardItem, ImageFormat};
use regex::Regex;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Media category for inline Markdown embeds and standalone viewers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaEmbedKind {
    Image,
    Gif,
    Audio,
    Video,
}

impl MediaEmbedKind {
    pub fn from_extension(ext: &str) -> Option<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "png" | "webp" | "jpeg" | "jpg" => Some(Self::Image),
            "gif" => Some(Self::Gif),
            "mp3" | "wav" => Some(Self::Audio),
            "mp4" => Some(Self::Video),
            _ => None,
        }
    }

    pub fn from_path(path: &str) -> Option<Self> {
        let normalized = path.replace('\\', "/");
        let name = normalized.rsplit('/').next().unwrap_or("");
        let dot = name.rfind('.')?;
        if dot == 0 {
            return None;
        }
        Self::from_extension(&name[dot + 1..])
    }
}

/// Parsed Markdown media embed (`![[filename.ext|alt]]` or `![alt](path.ext)`).
#[derive(Debug, Clone, PartialEq)]
pub struct MediaEmbedSpec {
    pub target: String,
    pub alt: Option<String>,
    pub width_hint: Option<f32>,
    pub kind: MediaEmbedKind,
}

/// Clipboard media payload ready to persist into the active note's directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardMediaPayload {
    /// One or more existing media files copied from the OS file manager (`CF_HDROP`).
    Files(Vec<PathBuf>),
    /// Raw encoded image bytes (PNG, GIF, JPG, WEBP) from clipboard bitmap/image entry.
    Image {
        bytes: Vec<u8>,
        extension: &'static str,
    },
}

/// Result of persisting a pasted media file into the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedMediaFile {
    pub path: PathBuf,
    pub file_name: String,
    pub markdown_embed: String,
    pub copied_or_created: bool,
}

static OBSIDIAN_EMBED_EXACT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^!\[\[([^\]|]+?)(?:\|([^\]]+))?\]\]$").unwrap());
static MARKDOWN_IMAGE_EXACT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^!\[([^\]]*)\]\(([^)\r\n]+)\)$").unwrap());
static OBSIDIAN_EMBED_SCAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!\[\[([^\]|]+?)(?:\|([^\]]+))?\]\]").unwrap());
static MARKDOWN_IMAGE_SCAN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"!\[([^\]]*)\]\(([^)\r\n]+)\)").unwrap());

fn parse_obsidian_embed_parts(raw_target: &str, raw_meta: Option<&str>) -> Option<MediaEmbedSpec> {
    let target = raw_target.trim();
    if target.is_empty() {
        return None;
    }
    let kind = MediaEmbedKind::from_path(target)?;
    let mut alt = None;
    let mut width_hint = None;

    if let Some(meta) = raw_meta {
        for part in meta.split('|').map(str::trim).filter(|p| !p.is_empty()) {
            if width_hint.is_none()
                && let Some(width) = parse_obsidian_width(part)
            {
                width_hint = Some(width);
            } else if alt.is_none() {
                alt = Some(part.to_string());
            }
        }
    }

    Some(MediaEmbedSpec {
        target: target.to_string(),
        alt,
        width_hint,
        kind,
    })
}

fn parse_obsidian_width(token: &str) -> Option<f32> {
    let primary = token.split('x').next().unwrap_or(token).trim();
    let parsed = primary.parse::<f32>().ok()?;
    if parsed.is_finite() && (24.0..=4096.0).contains(&parsed) {
        Some(parsed)
    } else {
        None
    }
}

fn parse_markdown_image_parts(raw_alt: &str, raw_dest: &str) -> Option<MediaEmbedSpec> {
    let dest = strip_markdown_destination(raw_dest)?;
    let lower = dest.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:") {
        return None;
    }
    let kind = MediaEmbedKind::from_path(&dest)?;
    let trimmed_alt = raw_alt.trim();
    let mut alt = None;
    let mut width_hint = None;
    if !trimmed_alt.is_empty() {
        if let Some((label, size_part)) = trimmed_alt.rsplit_once('|')
            && let Some(width) = parse_obsidian_width(size_part.trim())
        {
            width_hint = Some(width);
            if !label.trim().is_empty() {
                alt = Some(label.trim().to_string());
            }
        } else if let Some(width) = parse_obsidian_width(trimmed_alt) {
            width_hint = Some(width);
        } else {
            alt = Some(trimmed_alt.to_string());
        }
    }
    Some(MediaEmbedSpec {
        target: dest,
        alt,
        width_hint,
        kind,
    })
}

fn strip_markdown_destination(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let without_angles = if let Some(inner) = trimmed.strip_prefix('<') {
        inner.split('>').next().unwrap_or("").trim()
    } else {
        // Strip optional title `"title"` after destination
        if let Some(quote_idx) = trimmed.find(" \"") {
            trimmed[..quote_idx].trim()
        } else if let Some(quote_idx) = trimmed.find(" '") {
            trimmed[..quote_idx].trim()
        } else {
            trimmed
        }
    };
    if without_angles.is_empty() {
        None
    } else {
        Some(without_angles.to_string())
    }
}

/// Parse a standalone Markdown line that consists solely of a supported media embed
/// (`![[file.png]]`, `![[file.mp4|600]]`, `![caption](assets/clip.gif)`).
pub fn parse_standalone_media_embed_line(line: &str) -> Option<MediaEmbedSpec> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(cap) = OBSIDIAN_EMBED_EXACT_RE.captures(trimmed) {
        return parse_obsidian_embed_parts(
            cap.get(1).map(|m| m.as_str()).unwrap_or(""),
            cap.get(2).map(|m| m.as_str()),
        );
    }
    if let Some(cap) = MARKDOWN_IMAGE_EXACT_RE.captures(trimmed) {
        return parse_markdown_image_parts(
            cap.get(1).map(|m| m.as_str()).unwrap_or(""),
            cap.get(2).map(|m| m.as_str()).unwrap_or(""),
        );
    }
    None
}

/// Extract supported media embeds occurring inline within a paragraph (outside inline code).
pub fn extract_inline_media_embeds(text: &str) -> Vec<MediaEmbedSpec> {
    let mut matches: Vec<(usize, MediaEmbedSpec)> = Vec::new();
    for cap in OBSIDIAN_EMBED_SCAN_RE.captures_iter(text) {
        let Some(whole) = cap.get(0) else {
            continue;
        };
        if crate::editor::commands::is_inside_markdown_code(text, whole.start()) {
            continue;
        }
        if let Some(spec) = parse_obsidian_embed_parts(
            cap.get(1).map(|m| m.as_str()).unwrap_or(""),
            cap.get(2).map(|m| m.as_str()),
        ) {
            matches.push((whole.start(), spec));
        }
    }
    for cap in MARKDOWN_IMAGE_SCAN_RE.captures_iter(text) {
        let Some(whole) = cap.get(0) else {
            continue;
        };
        if crate::editor::commands::is_inside_markdown_code(text, whole.start()) {
            continue;
        }
        if let Some(spec) = parse_markdown_image_parts(
            cap.get(1).map(|m| m.as_str()).unwrap_or(""),
            cap.get(2).map(|m| m.as_str()).unwrap_or(""),
        ) {
            matches.push((whole.start(), spec));
        }
    }
    matches.sort_by_key(|(start, _)| *start);
    matches.into_iter().map(|(_, spec)| spec).collect()
}

/// Percent-decode `%XX` sequences in local Markdown paths (e.g., `Pasted%20image.png`).
pub fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Resolve an Obsidian `![[filename.ext]]` or relative `![alt](rel/path.ext)` embed target to a
/// real file path on disk by checking:
/// 1. Direct/absolute path (if absolute and exists)
/// 2. Relative to the active note's parent directory
/// 3. Matching entry in the active collection (`collection_paths`), by relative suffix or basename
pub fn resolve_media_embed_path(
    target: &str,
    note_path: Option<&str>,
    collection_paths: &[String],
) -> Option<PathBuf> {
    let decoded = percent_decode_path(target.trim());
    if decoded.is_empty() {
        return None;
    }

    let raw_path = Path::new(&decoded);
    if raw_path.is_absolute() && raw_path.is_file() {
        return Some(raw_path.to_path_buf());
    }

    if let Some(note) = note_path
        && let Some(parent) = Path::new(note).parent()
    {
        let joined = parent.join(&decoded);
        if joined.is_file() {
            return Some(joined);
        }
    }

    let norm_target = normalize_path_key(&decoded);
    let target_basename = norm_target.rsplit('/').next().unwrap_or(&norm_target);

    // Prefer exact relative suffix matches before loose basename matches.
    let suffix_needle = format!("/{norm_target}");
    for candidate in collection_paths {
        let norm_cand = normalize_path_key(candidate);
        if (norm_cand == norm_target || norm_cand.ends_with(&suffix_needle))
            && Path::new(candidate).is_file()
        {
            return Some(PathBuf::from(candidate));
        }
    }
    for candidate in collection_paths {
        let norm_cand = normalize_path_key(candidate);
        let cand_base = norm_cand.rsplit('/').next().unwrap_or(&norm_cand);
        if cand_base == target_basename && Path::new(candidate).is_file() {
            return Some(PathBuf::from(candidate));
        }
    }

    None
}

/// Generate a collision-free file path inside `dir` for `(stem, ext)`.
/// Returns `dir/<stem>.<ext>`, or `dir/<stem> 1.<ext>`, `dir/<stem> 2.<ext>`, ... on collision.
pub fn generate_unique_filename(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let clean_stem = sanitize_filename_component(stem);
    let clean_stem = if clean_stem.is_empty() {
        "media".to_string()
    } else {
        clean_stem
    };
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let first = dir.join(format!("{clean_stem}.{clean_ext}"));
    if !first.exists() {
        return first;
    }
    for idx in 1..10_000u32 {
        let candidate = dir.join(format!("{clean_stem} {idx}.{clean_ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{clean_stem}-{}.{clean_ext}", uuid::Uuid::new_v4()))
}

/// Generate an Obsidian-style timestamped attachment path:
/// `Pasted image YYYYMMDDHHMMSS.<ext>` (with numeric suffix if a file already exists).
pub fn generate_pasted_image_filename(dir: &Path, ext: &str, timestamp: &str) -> PathBuf {
    let stem = format!("Pasted image {timestamp}");
    generate_unique_filename(dir, &stem, ext)
}

fn sanitize_filename_component(raw: &str) -> String {
    raw.chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// Extract supported media (copied files or clipboard image) from a GPUI `ClipboardItem`,
/// supplementing with a Win32 clipboard read when needed on Windows.
pub fn extract_clipboard_media(item: Option<&ClipboardItem>) -> Option<ClipboardMediaPayload> {
    if let Some(item) = item {
        // 1. Prefer copied media files (`ExternalPaths` / `CF_HDROP`) over thumbnails or filename text.
        let mut media_files = Vec::new();
        for entry in item.entries() {
            if let ClipboardEntry::ExternalPaths(external) = entry {
                for path in external.paths() {
                    if path.is_file()
                        && path
                            .extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(is_media_extension)
                    {
                        media_files.push(path.clone());
                    }
                }
            }
        }
        if !media_files.is_empty() {
            return Some(ClipboardMediaPayload::Files(media_files));
        }

        // 2. Otherwise inspect `ClipboardEntry::Image`.
        for entry in item.entries() {
            if let ClipboardEntry::Image(img) = entry
                && !img.bytes().is_empty()
                && let Some(payload) = encode_gpui_clipboard_image(img.bytes(), img.format)
            {
                return Some(payload);
            }
        }
    }

    // 3. Windows supplemental check (e.g., apps placing only `CF_DIBV5` or `PNG` not seen by GPUI).
    #[cfg(windows)]
    if let Some(payload) = read_win32_clipboard_media() {
        return Some(payload);
    }

    None
}

fn encode_gpui_clipboard_image(bytes: &[u8], format: ImageFormat) -> Option<ClipboardMediaPayload> {
    match format {
        ImageFormat::Png => Some(ClipboardMediaPayload::Image {
            bytes: bytes.to_vec(),
            extension: "png",
        }),
        ImageFormat::Gif => Some(ClipboardMediaPayload::Image {
            bytes: bytes.to_vec(),
            extension: "gif",
        }),
        ImageFormat::Jpeg => Some(ClipboardMediaPayload::Image {
            bytes: bytes.to_vec(),
            extension: "jpg",
        }),
        ImageFormat::Webp => Some(ClipboardMediaPayload::Image {
            bytes: bytes.to_vec(),
            extension: "webp",
        }),
        _ => {
            // Convert BMP (from Windows `CF_DIB`) or other raster formats to compact PNG.
            let png = transcode_image_bytes_to_png(bytes)?;
            Some(ClipboardMediaPayload::Image {
                bytes: png,
                extension: "png",
            })
        }
    }
}

/// Decode arbitrary supported raster image bytes (such as BMP/DIB) and re-encode as PNG.
pub fn transcode_image_bytes_to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let mut out = Cursor::new(Vec::new());
    decoded.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Persist a `ClipboardMediaPayload` into `target_dir` and return the saved file paths +
/// Obsidian-style `![[filename.ext]]` embed strings.
pub fn save_pasted_media(
    payload: ClipboardMediaPayload,
    target_dir: &Path,
) -> Result<Vec<PastedMediaFile>, String> {
    if !target_dir.exists() {
        std::fs::create_dir_all(target_dir).map_err(|e| {
            format!(
                "Could not create attachment directory '{}': {e}",
                target_dir.display()
            )
        })?;
    }

    match payload {
        ClipboardMediaPayload::Image { bytes, extension } => {
            let stamp = chrono::Local::now().format("%Y%m%d%H%M%S").to_string();
            let dest = generate_pasted_image_filename(target_dir, extension, &stamp);
            std::fs::write(&dest, &bytes)
                .map_err(|e| format!("Failed to save pasted image '{}': {e}", dest.display()))?;
            let file_name = dest
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("pasted.png")
                .to_string();
            let markdown_embed = format!("![[{file_name}]]");
            Ok(vec![PastedMediaFile {
                path: dest,
                file_name,
                markdown_embed,
                copied_or_created: true,
            }])
        }
        ClipboardMediaPayload::Files(sources) => {
            let mut results = Vec::new();
            let norm_target_dir = normalize_path_key(&target_dir.to_string_lossy());
            for src in sources {
                if !src.is_file() {
                    continue;
                }
                let ext = src
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if !is_media_extension(&ext) {
                    continue;
                }
                let src_parent_norm = src
                    .parent()
                    .map(|p| normalize_path_key(&p.to_string_lossy()))
                    .unwrap_or_default();

                // If the file is already in the note's directory, reuse it without duplicating.
                if src_parent_norm == norm_target_dir {
                    let file_name = src
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("media")
                        .to_string();
                    let markdown_embed = format!("![[{file_name}]]");
                    results.push(PastedMediaFile {
                        path: src,
                        file_name,
                        markdown_embed,
                        copied_or_created: false,
                    });
                    continue;
                }

                let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("media");
                let dest = generate_unique_filename(target_dir, stem, &ext);
                std::fs::copy(&src, &dest).map_err(|e| {
                    format!(
                        "Failed to copy '{}' to '{}': {e}",
                        src.display(),
                        dest.display()
                    )
                })?;
                let file_name = dest
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("media")
                    .to_string();
                let markdown_embed = format!("![[{file_name}]]");
                results.push(PastedMediaFile {
                    path: dest,
                    file_name,
                    markdown_embed,
                    copied_or_created: true,
                });
            }
            if results.is_empty() {
                return Err("No supported media files were found on the clipboard.".into());
            }
            Ok(results)
        }
    }
}

#[cfg(windows)]
fn read_win32_clipboard_media() -> Option<ClipboardMediaPayload> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
        RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP};
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    struct ClipGuard;
    impl Drop for ClipGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseClipboard();
            }
        }
    }

    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
    }
    let _guard = ClipGuard;

    // 1. Check CF_HDROP for copied media files
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok()
            && let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32)
        {
            let global = HGLOBAL(handle.0);
            let ptr = GlobalLock(global);
            if !ptr.is_null() {
                let hdrop = HDROP(ptr);
                let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
                let mut files = Vec::new();
                for idx in 0..count {
                    let len = DragQueryFileW(hdrop, idx, None) as usize;
                    if len == 0 {
                        continue;
                    }
                    let mut buf = vec![0u16; len + 1];
                    let read = DragQueryFileW(hdrop, idx, Some(&mut buf));
                    if read > 0
                        && let Ok(path_str) = String::from_utf16(&buf[..read as usize])
                    {
                        let p = PathBuf::from(path_str);
                        if p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(is_media_extension)
                        {
                            files.push(p);
                        }
                    }
                }
                let _ = GlobalUnlock(global);
                if !files.is_empty() {
                    return Some(ClipboardMediaPayload::Files(files));
                }
            }
        }
    }

    // 2. Check registered "PNG" clipboard format
    let png_fmt = unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) };
    if png_fmt != 0
        && let Some(bytes) = read_win32_clipboard_bytes(png_fmt)
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
    {
        return Some(ClipboardMediaPayload::Image {
            bytes,
            extension: "png",
        });
    }

    // 3. Check CF_DIBV5 or CF_DIB and transcode to PNG
    for fmt in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
        if let Some(dib) = read_win32_clipboard_bytes(fmt)
            && let Some(bmp) = dib_to_bmp_bytes(&dib)
            && let Some(png) = transcode_image_bytes_to_png(&bmp)
        {
            return Some(ClipboardMediaPayload::Image {
                bytes: png,
                extension: "png",
            });
        }
    }

    None
}

#[cfg(windows)]
fn read_win32_clipboard_bytes(format: u32) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{GetClipboardData, IsClipboardFormatAvailable};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return None;
        }
        let handle = GetClipboardData(format).ok()?;
        let global = HGLOBAL(handle.0);
        let size = GlobalSize(global);
        if size == 0 {
            return None;
        }
        let ptr = GlobalLock(global);
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr as *const u8, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// Prepend a 14-byte BITMAPFILEHEADER onto a Windows DIB (`CF_DIB` / `CF_DIBV5`) buffer.
pub fn dib_to_bmp_bytes(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?);
    let bit_count = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let colors_used = u32::from_le_bytes(dib[32..36].try_into().ok()?);

    let color_table_bytes = if bit_count <= 8 {
        let count = if colors_used == 0 {
            1u32 << bit_count
        } else {
            colors_used
        };
        count.saturating_mul(4)
    } else if header_size == 40 && compression == 3 {
        // BI_BITFIELDS masks for 40-byte BITMAPINFOHEADER
        12
    } else {
        0
    };

    let pixel_offset = 14u32
        .checked_add(header_size)?
        .checked_add(color_table_bytes)?;
    let total_size = 14u32.checked_add(u32::try_from(dib.len()).ok()?)?;

    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&total_size.to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_offset.to_le_bytes());
    bmp.extend_from_slice(dib);
    Some(bmp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    #[test]
    fn parses_obsidian_and_standard_markdown_media_embeds() {
        let img = parse_standalone_media_embed_line("![[Pasted image 20261227120000.png]]")
            .expect("obsidian png embed");
        assert_eq!(img.target, "Pasted image 20261227120000.png");
        assert_eq!(img.kind, MediaEmbedKind::Image);
        assert_eq!(img.alt, None);
        assert_eq!(img.width_hint, None);

        let sized = parse_standalone_media_embed_line("![[diagram.webp|Architecture|480]]")
            .expect("obsidian sized embed");
        assert_eq!(sized.target, "diagram.webp");
        assert_eq!(sized.alt.as_deref(), Some("Architecture"));
        assert_eq!(sized.width_hint, Some(480.0));

        let video = parse_standalone_media_embed_line("![[demo.mp4]]").expect("mp4 embed");
        assert_eq!(video.kind, MediaEmbedKind::Video);

        let audio = parse_standalone_media_embed_line("![[voice.wav]]").expect("wav embed");
        assert_eq!(audio.kind, MediaEmbedKind::Audio);

        let gif = parse_standalone_media_embed_line("![Loading](assets/spin.gif)").expect("gif");
        assert_eq!(gif.target, "assets/spin.gif");
        assert_eq!(gif.alt.as_deref(), Some("Loading"));
        assert_eq!(gif.kind, MediaEmbedKind::Gif);

        // Non-media Obsidian note embeds and remote URLs are not captured as local media embeds.
        assert!(parse_standalone_media_embed_line("![[OtherNote]]").is_none());
        assert!(parse_standalone_media_embed_line("![img](https://example.com/a.png)").is_none());
    }

    #[test]
    fn resolves_relative_and_collection_media_paths() {
        let temp = tempfile::tempdir().unwrap();
        let note_dir = temp.path().join("notes");
        let assets_dir = temp.path().join("shared_assets");
        std::fs::create_dir_all(&note_dir).unwrap();
        std::fs::create_dir_all(&assets_dir).unwrap();

        let note_path = note_dir.join("Guide.md");
        let local_img = note_dir.join("Pasted image 1.png");
        let collection_vid = assets_dir.join("clip.mp4");
        std::fs::write(&note_path, "# Guide").unwrap();
        std::fs::write(&local_img, b"png").unwrap();
        std::fs::write(&collection_vid, b"mp4").unwrap();

        let collection_paths = vec![collection_vid.to_string_lossy().to_string()];

        // Relative to note directory (including %20 decoding)
        let resolved_local = resolve_media_embed_path(
            "Pasted%20image%201.png",
            Some(&note_path.to_string_lossy()),
            &collection_paths,
        )
        .unwrap();
        assert_eq!(resolved_local, local_img);

        // Found via active collection paths by basename
        let resolved_col = resolve_media_embed_path(
            "clip.mp4",
            Some(&note_path.to_string_lossy()),
            &collection_paths,
        )
        .unwrap();
        assert_eq!(resolved_col, collection_vid);

        // Missing file returns None
        assert!(
            resolve_media_embed_path(
                "missing.jpg",
                Some(&note_path.to_string_lossy()),
                &collection_paths
            )
            .is_none()
        );
    }

    #[test]
    fn generates_collision_free_pasted_filenames_and_persists_media() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();

        let first = generate_pasted_image_filename(dir, "png", "20261227153000");
        assert_eq!(
            first.file_name().unwrap().to_str().unwrap(),
            "Pasted image 20261227153000.png"
        );
        std::fs::write(&first, b"one").unwrap();

        let second = generate_pasted_image_filename(dir, "png", "20261227153000");
        assert_eq!(
            second.file_name().unwrap().to_str().unwrap(),
            "Pasted image 20261227153000 1.png"
        );

        // Create a real synthetic PNG and persist it via `save_pasted_media`
        let mut png_bytes = Cursor::new(Vec::new());
        let img = ImageBuffer::from_pixel(2, 2, Rgba([10u8, 20, 30, 255]));
        img.write_to(&mut png_bytes, image::ImageFormat::Png)
            .unwrap();
        let saved = save_pasted_media(
            ClipboardMediaPayload::Image {
                bytes: png_bytes.into_inner(),
                extension: "png",
            },
            dir,
        )
        .unwrap();
        assert_eq!(saved.len(), 1);
        assert!(saved[0].path.is_file());
        assert!(saved[0].markdown_embed.starts_with("![[Pasted image "));
        assert!(saved[0].markdown_embed.ends_with(".png]]"));
    }

    #[test]
    fn copies_external_media_files_and_reuses_same_directory_files() {
        let src_dir = tempfile::tempdir().unwrap();
        let dst_dir = tempfile::tempdir().unwrap();

        let src_video = src_dir.path().join("demo.mp4");
        std::fs::write(&src_video, b"fake-mp4-data").unwrap();

        let first = save_pasted_media(
            ClipboardMediaPayload::Files(vec![src_video.clone()]),
            dst_dir.path(),
        )
        .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].file_name, "demo.mp4");
        assert_eq!(first[0].markdown_embed, "![[demo.mp4]]");
        assert!(first[0].copied_or_created);
        assert!(dst_dir.path().join("demo.mp4").is_file());

        // Copying from another folder again creates `demo 1.mp4`
        let second = save_pasted_media(
            ClipboardMediaPayload::Files(vec![src_video]),
            dst_dir.path(),
        )
        .unwrap();
        assert_eq!(second[0].file_name, "demo 1.mp4");
        assert_eq!(second[0].markdown_embed, "![[demo 1.mp4]]");

        // Pasting a file already inside `dst_dir` reuses it without creating a duplicate
        let same_dir = save_pasted_media(
            ClipboardMediaPayload::Files(vec![dst_dir.path().join("demo.mp4")]),
            dst_dir.path(),
        )
        .unwrap();
        assert_eq!(same_dir[0].file_name, "demo.mp4");
        assert!(!same_dir[0].copied_or_created);
    }

    #[test]
    fn extracts_inline_media_embeds_skipping_code_spans() {
        let text = "Check ![[a.png]] and `![[ignored.png]]` plus ![clip](sub/b.mp4).";
        let embeds = extract_inline_media_embeds(text);
        assert_eq!(embeds.len(), 2);
        assert_eq!(embeds[0].target, "a.png");
        assert_eq!(embeds[0].kind, MediaEmbedKind::Image);
        assert_eq!(embeds[1].target, "sub/b.mp4");
        assert_eq!(embeds[1].kind, MediaEmbedKind::Video);
    }
}
