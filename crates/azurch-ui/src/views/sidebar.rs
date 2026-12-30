use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::{Page, ViewMode};
use crate::theme::{format_bytes, MONO_FONT};
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let pin_count = self.settings.pinned_paths.len();
        let nav_items: [(Page, &'static str, &'static str, Option<usize>); 6] = [
            (Page::Search, "search", "Search", None),
            (Page::Files, "folder-open", "Files", None),
            (Page::LargestFiles, "hard-drive", "Top Files", None),
            (Page::RecentToday, "clock", "Recent", None),
            (
                Page::Pinned,
                "pin",
                "Pinned",
                (pin_count > 0).then_some(pin_count),
            ),
            (Page::Settings, "settings", "Settings", None),
        ];

        let sidebar_w = self.sidebar_anim.value;
        let compact = sidebar_w < 100.0;

        v_flex()
            .w(px(sidebar_w))
            .h_full()
            .justify_between()
            .overflow_hidden()
            .bg(p.bg_surface)
            .border_r_1()
            .border_color(p.border_subtle)
            .p_2()
            .child(
                v_flex().gap_1().children(nav_items.into_iter().enumerate().map(
                    |(ix, (pg, icon_name, title, badge_count))| {
                        let active = self.page == pg;
                        let fg = if active {
                            p.text_primary
                        } else {
                            p.text_secondary
                        };
                        h_flex()
                            .id(("nav", ix))
                            .w_full()
                            .h(px(32.0))
                            .px_2()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .whitespace_nowrap()
                            .rounded_sm()
                            .cursor_pointer()
                            .border_l_2()
                            .when(active, |el| {
                                el.bg(p.bg_elevated).border_color(p.accent)
                            })
                            .when(!active, |el| {
                                el.border_color(gpui_kit::transparent_black())
                                    .hover(|s| s.bg(p.bg_elevated))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.page = pg;
                                match pg {
                                    Page::Files => {
                                        let dir = this.fm_panes[this.fm_active_pane].current_dir.clone();
                                        this.fm_navigate(this.fm_active_pane, dir, false, cx);
                                    }
                                    Page::LargestFiles => {
                                        this.sort_col = SortColumn::Size;
                                        this.sort_dir = SortDirection::Desc;
                                        this.view_mode = ViewMode::List;
                                        this.run_search(true, cx);
                                    }
                                    Page::RecentToday => {
                                        this.sort_col = SortColumn::Modified;
                                        this.sort_dir = SortDirection::Desc;
                                        this.view_mode = ViewMode::List;
                                        this.run_search(true, cx);
                                    }
                                    Page::Pinned => {
                                        this.view_mode = ViewMode::List;
                                        this.run_search(true, cx);
                                    }
                                    Page::Search => {
                                        if let Some(tab) = this.tabs.get(this.active_tab) {
                                            this.sort_col = tab.sort_col;
                                            this.sort_dir = tab.sort_dir;
                                            this.view_mode = if tab.preset == FilterPreset::Media {
                                                ViewMode::MediaGrid
                                            } else {
                                                ViewMode::List
                                            };
                                        }
                                        this.run_search(true, cx);
                                    }
                                    Page::Settings => {
                                        cx.notify();
                                    }
                                }
                            }))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(d2_icon(
                                        icon_name,
                                        14.0,
                                        if active { p.accent } else { p.text_secondary },
                                    ))
                                    .when(!compact, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .font_weight(if active {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(fg)
                                                .child(title),
                                        )
                                    }),
                            )
                            .when(!compact, |el| {
                                el.when_some(badge_count, |el, count| {
                                    el.child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_right()
                                            .text_color(p.text_muted)
                                            .child(count.to_string()),
                                    )
                                })
                            })
                    },
                )),
            )
            .when(!compact && (!self.quick_access.is_empty() || !self.drive_stats.is_empty()), |el| {
                el.child(
                    v_flex()
                        .pt_2()
                        .gap_1()
                        .border_t_1()
                        .border_color(p.border_subtle)
                        .when(!self.quick_access.is_empty(), |el| {
                            el.child(
                                div()
                                    .px_2()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child("Quick Access"),
                            )
                            .children(self.quick_access.iter().enumerate().map(|(ix, qa)| {
                                let target = qa.path.clone();
                                let drop_target = qa.path.clone();
                                h_flex()
                                    .id(("sb-qa", ix))
                                    .h(px(26.0))
                                    .px_2()
                                    .gap_2()
                                    .items_center()
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
                                    .on_drop(cx.listener(move |this, path: &String, _, cx| {
                                        this.fm_move_to_dir(path.clone(), drop_target.clone(), cx);
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.page == Page::Files {
                                            this.fm_navigate(
                                                this.fm_active_pane,
                                                target.clone(),
                                                true,
                                                cx,
                                            );
                                        } else {
                                            this.folder_scope = Some(target.clone());
                                            this.drive_filter = None;
                                            this.page = Page::Search;
                                            if this.preset != FilterPreset::Media {
                                                this.view_mode = ViewMode::List;
                                            }
                                            this.sync_active_tab();
                                            this.run_search(true, cx);
                                        }
                                    }))
                                    .child(d2_icon(qa.icon, 13.0, p.text_muted))
                                    .child(qa.label)
                            }))
                        })
                        .when(!self.drive_stats.is_empty(), |el| {
                            el.child(
                                div()
                                    .px_2()
                                    .pt_2()
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child("Drives"),
                            )
                            .children(self.drive_stats.iter().enumerate().map(|(ix, d)| {
                                let root = d.root.clone();
                                let drop_root = d.root.clone();
                                let used_pct = if d.total_bytes > 0 {
                                    ((d.total_bytes.saturating_sub(d.free_bytes)) as f32
                                        / d.total_bytes as f32)
                                        .clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let is_filtered = self
                                    .drive_filter
                                    .as_deref()
                                    .is_some_and(|f| f.eq_ignore_ascii_case(&d.root));
                                v_flex()
                                    .id(("sb-drive", ix))
                                    .px_2()
                                    .py_1()
                                    .gap_1()
                                    .rounded_sm()
                                    .cursor_pointer()
                                    .when(is_filtered, |el| el.bg(p.bg_elevated))
                                    .hover(|s| s.bg(p.bg_elevated))
                                    .on_drop(cx.listener(move |this, path: &String, _, cx| {
                                        this.fm_move_to_dir(path.clone(), drop_root.clone(), cx);
                                    }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.page == Page::Files {
                                            this.fm_navigate(
                                                this.fm_active_pane,
                                                root.clone(),
                                                true,
                                                cx,
                                            );
                                        } else {
                                            this.drive_filter = Some(root.clone());
                                            this.folder_scope = None;
                                            this.page = Page::Search;
                                            if this.preset != FilterPreset::Media {
                                                this.view_mode = ViewMode::List;
                                            }
                                            this.sync_active_tab();
                                            this.run_search(true, cx);
                                        }
                                    }))
                                    .child(
                                        h_flex()
                                            .justify_between()
                                            .items_center()
                                            .text_xs()
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_color(p.text_primary)
                                                    .child(d.root.clone()),
                                            )
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_color(p.text_muted)
                                                    .child(format_bytes(d.free_bytes)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .h(px(2.0))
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
                            }))
                        }),
                )
            })
    }
}
