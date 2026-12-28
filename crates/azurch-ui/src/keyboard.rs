use crate::app::AzurchApp;
use crate::state::Page;
use gpui_kit::{Context, KeyDownEvent, Window};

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

        if ctrl && key == "k" {
            self.page = Page::Search;
            self.search_input.update(cx, |s, cx| s.focus(window, cx));
            cx.notify();
            return;
        }
        if ctrl && key == "t" {
            return self.new_tab(window, cx);
        }
        if ctrl && key == "w" {
            return self.close_tab(self.active_tab, window, cx);
        }
        if ctrl && key == "p" {
            return self.toggle_preview(cx);
        }
        if ctrl && key == "e" {
            return self.export_results_csv(cx);
        }
        if ctrl && shift && key == "c" {
            return self.copy_all_visible_paths(cx);
        }

        match key {
            "escape" => {
                if self.quick_look_open {
                    self.quick_look_open = false;
                    cx.notify();
                } else if self.show_suggest {
                    self.show_suggest = false;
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
            "f3" if self.selected_idx.is_some() => {
                self.quick_look_open = !self.quick_look_open;
                if self.quick_look_open
                    && let Some(i) = self.selected_idx
                {
                    self.select_index(i, cx);
                } else {
                    cx.notify();
                }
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
