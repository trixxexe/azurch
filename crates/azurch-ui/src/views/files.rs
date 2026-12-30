use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::{icon_for_name_ext, FileOpModalKind};
use crate::theme::{category_icon_color, format_bytes, format_timestamp, MONO_FONT};
use crate::widgets::{icon_btn, toolbar_btn};
use azurch_core::query::{SortColumn, SortDirection};
use gpui_kit::component::{h_flex, input::Input, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_files_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let active_dir = self.fm_panes[self.fm_active_pane].current_dir.clone();
        let show_hidden = self.fm_panes[self.fm_active_pane].show_hidden;
        let has_clip = self.fm_clipboard.is_some();

        v_flex()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(p.bg_base)
            // Top action toolbar
            .child(
                h_flex()
                    .w_full()
                    .h(px(40.0))
                    .px_3()
                    .gap_1()
                    .items_center()
                    .justify_between()
                    .bg(p.bg_surface)
                    .border_b_1()
                    .border_color(p.border_subtle)
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(icon_btn("fm-back", "arrow-left", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_go_back(cx)),
                            ))
                            .child(icon_btn("fm-fwd", "arrow-right", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_go_forward(cx)),
                            ))
                            .child(icon_btn("fm-up", "chevron-up", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_go_up(cx)),
                            ))
                            .child(icon_btn("fm-refresh", "refresh-cw", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_refresh_all(cx)),
                            ))
                            .child(div().w(px(1.0)).h(px(16.0)).mx_1().bg(p.border_subtle))
                            .child(
                                toolbar_btn("fm-newdir", "plus", "Folder", false, false, p)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.fm_open_modal(FileOpModalKind::NewFolder, window, cx);
                                    })),
                            )
                            .child(
                                toolbar_btn("fm-newfile", "file-text", "File", false, false, p)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.fm_open_modal(FileOpModalKind::NewFile, window, cx);
                                    })),
                            )
                            .child(
                                toolbar_btn("fm-rename", "pencil", "Rename", false, false, p)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.fm_open_rename_selected(window, cx);
                                    })),
                            )
                            .child(div().w(px(1.0)).h(px(16.0)).mx_1().bg(p.border_subtle))
                            .child(icon_btn("fm-copy", "copy", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_copy_selected(cx)),
                            ))
                            .child(
                                icon_btn("fm-cut", "scissors", false, p).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm_cut_selected(cx);
                                    },
                                )),
                            )
                            .child(
                                toolbar_btn("fm-paste", "clipboard", "Paste", has_clip, has_clip, p)
                                    .on_click(cx.listener(|this, _, _, cx| this.fm_paste(cx))),
                            )
                            .child(icon_btn("fm-trash", "trash", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.fm_trash_selected(cx)),
                            )),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .items_center()
                            .child(
                                toolbar_btn("fm-sizes", "hard-drive", "Sizes", false, false, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fm_calc_folder_sizes(cx);
                                    })),
                            )
                            .child(
                                toolbar_btn(
                                    "fm-hidden",
                                    if show_hidden { "eye" } else { "eye-off" },
                                    "Hidden",
                                    show_hidden,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.fm_toggle_hidden(cx);
                                })),
                            )
                            .child(
                                toolbar_btn(
                                    "fm-split",
                                    "columns",
                                    "Split",
                                    self.fm_dual_pane,
                                    false,
                                    p,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.fm_dual_pane = !this.fm_dual_pane;
                                    if this.fm_dual_pane {
                                        let dir1 = this.fm_panes[1].current_dir.clone();
                                        this.fm_navigate(1, dir1, false, cx);
                                    } else {
                                        this.fm_active_pane = 0;
                                    }
                                    cx.notify();
                                })),
                            ),
                    ),
            )
            // Segment-clickable & editable breadcrumb path bar
            .child(
                h_flex()
                    .w_full()
                    .h(px(32.0))
                    .px_3()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .bg(p.bg_base)
                    .border_b_1()
                    .border_color(p.border_subtle)
                    .child(if self.fm_editing_path {
                        h_flex()
                            .flex_1()
                            .gap_1()
                            .items_center()
                            .child(div().flex_1().child(Input::new(&self.fm_path_input)))
                            .child(
                                icon_btn("fm-path-cancel", "x", false, p).on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm_editing_path = false;
                                        cx.notify();
                                    },
                                )),
                            )
                            .into_any_element()
                    } else {
                        let sep = if active_dir.contains('\\') { '\\' } else { '/' };
                        let mut accum = String::new();
                        let segs: Vec<(String, String)> = active_dir
                            .split(sep)
                            .filter(|s| !s.is_empty())
                            .map(|seg| {
                                if accum.is_empty() {
                                    accum.push_str(seg);
                                    if seg.ends_with(':') {
                                        accum.push(sep);
                                    }
                                } else {
                                    if !accum.ends_with(sep) {
                                        accum.push(sep);
                                    }
                                    accum.push_str(seg);
                                }
                                (seg.to_string(), accum.clone())
                            })
                            .collect();
                        h_flex()
                            .flex_1()
                            .gap_1()
                            .items_center()
                            .overflow_hidden()
                            .child(d2_icon("folder-open", 14.0, p.accent))
                            .children(segs.into_iter().enumerate().map(|(ix, (label, target))| {
                                h_flex()
                                    .gap_1()
                                    .items_center()
                                    .when(ix > 0, |el| {
                                        el.child(div().text_xs().text_color(p.text_muted).child("›"))
                                    })
                                    .child(
                                        div()
                                            .id(("fm-crumb", ix))
                                            .px_1()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(p.text_primary)
                                            .hover(|s| s.bg(p.bg_elevated))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm_navigate(
                                                    this.fm_active_pane,
                                                    target.clone(),
                                                    true,
                                                    cx,
                                                );
                                            }))
                                            .child(label),
                                    )
                            }))
                            .child(
                                icon_btn("fm-edit-path", "pencil", false, p).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.fm_start_edit_path(window, cx);
                                    }),
                                ),
                            )
                            .into_any_element()
                    })
                    .when_some(self.fm_clipboard.as_ref(), |el, clip| {
                        let tag = if clip.is_cut { "Move" } else { "Copy" };
                        let label = if clip.paths.len() == 1 {
                            std::path::Path::new(&clip.paths[0])
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| clip.paths[0].clone())
                        } else {
                            format!("{} items", clip.paths.len())
                        };
                        el.child(
                            div()
                                .px_2()
                                .h(px(20.0))
                                .flex()
                                .items_center()
                                .rounded_sm()
                                .bg(p.bg_elevated)
                                .border_1()
                                .border_color(p.accent)
                                .font_family(MONO_FONT)
                                .text_xs()
                                .text_color(p.text_primary)
                                .child(format!("{tag}: {label}")),
                        )
                    }),
            )
            // Drive quick-switcher strip with Argus-style disk usage bars
            .when(!self.drive_stats.is_empty(), |el| {
                el.child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_2()
                        .items_center()
                        .bg(p.bg_surface)
                        .border_b_1()
                        .border_color(p.border_subtle)
                        .children(self.drive_stats.iter().enumerate().map(|(ix, d)| {
                            let root = d.root.clone();
                            let root_cmp = d.root.to_ascii_lowercase();
                            let is_active =
                                active_dir.to_ascii_lowercase().starts_with(&root_cmp);
                            let used_pct = if d.total_bytes > 0 {
                                ((d.total_bytes.saturating_sub(d.free_bytes)) as f32
                                    / d.total_bytes as f32)
                                    .clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let free_label = format_bytes(d.free_bytes);
                            v_flex()
                                .id(("fm-drive", ix))
                                .w(px(148.0))
                                .p_2()
                                .gap_1()
                                .rounded_sm()
                                .cursor_pointer()
                                .bg(if is_active {
                                    p.bg_elevated
                                } else {
                                    p.bg_base
                                })
                                .border_1()
                                .border_color(if is_active {
                                    p.accent
                                } else {
                                    p.border_subtle
                                })
                                .hover(|s| s.bg(p.bg_elevated))
                                .on_drop(cx.listener({
                                    let drop_root = d.root.clone();
                                    move |this, path: &String, _, cx| {
                                        this.fm_move_to_dir(path.clone(), drop_root.clone(), cx);
                                    }
                                }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm_navigate(this.fm_active_pane, root.clone(), true, cx);
                                }))
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .text_xs()
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .items_center()
                                                .child(d2_icon(
                                                    "hard-drive",
                                                    12.0,
                                                    if is_active {
                                                        p.accent
                                                    } else {
                                                        p.text_secondary
                                                    },
                                                ))
                                                .child(
                                                    div()
                                                        .font_family(MONO_FONT)
                                                        .font_weight(FontWeight::MEDIUM)
                                                        .text_color(p.text_primary)
                                                        .child(d.root.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_color(p.text_muted)
                                                .child(format!("{free_label} free")),
                                        ),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(3.0))
                                        .rounded_sm()
                                        .bg(p.border_subtle)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .w(relative(used_pct))
                                                .h_full()
                                                .bg(p.accent),
                                        ),
                                )
                        })),
                )
            })
            // Single or Dual pane body
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .gap_1()
                    .p_1()
                    .child(self.render_fm_pane(0, cx))
                    .when(self.fm_dual_pane, |el| {
                        el.child(self.render_fm_pane(1, cx))
                    }),
            )
    }

    fn render_fm_pane(&self, pane_idx: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let pane = &self.fm_panes[pane_idx];
        let is_focused = self.fm_active_pane == pane_idx;
        let row_h = self.settings.density.row_height_px();
        let count = pane.entries.len();

        v_flex()
            .id(("fm-pane", pane_idx))
            .flex_1()
            .h_full()
            .overflow_hidden()
            .rounded_sm()
            .bg(p.bg_surface)
            .border_1()
            .border_color(if is_focused && self.fm_dual_pane {
                p.accent
            } else {
                p.border_subtle
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm_active_pane = pane_idx;
                cx.notify();
            }))
            .on_drop(cx.listener(move |this, path: &String, _, cx| {
                let dst = this.fm_panes[pane_idx].current_dir.clone();
                this.fm_move_to_dir(path.clone(), dst, cx);
            }))
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.0))
                    .px_3()
                    .items_center()
                    .border_b_1()
                    .border_color(p.border_subtle)
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(div().w(px(24.0)))
                    .child(self.fm_sort_hdr(pane_idx, SortColumn::Name, "Name", None, cx))
                    .child(self.fm_sort_hdr(pane_idx, SortColumn::Size, "Size", Some(84.0), cx))
                    .child(self.fm_sort_hdr(
                        pane_idx,
                        SortColumn::Modified,
                        "Modified",
                        Some(128.0),
                        cx,
                    )),
            )
            .child(if let Some(ref err) = pane.error {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p_4()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(err.clone())
                    .into_any_element()
            } else if count == 0 {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child("Empty folder")
                    .into_any_element()
            } else {
                uniform_list(
                    ("fm-list", pane_idx),
                    count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                        let p = this.palette;
                        let pane = &this.fm_panes[pane_idx];
                        let mut out = Vec::with_capacity(range.len());
                        for ix in range {
                            let e = &pane.entries[ix];
                            let selected = pane.selected_idx == Some(ix)
                                || pane.selected_set.contains(&ix);
                            let icon_name = icon_for_name_ext(e.is_dir, &e.extension);
                            let size_str = if e.is_dir && e.size == 0 {
                                "—".to_string()
                            } else {
                                format_bytes(e.size)
                            };
                            let mtime = format_timestamp(e.modified_secs);

                            out.push(
                                h_flex()
                                    .id(("fm-row", pane_idx * 100_000 + ix))
                                    .w_full()
                                    .h(px(row_h))
                                    .px_3()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .cursor_pointer()
                                    .border_l_2()
                                    .when(selected, |el| {
                                        el.bg(p.bg_elevated).border_color(p.accent)
                                    })
                                    .when(!selected, |el| {
                                        el.border_color(gpui_kit::transparent_black())
                                            .hover(|s| s.bg(p.bg_elevated))
                                    })
                                    .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                        let mods = ev.modifiers();
                                        this.fm_select_with_modifiers(
                                            pane_idx,
                                            ix,
                                            mods.control,
                                            mods.shift,
                                            cx,
                                        );
                                        if ev.click_count() >= 2 {
                                            this.fm_open_entry(pane_idx, ix, cx);
                                        }
                                    }))
                                    .on_drag(e.full_path.clone(), |path, _, _, cx| {
                                        let label = std::path::Path::new(path)
                                            .file_name()
                                            .map(|n| n.to_string_lossy().into_owned())
                                            .unwrap_or_else(|| path.clone());
                                        cx.new(|_| DragLabelView(label))
                                    })
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            this.fm_active_pane = pane_idx;
                                            if !this.fm_panes[pane_idx].selected_set.contains(&ix) {
                                                this.fm_select(pane_idx, ix, cx);
                                            }
                                            if let Some(entry) =
                                                this.fm_panes[pane_idx].entries.get(ix)
                                            {
                                                this.context_menu =
                                                    Some(crate::state::ContextMenuState {
                                                        x: f32::from(ev.position.x),
                                                        y: f32::from(ev.position.y),
                                                        path: entry.full_path.clone(),
                                                        name: entry.name.clone(),
                                                        parent_path: entry.parent_path.clone(),
                                                        is_dir: entry.is_dir,
                                                        from_fm: true,
                                                    });
                                                this.ctx_menu_anim.animate_to(1.0);
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(
                                        div().w(px(24.0)).flex().items_center().child(d2_icon(
                                            icon_name,
                                            14.0,
                                            category_icon_color(icon_name, selected, p),
                                        )),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .pr_2()
                                            .truncate()
                                            .text_color(if e.is_hidden {
                                                p.text_muted
                                            } else {
                                                p.text_primary
                                            })
                                            .child(e.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .w(px(84.0))
                                            .font_family(MONO_FONT)
                                            .text_right()
                                            .text_color(p.text_secondary)
                                            .child(size_str),
                                    )
                                    .child(
                                        div()
                                            .w(px(128.0))
                                            .font_family(MONO_FONT)
                                            .text_right()
                                            .text_color(p.text_secondary)
                                            .child(mtime),
                                    ),
                            );
                        }
                        out
                    }),
                )
                .track_scroll(&pane.scroll)
                .flex_1()
                .h_full()
                .into_any_element()
            })
    }

    fn fm_sort_hdr(
        &self,
        pane_idx: usize,
        col: SortColumn,
        label: &'static str,
        width: Option<f32>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let pane = &self.fm_panes[pane_idx];
        let active = pane.sort_col == col;
        let mut el = h_flex()
            .id(("fm-hdr", pane_idx * 10 + col as usize))
            .gap_1()
            .items_center()
            .cursor_pointer()
            .text_color(if active {
                p.text_primary
            } else {
                p.text_muted
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm_toggle_sort(pane_idx, col, cx);
            }));

        if let Some(w) = width {
            el = el.w(px(w)).justify_end();
        } else {
            el = el.flex_1();
        }
        el = el.child(label);
        if active {
            let icon = match pane.sort_dir {
                SortDirection::Asc => "chevron-up",
                SortDirection::Desc => "chevron-down",
            };
            el = el.child(d2_icon(icon, 12.0, p.text_secondary));
        }
        el
    }

    pub(crate) fn render_fm_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        if let Some(FileOpModalKind::BulkRename { ref targets }) = self.fm_modal {
            let find = self.bulk_find_input.read(cx).value().to_string();
            let replace = self.bulk_replace_input.read(cx).value().to_string();
            let prefix = self.bulk_prefix_input.read(cx).value().to_string();
            let suffix = self.bulk_suffix_input.read(cx).value().to_string();
            let seq = self.bulk_sequential;
            let count = targets.len();
            let previews: Vec<(String, String)> = targets
                .iter()
                .take(8)
                .enumerate()
                .map(|(i, (_, orig))| {
                    let next = crate::state::apply_bulk_rename_rule(
                        orig,
                        &find,
                        &replace,
                        &prefix,
                        &suffix,
                        seq.then_some(i + 1),
                    );
                    (orig.clone(), next)
                })
                .collect();

            return div()
                .id("fm-bulk-backdrop")
                .absolute()
                .inset_0()
                .bg(p.backdrop)
                .flex()
                .items_center()
                .justify_center()
                .on_click(cx.listener(|this, _, _, cx| this.fm_close_modal(cx)))
                .child(
                    v_flex()
                        .id("fm-bulk-card")
                        .w(px(520.0))
                        .p_4()
                        .gap_3()
                        .rounded_sm()
                        .bg(p.bg_surface)
                        .border_1()
                        .border_color(p.border_subtle)
                        .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_primary)
                                .child(format!("Bulk Rename ({count} items)")),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(&self.bulk_find_input)))
                                .child(div().flex_1().child(Input::new(&self.bulk_replace_input))),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(div().flex_1().child(Input::new(&self.bulk_prefix_input)))
                                .child(div().flex_1().child(Input::new(&self.bulk_suffix_input))),
                        )
                        .child(
                            toolbar_btn(
                                "bulk-seq-toggle",
                                "hash",
                                if seq {
                                    "Numbering: On (_01, _02...)"
                                } else {
                                    "Numbering: Off"
                                },
                                seq,
                                false,
                                p,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.bulk_sequential = !this.bulk_sequential;
                                cx.notify();
                            })),
                        )
                        .child(
                            v_flex()
                                .p_2()
                                .gap_1()
                                .rounded_sm()
                                .bg(p.bg_base)
                                .border_1()
                                .border_color(p.border_subtle)
                                .font_family(MONO_FONT)
                                .text_xs()
                                .children(previews.into_iter().map(|(before, after)| {
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .text_color(p.text_muted)
                                                .child(before),
                                        )
                                        .child(div().text_color(p.text_muted).child("→"))
                                        .child(
                                            div()
                                                .flex_1()
                                                .truncate()
                                                .text_color(p.text_primary)
                                                .child(after),
                                        )
                                })),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .justify_end()
                                .child(
                                    toolbar_btn("fm-bulk-cancel", "x", "Cancel", false, false, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fm_close_modal(cx);
                                        })),
                                )
                                .child(
                                    toolbar_btn("fm-bulk-ok", "pencil", "Rename All", true, true, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.fm_submit_modal(cx);
                                        })),
                                ),
                        ),
                )
                .into_any_element();
        }

        let title = match self.fm_modal.as_ref() {
            Some(FileOpModalKind::NewFolder) => "New Folder",
            Some(FileOpModalKind::NewFile) => "New File",
            Some(FileOpModalKind::Rename { .. }) => "Rename",
            _ => "",
        };

        div()
            .id("fm-modal-backdrop")
            .absolute()
            .inset_0()
            .bg(p.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm_close_modal(cx);
            }))
            .child(
                v_flex()
                    .id("fm-modal-card")
                    .w(px(384.0))
                    .p_4()
                    .gap_3()
                    .rounded_sm()
                    .bg(p.bg_surface)
                    .border_1()
                    .border_color(p.border_subtle)
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_primary)
                            .child(title),
                    )
                    .child(Input::new(&self.fm_modal_input))
                    .child(
                        h_flex()
                            .gap_2()
                            .justify_end()
                            .child(
                                toolbar_btn("fm-modal-cancel", "x", "Cancel", false, false, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fm_close_modal(cx);
                                    })),
                            )
                            .child(
                                toolbar_btn("fm-modal-ok", "save", "Confirm", true, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fm_submit_modal(cx);
                                    })),
                            ),
                    ),
            )
            .into_any_element()
    }
}

struct DragLabelView(String);

impl Render for DragLabelView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_2()
            .py_1()
            .rounded_sm()
            .text_xs()
            .child(self.0.clone())
    }
}
