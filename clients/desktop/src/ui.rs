//! Small pieces every view draws the same way: icons, avatars, the mark.

use flaq_core::models::User;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{Div, Entity, FontWeight, Hsla, Pixels, SharedString, Stateful, Svg, div, hsla, img, px, svg};

use crate::palette::Palette;

/// One of the web client's icons (flaq/icons.py), in the text color.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

pub fn mark(size: f32) -> impl IntoElement {
    img("img/mark.png").size(px(size)).flex_none()
}

/// The avatar palette's hues (names.js), by user id.
const HUES: [f32; 10] = [262., 200., 160., 24., 330., 290., 120., 45., 185., 0.];

pub fn initials(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    let first = parts.first().and_then(|p| p.chars().next()).unwrap_or('?');
    let last = if parts.len() > 1 { parts.last().and_then(|p| p.chars().next()) } else { None };
    first.to_uppercase().chain(last.into_iter().flat_map(char::to_uppercase)).collect()
}

/// One of the avatar palette's colors, picked by `seed` (hsl(hue 52% 52%)).
pub fn hue(seed: i64) -> Hsla {
    hsla(HUES[seed.rem_euclid(HUES.len() as i64) as usize] / 360., 0.52, 0.52, 1.)
}

/// A rounded square with initials: hsl(hue 52% 52%) as in chat.css.
pub fn avatar(user: Option<&User>, user_id: i64, size: f32) -> Div {
    let name = user.map_or("?", |u| u.display_name.as_str());
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.26))
        .bg(hue(user_id))
        .flex()
        .items_center()
        .justify_center()
        .text_color(gpui_kit::white())
        .text_size(px(size * 0.38))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .child(initials(name))
}

/// The presence dot in an avatar's corner.
pub fn presence(p: &Palette, active: bool, ring: Hsla, size: Pixels) -> Div {
    let dot = div().absolute().right(px(-2.)).bottom(px(-2.)).size(size).rounded_full().border_2().border_color(ring);
    if active { dot.bg(p.online) } else { dot.bg(ring).border_color(p.faint) }
}

/// The uppercase label above a sidebar list.
pub fn label(p: &Palette, text: &'static str) -> Div {
    div().text_size(px(11.)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.muted).child(text.to_uppercase())
}

/// A control that works: the hand cursor and the hover background.
pub fn clickable(el: Stateful<Div>, hover: Hsla) -> Stateful<Div> {
    el.cursor_pointer().hover(move |s| s.bg(hover))
}

/// A control the web app has and the desktop app doesn't yet: drawn in its
/// place, without `clickable`'s cursor and hover, with a tooltip that says so.
pub fn unbuilt(el: Stateful<Div>) -> Stateful<Div> {
    el.tooltip(|window, cx| Tooltip::new("Not in the desktop app yet").build(window, cx))
}

/// A labeled text box (forms.css .field).
pub fn field(p: &Palette, label: &'static str, input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(p.muted).child(label))
        .child(Input::new(input).h(px(45.)).bg(p.field).rounded(px(10.)).text_size(px(15.)))
}

/// The accent button (buttons.css .btn--primary), dimmed while it works.
pub fn primary_button(p: &Palette, id: &'static str, label: impl Into<SharedString>, busy: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(41.))
        .px(px(18.))
        .rounded(px(10.))
        .bg(p.accent_fill)
        .when(busy, |d| d.opacity(0.7))
        .text_color(p.accent_ink)
        .font_weight(FontWeight::BOLD)
        .text_size(px(15.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(label.into())
}

/// A small outlined button (buttons.css .btn--ghost .btn--xs).
pub fn ghost(p: &Palette, id: impl Into<gpui_kit::ElementId>, text: &'static str) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(p.line_strong)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .child(text)
}
