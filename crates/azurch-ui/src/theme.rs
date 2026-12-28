use crate::settings::ThemeKind;
use gpui_kit::{rgb, rgba, Hsla};
use std::time::{Duration, Instant};

/// Argus-inspired multi-theme palette with Fluent layered surfaces.
#[derive(Clone, Copy)]
pub struct AzurchPalette {
    pub bg_canvas: Hsla,
    pub bg_panel: Hsla,
    pub bg_elevated: Hsla,
    pub bg_row_hover: Hsla,
    pub bg_row_selected: Hsla,
    pub border: Hsla,
    pub azure: Hsla,
    pub azure_soft: Hsla,
    pub emerald: Hsla,
    pub amber: Hsla,
    pub violet: Hsla,
    pub rose: Hsla,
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
                bg_canvas: rgb(0x0A0E17).into(),
                bg_panel: rgb(0x111827).into(),
                bg_elevated: rgb(0x172033).into(),
                bg_row_hover: rgb(0x1B263B).into(),
                bg_row_selected: rgba(0x0284C738).into(),
                border: rgb(0x1E293B).into(),
                azure: rgb(0x38BDF8).into(),
                azure_soft: rgba(0x38BDF824).into(),
                emerald: rgb(0x34D399).into(),
                amber: rgb(0xFBBF24).into(),
                violet: rgb(0xA78BFA).into(),
                rose: rgb(0xFB7185).into(),
                text_primary: rgb(0xF1F5F9).into(),
                text_secondary: rgb(0x94A3B8).into(),
                text_muted: rgb(0x64748B).into(),
            },
            ThemeKind::Obsidian => Self {
                bg_canvas: rgb(0x09090B).into(),
                bg_panel: rgb(0x111114).into(),
                bg_elevated: rgb(0x18181B).into(),
                bg_row_hover: rgb(0x202026).into(),
                bg_row_selected: rgba(0x0EA5E932).into(),
                border: rgb(0x27272A).into(),
                azure: rgb(0x60A5FA).into(),
                azure_soft: rgba(0x60A5FA24).into(),
                emerald: rgb(0x4ADE80).into(),
                amber: rgb(0xFACC15).into(),
                violet: rgb(0xC084FC).into(),
                rose: rgb(0xF43F5E).into(),
                text_primary: rgb(0xFAFAFA).into(),
                text_secondary: rgb(0xA1A1AA).into(),
                text_muted: rgb(0x71717A).into(),
            },
            ThemeKind::Nord => Self {
                bg_canvas: rgb(0x242933).into(),
                bg_panel: rgb(0x2E3440).into(),
                bg_elevated: rgb(0x3B4252).into(),
                bg_row_hover: rgb(0x434C5E).into(),
                bg_row_selected: rgba(0x88C0D036).into(),
                border: rgb(0x4C566A).into(),
                azure: rgb(0x88C0D0).into(),
                azure_soft: rgba(0x88C0D028).into(),
                emerald: rgb(0xA3BE8C).into(),
                amber: rgb(0xEBCB8B).into(),
                violet: rgb(0xB48EAD).into(),
                rose: rgb(0xBF616A).into(),
                text_primary: rgb(0xECEFF4).into(),
                text_secondary: rgb(0xD8DEE9).into(),
                text_muted: rgb(0x9AA5B8).into(),
            },
            ThemeKind::FluentLight => Self {
                bg_canvas: rgb(0xF8FAFC).into(),
                bg_panel: rgb(0xFFFFFF).into(),
                bg_elevated: rgb(0xF1F5F9).into(),
                bg_row_hover: rgb(0xE2E8F0).into(),
                bg_row_selected: rgba(0x0284C722).into(),
                border: rgb(0xCBD5E1).into(),
                azure: rgb(0x0284C7).into(),
                azure_soft: rgba(0x0284C71C).into(),
                emerald: rgb(0x059669).into(),
                amber: rgb(0xD97706).into(),
                violet: rgb(0x7C3AED).into(),
                rose: rgb(0xE11D48).into(),
                text_primary: rgb(0x0F172A).into(),
                text_secondary: rgb(0x475569).into(),
                text_muted: rgb(0x64748B).into(),
            },
        }
    }
}

/// Argus-style 167ms cubic ease-out animator for smooth panel transitions.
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
        // Cubic ease-out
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
