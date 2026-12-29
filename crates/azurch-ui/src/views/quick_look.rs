use super::preview::render_preview_body;
use crate::app::AzurchApp;
use crate::state::is_image_ext;
use crate::theme::{format_bytes, middle_truncate_path, MONO_FONT};
use crate::widgets::{icon_btn, toolbar_btn};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_quick_look_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected_idx.and_then(|i| self.results.get(i));

        let alpha = self.quick_look_anim.value.clamp(0.0, 1.0);
        div()
            .id("quick-look-backdrop")
            .absolute()
            .inset_0()
            .opacity(alpha)
            .bg(p.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| {
                this.quick_look_open = false;
                this.quick_look_anim.animate_to(0.0);
                cx.notify();
            }))
            .child(
                v_flex()
                    .id("quick-look-card")
                    .w(px(768.0))
                    .h(px(544.0))
                    .rounded_sm()
                    .bg(p.bg_surface)
                    .border_1()
                    .border_color(p.border_subtle)
                    .overflow_hidden()
                    .on_click(cx.listener(|_, _, _, cx| {
                        cx.stop_propagation();
                    }))
                    .when_some(selected, |el, row| {
                        let entry = &row.entry;
                        let is_img = !entry.is_dir && is_image_ext(&entry.extension);
                        let display_path = middle_truncate_path(&entry.full_path, 72);
                        el.child(
                            h_flex()
                                .px_4()
                                .py_3()
                                .justify_between()
                                .items_center()
                                .gap_3()
                                .border_b_1()
                                .border_color(p.border_subtle)
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(p.text_primary)
                                                .whitespace_nowrap()
                                                .truncate()
                                                .child(entry.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_xs()
                                                .text_color(p.text_secondary)
                                                .whitespace_nowrap()
                                                .truncate()
                                                .child(format!(
                                                    "{}{}  {}",
                                                    format_bytes(entry.size),
                                                    self.preview_image_dims
                                                        .map(|(w, h)| format!("  {w}×{h}"))
                                                        .unwrap_or_default(),
                                                    display_path
                                                )),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_1()
                                        .child(
                                            toolbar_btn(
                                                "ql-open",
                                                "external-link",
                                                "Open",
                                                false,
                                                true,
                                                p,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, _| this.open_selected()),
                                            ),
                                        )
                                        .child(
                                            icon_btn("ql-folder", "folder-open", false, p)
                                                .on_click(cx.listener(|this, _, _, _| {
                                                    this.open_selected_folder();
                                                })),
                                        )
                                        .child(icon_btn("ql-close", "x", false, p).on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.quick_look_open = false;
                                                this.quick_look_anim.animate_to(0.0);
                                                cx.notify();
                                            }),
                                        )),
                                ),
                        )
                        .child(render_preview_body(
                            is_img,
                            &entry.full_path,
                            self.preview_text.as_deref(),
                            448.0,
                            p,
                        ))
                    }),
            )
    }
}
