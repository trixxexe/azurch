use crate::app::AzurchApp;
use crate::state::is_image_ext;
use crate::theme::{format_bytes, format_timestamp, middle_truncate_path, MONO_FONT};
use crate::widgets::{icon_btn, meta_row, toolbar_btn};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

impl AzurchApp {
    pub(crate) fn render_preview_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let selected = self.selected_idx.and_then(|i| self.results.get(i));
        let width = self.preview_anim.value;

        v_flex()
            .w(px(width))
            .h_full()
            .bg(p.bg_surface)
            .overflow_hidden()
            .when_some(selected, |el, row| {
                let entry = &row.entry;
                let is_img = !entry.is_dir && is_image_ext(&entry.extension);
                let pinned = self.settings.is_pinned(&entry.full_path);
                let display_path = middle_truncate_path(&entry.full_path, 44);

                el.child(
                    v_flex()
                        .w_full()
                        .px_4()
                        .py_3()
                        .gap_1()
                        .border_b_1()
                        .border_color(p.border_subtle)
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
                                .child(display_path),
                        ),
                )
                .child(
                    h_flex()
                        .w_full()
                        .px_3()
                        .py_2()
                        .gap_1()
                        .flex_wrap()
                        .border_b_1()
                        .border_color(p.border_subtle)
                        .child(
                            toolbar_btn("act-open", "external-link", "Open", false, true, p)
                                .on_click(cx.listener(|this, _, _, _| this.open_selected())),
                        )
                        .child(
                            toolbar_btn("act-browse", "folder-open", "Browse", false, false, p)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(row) =
                                        this.selected_idx.and_then(|i| this.results.get(i))
                                    {
                                        let dir = if row.entry.is_dir {
                                            row.entry.full_path.clone()
                                        } else {
                                            row.entry.parent_path.clone()
                                        };
                                        if !dir.is_empty() {
                                            this.browse_folder_in_fm(dir, cx);
                                        }
                                    }
                                })),
                        )
                        .child(
                            icon_btn("act-folder", "folder", false, p).on_click(
                                cx.listener(|this, _, _, _| this.open_selected_folder()),
                            ),
                        )
                        .child(
                            icon_btn("act-term", "terminal", false, p).on_click(cx.listener(
                                |this, _, _, _| this.open_selected_terminal(),
                            )),
                        )
                        .child(
                            icon_btn("act-copy", "copy", false, p).on_click(cx.listener(
                                |this, _, _, cx| this.copy_selected_path(cx),
                            )),
                        )
                        .child(
                            icon_btn("act-pin", "pin", pinned, p).on_click(cx.listener(
                                |this, _, _, cx| this.toggle_pin_selected(cx),
                            )),
                        )
                        .child(
                            icon_btn("act-scope", "folder-search", false, p).on_click(
                                cx.listener(|this, _, _, cx| this.scope_to_selected_folder(cx)),
                            ),
                        )
                        .child(
                            icon_btn("act-props", "info", false, p).on_click(cx.listener(
                                |this, _, _, _| this.show_selected_properties(),
                            )),
                        )
                        .child(
                            icon_btn("act-locks", "lock", false, p).on_click(cx.listener(
                                |this, _, _, cx| this.check_selected_locks(cx),
                            )),
                        )
                        .child(
                            icon_btn("act-hash", "hash", false, p).on_click(cx.listener(
                                |this, _, _, cx| this.compute_selected_sha256(cx),
                            )),
                        )
                        .child(
                            icon_btn("act-trash", "trash", false, p).on_click(cx.listener(
                                |this, _, _, cx| this.trash_selected(cx),
                            )),
                        ),
                )
                .child(
                    v_flex()
                        .w_full()
                        .px_4()
                        .py_3()
                        .gap_1()
                        .border_b_1()
                        .border_color(p.border_subtle)
                        .text_xs()
                        .child(meta_row("Size", &format_bytes(entry.size), p))
                        .child(meta_row("Modified", &format_timestamp(entry.modified_secs), p))
                        .child(meta_row("ID", &format!("0x{:X}", entry.frn), p))
                        .when_some(self.preview_sha256.as_ref(), |el, hash| {
                            let short = hash.get(..24).unwrap_or(hash.as_str());
                            el.child(meta_row("SHA-256", short, p))
                        }),
                )
                .when_some(self.preview_locks.as_ref(), |el, locks| {
                    el.child(
                        v_flex()
                            .w_full()
                            .px_4()
                            .py_3()
                            .gap_1()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if locks.is_empty() {
                                        p.text_secondary
                                    } else {
                                        p.text_primary
                                    })
                                    .child(if locks.is_empty() {
                                        "No active locks".to_string()
                                    } else {
                                        format!("Locked ({})", locks.len())
                                    }),
                            )
                            .children(locks.iter().take(5).map(|lp| {
                                div()
                                    .font_family(MONO_FONT)
                                    .text_color(p.text_secondary)
                                    .child(format!("{}  PID {}", lp.name, lp.pid))
                            })),
                    )
                })
                .when(
                    self.content_searching || !self.content_matches.is_empty(),
                    |el| {
                        el.child(
                            v_flex()
                                .w_full()
                                .px_4()
                                .py_3()
                                .gap_1()
                                .border_b_1()
                                .border_color(p.border_subtle)
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(p.text_secondary)
                                        .child(if self.content_searching {
                                            "Searching contents...".to_string()
                                        } else {
                                            format!(
                                                "Matches ({} in {} ms)",
                                                self.content_matches.len(),
                                                self.content_elapsed_ms
                                            )
                                        }),
                                )
                                .children(self.content_matches.iter().take(6).enumerate().map(
                                    |(mix, m)| {
                                        let match_path = m.path.clone();
                                        div()
                                            .id(("cmatch", mix))
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .cursor_pointer()
                                            .whitespace_nowrap()
                                            .truncate()
                                            .hover(|s| s.text_color(p.text_primary))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                if let Some(pos) = this
                                                    .results
                                                    .iter()
                                                    .position(|r| r.entry.full_path == match_path)
                                                {
                                                    this.select_index(pos, cx);
                                                }
                                            }))
                                            .child(format!(
                                                "L{}  {}",
                                                m.line_number, m.line_preview
                                            ))
                                    },
                                )),
                        )
                    },
                )
                .child(render_preview_body(
                    is_img,
                    &entry.full_path,
                    self.preview_text.as_deref(),
                    240.0,
                    p,
                ))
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
                        .child("No selection"),
                )
            })
    }
}

pub(super) fn render_preview_body(
    is_img: bool,
    full_path: &str,
    preview_text: Option<&str>,
    max_img_h: f32,
    p: crate::theme::AzurchPalette,
) -> AnyElement {
    if is_img {
        div()
            .flex_1()
            .p_4()
            .bg(p.bg_base)
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .child(
                img(PathBuf::from(full_path))
                    .max_w_full()
                    .max_h(px(max_img_h))
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element()
    } else {
        div()
            .flex_1()
            .p_4()
            .bg(p.bg_base)
            .overflow_hidden()
            .font_family(MONO_FONT)
            .text_xs()
            .text_color(p.text_secondary)
            .child(
                preview_text
                    .unwrap_or("Binary or unreadable file")
                    .to_string(),
            )
            .into_any_element()
    }
}
