use crate::settings::{BackdropMode, ThemeKind};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{rgb, rgba, App, Hsla, Window, WindowBackgroundAppearance};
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
        Self::for_theme_with(kind, BackdropMode::Solid, false)
    }

    pub fn for_theme_with(kind: ThemeKind, backdrop: BackdropMode, use_system_accent: bool) -> Self {
        let mut pal = match kind {
            ThemeKind::AzureDark => Self {
                is_dark: true,
                bg_base: match backdrop {
                    BackdropMode::Solid => rgb(0x0B0C0E).into(),
                    BackdropMode::Mica => rgba(0x0B0C0EC7).into(),
                    BackdropMode::Acrylic => rgba(0x0B0C0E9E).into(),
                },
                bg_surface: match backdrop {
                    BackdropMode::Solid => rgb(0x121418).into(),
                    BackdropMode::Mica => rgba(0x121418D1).into(),
                    BackdropMode::Acrylic => rgba(0x121418AD).into(),
                },
                bg_elevated: match backdrop {
                    BackdropMode::Solid => rgb(0x1A1D24).into(),
                    BackdropMode::Mica => rgba(0x1A1D24E0).into(),
                    BackdropMode::Acrylic => rgba(0x1A1D24C7).into(),
                },
                border_subtle: rgb(0x232732).into(),
                text_primary: rgb(0xEDEDEF).into(),
                text_secondary: rgb(0x8E95A5).into(),
                text_muted: rgb(0x555B69).into(),
                accent: rgb(0x3B82F6).into(),
                backdrop: rgba(0x000000A6).into(),
            },
            ThemeKind::Obsidian => Self {
                is_dark: true,
                bg_base: match backdrop {
                    BackdropMode::Solid => rgb(0x09090B).into(),
                    BackdropMode::Mica => rgba(0x09090BC7).into(),
                    BackdropMode::Acrylic => rgba(0x09090B9E).into(),
                },
                bg_surface: match backdrop {
                    BackdropMode::Solid => rgb(0x101013).into(),
                    BackdropMode::Mica => rgba(0x101013D1).into(),
                    BackdropMode::Acrylic => rgba(0x101013AD).into(),
                },
                bg_elevated: match backdrop {
                    BackdropMode::Solid => rgb(0x18181C).into(),
                    BackdropMode::Mica => rgba(0x18181CE0).into(),
                    BackdropMode::Acrylic => rgba(0x18181CC7).into(),
                },
                border_subtle: rgb(0x242429).into(),
                text_primary: rgb(0xEDEDEF).into(),
                text_secondary: rgb(0x90909B).into(),
                text_muted: rgb(0x5A5A64).into(),
                accent: rgb(0x3B82F6).into(),
                backdrop: rgba(0x000000B0).into(),
            },
            ThemeKind::Nord => Self {
                is_dark: true,
                bg_base: match backdrop {
                    BackdropMode::Solid => rgb(0x242933).into(),
                    BackdropMode::Mica => rgba(0x242933C7).into(),
                    BackdropMode::Acrylic => rgba(0x2429339E).into(),
                },
                bg_surface: match backdrop {
                    BackdropMode::Solid => rgb(0x2B303C).into(),
                    BackdropMode::Mica => rgba(0x2B303CD1).into(),
                    BackdropMode::Acrylic => rgba(0x2B303CAD).into(),
                },
                bg_elevated: match backdrop {
                    BackdropMode::Solid => rgb(0x333947).into(),
                    BackdropMode::Mica => rgba(0x333947E0).into(),
                    BackdropMode::Acrylic => rgba(0x333947C7).into(),
                },
                border_subtle: rgb(0x3F4656).into(),
                text_primary: rgb(0xECEFF4).into(),
                text_secondary: rgb(0xA8B1C2).into(),
                text_muted: rgb(0x6E7789).into(),
                accent: rgb(0x88C0D0).into(),
                backdrop: rgba(0x00000099).into(),
            },
            ThemeKind::FluentLight => Self {
                is_dark: false,
                bg_base: match backdrop {
                    BackdropMode::Solid => rgb(0xF5F6F8).into(),
                    BackdropMode::Mica => rgba(0xF5F6F8D1).into(),
                    BackdropMode::Acrylic => rgba(0xF5F6F8AD).into(),
                },
                bg_surface: match backdrop {
                    BackdropMode::Solid => rgb(0xFFFFFF).into(),
                    BackdropMode::Mica => rgba(0xFFFFFFDB).into(),
                    BackdropMode::Acrylic => rgba(0xFFFFFFBF).into(),
                },
                bg_elevated: match backdrop {
                    BackdropMode::Solid => rgb(0xECEEF2).into(),
                    BackdropMode::Mica => rgba(0xECEEF2E6).into(),
                    BackdropMode::Acrylic => rgba(0xECEEF2CC).into(),
                },
                border_subtle: rgb(0xDFE3EA).into(),
                text_primary: rgb(0x111827).into(),
                text_secondary: rgb(0x5B6475).into(),
                text_muted: rgb(0x8A93A5).into(),
                accent: rgb(0x2563EB).into(),
                backdrop: rgba(0x00000066).into(),
            },
        };
        if use_system_accent
            && let Some(sys_rgb) = azurch_win32::get_system_accent_color()
        {
            pal.accent = rgb(sys_rgb).into();
        }
        pal
    }

    /// Synchronizes GPUI Kit's internal widget theme and the native Windows DWM titlebar + backdrop.
    pub fn sync_platform(&self, backdrop: BackdropMode, window: Option<&mut Window>, cx: &mut App) {
        let mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        if let Some(win) = window {
            let appearance = match backdrop {
                BackdropMode::Solid => WindowBackgroundAppearance::Opaque,
                BackdropMode::Mica => WindowBackgroundAppearance::MicaBackdrop,
                BackdropMode::Acrylic => WindowBackgroundAppearance::Blurred,
            };
            win.set_background_appearance(appearance);
            Theme::change(mode, Some(win), cx);
        } else {
            Theme::change(mode, None, cx);
        }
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
        azurch_win32::set_window_backdrop(self.is_dark, backdrop.dwm_code());
    }
}

/// 140ms cubic ease-out animator for smooth panel & overlay transitions.
#[derive(Clone, Copy)]
pub struct PanelAnimator {
    pub value: f32,
    from: f32,
    to: f32,
    start: Option<Instant>,
}

const ANIM_DURATION: Duration = Duration::from_millis(140);

/// Subtle category icon tinting derived from the locked palette tokens (no stray hex literals).
pub fn category_icon_color(icon_name: &str, selected: bool, p: AzurchPalette) -> Hsla {
    if icon_name == "folder" || icon_name == "folder-open" {
        return p.accent;
    }
    if selected {
        return p.text_primary;
    }
    let l = if p.is_dark { 0.68 } else { 0.42 };
    match icon_name {
        "file-code" => gpui_kit::hsla(0.55, 0.55, l, 0.90),
        "file-spreadsheet" => gpui_kit::hsla(0.38, 0.48, l, 0.88),
        "image" => gpui_kit::hsla(0.80, 0.46, l, 0.88),
        "video" => gpui_kit::hsla(0.95, 0.52, l, 0.88),
        "music" => gpui_kit::hsla(0.08, 0.58, l, 0.88),
        "archive" => gpui_kit::hsla(0.11, 0.52, l, 0.88),
        "box" => gpui_kit::hsla(0.62, 0.44, l, 0.88),
        "file-text" => p.text_secondary,
        _ => p.text_muted,
    }
}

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
        if (self.to - target).abs() < 0.001 && self.start.is_some() {
            return;
        }
        if (self.value - target).abs() < 0.5 && (target > 1.0) {
            self.value = target;
            self.to = target;
            self.start = None;
            return;
        }
        if (self.value - target).abs() < 0.005 && target <= 1.0 {
            self.value = target;
            self.to = target;
            self.start = None;
            return;
        }
        self.from = self.value;
        self.to = target;
        self.start = Some(Instant::now());
    }

    pub fn target(&self) -> f32 {
        self.to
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
