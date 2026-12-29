use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::theme::MONO_FONT;
use crate::widgets::toolbar_btn;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn dismiss_onboarding(&mut self, cx: &mut Context<Self>) {
        self.onboarding_open = false;
        self.onboarding_anim.animate_to(0.0);
        if !self.settings.onboarding_done {
            self.settings.onboarding_done = true;
            self.settings.save();
        }
        cx.notify();
    }

    pub(crate) fn open_onboarding(&mut self, cx: &mut Context<Self>) {
        self.onboarding_open = true;
        self.onboarding_anim.animate_to(1.0);
        cx.notify();
    }

    pub(crate) fn render_onboarding_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let alpha = self.onboarding_anim.value.clamp(0.0, 1.0);
        let tips: [(&'static str, &'static str, &'static str); 4] = [
            (
                "search",
                "Alt+Space",
                "Summon Azurch instantly from anywhere in the system tray.",
            ),
            (
                "clock",
                "Filter Pills",
                "Filter by Drive, Modified date, or Size — no syntax needed.",
            ),
            (
                "eye",
                "F3 Quick Look",
                "Preview code with line numbers, hex dumps, and image dimensions.",
            ),
            (
                "folder-open",
                "Files Manager",
                "Dual-pane browsing, Drag & Drop, Bulk Rename, and Ctrl+Z Undo.",
            ),
        ];

        div()
            .id("onboarding-backdrop")
            .absolute()
            .inset_0()
            .opacity(alpha)
            .bg(p.backdrop)
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, _, cx| this.dismiss_onboarding(cx)))
            .child(
                v_flex()
                    .id("onboarding-card")
                    .w(px(520.0))
                    .p_6()
                    .gap_4()
                    .rounded_sm()
                    .bg(p.bg_surface)
                    .border_1()
                    .border_color(p.border_subtle)
                    .on_click(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(d2_icon("search", 18.0, p.accent))
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text_primary)
                                            .child("Welcome to Azurch"),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    .child(
                        v_flex()
                            .p_3()
                            .gap_2()
                            .rounded_sm()
                            .bg(p.bg_base)
                            .border_1()
                            .border_color(p.border_subtle)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(if self.is_elevated {
                                        "Fast NTFS Mode is active — MFT & USN Journal are running with Administrator access."
                                    } else {
                                        "Run as Administrator for instant NTFS MFT + real-time USN indexing across all drives."
                                    }),
                            )
                            .when(!self.is_elevated, |el| {
                                el.child(
                                    h_flex().gap_2().child(
                                        toolbar_btn(
                                            "ob-admin",
                                            "power",
                                            "Relaunch as Admin",
                                            false,
                                            true,
                                            p,
                                        )
                                        .on_click(cx.listener(|_, _, _, cx| {
                                            cx.spawn(async move |this, cx| {
                                                let res = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        azurch_win32::relaunch_as_admin()
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    if res.is_ok() {
                                                        cx.quit();
                                                    } else {
                                                        app.show_toast(
                                                            "Elevation cancelled",
                                                            true,
                                                            cx,
                                                        );
                                                    }
                                                });
                                            })
                                            .detach();
                                        })),
                                    ),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .gap_2()
                            .children(tips.into_iter().map(|(icon, key_label, desc)| {
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(28.0))
                                            .h(px(28.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded_sm()
                                            .bg(p.bg_elevated)
                                            .child(d2_icon(icon, 14.0, p.accent)),
                                    )
                                    .child(
                                        v_flex()
                                            .flex_1()
                                            .gap_0p5()
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_xs()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.text_primary)
                                                    .child(key_label),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(p.text_secondary)
                                                    .child(desc),
                                            ),
                                    )
                            })),
                    )
                    .child(
                        h_flex()
                            .pt_2()
                            .justify_end()
                            .gap_2()
                            .child(
                                toolbar_btn("ob-continue", "arrow-right", "Get Started", true, true, p)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.dismiss_onboarding(cx);
                                    })),
                            ),
                    ),
            )
    }
}
