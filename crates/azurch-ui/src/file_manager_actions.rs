use crate::app::AzurchApp;
use crate::state::{FileClipboard, FileOpModalKind, Page, ToastMessage, UndoAction};
use azurch_core::file_ops::{
    copy_entry, create_directory, create_file, extract_zip, list_directory, move_entry,
    rename_entry, zip_entry,
};
use azurch_core::query::{SortColumn, SortDirection};
use gpui_kit::{Context, ScrollStrategy, Window};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

impl AzurchApp {
    pub(crate) fn show_toast(&mut self, text: impl Into<String>, is_error: bool, cx: &mut Context<Self>) {
        let msg = text.into();
        self.status_note = msg.clone();
        self.toast = Some(ToastMessage {
            text: msg,
            is_error,
            expires_at: Instant::now() + Duration::from_millis(2800),
        });
        self.toast_anim.animate_to(1.0);
        cx.notify();
    }

    pub(crate) fn fm_navigate(
        &mut self,
        pane_idx: usize,
        path: String,
        push_history: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.fm_panes.get_mut(pane_idx) else {
            return;
        };
        if push_history && !pane.current_dir.is_empty() && pane.current_dir != path {
            let prev = pane.current_dir.clone();
            pane.history_back.push(prev);
            if pane.history_back.len() > 64 {
                pane.history_back.remove(0);
            }
            pane.history_fwd.clear();
        }
        pane.current_dir = path.clone();
        pane.error = None;
        pane.load_gen = pane.load_gen.wrapping_add(1);
        let req_gen = pane.load_gen;
        let sort_col = pane.sort_col;
        let sort_dir = pane.sort_dir;
        let show_hidden = pane.show_hidden;

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    list_directory(Path::new(&path), sort_col, sort_dir, show_hidden)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                let Some(p) = app.fm_panes.get_mut(pane_idx) else {
                    return;
                };
                if p.load_gen != req_gen {
                    return;
                }
                match res {
                    Ok(entries) => {
                        p.entries = entries;
                        p.error = None;
                        p.selected_set.clear();
                        if p.entries.is_empty() {
                            p.selected_idx = None;
                            p.selection_anchor = None;
                        } else {
                            p.selected_idx = Some(0);
                            p.selected_set.insert(0);
                            p.selection_anchor = Some(0);
                            p.scroll.scroll_to_item(0, ScrollStrategy::Top);
                        }
                    }
                    Err(e) => {
                        p.entries.clear();
                        p.selected_idx = None;
                        p.error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn fm_refresh_all(&mut self, cx: &mut Context<Self>) {
        let dir0 = self.fm_panes[0].current_dir.clone();
        self.fm_navigate(0, dir0, false, cx);
        if self.fm_dual_pane {
            let dir1 = self.fm_panes[1].current_dir.clone();
            self.fm_navigate(1, dir1, false, cx);
        }
    }

    pub(crate) fn fm_go_back(&mut self, cx: &mut Context<Self>) {
        let idx = self.fm_active_pane;
        if let Some(prev) = self.fm_panes[idx].history_back.pop() {
            let cur = self.fm_panes[idx].current_dir.clone();
            self.fm_panes[idx].history_fwd.push(cur);
            self.fm_navigate(idx, prev, false, cx);
        }
    }

    pub(crate) fn fm_go_forward(&mut self, cx: &mut Context<Self>) {
        let idx = self.fm_active_pane;
        if let Some(next) = self.fm_panes[idx].history_fwd.pop() {
            let cur = self.fm_panes[idx].current_dir.clone();
            self.fm_panes[idx].history_back.push(cur);
            self.fm_navigate(idx, next, false, cx);
        }
    }

    pub(crate) fn fm_go_up(&mut self, cx: &mut Context<Self>) {
        let idx = self.fm_active_pane;
        let cur = self.fm_panes[idx].current_dir.clone();
        if let Some(parent) = Path::new(&cur).parent() {
            let p_str = parent.to_string_lossy().into_owned();
            if !p_str.is_empty() && p_str != cur {
                self.fm_navigate(idx, p_str, true, cx);
            }
        }
    }

    pub(crate) fn fm_toggle_sort(&mut self, pane_idx: usize, col: SortColumn, cx: &mut Context<Self>) {
        let pane = &mut self.fm_panes[pane_idx];
        if pane.sort_col == col {
            pane.sort_dir = match pane.sort_dir {
                SortDirection::Asc => SortDirection::Desc,
                SortDirection::Desc => SortDirection::Asc,
            };
        } else {
            pane.sort_col = col;
            pane.sort_dir = match col {
                SortColumn::Size | SortColumn::Modified => SortDirection::Desc,
                _ => SortDirection::Asc,
            };
        }
        let dir = pane.current_dir.clone();
        self.fm_navigate(pane_idx, dir, false, cx);
    }

    pub(crate) fn fm_toggle_hidden(&mut self, cx: &mut Context<Self>) {
        let idx = self.fm_active_pane;
        self.fm_panes[idx].show_hidden = !self.fm_panes[idx].show_hidden;
        let dir = self.fm_panes[idx].current_dir.clone();
        self.fm_navigate(idx, dir, false, cx);
    }

    pub(crate) fn fm_select(&mut self, pane_idx: usize, row_idx: usize, cx: &mut Context<Self>) {
        self.fm_active_pane = pane_idx;
        if let Some(pane) = self.fm_panes.get_mut(pane_idx)
            && row_idx < pane.entries.len()
        {
            pane.selected_idx = Some(row_idx);
            pane.selected_set.clear();
            pane.selected_set.insert(row_idx);
            pane.selection_anchor = Some(row_idx);
            pane.scroll.scroll_to_item(row_idx, ScrollStrategy::Top);
            cx.notify();
        }
    }

    pub(crate) fn fm_select_with_modifiers(
        &mut self,
        pane_idx: usize,
        row_idx: usize,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        self.fm_active_pane = pane_idx;
        let Some(pane) = self.fm_panes.get_mut(pane_idx) else {
            return;
        };
        if row_idx >= pane.entries.len() {
            return;
        }
        if shift && let Some(anchor) = pane.selection_anchor {
            let (lo, hi) = if anchor <= row_idx {
                (anchor, row_idx)
            } else {
                (row_idx, anchor)
            };
            pane.selected_set.clear();
            for i in lo..=hi {
                pane.selected_set.insert(i);
            }
            pane.selected_idx = Some(row_idx);
        } else if ctrl {
            if !pane.selected_set.remove(&row_idx) {
                pane.selected_set.insert(row_idx);
            }
            pane.selected_idx = Some(row_idx);
            pane.selection_anchor = Some(row_idx);
        } else {
            pane.selected_set.clear();
            pane.selected_set.insert(row_idx);
            pane.selected_idx = Some(row_idx);
            pane.selection_anchor = Some(row_idx);
        }
        pane.scroll.scroll_to_item(row_idx, ScrollStrategy::Top);
        cx.notify();
    }

    pub(crate) fn fm_select_all(&mut self, cx: &mut Context<Self>) {
        let pane = &mut self.fm_panes[self.fm_active_pane];
        pane.selected_set.clear();
        for i in 0..pane.entries.len() {
            pane.selected_set.insert(i);
        }
        if !pane.entries.is_empty() && pane.selected_idx.is_none() {
            pane.selected_idx = Some(0);
        }
        cx.notify();
    }

    pub(crate) fn fm_start_edit_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur = self.fm_panes[self.fm_active_pane].current_dir.clone();
        self.fm_editing_path = true;
        self.fm_path_input.update(cx, |s, cx| {
            s.set_value(cur, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn fm_open_entry(&mut self, pane_idx: usize, row_idx: usize, cx: &mut Context<Self>) {
        let Some(entry) = self
            .fm_panes
            .get(pane_idx)
            .and_then(|p| p.entries.get(row_idx))
            .cloned()
        else {
            return;
        };
        if entry.is_dir {
            self.fm_navigate(pane_idx, entry.full_path, true, cx);
        } else {
            let _ = azurch_win32::open_file(&entry.full_path);
        }
    }

    pub(crate) fn browse_folder_in_fm(&mut self, dir: String, cx: &mut Context<Self>) {
        self.page = Page::Files;
        self.fm_navigate(self.fm_active_pane, dir, true, cx);
    }

    fn fm_selected_paths(&self) -> Vec<(String, String)> {
        let pane = &self.fm_panes[self.fm_active_pane];
        if !pane.selected_set.is_empty() {
            pane.selected_set
                .iter()
                .filter_map(|&i| pane.entries.get(i))
                .map(|e| (e.full_path.clone(), e.name.clone()))
                .collect()
        } else if let Some(e) = pane.selected_idx.and_then(|i| pane.entries.get(i)) {
            vec![(e.full_path.clone(), e.name.clone())]
        } else {
            Vec::new()
        }
    }

    pub(crate) fn fm_copy_selected(&mut self, cx: &mut Context<Self>) {
        let items = self.fm_selected_paths();
        if items.is_empty() {
            return;
        }
        let label = if items.len() == 1 {
            format!("Copied \"{}\" to clipboard", items[0].1)
        } else {
            format!("Copied {} items to clipboard", items.len())
        };
        self.fm_clipboard = Some(FileClipboard {
            paths: items.into_iter().map(|(p, _)| p).collect(),
            is_cut: false,
        });
        self.show_toast(label, false, cx);
    }

    pub(crate) fn fm_cut_selected(&mut self, cx: &mut Context<Self>) {
        let items = self.fm_selected_paths();
        if items.is_empty() {
            return;
        }
        let label = if items.len() == 1 {
            format!("Cut \"{}\" — ready to paste", items[0].1)
        } else {
            format!("Cut {} items — ready to paste", items.len())
        };
        self.fm_clipboard = Some(FileClipboard {
            paths: items.into_iter().map(|(p, _)| p).collect(),
            is_cut: true,
        });
        self.show_toast(label, false, cx);
    }

    pub(crate) fn fm_paste(&mut self, cx: &mut Context<Self>) {
        let dst_dir = self.fm_panes[self.fm_active_pane].current_dir.clone();
        self.fm_paste_into(dst_dir, cx);
    }

    pub(crate) fn fm_paste_into(&mut self, dst_dir: String, cx: &mut Context<Self>) {
        let Some(clip) = self.fm_clipboard.clone() else {
            self.show_toast("Clipboard is empty", true, cx);
            return;
        };
        if clip.paths.is_empty() {
            return;
        }
        let eng = Arc::clone(&self.engine);
        let op_label = if clip.is_cut { "Moving" } else { "Copying" };
        self.show_toast(format!("{op_label} {} item(s)...", clip.paths.len()), false, cx);

        cx.spawn(async move |this, cx| {
            let dst_path = PathBuf::from(&dst_dir);
            let is_cut = clip.is_cut;
            let paths = clip.paths;
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut ok = 0usize;
                    let mut last_err: Option<anyhow::Error> = None;
                    let mut undos = Vec::new();
                    for p_str in paths {
                        let src_path = PathBuf::from(&p_str);
                        let old_parent = src_path
                            .parent()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let step = if is_cut {
                            move_entry(&src_path, &dst_path)
                        } else {
                            copy_entry(&src_path, &dst_path)
                        };
                        match step {
                            Ok(created) => {
                                if is_cut {
                                    eng.mark_path_deleted(&src_path);
                                    if !old_parent.is_empty() {
                                        undos.push(UndoAction::Move {
                                            old_parent,
                                            new_path: created.to_string_lossy().into_owned(),
                                        });
                                    }
                                }
                                eng.upsert_single_path(&created);
                                ok += 1;
                            }
                            Err(e) => last_err = Some(e),
                        }
                    }
                    (ok, undos, last_err)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                let (ok, undos, last_err) = res;
                if is_cut && ok > 0 {
                    for u in undos {
                        app.fm_undo_stack.push(u);
                    }
                    if app.fm_undo_stack.len() > 20 {
                        let drop_n = app.fm_undo_stack.len() - 20;
                        app.fm_undo_stack.drain(..drop_n);
                    }
                    if last_err.is_none() {
                        app.fm_clipboard = None;
                    }
                }
                if let Some(err) = last_err {
                    app.show_toast(format!("Pasted {ok}, error: {err}"), true, cx);
                } else {
                    let verb = if is_cut { "Moved" } else { "Copied" };
                    app.show_toast(format!("{verb} {ok} item(s)"), false, cx);
                }
                app.fm_refresh_all(cx);
                if app.page != Page::Files && app.page != Page::Settings {
                    app.run_search(false, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn fm_trash_selected(&mut self, cx: &mut Context<Self>) {
        let items = self.fm_selected_paths();
        if items.is_empty() {
            return;
        }
        let eng = Arc::clone(&self.engine);
        let total = items.len();
        self.show_toast(format!("Moving {total} item(s) to Trash..."), false, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let mut ok = 0usize;
                    let mut last_err: Option<anyhow::Error> = None;
                    for (path_str, _) in items {
                        match azurch_win32::move_to_recycle_bin(&path_str) {
                            Ok(()) => {
                                eng.mark_path_deleted(Path::new(&path_str));
                                ok += 1;
                            }
                            Err(e) => last_err = Some(e),
                        }
                    }
                    (ok, last_err)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let (ok, last_err) = res;
                if let Some(err) = last_err {
                    app.show_toast(format!("Trashed {ok}/{total}, error: {err}"), true, cx);
                } else {
                    app.show_toast(format!("Moved {ok} item(s) to Trash"), false, cx);
                }
                app.fm_refresh_all(cx);
            });
        })
        .detach();
    }

    pub(crate) fn fm_open_modal(
        &mut self,
        kind: FileOpModalKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(kind, FileOpModalKind::BulkRename { .. }) {
            self.fm_modal = Some(kind);
            self.bulk_find_input
                .update(cx, |s, cx| {
                    s.set_value(String::new(), window, cx);
                    s.focus(window, cx);
                });
            self.bulk_replace_input
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
            self.bulk_prefix_input
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
            self.bulk_suffix_input
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
            self.bulk_sequential = false;
            cx.notify();
            return;
        }
        let initial = match &kind {
            FileOpModalKind::NewFolder => "New Folder".to_string(),
            FileOpModalKind::NewFile => "untitled.txt".to_string(),
            FileOpModalKind::Rename { orig_name, .. } => orig_name.clone(),
            FileOpModalKind::BulkRename { .. } => String::new(),
        };
        self.fm_modal = Some(kind);
        self.fm_modal_input.update(cx, |s, cx| {
            s.set_value(initial, window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn fm_close_modal(&mut self, cx: &mut Context<Self>) {
        self.fm_modal = None;
        cx.notify();
    }

    pub(crate) fn fm_submit_modal(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.fm_modal.take() else {
            return;
        };
        if let FileOpModalKind::BulkRename { targets } = kind {
            let find = self.bulk_find_input.read(cx).value().to_string();
            let replace = self.bulk_replace_input.read(cx).value().to_string();
            let prefix = self.bulk_prefix_input.read(cx).value().to_string();
            let suffix = self.bulk_suffix_input.read(cx).value().to_string();
            let seq = self.bulk_sequential;
            let eng = Arc::clone(&self.engine);

            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        let mut ok_count = 0usize;
                        let mut undos = Vec::new();
                        for (i, (full_path, orig_name)) in targets.iter().enumerate() {
                            let new_name = crate::state::apply_bulk_rename_rule(
                                orig_name,
                                &find,
                                &replace,
                                &prefix,
                                &suffix,
                                seq.then_some(i + 1),
                            );
                            if new_name == *orig_name || new_name.trim().is_empty() {
                                continue;
                            }
                            let old = PathBuf::from(full_path);
                            if let Ok(renamed) = rename_entry(&old, &new_name) {
                                eng.mark_path_deleted(&old);
                                eng.upsert_single_path(&renamed);
                                undos.push(UndoAction::Rename {
                                    old_path: old.to_string_lossy().into_owned(),
                                    new_path: renamed.to_string_lossy().into_owned(),
                                });
                                ok_count += 1;
                            }
                        }
                        (ok_count, undos)
                    })
                    .await;
                let _ = this.update(cx, |app, cx| {
                    let (count, undos) = res;
                    for u in undos {
                        app.fm_undo_stack.push(u);
                    }
                    if app.fm_undo_stack.len() > 20 {
                        let drop_n = app.fm_undo_stack.len() - 20;
                        app.fm_undo_stack.drain(..drop_n);
                    }
                    app.show_toast(format!("Renamed {count} items"), false, cx);
                    app.fm_refresh_all(cx);
                });
            })
            .detach();
            return;
        }
        let input_val = self.fm_modal_input.read(cx).value().trim().to_string();
        if input_val.is_empty() {
            self.show_toast("Name cannot be empty", true, cx);
            return;
        }
        let parent_dir = self.fm_panes[self.fm_active_pane].current_dir.clone();
        let eng = Arc::clone(&self.engine);

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match &kind {
                        FileOpModalKind::NewFolder => {
                            let created = create_directory(Path::new(&parent_dir), &input_val)?;
                            eng.upsert_single_path(&created);
                            Ok::<(String, Option<UndoAction>), anyhow::Error>((
                                format!("Created folder {input_val}"),
                                None,
                            ))
                        }
                        FileOpModalKind::NewFile => {
                            let created = create_file(Path::new(&parent_dir), &input_val)?;
                            eng.upsert_single_path(&created);
                            Ok((format!("Created file {input_val}"), None))
                        }
                        FileOpModalKind::Rename { target_path, .. } => {
                            let old = PathBuf::from(target_path);
                            let renamed = rename_entry(&old, &input_val)?;
                            eng.mark_path_deleted(&old);
                            eng.upsert_single_path(&renamed);
                            Ok((
                                format!("Renamed to {input_val}"),
                                Some(UndoAction::Rename {
                                    old_path: old.to_string_lossy().into_owned(),
                                    new_path: renamed.to_string_lossy().into_owned(),
                                }),
                            ))
                        }
                        FileOpModalKind::BulkRename { .. } => {
                            Ok(("Renamed".to_string(), None))
                        }
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| match res {
                Ok((msg, undo)) => {
                    if let Some(u) = undo {
                        app.fm_undo_stack.push(u);
                        if app.fm_undo_stack.len() > 20 {
                            app.fm_undo_stack.remove(0);
                        }
                    }
                    app.show_toast(msg, false, cx);
                    app.fm_refresh_all(cx);
                    if app.page != Page::Files && app.page != Page::Settings {
                        app.run_search(false, cx);
                    }
                }
                Err(e) => app.show_toast(format!("Operation failed: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn fm_undo(&mut self, cx: &mut Context<Self>) {
        let Some(action) = self.fm_undo_stack.pop() else {
            self.show_toast("Nothing to undo", true, cx);
            return;
        };
        let eng = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    match action {
                        UndoAction::Rename {
                            old_path,
                            new_path,
                        } => {
                            let old_name = Path::new(&old_path)
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            let src = PathBuf::from(&new_path);
                            let restored = rename_entry(&src, &old_name)?;
                            eng.mark_path_deleted(&src);
                            eng.upsert_single_path(&restored);
                            Ok::<String, anyhow::Error>(format!("Undid rename -> {old_name}"))
                        }
                        UndoAction::Move {
                            old_parent,
                            new_path,
                        } => {
                            let src = PathBuf::from(&new_path);
                            let restored = move_entry(&src, Path::new(&old_parent))?;
                            eng.mark_path_deleted(&src);
                            eng.upsert_single_path(&restored);
                            Ok("Undid move".to_string())
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(msg) => {
                    app.show_toast(msg, false, cx);
                    app.fm_refresh_all(cx);
                }
                Err(e) => app.show_toast(format!("Undo failed: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn fm_zip_path(&mut self, path: String, cx: &mut Context<Self>) {
        let eng = Arc::clone(&self.engine);
        self.show_toast("Compressing to ZIP...", false, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let out = zip_entry(Path::new(&path))?;
                    eng.upsert_single_path(&out);
                    Ok::<PathBuf, anyhow::Error>(out)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(out) => {
                    let n = out
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    app.show_toast(format!("Created {n}"), false, cx);
                    app.fm_refresh_all(cx);
                    if app.page != Page::Files && app.page != Page::Settings {
                        app.run_search(false, cx);
                    }
                }
                Err(e) => app.show_toast(format!("ZIP failed: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn fm_extract_path(&mut self, path: String, cx: &mut Context<Self>) {
        let eng = Arc::clone(&self.engine);
        self.show_toast("Extracting archive...", false, cx);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let out = extract_zip(Path::new(&path))?;
                    eng.upsert_single_path(&out);
                    Ok::<PathBuf, anyhow::Error>(out)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(out) => {
                    let n = out
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    app.show_toast(format!("Extracted to {n}"), false, cx);
                    app.fm_refresh_all(cx);
                    if app.page != Page::Files && app.page != Page::Settings {
                        app.run_search(false, cx);
                    }
                }
                Err(e) => app.show_toast(format!("Extract failed: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn fm_move_to_dir(&mut self, src: String, dst_dir: String, cx: &mut Context<Self>) {
        if src == dst_dir {
            return;
        }
        let eng = Arc::clone(&self.engine);
        let src_pb = PathBuf::from(&src);
        let dst_pb = PathBuf::from(&dst_dir);
        let old_parent = src_pb
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let moved = move_entry(&src_pb, &dst_pb)?;
                    eng.mark_path_deleted(&src_pb);
                    eng.upsert_single_path(&moved);
                    Ok::<PathBuf, anyhow::Error>(moved)
                })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(moved) => {
                    if !old_parent.is_empty() {
                        app.fm_undo_stack.push(UndoAction::Move {
                            old_parent,
                            new_path: moved.to_string_lossy().into_owned(),
                        });
                    }
                    let n = moved
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    app.show_toast(format!("Moved {n}"), false, cx);
                    app.fm_refresh_all(cx);
                }
                Err(e) => app.show_toast(format!("Move failed: {e}"), true, cx),
            });
        })
        .detach();
    }

    pub(crate) fn fm_open_rename_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = &self.fm_panes[self.fm_active_pane];
        if pane.selected_set.len() >= 2 {
            let targets: Vec<(String, String)> = pane
                .selected_set
                .iter()
                .filter_map(|&i| pane.entries.get(i))
                .map(|e| (e.full_path.clone(), e.name.clone()))
                .collect();
            if targets.len() >= 2 {
                self.fm_open_modal(FileOpModalKind::BulkRename { targets }, window, cx);
                return;
            }
        }
        if let Some(entry) = pane.selected_idx.and_then(|i| pane.entries.get(i)) {
            let target_path = entry.full_path.clone();
            let orig_name = entry.name.clone();
            self.fm_open_modal(
                FileOpModalKind::Rename {
                    target_path,
                    orig_name,
                },
                window,
                cx,
            );
        }
    }

    pub(crate) fn fm_calc_folder_sizes(&mut self, cx: &mut Context<Self>) {
        let pane_idx = self.fm_active_pane;
        let pane = &self.fm_panes[pane_idx];
        let req_gen = pane.load_gen;
        let folders: Vec<(usize, String)> = pane
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.is_dir.then_some((i, e.full_path.clone())))
            .collect();
        if folders.is_empty() {
            self.show_toast("No folders to measure", false, cx);
            return;
        }
        self.show_toast(format!("Calculating {} folder sizes...", folders.len()), false, cx);
        cx.spawn(async move |this, cx| {
            let sizes: Vec<(usize, u64)> = cx
                .background_executor()
                .spawn(async move {
                    folders
                        .into_iter()
                        .map(|(i, p)| (i, azurch_core::file_ops::dir_size(Path::new(&p))))
                        .collect()
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                let pane = &mut app.fm_panes[pane_idx];
                if pane.load_gen != req_gen {
                    return;
                }
                for (i, sz) in sizes {
                    if let Some(entry) = pane.entries.get_mut(i) {
                        entry.size = sz;
                    }
                }
                app.show_toast("Folder sizes updated", false, cx);
            });
        })
        .detach();
    }
}
