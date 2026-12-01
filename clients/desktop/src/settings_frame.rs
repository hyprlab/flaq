//! The settings dialog's frame, shared by the app's settings
//! (the rail's Flaq mark, app_settings.rs) and a server's (the sidebar's gear,
//! settings_view.rs): a rail of sections on the left, the chosen one's pane
//! beside it, on a sheet over the main area (dialog.rs).

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, FocusHandle, FontWeight, SharedString, Stateful, Window, div};

use crate::dialog::Sheet;
use crate::palette::Palette;
use crate::sidebar::SIDEBAR_W;
use crate::ui::icon;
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
        .w(px(SIDEBAR_W))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(16.))
        .bg(p.panel)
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

/// The whole window: `rail` and `pane`. The close button and Escape call `close`.
pub fn card(
    p: &Palette,
    id: &'static str,
    rail: Div,
    pane: Pane,
    focus: &FocusHandle,
    close: impl Fn(&mut Window, &mut App) + 'static,
) -> Sheet {
    let Pane { title, error, body } = pane;
    let error = error.map(|e| div().pb(px(12.)).text_size(px(13.5)).text_color(p.danger).child(e));
    Sheet::new(id, title, focus, close, div().w_full().children(error).child(body)).rail(rail)
}
