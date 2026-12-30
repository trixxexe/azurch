use crate::settings::AzurchSettings;
use crate::state::{
    ContextMenuState, DateFilter, DriveStat, FileClipboard, FileOpModalKind, FmPane, Page,
    QuickAccessItem, ResultRow, SearchTab, SizeFilter, ToastMessage, UndoAction, UpdateInfo,
    ViewMode,
};
use crate::theme::{AzurchPalette, PanelAnimator, UI_FONT};
use azurch_core::content_search::ContentMatch;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use azurch_core::AzurchEngine;
use azurch_win32::{HotkeyAction, LockingProcess, TrayAction};
use crossbeam_channel::Receiver;
use gpui_kit::component::{
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::BTreeSet;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

pub struct AzurchApp {
    pub(crate) engine: Arc<AzurchEngine>,
    pub(crate) settings: AzurchSettings,
    pub(crate) palette: AzurchPalette,
    pub(crate) page: Page,
    pub(crate) view_mode: ViewMode,
    pub(crate) tabs: Vec<SearchTab>,
    pub(crate) active_tab: usize,
    pub(crate) search_input: Entity<InputState>,
    pub(crate) excl_input: Entity<InputState>,
    pub(crate) fm_modal_input: Entity<InputState>,
    pub(crate) fm_path_input: Entity<InputState>,
    pub(crate) bulk_find_input: Entity<InputState>,
    pub(crate) bulk_replace_input: Entity<InputState>,
    pub(crate) bulk_prefix_input: Entity<InputState>,
    pub(crate) bulk_suffix_input: Entity<InputState>,
    pub(crate) bulk_sequential: bool,
    pub(crate) fm_editing_path: bool,
    pub(crate) raw_query: String,
    pub(crate) preset: FilterPreset,
    pub(crate) date_filter: DateFilter,
    pub(crate) size_filter: SizeFilter,
    pub(crate) folder_scope: Option<String>,
    pub(crate) drive_filter: Option<String>,
    pub(crate) fm_panes: [FmPane; 2],
    pub(crate) fm_active_pane: usize,
    pub(crate) fm_dual_pane: bool,
    pub(crate) fm_clipboard: Option<FileClipboard>,
    pub(crate) fm_undo_stack: Vec<UndoAction>,
    pub(crate) fm_modal: Option<FileOpModalKind>,
    pub(crate) context_menu: Option<ContextMenuState>,
    pub(crate) ctx_menu_anim: PanelAnimator,
    pub(crate) confirm_kill_pid: Option<(u32, String)>,
    pub(crate) quick_access: Vec<QuickAccessItem>,
    pub(crate) drive_stats: Vec<DriveStat>,
    pub(crate) toast: Option<ToastMessage>,
    pub(crate) toast_anim: PanelAnimator,
    pub(crate) sidebar_anim: PanelAnimator,
    pub(crate) quick_look_anim: PanelAnimator,
    pub(crate) suggest_anim: PanelAnimator,
    pub(crate) selected_set: BTreeSet<usize>,
    pub(crate) selection_anchor: Option<usize>,
    pub(crate) preview_dir_size: Option<u64>,
    pub(crate) preview_image_dims: Option<(u32, u32)>,
    pub(crate) dir_size_gen: u64,
    pub(crate) sort_col: SortColumn,
    pub(crate) sort_dir: SortDirection,
    pub(crate) show_suggest: bool,
    pub(crate) quick_look_open: bool,
    pub(crate) startup_enabled: bool,
    pub(crate) is_elevated: bool,
    pub(crate) update_status: Option<String>,
    pub(crate) update_url: Option<String>,
    pub(crate) update_checking: bool,
    pub(crate) available_update: Option<UpdateInfo>,
    pub(crate) update_banner_dismissed: bool,
    pub(crate) updating_now: bool,
    pub(crate) onboarding_open: bool,
    pub(crate) onboarding_anim: PanelAnimator,
    pub(crate) results: Vec<ResultRow>,
    pub(crate) total_matched: usize,
    pub(crate) query_elapsed_us: u64,
    pub(crate) content_matches: Vec<ContentMatch>,
    pub(crate) content_elapsed_ms: u64,
    pub(crate) content_searching: bool,
    pub(crate) content_search_gen: u64,
    pub(crate) search_gen: u64,
    pub(crate) preview_gen: u64,
    pub(crate) hash_gen: Arc<AtomicU64>,
    pub(crate) locks_gen: u64,
    pub(crate) pinned_gen: u64,
    pub(crate) cached_active_count: usize,
    pub(crate) cached_mem_bytes: usize,
    pub(crate) cached_volumes: Vec<azurch_core::index::VolumeInfo>,
    pub(crate) selected_idx: Option<usize>,
    pub(crate) preview_text: Option<String>,
    pub(crate) preview_sha256: Option<String>,
    pub(crate) preview_locks: Option<Vec<LockingProcess>>,
    pub(crate) preview_anim: PanelAnimator,
    pub(crate) dragging_splitter: bool,
    pub(crate) drag_start_x: f32,
    pub(crate) drag_start_w: f32,
    pub(crate) indexing_active: bool,
    pub(crate) status_note: String,
    pub(crate) list_scroll: UniformListScrollHandle,
    pub(crate) hotkey_rx: Receiver<HotkeyAction>,
    pub(crate) tray_rx: Receiver<TrayAction>,
    _subscriptions: Vec<Subscription>,
}

impl AzurchApp {
    pub fn new(
        engine: Arc<AzurchEngine>,
        settings: AzurchSettings,
        hotkey_rx: Receiver<HotkeyAction>,
        tray_rx: Receiver<TrayAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let palette = AzurchPalette::for_theme_with(
            settings.theme,
            settings.backdrop,
            settings.use_system_accent,
        );
        window.set_rem_size(px(16.0 * (settings.ui_scale as f32 / 100.0)));

        let search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search files, ext:rs, size:>10mb, dm:today, content:\"text\"...")
        });
        let excl_input = cx.new(|cx| InputState::new(window, cx).placeholder("Folder or file name"));

        let sub = cx.subscribe_in(
            &search_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if let InputEvent::Change = event {
                    this.raw_query = this.search_input.read(cx).value().to_string();
                    if this.page != Page::Search {
                        this.page = Page::Search;
                    }
                    this.sync_active_tab();
                    this.run_search(true, cx);
                }
            },
        );

        let excl_sub = cx.subscribe_in(
            &excl_input,
            window,
            |this, _state, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_exclusion_from_input(window, cx);
                }
            },
        );

        let fm_modal_input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter name..."));
        let fm_modal_sub = cx.subscribe_in(
            &fm_modal_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.fm_submit_modal(cx);
                }
            },
        );

        let fm_path_input = cx.new(|cx| InputState::new(window, cx).placeholder("Enter path..."));
        let bulk_find_input = cx.new(|cx| InputState::new(window, cx).placeholder("Find..."));
        let bulk_replace_input = cx.new(|cx| InputState::new(window, cx).placeholder("Replace..."));
        let bulk_prefix_input = cx.new(|cx| InputState::new(window, cx).placeholder("Prefix..."));
        let bulk_suffix_input = cx.new(|cx| InputState::new(window, cx).placeholder("Suffix..."));
        let bulk_subs: Vec<Subscription> = [
            &bulk_find_input,
            &bulk_replace_input,
            &bulk_prefix_input,
            &bulk_suffix_input,
        ]
        .into_iter()
        .map(|inp| {
            cx.subscribe_in(inp, window, |this, _state, event: &InputEvent, _window, cx| {
                match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { .. } => this.fm_submit_modal(cx),
                    _ => {}
                }
            })
        })
        .collect();
        let fm_path_sub = cx.subscribe_in(
            &fm_path_input,
            window,
            |this, _state, event: &InputEvent, _window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let target = this.fm_path_input.read(cx).value().trim().to_string();
                    this.fm_editing_path = false;
                    if !target.is_empty() {
                        this.fm_navigate(this.fm_active_pane, target, true, cx);
                    } else {
                        cx.notify();
                    }
                }
            },
        );

        let roots = azurch_core::file_ops::list_available_roots();
        let mut quick_access = Vec::new();
        for (label, icon, dir_opt) in [
            ("Desktop", "monitor", dirs::desktop_dir()),
            ("Downloads", "download", dirs::download_dir()),
            ("Documents", "file-text", dirs::document_dir()),
            ("Pictures", "image", dirs::picture_dir()),
            ("Videos", "video", dirs::video_dir()),
        ] {
            if let Some(p) = dir_opt
                && p.exists()
            {
                quick_access.push(QuickAccessItem {
                    label,
                    icon,
                    path: p.to_string_lossy().into_owned(),
                });
            }
        }
        let drive_stats: Vec<DriveStat> = roots
            .iter()
            .map(|r| {
                let (free_bytes, total_bytes) =
                    azurch_win32::get_drive_space(r).unwrap_or((0, 0));
                DriveStat {
                    root: r.clone(),
                    free_bytes,
                    total_bytes,
                }
            })
            .collect();
        let default_dir0 = dirs::home_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .or_else(|| roots.first().cloned())
            .unwrap_or_else(|| ".".to_string());
        let default_dir1 = roots
            .get(1)
            .cloned()
            .unwrap_or_else(|| default_dir0.clone());

        search_input.update(cx, |state, cx| state.focus(window, cx));
        let initial_preview_w = if settings.show_preview {
            settings.preview_width
        } else {
            0.0
        };
        let initial_sidebar_w = if settings.sidebar_collapsed {
            48.0
        } else {
            168.0
        };
        let startup_enabled = azurch_win32::is_startup_enabled();
        let is_elevated = azurch_win32::is_elevated();
        let onboarding_open = !settings.onboarding_done;
        let onboarding_anim = PanelAnimator::new(if onboarding_open { 1.0 } else { 0.0 });

        let mut subscriptions = vec![sub, excl_sub, fm_modal_sub, fm_path_sub];
        subscriptions.extend(bulk_subs);

        let mut app = Self {
            engine,
            settings,
            palette,
            page: Page::Search,
            view_mode: ViewMode::List,
            tabs: vec![SearchTab::default()],
            active_tab: 0,
            search_input,
            excl_input,
            fm_modal_input,
            fm_path_input,
            bulk_find_input,
            bulk_replace_input,
            bulk_prefix_input,
            bulk_suffix_input,
            bulk_sequential: false,
            fm_editing_path: false,
            raw_query: String::new(),
            preset: FilterPreset::All,
            date_filter: DateFilter::Any,
            size_filter: SizeFilter::Any,
            folder_scope: None,
            drive_filter: None,
            fm_panes: [FmPane::new(default_dir0), FmPane::new(default_dir1)],
            fm_active_pane: 0,
            fm_dual_pane: false,
            fm_clipboard: None,
            fm_undo_stack: Vec::new(),
            fm_modal: None,
            context_menu: None,
            ctx_menu_anim: PanelAnimator::new(0.0),
            confirm_kill_pid: None,
            quick_access,
            drive_stats,
            toast: None,
            toast_anim: PanelAnimator::new(0.0),
            sidebar_anim: PanelAnimator::new(initial_sidebar_w),
            quick_look_anim: PanelAnimator::new(0.0),
            suggest_anim: PanelAnimator::new(0.0),
            selected_set: BTreeSet::new(),
            selection_anchor: None,
            preview_dir_size: None,
            preview_image_dims: None,
            dir_size_gen: 0,
            sort_col: SortColumn::Relevance,
            sort_dir: SortDirection::Desc,
            show_suggest: false,
            quick_look_open: false,
            startup_enabled,
            is_elevated,
            update_status: None,
            update_url: None,
            update_checking: false,
            available_update: None,
            update_banner_dismissed: false,
            updating_now: false,
            onboarding_open,
            onboarding_anim,
            results: Vec::new(),
            total_matched: 0,
            query_elapsed_us: 0,
            content_matches: Vec::new(),
            content_elapsed_ms: 0,
            content_searching: false,
            content_search_gen: 0,
            search_gen: 0,
            preview_gen: 0,
            hash_gen: Arc::new(AtomicU64::new(0)),
            locks_gen: 0,
            pinned_gen: 0,
            cached_active_count: 0,
            cached_mem_bytes: 0,
            cached_volumes: Vec::new(),
            selected_idx: None,
            preview_text: None,
            preview_sha256: None,
            preview_locks: None,
            preview_anim: PanelAnimator::new(initial_preview_w),
            dragging_splitter: false,
            drag_start_x: 0.0,
            drag_start_w: initial_preview_w,
            indexing_active: true,
            status_note: "Indexing...".to_string(),
            list_scroll: UniformListScrollHandle::new(),
            hotkey_rx,
            tray_rx,
            _subscriptions: subscriptions,
        };

        app.run_search(true, cx);
        app.spawn_event_poller(window, cx);
        app.spawn_startup_update_check(cx);
        app
    }

    fn spawn_startup_update_check(&self, cx: &mut Context<Self>) {
        if !self.settings.auto_check_updates {
            return;
        }
        let now = chrono::Utc::now().timestamp();
        if now.saturating_sub(self.settings.last_update_check) < 86_400 {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(3))
                .await;
            let res = cx
                .background_executor()
                .spawn(async move { azurch_win32::check_latest_github_release("trixxexe/azurch") })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.settings.last_update_check = chrono::Utc::now().timestamp();
                app.settings.save();
                if let Ok(Some((tag, html_url))) = res {
                    let cur = format!("v{}", env!("CARGO_PKG_VERSION"));
                    if tag != cur {
                        app.available_update = Some(UpdateInfo {
                            tag: tag.clone(),
                            html_url: html_url.clone(),
                        });
                        app.update_status = Some(format!("Update available: {tag}"));
                        app.update_url = Some(html_url);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn install_update_now(&mut self, cx: &mut Context<Self>) {
        let Some(upd) = self.available_update.clone() else {
            return;
        };
        if self.updating_now {
            return;
        }
        self.updating_now = true;
        self.show_toast(format!("Downloading Azurch {}...", upd.tag), false, cx);
        cx.spawn(async move |this, cx| {
            let tag = upd.tag.clone();
            let fallback_url = upd.html_url.clone();
            let res = cx
                .background_executor()
                .spawn(async move {
                    let exe = azurch_win32::download_and_verify_update("trixxexe/azurch", &tag)?;
                    azurch_win32::launch_silent_installer(&exe)?;
                    Ok::<(), anyhow::Error>(())
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.updating_now = false;
                match res {
                    Ok(()) => {
                        cx.quit();
                    }
                    Err(e) => {
                        app.show_toast(
                            format!("Auto-update failed ({e}); opening release page"),
                            true,
                            cx,
                        );
                        let _ = azurch_win32::open_url(&fallback_url);
                    }
                }
            });
        })
        .detach();
    }

}

impl Render for AzurchApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.preview_anim.tick()
            || self.sidebar_anim.tick()
            || self.quick_look_anim.tick()
            || self.suggest_anim.tick()
            || self.toast_anim.tick()
            || self.ctx_menu_anim.tick()
            || self.onboarding_anim.tick()
        {
            window.request_animation_frame();
        }
        let p = self.palette;
        v_flex()
            .size_full()
            .relative()
            .font_family(UI_FONT)
            .bg(p.bg_base)
            .text_color(p.text_primary)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if this.dragging_splitter {
                    let delta = this.drag_start_x - f32::from(ev.position.x);
                    let next_w = (this.drag_start_w + delta).clamp(256.0, 640.0);
                    this.settings.preview_width = next_w;
                    this.preview_anim = PanelAnimator::new(next_w);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_splitter {
                        this.dragging_splitter = false;
                        this.settings.save();
                        cx.notify();
                    }
                }),
            )
            .child(self.render_header(cx))
            .when_some(
                self.available_update
                    .as_ref()
                    .filter(|_| !self.update_banner_dismissed),
                |el, upd| {
                    let tag = upd.tag.clone();
                    let url = upd.html_url.clone();
                    el.child(
                        h_flex()
                            .w_full()
                            .h(px(32.0))
                            .px_4()
                            .gap_2()
                            .items_center()
                            .justify_between()
                            .bg(p.bg_elevated)
                            .border_b_1()
                            .border_color(p.accent)
                            .text_xs()
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text_primary)
                                    .child(format!("Azurch {tag} is available")),
                            )
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        crate::widgets::toolbar_btn(
                                            "upd-now",
                                            "download",
                                            if self.updating_now {
                                                "Updating..."
                                            } else {
                                                "Update Now"
                                            },
                                            true,
                                            true,
                                            p,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.install_update_now(cx);
                                        })),
                                    )
                                    .child(
                                        crate::widgets::toolbar_btn(
                                            "upd-notes",
                                            "external-link",
                                            "Release Notes",
                                            false,
                                            false,
                                            p,
                                        )
                                        .on_click(cx.listener(move |_, _, _, _| {
                                            let _ = azurch_win32::open_url(&url);
                                        })),
                                    )
                                    .child(
                                        crate::widgets::icon_btn("upd-dismiss", "x", false, p)
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.update_banner_dismissed = true;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                },
            )
            .child(self.render_tabs_bar(cx))
            .child(
                h_flex()
                    .flex_1()
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(if self.page == Page::Settings {
                        self.render_settings_page(cx).into_any_element()
                    } else if self.page == Page::Files {
                        self.render_files_page(cx).into_any_element()
                    } else {
                        v_flex()
                            .flex_1()
                            .h_full()
                            .overflow_hidden()
                            .child(self.render_search_bar(cx))
                            .child(
                                h_flex()
                                    .flex_1()
                                    .w_full()
                                    .overflow_hidden()
                                    .child(if self.view_mode == ViewMode::MediaGrid {
                                        self.render_media_grid(cx).into_any_element()
                                    } else {
                                        self.render_results_table(cx).into_any_element()
                                    })
                                    .when(self.preview_anim.value > 1.0, |el| {
                                        el.child(self.render_splitter(cx))
                                            .child(self.render_preview_pane(cx))
                                    }),
                            )
                            .into_any_element()
                    }),
            )
            .child(self.render_footer())
            .when(self.onboarding_open || self.onboarding_anim.value > 0.02, |el| {
                el.child(self.render_onboarding_modal(cx))
            })
            .when(self.quick_look_open || self.quick_look_anim.value > 0.02, |el| {
                el.child(self.render_quick_look_modal(cx))
            })
            .when(self.fm_modal.is_some(), |el| {
                el.child(self.render_fm_modal(cx))
            })
            .when(self.context_menu.is_some(), |el| {
                el.child(self.render_context_menu(window, cx))
            })
            .when_some(self.toast.as_ref(), |el, toast| {
                let alpha = self.toast_anim.value.clamp(0.0, 1.0);
                el.child(
                    div()
                        .absolute()
                        .bottom(px(28.0 + 8.0 * alpha))
                        .right(px(16.0))
                        .opacity(alpha)
                        .px_3()
                        .py_2()
                        .rounded_sm()
                        .bg(p.bg_elevated)
                        .border_1()
                        .border_color(if toast.is_error {
                            p.text_primary
                        } else {
                            p.accent
                        })
                        .text_xs()
                        .text_color(p.text_primary)
                        .child(toast.text.clone()),
                )
            })
    }
}
