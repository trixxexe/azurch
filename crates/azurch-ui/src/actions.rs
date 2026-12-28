use crate::app::AzurchApp;
use crate::state::{Page, ResultRow};
use azurch_core::content_search::search_file_contents;
use azurch_core::index::FileId;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use gpui_kit::Context;
use std::collections::HashMap;
use std::sync::Arc;

impl AzurchApp {
    pub(crate) fn effective_query_and_sort(
        &self,
    ) -> (String, FilterPreset, SortColumn, SortDirection, Vec<String>) {
        let mut q = match self.page {
            Page::LargestFiles => "file: size:>1mb".to_string(),
            Page::RecentToday => "dm:today".to_string(),
            _ => self.raw_query.clone(),
        };

        if self.page == Page::Search
            && let Some(ref scope) = self.folder_scope
        {
            q = format!("path:\"{scope}\" {q}");
        }

        let exclusions = if self.settings.exclude_noisy {
            self.settings.exclude_patterns.clone()
        } else {
            Vec::new()
        };

        match self.page {
            Page::LargestFiles => (
                q,
                FilterPreset::Files,
                SortColumn::Size,
                SortDirection::Desc,
                exclusions,
            ),
            Page::RecentToday => (
                q,
                FilterPreset::All,
                SortColumn::Modified,
                SortDirection::Desc,
                exclusions,
            ),
            _ => (q, self.preset, self.sort_col, self.sort_dir, exclusions),
        }
    }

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

        let (q_str, preset, sort_col, sort_dir, exclusions) = self.effective_query_and_sort();
        let resp = self.engine.search_with_exclusions(
            &q_str,
            preset,
            self.settings.case_sensitive,
            self.settings.max_results,
            sort_col,
            sort_dir,
            exclusions,
        );
        self.total_matched = resp.total_matched;
        self.query_elapsed_us = resp.elapsed_us;

        let guard = self.engine.index.read();
        let mut scored_rows: Vec<(i32, ResultRow)> = resp
            .hits
            .iter()
            .filter_map(|hit| {
                guard.resolve(hit.id).map(|entry| {
                    let boost = if sort_col == SortColumn::Relevance {
                        let f = self
                            .settings
                            .frecency
                            .get(&entry.full_path)
                            .copied()
                            .unwrap_or(0);
                        (f.min(6) * 25) as i32
                    } else {
                        0
                    };
                    (
                        hit.score + boost,
                        ResultRow {
                            entry,
                            match_ranges: hit.match_ranges.clone(),
                        },
                    )
                })
            })
            .collect();
        drop(guard);

        if sort_col == SortColumn::Relevance && !self.settings.frecency.is_empty() {
            scored_rows.sort_by_key(|a| std::cmp::Reverse(a.0));
        }
        self.results = scored_rows.into_iter().map(|(_, r)| r).collect();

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
                let updates = cx
                    .background_executor()
                    .spawn(async move { eng.hydrate_entries(&unhydrated) })
                    .await;
                if !updates.is_empty() {
                    let _ = this.update(cx, |app, cx| {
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
            self.preview_gen = self.preview_gen.wrapping_add(1);
            self.hash_gen
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.locks_gen = self.locks_gen.wrapping_add(1);
        } else if let Some(prev_path) = prev_selected_path {
            if let Some(found_ix) = self
                .results
                .iter()
                .position(|r| r.entry.full_path == prev_path)
            {
                self.selected_idx = Some(found_ix);
            } else {
                self.select_index(0, cx);
            }
        } else {
            self.select_index(0, cx);
        }
        cx.notify();
    }
}
