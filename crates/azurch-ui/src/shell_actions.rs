use crate::app::AzurchApp;
use crate::settings::{RowDensity, ThemeKind};
use crate::state::Page;
use crate::theme::{format_timestamp, AzurchPalette};
use azurch_core::query::{SortColumn, SortDirection};
use gpui_kit::{px, ClipboardItem, Context, Window};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

impl AzurchApp {
    pub(crate) fn toggle_sort(&mut self, col: SortColumn, cx: &mut Context<Self>) {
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
        self.run_search(true, cx);
    }

    pub(crate) fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        self.settings.show_preview = !self.settings.show_preview;
        let target = if self.settings.show_preview {
            self.settings.preview_width
        } else {
            0.0
        };
        self.preview_anim.animate_to(target);
        if self.settings.show_preview
            && let Some(i) = self.selected_idx
        {
            self.select_index(i, cx);
        }
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn apply_syntax_snippet(
        &mut self,
        snippet: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        self.suggest_anim.animate_to(0.0);
        self.page = Page::Search;
        self.sync_active_tab();
        self.run_search(true, cx);
    }

    pub(crate) fn scope_to_selected_folder(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            let target = if row.entry.is_dir {
                row.entry.full_path.clone()
            } else {
                row.entry.parent_path.clone()
            };
            if !target.is_empty() {
                self.folder_scope = Some(target);
                self.drive_filter = None;
                self.page = Page::Search;
                self.sync_active_tab();
                self.run_search(true, cx);
            }
        }
    }

    pub(crate) fn toggle_pin_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            let path = row.entry.full_path.clone();
            let name = row.entry.name.clone();
            let pinned = self.settings.toggle_pin(&path);
            self.settings.save();
            self.status_note = if pinned {
                format!("Pinned {name}")
            } else {
                format!("Unpinned {name}")
            };
            if self.page == Page::Pinned {
                self.load_pinned_results(false, cx);
            } else {
                cx.notify();
            }
        }
    }

    pub(crate) fn add_exclusion_from_input(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let val = self.excl_input.read(cx).value().trim().to_string();
        if val.is_empty() {
            return;
        }
        if !self
            .settings
            .exclude_patterns
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&val))
        {
            self.settings.exclude_patterns.push(val.clone());
            self.settings.save();
            self.show_toast(format!("Excluded \"{val}\""), false, cx);
        }
        self.excl_input
            .update(cx, |s, cx| s.set_value(String::new(), window, cx));
        cx.notify();
    }

    pub(crate) fn remove_exclusion(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.settings.exclude_patterns.len() {
            self.settings.exclude_patterns.remove(idx);
            self.settings.save();
            cx.notify();
        }
    }

    pub(crate) fn export_results_csv(&mut self, cx: &mut Context<Self>) {
        let rows: Vec<(String, String, String, u64, String)> = if self.page == Page::Files {
            let pane = &self.fm_panes[self.fm_active_pane];
            if pane.entries.is_empty() {
                self.show_toast("Nothing to export", true, cx);
                return;
            }
            if pane.selected_set.len() > 1 {
                pane.selected_set
                    .iter()
                    .filter_map(|&i| pane.entries.get(i))
                    .map(|e| {
                        (
                            e.name.clone(),
                            e.full_path.clone(),
                            e.extension.clone(),
                            e.size,
                            format_timestamp(e.modified_secs),
                        )
                    })
                    .collect()
            } else {
                pane.entries
                    .iter()
                    .map(|e| {
                        (
                            e.name.clone(),
                            e.full_path.clone(),
                            e.extension.clone(),
                            e.size,
                            format_timestamp(e.modified_secs),
                        )
                    })
                    .collect()
            }
        } else if self.results.is_empty() {
            return;
        } else if self.selected_set.len() > 1 {
            self.selected_set
                .iter()
                .filter_map(|&i| self.results.get(i))
                .map(|row| {
                    let e = &row.entry;
                    (
                        e.name.clone(),
                        e.full_path.clone(),
                        e.extension.clone(),
                        e.size,
                        format_timestamp(e.modified_secs),
                    )
                })
                .collect()
        } else {
            self.results
                .iter()
                .map(|row| {
                    let e = &row.entry;
                    (
                        e.name.clone(),
                        e.full_path.clone(),
                        e.extension.clone(),
                        e.size,
                        format_timestamp(e.modified_secs),
                    )
                })
                .collect()
        };
        let dir = dirs::desktop_dir()
            .or_else(dirs::download_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
        let out_path = dir.join(format!("azurch_export_{ts}.csv"));
        self.status_note = format!("Exporting {} rows...", rows.len());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn({
                    let path = out_path.clone();
                    async move {
                        let f = File::create(&path)?;
                        let mut w = std::io::BufWriter::with_capacity(64 * 1024, f);
                        writeln!(w, "name,path,extension,size_bytes,modified")?;
                        for (name, full_path, ext, size, mtime) in &rows {
                            let esc_name = name.replace('"', "\"\"");
                            let esc_path = full_path.replace('"', "\"\"");
                            let esc_ext = ext.replace('"', "\"\"");
                            writeln!(
                                w,
                                "\"{esc_name}\",\"{esc_path}\",\"{esc_ext}\",{size},\"{mtime}\""
                            )?;
                        }
                        w.flush()?;
                        Ok::<usize, std::io::Error>(rows.len())
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(count) => {
                        let p_str = out_path.to_string_lossy().into_owned();
                        cx.write_to_clipboard(ClipboardItem::new_string(p_str.clone()));
                        app.status_note = format!("Exported {count} rows -> {p_str}");
                    }
                    Err(err) => app.status_note = format!("CSV export failed: {err}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn set_theme(
        &mut self,
        theme: ThemeKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.theme = theme;
        self.palette = AzurchPalette::for_theme_with(
            theme,
            self.settings.backdrop,
            self.settings.use_system_accent,
        );
        self.palette
            .sync_platform(self.settings.backdrop, Some(window), cx);
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_backdrop(
        &mut self,
        backdrop: crate::settings::BackdropMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.backdrop = backdrop;
        self.palette = AzurchPalette::for_theme_with(
            self.settings.theme,
            backdrop,
            self.settings.use_system_accent,
        );
        self.palette.sync_platform(backdrop, Some(window), cx);
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn toggle_system_accent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.use_system_accent = !self.settings.use_system_accent;
        self.palette = AzurchPalette::for_theme_with(
            self.settings.theme,
            self.settings.backdrop,
            self.settings.use_system_accent,
        );
        self.palette
            .sync_platform(self.settings.backdrop, Some(window), cx);
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        let target = if self.settings.sidebar_collapsed {
            48.0
        } else {
            168.0
        };
        self.sidebar_anim.animate_to(target);
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn toggle_quick_look(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Files {
            let pane = &self.fm_panes[self.fm_active_pane];
            let Some(entry) = pane.selected_idx.and_then(|i| pane.entries.get(i)).cloned() else {
                return;
            };
            self.quick_look_open = !self.quick_look_open;
            self.quick_look_anim
                .animate_to(if self.quick_look_open { 1.0 } else { 0.0 });
            if self.quick_look_open {
                let target_path = entry.full_path.clone();
                self.preview_image_dims = None;
                if entry.is_dir {
                    self.preview_text = Some("Directory".into());
                } else if crate::state::is_image_ext(&entry.extension) {
                    self.preview_text = None;
                    cx.spawn(async move |this, cx| {
                        let dims = cx
                            .background_executor()
                            .spawn(async move {
                                azurch_core::file_ops::read_image_dimensions(
                                    std::path::Path::new(&target_path),
                                )
                            })
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.preview_image_dims = dims;
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    self.preview_text = Some("Loading preview...".into());
                    cx.spawn(async move |this, cx| {
                        let preview = cx
                            .background_executor()
                            .spawn(async move { crate::state::read_text_preview(&target_path) })
                            .await;
                        let _ = this.update(cx, |app, cx| {
                            app.preview_text = preview;
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            cx.notify();
            return;
        }
        if self.selected_idx.is_none() && !self.quick_look_open {
            return;
        }
        self.quick_look_open = !self.quick_look_open;
        self.quick_look_anim
            .animate_to(if self.quick_look_open { 1.0 } else { 0.0 });
        if self.quick_look_open
            && let Some(i) = self.selected_idx
        {
            self.select_index(i, cx);
        } else {
            cx.notify();
        }
    }

    pub(crate) fn toggle_suggest(&mut self, cx: &mut Context<Self>) {
        self.show_suggest = !self.show_suggest;
        self.suggest_anim
            .animate_to(if self.show_suggest { 1.0 } else { 0.0 });
        cx.notify();
    }

    pub(crate) fn set_scale(&mut self, scale: u32, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.ui_scale = scale.clamp(80, 140);
        window.set_rem_size(px(16.0 * (self.settings.ui_scale as f32 / 100.0)));
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn set_density(&mut self, density: RowDensity, cx: &mut Context<Self>) {
        self.settings.density = density;
        self.settings.save();
        cx.notify();
    }

    pub(crate) fn open_selected(&mut self) {
        if !self.raw_query.trim().is_empty() {
            self.settings.push_recent_query(&self.raw_query);
        }
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            self.settings.bump_frecency(&row.entry.full_path);
            self.settings.save();
            let _ = azurch_win32::open_file(&row.entry.full_path);
        }
    }

    pub(crate) fn open_selected_folder(&self) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            let _ = azurch_win32::open_containing_folder(&row.entry.full_path);
        }
    }

    pub(crate) fn open_selected_terminal(&self) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            let _ = azurch_win32::open_in_terminal(&row.entry.full_path);
        }
    }

    pub(crate) fn show_selected_properties(&self) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            let _ = azurch_win32::show_file_properties(&row.entry.full_path);
        }
    }

    pub(crate) fn trash_selected(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<(String, String, azurch_core::index::FileId)> =
            if self.selected_set.len() > 1 {
                self.selected_set
                    .iter()
                    .filter_map(|&i| self.results.get(i))
                    .map(|r| (r.entry.full_path.clone(), r.entry.name.clone(), r.entry.id))
                    .collect()
            } else if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
                vec![(row.entry.full_path.clone(), row.entry.name.clone(), row.entry.id)]
            } else {
                Vec::new()
            };
        if targets.is_empty() {
            return;
        }
        let eng = std::sync::Arc::clone(&self.engine);
        let total = targets.len();
        if total == 1 {
            self.show_toast(format!("Moving {} to Trash...", targets[0].1), false, cx);
        } else {
            self.show_toast(format!("Moving {total} items to Trash..."), false, cx);
        }

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut trashed_paths = Vec::new();
                    let mut last_err: Option<(String, anyhow::Error)> = None;
                    for (path, name, id) in targets {
                        match azurch_win32::move_to_recycle_bin(&path) {
                            Ok(()) => {
                                if !id.is_none() {
                                    eng.index.write().mark_deleted_by_id(id);
                                } else {
                                    eng.mark_path_deleted(std::path::Path::new(&path));
                                }
                                trashed_paths.push(path);
                            }
                            Err(err) => last_err = Some((name, err)),
                        }
                    }
                    (trashed_paths, last_err)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let (trashed_paths, last_err) = res;
                let ok_count = trashed_paths.len();
                if ok_count > 0 {
                    let orig_len = app.settings.pinned_paths.len();
                    app.settings
                        .pinned_paths
                        .retain(|p| !trashed_paths.iter().any(|tp| tp == p));
                    if app.settings.pinned_paths.len() != orig_len {
                        app.settings.save();
                    }
                }
                if let Some((name, err)) = last_err {
                    if total == 1 {
                        app.show_toast(format!("Trash failed for {name}: {err}"), true, cx);
                    } else {
                        app.show_toast(format!("Trashed {ok_count}/{total}, error: {err}"), true, cx);
                    }
                } else if total == 1 {
                    app.show_toast("Moved to Trash", false, cx);
                } else {
                    app.show_toast(format!("Moved {ok_count} items to Trash"), false, cx);
                }
                if ok_count > 0 {
                    app.run_search(false, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn copy_selected_path(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) {
            cx.write_to_clipboard(ClipboardItem::new_string(row.entry.full_path.clone()));
            self.status_note = format!("Copied {}", row.entry.name);
            cx.notify();
        }
    }

    pub(crate) fn copy_all_visible_paths(&mut self, cx: &mut Context<Self>) {
        let count = self.results.len().min(500);
        let joined: String = self
            .results
            .iter()
            .take(500)
            .map(|r| r.entry.full_path.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if !joined.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(joined));
            self.status_note = format!("Copied {count} paths");
            cx.notify();
        }
    }
}
