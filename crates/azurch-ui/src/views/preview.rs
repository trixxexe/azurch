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
                        .child(meta_row(
                            if entry.is_dir { "Folder Size" } else { "Size" },
                            &if entry.is_dir {
                                self.preview_dir_size
                                    .map(format_bytes)
                                    .unwrap_or_else(|| "Calculating...".to_string())
                            } else {
                                format_bytes(entry.size)
                            },
                            p,
                        ))
                        .child(meta_row("Modified", &format_timestamp(entry.modified_secs), p))
                        .when_some(self.preview_image_dims, |el, (w, h)| {
                            el.child(meta_row("Dimensions", &format!("{w} × {h} px"), p))
                        })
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
                            .children(locks.iter().take(5).enumerate().map(|(lx, lp)| {
                                let pid = lp.pid;
                                let pname = lp.name.clone();
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_color(p.text_secondary)
                                            .truncate()
                                            .child(format!("{}  PID {}", lp.name, lp.pid)),
                                    )
                                    .child(
                                        div()
                                            .id(("kill-ask", lx))
                                            .px_2()
                                            .h(px(20.0))
                                            .flex()
                                            .items_center()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .border_1()
                                            .border_color(p.border_subtle)
                                            .text_color(p.text_secondary)
                                            .hover(|s| {
                                                s.bg(p.bg_elevated).text_color(p.text_primary)
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.confirm_kill_pid = Some((pid, pname.clone()));
                                                cx.notify();
                                            }))
                                            .child("End"),
                                    )
                            }))
                            .when_some(self.confirm_kill_pid.as_ref(), |el, (pid, name)| {
                                let kill_pid = *pid;
                                let kill_name = name.clone();
                                el.child(
                                    h_flex()
                                        .mt_1()
                                        .p_2()
                                        .gap_2()
                                        .items_center()
                                        .justify_between()
                                        .rounded_sm()
                                        .bg(p.bg_elevated)
                                        .border_1()
                                        .border_color(p.accent)
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_color(p.text_primary)
                                                .truncate()
                                                .child(format!("Kill {name} ({pid})?")),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .id("kill-yes")
                                                        .px_2()
                                                        .h(px(20.0))
                                                        .flex()
                                                        .items_center()
                                                        .rounded_sm()
                                                        .cursor_pointer()
                                                        .bg(p.accent)
                                                        .text_color(p.text_primary)
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                this.kill_locking_process(
                                                                    kill_pid,
                                                                    kill_name.clone(),
                                                                    cx,
                                                                );
                                                            },
                                                        ))
                                                        .child("Kill"),
                                                )
                                                .child(
                                                    div()
                                                        .id("kill-no")
                                                        .px_2()
                                                        .h(px(20.0))
                                                        .flex()
                                                        .items_center()
                                                        .rounded_sm()
                                                        .cursor_pointer()
                                                        .border_1()
                                                        .border_color(p.border_subtle)
                                                        .text_color(p.text_secondary)
                                                        .on_click(cx.listener(
                                                            |this, _, _, cx| {
                                                                this.confirm_kill_pid = None;
                                                                cx.notify();
                                                            },
                                                        ))
                                                        .child("Cancel"),
                                                ),
                                        ),
                                )
                            }),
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
            .id("preview-text-scroll")
            .flex_1()
            .p_4()
            .bg(p.bg_base)
            .overflow_y_scroll()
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
