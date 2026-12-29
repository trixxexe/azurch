use crate::settings::AzurchSettings;
use crate::state::{
    DriveStat, FileClipboard, FileOpModalKind, FmPane, Page, ResultRow, SearchTab, ToastMessage,
    ViewMode,
};
use crate::theme::{AzurchPalette, PanelAnimator, UI_FONT};
use azurch_core::content_search::ContentMatch;
use azurch_core::query::{FilterPreset, SortColumn, SortDirection};
use azurch_core::AzurchEngine;
use azurch_win32::{HotkeyAction, LockingProcess};
use crossbeam_channel::Receiver;
use gpui_kit::component::{
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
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
    pub(crate) raw_query: String,
    pub(crate) preset: FilterPreset,
    pub(crate) folder_scope: Option<String>,
    pub(crate) drive_filter: Option<String>,
    pub(crate) fm_panes: [FmPane; 2],
    pub(crate) fm_active_pane: usize,
    pub(crate) fm_dual_pane: bool,
    pub(crate) fm_clipboard: Option<FileClipboard>,
    pub(crate) fm_modal: Option<FileOpModalKind>,
    pub(crate) drive_stats: Vec<DriveStat>,
    pub(crate) toast: Option<ToastMessage>,
    pub(crate) sort_col: SortColumn,
    pub(crate) sort_dir: SortDirection,
    pub(crate) show_suggest: bool,
    pub(crate) quick_look_open: bool,
    pub(crate) startup_enabled: bool,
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
    _subscriptions: Vec<Subscription>,
}

impl AzurchApp {
    pub fn new(
        engine: Arc<AzurchEngine>,
        settings: AzurchSettings,
        hotkey_rx: Receiver<HotkeyAction>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let palette = AzurchPalette::for_theme(settings.theme);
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

        let roots = azurch_core::file_ops::list_available_roots();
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
        let startup_enabled = azurch_win32::is_startup_enabled();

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
            raw_query: String::new(),
            preset: FilterPreset::All,
            folder_scope: None,
            drive_filter: None,
            fm_panes: [FmPane::new(default_dir0), FmPane::new(default_dir1)],
            fm_active_pane: 0,
            fm_dual_pane: false,
            fm_clipboard: None,
            fm_modal: None,
            drive_stats,
            toast: None,
            sort_col: SortColumn::Relevance,
            sort_dir: SortDirection::Desc,
            show_suggest: false,
            quick_look_open: false,
            startup_enabled,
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
            _subscriptions: vec![sub, excl_sub, fm_modal_sub],
        };

        app.run_search(true, cx);
        app.spawn_event_poller(window, cx);
        app
    }

}

impl Render for AzurchApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.preview_anim.tick() {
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
            .when(self.quick_look_open, |el| {
                el.child(self.render_quick_look_modal(cx))
            })
            .when(self.fm_modal.is_some(), |el| {
                el.child(self.render_fm_modal(cx))
            })
            .when_some(self.toast.as_ref(), |el, toast| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(36.0))
                        .right(px(16.0))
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
