use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::{Page, ViewMode, SYNTAX_HINTS};
use crate::theme::{middle_truncate_path, MONO_FONT};
use crate::widgets::{icon_btn, toolbar_btn};
use azurch_core::query::FilterPreset;
use gpui_kit::component::{h_flex, input::Input, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_search_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            .bg(p.bg_base)
            .border_b_1()
            .border_color(p.border_subtle)
            .child(
                h_flex()
                    .w_full()
                    .px_4()
                    .py_2()
                    .gap_3()
                    .items_center()
                    .bg(p.bg_surface)
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.search_input).cleanable(true)),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .whitespace_nowrap()
                            .font_family(MONO_FONT)
                            .text_xs()
                            .child(
                                div()
                                    .text_right()
                                    .text_color(p.text_muted)
                                    .child(latency_label),
                            )
                            .child(
                                div()
                                    .text_right()
                                    .text_color(p.text_secondary)
                                    .child(format!("{} items", self.total_matched)),
                            ),
                    ),
            )
            .when_some(self.folder_scope.as_ref(), |el, scope| {
                let display_scope = middle_truncate_path(scope, 80);
                el.child(
                    h_flex()
                        .w_full()
                        .h(px(28.0))
                        .px_4()
                        .gap_2()
                        .items_center()
                        .justify_between()
                        .border_t_1()
                        .border_color(p.border_subtle)
                        .bg(p.bg_surface)
                        .text_xs()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .overflow_hidden()
                                .child(d2_icon("folder-search", 14.0, p.accent))
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .whitespace_nowrap()
                                        .truncate()
                                        .text_color(p.text_secondary)
                                        .child(display_scope),
                                ),
                        )
                        .child(icon_btn("clear-scope", "x", false, p).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.folder_scope = None;
                                this.sync_active_tab();
                                this.run_search(true, cx);
                            },
                        ))),
                )
            })
            .when(self.show_suggest || self.suggest_anim.value > 0.02, |el| {
                let alpha = self.suggest_anim.value.clamp(0.0, 1.0);
                el.child(
                    v_flex()
                        .w_full()
                        .opacity(alpha)
                        .px_4()
                        .py_2()
                        .gap_2()
                        .bg(p.bg_elevated)
                        .border_t_1()
                        .border_color(p.border_subtle)
                        .child(
                            h_flex()
                                .gap_2()
                                .flex_wrap()
                                .children(SYNTAX_HINTS.into_iter().enumerate().map(
                                    |(ix, (code, desc))| {
                                        h_flex()
                                            .id(("hint", ix))
                                            .h(px(24.0))
                                            .px_2()
                                            .gap_1()
                                            .items_center()
                                            .whitespace_nowrap()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .text_xs()
                                            .hover(|s| s.bg(p.bg_surface))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.apply_syntax_snippet(code, window, cx);
                                            }))
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_color(p.accent)
                                                    .child(code),
                                            )
                                            .child(div().text_color(p.text_muted).child(desc))
                                    },
                                )),
                        )
                        .when(!self.settings.recent_queries.is_empty(), |el| {
                            el.child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .items_center()
                                    .pt_2()
                                    .border_t_1()
                                    .border_color(p.border_subtle)
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Recent"),
                                    )
                                    .children(
                                        self.settings
                                            .recent_queries
                                            .iter()
                                            .take(6)
                                            .enumerate()
                                            .map(|(ix, q)| {
                                                let q_clone = q.clone();
                                                let q_label = q.clone();
                                                div()
                                                    .id(("recent-q", ix))
                                                    .h(px(24.0))
                                                    .px_2()
                                                    .flex()
                                                    .items_center()
                                                    .whitespace_nowrap()
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .font_family(MONO_FONT)
                                                    .text_xs()
                                                    .text_color(p.text_secondary)
                                                    .hover(|s| {
                                                        s.bg(p.bg_surface)
                                                            .text_color(p.text_primary)
                                                    })
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.raw_query = q_clone.clone();
                                                            this.search_input.update(
                                                                cx,
                                                                |s, cx| {
                                                                    s.set_value(
                                                                        q_clone.clone(),
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                            );
                                                            this.show_suggest = false;
                                                            this.suggest_anim.animate_to(0.0);
                                                            this.sync_active_tab();
                                                            this.run_search(true, cx);
                                                        },
                                                    ))
                                                    .child(q_label)
                                            }),
                                    ),
                            )
                        }),
                )
            })
            .when(self.page == Page::Search, |el| {
                el.child(
                    h_flex()
                        .w_full()
                        .h(px(28.0))
                        .px_4()
                        .gap_4()
                        .items_center()
                        .border_t_1()
                        .border_color(p.border_subtle)
                        .bg(p.bg_base)
                        .text_xs()
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(div().text_color(p.text_muted).mr_1().child("Modified:"))
                                .children(
                                    crate::state::DateFilter::ALL
                                        .into_iter()
                                        .enumerate()
                                        .map(|(ix, df)| {
                                            let active = self.date_filter == df;
                                            div()
                                                .id(("df-pill", ix))
                                                .px_2()
                                                .h(px(20.0))
                                                .flex()
                                                .items_center()
                                                .rounded_sm()
                                                .cursor_pointer()
                                                .border_1()
                                                .border_color(if active {
                                                    p.accent
                                                } else {
                                                    p.border_subtle
                                                })
                                                .text_color(if active {
                                                    p.text_primary
                                                } else {
                                                    p.text_secondary
                                                })
                                                .hover(|s| s.bg(p.bg_elevated))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.date_filter = if df != crate::state::DateFilter::Any
                                                        && this.date_filter == df
                                                    {
                                                        crate::state::DateFilter::Any
                                                    } else {
                                                        df
                                                    };
                                                    this.sync_active_tab();
                                                    this.run_search(true, cx);
                                                }))
                                                .child(df.label())
                                        }),
                                ),
                        )
                        .child(
                            h_flex()
                                .gap_1()
                                .items_center()
                                .child(div().text_color(p.text_muted).mr_1().child("Size:"))
                                .children(
                                    crate::state::SizeFilter::ALL
                                        .into_iter()
                                        .enumerate()
                                        .map(|(ix, sf)| {
                                            let active = self.size_filter == sf;
                                            div()
                                                .id(("sf-pill", ix))
                                                .px_2()
                                                .h(px(20.0))
                                                .flex()
                                                .items_center()
                                                .rounded_sm()
                                                .cursor_pointer()
                                                .border_1()
                                                .border_color(if active {
                                                    p.accent
                                                } else {
                                                    p.border_subtle
                                                })
                                                .text_color(if active {
                                                    p.text_primary
                                                } else {
                                                    p.text_secondary
                                                })
                                                .hover(|s| s.bg(p.bg_elevated))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.size_filter = if sf != crate::state::SizeFilter::Any
                                                        && this.size_filter == sf
                                                    {
                                                        crate::state::SizeFilter::Any
                                                    } else {
                                                        sf
                                                    };
                                                    this.sync_active_tab();
                                                    this.run_search(true, cx);
                                                }))
                                                .child(sf.label())
                                        }),
                                ),
                        )
                        .when(
                            self.preset != FilterPreset::All
                                || self.date_filter != crate::state::DateFilter::Any
                                || self.size_filter != crate::state::SizeFilter::Any
                                || self.drive_filter.is_some()
                                || self.folder_scope.is_some(),
                            |el| {
                                el.child(
                                    div()
                                        .id("filters-reset")
                                        .ml_auto()
                                        .px_2()
                                        .h(px(20.0))
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .rounded_sm()
                                        .cursor_pointer()
                                        .border_1()
                                        .border_color(p.border_subtle)
                                        .text_color(p.text_secondary)
                                        .hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.preset = FilterPreset::All;
                                            this.date_filter = crate::state::DateFilter::Any;
                                            this.size_filter = crate::state::SizeFilter::Any;
                                            this.drive_filter = None;
                                            this.folder_scope = None;
                                            this.view_mode = ViewMode::List;
                                            this.sync_active_tab();
                                            this.run_search(true, cx);
                                        }))
                                        .child(d2_icon("x", 11.0, p.text_muted))
                                        .child("Reset"),
                                )
                            },
                        ),
                )
            })
            .when(self.page == Page::Search, |el| {
                el.child(
                    h_flex()
                        .w_full()
                        .h(px(32.0))
                        .px_4()
                        .items_center()
                        .justify_between()
                        .border_t_1()
                        .border_color(p.border_subtle)
                        .child(
                            h_flex().h_full().gap_1().items_center().children(
                                presets.into_iter().enumerate().map(|(ix, (preset, label))| {
                                    let active = self.preset == preset;
                                    div()
                                        .id(("preset", ix))
                                        .h_full()
                                        .px_2()
                                        .flex()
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
                                                .hover(|s| s.text_color(p.text_secondary))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.preset = preset;
                                            this.view_mode = if preset == FilterPreset::Media {
                                                ViewMode::MediaGrid
                                            } else {
                                                ViewMode::List
                                            };
                                            this.sync_active_tab();
                                            this.run_search(true, cx);
                                        }))
                                        .child(label)
                                }),
                            ),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .when(self.drive_stats.len() > 1 || self.drive_filter.is_some(), |el| {
                                    el.child(
                                        h_flex()
                                            .gap_1()
                                            .items_center()
                                            .child(
                                                div()
                                                    .id("drv-all")
                                                    .px_2()
                                                    .h(px(22.0))
                                                    .flex()
                                                    .items_center()
                                                    .rounded_sm()
                                                    .cursor_pointer()
                                                    .font_family(MONO_FONT)
                                                    .text_xs()
                                                    .border_1()
                                                    .border_color(if self.drive_filter.is_none() {
                                                        p.accent
                                                    } else {
                                                        p.border_subtle
                                                    })
                                                    .text_color(if self.drive_filter.is_none() {
                                                        p.text_primary
                                                    } else {
                                                        p.text_muted
                                                    })
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.drive_filter = None;
                                                        this.sync_active_tab();
                                                        this.run_search(true, cx);
                                                    }))
                                                    .child("All"),
                                            )
                                            .children(self.drive_stats.iter().enumerate().map(
                                                |(ix, d)| {
                                                    let root = d.root.clone();
                                                    let active = self
                                                        .drive_filter
                                                        .as_deref()
                                                        .is_some_and(|f| {
                                                            f.eq_ignore_ascii_case(&d.root)
                                                        });
                                                    div()
                                                        .id(("drv-pill", ix))
                                                        .px_2()
                                                        .h(px(22.0))
                                                        .flex()
                                                        .items_center()
                                                        .rounded_sm()
                                                        .cursor_pointer()
                                                        .font_family(MONO_FONT)
                                                        .text_xs()
                                                        .border_1()
                                                        .border_color(if active {
                                                            p.accent
                                                        } else {
                                                            p.border_subtle
                                                        })
                                                        .text_color(if active {
                                                            p.text_primary
                                                        } else {
                                                            p.text_muted
                                                        })
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                let already = this
                                                                    .drive_filter
                                                                    .as_deref()
                                                                    .is_some_and(|f| {
                                                                        f.eq_ignore_ascii_case(&root)
                                                                    });
                                                                this.drive_filter = if already {
                                                                    None
                                                                } else {
                                                                    Some(root.clone())
                                                                };
                                                                this.folder_scope = None;
                                                                this.sync_active_tab();
                                                                this.run_search(true, cx);
                                                            },
                                                        ))
                                                        .child(d.root.clone())
                                                },
                                            )),
                                    )
                                })
                                .child(
                                    toolbar_btn(
                                        "excl-toggle",
                                        if self.settings.exclude_noisy {
                                            "eye-off"
                                        } else {
                                            "eye"
                                        },
                                        if self.settings.exclude_noisy {
                                            "Hide noisy"
                                        } else {
                                            "Show all"
                                        },
                                        self.settings.exclude_noisy,
                                        false,
                                        p,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.settings.exclude_noisy = !this.settings.exclude_noisy;
                                        this.settings.save();
                                        this.run_search(true, cx);
                                    })),
                                ),
                        ),
                )
            })
    }
}
