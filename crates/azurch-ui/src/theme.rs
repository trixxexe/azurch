use gpui_kit::{rgb, rgba, Hsla};

/// Argus-inspired obsidian dark palette with Azure Search accents.
#[derive(Clone, Copy)]
pub struct AzurchPalette {
    pub bg_canvas: Hsla,
    pub bg_panel: Hsla,
    pub bg_elevated: Hsla,
    pub bg_row_hover: Hsla,
    pub bg_row_selected: Hsla,
    pub border: Hsla,
    pub border_focus: Hsla,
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
        Self::dark_azure()
    }
}

impl AzurchPalette {
    pub fn dark_azure() -> Self {
        Self {
            bg_canvas: rgb(0x0A0E17).into(),
            bg_panel: rgb(0x111827).into(),
            bg_elevated: rgb(0x172033).into(),
            bg_row_hover: rgb(0x1B263B).into(),
            bg_row_selected: rgba(0x0284C738).into(),
            border: rgb(0x1E293B).into(),
            border_focus: rgb(0x38BDF8).into(),
            azure: rgb(0x38BDF8).into(),
            azure_soft: rgba(0x38BDF824).into(),
            emerald: rgb(0x34D399).into(),
            amber: rgb(0xFBBF24).into(),
            violet: rgb(0xA78BFA).into(),
            rose: rgb(0xFB7185).into(),
            text_primary: rgb(0xF1F5F9).into(),
            text_secondary: rgb(0x94A3B8).into(),
            text_muted: rgb(0x64748B).into(),
        }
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
