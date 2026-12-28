use crate::settings::ThemeKind;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{rgb, rgba, App, Hsla, Window};
use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
pub const UI_FONT: &str = "Segoe UI Variable";
#[cfg(not(target_os = "windows"))]
pub const UI_FONT: &str = "Inter";

#[cfg(target_os = "windows")]
pub const MONO_FONT: &str = "Cascadia Mono";
#[cfg(not(target_os = "windows"))]
pub const MONO_FONT: &str = "JetBrains Mono";

/// Locked 4-surface palette. No hardcoded hex colors are allowed outside this file.
#[derive(Clone, Copy)]
pub struct AzurchPalette {
    pub is_dark: bool,
    pub bg_base: Hsla,
    pub bg_surface: Hsla,
    pub bg_elevated: Hsla,
    pub border_subtle: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub backdrop: Hsla,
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
                bg_base: rgb(0x0B0C0E).into(),
                bg_surface: rgb(0x121418).into(),
                bg_elevated: rgb(0x1A1D24).into(),
                border_subtle: rgb(0x232732).into(),
                text_primary: rgb(0xEDEDEF).into(),
                text_secondary: rgb(0x8E95A5).into(),
                text_muted: rgb(0x555B69).into(),
                accent: rgb(0x3B82F6).into(),
                backdrop: rgba(0x000000A6).into(),
            },
            ThemeKind::Obsidian => Self {
                is_dark: true,
                bg_base: rgb(0x09090B).into(),
                bg_surface: rgb(0x101013).into(),
                bg_elevated: rgb(0x18181C).into(),
                border_subtle: rgb(0x242429).into(),
                text_primary: rgb(0xEDEDEF).into(),
                text_secondary: rgb(0x90909B).into(),
                text_muted: rgb(0x5A5A64).into(),
                accent: rgb(0x3B82F6).into(),
                backdrop: rgba(0x000000B0).into(),
            },
            ThemeKind::Nord => Self {
                is_dark: true,
                bg_base: rgb(0x242933).into(),
                bg_surface: rgb(0x2B303C).into(),
                bg_elevated: rgb(0x333947).into(),
                border_subtle: rgb(0x3F4656).into(),
                text_primary: rgb(0xECEFF4).into(),
                text_secondary: rgb(0xA8B1C2).into(),
                text_muted: rgb(0x6E7789).into(),
                accent: rgb(0x88C0D0).into(),
                backdrop: rgba(0x00000099).into(),
            },
            ThemeKind::FluentLight => Self {
                is_dark: false,
                bg_base: rgb(0xF5F6F8).into(),
                bg_surface: rgb(0xFFFFFF).into(),
                bg_elevated: rgb(0xECEEF2).into(),
                border_subtle: rgb(0xDFE3EA).into(),
                text_primary: rgb(0x111827).into(),
                text_secondary: rgb(0x5B6475).into(),
                text_muted: rgb(0x8A93A5).into(),
                accent: rgb(0x2563EB).into(),
                backdrop: rgba(0x00000066).into(),
            },
        }
    }

    /// Synchronizes GPUI Kit's internal widget theme and the native Windows DWM titlebar.
    pub fn sync_platform(&self, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Theme::change(mode, window, cx);
        let t = Theme::global_mut(cx);
        t.background = self.bg_surface;
        t.foreground = self.text_primary;
        t.muted_foreground = self.text_muted;
        t.border = self.border_subtle;
        t.input = self.border_subtle;
        t.ring = self.accent;
        t.caret = self.text_primary;
        t.scrollbar_thumb = self.border_subtle;
        t.scrollbar_thumb_hover = self.text_muted;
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

/// Middle-truncates a path on segment boundaries so the root prefix and trailing
/// parent/filename always stay readable (e.g. `C:\Users\...\azurch\src\main.rs`).
pub fn middle_truncate_path(path: &str, max_chars: usize) -> String {
    let total_chars = path.chars().count();
    if total_chars <= max_chars || max_chars < 12 {
        return path.to_string();
    }
    let sep = if path.contains('\\') { '\\' } else { '/' };
    let parts: Vec<&str> = path.split(sep).collect();
    if parts.len() >= 4 {
        let head = if parts[0].is_empty() {
            format!("{sep}{}", parts[1])
        } else {
            format!("{}{sep}{}", parts[0], parts[1])
        };
        let mut tail_parts: Vec<&str> = vec![parts[parts.len() - 1]];
        let mut used = head.chars().count() + 5 + parts[parts.len() - 1].chars().count();
        for part in parts[2..parts.len() - 1].iter().rev() {
            let add = part.chars().count() + 1;
            if used + add > max_chars {
                break;
            }
            tail_parts.push(part);
            used += add;
        }
        tail_parts.reverse();
        let candidate = format!("{head}{sep}...{sep}{}", tail_parts.join(&sep.to_string()));
        if candidate.chars().count() <= max_chars {
            return candidate;
        }
    }
    let chars: Vec<char> = path.chars().collect();
    let keep_head = (max_chars - 3) / 3;
    let keep_tail = max_chars - 3 - keep_head;
    let mut out = String::with_capacity(max_chars + 4);
    out.extend(&chars[..keep_head]);
    out.push_str("...");
    out.extend(&chars[total_chars - keep_tail..]);
    out
}

#[cfg(test)]
mod tests {
    use super::middle_truncate_path;

    #[test]
    fn middle_truncate_preserves_windows_and_unix_ends() {
        let win = r"C:\Users\trixx\Documents\projects\rust\azurch\src\main.rs";
        let t_win = middle_truncate_path(win, 36);
        assert!(t_win.starts_with(r"C:\Users\...\"));
        assert!(t_win.ends_with(r"src\main.rs"));
        assert!(t_win.chars().count() <= 36);

        let unix = "/home/trixx/workspace/deep/nested/azurch/src/main.rs";
        let t_unix = middle_truncate_path(unix, 34);
        assert!(t_unix.starts_with("/home/.../"));
        assert!(t_unix.ends_with("src/main.rs"));
        assert!(t_unix.chars().count() <= 34);

        assert_eq!(middle_truncate_path("short/path.rs", 32), "short/path.rs");
    }

    #[test]
    fn middle_truncate_handles_utf8_short_width_and_roots() {
        // Multi-byte UTF-8 (CJK + accented + emoji) must never panic or split chars
        let utf8 = "/home/用户/文档/проекты/café_résumé_🦀/notes.md";
        let t_utf8 = middle_truncate_path(utf8, 28);
        assert!(t_utf8.contains("..."));
        assert!(t_utf8.ends_with("notes.md"));
        assert!(t_utf8.chars().count() <= 28);

        // Short widths (< 12) return unchanged without panicking or underflowing
        let long_path = r"C:\Users\name\Documents\report.pdf";
        assert_eq!(middle_truncate_path(long_path, 0), long_path);
        assert_eq!(middle_truncate_path(long_path, 5), long_path);
        assert_eq!(middle_truncate_path(long_path, 11), long_path);

        // Exact boundary max_chars == 12
        let t12 = middle_truncate_path(long_path, 12);
        assert!(t12.contains("..."));
        assert!(t12.chars().count() <= 12);

        // Root & shallow paths
        assert_eq!(middle_truncate_path("", 20), "");
        assert_eq!(middle_truncate_path("/", 20), "/");
        assert_eq!(middle_truncate_path(r"C:\", 20), r"C:\");
        assert_eq!(middle_truncate_path(r"C:\file.txt", 20), r"C:\file.txt");
        assert_eq!(middle_truncate_path("/file.txt", 20), "/file.txt");
    }
}
