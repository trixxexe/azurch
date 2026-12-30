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
        let selected: Option<(String, String, String, u64, bool)> = if self.page == crate::state::Page::Files {
            let pane = &self.fm_panes[self.fm_active_pane];
            pane.selected_idx
                .and_then(|i| pane.entries.get(i))
                .map(|e| {
                    (
                        e.name.clone(),
                        e.full_path.clone(),
                        e.extension.clone(),
                        e.size,
                        e.is_dir,
                    )
                })
        } else {
            self.selected_idx
                .and_then(|i| self.results.get(i))
                .map(|r| {
                    (
                        r.entry.name.clone(),
                        r.entry.full_path.clone(),
                        r.entry.extension.clone(),
                        r.entry.size,
                        r.entry.is_dir,
                    )
                })
        };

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
                    .when_some(selected, |el, (name, full_path, ext, size, is_dir)| {
                        let is_img = !is_dir && is_image_ext(&ext);
                        let display_path = middle_truncate_path(&full_path, 72);
                        let open_path = full_path.clone();
                        let reveal_path = full_path.clone();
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
                                                .child(name),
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
                                                    format_bytes(size),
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
                                            .on_click(cx.listener(move |_, _, _, _| {
                                                let _ = azurch_win32::open_file(&open_path);
                                            })),
                                        )
                                        .child(
                                            icon_btn("ql-folder", "folder-open", false, p)
                                                .on_click(cx.listener(move |_, _, _, _| {
                                                    let _ = azurch_win32::open_containing_folder(
                                                        &reveal_path,
                                                    );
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
                            &full_path,
                            self.preview_text.as_deref(),
                            448.0,
                            p,
                        ))
                    }),
            )
    }
}
