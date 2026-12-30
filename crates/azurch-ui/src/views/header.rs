use crate::app::AzurchApp;
use crate::state::ViewMode;
use crate::icons::d2_icon;
use crate::theme::{format_bytes, MONO_FONT};
use crate::widgets::{icon_btn, toolbar_btn};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        h_flex()
            .w_full()
            .h(px(40.0))
            .px_4()
            .items_center()
            .justify_between()
            .bg(p.bg_surface)
            .border_b_1()
            .border_color(p.border_subtle)
            .child(
                h_flex()
                    .flex_1()
                    .h_full()
                    .gap_3()
                    .items_center()
                    // Keep interactive buttons OUTSIDE WindowControlArea::Drag so Windows
                    // WM_NCHITTEST (HTCAPTION) never swallows clicks on them.
                    .child(
                        icon_btn(
                            "sidebar-toggle",
                            "list",
                            self.settings.sidebar_collapsed,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_sidebar(cx);
                        })),
                    )
                    .child(
                        h_flex()
                            .h_full()
                            .gap_3()
                            .items_center()
                            .window_control_area(WindowControlArea::Drag)
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(d2_icon("search", 16.0, p.text_primary))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text_primary)
                                            .child("Azurch"),
                                    ),
                            )
                            .child(div().w(px(1.0)).h(px(16.0)).bg(p.border_subtle))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if self.indexing_active {
                                        p.accent
                                    } else {
                                        p.text_muted
                                    })
                                    .child(if self.indexing_active {
                                        "Indexing"
                                    } else {
                                        "Live"
                                    }),
                            ),
                    )
                    .when(!self.is_elevated, |el| {
                        el.child(
                            div()
                                .id("hdr-elevate")
                                .px_2()
                                .h(px(20.0))
                                .flex()
                                .items_center()
                                .rounded_sm()
                                .cursor_pointer()
                                .border_1()
                                .border_color(p.border_subtle)
                                .text_xs()
                                .text_color(p.text_secondary)
                                .hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
                                .on_click(cx.listener(|_, _, _, cx| {
                                    cx.spawn(async move |this, cx| {
                                        let res = cx
                                            .background_executor()
                                            .spawn(async move { azurch_win32::relaunch_as_admin() })
                                            .await;
                                        let _ = this.update(cx, |app, cx| {
                                            if res.is_ok() {
                                                cx.quit();
                                            } else {
                                                app.show_toast("Elevation cancelled", true, cx);
                                            }
                                        });
                                    })
                                    .detach();
                                }))
                                .child("Run as Admin"),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .window_control_area(WindowControlArea::Drag),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        toolbar_btn(
                            "quicklook-btn",
                            "eye",
                            "Quick Look",
                            self.quick_look_open,
                            false,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_quick_look(cx);
                        })),
                    )
                    .child(
                        toolbar_btn(
                            "viewmode-toggle",
                            if self.view_mode == ViewMode::MediaGrid {
                                "layout-grid"
                            } else {
                                "list"
                            },
                            if self.view_mode == ViewMode::MediaGrid {
                                "Grid"
                            } else {
                                "List"
                            },
                            self.view_mode == ViewMode::MediaGrid,
                            false,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.view_mode = match this.view_mode {
                                ViewMode::List => ViewMode::MediaGrid,
                                ViewMode::MediaGrid => ViewMode::List,
                            };
                            cx.notify();
                        })),
                    )
                    .child(
                        toolbar_btn(
                            "syntax-toggle",
                            "circle-question-mark",
                            "Syntax",
                            self.show_suggest,
                            false,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_suggest(cx);
                        })),
                    )
                    .child(
                        icon_btn(
                            "case-toggle",
                            "case-sensitive",
                            self.settings.case_sensitive,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.settings.case_sensitive = !this.settings.case_sensitive;
                            this.settings.save();
                            this.run_search(true, cx);
                        })),
                    )
                    .child(
                        icon_btn(
                            "preview-toggle",
                            "panel-right",
                            self.settings.show_preview,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_preview(cx);
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx_1().bg(p.border_subtle))
                    .child(
                        toolbar_btn("export-btn", "download", "CSV", false, false, p).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.export_results_csv(cx);
                            }),
                        ),
                    )
                    .child(
                        icon_btn("reindex-btn", "refresh-cw", false, p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.rebuild_index_now(cx);
                            },
                        )),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx_1().bg(p.border_subtle))
                    .child(
                        div()
                            .id("win-min")
                            .w(px(32.0))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
                            .on_click(cx.listener(|_, _, _, _| {
                                azurch_win32::minimize_azurch_window();
                            }))
                            .child("─"),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(32.0))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
                            .on_click(cx.listener(|_, _, _, _| {
                                azurch_win32::toggle_maximize_azurch_window();
                            }))
                            .child("□"),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(32.0))
                            .h(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_sm()
                            .cursor_pointer()
                            .hover(|s| s.bg(p.bg_elevated))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.settings.close_to_tray {
                                    azurch_win32::hide_azurch_window();
                                } else {
                                    cx.quit();
                                }
                            }))
                            .child(d2_icon("x", 13.0, p.text_secondary)),
                    ),
            )
    }

    pub(crate) fn render_tabs_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        h_flex()
            .w_full()
            .h(px(32.0))
            .px_2()
            .gap_1()
            .items_center()
            .bg(p.bg_base)
            .border_b_1()
            .border_color(p.border_subtle)
            .children(self.tabs.iter().enumerate().map(|(ix, tab)| {
                let active = ix == self.active_tab;
                let can_close = self.tabs.len() > 1;
                h_flex()
                    .id(("tab", ix))
                    .h_full()
                    .px_3()
                    .gap_2()
                    .items_center()
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .text_xs()
                    .border_b_2()
                    .when(active, |el| {
                        el.border_color(p.accent)
                            .text_color(p.text_primary)
                            .font_weight(FontWeight::MEDIUM)
                    })
                    .when(!active, |el| {
                        el.border_color(gpui_kit::transparent_black())
                            .text_color(p.text_muted)
                            .hover(|s| s.text_color(p.text_secondary).bg(p.bg_elevated))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(ix, window, cx);
                    }))
                    .child(div().child(tab.title.clone()))
                    .when(can_close, |el| {
                        el.child(
                            div()
                                .id(("tab-close", ix))
                                .p_1()
                                .rounded_sm()
                                .flex()
                                .items_center()
                                .justify_center()
                                .hover(|s| s.bg(p.bg_elevated))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(ix, window, cx);
                                }))
                                .child(d2_icon("x", 12.0, p.text_muted)),
                        )
                    })
            }))
            .child(
                icon_btn("new-tab-btn", "plus", false, p).on_click(cx.listener(
                    |this, _, window, cx| {
                        this.new_tab(window, cx);
                    },
                )),
            )
    }

    pub(crate) fn render_footer(&self) -> impl IntoElement {
        let p = self.palette;
        let active_count = self.cached_active_count;
        let mem_bytes = self.cached_mem_bytes;
        let volumes = &self.cached_volumes;
        let vol_summary: String = volumes
            .iter()
            .map(|v| {
                if v.is_ntfs {
                    format!("{} NTFS", v.root_path)
                } else {
                    v.root_path.clone()
                }
            })
            .collect::<Vec<_>>()
            .join("  ");

        h_flex()
            .w_full()
            .h(px(28.0))
            .px_4()
            .items_center()
            .justify_between()
            .whitespace_nowrap()
            .bg(p.bg_surface)
            .border_t_1()
            .border_color(p.border_subtle)
            .text_xs()
            .text_color(p.text_muted)
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .text_color(p.text_secondary)
                            .child(format!("{active_count} items")),
                    )
                    .child(
                        div()
                            .font_family(MONO_FONT)
                            .child(format_bytes(mem_bytes as u64)),
                    )
                    .child(div().child(self.status_note.clone()))
                    .when(!vol_summary.is_empty(), |el| {
                        el.child(div().font_family(MONO_FONT).child(vol_summary))
                    }),
            )
            .child(
                div()
                    .font_family(MONO_FONT)
                    .child("Enter Open  F3 Quick Look  Ctrl+T Tab  Ctrl+E CSV  Alt+Space Summon"),
            )
    }
}
