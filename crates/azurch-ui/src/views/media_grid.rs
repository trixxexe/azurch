use crate::app::AzurchApp;
use crate::state::{is_image_ext, ResultRow};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

impl AzurchApp {
    pub(crate) fn render_media_grid(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let media_rows: Vec<(usize, &ResultRow)> = self
            .results
            .iter()
            .enumerate()
            .filter(|(_, r)| !r.entry.is_dir && is_image_ext(&r.entry.extension))
            .take(120)
            .collect();

        if media_rows.is_empty() {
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

        div()
            .id("media-grid-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .p_3()
            .child(
                h_flex()
                    .gap_3()
                    .flex_wrap()
                    .children(media_rows.into_iter().map(|(orig_ix, row)| {
                        let selected = self.selected_idx == Some(orig_ix);
                        v_flex()
                            .id(("grid-item", orig_ix))
                            .w(px(160.0))
                            .p_2()
                            .gap_2()
                            .rounded_sm()
                            .cursor_pointer()
                            .when(selected, |el| el.bg(p.bg_elevated))
                            .when(!selected, |el| el.hover(|s| s.bg(p.bg_elevated)))
                            .border_1()
                            .border_color(if selected { p.accent } else { p.border_subtle })
                            .on_click(cx.listener(move |this, ev: &ClickEvent, _, cx| {
                                this.select_index(orig_ix, cx);
                                if ev.click_count() >= 2 {
                                    this.open_selected();
                                }
                            }))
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
                            )
                    })),
            )
            .into_any_element()
    }
}
