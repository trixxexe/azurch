use crate::app::AzurchApp;
use crate::state::{is_image_ext, read_text_preview, Page, ResultRow};
use azurch_core::index::{FileId, ResolvedEntry};
use gpui_kit::{Context, ScrollStrategy};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Safety cap for on-demand SHA-256 hashing so multi-GB images don't saturate disk I/O.
const MAX_SHA256_BYTES: u64 = 256 * 1024 * 1024;

impl AzurchApp {
    pub(crate) fn load_pinned_results(&mut self, reset_selection: bool, cx: &mut Context<Self>) {
        self.pinned_gen = self.pinned_gen.wrapping_add(1);
        let request_gen = self.pinned_gen;
        let pinned_paths = self.settings.pinned_paths.clone();

        if pinned_paths.is_empty() {
            self.results.clear();
            self.total_matched = 0;
            self.query_elapsed_us = 0;
            self.selected_idx = None;
            self.preview_text = None;
            self.preview_sha256 = None;
            self.preview_locks = None;
            self.preview_gen = self.preview_gen.wrapping_add(1);
            self.hash_gen.fetch_add(1, Ordering::Relaxed);
            self.locks_gen = self.locks_gen.wrapping_add(1);
            cx.notify();
            return;
        }

        let prev_selected_path = if !reset_selection {
            self.selected_idx
                .and_then(|i| self.results.get(i))
                .map(|r| r.entry.full_path.clone())
        } else {
            None
        };

        cx.spawn(async move |this, cx| {
            let rows = cx
                .background_executor()
                .spawn(async move {
                    let mut out = Vec::with_capacity(pinned_paths.len());
                    for p_str in pinned_paths {
                        let p = PathBuf::from(&p_str);
                        let meta = std::fs::metadata(&p).ok();
                        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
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
                        out.push(ResultRow {
                            entry: ResolvedEntry {
                                id: FileId::NONE,
                                name,
                                full_path: p_str,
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
                    out
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.pinned_gen != request_gen || app.page != Page::Pinned {
                    return;
                }
                app.total_matched = rows.len();
                app.query_elapsed_us = 10;
                app.results = rows;
                if app.results.is_empty() {
                    app.selected_idx = None;
                } else if let Some(prev) = prev_selected_path
                    && let Some(pos) = app.results.iter().position(|r| r.entry.full_path == prev)
                {
                    app.selected_idx = Some(pos);
                } else if reset_selection || app.selected_idx.is_none() {
                    app.select_index(0, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn select_with_modifiers(
        &mut self,
        idx: usize,
        ctrl: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        if idx >= self.results.len() {
            return;
        }
        if shift && let Some(anchor) = self.selection_anchor {
            let (lo, hi) = if anchor <= idx {
                (anchor, idx)
            } else {
                (idx, anchor)
            };
            self.selected_set.clear();
            for i in lo..=hi {
                self.selected_set.insert(i);
            }
            self.select_index_inner(idx, false, cx);
        } else if ctrl {
            if !self.selected_set.remove(&idx) {
                self.selected_set.insert(idx);
            }
            self.selection_anchor = Some(idx);
            self.select_index_inner(idx, false, cx);
        } else {
            self.select_index(idx, cx);
        }
    }

    pub(crate) fn select_all_results(&mut self, cx: &mut Context<Self>) {
        self.selected_set.clear();
        for i in 0..self.results.len() {
            self.selected_set.insert(i);
        }
        if !self.results.is_empty() && self.selected_idx.is_none() {
            self.selected_idx = Some(0);
        }
        cx.notify();
    }

    pub(crate) fn select_index(&mut self, idx: usize, cx: &mut Context<Self>) {
        self.selected_set.clear();
        self.selected_set.insert(idx);
        self.selection_anchor = Some(idx);
        self.select_index_inner(idx, true, cx);
    }

    fn select_index_inner(&mut self, idx: usize, _reset: bool, cx: &mut Context<Self>) {
        if idx >= self.results.len() {
            return;
        }
        self.selected_idx = Some(idx);
        self.preview_sha256 = None;
        self.preview_locks = None;
        self.preview_dir_size = None;
        self.preview_image_dims = None;
        self.confirm_kill_pid = None;
        self.preview_gen = self.preview_gen.wrapping_add(1);
        self.dir_size_gen = self.dir_size_gen.wrapping_add(1);
        self.hash_gen.fetch_add(1, Ordering::Relaxed);
        self.locks_gen = self.locks_gen.wrapping_add(1);
        let request_gen = self.preview_gen;
        let dsize_gen = self.dir_size_gen;
        self.list_scroll.scroll_to_item(idx, ScrollStrategy::Top);

        if self.settings.show_preview || self.quick_look_open {
            let entry = &self.results[idx].entry;
            if entry.is_dir {
                self.preview_text = Some("Directory".into());
                let dir_path = entry.full_path.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(60))
                        .await;
                    let still_cur = this
                        .update(cx, |app, _| app.dir_size_gen == dsize_gen)
                        .unwrap_or(false);
                    if !still_cur {
                        return;
                    }
                    let bytes = cx
                        .background_executor()
                        .spawn(async move {
                            azurch_core::file_ops::dir_size(std::path::Path::new(&dir_path))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        if app.dir_size_gen == dsize_gen {
                            app.preview_dir_size = Some(bytes);
                            cx.notify();
                        }
                    });
                })
                .detach();
            } else if is_image_ext(&entry.extension) {
                self.preview_text = None;
                let img_path = entry.full_path.clone();
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(60))
                        .await;
                    let still_cur = this
                        .update(cx, |app, _| app.preview_gen == request_gen)
                        .unwrap_or(false);
                    if !still_cur {
                        return;
                    }
                    let dims = cx
                        .background_executor()
                        .spawn(async move {
                            azurch_core::file_ops::read_image_dimensions(std::path::Path::new(
                                &img_path,
                            ))
                        })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        if app.preview_gen == request_gen {
                            app.preview_image_dims = dims;
                            cx.notify();
                        }
                    });
                })
                .detach();
            } else {
                let target_path = entry.full_path.clone();
                self.preview_text = Some("Loading preview...".into());
                cx.spawn(async move |this, cx| {
                    // 60ms debounce so holding Up/Down skips intermediate disk reads.
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(60))
                        .await;
                    let still_cur = this
                        .update(cx, |app, _| app.preview_gen == request_gen)
                        .unwrap_or(false);
                    if !still_cur {
                        return;
                    }
                    let preview = cx
                        .background_executor()
                        .spawn(async move { read_text_preview(&target_path) })
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        if app.preview_gen == request_gen {
                            app.preview_text = preview;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub(crate) fn kill_locking_process(&mut self, pid: u32, name: String, cx: &mut Context<Self>) {
        self.confirm_kill_pid = None;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { azurch_win32::terminate_process(pid) })
                .await;
            let _ = this.update(cx, |app, cx| match res {
                Ok(()) => {
                    app.show_toast(format!("Ended {name} (PID {pid})"), false, cx);
                    app.check_selected_locks(cx);
                }
                Err(e) => {
                    app.show_toast(format!("Failed to end PID {pid}: {e}"), true, cx);
                }
            });
        })
        .detach();
    }

    /// On-demand SHA-256 hashing running strictly off the UI thread, capped at
    /// `MAX_SHA256_BYTES` and cancelled immediately when selection changes.
    pub(crate) fn compute_selected_sha256(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) else {
            return;
        };
        if row.entry.is_dir {
            return;
        }
        if row.entry.size > MAX_SHA256_BYTES {
            self.status_note = "SHA-256 skipped (file > 256 MB)".to_string();
            cx.notify();
            return;
        }

        let target_path = row.entry.full_path.clone();
        let request_gen = self.hash_gen.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let hash_gen_ref = Arc::clone(&self.hash_gen);
        self.status_note = format!("Hashing {}...", row.entry.name);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let hash_res = cx
                .background_executor()
                .spawn({
                    let path = target_path.clone();
                    async move {
                        let mut f = File::open(&path).ok()?;
                        if f.metadata().ok()?.len() > MAX_SHA256_BYTES {
                            return None;
                        }
                        let mut hasher = Sha256::new();
                        let mut buf = [0u8; 64 * 1024];
                        loop {
                            if hash_gen_ref.load(Ordering::Relaxed) != request_gen {
                                return None;
                            }
                            let n = f.read(&mut buf).ok()?;
                            if n == 0 {
                                break;
                            }
                            hasher.update(&buf[..n]);
                        }
                        let digest = hasher.finalize();
                        Some(digest.iter().map(|b| format!("{b:02x}")).collect::<String>())
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.hash_gen.load(Ordering::Relaxed) != request_gen {
                    return;
                }
                let still_selected = app
                    .selected_idx
                    .and_then(|i| app.results.get(i))
                    .is_some_and(|r| r.entry.full_path == target_path);
                if still_selected {
                    app.preview_sha256 = hash_res;
                    app.status_note = if app.preview_sha256.is_some() {
                        "SHA-256 computed".to_string()
                    } else {
                        "SHA-256 skipped or failed".to_string()
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn check_selected_locks(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.selected_idx.and_then(|i| self.results.get(i)) else {
            return;
        };
        let target_path = row.entry.full_path.clone();
        let name = row.entry.name.clone();
        self.check_locks_for_path(target_path, name, false, cx);
    }

    pub(crate) fn check_locks_for_path(
        &mut self,
        target_path: String,
        name: String,
        report_toast: bool,
        cx: &mut Context<Self>,
    ) {
        self.locks_gen = self.locks_gen.wrapping_add(1);
        let request_gen = self.locks_gen;
        self.status_note = format!("Checking locks on {name}...");
        cx.notify();

        cx.spawn(async move |this, cx| {
            let locks = cx
                .background_executor()
                .spawn({
                    let path = target_path.clone();
                    async move { azurch_win32::find_locking_processes(&path) }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.locks_gen != request_gen {
                    return;
                }
                if report_toast {
                    let msg = if locks.is_empty() {
                        format!("No active locks on {name}")
                    } else {
                        let summary: Vec<String> = locks
                            .iter()
                            .take(3)
                            .map(|l| format!("{} ({})", l.name, l.pid))
                            .collect();
                        format!("Locked by: {}", summary.join(", "))
                    };
                    app.show_toast(msg, !locks.is_empty(), cx);
                    return;
                }
                let still_selected = app
                    .selected_idx
                    .and_then(|i| app.results.get(i))
                    .is_some_and(|r| r.entry.full_path == target_path);
                if still_selected {
                    app.preview_locks = Some(locks);
                    app.status_note = "Lock check complete".to_string();
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
