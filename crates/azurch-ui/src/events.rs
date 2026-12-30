use crate::app::AzurchApp;
use crate::state::{Page, SearchTab, ViewMode};
use azurch_core::query::FilterPreset;
use azurch_core::scanner::IndexEvent;
use gpui_kit::{Context, Window};
use std::path::PathBuf;
use std::time::Duration;

impl AzurchApp {
    pub(crate) fn sync_active_tab(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.query = self.raw_query.clone();
            tab.preset = self.preset;
            tab.date_filter = self.date_filter;
            tab.size_filter = self.size_filter;
            tab.folder_scope = self.folder_scope.clone();
            tab.drive_filter = self.drive_filter.clone();
            tab.sort_col = self.sort_col;
            tab.sort_dir = self.sort_dir;
            tab.title = if !self.raw_query.trim().is_empty() {
                let t = self.raw_query.trim();
                if t.chars().count() > 18 {
                    let s: String = t.chars().take(17).collect();
                    format!("{s}…")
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

    pub(crate) fn switch_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if idx >= self.tabs.len() {
            return;
        }
        self.active_tab = idx;
        let tab = self.tabs[idx].clone();
        self.raw_query = tab.query.clone();
        self.preset = tab.preset;
        self.date_filter = tab.date_filter;
        self.size_filter = tab.size_filter;
        self.folder_scope = tab.folder_scope;
        self.drive_filter = tab.drive_filter;
        self.sort_col = tab.sort_col;
        self.sort_dir = tab.sort_dir;
        self.view_mode = if tab.preset == FilterPreset::Media {
            ViewMode::MediaGrid
        } else {
            ViewMode::List
        };
        self.page = Page::Search;
        self.search_input
            .update(cx, |s, cx| s.set_value(tab.query, window, cx));
        self.run_search(true, cx);
    }

    pub(crate) fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.push(SearchTab::default());
        let idx = self.tabs.len() - 1;
        self.switch_tab(idx, window, cx);
        self.search_input.update(cx, |s, cx| s.focus(window, cx));
    }

    pub(crate) fn close_tab(&mut self, idx: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if idx < self.active_tab {
            self.active_tab -= 1;
        }
        let next = self.active_tab.min(self.tabs.len() - 1);
        self.switch_tab(next, window, cx);
    }

    pub(crate) fn rebuild_index_now(&mut self, cx: &mut Context<Self>) {
        let custom_roots: Vec<PathBuf> = self
            .settings
            .custom_roots
            .iter()
            .map(PathBuf::from)
            .collect();
        if self.engine.rebuild_index(custom_roots) {
            self.indexing_active = true;
            self.status_note = "Rebuilding index...".to_string();
        } else {
            self.status_note = "Index rebuild already in progress".to_string();
        }
        cx.notify();
    }

    pub(crate) fn spawn_event_poller(&self, window: &Window, cx: &mut Context<Self>) {
        let win_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let mut ticks_since_live_search = 0u32;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                let mut should_focus_search = false;
                let keep_going = this
                    .update(cx, |app, cx| {
                        let mut ui_dirty = false;
                        let mut need_search = false;
                        let mut saw_live = false;

                        while let Ok(ev) = app.engine.event_rx.try_recv() {
                            match ev {
                                IndexEvent::ScanStarted { root } => {
                                    app.indexing_active = true;
                                    app.status_note = format!("Scanning {root}...");
                                    ui_dirty = true;
                                }
                                IndexEvent::ScanProgress { root, count } => {
                                    app.indexing_active = true;
                                    app.status_note = format!("Indexing {root}: {count} items");
                                    ui_dirty = true;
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
                                        format!("{mode}  {count} indexed in {elapsed_ms} ms");
                                    need_search = true;
                                    ui_dirty = true;
                                }
                                IndexEvent::LiveChange => {
                                    saw_live = true;
                                }
                                IndexEvent::Error(e) => {
                                    app.status_note = format!("Error: {e}");
                                    ui_dirty = true;
                                }
                            }
                        }

                        if let Some((active, mem, vols)) = app.engine.try_stats()
                            && (active != app.cached_active_count
                                || mem != app.cached_mem_bytes
                                || vols.len() != app.cached_volumes.len())
                        {
                            app.cached_active_count = active;
                            app.cached_mem_bytes = mem;
                            app.cached_volumes = vols;
                            ui_dirty = true;
                        }

                        ticks_since_live_search = ticks_since_live_search.saturating_add(1);
                        if saw_live && (!app.indexing_active || ticks_since_live_search >= 8) {
                            need_search = true;
                        }

                        while app.hotkey_rx.try_recv().is_ok() {
                            should_focus_search = true;
                        }

                        while let Ok(tray_action) = app.tray_rx.try_recv() {
                            match tray_action {
                                azurch_win32::TrayAction::ShowHide => {
                                    should_focus_search = true;
                                }
                                azurch_win32::TrayAction::RebuildIndex => {
                                    app.rebuild_index_now(cx);
                                }
                                azurch_win32::TrayAction::OpenFolder(dir) => {
                                    app.browse_folder_in_fm(dir, cx);
                                }
                                azurch_win32::TrayAction::Quit => {
                                    cx.quit();
                                    return;
                                }
                            }
                        }

                        if let Some(ref toast) = app.toast
                            && std::time::Instant::now() >= toast.expires_at
                        {
                            if app.toast_anim.target() > 0.01 {
                                app.toast_anim.animate_to(0.0);
                                ui_dirty = true;
                            } else if app.toast_anim.value <= 0.05 {
                                app.toast = None;
                                ui_dirty = true;
                            }
                        }

                        if need_search {
                            ticks_since_live_search = 0;
                            app.run_search(false, cx);
                        } else if ui_dirty {
                            cx.notify();
                        }
                    })
                    .is_ok();
                if !keep_going {
                    break;
                }
                if should_focus_search {
                    let search_input = this
                        .update(cx, |app, _| app.search_input.clone())
                        .ok();
                    if let Some(input) = search_input {
                        let _ = win_handle.update(cx, |_, window, cx| {
                            input.update(cx, |s, cx| s.focus(window, cx));
                        });
                    }
                }
            }
        })
        .detach();
    }
}
