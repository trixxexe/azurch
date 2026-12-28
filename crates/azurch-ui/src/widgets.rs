use crate::icons::d2_icon;
use crate::theme::{AzurchPalette, MONO_FONT};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Flat button with icon + label using only locked palette tokens and the 4px grid.
pub fn toolbar_btn(
    id: impl Into<ElementId>,
    icon_name: &'static str,
    label: impl Into<SharedString>,
    active: bool,
    primary: bool,
    p: AzurchPalette,
) -> Stateful<Div> {
    let icon_color = if primary {
        p.text_primary
    } else if active {
        p.accent
    } else {
        p.text_secondary
    };
    let text_color = if primary || active {
        p.text_primary
    } else {
        p.text_secondary
    };
    h_flex()
        .id(id)
        .h(px(28.0))
        .px_2()
        .gap_2()
        .items_center()
        .whitespace_nowrap()
        .rounded_sm()
        .cursor_pointer()
        .text_xs()
        .when(primary, |el| el.bg(p.accent))
        .when(!primary && active, |el| el.bg(p.bg_elevated))
        .when(!primary, |el| {
            el.hover(|s| s.bg(p.bg_elevated).text_color(p.text_primary))
        })
        .child(d2_icon(icon_name, 14.0, icon_color))
        .child(div().text_color(text_color).child(label.into()))
}

/// Compact 28x28 square icon-only button on the 4px grid.
pub fn icon_btn(
    id: impl Into<ElementId>,
    icon_name: &'static str,
    active: bool,
    p: AzurchPalette,
) -> Stateful<Div> {
    let color = if active { p.accent } else { p.text_secondary };
    div()
        .id(id)
        .w(px(28.0))
        .h(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_sm()
        .cursor_pointer()
        .when(active, |el| el.bg(p.bg_elevated))
        .hover(|s| s.bg(p.bg_elevated))
        .child(d2_icon(icon_name, 14.0, color))
}

/// Flat hairline-bordered segmented toggle button.
pub fn seg_btn(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    p: AzurchPalette,
) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(28.0))
        .px_3()
        .flex()
        .items_center()
        .whitespace_nowrap()
        .rounded_sm()
        .cursor_pointer()
        .text_xs()
        .border_1()
        .border_color(if active { p.accent } else { p.border_subtle })
        .when(active, |el| {
            el.bg(p.bg_elevated)
                .text_color(p.text_primary)
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!active, |el| {
            el.text_color(p.text_secondary)
                .hover(|s| s.bg(p.bg_elevated))
        })
        .child(label.into())
}

pub fn section_label(label: &'static str, p: AzurchPalette) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.text_secondary)
        .child(label)
}

pub fn meta_row(label: &str, value: &str, p: AzurchPalette) -> impl IntoElement {
    h_flex()
        .h(px(20.0))
        .justify_between()
        .items_center()
        .gap_2()
        .child(div().text_color(p.text_muted).child(label.to_string()))
        .child(
            div()
                .font_family(MONO_FONT)
                .text_right()
                .text_color(p.text_primary)
                .truncate()
                .child(value.to_string()),
        )
}

pub fn highlighted_name(
    name: &str,
    ranges: &[(usize, usize)],
    p: AzurchPalette,
) -> impl IntoElement {
    let base = div().w(px(256.0)).pr_2().whitespace_nowrap().truncate();

    if let Some(&(start, end)) = ranges.first()
        && start < end
        && end <= name.len()
        && name.is_char_boundary(start)
        && name.is_char_boundary(end)
    {
        let before = name[..start].to_string();
        let matched = name[start..end].to_string();
        let after = name[end..].to_string();
        return base.child(
            h_flex()
                .whitespace_nowrap()
                .child(div().text_color(p.text_primary).child(before))
                .child(
                    div()
                        .text_color(p.accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(matched),
                )
                .child(div().text_color(p.text_primary).child(after)),
        );
    }

    base.text_color(p.text_primary).child(name.to_string())
}
