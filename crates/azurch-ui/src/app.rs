use crate::theme::{format_bytes, format_timestamp, AzurchPalette};
use azurch_core::content_search::{search_file_contents, ContentMatch};
use azurch_core::index::ResolvedEntry;
use azurch_core::query::FilterPreset;
use azurch_core::scanner::IndexEvent;
use azurch_core::AzurchEngine;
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
use std::sync::Arc;
use std::time::Duration;

const MAX_DISPLAY_RESULTS: usize = 5000;

pub struct AzurchApp {
    engine: Arc<AzurchEngine>,
    palette: AzurchPalette,
    search_input: Entity<InputState>,
    raw_query: String,
    preset: FilterPreset,
    case_sensitive: bool,
    show_preview: bool,
    results: Vec<ResolvedEntry>,
    total_matched: usize,
    query_elapsed_us: u64,
    content_matches: Vec<ContentMatch>,
    content_elapsed_ms: u64,
    selected_idx: Option<usize>,
    preview_text: Option<String>,
    preview_sha256: Option<String>,
    indexing_active: bool,
    status_note: String,
    list_scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl AzurchApp {
    pub fn new(
        engine: Arc<AzurchEngine>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search files, ext:rs, size:>10mb, dm:today, content:\"TODO\"...")
        });

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    this.raw_query = this.search_input.read(cx).value().to_string();
                    this.run_search(cx);
                }
            },
        );

        // Focus search bar immediately on launch
        search_input.update(cx, |state, cx| {
            state.focus(window, cx);
        });

        let mut app = Self {
            engine,
            palette: AzurchPalette::default(),
            search_input,
            raw_query: String::new(),
            preset: FilterPreset::All,
            case_sensitive: false,
            show_preview: true,
            results: Vec::new(),
            total_matched: 0,
            query_elapsed_us: 0,
            content_matches: Vec::new(),
            content_elapsed_ms: 0,
            selected_idx: None,
            preview_text: None,
            preview_sha256: None,
            indexing_active: true,
            status_note: "Indexing...".to_string(),
            list_scroll: UniformListScrollHandle::new(),
            _subscriptions: vec![sub],
        };

        app.run_search(cx);
        app.spawn_event_poller(cx);
        app
    }

    fn spawn_event_poller(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(120))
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

    fn run_search(&mut self, cx: &mut Context<Self>) {
        let resp = self.engine.search(
            &self.raw_query,
            self.preset,
            self.case_sensitive,
            MAX_DISPLAY_RESULTS,
        );
        self.total_matched = resp.total_matched;
        self.query_elapsed_us = resp.elapsed_us;
        self.results = self.engine.resolve_hits(&resp);

        if let Some(ref cq) = resp.content_query {
            let candidates: Vec<_> = self
                .results
                .iter()
                .filter(|r| !r.is_dir)
                .take(1500)
                .map(|r| (r.id, r.full_path.clone(), r.size))
                .collect();
            let cres = search_file_contents(&candidates, cq, 200, 5);
            self.content_matches = cres.matches;
            self.content_elapsed_ms = cres.elapsed_ms;
        } else {
            self.content_matches.clear();
            self.content_elapsed_ms = 0;
        }

        if self.results.is_empty() {
            self.selected_idx = None;
            self.preview_text = None;
            self.preview_sha256 = None;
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
        self.list_scroll.scroll_to_item(idx, ScrollStrategy::Top);

        if self.show_preview {
            let entry = &self.results[idx];
            if entry.is_dir {
                self.preview_text = Some("Directory — press Enter to open in Explorer / File Manager.".into());
            } else {
                self.preview_text = read_text_preview(&entry.full_path);
            }
        }
        cx.notify();
    }

    fn compute_selected_sha256(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_idx else {
            return;
        };
        let Some(entry) = self.results.get(idx) else {
            return;
        };
        if entry.is_dir {
            return;
        }
        if let Ok(mut f) = File::open(&entry.full_path) {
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

    fn open_selected(&self) {
        if let Some(idx) = self.selected_idx {
            if let Some(entry) = self.results.get(idx) {
                let _ = azurch_win32::open_file(&entry.full_path);
            }
        }
    }

    fn open_selected_folder(&self) {
        if let Some(idx) = self.selected_idx {
            if let Some(entry) = self.results.get(idx) {
                let _ = azurch_win32::open_containing_folder(&entry.full_path);
            }
        }
    }

    fn copy_selected_path(&self, cx: &mut Context<Self>) {
        if let Some(idx) = self.selected_idx {
            if let Some(entry) = self.results.get(idx) {
                cx.write_to_clipboard(ClipboardItem::new_string(entry.full_path.clone()));
            }
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "down" => {
                if !self.results.is_empty() {
                    let next = self
                        .selected_idx
                        .map(|i| (i + 1).min(self.results.len() - 1))
                        .unwrap_or(0);
                    self.select_index(next, cx);
                }
            }
            "up" => {
                if !self.results.is_empty() {
                    let prev = self
                        .selected_idx
                        .map(|i| i.saturating_sub(1))
                        .unwrap_or(0);
                    self.select_index(prev, cx);
                }
            }
            "enter" => {
                if event.keystroke.modifiers.control {
                    self.open_selected_folder();
                } else {
                    self.open_selected();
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
            "png" | "jpg" | "jpeg" | "svg" | "webp" | "mp4" => ("MED", self.palette.violet),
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
            .py_2p5()
            .items_center()
            .justify_between()
            .bg(p.bg_panel)
            .border_b_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .gap_2p5()
                    .items_center()
                    .child(
                        div()
                            .w(px(10.0))
                            .h(px(10.0))
                            .rounded_full()
                            .bg(p.azure),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.text_primary)
                            .child("AZURCH"),
                    )
                    .child(
                        div()
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(p.azure_soft)
                            .text_xs()
                            .text_color(p.azure)
                            .child("AZURE SEARCH"),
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
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("case-toggle")
                            .xsmall()
                            .when(self.case_sensitive, |b| b.primary())
                            .when(!self.case_sensitive, |b| b.ghost())
                            .label("Aa")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.case_sensitive = !this.case_sensitive;
                                this.run_search(cx);
                            })),
                    )
                    .child(
                        Button::new("preview-toggle")
                            .xsmall()
                            .when(self.show_preview, |b| b.primary())
                            .when(!self.show_preview, |b| b.ghost())
                            .label("Preview")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_preview = !this.show_preview;
                                if this.show_preview {
                                    if let Some(i) = this.selected_idx {
                                        this.select_index(i, cx);
                                    }
                                }
                                cx.notify();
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
            .py_3()
            .gap_2p5()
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
            .child(
                h_flex()
                    .gap_1p5()
                    .items_center()
                    .children(presets.into_iter().enumerate().map(|(ix, (preset, label))| {
                        let active = self.preset == preset;
                        Button::new(("preset", ix))
                            .xsmall()
                            .when(active, |b| b.primary())
                            .when(!active, |b| b.ghost())
                            .label(label)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.preset = preset;
                                this.run_search(cx);
                            }))
                    })),
            )
    }

    fn render_results_table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let row_count = self.results.len();

        v_flex()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .child(
                // Table header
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
                    .child(div().w(px(46.0)).child("TYPE"))
                    .child(div().w(px(260.0)).child("NAME"))
                    .child(div().flex_1().child("PATH"))
                    .child(div().w(px(90.0)).text_right().child("SIZE"))
                    .child(div().w(px(130.0)).text_right().child("MODIFIED")),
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
                    cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                        let p = this.palette;
                        let mut items = Vec::with_capacity(range.len());
                        for ix in range {
                            let entry = &this.results[ix];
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
                                    .h(px(30.0))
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
                                        div()
                                            .w(px(46.0))
                                            .child(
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
                                    .child(
                                        div()
                                            .w(px(260.0))
                                            .pr_2()
                                            .truncate()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.text_primary)
                                            .child(entry.name.clone()),
                                    )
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

    fn render_preview_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected_idx.and_then(|i| self.results.get(i));

        v_flex()
            .w(px(380.0))
            .h_full()
            .bg(p.bg_panel)
            .border_l_1()
            .border_color(p.border)
            .p_3()
            .gap_3()
            .overflow_hidden()
            .when_some(selected, |el, entry| {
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
                    h_flex()
                        .gap_1p5()
                        .flex_wrap()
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
                                .on_click(cx.listener(|this, _, _, _| this.open_selected_folder())),
                        )
                        .child(
                            Button::new("act-copy")
                                .xsmall()
                                .ghost()
                                .label("Copy Path")
                                .on_click(cx.listener(|this, _, _, cx| this.copy_selected_path(cx))),
                        )
                        .child(
                            Button::new("act-hash")
                                .xsmall()
                                .ghost()
                                .label("SHA-256")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.compute_selected_sha256(cx);
                                })),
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
                        .child(meta_row(
                            "FRN / ID",
                            &format!("0x{:X}", entry.frn),
                            p,
                        ))
                        .when_some(self.preview_sha256.as_ref(), |el, hash| {
                            el.child(meta_row("SHA-256", &hash[..24], p))
                        }),
                )
                .when(!self.content_matches.is_empty(), |el| {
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
                                    .child(format!(
                                        "CONTENT MATCHES ({} in {}ms)",
                                        self.content_matches.len(),
                                        self.content_elapsed_ms
                                    )),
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
                .child(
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
                        ),
                )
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
            .child(div().child("↑↓ Navigate · Enter Open · Ctrl+Enter Folder · Alt+Space Summon"))
    }
}

impl Render for AzurchApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        v_flex()
            .size_full()
            .bg(p.bg_canvas)
            .text_color(p.text_primary)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_header(cx))
            .child(self.render_search_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_results_table(cx))
                    .when(self.show_preview, |el| el.child(self.render_preview_pane(cx))),
            )
            .child(self.render_footer())
    }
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
        return None; // binary
    }
    let text = String::from_utf8_lossy(&buf);
    let lines: Vec<&str> = text.lines().take(60).collect();
    Some(lines.join("\n"))
}
