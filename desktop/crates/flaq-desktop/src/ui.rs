//! Small pieces every view draws the same way: icons, avatars, the mark.

use flaq_core::models::User;
use gpui_kit::component::TitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{Div, Hsla, MouseButton, Pixels, SharedString, Stateful, Svg, Window, div, hsla, img, px, svg};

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

/// A rounded square with initials: hsl(hue 52% 52%) as in chat.css.
pub fn avatar(user: Option<&User>, user_id: i64, size: f32) -> Div {
    let name = user.map_or("?", |u| u.display_name.as_str());
    let hue = HUES[user_id.rem_euclid(HUES.len() as i64) as usize] / 360.;
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(size * 0.26))
        .bg(hsla(hue, 0.52, 0.52, 1.))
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

/// A bar that moves the window and holds the window controls where the
/// desktop wants them: the conversation's top bar, or the top of the
/// sign-in screen. The controls only appear when the app draws its own frame.
pub fn window_bar(height: f32) -> TitleBar {
    TitleBar::new().h(px(height)).pl(px(0.)).border_b_0()
}

/// A region that moves the window when dragged and maximizes it on a double
/// click, for the parts of the top edge outside the window bar.
pub fn drag_region(el: Div) -> Div {
    el.on_mouse_down(MouseButton::Left, |ev, window: &mut Window, _| {
        if window.default_prevented() {
            return;
        }
        if ev.click_count >= 2 {
            window.zoom_window();
        } else {
            window.start_window_move();
        }
    })
}

/// A press on a control inside a window bar is the control's, not a drag.
pub fn owns_press(el: Stateful<Div>) -> Stateful<Div> {
    el.on_mouse_down(MouseButton::Left, |_, window: &mut Window, _| window.prevent_default())
}

/// The uppercase label above a sidebar list.
pub fn label(p: &Palette, text: &'static str) -> Div {
    div().text_size(px(11.)).font_weight(gpui_kit::FontWeight::BOLD).text_color(p.muted).child(text.to_uppercase())
}
