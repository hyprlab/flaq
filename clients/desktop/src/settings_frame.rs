//! The settings dialog's frame, shared by the app's settings
//! (the rail's Flaq mark, app_settings.rs) and a server's (the sidebar's gear,
//! settings_view.rs): a rail of sections on the left, the chosen one's pane
//! beside it, over everything it belongs to.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FocusHandle, FontWeight, SharedString, Stateful, Window, div, relative};

use crate::dialog::{on_escape, scrim};
use crate::palette::Palette;
use crate::sidebar::iconbtn;
use crate::ui::{clickable, icon};
use crate::zoom::px;

pub fn hint(p: &Palette, text: impl Into<SharedString>) -> Div {
    div().text_size(px(13.)).text_color(p.muted).child(text.into())
}

/// A section's row in the rail; the caller makes it `clickable` or `unbuilt`.
/// `text` is marked with tr_noop!, and is the row's id as it is.
pub fn nav_row(p: &Palette, text: &'static str, icon_name: &'static str, active: bool) -> Stateful<Div> {
    div()
        .id(text)
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(if active { p.ink } else { p.muted })
        .when(active, |d| d.bg(p.selected))
        .child(icon(icon_name, 18., p.muted))
        .child(tr_dyn!(text))
}

/// The rail, headed by `title` and, smaller, `subtitle`; the caller adds the rows.
pub fn rail(p: &Palette, title: String, subtitle: Option<String>) -> Div {
    div()
        .w(px(232.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(16.))
        .bg(p.panel)
        .rounded_tl(px(18.))
        .rounded_bl(px(18.))
        .border_r_1()
        .border_color(p.line)
        .child(
            div()
                .px(px(10.))
                .pb(px(14.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).truncate().child(title))
                .children(subtitle.map(|s| div().text_size(px(12.5)).text_color(p.muted).truncate().child(s))),
        )
}

/// The chosen section: its title, a refusal to show over it, and its body.
pub struct Pane {
    pub title: String,
    pub error: Option<String>,
    pub body: Div,
}

/// The whole dialog: `rail` and `pane`. The close button and Escape call `close`.
pub fn card(
    p: &Palette,
    id: &'static str,
    rail: Div,
    pane: Pane,
    focus: &FocusHandle,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
) -> Stateful<Div> {
    let Pane { title, error, body } = pane;
    let button = close.clone();
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(58.))
        .px(px(20.))
        .border_b_1()
        .border_color(p.line)
        .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(title))
        .child(
            clickable(iconbtn(p, "settings-close", "close", 20.), p.hover)
                .on_click(move |_, window, cx| button(window, cx)),
        );
    let error = error.map(|e| div().pb(px(12.)).text_size(px(13.5)).text_color(p.danger).child(e));
    let pane = div()
        .id("settings-body")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(28.))
        .py(px(22.))
        .children(error)
        .child(body);
    let card = div()
        .w(px(880.))
        .h(px(620.))
        .max_w(relative(0.94))
        .max_h(relative(0.92))
        .flex()
        .rounded(px(18.))
        .overflow_hidden()
        .bg(p.surface)
        .text_color(p.ink)
        .border_1()
        .border_color(p.line)
        .child(rail)
        .child(div().flex().flex_col().flex_1().min_w_0().child(head).child(pane));
    scrim(id).child(on_escape(card, focus, close))
}
