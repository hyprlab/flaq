//! Dialogs over the app (modal.css): the dimmed backdrop, and the frame a
//! dialog's form sits in, with its title and close button. Escape closes it.

use flaq_core::api::{Client, Method};
use flaq_core::models::Conversation;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, Stateful, Window, div, hsla, px, relative,
};
use serde::Deserialize;
use serde_json::Value;

use crate::io::io;
use crate::palette::Palette;
use crate::sidebar::iconbtn;
use crate::ui::clickable;

/// What a dialog asks of the workspace.
pub enum DialogEvent {
    Close,
    /// Show this conversation, new or found.
    Open(Box<Conversation>),
}

/// The dimmed layer over the whole app that holds a dialog in its middle.
pub fn scrim(id: &'static str) -> Stateful<Div> {
    div().id(id).occlude().absolute().inset_0().bg(hsla(0., 0., 0., 0.45)).flex().items_center().justify_center()
}

/// A click on something that can't take focus leaves none, and Escape must
/// still reach the dialog: call from its render.
pub fn keep_focus(focus: &FocusHandle, window: &mut Window, cx: &mut App) {
    if window.focused(cx).is_none() {
        focus.focus(window, cx);
    }
}

/// Calls `close` on Escape, from anywhere in the dialog.
pub fn on_escape(el: Div, focus: &FocusHandle, close: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    el.track_focus(focus).on_key_down(move |ev: &KeyDownEvent, window, cx| {
        if ev.keystroke.key == "escape" {
            close(window, cx);
        }
    })
}

/// A titled card with a close button around `body`, on the scrim.
pub fn frame(
    p: &Palette,
    title: &'static str,
    focus: &FocusHandle,
    close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    body: impl IntoElement,
) -> Stateful<Div> {
    let button = close.clone();
    let head = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(58.))
        .pl(px(22.))
        .pr(px(12.))
        .border_b_1()
        .border_color(p.line)
        .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(title))
        .child(
            clickable(iconbtn(p, "dialog-close", "close", 20.), p.hover)
                .on_click(move |_, window, cx| button(window, cx)),
        );
    let card = div()
        .w(px(480.))
        .max_w(relative(0.94))
        .max_h(relative(0.86))
        .flex()
        .flex_col()
        .rounded(px(18.))
        .bg(p.surface)
        .text_color(p.ink)
        .border_1()
        .border_color(p.line)
        .child(head)
        .child(div().id("dialog-body").flex_1().min_h_0().overflow_y_scroll().p(px(22.)).child(body));
    scrim("dialog").child(on_escape(card, focus, close))
}

/// A form's progress: sending, and the server's refusal to show.
#[derive(Default)]
pub struct FormState {
    pub busy: bool,
    pub error: Option<String>,
}

pub trait Form: EventEmitter<DialogEvent> {
    fn form(&mut self) -> &mut FormState;
}

/// The `close` a dialog hands to `frame`: it asks the workspace to close it.
pub fn closer<T: EventEmitter<DialogEvent>>(cx: &Context<T>) -> impl Fn(&mut Window, &mut App) + Clone + 'static {
    let this = cx.entity().downgrade();
    move |_, cx| {
        let _ = this.update(cx, |_, cx| cx.emit(DialogEvent::Close));
    }
}

#[derive(Deserialize)]
struct Created {
    conversation: Conversation,
}

/// Posts `body` to `path`, which answers with a conversation, and opens it.
pub fn create<T: Form>(this: &mut T, client: &Client, path: &'static str, body: Value, cx: &mut Context<T>) {
    let form = this.form();
    if form.busy {
        return;
    }
    (form.busy, form.error) = (true, None);
    cx.notify();
    let client = client.clone();
    cx.spawn(async move |this, cx| {
        let reply = io(async move { client.call::<Created>(Method::POST, path, Some(&body)).await }).await;
        let _ = this.update(cx, |this, cx| {
            this.form().busy = false;
            match reply {
                Ok(reply) => cx.emit(DialogEvent::Open(Box::new(reply.conversation))),
                Err(err) => this.form().error = Some(err.message),
            }
            cx.notify();
        });
    })
    .detach();
}
