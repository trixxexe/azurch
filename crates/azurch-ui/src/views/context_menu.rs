use crate::app::AzurchApp;
use crate::icons::d2_icon;
use crate::state::{FileClipboard, FileOpModalKind};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AzurchApp {
    pub(crate) fn render_context_menu(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = self.palette;
        let Some(menu) = self.context_menu.clone() else {
            return div().id("ctx-empty").into_any_element();
        };

        let is_pinned = self.settings.is_pinned(&menu.path);
        let has_clip = self.fm_clipboard.is_some();
        let ext = std::path::Path::new(&menu.path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let is_img = !menu.is_dir && crate::state::is_image_ext(&ext);
        let is_zip = !menu.is_dir && matches!(ext.as_str(), "zip" | "tar" | "gz" | "7z" | "rar");
        let alpha = self.ctx_menu_anim.value.clamp(0.0, 1.0);
        let vp = window.viewport_size();
        let vp_w = f32::from(vp.width).max(320.0);
        let vp_h = f32::from(vp.height).max(240.0);
        let menu_w = 216.0;
        let est_h = 440.0;
        let left_px = menu.x.clamp(8.0, (vp_w - menu_w - 8.0).max(8.0));
        let top_px = menu.y.clamp(8.0, (vp_h - est_h - 8.0).max(8.0));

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
                    .opacity(alpha)
                    .w(px(216.0))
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
                    .on_mouse_up(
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
                    .when(!menu.is_dir, |el| {
                        let path = menu.path.clone();
                        el.child(item("ctx-openwith", "external-link", "Open With...").on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                let _ = azurch_win32::open_with_dialog(&path);
                                cx.notify();
                            }),
                        ))
                    })
                    .when(is_img, |el| {
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        el.child(item("ctx-copyimg", "image", "Copy Image").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                let p_clone = path.clone();
                                let n_clone = name.clone();
                                cx.spawn(async move |this, cx| {
                                    let res = cx
                                        .background_executor()
                                        .spawn(async move {
                                            azurch_win32::copy_image_to_clipboard(&p_clone)
                                        })
                                        .await;
                                    let _ = this.update(cx, |app, cx| match res {
                                        Ok(()) => app.show_toast(
                                            format!("Copied image {n_clone}"),
                                            false,
                                            cx,
                                        ),
                                        Err(e) => app.show_toast(
                                            format!("Copy image failed: {e}"),
                                            true,
                                            cx,
                                        ),
                                    });
                                })
                                .detach();
                            },
                        )))
                    })
                    .when(is_zip, |el| {
                        let path = menu.path.clone();
                        el.child(item("ctx-extract", "archive", "Extract Here").on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.fm_extract_path(path.clone(), cx);
                            }),
                        ))
                    })
                    .when(!is_zip, |el| {
                        let path = menu.path.clone();
                        el.child(item("ctx-zip", "archive", "Compress to ZIP").on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.context_menu = None;
                                this.fm_zip_path(path.clone(), cx);
                            }),
                        ))
                    })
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
                    .child(item("ctx-rename", "pencil", "Rename").on_click(cx.listener({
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
                        let from_fm = menu.from_fm;
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            if from_fm {
                                this.fm_copy_selected(cx);
                            } else if this.selected_set.len() > 1 {
                                let paths: Vec<String> = this
                                    .selected_set
                                    .iter()
                                    .filter_map(|&i| this.results.get(i))
                                    .map(|r| r.entry.full_path.clone())
                                    .collect();
                                let n = paths.len();
                                this.fm_clipboard = Some(FileClipboard {
                                    paths,
                                    is_cut: false,
                                });
                                this.show_toast(format!("Copied {n} items"), false, cx);
                            } else {
                                this.fm_clipboard = Some(FileClipboard {
                                    paths: vec![path.clone()],
                                    is_cut: false,
                                });
                                this.show_toast(format!("Copied \"{name}\""), false, cx);
                            }
                        }
                    })))
                    .child(item("ctx-cut", "scissors", "Cut").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        let from_fm = menu.from_fm;
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            if from_fm {
                                this.fm_cut_selected(cx);
                            } else if this.selected_set.len() > 1 {
                                let paths: Vec<String> = this
                                    .selected_set
                                    .iter()
                                    .filter_map(|&i| this.results.get(i))
                                    .map(|r| r.entry.full_path.clone())
                                    .collect();
                                let n = paths.len();
                                this.fm_clipboard = Some(FileClipboard {
                                    paths,
                                    is_cut: true,
                                });
                                this.show_toast(format!("Cut {n} items"), false, cx);
                            } else {
                                this.fm_clipboard = Some(FileClipboard {
                                    paths: vec![path.clone()],
                                    is_cut: true,
                                });
                                this.show_toast(format!("Cut \"{name}\""), false, cx);
                            }
                        }
                    })))
                    .when(has_clip, |el| {
                        let dst = if menu.is_dir {
                            menu.path.clone()
                        } else {
                            menu.parent_path.clone()
                        };
                        el.child(item("ctx-paste", "clipboard", "Paste Here").on_click(cx.listener(
                            move |this, _, _, cx| {
                                this.context_menu = None;
                                if !dst.is_empty() {
                                    this.fm_paste_into(dst.clone(), cx);
                                } else {
                                    this.fm_paste(cx);
                                }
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
                                if this.page == crate::state::Page::Pinned {
                                    this.load_pinned_results(false, cx);
                                }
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
                    .when(menu.from_fm && menu.is_dir, |el| {
                        el.child(
                            item("ctx-sizes", "hard-drive", "Calculate Folder Sizes").on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.context_menu = None;
                                    this.fm_calc_folder_sizes(cx);
                                }),
                            ),
                        )
                    })
                    .child(item("ctx-locks", "lock", "Check Locks").on_click(cx.listener({
                        let path = menu.path.clone();
                        let name = menu.name.clone();
                        let from_fm = menu.from_fm;
                        move |this, _, _, cx| {
                            this.context_menu = None;
                            this.check_locks_for_path(path.clone(), name.clone(), from_fm, cx);
                        }
                    })))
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
