use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::{FileClipboard, FileOpModalKind};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_context_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let Some(menu) = self.context_menu.clone() else {
            return div().id("ctx-empty").into_any_element();
        };

        let is_pinned = self.settings.is_pinned(&menu.path);
        let has_clip = self.fm_clipboard.is_some();
        let left_px = menu.x.max(8.0);
        let top_px = menu.y.max(8.0);

        let item = |id: &'static str, icon: &'static str, label: &'static str| {
            h_flex()
                .id(id)
                .w_full()
                .h(px(28.0))
                .px_3()
                .gap_2()
                .items_center()
                .rounded_sm()
                .cursor_pointer()
                .text_xs()
                .text_color(p.text_primary)
                .hover(|s| s.bg(p.bg_elevated))
                .child(d2_icon(icon, 13.0, p.text_secondary))
                .child(label)
        };

        div()
            .id("ctx-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| {
                    this.context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                v_flex()
                    .id("ctx-card")
                    .absolute()
                    .left(px(left_px))
                    .top(px(top_px))
                    .w(px(212.0))
                    .p_1()
                    .rounded_sm()
                    .bg(p.bg_surface)
                    .border_1()
                    .border_color(p.border_subtle)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .child(item("ctx-open", "external-link", "Open").on_click(cx.listener(
                        {
                            let path = menu.path.clone();
                            let is_dir = menu.is_dir;
                            let from_fm = menu.from_fm;
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                if is_dir && from_fm {
                                    this.fm_navigate(this.fm_active_pane, path.clone(), true, cx);
                                } else {
                                    let _ = azurch_win32::open_file(&path);
                                    cx.notify();
                                }
                            }
                        },
                    )))
                    .child(item("ctx-browse", "folder-open", "Browse in Files").on_click(
                        cx.listener({
                            let dir = if menu.is_dir {
                                menu.path.clone()
                            } else {
                                menu.parent_path.clone()
                            };
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                if !dir.is_empty() {
                                    this.browse_folder_in_fm(dir.clone(), cx);
                                }
                            }
                        }),
                    ))
                    .child(item("ctx-reveal", "folder", "Reveal in Explorer").on_click(
                        cx.listener({
                            let path = menu.path.clone();
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                let _ = azurch_win32::open_containing_folder(&path);
                                cx.notify();
                            }
                        }),
                    ))
                    .child(item("ctx-term", "terminal", "Open in Terminal").on_click(
                        cx.listener({
                            let path = menu.path.clone();
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                let _ = azurch_win32::open_in_terminal(&path);
                                cx.notify();
                            }
                        }),
                    ))
                    .child(div().h(px(1.0)).my_1().bg(p.border_subtle))
                    .child(item("ctx-copypath", "copy", "Copy Path").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                            this.show_toast(format!("Copied path for {name}"), false, cx);
                        }
                    })))
                    .child(item("ctx-rename", "file-code", "Rename").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        move |this, _, window, cx| {
                            this.context_menu = None;
                            this.fm_open_modal(
                                FileOpModalKind::Rename {
                                    target_path: path.clone(),
                                    orig_name: name.clone(),
                                },
                                window,
                                cx,
                            );
                        }
                    })))
                    .child(item("ctx-copy", "copy", "Copy").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.fm_clipboard = Some(FileClipboard {
                                path: path.clone(),
                                is_cut: false,
                            });
                            this.show_toast(format!("Copied \"{name}\""), false, cx);
                        }
                    })))
                    .child(item("ctx-cut", "external-link", "Cut").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.fm_clipboard = Some(FileClipboard {
                                path: path.clone(),
                                is_cut: true,
                            });
                            this.show_toast(format!("Cut \"{name}\""), false, cx);
                        }
                    })))
                    .when(has_clip, |el| {
                        el.child(item("ctx-paste", "save", "Paste Here").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                this.fm_paste(cx);
                            },
                        )))
                    })
                    .child(div().h(px(1.0)).my_1().bg(p.border_subtle))
                    .child(
                        item(
                            "ctx-pin",
                            "pin",
                            if is_pinned { "Unpin" } else { "Pin" },
                        )
                        .on_click(cx.listener({
                            let path = menu.path.clone();
                            let name = menu.name.clone();
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                let pinned = this.settings.toggle_pin(&path);
                                this.settings.save();
                                this.show_toast(
                                    if pinned {
                                        format!("Pinned {name}")
                                    } else {
                                        format!("Unpinned {name}")
                                    },
                                    false,
                                    cx,
                                );
                            }
                        })),
                    )
                    .child(item("ctx-props", "info", "Properties").on_click(cx.listener({
                        let path = menu.path.clone();
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            let _ = azurch_win32::show_file_properties(&path);
                            cx.notify();
                        }
                    })))
                    .child(item("ctx-locks", "lock", "Check Locks").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.check_selected_locks(cx);
                        },
                    )))
                    .child(div().h(px(1.0)).my_1().bg(p.border_subtle))
                    .child(item("ctx-trash", "trash", "Move to Trash").on_click(cx.listener(
                        {
                            let from_fm = menu.from_fm;
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                if from_fm {
                                    this.fm_trash_selected(cx);
                                } else {
                                    this.trash_selected(cx);
                                }
                            }
                        },
                    ))),
            )
            .into_any_element()
    }
}
