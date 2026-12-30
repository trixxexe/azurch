use crate::app::AzurchApp;
use crate::state::is_image_ext;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

const GRID_COLS: usize = 4;

impl AzurchApp {
    /// Virtualized media grid using `uniform_list` so only visible thumbnail rows
    /// are mounted and decoded lazily by GPUI's background image loader.
    pub(crate) fn render_media_grid(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let media_indices: Vec<usize> = self
            .results
            .iter()
            .enumerate()
            .filter_map(|(ix, r)| (!r.entry.is_dir && is_image_ext(&r.entry.extension)).then_some(ix))
            .collect();

        if media_indices.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(p.text_muted)
                .child("No image files in results")
                .into_any_element();
        }

        let row_count = media_indices.len().div_ceil(GRID_COLS);
        div()
            .flex_1()
            .h_full()
            .p_3()
            .overflow_hidden()
            .bg(p.bg_base)
            .child(
                uniform_list(
                    "azurch-media-grid",
                    row_count,
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, cx| {
                        let p = this.palette;
                        let mut rows = Vec::with_capacity(range.len());
                        for row_ix in range {
                            let start = row_ix * GRID_COLS;
                            let end = (start + GRID_COLS).min(media_indices.len());
                            let mut row_el = h_flex()
                                .id(("grid-row", row_ix))
                                .w_full()
                                .pb_3()
                                .gap_3();

                            for &orig_ix in &media_indices[start..end] {
                                let row = &this.results[orig_ix];
                                let selected = this.selected_idx == Some(orig_ix)
                                    || this.selected_set.contains(&orig_ix);
                                row_el = row_el.child(
                                    v_flex()
                                        .id(("grid-item", orig_ix))
                                        .flex_1()
                                        .p_2()
                                        .gap_2()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .when(selected, |el| el.bg(p.bg_elevated))
                                        .when(!selected, |el| el.hover(|s| s.bg(p.bg_elevated)))
                                        .border_1()
                                        .border_color(if selected {
                                            p.accent
                                        } else {
                                            p.border_subtle
                                        })
                                        .on_click(cx.listener(
                                            move |this, ev: &ClickEvent, _, cx| {
                                                let mods = ev.modifiers();
                                                this.select_with_modifiers(
                                                    orig_ix,
                                                    mods.control,
                                                    mods.shift,
                                                    cx,
                                                );
                                                if ev.click_count() >= 2 {
                                                    this.open_selected();
                                                }
                                            },
                                        ))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                                if !this.selected_set.contains(&orig_ix) {
                                                    this.select_index(orig_ix, cx);
                                                }
                                                if let Some(row) = this.results.get(orig_ix) {
                                                    this.context_menu =
                                                        Some(crate::state::ContextMenuState {
                                                            x: f32::from(ev.position.x),
                                                            y: f32::from(ev.position.y),
                                                            path: row.entry.full_path.clone(),
                                                            name: row.entry.name.clone(),
                                                            parent_path: row
                                                                .entry
                                                                .parent_path
                                                                .clone(),
                                                            is_dir: row.entry.is_dir,
                                                            from_fm: false,
                                                        });
                                                    this.ctx_menu_anim.animate_to(1.0);
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(104.0))
                                                .bg(p.bg_surface)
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
                                                .whitespace_nowrap()
                                                .text_color(if selected {
                                                    p.text_primary
                                                } else {
                                                    p.text_secondary
                                                })
                                                .truncate()
                                                .child(row.entry.name.clone()),
                                        ),
                                );
                            }

                            for pad in (end - start)..GRID_COLS {
                                row_el = row_el
                                    .child(div().id(("grid-pad", row_ix * GRID_COLS + pad)).flex_1());
                            }
                            rows.push(row_el);
                        }
                        rows
                    }),
                )
                .flex_1()
                .h_full(),
            )
            .into_any_element()
    }
}
