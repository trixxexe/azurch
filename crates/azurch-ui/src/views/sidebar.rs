use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::Page;
use crate::theme::MONO_FONT;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let pin_count = self.settings.pinned_paths.len();
        let nav_items: [(Page, &'static str, &'static str, Option<usize>); 5] = [
            (Page::Search, "search", "Search", None),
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

        v_flex()
            .w(px(160.0))
            .h_full()
            .bg(p.bg_surface)
            .border_r_1()
            .border_color(p.border_subtle)
            .p_2()
            .gap_1()
            .children(nav_items.into_iter().enumerate().map(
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
                            if pg != Page::Settings {
                                this.run_search(true, cx);
                            } else {
                                cx.notify();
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
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(if active {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(fg)
                                        .child(title),
                                ),
                        )
                        .when_some(badge_count, |el, count| {
                            el.child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_right()
                                    .text_color(p.text_muted)
                                    .child(count.to_string()),
                            )
                        })
                },
            ))
    }
}
