use crate::app::AzurchApp;
use crate::state::Page;
use gpui_kit::{Context, Focusable, KeyDownEvent, Window};

impl AzurchApp {
    pub(crate) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control;
        let shift = event.keystroke.modifiers.shift;

        if key == "escape" && self.onboarding_open {
            self.dismiss_onboarding(cx);
            return;
        }
        if key == "escape" && self.context_menu.is_some() {
            self.context_menu = None;
            cx.notify();
            return;
        }
        if key == "escape" && self.fm_editing_path {
            self.fm_editing_path = false;
            cx.notify();
            return;
        }
        if key == "escape" && self.fm_modal.is_some() {
            self.fm_close_modal(cx);
            return;
        }
        if self.fm_modal.is_some() || self.fm_editing_path {
            return;
        }

        if self.page == Page::Files {
            if ctrl && key.eq_ignore_ascii_case("a") {
                return self.fm_select_all(cx);
            }
            if ctrl && shift && key.eq_ignore_ascii_case("n") {
                return self.fm_open_modal(crate::state::FileOpModalKind::NewFolder, window, cx);
            }
            if ctrl && key.eq_ignore_ascii_case("d") {
                self.fm_dual_pane = !self.fm_dual_pane;
                if self.fm_dual_pane {
                    let dir1 = self.fm_panes[1].current_dir.clone();
                    self.fm_navigate(1, dir1, false, cx);
                } else {
                    self.fm_active_pane = 0;
                }
                cx.notify();
                return;
            }
            if ctrl && key.eq_ignore_ascii_case("z") {
                return self.fm_undo(cx);
            }
            if ctrl && key.eq_ignore_ascii_case("c") {
                return self.fm_copy_selected(cx);
            }
            if ctrl && key.eq_ignore_ascii_case("x") {
                return self.fm_cut_selected(cx);
            }
            if ctrl && key.eq_ignore_ascii_case("v") {
                return self.fm_paste(cx);
            }
            match key {
                "f2" => return self.fm_open_rename_selected(window, cx),
                "delete" => return self.fm_trash_selected(cx),
                "backspace" => return self.fm_go_up(cx),
                "right" if event.keystroke.modifiers.alt => return self.fm_go_forward(cx),
                "left" if event.keystroke.modifiers.alt => return self.fm_go_back(cx),
                "down" => {
                    let idx = self.fm_active_pane;
                    let len = self.fm_panes[idx].entries.len();
                    if len > 0 {
                        let next = self.fm_panes[idx]
                            .selected_idx
                            .map(|i| (i + 1).min(len - 1))
                            .unwrap_or(0);
                        self.fm_select(idx, next, cx);
                    }
                    return;
                }
                "up" => {
                    let idx = self.fm_active_pane;
                    let len = self.fm_panes[idx].entries.len();
                    if len > 0 {
                        let prev = self.fm_panes[idx]
                            .selected_idx
                            .map(|i| i.saturating_sub(1))
                            .unwrap_or(0);
                        self.fm_select(idx, prev, cx);
                    }
                    return;
                }
                "enter" => {
                    let idx = self.fm_active_pane;
                    if let Some(row) = self.fm_panes[idx].selected_idx {
                        self.fm_open_entry(idx, row, cx);
                    }
                    return;
                }
                _ => {}
            }
        }

        if ctrl
            && key.eq_ignore_ascii_case("a")
            && self.page != Page::Settings
            && !self.search_input.read(cx).focus_handle(cx).is_focused(window)
        {
            return self.select_all_results(cx);
        }
        if ctrl && key.eq_ignore_ascii_case("k") {
            self.page = Page::Search;
            self.search_input.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        if ctrl && key.eq_ignore_ascii_case("t") {
            return self.new_tab(window, cx);
        }
        if ctrl && key.eq_ignore_ascii_case("w") {
            return self.close_tab(self.active_tab, window, cx);
        }
        if ctrl && key.eq_ignore_ascii_case("p") {
            return self.toggle_preview(cx);
        }
        if ctrl && key.eq_ignore_ascii_case("e") {
            return self.export_results_csv(cx);
        }
        if ctrl && shift && key.eq_ignore_ascii_case("c") {
            return self.copy_all_visible_paths(cx);
        }

        match key {
            "escape" => {
                if self.quick_look_open {
                    self.quick_look_open = false;
                    self.quick_look_anim.animate_to(0.0);
                    cx.notify();
                } else if self.show_suggest {
                    self.show_suggest = false;
                    self.suggest_anim.animate_to(0.0);
                    cx.notify();
                } else if !self.raw_query.is_empty() && self.page == Page::Search {
                    self.raw_query.clear();
                    self.search_input.update(cx, |s, cx| {
                        s.set_value(String::new(), window, cx);
                        s.focus(window, cx);
                    });
                    self.sync_active_tab();
                    self.run_search(true, cx);
                }
            }
            "f3" if self.selected_idx.is_some() || self.page == Page::Files => {
                self.toggle_quick_look(cx);
            }
            "down" if !self.results.is_empty() && self.page != Page::Settings => {
                let next = self
                    .selected_idx
                    .map(|i| (i + 1).min(self.results.len() - 1))
                    .unwrap_or(0);
                self.select_index(next, cx);
            }
            "up" if !self.results.is_empty() && self.page != Page::Settings => {
                let prev = self.selected_idx.map(|i| i.saturating_sub(1)).unwrap_or(0);
                self.select_index(prev, cx);
            }
            "enter" if self.page != Page::Settings => {
                if ctrl {
                    self.open_selected_folder();
                } else {
                    self.open_selected();
                }
            }
            _ => {}
        }
    }
}
