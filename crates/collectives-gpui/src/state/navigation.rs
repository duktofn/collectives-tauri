use crate::state::document_session::{normalize_path_key, paths_equal};
use crate::types::{BacklinkItem, OutlineHeading, TabItem};
use regex::Regex;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tauri_app_lib::application::domain::{Collection, Entry, NoteLinkCandidate};
use tauri_app_lib::application::services::{self, AppServices};

pub const MAX_NAVIGATION_HISTORY: usize = 50;
pub const MAX_CACHED_LINK_STATUSES: usize = 1000;
pub const MAX_CACHED_PREVIEWS: usize = 100;
pub const PREVIEW_CACHE_TTL: Duration = Duration::from_secs(30);
pub const MAX_OUTLINE_HEADINGS: usize = 500;
pub const MAX_BACKLINKS: usize = 100;

/// Compute user-visible tab label from a file path (strips trailing `.md` case-insensitively).
pub fn tab_label_for_path(path: &str) -> String {
    let base = Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    base.strip_suffix(".md")
        .or_else(|| base.strip_suffix(".MD"))
        .unwrap_or(base)
        .to_string()
}

/// Per-collection open file tabs state (ported from `src/features/editor/editorTabs.ts`).
#[derive(Debug, Clone, Default)]
pub struct EditorTabsState {
    pub tabs_by_collection: HashMap<String, Vec<TabItem>>,
}

impl EditorTabsState {
    pub fn get_tabs(&self, collection_id: Option<&str>) -> &[TabItem] {
        let Some(cid) = collection_id else {
            return &[];
        };
        self.tabs_by_collection
            .get(cid)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn has_path(&self, collection_id: Option<&str>, path: Option<&str>) -> bool {
        let (Some(cid), Some(target)) = (collection_id, path) else {
            return false;
        };
        self.get_tabs(Some(cid))
            .iter()
            .any(|tab| paths_equal(Some(&tab.path), Some(target)))
    }

    /// Ensure a tab exists for `(collection_id, entry_id, path)`; updates metadata in place if present.
    /// For FolderRef child files, callers pass `entry_id = path`.
    pub fn ensure_tab(&mut self, collection_id: &str, entry_id: &str, path: &str) {
        if collection_id.is_empty() || path.is_empty() {
            return;
        }
        let label = tab_label_for_path(path);
        let tabs = self
            .tabs_by_collection
            .entry(collection_id.to_string())
            .or_default();
        if let Some(existing) = tabs
            .iter_mut()
            .find(|tab| paths_equal(Some(&tab.path), Some(path)))
        {
            existing.entry_id = entry_id.to_string();
            existing.path = path.to_string();
            existing.label = label;
            return;
        }
        tabs.push(TabItem {
            entry_id: entry_id.to_string(),
            path: path.to_string(),
            label,
        });
    }

    /// Neighbor selection on closing the active tab: right neighbor first, then left neighbor.
    pub fn get_next_tab_after_close(&self, collection_id: &str, path: &str) -> Option<TabItem> {
        let tabs = self.tabs_by_collection.get(collection_id)?;
        let idx = tabs
            .iter()
            .position(|tab| paths_equal(Some(&tab.path), Some(path)))?;
        if idx + 1 < tabs.len() {
            Some(tabs[idx + 1].clone())
        } else if idx > 0 {
            Some(tabs[idx - 1].clone())
        } else {
            None
        }
    }

    pub fn remove_tab(&mut self, collection_id: &str, path: &str) {
        if let Some(tabs) = self.tabs_by_collection.get_mut(collection_id) {
            tabs.retain(|tab| !paths_equal(Some(&tab.path), Some(path)));
        }
    }

    pub fn update_tab_path(&mut self, collection_id: &str, old_path: &str, new_path: &str) {
        if let Some(tabs) = self.tabs_by_collection.get_mut(collection_id) {
            for tab in tabs {
                if paths_equal(Some(&tab.path), Some(old_path)) {
                    let was_folder_ref = paths_equal(Some(&tab.entry_id), Some(old_path));
                    tab.path = new_path.to_string();
                    tab.label = tab_label_for_path(new_path);
                    if was_folder_ref {
                        tab.entry_id = new_path.to_string();
                    }
                }
            }
        }
    }

    pub fn clear_collection(&mut self, collection_id: &str) {
        if let Some(tabs) = self.tabs_by_collection.get_mut(collection_id) {
            tabs.clear();
        }
    }

    pub fn export_tabs(&self) -> HashMap<String, Vec<TabItem>> {
        self.tabs_by_collection.clone()
    }

    pub fn restore_tabs(&mut self, tabs: HashMap<String, Vec<TabItem>>) {
        self.tabs_by_collection = tabs;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryDirection {
    Back,
    Forward,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationItem {
    pub collection_id: String,
    pub entry_id: String,
    pub path: String,
    pub display_name: String,
    pub entry_type: String,
}

#[derive(Debug, Clone)]
struct HistoryState {
    items: Vec<NavigationItem>,
    cursor: isize,
    pending_cursor: Option<usize>,
}

impl Default for HistoryState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            cursor: -1,
            pending_cursor: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLinkPreviewCacheItem {
    pub display_name: String,
    pub path: String,
    pub preview: String,
    pub cached_at: Instant,
}

/// Bounded WikiLink resolution status + 30s preview snippet cache.
#[derive(Debug, Clone, Default)]
pub struct NoteLinkCache {
    statuses: HashMap<(String, String), bool>,
    status_order: VecDeque<(String, String)>,
    previews: HashMap<String, NoteLinkPreviewCacheItem>,
    preview_order: VecDeque<String>,
    pub epoch: u64,
}

impl NoteLinkCache {
    pub fn get_status(&self, collection_id: &str, note_name: &str) -> Option<bool> {
        self.statuses
            .get(&(collection_id.to_string(), note_name.to_lowercase()))
            .copied()
    }

    pub fn set_status(&mut self, collection_id: &str, note_name: &str, valid: bool) {
        let key = (collection_id.to_string(), note_name.to_lowercase());
        if !self.statuses.contains_key(&key) {
            while self.statuses.len() >= MAX_CACHED_LINK_STATUSES {
                if let Some(oldest) = self.status_order.pop_front() {
                    self.statuses.remove(&oldest);
                } else {
                    break;
                }
            }
            self.status_order.push_back(key.clone());
        }
        self.statuses.insert(key, valid);
    }

    pub fn get_preview(&mut self, path: &str, now: Instant) -> Option<NoteLinkPreviewCacheItem> {
        let key = normalize_path_key(path);
        let item = self.previews.get(&key)?.clone();
        if now.saturating_duration_since(item.cached_at) >= PREVIEW_CACHE_TTL {
            self.previews.remove(&key);
            self.preview_order.retain(|k| k != &key);
            return None;
        }
        // Touch LRU order.
        self.preview_order.retain(|k| k != &key);
        self.preview_order.push_back(key);
        Some(item)
    }

    pub fn set_preview(&mut self, item: NoteLinkPreviewCacheItem) {
        let key = normalize_path_key(&item.path);
        self.preview_order.retain(|k| k != &key);
        self.preview_order.push_back(key.clone());
        self.previews.insert(key, item);
        while self.previews.len() > MAX_CACHED_PREVIEWS {
            if let Some(oldest) = self.preview_order.pop_front() {
                self.previews.remove(&oldest);
            } else {
                break;
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.statuses.clear();
        self.status_order.clear();
        self.previews.clear();
        self.preview_order.clear();
        self.epoch = self.epoch.saturating_add(1);
    }
}

/// Coordinates serialized selection transitions, 50-entry two-phase back/forward history,
/// per-collection open tabs, WikiLink resolution/caching, and Outline + Backlinks extraction.
#[derive(Debug, Clone, Default)]
pub struct NavigationState {
    selection_transition_seq: u64,
    pub tabs: EditorTabsState,
    histories: HashMap<String, HistoryState>,
    pub link_cache: NoteLinkCache,
    pub active_outline: Vec<OutlineHeading>,
    pub active_backlinks: Vec<BacklinkItem>,
}

impl NavigationState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Increment and return a monotonic selection transition token (DEC-010 fast-click race guard).
    pub fn begin_selection_transition(&mut self) -> u64 {
        self.selection_transition_seq = self.selection_transition_seq.saturating_add(1);
        self.selection_transition_seq
    }

    pub fn is_selection_transition_current(&self, token: u64) -> bool {
        token == self.selection_transition_seq
    }

    pub fn invalidate_link_cache(&mut self) {
        self.link_cache.invalidate();
    }

    /// Record a committed navigation, committing `pending_cursor` when matching back/forward.
    pub fn record_navigation(&mut self, item: NavigationItem) {
        let state = self
            .histories
            .entry(item.collection_id.clone())
            .or_default();

        if let Some(pending) = state.pending_cursor
            && state
                .items
                .get(pending)
                .is_some_and(|existing| same_location(existing, &item))
        {
            state.items[pending] = item;
            state.cursor = pending as isize;
            state.pending_cursor = None;
            return;
        }

        if state.cursor >= 0 {
            let cur = state.cursor as usize;
            if state
                .items
                .get(cur)
                .is_some_and(|existing| same_location(existing, &item))
            {
                state.items[cur] = item;
                return;
            }
        }

        state.pending_cursor = None;
        let keep_len = (state.cursor + 1).max(0) as usize;
        state.items.truncate(keep_len);
        state.items.push(item);
        if state.items.len() > MAX_NAVIGATION_HISTORY {
            let overflow = state.items.len() - MAX_NAVIGATION_HISTORY;
            state.items.drain(0..overflow);
        }
        state.cursor = state.items.len() as isize - 1;
    }

    pub fn can_navigate_back(&self, collection_id: &str) -> bool {
        self.histories
            .get(collection_id)
            .is_some_and(|state| state.cursor > 0)
    }

    pub fn can_navigate_forward(&self, collection_id: &str) -> bool {
        self.histories.get(collection_id).is_some_and(|state| {
            state.cursor >= 0 && (state.cursor as usize) + 1 < state.items.len()
        })
    }

    /// Phase 1 of two-phase history navigation: peek target and arm `pending_cursor`.
    pub fn peek_history_target(
        &mut self,
        collection_id: &str,
        direction: HistoryDirection,
    ) -> Option<NavigationItem> {
        let state = self.histories.get_mut(collection_id)?;
        let target_cursor = match direction {
            HistoryDirection::Back => state.cursor - 1,
            HistoryDirection::Forward => state.cursor + 1,
        };
        if target_cursor < 0 || (target_cursor as usize) >= state.items.len() {
            return None;
        }
        let idx = target_cursor as usize;
        state.pending_cursor = Some(idx);
        state.items.get(idx).cloned()
    }

    /// Abort a peeked history navigation if the file switch was blocked or failed.
    pub fn cancel_history_navigation(&mut self, collection_id: &str) {
        if let Some(state) = self.histories.get_mut(collection_id) {
            state.pending_cursor = None;
        }
    }

    /// Resolve ranked WikiLink candidates per DEC-004/DEC-019 and update link status cache.
    pub fn resolve_note_link_candidates(
        &mut self,
        services: &AppServices,
        collection_id: &str,
        note_name: &str,
        source_path: Option<&str>,
    ) -> Result<Vec<NoteLinkCandidate>, String> {
        let candidates = services::resolve_wikilink(
            services,
            collection_id.to_string(),
            note_name.to_string(),
            source_path.map(str::to_string),
        )?;
        self.link_cache
            .set_status(collection_id, note_name, !candidates.is_empty());
        Ok(candidates)
    }

    /// Load or return a cached 30s preview snippet for a resolved note link candidate.
    pub fn get_or_load_preview_snippet(
        &mut self,
        services: &AppServices,
        candidate: &NoteLinkCandidate,
    ) -> Result<NoteLinkPreviewCacheItem, String> {
        let now = Instant::now();
        if let Some(cached) = self.link_cache.get_preview(&candidate.path, now) {
            return Ok(cached);
        }
        let snapshot = if let Some(ref root) = candidate.folder_ref_root_path {
            services::read_folderref_snapshot(services, root.clone(), candidate.path.clone())
        } else {
            services::read_file(services, candidate.path.clone())
        }
        .map_err(|error| error.to_string())?;

        let preview = build_preview_snippet(&snapshot.content);
        let item = NoteLinkPreviewCacheItem {
            display_name: candidate.display_name.clone(),
            path: candidate.path.clone(),
            preview,
            cached_at: now,
        };
        self.link_cache.set_preview(item.clone());
        Ok(item)
    }

    pub fn refresh_outline(&mut self, markdown: &str) {
        self.active_outline = extract_outline_headings(markdown);
    }

    pub fn refresh_backlinks(
        &mut self,
        services: &AppServices,
        collection: &Collection,
        target_path: &str,
    ) {
        self.active_backlinks = extract_backlinks(services, collection, target_path);
    }

    pub fn clear_reference_panels(&mut self) {
        self.active_outline.clear();
        self.active_backlinks.clear();
    }
}

fn same_location(left: &NavigationItem, right: &NavigationItem) -> bool {
    left.collection_id == right.collection_id && left.entry_id == right.entry_id
}

fn build_preview_snippet(content: &str) -> String {
    let mut lines = Vec::new();
    let mut total_chars = 0usize;
    for line in content.lines().take(12) {
        let trimmed = line.trim_end();
        if total_chars + trimmed.len() > 600 {
            let remaining = 600usize.saturating_sub(total_chars);
            let cut: String = trimmed.chars().take(remaining).collect();
            if !cut.is_empty() {
                lines.push(format!("{cut}…"));
            }
            break;
        }
        total_chars += trimmed.len() + 1;
        lines.push(trimmed.to_string());
    }
    lines.join("\n")
}

/// Extract `H1`–`H6` ATX and Setext Markdown headings outside fenced code blocks (capped at 500).
pub fn extract_outline_headings(markdown: &str) -> Vec<OutlineHeading> {
    let mut headings = Vec::new();
    let mut slug_counts: HashMap<String, usize> = HashMap::new();
    let lines: Vec<&str> = markdown.lines().collect();
    let mut in_fence: Option<(char, usize)> = None;

    let mut index = 0usize;
    while index < lines.len() && headings.len() < MAX_OUTLINE_HEADINGS {
        let line = lines[index];
        let trimmed = line.trim_start();

        // Track fenced code blocks (``` or ~~~).
        if let Some((fence_char, fence_len)) = in_fence {
            let count = trimmed.chars().take_while(|&c| c == fence_char).count();
            if count >= fence_len && trimmed[count..].trim().is_empty() {
                in_fence = None;
            }
            index += 1;
            continue;
        } else if let Some(first) = trimmed.chars().next()
            && (first == '`' || first == '~')
        {
            let count = trimmed.chars().take_while(|&c| c == first).count();
            if count >= 3 {
                in_fence = Some((first, count));
                index += 1;
                continue;
            }
        }

        // ATX heading (`#`..`######` followed by space/tab or EOL).
        if let Some((level, text)) = parse_atx_heading(trimmed) {
            let slug = unique_slug(&text, &mut slug_counts);
            headings.push(OutlineHeading {
                level,
                text,
                line: index + 1,
                slug,
            });
            index += 1;
            continue;
        }

        // Setext heading (`===` for H1, `---` for H2 on the next line).
        if !trimmed.is_empty() && index + 1 < lines.len() {
            let next_trimmed = lines[index + 1].trim();
            let setext_level = if !next_trimmed.is_empty() && next_trimmed.chars().all(|c| c == '=')
            {
                Some(1u8)
            } else if !next_trimmed.is_empty() && next_trimmed.chars().all(|c| c == '-') {
                Some(2u8)
            } else {
                None
            };
            if let Some(level) = setext_level {
                let text = trimmed.trim().to_string();
                let slug = unique_slug(&text, &mut slug_counts);
                headings.push(OutlineHeading {
                    level,
                    text,
                    line: index + 1,
                    slug,
                });
                index += 2;
                continue;
            }
        }

        index += 1;
    }

    headings
}

fn parse_atx_heading(trimmed: &str) -> Option<(u8, String)> {
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = &trimmed[hashes..];
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let text = rest.trim().trim_end_matches('#').trim().to_string();
    if text.is_empty() {
        return None;
    }
    Some((hashes as u8, text))
}

fn unique_slug(text: &str, counts: &mut HashMap<String, usize>) -> String {
    let mut base = String::new();
    let mut prev_dash = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                base.push(lower);
            }
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !base.is_empty() {
            base.push('-');
            prev_dash = true;
        }
    }
    let base = base.trim_end_matches('-').to_string();
    let base = if base.is_empty() {
        "heading".to_string()
    } else {
        base
    };
    let count = counts.entry(base.clone()).or_insert(0);
    *count += 1;
    if *count == 1 {
        base
    } else {
        format!("{base}-{}", *count)
    }
}

/// Extract backlinks referencing `target_path` from other Markdown notes in `collection` (capped at 100).
pub fn extract_backlinks(
    services: &AppServices,
    collection: &Collection,
    target_path: &str,
) -> Vec<BacklinkItem> {
    static WIKILINK_RE: OnceLock<Regex> = OnceLock::new();
    let regex = WIKILINK_RE
        .get_or_init(|| Regex::new(r"\[\[([^\[\]\r\n]+)\]\]").expect("valid wikilink regex"));

    let target_stem = Path::new(target_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if target_stem.is_empty() {
        return Vec::new();
    }
    let target_stem_lower = target_stem.to_lowercase();

    let mut files = Vec::new();
    fn collect_md(entries: &[Entry], out: &mut Vec<(String, String)>) {
        for entry in entries {
            match entry {
                Entry::File { id, path } => {
                    let is_md = Path::new(path)
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| {
                            e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown")
                        });
                    if is_md {
                        out.push((id.clone(), path.clone()));
                    }
                }
                Entry::Group { children, .. } => collect_md(children, out),
                Entry::FolderRef { .. } => {}
            }
        }
    }
    collect_md(&collection.entries, &mut files);

    let mut backlinks = Vec::new();
    for (entry_id, path) in files {
        if backlinks.len() >= MAX_BACKLINKS {
            break;
        }
        if paths_equal(Some(&path), Some(target_path)) {
            continue;
        }
        let Ok(snapshot) = services::read_file(services, path.clone()) else {
            continue;
        };
        let display_name = tab_label_for_path(&path);
        for (line_idx, line) in snapshot.content.lines().enumerate() {
            if backlinks.len() >= MAX_BACKLINKS {
                break;
            }
            let matched = regex.captures_iter(line).any(|caps| {
                let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("");
                let without_alias = raw.split('|').next().unwrap_or(raw);
                let note_part = without_alias
                    .split('#')
                    .next()
                    .unwrap_or(without_alias)
                    .trim();
                let note_stem = note_part
                    .strip_suffix(".md")
                    .or_else(|| note_part.strip_suffix(".MD"))
                    .unwrap_or(note_part);
                note_stem.to_lowercase() == target_stem_lower
            });
            if matched {
                backlinks.push(BacklinkItem {
                    entry_id: entry_id.clone(),
                    display_name: display_name.clone(),
                    path: path.clone(),
                    snippet: line.trim().to_string(),
                    line: line_idx + 1,
                });
            }
        }
    }
    backlinks
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::BackendRuntime;
    use tauri_app_lib::platform_paths::AppPaths;

    #[test]
    fn editor_tabs_neighbor_selection_and_folder_ref_handling() {
        let mut tabs = EditorTabsState::default();
        tabs.ensure_tab("col-1", "e1", "/notes/Alpha.md");
        tabs.ensure_tab("col-1", "e2", "/notes/Beta.md");
        tabs.ensure_tab("col-1", "/vault/child.md", "/vault/child.md");

        assert_eq!(tabs.get_tabs(Some("col-1")).len(), 3);
        assert_eq!(tabs.get_tabs(Some("col-1"))[0].label, "Alpha");
        assert!(tabs.has_path(Some("col-1"), Some("/vault/child.md")));

        // Closing first tab activates right neighbor (`Beta`).
        assert_eq!(
            tabs.get_next_tab_after_close("col-1", "/notes/Alpha.md")
                .unwrap()
                .label,
            "Beta"
        );
        // Closing last tab activates left neighbor (`Beta`).
        assert_eq!(
            tabs.get_next_tab_after_close("col-1", "/vault/child.md")
                .unwrap()
                .label,
            "Beta"
        );

        tabs.remove_tab("col-1", "/notes/Beta.md");
        assert_eq!(tabs.get_tabs(Some("col-1")).len(), 2);
    }

    #[test]
    fn two_phase_navigation_history_preserves_forward_stack_and_caps_at_50() {
        let mut nav = NavigationState::new();
        for i in 0..55 {
            nav.record_navigation(NavigationItem {
                collection_id: "c1".into(),
                entry_id: format!("e-{i}"),
                path: format!("/notes/{i}.md"),
                display_name: format!("{i}"),
                entry_type: "file".into(),
            });
        }
        assert!(nav.can_navigate_back("c1"));
        assert!(!nav.can_navigate_forward("c1"));

        // Peek back -> commit -> forward becomes available.
        let target = nav
            .peek_history_target("c1", HistoryDirection::Back)
            .unwrap();
        assert_eq!(target.entry_id, "e-53");
        nav.record_navigation(target);
        assert!(nav.can_navigate_forward("c1"));

        // Peek back -> cancel -> cursor unchanged.
        let _ = nav.peek_history_target("c1", HistoryDirection::Back);
        nav.cancel_history_navigation("c1");
        let fwd = nav
            .peek_history_target("c1", HistoryDirection::Forward)
            .unwrap();
        assert_eq!(fwd.entry_id, "e-54");
    }

    #[test]
    fn outline_skips_code_fences_and_extracts_atx_and_setext() {
        let md =
            "# Title\n\n```md\n# Not a heading\n```\n\nSetext H2\n---------\n\n### Sub\n### Sub\n";
        let outline = extract_outline_headings(md);
        assert_eq!(outline.len(), 4);
        assert_eq!(outline[0].level, 1);
        assert_eq!(outline[0].text, "Title");
        assert_eq!(outline[1].level, 2);
        assert_eq!(outline[1].text, "Setext H2");
        assert_eq!(outline[2].slug, "sub");
        assert_eq!(outline[3].slug, "sub-2");
    }

    #[test]
    fn wikilink_resolution_preview_cache_and_backlinks_work() {
        let temp = tempfile::tempdir().unwrap();
        let runtime =
            BackendRuntime::initialize(AppPaths::from_root(temp.path().join("app"))).unwrap();
        let col = services::create_collection(&runtime.services, "Links".to_string()).unwrap();
        let target = temp.path().join("Target.md");
        let source = temp.path().join("Source.md");
        std::fs::write(&target, "# Target Note\nLine two\n").unwrap();
        std::fs::write(&source, "Links to [[Target#Intro|my target]] here.\n").unwrap();

        services::add_file_entries(
            &runtime.services,
            col.id.clone(),
            vec![
                target.to_string_lossy().into_owned(),
                source.to_string_lossy().into_owned(),
            ],
        )
        .unwrap();
        let loaded_col = runtime.services.collections.load(&col.id).unwrap();

        let mut nav = NavigationState::new();
        let candidates = nav
            .resolve_note_link_candidates(
                &runtime.services,
                &col.id,
                "Target",
                Some(&source.to_string_lossy()),
            )
            .unwrap();
        assert_eq!(candidates.len(), 1);
        assert_eq!(nav.link_cache.get_status(&col.id, "target"), Some(true));

        let preview = nav
            .get_or_load_preview_snippet(&runtime.services, &candidates[0])
            .unwrap();
        assert!(preview.preview.contains("# Target Note"));

        nav.refresh_backlinks(&runtime.services, &loaded_col, &target.to_string_lossy());
        assert_eq!(nav.active_backlinks.len(), 1);
        assert_eq!(nav.active_backlinks[0].display_name, "Source");
    }
}
