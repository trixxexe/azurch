use crate::settings::{AzurchSettings, RowDensity, ThemeKind};
use crate::theme::{format_bytes, format_timestamp, AzurchPalette, PanelAnimator};
use azurch_core::content_search::{search_file_contents, ContentMatch};
use azurch_core::index::{FileId, ResolvedEntry};
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use azurch_core::scanner::IndexEvent;
use azurch_core::AzurchEngine;
use azurch_win32::{HotkeyAction, LockingProcess};
use crossbeam_channel::Receiver;
use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Search,
    LargestFiles,
    RecentToday,
    Pinned,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewMode {
    List,
    MediaGrid,
}

#[derive(Clone)]
struct SearchTab {
    title: String,
    query: String,
    preset: FilterPreset,
    folder_scope: Option<String>,
    sort_col: SortColumn,
    sort_dir: SortDirection,
}

impl Default for SearchTab {
    fn default() -> Self {
        Self {
            title: "All Files".to_string(),
            query: String::new(),
            preset: FilterPreset::All,
            folder_scope: None,
            sort_col: SortColumn::Relevance,
            sort_dir: SortDirection::Desc,
        }
    }
}

struct ResultRow {
    entry: ResolvedEntry,
    match_ranges: Vec<(usize, usize)>,
}

const SYNTAX_HINTS: [(&str, &str); 9] = [
    ("ext:rs;toml", "Filter by file extensions"),
    ("size:>10mb", "Files larger than 10 MB"),
    ("dm:today", "Modified in the last 24h"),
    ("dm:7d", "Modified in the last 7 days"),
    ("path:src", "Match parent folder path"),
    ("content:\"TODO\"", "Parallel SIMD content search"),
    ("~mainrs", "Fuzzy subsequence match"),
    ("folder:", "Only directories"),
    ("!/target/", "Exclude matching term"),
];

pub struct AzurchApp {
    engine: Arc<AzurchEngine>,
    settings: AzurchSettings,
    palette: AzurchPalette,
    page: Page,
    view_mode: ViewMode,
    tabs: Vec<SearchTab>,
    active_tab: usize,
    search_input: Entity<InputState>,
    raw_query: String,
    preset: FilterPreset,
    folder_scope: Option<String>,
    sort_col: SortColumn,
    sort_dir: SortDirection,
    show_suggest: bool,
    quick_look_open: bool,
    results: Vec<ResultRow>,
    total_matched: usize,
    query_elapsed_us: u64,
    content_matches: Vec<ContentMatch>,
    content_elapsed_ms: u64,
    content_searching: bool,
    content_search_gen: u64,
    selected_idx: Option<usize>,
    preview_text: Option<String>,
    preview_sha256: Option<String>,
    preview_locks: Option<Vec<LockingProcess>>,
    preview_anim: PanelAnimator,
    dragging_splitter: bool,
    drag_start_x: f32,
    drag_start_w: f32,
    indexing_active: bool,
    status_note: String,
    list_scroll: UniformListScrollHandle,
    hotkey_rx: Receiver<HotkeyAction>,
    _subscriptions: Vec<Subscription>,
}

impl AzurchApp {
    pub fn new(
        engine: Arc<AzurchEngine>,
        settings: AzurchSettings,
        hotkey_rx: Receiver<HotkeyAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let palette = AzurchPalette::for_theme(settings.theme);
        window.set_rem_size(px(16.0 * (settings.ui_scale as f32 / 100.0)));

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search files, ext:rs, size:>10mb, dm:today, ~fuzzy, content:\"TODO\"...")
        });

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    this.raw_query = this.search_input.read(cx).value().to_string();
                    if this.page != Page::Search {
                        this.page = Page::Search;
                    }
                    this.sync_active_tab();
                    this.run_search(cx);
                }
            },
        );

        search_input.update(cx, |state, cx| {
            state.focus(window, cx);
        });

        let initial_preview_w = if settings.show_preview {
            settings.preview_width
        } else {
            0.0
        };

        let mut app = Self {
            engine,
            settings,
            palette,
            page: Page::Search,
            view_mode: ViewMode::List,
            tabs: vec![SearchTab::default()],
            active_tab: 0,
            search_input,
            raw_query: String::new(),
            preset: FilterPreset::All,
            folder_scope: None,
            sort_col: SortColumn::Relevance,
            sort_dir: SortDirection::Desc,
            show_suggest: false,
            quick_look_open: false,
            results: Vec::new(),
            total_matched: 0,
            query_elapsed_us: 0,
            content_matches: Vec::new(),
            content_elapsed_ms: 0,
            content_searching: false,
            content_search_gen: 0,
            selected_idx: None,
            preview_text: None,
            preview_sha256: None,
            preview_locks: None,
            preview_anim: PanelAnimator::new(initial_preview_w),
            dragging_splitter: false,
            drag_start_x: 0.0,
            drag_start_w: initial_preview_w,
            indexing_active: true,
            status_note: "Indexing...".to_string(),
            list_scroll: UniformListScrollHandle::new(),
            hotkey_rx,
            _subscriptions: vec![sub],
        };

        app.run_search(cx);
        app.spawn_event_poller(window, cx);
        app
    }

    fn sync_active_tab(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.query = self.raw_query.clone();
            tab.preset = self.preset;
            tab.folder_scope = self.folder_scope.clone();
            tab.sort_col = self.sort_col;
            tab.sort_dir = self.sort_dir;
            tab.title = if !self.raw_query.trim().is_empty() {
                let t = self.raw_query.trim();
                if t.len() > 18 {
                    format!("{}…", &t[..17])
                } else {
                    t.to_string()
                }
            } else if let Some(ref sc) = self.folder_scope {
                std::path::Path::new(sc)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| sc.clone())
            } else {
                match self.preset {
                    FilterPreset::All => "All Files".into(),
                    FilterPreset::Files => "Files".into(),
                    FilterPreset::Folders => "Folders".into(),
                    FilterPreset::Code => "Code".into(),
                    FilterPreset::Docs => "Docs".into(),
                    FilterPreset::Media => "Media".into(),
                    FilterPreset::Archives => "Archives".into(),
                }
            };
        }
    }

    fn switch_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        self.active_tab = idx;
        let tab = self.tabs[idx].clone();
        self.raw_query = tab.query.clone();
        self.preset = tab.preset;
        self.folder_scope = tab.folder_scope;
        self.sort_col = tab.sort_col;
        self.sort_dir = tab.sort_dir;
        self.page = Page::Search;
        self.search_input.update(cx, |s, cx| {
            s.set_value(tab.query, window, cx);
        });
        self.run_search(cx);
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.push(SearchTab::default());
        let idx = self.tabs.len() - 1;
        self.switch_tab(idx, window, cx);
        self.search_input.update(cx, |s, cx| s.focus(window, cx));
    }

    fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        let next = self.active_tab.min(self.tabs.len() - 1);
        self.switch_tab(next, window, cx);
    }

    fn spawn_event_poller(&self, window: &Window, cx: &mut Context<Self>) {
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(100))
                .await;
            let keep_going = this
                .update(cx, |app, cx| {
                    let mut refresh = false;
                    while let Ok(ev) = app.engine.event_rx.try_recv() {
                        match ev {
                            IndexEvent::ScanStarted { root } => {
                                app.indexing_active = true;
                                app.status_note = format!("Scanning {root}...");
                                refresh = true;
                            }
                            IndexEvent::ScanProgress { root, count } => {
                                app.indexing_active = true;
                                app.status_note = format!("Indexing {root}: {count} items");
                                refresh = true;
                            }
                            IndexEvent::ScanFinished {
                                count,
                                elapsed_ms,
                                is_ntfs,
                                ..
                            } => {
                                app.indexing_active = false;
                                let mode = if is_ntfs { "NTFS USN" } else { "FS Watch" };
                                app.status_note =
                                    format!("{mode} · {count} indexed in {elapsed_ms}ms");
                                refresh = true;
                            }
                            IndexEvent::LiveChange => {
                                refresh = true;
                            }
                            IndexEvent::Error(e) => {
                                app.status_note = format!("Error: {e}");
                                refresh = true;
                            }
                        }
                    }

                    let mut summoned = false;
                    while app.hotkey_rx.try_recv().is_ok() {
                        summoned = true;
                    }
                    if summoned {
                        let _ = win_handle.update(cx, |_, window, cx| {
                            app.search_input.update(cx, |s, cx| {
                                s.focus(window, cx);
                            });
                        });
                    }

                    if refresh {
                        app.run_search(cx);
                        cx.notify();
                    }
                })
                .is_ok();
            if !keep_going {
                break;
            }
        })
        .detach();
    }

    fn effective_query_and_sort(&self) -> (String, FilterPreset, SortColumn, SortDirection) {
        let mut q = match self.page {
            Page::LargestFiles => "file: size:>1mb".to_string(),
            Page::RecentToday => "dm:today".to_string(),
            _ => self.raw_query.clone(),
        };

        if self.page == Page::Search {
            if let Some(ref scope) = self.folder_scope {
                q = format!("path:\"{scope}\" {q}");
            }
        }

        if self.settings.exclude_noisy && !self.settings.exclude_patterns.is_empty() {
            for pat in &self.settings.exclude_patterns {
                if !q.contains(pat) {
                    q.push_str(&format!(" !{pat}"));
                }
            }
        }

        match self.page {
            Page::LargestFiles => (q, FilterPreset::Files, SortColumn::Size, SortDirection::Desc),
            Page::RecentToday => (q, FilterPreset::All, SortColumn::Modified, SortDirection::Desc),
            _ => (q, self.preset, self.sort_col, self.sort_dir),
        }
    }

    fn run_search(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Pinned {
            self.load_pinned_results(cx);
            return;
        }

        let (q_str, preset, sort_col, sort_dir) = self.effective_query_and_sort();
        let resp = self.engine.search_sorted(
            &q_str,
            preset,
            self.settings.case_sensitive,
            self.settings.max_results,
            sort_col,
            sort_dir,
        );
        self.total_matched = resp.total_matched;
        self.query_elapsed_us = resp.elapsed_us;

        let guard = self.engine.index.read();
        let mut rows: Vec<ResultRow> = resp
            .hits
            .iter()
            .filter_map(|hit| {
                guard.resolve(hit.id).map(|entry| ResultRow {
                    entry,
                    match_ranges: hit.match_ranges.clone(),
                })
            })
            .collect();
        drop(guard);

        // Apply frecency boost on Relevance sort
        if sort_col == SortColumn::Relevance && !self.settings.frecency.is_empty() {
            rows.sort_by(|a, b| {
                let fa = self.settings.frecency.get(&a.entry.full_path).copied().unwrap_or(0);
                let fb = self.settings.frecency.get(&b.entry.full_path).copied().unwrap_or(0);
                fb.cmp(&fa)
            });
        }
        self.results = rows;

        // Background-hydrate missing NTFS size/mtime for top visible hits
        let unhydrated: Vec<_> = self
            .results
            .iter()
            .take(80)
            .filter(|r| !r.entry.is_dir && r.entry.size == 0 && r.entry.modified_secs == 0)
            .map(|r| r.entry.id)
            .collect();
        if !unhydrated.is_empty() {
            let eng = Arc::clone(&self.engine);
            cx.spawn(async move |this, cx| {
                let updated = cx
                    .background_executor()
                    .spawn(async move { eng.hydrate_entries(&unhydrated) })
                    .await;
                if updated > 0 {
                    let _ = this.update(cx, |app, cx| {
                        app.run_search(cx);
                    });
                }
            })
            .detach();
        }

        // Async non-blocking parallel content search
        self.content_search_gen = self.content_search_gen.wrapping_add(1);
        let search_gen = self.content_search_gen;
        if let Some(cq) = resp.content_query {
            self.content_searching = true;
            let candidates: Vec<_> = self
                .results
                .iter()
                .filter(|r| !r.entry.is_dir)
                .take(1500)
                .map(|r| (r.entry.id, r.entry.full_path.clone(), r.entry.size))
                .collect();
            cx.spawn(async move |this, cx| {
                let cres = cx
                    .background_executor()
                    .spawn(async move { search_file_contents(&candidates, &cq, 200, 5) })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app.content_search_gen == search_gen {
                        app.content_matches = cres.matches;
                        app.content_elapsed_ms = cres.elapsed_ms;
                        app.content_searching = false;
                        cx.notify();
                    }
                });
            })
            .detach();
        } else {
            self.content_matches.clear();
            self.content_elapsed_ms = 0;
            self.content_searching = false;
        }

        if self.results.is_empty() {
            self.selected_idx = None;
            self.preview_text = None;
            self.preview_sha256 = None;
            self.preview_locks = None;
        } else {
            self.select_index(0, cx);
        }
        cx.notify();
    }

    fn load_pinned_results(&mut self, cx: &mut Context<Self>) {
        let mut rows = Vec::new();
        for p_str in &self.settings.pinned_paths {
            let p = PathBuf::from(p_str);
            let meta = std::fs::metadata(&p).ok();
            let is_dir = meta.as_ref().map_or(false, |m| m.is_dir());
            let size = meta.as_ref().map_or(0, |m| if is_dir { 0 } else { m.len() });
            let modified_secs = meta
                .and_then(|m| m.modified().ok())
                .and_then(|st| st.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p_str.clone());
            let parent_path = p
                .parent()
                .map(|pr| pr.to_string_lossy().into_owned())
                .unwrap_or_default();
            let extension = if is_dir {
                String::new()
            } else {
                p.extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_default()
            };
            rows.push(ResultRow {
                entry: ResolvedEntry {
                    id: FileId::NONE,
                    name,
                    full_path: p_str.clone(),
                    parent_path,
                    extension,
                    size,
                    modified_secs,
                    is_dir,
                    is_hidden: false,
                    volume_idx: 0,
                    frn: 0,
                },
                match_ranges: Vec::new(),
            });
        }
        self.total_matched = rows.len();
        self.query_elapsed_us = 10;
        self.results = rows;
        if self.results.is_empty() {
            self.selected_idx = None;
        } else {
            self.select_index(0, cx);
        }
        cx.notify();
    }

    fn select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx >= self.results.len() {
            return;
        }
        self.selected_idx = Some(idx);
        self.preview_sha256 = None;
        self.preview_locks = None;
        self.list_scroll.scroll_to_item(idx, ScrollStrategy::Top);

        if self.settings.show_preview || self.quick_look_open {
            let entry = &self.results[idx].entry;
            if entry.is_dir {
                self.preview_text =
                    Some("Directory — press Enter to open in Explorer / File Manager.".into());
            } else if is_image_ext(&entry.extension) {
                self.preview_text = None;
            } else {
                self.preview_text = read_text_preview(&entry.full_path);
            }
        }
        cx.notify();
    }

    fn toggle_sort(&mut self, col: SortColumn, cx: &mut Context<Self>) {
        if self.sort_col == col {
            self.sort_dir = match self.sort_dir {
                SortDirection::Asc => SortDirection::Desc,
                SortDirection::Desc => SortDirection::Asc,
            };
        } else {
            self.sort_col = col;
            self.sort_dir = match col {
                SortColumn::Size | SortColumn::Modified | SortColumn::Relevance => {
                    SortDirection::Desc
                }
                SortColumn::Name | SortColumn::Extension => SortDirection::Asc,
            };
        }
        self.sync_active_tab();
        self.run_search(cx);
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.settings.show_preview = !self.settings.show_preview;
        let target = if self.settings.show_preview {
            self.settings.preview_width
        } else {
            0.0
        };
        self.preview_anim.animate_to(target);
        if self.settings.show_preview {
            if let Some(i) = self.selected_idx {
                self.select_index(i, cx);
            }
        }
        self.settings.save();
        cx.notify();
    }

    fn apply_syntax_snippet(&mut self, snippet: &str, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.raw_query.trim_end().to_string();
        let next = if current.is_empty() {
            format!("{snippet} ")
        } else {
            format!("{current} {snippet} ")
        };
        self.search_input.update(cx, |state, cx| {
            state.set_value(next.clone(), window, cx);
            state.focus(window, cx);
        });
        self.raw_query = next;
        self.show_suggest = false;
        self.page = Page::Search;
        self.sync_active_tab();
        self.run_search(cx);
    }

    fn scope_to_selected_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let target = if row.entry.is_dir {
                    row.entry.full_path.clone()
                } else {
                    row.entry.parent_path.clone()
                };
                if !target.is_empty() {
                    self.folder_scope = Some(target);
                    self.page = Page::Search;
                    self.sync_active_tab();
                    self.run_search(cx);
                }
            }
        }
    }

    fn toggle_pin_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let path = row.entry.full_path.clone();
                self.settings.toggle_pin(&path);
                self.settings.save();
                if self.page == Page::Pinned {
                    self.load_pinned_results(cx);
                } else {
                    cx.notify();
                }
            }
        }
    }

    fn set_theme(&mut self, theme: ThemeKind, cx: &mut Context<Self>) {
        self.settings.theme = theme;
        self.palette = AzurchPalette::for_theme(theme);
        self.settings.save();
        cx.notify();
    }

    fn set_scale(&mut self, scale: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.ui_scale = scale.clamp(80, 150);
        window.set_rem_size(px(16.0 * (self.settings.ui_scale as f32 / 100.0)));
        self.settings.save();
        cx.notify();
    }

    fn set_density(&mut self, density: RowDensity, cx: &mut Context<Self>) {
        self.settings.density = density;
        self.settings.save();
        cx.notify();
    }

    fn compute_selected_sha256(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(row) = self.results.get(idx) else {
            return;
        };
        if row.entry.is_dir {
            return;
        }
        if let Ok(mut f) = File::open(&row.entry.full_path) {
            let mut hasher = Sha256::new();
            let mut buf = [0u8; 64 * 1024];
            while let Ok(n) = f.read(&mut buf) {
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            let digest = hasher.finalize();
            self.preview_sha256 = Some(
                digest
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>(),
            );
            cx.notify();
        }
    }

    fn check_selected_locks(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(row) = self.results.get(idx) else {
            return;
        };
        self.preview_locks = Some(azurch_win32::find_locking_processes(&row.entry.full_path));
        cx.notify();
    }

    fn open_selected(&mut self) {
        if !self.raw_query.trim().is_empty() {
            self.settings.push_recent_query(&self.raw_query);
        }
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                self.settings.bump_frecency(&row.entry.full_path);
                self.settings.save();
                let _ = azurch_win32::open_file(&row.entry.full_path);
            }
        }
    }

    fn open_selected_folder(&self) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let _ = azurch_win32::open_containing_folder(&row.entry.full_path);
            }
        }
    }

    fn open_selected_terminal(&self) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let _ = azurch_win32::open_in_terminal(&row.entry.full_path);
            }
        }
    }

    fn show_selected_properties(&self) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let _ = azurch_win32::show_file_properties(&row.entry.full_path);
            }
        }
    }

    fn trash_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                let path = row.entry.full_path.clone();
                let vol_idx = row.entry.volume_idx;
                let frn = row.entry.frn;
                if azurch_win32::move_to_recycle_bin(&path).is_ok() {
                    self.engine.index.write().mark_deleted(vol_idx, frn);
                    self.run_search(cx);
                }
            }
        }
    }

    fn copy_selected_path(&self, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_idx {
            if let Some(row) = self.results.get(idx) {
                cx.write_to_clipboard(ClipboardItem::new_string(row.entry.full_path.clone()));
            }
        }
    }

    fn copy_all_visible_paths(&self, cx: &mut Context<Self>) {
        let joined: String = self
            .results
            .iter()
            .take(500)
            .map(|r| r.entry.full_path.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if !joined.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(joined));
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;

        if ctrl && key == "k" {
            self.page = Page::Search;
            self.search_input.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        if ctrl && key == "t" {
            self.new_tab(window, cx);
            return;
        }
        if ctrl && key == "w" {
            self.close_tab(self.active_tab, window, cx);
            return;
        }
        if ctrl && key == "p" {
            self.toggle_preview(cx);
            return;
        }
        if ctrl && shift && key == "c" {
            self.copy_all_visible_paths(cx);
            return;
        }

        match key {
            "escape" => {
                if self.quick_look_open {
                    self.quick_look_open = false;
                    cx.notify();
                } else if self.show_suggest {
                    self.show_suggest = false;
                    cx.notify();
                }
            }
            "f3" => {
                if self.selected_idx.is_some() {
                    self.quick_look_open = !self.quick_look_open;
                    if self.quick_look_open {
                        if let Some(i) = self.selected_idx {
                            self.select_index(i, cx);
                        }
                    }
                    cx.notify();
                }
            }
            "down" => {
                if !self.results.is_empty() && self.page != Page::Settings {
                    let next = self
                        .selected_idx
                        .map(|i| (i + 1).min(self.results.len() - 1))
                        .unwrap_or(0);
                    self.select_index(next, cx);
                }
            }
            "up" => {
                if !self.results.is_empty() && self.page != Page::Settings {
                    let prev = self
                        .selected_idx
                        .map(|i| i.saturating_sub(1))
                        .unwrap_or(0);
                    self.select_index(prev, cx);
                }
            }
            "enter" => {
                if self.page != Page::Settings {
                    if ctrl {
                        self.open_selected_folder();
                    } else {
                        self.open_selected();
                    }
                }
            }
            _ => {}
        }
    }

    fn badge_for_entry(&self, entry: &ResolvedEntry) -> (&'static str, Hsla) {
        if entry.is_dir {
            return ("DIR", self.palette.amber);
        }
        match entry.extension.to_ascii_lowercase().as_str() {
            "rs" => ("RS", self.palette.rose),
            "ts" | "tsx" | "js" | "jsx" => ("JS", self.palette.azure),
            "py" => ("PY", self.palette.emerald),
            "toml" | "json" | "yaml" | "yml" => ("CFG", self.palette.violet),
            "md" | "txt" | "pdf" | "docx" => ("DOC", self.palette.azure),
            "zip" | "7z" | "tar" | "gz" | "rar" => ("ARC", self.palette.amber),
            "png" | "jpg" | "jpeg" | "svg" | "webp" | "mp4" | "gif" | "bmp" => {
                ("MED", self.palette.violet)
            }
            "exe" | "dll" | "msi" => ("BIN", self.palette.rose),
            "" => ("FILE", self.palette.text_muted),
            _ => ("FILE", self.palette.text_secondary),
        }
    }

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        h_flex()
            .w_full()
            .px_4()
            .py_2()
            .items_center()
            .justify_between()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .gap_2p5()
                    .items_center()
                    .child(div().w(px(8.0)).h(px(8.0)).rounded_full().bg(p.azure))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text_primary)
                            .child("Azurch"),
                    )
                    .child(
                        div()
                            .px_2()
                            .py_0p5()
                            .rounded_full()
                            .bg(p.bg_elevated)
                            .border_1()
                            .border_color(p.border)
                            .text_xs()
                            .text_color(if self.indexing_active {
                                p.azure
                            } else {
                                p.emerald
                            })
                            .child(if self.indexing_active {
                                "● INDEXING"
                            } else {
                                "● LIVE"
                            }),
                    ),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .child(
                        Button::new("quicklook-btn")
                            .xsmall()
                            .when(self.quick_look_open, |b| b.primary())
                            .when(!self.quick_look_open, |b| b.ghost())
                            .label("Quick Look (F3)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.selected_idx.is_some() {
                                    this.quick_look_open = !this.quick_look_open;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        Button::new("viewmode-toggle")
                            .xsmall()
                            .when(self.view_mode == ViewMode::MediaGrid, |b| b.primary())
                            .when(self.view_mode == ViewMode::List, |b| b.ghost())
                            .label(if self.view_mode == ViewMode::MediaGrid {
                                "Grid"
                            } else {
                                "List"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.view_mode = match this.view_mode {
                                    ViewMode::List => ViewMode::MediaGrid,
                                    ViewMode::MediaGrid => ViewMode::List,
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("syntax-toggle")
                            .xsmall()
                            .when(self.show_suggest, |b| b.primary())
                            .when(!self.show_suggest, |b| b.ghost())
                            .label("? Syntax")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_suggest = !this.show_suggest;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("case-toggle")
                            .xsmall()
                            .when(self.settings.case_sensitive, |b| b.primary())
                            .when(!self.settings.case_sensitive, |b| b.ghost())
                            .label("Aa")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings.case_sensitive = !this.settings.case_sensitive;
                                this.settings.save();
                                this.run_search(cx);
                            })),
                    )
                    .child(
                        Button::new("preview-toggle")
                            .xsmall()
                            .when(self.settings.show_preview, |b| b.primary())
                            .when(!self.settings.show_preview, |b| b.ghost())
                            .label("Preview")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_preview(cx);
                            })),
                    )
                    .child(
                        Button::new("reindex-btn")
                            .xsmall()
                            .ghost()
                            .label("Reindex")
                            .on_click(cx.listener(|this, _, _, _| {
                                this.engine.start_indexing(Vec::new());
                            })),
                    ),
            )
    }

    fn render_tabs_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        h_flex()
            .w_full()
            .px_3()
            .py_1()
            .gap_1()
            .items_center()
            .bg(p.bg_canvas)
            .border_b_1()
            .border_color(p.border)
            .children(self.tabs.iter().enumerate().map(|(ix, tab)| {
                let active = ix == self.active_tab;
                let can_close = self.tabs.len() > 1;
                h_flex()
                    .id(("tab", ix))
                    .px_2p5()
                    .py_1()
                    .gap_1p5()
                    .rounded_md()
                    .cursor_pointer()
                    .text_xs()
                    .when(active, |el| {
                        el.bg(p.bg_elevated)
                            .border_1()
                            .border_color(p.azure_soft)
                            .text_color(p.azure)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(!active, |el| {
                        el.text_color(p.text_secondary)
                            .hover(|s| s.bg(p.bg_row_hover))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(ix, window, cx);
                    }))
                    .child(div().child(tab.title.clone()))
                    .when(can_close, |el| {
                        el.child(
                            div()
                                .id(("tab-close", ix))
                                .px_1()
                                .text_color(p.text_muted)
                                .hover(|s| s.text_color(p.rose))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(ix, window, cx);
                                }))
                                .child("×"),
                        )
                    })
            }))
            .child(
                Button::new("new-tab-btn")
                    .xsmall()
                    .ghost()
                    .label("+")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.new_tab(window, cx);
                    })),
            )
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let pin_count = self.settings.pinned_paths.len();
        let pin_sub = if pin_count == 0 {
            "Starred items".to_string()
        } else {
            format!("{pin_count} starred")
        };
        let nav_items = [
            (Page::Search, "Search", "Instant index".to_string()),
            (Page::LargestFiles, "Top Files", "Size > 1 MB".to_string()),
            (Page::RecentToday, "Recent", "Modified 24h".to_string()),
            (Page::Pinned, "Pinned", pin_sub),
            (Page::Settings, "Settings", "Theme & scale".to_string()),
        ];

        v_flex()
            .w(px(164.0))
            .h_full()
            .bg(p.bg_panel)
            .border_r_1()
            .border_color(p.border)
            .p_2()
            .gap_1()
            .children(nav_items.into_iter().enumerate().map(|(ix, (pg, title, sub))| {
                let active = self.page == pg;
                h_flex()
                    .id(("nav", ix))
                    .w_full()
                    .px_2p5()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .border_l_2()
                    .when(active, |el| {
                        el.bg(p.bg_row_selected).border_color(p.azure)
                    })
                    .when(!active, |el| {
                        el.border_color(gpui_kit::transparent_black())
                            .hover(|s| s.bg(p.bg_row_hover))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.page = pg;
                        if pg != Page::Settings {
                            this.run_search(cx);
                        } else {
                            cx.notify();
                        }
                    }))
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if active { p.azure } else { p.text_primary })
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(p.text_muted).child(sub)),
                    )
            }))
    }

    fn render_search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let latency_label = if self.query_elapsed_us < 1000 {
            format!("{} µs", self.query_elapsed_us)
        } else {
            format!("{:.2} ms", self.query_elapsed_us as f64 / 1000.0)
        };

        let presets = [
            (FilterPreset::All, "All"),
            (FilterPreset::Files, "Files"),
            (FilterPreset::Folders, "Folders"),
            (FilterPreset::Code, "Code"),
            (FilterPreset::Docs, "Docs"),
            (FilterPreset::Media, "Media"),
            (FilterPreset::Archives, "Archives"),
        ];

        v_flex()
            .w_full()
            .px_4()
            .py_2p5()
            .gap_2()
            .bg(p.bg_canvas)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.search_input).cleanable(true)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .bg(p.bg_elevated)
                            .border_1()
                            .border_color(p.border)
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.azure)
                                    .child(latency_label),
                            )
                            .child(
                                div()
                                    .text_color(p.text_secondary)
                                    .child(format!("{} hits", self.total_matched)),
                            ),
                    ),
            )
            .when_some(self.folder_scope.as_ref(), |el, scope| {
                el.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .px_2p5()
                        .py_1()
                        .rounded_md()
                        .bg(p.azure_soft)
                        .text_xs()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.azure)
                                .child(format!("Scope: {scope}")),
                        )
                        .child(
                            Button::new("clear-scope")
                                .xsmall()
                                .ghost()
                                .label("× Clear")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.folder_scope = None;
                                    this.sync_active_tab();
                                    this.run_search(cx);
                                })),
                        ),
                )
            })
            .when(self.show_suggest, |el| {
                el.child(
                    v_flex()
                        .p_2()
                        .rounded_md()
                        .bg(p.bg_panel)
                        .border_1()
                        .border_color(p.border)
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.azure)
                                .child("SEARCH SYNTAX — Click to insert"),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .flex_wrap()
                                .children(SYNTAX_HINTS.into_iter().enumerate().map(
                                    |(ix, (code, desc))| {
                                        Button::new(("hint", ix))
                                            .xsmall()
                                            .ghost()
                                            .label(format!("{code}  ({desc})"))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.apply_syntax_snippet(code, window, cx);
                                            }))
                                    },
                                )),
                        )
                        .when(!self.settings.recent_queries.is_empty(), |el| {
                            el.child(
                                h_flex()
                                    .gap_1p5()
                                    .flex_wrap()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Recent:"),
                                    )
                                    .children(self.settings.recent_queries.iter().take(6).enumerate().map(
                                        |(ix, q)| {
                                            let q_clone = q.clone();
                                            Button::new(("recent-q", ix))
                                                .xsmall()
                                                .ghost()
                                                .label(q_clone.clone())
                                                .on_click(cx.listener(move |this, _, window, cx| {
                                                    this.raw_query = q_clone.clone();
                                                    this.search_input.update(cx, |s, cx| {
                                                        s.set_value(q_clone.clone(), window, cx);
                                                    });
                                                    this.show_suggest = false;
                                                    this.sync_active_tab();
                                                    this.run_search(cx);
                                                }))
                                        },
                                    )),
                            )
                        }),
                )
            })
            .when(self.page == Page::Search, |el| {
                el.child(
                    h_flex()
                        .gap_1p5()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex().gap_1p5().items_center().children(
                                presets.into_iter().enumerate().map(|(ix, (preset, label))| {
                                    let active = self.preset == preset;
                                    Button::new(("preset", ix))
                                        .xsmall()
                                        .when(active, |b| b.primary())
                                        .when(!active, |b| b.ghost())
                                        .label(label)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.preset = preset;
                                            if preset == FilterPreset::Media {
                                                this.view_mode = ViewMode::MediaGrid;
                                            }
                                            this.sync_active_tab();
                                            this.run_search(cx);
                                        }))
                                }),
                            ),
                        )
                        .child(
                            Button::new("excl-toggle")
                                .xsmall()
                                .when(self.settings.exclude_noisy, |b| b.primary())
                                .when(!self.settings.exclude_noisy, |b| b.ghost())
                                .label("Hide .git/target")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.settings.exclude_noisy = !this.settings.exclude_noisy;
                                    this.settings.save();
                                    this.run_search(cx);
                                })),
                        ),
                )
            })
    }

    fn sort_label(&self, col: SortColumn, base: &str) -> String {
        if self.sort_col == col {
            let arrow = match self.sort_dir {
                SortDirection::Asc => "▲",
                SortDirection::Desc => "▼",
            };
            format!("{base} {arrow}")
        } else {
            base.to_string()
        }
    }

    fn render_media_grid(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let media_rows: Vec<(usize, &ResultRow)> = self
            .results
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.entry.is_dir && is_image_ext(&r.entry.extension))
            .take(120)
            .collect();

        if media_rows.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(p.text_muted)
                .child("No image files in current results. Try List view or Media preset.")
                .into_any_element();
        }

        div()
            .id("media-grid-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .p_3()
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .children(media_rows.into_iter().map(|(orig_ix, row)| {
                        let selected = self.selected_idx == Some(orig_ix);
                        v_flex()
                            .id(("grid-item", orig_ix))
                            .w(px(156.0))
                            .p_2()
                            .gap_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .bg(if selected {
                                p.bg_row_selected
                            } else {
                                p.bg_panel
                            })
                            .border_1()
                            .border_color(if selected { p.azure } else { p.border })
                            .hover(|s| s.bg(p.bg_row_hover))
                            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                this.select_index(orig_ix, cx);
                                if ev.click_count() >= 2 {
                                    this.open_selected();
                                }
                            }))
                            .child(
                                div()
                                    .w_full()
                                    .h(px(104.0))
                                    .rounded_sm()
                                    .bg(p.bg_canvas)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .child(
                                        img(PathBuf::from(&row.entry.full_path))
                                            .max_w_full()
                                            .max_h(px(104.0))
                                            .object_fit(ObjectFit::Contain),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text_primary)
                                    .truncate()
                                    .child(row.entry.name.clone()),
                            )
                    })),
            )
            .into_any_element()
    }

    fn render_results_table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let row_count = self.results.len();
        let row_h = self.settings.density.row_height_px();

        v_flex()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .child(
                h_flex()
                    .w_full()
                    .px_3()
                    .py_1p5()
                    .bg(p.bg_panel)
                    .border_b_1()
                    .border_color(p.border)
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text_muted)
                    .child(
                        div()
                            .id("col-type")
                            .w(px(52.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sort(SortColumn::Extension, cx);
                            }))
                            .child(self.sort_label(SortColumn::Extension, "TYPE")),
                    )
                    .child(
                        div()
                            .id("col-name")
                            .w(px(250.0))
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sort(SortColumn::Name, cx);
                            }))
                            .child(self.sort_label(SortColumn::Name, "NAME")),
                    )
                    .child(div().flex_1().child("PATH"))
                    .child(
                        div()
                            .id("col-size")
                            .w(px(90.0))
                            .text_right()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sort(SortColumn::Size, cx);
                            }))
                            .child(self.sort_label(SortColumn::Size, "SIZE")),
                    )
                    .child(
                        div()
                            .id("col-mod")
                            .w(px(130.0))
                            .text_right()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_sort(SortColumn::Modified, cx);
                            }))
                            .child(self.sort_label(SortColumn::Modified, "MODIFIED")),
                    ),
            )
            .child(if row_count == 0 {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(p.text_muted)
                    .child("No matching files or folders.")
                    .into_any_element()
            } else {
                uniform_list(
                    "azurch-results",
                    row_count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                        let p = this.palette;
                        let mut items = Vec::with_capacity(range.len());
                        for ix in range {
                            let row = &this.results[ix];
                            let entry = &row.entry;
                            let selected = this.selected_idx == Some(ix);
                            let (badge_text, badge_color) = this.badge_for_entry(entry);
                            let size_str = if entry.is_dir {
                                "—".to_string()
                            } else {
                                format_bytes(entry.size)
                            };
                            let mtime_str = format_timestamp(entry.modified_secs);

                            items.push(
                                h_flex()
                                    .id(("row", ix))
                                    .w_full()
                                    .h(px(row_h))
                                    .px_3()
                                    .items_center()
                                    .text_xs()
                                    .cursor_pointer()
                                    .border_l_2()
                                    .when(selected, |el| {
                                        el.bg(p.bg_row_selected).border_color(p.azure)
                                    })
                                    .when(!selected, |el| {
                                        el.border_color(gpui_kit::transparent_black())
                                            .hover(|s| s.bg(p.bg_row_hover))
                                    })
                                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                        this.select_index(ix, cx);
                                        if ev.click_count() >= 2 {
                                            this.open_selected();
                                        }
                                    }))
                                    .child(
                                        div().w(px(52.0)).child(
                                            div()
                                                .px_1()
                                                .py_0p5()
                                                .rounded_sm()
                                                .bg(p.bg_elevated)
                                                .text_color(badge_color)
                                                .font_weight(FontWeight::BOLD)
                                                .text_xs()
                                                .child(badge_text),
                                        ),
                                    )
                                    .child(render_highlighted_name(
                                        &entry.name,
                                        &row.match_ranges,
                                        p,
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .pr_2()
                                            .truncate()
                                            .text_color(p.text_secondary)
                                            .child(entry.parent_path.clone()),
                                    )
                                    .child(
                                        div()
                                            .w(px(90.0))
                                            .text_right()
                                            .text_color(p.text_secondary)
                                            .child(size_str),
                                    )
                                    .child(
                                        div()
                                            .w(px(130.0))
                                            .text_right()
                                            .text_color(p.text_muted)
                                            .child(mtime_str),
                                    ),
                            );
                        }
                        items
                    }),
                )
                .track_scroll(&self.list_scroll)
                .flex_1()
                .h_full()
                .into_any_element()
            })
    }

    fn render_splitter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .id("preview-splitter")
            .w(px(5.0))
            .h_full()
            .cursor_col_resize()
            .bg(if self.dragging_splitter {
                p.azure
            } else {
                p.border
            })
            .hover(|s| s.bg(p.azure))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.settings.preview_width = 380.0;
                        this.preview_anim.animate_to(380.0);
                        this.settings.save();
                    } else {
                        this.dragging_splitter = true;
                        this.drag_start_x = f32::from(ev.position.x);
                        this.drag_start_w = this.preview_anim.value;
                    }
                    cx.notify();
                }),
            )
    }

    fn render_preview_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected_idx.and_then(|i| self.results.get(i));
        let width = self.preview_anim.value;

        v_flex()
            .w(px(width))
            .h_full()
            .bg(p.bg_panel)
            .p_3()
            .gap_3()
            .overflow_hidden()
            .when_some(selected, |el, row| {
                let entry = &row.entry;
                let is_img = !entry.is_dir && is_image_ext(&entry.extension);
                let pinned = self.settings.is_pinned(&entry.full_path);

                el.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.text_primary)
                                .truncate()
                                .child(entry.name.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(entry.full_path.clone()),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            h_flex()
                                .gap_1p5()
                                .child(
                                    Button::new("act-open")
                                        .xsmall()
                                        .primary()
                                        .label("Open")
                                        .on_click(cx.listener(|this, _, _, _| this.open_selected())),
                                )
                                .child(
                                    Button::new("act-folder")
                                        .xsmall()
                                        .ghost()
                                        .label("Folder")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.open_selected_folder();
                                        })),
                                )
                                .child(
                                    Button::new("act-term")
                                        .xsmall()
                                        .ghost()
                                        .label("Terminal")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.open_selected_terminal();
                                        })),
                                )
                                .child(
                                    Button::new("act-copy")
                                        .xsmall()
                                        .ghost()
                                        .label("Copy Path")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.copy_selected_path(cx);
                                        })),
                                )
                                .child(
                                    Button::new("act-pin")
                                        .xsmall()
                                        .when(pinned, |b| b.primary())
                                        .when(!pinned, |b| b.ghost())
                                        .label(if pinned { "★" } else { "☆" })
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.toggle_pin_selected(cx);
                                        })),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1p5()
                                .child(
                                    Button::new("act-scope")
                                        .xsmall()
                                        .ghost()
                                        .label("Scope")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.scope_to_selected_folder(cx);
                                        })),
                                )
                                .child(
                                    Button::new("act-props")
                                        .xsmall()
                                        .ghost()
                                        .label("Props")
                                        .on_click(cx.listener(|this, _, _, _| {
                                            this.show_selected_properties();
                                        })),
                                )
                                .child(
                                    Button::new("act-locks")
                                        .xsmall()
                                        .ghost()
                                        .label("Locks")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.check_selected_locks(cx);
                                        })),
                                )
                                .child(
                                    Button::new("act-hash")
                                        .xsmall()
                                        .ghost()
                                        .label("SHA-256")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.compute_selected_sha256(cx);
                                        })),
                                )
                                .child(
                                    Button::new("act-trash")
                                        .xsmall()
                                        .ghost()
                                        .label("Trash")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.trash_selected(cx);
                                        })),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .p_2p5()
                        .rounded_md()
                        .bg(p.bg_elevated)
                        .border_1()
                        .border_color(p.border)
                        .gap_1()
                        .text_xs()
                        .child(meta_row("Size", &format_bytes(entry.size), p))
                        .child(meta_row(
                            "Modified",
                            &format_timestamp(entry.modified_secs),
                            p,
                        ))
                        .child(meta_row("FRN / ID", &format!("0x{:X}", entry.frn), p))
                        .when_some(self.preview_sha256.as_ref(), |el, hash| {
                            el.child(meta_row("SHA-256", &hash[..24], p))
                        }),
                )
                .when_some(self.preview_locks.as_ref(), |el, locks| {
                    el.child(
                        v_flex()
                            .p_2()
                            .rounded_md()
                            .bg(p.bg_canvas)
                            .border_1()
                            .border_color(p.border)
                            .gap_1()
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(if locks.is_empty() {
                                        p.emerald
                                    } else {
                                        p.amber
                                    })
                                    .child(if locks.is_empty() {
                                        "No active file locks detected".to_string()
                                    } else {
                                        format!("Locked by {} process(es):", locks.len())
                                    }),
                            )
                            .children(locks.iter().take(5).map(|lp| {
                                div()
                                    .text_color(p.text_secondary)
                                    .child(format!("• {} (PID {})", lp.name, lp.pid))
                            })),
                    )
                })
                .when(self.content_searching || !self.content_matches.is_empty(), |el| {
                    el.child(
                        v_flex()
                            .gap_1()
                            .p_2()
                            .rounded_md()
                            .bg(p.bg_canvas)
                            .border_1()
                            .border_color(p.azure_soft)
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(p.azure)
                                    .child(if self.content_searching {
                                        "SEARCHING CONTENTS...".to_string()
                                    } else {
                                        format!(
                                            "CONTENT MATCHES ({} in {}ms)",
                                            self.content_matches.len(),
                                            self.content_elapsed_ms
                                        )
                                    }),
                            )
                            .children(self.content_matches.iter().take(6).map(|m| {
                                div()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .truncate()
                                    .child(format!("L{}: {}", m.line_number, m.line_preview))
                            })),
                    )
                })
                .child(if is_img {
                    div()
                        .flex_1()
                        .p_2()
                        .rounded_md()
                        .bg(p.bg_canvas)
                        .border_1()
                        .border_color(p.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .overflow_hidden()
                        .child(
                            img(PathBuf::from(&entry.full_path))
                                .max_w_full()
                                .max_h(px(240.0))
                                .object_fit(ObjectFit::Contain),
                        )
                        .into_any_element()
                } else {
                    div()
                        .flex_1()
                        .p_2p5()
                        .rounded_md()
                        .bg(p.bg_canvas)
                        .border_1()
                        .border_color(p.border)
                        .overflow_hidden()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(
                            self.preview_text
                                .clone()
                                .unwrap_or_else(|| "Binary or unreadable file.".to_string()),
                        )
                        .into_any_element()
                })
            })
            .when(selected.is_none(), |el| {
                el.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .text_color(p.text_muted)
                        .child("Select a file to inspect"),
                )
            })
    }

    fn render_quick_look_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected_idx.and_then(|i| self.results.get(i));

        div()
            .id("quick-look-backdrop")
            .absolute()
            .inset_0()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.quick_look_open = false;
                cx.notify();
            }))
            .child(
                v_flex()
                    .id("quick-look-card")
                    .w(px(760.0))
                    .h(px(540.0))
                    .p_4()
                    .gap_3()
                    .rounded_lg()
                    .bg(p.bg_panel)
                    .border_1()
                    .border_color(p.azure_soft)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .when_some(selected, |el, row| {
                        let entry = &row.entry;
                        let is_img = !entry.is_dir && is_image_ext(&entry.extension);
                        el.child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    v_flex()
                                        .gap_0p5()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(p.text_primary)
                                                .child(entry.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(p.text_muted)
                                                .child(format!(
                                                    "{} · {}",
                                                    format_bytes(entry.size),
                                                    entry.full_path
                                                )),
                                        ),
                                )
                                .child(
                                    Button::new("ql-close")
                                        .xsmall()
                                        .ghost()
                                        .label("Esc / Close")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.quick_look_open = false;
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(if is_img {
                            div()
                                .flex_1()
                                .rounded_md()
                                .bg(p.bg_canvas)
                                .border_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(
                                    img(PathBuf::from(&entry.full_path))
                                        .max_w_full()
                                        .max_h(px(440.0))
                                        .object_fit(ObjectFit::Contain),
                                )
                                .into_any_element()
                        } else {
                            div()
                                .flex_1()
                                .p_3()
                                .rounded_md()
                                .bg(p.bg_canvas)
                                .border_1()
                                .border_color(p.border)
                                .overflow_hidden()
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(
                                    self.preview_text
                                        .clone()
                                        .unwrap_or_else(|| "Binary or unreadable file.".to_string()),
                                )
                                .into_any_element()
                        })
                    }),
            )
    }

    fn render_settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let scales = [80u32, 90, 100, 110, 125, 140];

        v_flex()
            .flex_1()
            .h_full()
            .p_6()
            .gap_5()
            .bg(p.bg_canvas)
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text_primary)
                            .child("Appearance & Customizations"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(format!(
                                "Saved automatically to {}",
                                AzurchSettings::config_path().display()
                            )),
                    ),
            )
            .child(
                v_flex()
                    .p_4()
                    .rounded_lg()
                    .bg(p.bg_panel)
                    .border_1()
                    .border_color(p.border)
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child("Theme"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .flex_wrap()
                            .children(ThemeKind::ALL.into_iter().enumerate().map(|(ix, kind)| {
                                let active = self.settings.theme == kind;
                                Button::new(("theme-btn", ix))
                                    .small()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .label(kind.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_theme(kind, cx);
                                    }))
                            })),
                    ),
            )
            .child(
                v_flex()
                    .p_4()
                    .rounded_lg()
                    .bg(p.bg_panel)
                    .border_1()
                    .border_color(p.border)
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child("UI Scale & Row Density"),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().text_color(p.text_secondary).child("Zoom:"))
                            .children(scales.into_iter().enumerate().map(|(ix, sc)| {
                                let active = self.settings.ui_scale == sc;
                                Button::new(("scale-btn", ix))
                                    .xsmall()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .label(format!("{sc}%"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_scale(sc, window, cx);
                                    }))
                            })),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(div().text_xs().text_color(p.text_secondary).child("Density:"))
                            .children(RowDensity::ALL.into_iter().enumerate().map(|(ix, d)| {
                                let active = self.settings.density == d;
                                Button::new(("dens-btn", ix))
                                    .xsmall()
                                    .when(active, |b| b.primary())
                                    .when(!active, |b| b.ghost())
                                    .label(d.label())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.set_density(d, cx);
                                    }))
                            })),
                    ),
            )
            .child(
                v_flex()
                    .p_4()
                    .rounded_lg()
                    .bg(p.bg_panel)
                    .border_1()
                    .border_color(p.border)
                    .gap_3()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child("Index, Exclusions & Cache"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(format!(
                                "Excluded patterns: {}",
                                self.settings.exclude_patterns.join(", ")
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("cfg-reindex")
                                    .small()
                                    .primary()
                                    .label("Rebuild Index Now")
                                    .on_click(cx.listener(|this, _, _, _| {
                                        this.engine.start_indexing(Vec::new());
                                    })),
                            )
                            .child(
                                Button::new("cfg-clear-hist")
                                    .small()
                                    .ghost()
                                    .label("Clear Search History")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings.recent_queries.clear();
                                        this.settings.frecency.clear();
                                        this.settings.save();
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
    }

    fn render_footer(&self) -> impl IntoElement {
        let p = self.palette;
        let (active_count, mem_bytes, volumes) = self.engine.stats();
        let vol_summary: String = volumes
            .iter()
            .map(|v| {
                if v.is_ntfs {
                    format!("{} [NTFS]", v.root_path)
                } else {
                    v.root_path.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");

        h_flex()
            .w_full()
            .px_4()
            .py_1p5()
            .items_center()
            .justify_between()
            .bg(p.bg_panel)
            .border_t_1()
            .border_color(p.border)
            .text_xs()
            .text_color(p.text_muted)
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .text_color(p.text_secondary)
                            .child(format!("{active_count} items")),
                    )
                    .child(div().child(format!("{} RAM", format_bytes(mem_bytes as u64))))
                    .child(div().child(self.status_note.clone()))
                    .when(!vol_summary.is_empty(), |el| el.child(div().child(vol_summary))),
            )
            .child(
                div().child(
                    "↑↓ Nav · Enter Open · F3 Quick Look · Ctrl+T Tab · Ctrl+Shift+C Copy All · Alt+Space Summon",
                ),
            )
    }
}

impl Render for AzurchApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.preview_anim.tick() {
            window.request_animation_frame();
        }
        let p = self.palette;
        v_flex()
            .size_full()
            .relative()
            .bg(p.bg_canvas)
            .text_color(p.text_primary)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.dragging_splitter {
                    let delta = this.drag_start_x - f32::from(ev.position.x);
                    let next_w = (this.drag_start_w + delta).clamp(260.0, 680.0);
                    this.settings.preview_width = next_w;
                    this.preview_anim = PanelAnimator::new(next_w);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_splitter {
                        this.dragging_splitter = false;
                        this.settings.save();
                        cx.notify();
                    }
                }),
            )
            .child(self.render_header(cx))
            .child(self.render_tabs_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(if self.page == Page::Settings {
                        self.render_settings_page(cx).into_any_element()
                    } else {
                        v_flex()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .child(self.render_search_bar(cx))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .w_full()
                                    .overflow_hidden()
                                    .child(if self.view_mode == ViewMode::MediaGrid {
                                        self.render_media_grid(cx).into_any_element()
                                    } else {
                                        self.render_results_table(cx).into_any_element()
                                    })
                                    .when(self.preview_anim.value > 1.0, |el| {
                                        el.child(self.render_splitter(cx))
                                            .child(self.render_preview_pane(cx))
                                    }),
                            )
                            .into_any_element()
                    }),
            )
            .child(self.render_footer())
            .when(self.quick_look_open, |el| {
                el.child(self.render_quick_look_modal(cx))
            })
    }
}

fn render_highlighted_name(
    name: &str,
    ranges: &[(usize, usize)],
    p: AzurchPalette,
) -> impl IntoElement {
    let base = div()
        .w(px(250.0))
        .pr_2()
        .truncate()
        .font_weight(FontWeight::MEDIUM);

    if let Some(&(start, end)) = ranges.first() {
        if start < end
            && end <= name.len()
            && name.is_char_boundary(start)
            && name.is_char_boundary(end)
        {
            let before = name[..start].to_string();
            let matched = name[start..end].to_string();
            let after = name[end..].to_string();
            return base.child(
                h_flex()
                    .child(div().text_color(p.text_primary).child(before))
                    .child(
                        div()
                            .text_color(p.azure)
                            .font_weight(FontWeight::BOLD)
                            .child(matched),
                    )
                    .child(div().text_color(p.text_primary).child(after)),
            );
        }
    }

    base.text_color(p.text_primary).child(name.to_string())
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
    )
}

fn meta_row(label: &str, value: &str, p: AzurchPalette) -> impl IntoElement {
    h_flex()
        .justify_between()
        .child(div().text_color(p.text_muted).child(label.to_string()))
        .child(
            div()
                .text_color(p.text_primary)
                .font_weight(FontWeight::MEDIUM)
                .child(value.to_string()),
        )
}

fn read_text_preview(path: &str) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let mut buf = vec![0u8; 8192];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    if buf.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().take(60).collect();
    Some(lines.join("\n"))
}
