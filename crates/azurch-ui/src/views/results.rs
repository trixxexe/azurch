use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::icon_for_entry;
use crate::theme::{format_bytes, format_timestamp, middle_truncate_path, MONO_FONT};
use crate::widgets::highlighted_name;
use azurch_core::query::{SortColumn, SortDirection};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    fn sort_header(
        &self,
        id: &'static str,
        col: SortColumn,
        label: &'static str,
        width: f32,
        align_right: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let active = self.sort_col == col;
        let mut el = h_flex()
            .id(id)
            .w(px(width))
            .gap_1()
            .items_center()
            .whitespace_nowrap()
            .cursor_pointer()
            .text_color(if active {
                p.text_primary
            } else {
                p.text_muted
            })
            .hover(|s| s.text_color(p.text_secondary))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_sort(col, cx);
            }));

        if align_right {
            el = el.justify_end();
        }
        el = el.child(label);
        if active {
            let icon_name = match self.sort_dir {
                SortDirection::Asc => "chevron-up",
                SortDirection::Desc => "chevron-down",
            };
            el = el.child(d2_icon(icon_name, 12.0, p.text_secondary));
        }
        el
    }

    pub(crate) fn render_results_table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let row_count = self.results.len();
        let row_h = self.settings.density.row_height_px();

        v_flex()
            .flex_1()
            .h_full()
            .overflow_hidden()
            .bg(p.bg_base)
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.0))
                    .px_3()
                    .items_center()
                    .whitespace_nowrap()
                    .bg(p.bg_surface)
                    .border_b_1()
                    .border_color(p.border_subtle)
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.text_muted)
                    .child(div().w(px(32.0)))
                    .child(self.sort_header("col-name", SortColumn::Name, "Name", 256.0, false, cx))
                    .child(div().flex_1().child("Path"))
                    .child(self.sort_header("col-size", SortColumn::Size, "Size", 88.0, true, cx))
                    .child(
                        self.sort_header(
                            "col-mod",
                            SortColumn::Modified,
                            "Modified",
                            136.0,
                            true,
                            cx,
                        ),
                    ),
            )
            .child(if row_count == 0 {
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(p.text_muted)
                    .child("No matches")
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
                            let selected = this.selected_idx == Some(ix)
                                || this.selected_set.contains(&ix);
                            let icon_name = icon_for_entry(entry);
                            let size_str = if entry.is_dir {
                                "—".to_string()
                            } else {
                                format_bytes(entry.size)
                            };
                            let mtime_str = format_timestamp(entry.modified_secs);
                            let parent_display = middle_truncate_path(&entry.parent_path, 52);

                            items.push(
                                h_flex()
                                    .id(("row", ix))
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
                                        this.select_with_modifiers(
                                            ix,
                                            mods.control,
                                            mods.shift,
                                            cx,
                                        );
                                        if ev.click_count() >= 2 {
                                            this.open_selected();
                                        }
                                    }))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                            if !this.selected_set.contains(&ix) {
                                                this.select_index(ix, cx);
                                            }
                                            if let Some(row) = this.results.get(ix) {
                                                this.context_menu =
                                                    Some(crate::state::ContextMenuState {
                                                        x: f32::from(ev.position.x),
                                                        y: f32::from(ev.position.y),
                                                        path: row.entry.full_path.clone(),
                                                        name: row.entry.name.clone(),
                                                        parent_path: row.entry.parent_path.clone(),
                                                        is_dir: row.entry.is_dir,
                                                        from_fm: false,
                                                    });
                                                cx.notify();
                                            }
                                        }),
                                    )
                                    .child(
                                        div()
                                            .w(px(32.0))
                                            .flex()
                                            .items_center()
                                            .child(d2_icon(
                                                icon_name,
                                                14.0,
                                                if selected {
                                                    p.text_primary
                                                } else {
                                                    p.text_secondary
                                                },
                                            )),
                                    )
                                    .child(highlighted_name(&entry.name, &row.match_ranges, p))
                                    .child(
                                        div()
                                            .flex_1()
                                            .pr_2()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .font_family(MONO_FONT)
                                            .text_color(p.text_secondary)
                                            .child(parent_display),
                                    )
                                    .child(
                                        div()
                                            .w(px(88.0))
                                            .font_family(MONO_FONT)
                                            .text_right()
                                            .text_color(p.text_secondary)
                                            .child(size_str),
                                    )
                                    .child(
                                        div()
                                            .w(px(136.0))
                                            .font_family(MONO_FONT)
                                            .text_right()
                                            .text_color(p.text_secondary)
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

    pub(crate) fn render_splitter(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        div()
            .id("preview-splitter")
            .w(px(4.0))
            .h_full()
            .flex()
            .justify_center()
            .cursor_col_resize()
            .child(div().w(px(1.0)).h_full().bg(if self.dragging_splitter {
                p.accent
            } else {
                p.border_subtle
            }))
            .hover(|s| s.bg(p.bg_elevated))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    if ev.click_count >= 2 {
                        this.settings.preview_width = 360.0;
                        this.preview_anim.animate_to(360.0);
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
}
