use gpui_kit::{px, svg, AssetSource, Hsla, Result, SharedString, Styled as _, Svg};
use std::borrow::Cow;

macro_rules! icon_table {
    ($($name:literal),* $(,)?) => {
        pub const ICON_NAMES: &[&str] = &[$(concat!("azurch-icons/", $name, ".svg")),*];

        fn load_bundled_icon(path: &str) -> Option<&'static [u8]> {
            match path {
                $(concat!("azurch-icons/", $name, ".svg") => {
                    Some(include_bytes!(concat!("../assets/icons/", $name, ".svg")))
                })*
                _ => None,
            }
        }
    };
}

// Monochrome vector icons from Vadivam via icons.d2studio.dev (@icons-d2/svg)
icon_table![
    "archive",
    "arrow-left",
    "arrow-right",
    "box",
    "case-sensitive",
    "chevron-down",
    "chevron-up",
    "circle-question-mark",
    "clipboard",
    "clock",
    "columns",
    "copy",
    "download",
    "external-link",
    "eye",
    "eye-off",
    "file",
    "file-code",
    "file-spreadsheet",
    "file-text",
    "folder",
    "folder-open",
    "folder-search",
    "hard-drive",
    "hash",
    "home",
    "image",
    "info",
    "layout-grid",
    "list",
    "lock",
    "monitor",
    "music",
    "panel-right",
    "pencil",
    "pin",
    "plus",
    "power",
    "refresh-cw",
    "save",
    "scissors",
    "search",
    "settings",
    "star",
    "terminal",
    "trash",
    "video",
    "x",
];

/// Asset source serving vendored monochrome SVG icons from `icons.d2studio.dev`
/// with fallback to GPUI Kit's default assets for built-in widgets.
pub struct AzurchAssets;

impl AssetSource for AzurchAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = load_bundled_icon(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        Ok(gpui_kit::assets::Assets.load(path).ok().flatten())
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut out: Vec<SharedString> = ICON_NAMES
            .iter()
            .copied()
            .filter(|name| name.starts_with(path))
            .map(Into::into)
            .collect();
        if let Ok(base) = gpui_kit::assets::Assets.list(path) {
            out.extend(base);
        }
        Ok(out)
    }
}

/// Renders a monochrome vector icon from `icons.d2studio.dev` tinted to `color`.
#[inline]
pub fn d2_icon(name: &'static str, size_px: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("azurch-icons/{name}.svg"))
        .size(px(size_px))
        .flex_shrink_0()
        .text_color(color)
}
