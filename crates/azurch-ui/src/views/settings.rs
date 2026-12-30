use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::settings::{AzurchSettings, RowDensity, ThemeKind};
use crate::theme::{format_bytes, middle_truncate_path, MONO_FONT};
use crate::widgets::{section_label, seg_btn, toolbar_btn};
use gpui_kit::component::{h_flex, input::Input, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_settings_page(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let scales = [80u32, 90, 100, 110, 125, 140];
        let active_count = self.cached_active_count;
        let mem_bytes = self.cached_mem_bytes;
        let volumes = self.cached_volumes.clone();
        let cfg_path = middle_truncate_path(&AzurchSettings::config_path().display().to_string(), 72);

        div()
            .id("settings-scroll")
            .flex_1()
            .h_full()
            .overflow_y_scroll()
            .bg(p.bg_base)
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(768.0))
                    .p_6()
                    .child(
                        v_flex()
                            .pb_4()
                            .gap_1()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_primary)
                                    .child("Settings"),
                            )
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(p.text_muted)
                                    .child(cfg_path),
                            ),
                    )
                    .child(
                        v_flex()
                            .py_4()
                            .gap_3()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .child(section_label("Theme", p))
                            .child(h_flex().gap_2().flex_wrap().children(
                                ThemeKind::ALL.into_iter().enumerate().map(|(ix, kind)| {
                                    let active = self.settings.theme == kind;
                                    seg_btn(("theme-btn", ix), kind.label(), active, p).on_click(
                                        cx.listener(move |this, _, window, cx| {
                                            this.set_theme(kind, window, cx);
                                        }),
                                    )
                                }),
                            ))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(64.0))
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Backdrop"),
                                    )
                                    .child(h_flex().gap_1().flex_wrap().children(
                                        crate::settings::BackdropMode::ALL
                                            .into_iter()
                                            .enumerate()
                                            .map(|(ix, bm)| {
                                                let active = self.settings.backdrop == bm;
                                                seg_btn(("bd-btn", ix), bm.label(), active, p)
                                                    .on_click(cx.listener(
                                                        move |this, _, window, cx| {
                                                            this.set_backdrop(bm, window, cx);
                                                        },
                                                    ))
                                            }),
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(64.0))
                                            .text_xs()
                                            .text_color(p.text_muted)
                                            .child("Accent"),
                                    )
                                    .child(
                                        seg_btn(
                                            "sys-accent-toggle",
                                            if self.settings.use_system_accent {
                                                "Windows System Accent"
                                            } else {
                                                "Theme Default"
                                            },
                                            self.settings.use_system_accent,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.toggle_system_accent(window, cx);
                                        })),
                                    ),
                            ),
                    )
                    .child(
                        v_flex()
                            .py_4()
                            .gap_3()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .child(section_label("Layout", p))
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(div().w(px(64.0)).text_xs().text_color(p.text_muted).child("Scale"))
                                    .child(h_flex().gap_1().flex_wrap().children(
                                        scales.into_iter().enumerate().map(|(ix, sc)| {
                                            let active = self.settings.ui_scale == sc;
                                            seg_btn(("scale-btn", ix), format!("{sc}%"), active, p)
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.set_scale(sc, window, cx);
                                                    },
                                                ))
                                        }),
                                    )),
                            )
                            .child(
                                h_flex()
                                    .gap_3()
                                    .items_center()
                                    .child(div().w(px(64.0)).text_xs().text_color(p.text_muted).child("Density"))
                                    .child(h_flex().gap_1().flex_wrap().children(
                                        RowDensity::ALL.into_iter().enumerate().map(|(ix, d)| {
                                            let active = self.settings.density == d;
                                            seg_btn(("dens-btn", ix), d.label(), active, p)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.set_density(d, cx);
                                                }))
                                        }),
                                    )),
                            ),
                    )
                    .child(
                        v_flex()
                            .py_4()
                            .gap_3()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .child(section_label("Exclusions", p))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().flex_1().child(Input::new(&self.excl_input)))
                                    .child(
                                        toolbar_btn("excl-add", "plus", "Add", false, false, p)
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.add_exclusion_from_input(window, cx);
                                            })),
                                    ),
                            )
                            .child(h_flex().gap_2().flex_wrap().children(
                                self.settings.exclude_patterns.iter().enumerate().map(
                                    |(ix, pat)| {
                                        h_flex()
                                            .id(("rm-excl", ix))
                                            .h(px(24.0))
                                            .px_2()
                                            .gap_2()
                                            .items_center()
                                            .rounded_sm()
                                            .border_1()
                                            .border_color(p.border_subtle)
                                            .cursor_pointer()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(p.text_secondary)
                                            .hover(|s| s.bg(p.bg_elevated))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.remove_exclusion(ix, cx);
                                            }))
                                            .child(pat.clone())
                                            .child(d2_icon("x", 12.0, p.text_muted))
                                    },
                                ),
                            )),
                    )
                    .child(
                        v_flex()
                            .py_4()
                            .gap_3()
                            .border_b_1()
                            .border_color(p.border_subtle)
                            .child(
                                h_flex()
                                    .justify_between()
                                    .items_center()
                                    .child(section_label("Volumes", p))
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_right()
                                            .text_color(p.text_muted)
                                            .child(format!(
                                                "{active_count} items  {}",
                                                format_bytes(mem_bytes as u64)
                                            )),
                                    ),
                            )
                            .children(volumes.into_iter().map(|v| {
                                h_flex()
                                    .h(px(32.0))
                                    .justify_between()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .child(
                                        h_flex()
                                            .gap_2()
                                            .items_center()
                                            .child(d2_icon("hard-drive", 14.0, p.text_muted))
                                            .child(div().text_color(p.text_primary).child(v.label))
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_color(p.text_muted)
                                                    .child(v.root_path),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_right()
                                            .text_color(p.text_secondary)
                                            .child(if v.is_ntfs {
                                                format!(
                                                    "NTFS  {}  0x{:X}",
                                                    v.entry_count, v.usn_journal_id
                                                )
                                            } else {
                                                format!("FS  {}", v.entry_count)
                                            }),
                                    )
                            })),
                    )
                    .child(
                        v_flex()
                            .py_4()
                            .gap_3()
                            .child(section_label("System", p))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        toolbar_btn(
                                            "cfg-startup",
                                            "power",
                                            if self.startup_enabled {
                                                "Startup On"
                                            } else {
                                                "Startup Off"
                                            },
                                            self.startup_enabled,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let next = !this.startup_enabled;
                                            if azurch_win32::set_startup_enabled(next).is_ok() {
                                                this.startup_enabled = next;
                                                cx.notify();
                                            }
                                        })),
                                    )
                                    .child(
                                        toolbar_btn(
                                            "cfg-close-tray",
                                            "panel-right",
                                            if self.settings.close_to_tray {
                                                "Close to Tray On"
                                            } else {
                                                "Close to Tray Off"
                                            },
                                            self.settings.close_to_tray,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.close_to_tray =
                                                !this.settings.close_to_tray;
                                            this.settings.save();
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        toolbar_btn("cfg-reindex", "refresh-cw", "Rebuild", false, false, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.rebuild_index_now(cx);
                                        })),
                                    )
                                    .child(
                                        toolbar_btn("cfg-save-snap", "save", "Save Snapshot", false, false, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            let eng = std::sync::Arc::clone(&this.engine);
                                            this.status_note = "Saving snapshot...".to_string();
                                            cx.notify();
                                            cx.spawn(async move |this, cx| {
                                                cx.background_executor()
                                                    .spawn(async move {
                                                        eng.save_snapshot_now();
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.status_note = "Snapshot saved".to_string();
                                                    cx.notify();
                                                });
                                            })
                                            .detach();
                                        })),
                                    )
                                    .child(
                                        toolbar_btn("cfg-clear-hist", "trash", "Clear History", false, false, p)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.recent_queries.clear();
                                            this.settings.frecency.clear();
                                            this.settings.save();
                                            this.status_note = "History cleared".to_string();
                                            cx.notify();
                                        })),
                                    )
                                    .when(!self.is_elevated, |el| {
                                        el.child(
                                            toolbar_btn(
                                                "cfg-relaunch-admin",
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
                                        )
                                    })
                                    .child(
                                        toolbar_btn(
                                            "cfg-check-update",
                                            "refresh-cw",
                                            if self.update_checking {
                                                "Checking..."
                                            } else {
                                                "Check for Updates"
                                            },
                                            false,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if this.update_checking {
                                                return;
                                            }
                                            this.update_checking = true;
                                            this.update_status = Some("Checking GitHub Releases...".into());
                                            cx.notify();
                                            cx.spawn(async move |this, cx| {
                                                let res = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        azurch_win32::check_latest_github_release(
                                                            "trixxexe/azurch",
                                                        )
                                                    })
                                                    .await;
                                                let _ = this.update(cx, |app, cx| {
                                                    app.update_checking = false;
                                                    match res {
                                                        Ok(Some((tag, url))) => {
                                                            let cur = format!(
                                                                "v{}",
                                                                env!("CARGO_PKG_VERSION")
                                                            );
                                                            if tag == cur {
                                                                app.update_status = Some(format!(
                                                                    "Up to date ({cur})"
                                                                ));
                                                                app.update_url = None;
                                                                app.available_update = None;
                                                            } else {
                                                                app.update_status = Some(format!(
                                                                    "Update available: {tag}"
                                                                ));
                                                                app.update_url = Some(url.clone());
                                                                app.available_update = Some(
                                                                    crate::state::UpdateInfo {
                                                                        tag,
                                                                        html_url: url,
                                                                    },
                                                                );
                                                                app.update_banner_dismissed = false;
                                                            }
                                                        }
                                                        Ok(None) => {
                                                            app.update_status = Some(
                                                                "No release info found".into(),
                                                            );
                                                        }
                                                        Err(e) => {
                                                            app.update_status = Some(format!(
                                                                "Update check failed: {e}"
                                                            ));
                                                        }
                                                    }
                                                    cx.notify();
                                                });
                                            })
                                            .detach();
                                        })),
                                    )
                                    .child(
                                        toolbar_btn(
                                            "cfg-auto-update",
                                            "download",
                                            if self.settings.auto_check_updates {
                                                "Auto-Update On"
                                            } else {
                                                "Auto-Update Off"
                                            },
                                            self.settings.auto_check_updates,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.settings.auto_check_updates =
                                                !this.settings.auto_check_updates;
                                            this.settings.save();
                                            cx.notify();
                                        })),
                                    )
                                    .child(
                                        toolbar_btn(
                                            "cfg-quick-guide",
                                            "circle-question-mark",
                                            "Quick Guide",
                                            false,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.open_onboarding(cx);
                                        })),
                                    )
                                    .child(
                                        toolbar_btn("cfg-quit", "x", "Quit Azurch", false, false, p)
                                            .on_click(cx.listener(|_, _, _, cx| {
                                                cx.quit();
                                            })),
                                    ),
                            )
                            .when_some(self.update_status.as_ref(), |el, st| {
                                let url_opt = self.update_url.clone();
                                el.child(
                                    h_flex()
                                        .gap_2()
                                        .items_center()
                                        .text_xs()
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_color(if url_opt.is_some() {
                                                    p.accent
                                                } else {
                                                    p.text_secondary
                                                })
                                                .child(st.clone()),
                                        )
                                        .when_some(url_opt, |el, url| {
                                            el.child(
                                                toolbar_btn(
                                                    "cfg-open-release",
                                                    "external-link",
                                                    "Download",
                                                    true,
                                                    true,
                                                    p,
                                                )
                                                .on_click(cx.listener(move |_, _, _, _| {
                                                    let _ = azurch_win32::open_url(&url);
                                                })),
                                            )
                                        }),
                                )
                            }),
                    ),
            )
    }
}
