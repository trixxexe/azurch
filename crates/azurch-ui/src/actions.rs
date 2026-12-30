use crate::app::AzurchApp;
use crate::state::{Page, ResultRow};
use azurch_core::content_search::search_file_contents;
use azurch_core::index::FileId;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use gpui_kit::Context;
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::Arc;

impl AzurchApp {
    pub(crate) fn effective_query_and_sort(
        &self,
    ) -> (
        String,
        String,
        Option<String>,
        FilterPreset,
        SortColumn,
        SortDirection,
        Vec<String>,
    ) {
        let mut required_parts: Vec<&str> = Vec::new();
        let raw_q = match self.page {
            Page::LargestFiles => {
                required_parts.push("file:");
                required_parts.push("size:>1mb");
                String::new()
            }
            Page::RecentToday => {
                required_parts.push("dm:today");
                String::new()
            }
            _ => self.raw_query.clone(),
        };

        let scope_prefix = if self.page == Page::Search {
            if let Some(tok) = self.date_filter.query_token() {
                required_parts.push(tok);
            }
            if let Some(tok) = self.size_filter.query_token() {
                required_parts.push(tok);
            }
            self.folder_scope.clone().or_else(|| self.drive_filter.clone())
        } else {
            None
        };

        let exclusions = if self.settings.exclude_noisy {
            self.settings.exclude_patterns.clone()
        } else {
            Vec::new()
        };

        let required_filters = required_parts.join(" ");
        match self.page {
            Page::LargestFiles => (
                raw_q,
                required_filters,
                scope_prefix,
                FilterPreset::Files,
                self.sort_col,
                self.sort_dir,
                exclusions,
            ),
            Page::RecentToday => (
                raw_q,
                required_filters,
                scope_prefix,
                FilterPreset::All,
                self.sort_col,
                self.sort_dir,
                exclusions,
            ),
            _ => (
                raw_q,
                required_filters,
                scope_prefix,
                self.preset,
                self.sort_col,
                self.sort_dir,
                exclusions,
            ),
        }
    }

    /// Runs search, hit resolution, and frecency sorting strictly on the background executor
    /// so the UI thread never blocks on `index.read()` or full-index scans.
    pub(crate) fn run_search(&mut self, reset_selection: bool, cx: &mut Context<Self>) {
        if self.page == Page::Pinned {
            self.load_pinned_results(reset_selection, cx);
            return;
        }

        let prev_selected_path = if !reset_selection {
            self.selected_idx
                .and_then(|i| self.results.get(i))
                .map(|r| r.entry.full_path.clone())
        } else {
            None
        };

        self.search_gen = self.search_gen.wrapping_add(1);
        let request_gen = self.search_gen;
        let (q_str, required_filters, scope_prefix, preset, sort_col, sort_dir, exclusions) =
            self.effective_query_and_sort();
        let case_sensitive = self.settings.case_sensitive;
        let max_results = self.settings.max_results;
        let frecency = if sort_col == SortColumn::Relevance && !self.settings.frecency.is_empty() {
            Some(self.settings.frecency.clone())
        } else {
            None
        };
        let eng = Arc::clone(&self.engine);

        cx.spawn(async move |this, cx| {
            let (resp, resolved) = cx
                .background_executor()
                .spawn(async move {
                    let (resp, mut items) = eng.search_and_resolve_filtered(
                        &q_str,
                        &required_filters,
                        scope_prefix.as_deref(),
                        preset,
                        case_sensitive,
                        max_results,
                        sort_col,
                        sort_dir,
                        exclusions,
                    );
                    if let Some(frec) = frecency {
                        items.sort_by_key(|(score, entry, _)| {
                            let f = frec.get(&entry.full_path).copied().unwrap_or(0);
                            let boost = (f.min(6) * 25) as i32;
                            std::cmp::Reverse(*score + boost)
                        });
                    }
                    (resp, items)
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                if app.search_gen != request_gen || app.page == Page::Pinned {
                    return;
                }

                app.total_matched = resp.total_matched;
                app.query_elapsed_us = resp.elapsed_us;
                app.results = resolved
                    .into_iter()
                    .map(|(_, entry, match_ranges)| ResultRow {
                        entry,
                        match_ranges,
                    })
                    .collect();

                let unhydrated: Vec<_> = app
                    .results
                    .iter()
                    .take(80)
                    .filter(|r| !r.entry.is_dir && r.entry.size == 0 && r.entry.modified_secs == 0)
                    .map(|r| r.entry.id)
                    .collect();
                if !unhydrated.is_empty() {
                    let eng_h = Arc::clone(&app.engine);
                    cx.spawn(async move |this, cx| {
                        let updates = cx
                            .background_executor()
                            .spawn(async move { eng_h.hydrate_entries(&unhydrated) })
                            .await;
                        if !updates.is_empty() {
                            let _ = this.update(cx, |app, cx| {
                                if app.search_gen != request_gen {
                                    return;
                                }
                                let map: HashMap<FileId, (u64, i64)> =
                                    updates.into_iter().map(|(id, s, m)| (id, (s, m))).collect();
                                for row in &mut app.results {
                                    if let Some(&(sz, mt)) = map.get(&row.entry.id) {
                                        row.entry.size = sz;
                                        row.entry.modified_secs = mt;
                                    }
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                }

                app.content_search_gen = app.content_search_gen.wrapping_add(1);
                let c_gen = app.content_search_gen;
                if let Some(cq) = resp.content_query {
                    app.content_searching = true;
                    let candidates: Vec<_> = app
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
                            if app.content_search_gen == c_gen {
                                app.content_matches = cres.matches;
                                app.content_elapsed_ms = cres.elapsed_ms;
                                app.content_searching = false;
                                cx.notify();
                            }
                        });
                    })
                    .detach();
                } else {
                    app.content_matches.clear();
                    app.content_elapsed_ms = 0;
                    app.content_searching = false;
                }

                if app.results.is_empty() {
                    app.selected_idx = None;
                    app.selected_set.clear();
                    app.selection_anchor = None;
                    app.preview_text = None;
                    app.preview_sha256 = None;
                    app.preview_locks = None;
                    app.preview_dir_size = None;
                    app.preview_image_dims = None;
                    app.preview_gen = app.preview_gen.wrapping_add(1);
                    app.hash_gen.fetch_add(1, Ordering::Relaxed);
                    app.locks_gen = app.locks_gen.wrapping_add(1);
                } else if let Some(prev_path) = prev_selected_path {
                    if let Some(found_ix) = app
                        .results
                        .iter()
                        .position(|r| r.entry.full_path == prev_path)
                    {
                        app.selected_idx = Some(found_ix);
                        app.selected_set.clear();
                        app.selected_set.insert(found_ix);
                        app.selection_anchor = Some(found_ix);
                    } else {
                        app.select_index(0, cx);
                    }
                } else {
                    app.select_index(0, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
