use crate::settings::ThemeKind;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{rgb, rgba, App, Hsla, Window};
use std::time::{Duration, Instant};

/// Flat, native-density palette with ultra-low-contrast 1px hairlines.
#[derive(Clone, Copy)]
pub struct AzurchPalette {
    pub is_dark: bool,
    pub bg_canvas: Hsla,
    pub bg_panel: Hsla,
    pub bg_elevated: Hsla,
    pub bg_row_hover: Hsla,
    pub bg_row_selected: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub accent_soft: Hsla,
    pub status_ok: Hsla,
    pub status_warn: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
}

impl Default for AzurchPalette {
    fn default() -> Self {
        Self::for_theme(ThemeKind::AzureDark)
    }
}

impl AzurchPalette {
    pub fn for_theme(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::AzureDark => Self {
                is_dark: true,
                bg_canvas: rgb(0x0E1014).into(),
                bg_panel: rgb(0x13161C).into(),
                bg_elevated: rgb(0x1A1E26).into(),
                bg_row_hover: rgba(0xFFFFFF0A).into(),
                bg_row_selected: rgba(0x38BDF81A).into(),
                border: rgba(0xFFFFFF12).into(), // ~7% white hairline
                accent: rgb(0x60A5FA).into(),
                accent_soft: rgba(0x60A5FA1F).into(),
                status_ok: rgb(0x4ADE80).into(),
                status_warn: rgb(0xFBBF24).into(),
                text_primary: rgb(0xE8ECF2).into(),
                text_secondary: rgba(0xE8ECF2B3).into(), // ~70%
                text_muted: rgba(0xE8ECF273).into(),     // ~45%
            },
            ThemeKind::Obsidian => Self {
                is_dark: true,
                bg_canvas: rgb(0x0C0C0E).into(),
                bg_panel: rgb(0x111114).into(),
                bg_elevated: rgb(0x18181C).into(),
                bg_row_hover: rgba(0xFFFFFF0A).into(),
                bg_row_selected: rgba(0xFFFFFF14).into(),
                border: rgba(0xFFFFFF12).into(),
                accent: rgb(0x93C5FD).into(),
                accent_soft: rgba(0x93C5FD1C).into(),
                status_ok: rgb(0x4ADE80).into(),
                status_warn: rgb(0xFBBF24).into(),
                text_primary: rgb(0xECECEF).into(),
                text_secondary: rgba(0xECECEFB3).into(),
                text_muted: rgba(0xECECEF73).into(),
            },
            ThemeKind::Nord => Self {
                is_dark: true,
                bg_canvas: rgb(0x242933).into(),
                bg_panel: rgb(0x2B303C).into(),
                bg_elevated: rgb(0x333947).into(),
                bg_row_hover: rgba(0xFFFFFF0A).into(),
                bg_row_selected: rgba(0x88C0D022).into(),
                border: rgba(0xFFFFFF14).into(),
                accent: rgb(0x88C0D0).into(),
                accent_soft: rgba(0x88C0D01F).into(),
                status_ok: rgb(0xA3BE8C).into(),
                status_warn: rgb(0xEBCB8B).into(),
                text_primary: rgb(0xECEFF4).into(),
                text_secondary: rgba(0xECEFF4B3).into(),
                text_muted: rgba(0xECEFF47A).into(),
            },
            ThemeKind::FluentLight => Self {
                is_dark: false,
                bg_canvas: rgb(0xF6F7F9).into(),
                bg_panel: rgb(0xFFFFFF).into(),
                bg_elevated: rgb(0xEDEFF3).into(),
                bg_row_hover: rgba(0x0000000A).into(),
                bg_row_selected: rgba(0x0284C718).into(),
                border: rgba(0x00000014).into(), // ~8% black hairline
                accent: rgb(0x0369A1).into(),
                accent_soft: rgba(0x0369A11A).into(),
                status_ok: rgb(0x15803D).into(),
                status_warn: rgb(0xB45309).into(),
                text_primary: rgb(0x111827).into(),
                text_secondary: rgba(0x111827B3).into(),
                text_muted: rgba(0x11182773).into(),
            },
        }
    }

    /// Synchronizes GPUI Kit's internal widget theme (inputs, scrollbars, carets)
    /// and the native Windows DWM titlebar with the active palette.
    pub fn sync_platform(&self, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, window, cx);
        let t = Theme::global_mut(cx);
        t.background = self.bg_canvas;
        t.foreground = self.text_primary;
        t.muted_foreground = self.text_muted;
        t.border = self.border;
        t.input = self.border;
        t.ring = self.border;
        t.caret = self.text_primary;
        t.scrollbar_thumb = if self.is_dark {
            rgba(0xFFFFFF24).into()
        } else {
            rgba(0x00000024).into()
        };
        t.scrollbar_thumb_hover = if self.is_dark {
            rgba(0xFFFFFF40).into()
        } else {
            rgba(0x00000040).into()
        };
        azurch_win32::set_window_dark_mode(self.is_dark);
    }
}

/// 167ms cubic ease-out animator for smooth preview pane transitions.
#[derive(Clone, Copy)]
pub struct PanelAnimator {
    pub value: f32,
    from: f32,
    to: f32,
    start: Option<Instant>,
}

const ANIM_DURATION: Duration = Duration::from_millis(167);

impl PanelAnimator {
    pub fn new(value: f32) -> Self {
        Self {
            value,
            from: value,
            to: value,
            start: None,
        }
    }

    pub fn animate_to(&mut self, target: f32) {
        if (self.value - target).abs() < 0.5 {
            self.value = target;
            self.to = target;
            self.start = None;
            return;
        }
        self.from = self.value;
        self.to = target;
        self.start = Some(Instant::now());
    }

    pub fn tick(&mut self) -> bool {
        let Some(start) = self.start else {
            return false;
        };
        let elapsed = start.elapsed();
        if elapsed >= ANIM_DURATION {
            self.value = self.to;
            self.start = None;
            return false;
        }
        let t = (elapsed.as_secs_f32() / ANIM_DURATION.as_secs_f32()).clamp(0.0, 1.0);
        let eased = 1.0 - (1.0 - t).powi(3);
        self.value = self.from + (self.to - self.from) * eased;
        true
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn format_timestamp(secs: i64) -> String {
    if secs <= 0 {
        return "—".to_string();
    }
    chrono::DateTime::from_timestamp(secs, 0)
        .map(|dt| {
            dt.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "—".to_string())
}
