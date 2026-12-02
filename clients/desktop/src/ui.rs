//! Small pieces every view draws the same way: icons, avatars, the mark.

use flaq_core::models::User;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, ElementId, Entity, FontWeight, Hsla, SharedString, Stateful, Svg, div, hsla, img, svg};

use crate::palette::Palette;
use crate::zoom::px;

/// One of Flaq's icons (assets/icons), in the text color.
pub fn icon(name: &str, size: f32, color: Hsla) -> Svg {
    svg().path(SharedString::from(format!("icons/{name}.svg"))).size(px(size)).flex_none().text_color(color)
}

pub fn mark(size: f32) -> impl IntoElement {
    img("img/mark.png").size(px(size)).flex_none()
}

/// The avatar palette's hues, by user id, the same in every app.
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

/// Someone's picture, or a rounded square with their initials on
/// hsl(hue 52% 52%) until they set one, or while it loads (pictures.rs).
pub fn avatar(user: Option<&User>, user_id: i64, size: f32, cx: &App) -> Div {
    let name = user.map_or("?", |u| u.display_name.as_str());
    let face = user.and_then(|u| crate::pictures::picture(u.avatar_url.as_deref()?, cx));
    let square = div().size(px(size)).flex_none().rounded(px(size * 0.26));
    if let Some(face) = face {
        let rounded = img(face).size(px(size)).rounded(px(size * 0.26));
        return square.child(rounded.object_fit(gpui_kit::ObjectFit::Cover));
    }
    square
        .bg(hue(user_id))
        .flex()
        .items_center()
        .justify_center()
        .text_color(gpui_kit::white())
        .text_size(px(size * 0.38))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .child(initials(name))
}

/// The uppercase label above a sidebar list.
pub fn label(p: &Palette, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(gpui_kit::FontWeight::BOLD)
        .text_color(p.muted)
        .child(text.into().to_uppercase())
}

/// A control that works: the hand cursor and the hover background.
pub fn clickable(el: Stateful<Div>, hover: Hsla) -> Stateful<Div> {
    el.cursor_pointer().hover(move |s| s.bg(hover))
}

/// A control the desktop app doesn't have yet: drawn in its
/// place, without `clickable`'s cursor and hover, with a tooltip that says so.
pub fn unbuilt(el: Stateful<Div>) -> Stateful<Div> {
    el.tooltip(|window, cx| Tooltip::new(tr!("Not in the desktop app yet")).build(window, cx))
}

/// A text box, with `label` above it in capitals.
pub fn field(p: &Palette, label: impl Into<SharedString>, input: &Entity<InputState>) -> Div {
    labeled(p, label, text_box(p, input))
}

/// A text area of several lines, with `label` above it in capitals.
pub fn area_field(p: &Palette, label: impl Into<SharedString>, input: &Entity<TextareaState>) -> Div {
    labeled(p, label, text_area(p, input))
}

fn labeled(p: &Palette, label: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(label.into().to_uppercase()),
        )
        .child(control)
}

/// The room inside a text box around its text, across and down: 4 more
/// than the kit's, which a text area's editor keeps inside it.
const BOX_X: f32 = 14.;
const BOX_Y: f32 = 12.;
const KIT_X: f32 = 10.;
const KIT_Y: f32 = 8.;
/// A text box's height: the kit's, 2 rem of 15, and the 4 more above and below.
const BOX_H: f32 = 30. + 2. * (BOX_Y - KIT_Y);

/// A text box with no label above it.
pub fn text_box(p: &Palette, input: &Entity<InputState>) -> Input {
    // `Input::h` sets a text area's height alone; this is the box's.
    Styled::h(Input::new(input), px(BOX_H)).px(px(BOX_X)).py(px(BOX_Y)).bg(p.field).rounded(px(10.)).text_size(px(15.))
}

/// A text box of several lines, padded as `text_box`.
pub fn text_area(p: &Palette, input: &Entity<TextareaState>) -> Div {
    div()
        .px(px(BOX_X - KIT_X))
        .py(px(BOX_Y - KIT_Y))
        .rounded(px(10.))
        .bg(p.field)
        .child(Textarea::new(input).appearance(false).text_size(px(15.)))
}

/// A check box, ticked when on: square, or round for one choice of several.
pub fn tick_box(p: &Palette, on: bool, size: f32, round: bool) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .rounded(if round { px(size / 2.) } else { px(size * 0.28) })
        .border_1()
        .border_color(if on { p.accent } else { p.line_strong })
        .when(on, |d| d.bg(p.accent_fill))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| d.child(icon("tick", size * 0.72, p.accent_ink)))
}

/// One of a row of choices, outlined in the accent when chosen.
pub fn chip(p: &Palette, id: impl Into<ElementId>, chosen: bool, text: impl Into<SharedString>) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(if chosen { p.accent } else { p.line })
        .when(chosen, |d| d.bg(p.selected))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(if chosen { p.ink } else { p.muted })
        .child(text.into())
}

/// The accent button, dimmed while it works.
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

/// A small outlined button.
pub fn ghost(p: &Palette, id: impl Into<gpui_kit::ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(9.))
        .border_1()
        .border_color(p.line_strong)
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .child(text.into())
}

/// A line in a menu: an icon and what it does; red where it destroys.
pub fn menu_item(
    p: &Palette,
    id: impl Into<gpui_kit::ElementId>,
    icon_name: &str,
    text: impl Into<SharedString>,
    danger: bool,
) -> Stateful<Div> {
    let ink = if danger { p.danger } else { p.muted };
    clickable(div().id(id), p.hover)
        .flex()
        .items_center()
        .gap(px(11.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(9.))
        .text_size(px(14.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .child(icon(icon_name, 18., ink))
        .child(text.into())
}

/// The rule between a menu's groups.
pub fn menu_separator(p: &Palette) -> Div {
    div().my(px(6.)).h(px(1.)).bg(p.line)
}

/// The card a menu or popout is drawn on.
pub fn menu_panel(p: &Palette, width: f32) -> Div {
    div().w(px(width)).p(px(8.)).rounded(px(16.)).bg(p.surface).border_1().border_color(p.line_strong).shadow_lg()
}

/// Hidden until the pointer is over `group`: a message's toolbar, a pinned
/// message's buttons.
pub fn shown_on_hover(group: &'static str) -> Div {
    let mut d = div();
    d.style().visibility = Some(gpui_kit::Visibility::Hidden);
    d.group_hover(group, |mut s: gpui_kit::StyleRefinement| {
        s.visibility = Some(gpui_kit::Visibility::Visible);
        s
    })
}

/// A row with a switch at its start, which `on` turns over.
pub fn switch(
    p: &Palette,
    id: &str,
    text: String,
    on: bool,
    toggle: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> Stateful<Div> {
    let knob = div().size(px(16.)).rounded_full().bg(gpui_kit::white());
    let track = div()
        .w(px(34.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end().bg(p.accent_fill))
        .when(!on, |d| d.bg(p.line_strong))
        .child(knob);
    div()
        .id(gpui_kit::SharedString::from(format!("switch-{id}")))
        .flex()
        .flex_col()
        .py(px(6.))
        .cursor_pointer()
        .on_click(toggle)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(track)
                .child(div().text_size(px(14.)).font_weight(FontWeight::MEDIUM).child(text)),
        )
}
