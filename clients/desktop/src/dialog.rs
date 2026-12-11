//! The app's windows (dialogs, settings) as sheets: each fills the main area
//! beside the rail, dimming nothing, under a bar with a back arrow, its
//! title and the window controls. The arrow and Escape close it. A sheet
//! fades in over what it covers, and its body (each section's, in
//! settings) rises the last few pixels into place.

use std::rc::Rc;

use flaq_core::api::Client;
use flaq_core::conversation;
use flaq_core::models::Conversation;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, EventEmitter, FocusHandle, FontWeight, KeyDownEvent, SharedString, Window, div};
use serde_json::Value;

use crate::chrome::{WindowBar, inner_radius};
use crate::io::io;
use crate::motion::{SMOOTH, arrive, fade_in};
use crate::palette::palette;
use crate::sidebar::{SIDEBAR_W, iconbtn};
use crate::ui::clickable;
use crate::zoom::px;

/// What a dialog asks of the workspace.
pub enum DialogEvent {
    Close,
    /// Show this conversation, new or found.
    Open(Box<Conversation>),
    /// Show the security code with this person.
    Security(i64),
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

type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// One of the app's windows, filling the main area beside the rail: a bar
/// with a back arrow at its left, its title and the window controls, `rail` (a
/// settings window's sections) at its left, and `body` below the bar.
#[derive(IntoElement)]
pub struct Sheet {
    id: &'static str,
    title: SharedString,
    focus: FocusHandle,
    close: Close,
    rail: Option<Div>,
    body: Div,
}

impl Sheet {
    pub fn new(
        id: &'static str,
        title: impl Into<SharedString>,
        focus: &FocusHandle,
        close: impl Fn(&mut Window, &mut App) + 'static,
        body: Div,
    ) -> Self {
        Self { id, title: title.into(), focus: focus.clone(), close: Rc::new(close), rail: None, body }
    }

    pub fn rail(mut self, rail: Div) -> Self {
        self.rail = Some(rail);
        self
    }
}

impl RenderOnce for Sheet {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let corner = inner_radius(window);
        let Sheet { id, title, focus, close, rail, body } = self;
        let button = close.clone();
        // Back out at the top left, as Discord's settings do.
        let back = clickable(iconbtn(&p, "sheet-back", "back", 22.), p.hover)
            .on_click(move |_, window, cx| button(window, cx));
        let key = SharedString::from(format!("{id}-{title}"));
        let head = div().flex_1().min_w_0().truncate().text_size(px(17.)).font_weight(FontWeight::BOLD).child(title);
        let bar = |ends: (bool, bool)| WindowBar::new().ends(ends.0, ends.1).h(px(58.)).px(px(10.)).gap(px(8.));
        let underlined = |bar: WindowBar| div().flex_none().border_b_1().border_color(p.line).child(bar);
        let (side, top) = match rail {
            // With a rail of sections, the back arrow heads the rail.
            Some(rail) => {
                let side = div()
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(underlined(bar((true, false)).child(back)).w(px(SIDEBAR_W)).bg(p.panel).border_r_1())
                    .child(div().id("sheet-rail").flex_1().min_h_0().overflow_y_scroll().child(rail.min_h_full()));
                (Some(side), bar((false, true)).pl(px(28.)).child(head))
            }
            None => (None, bar((true, true)).child(back).child(head)),
        };
        let scroller =
            div().id("sheet-body").flex_1().min_h_0().overflow_y_scroll().px(px(28.)).py(px(22.)).child(arrive(
                body.max_w(px(720.)),
                key,
                10.,
                SMOOTH,
            ));
        let pane = div().flex().flex_col().flex_1().min_w_0().child(underlined(top)).child(scroller);
        let sheet = div()
            .size_full()
            .flex()
            .bg(p.surface)
            .text_color(p.ink)
            .rounded_tr(corner)
            .rounded_br(corner)
            .children(side)
            .child(pane);
        let sheet = on_escape(sheet, &focus, move |window, cx| close(window, cx));
        div().id(id).occlude().absolute().inset_0().child(fade_in(
            sheet,
            SharedString::from(format!("{id}-in")),
            SMOOTH,
        ))
    }
}

/// A dialog: `body` on a sheet titled `title`.
pub fn frame(
    title: impl Into<SharedString>,
    focus: &FocusHandle,
    close: impl Fn(&mut Window, &mut App) + 'static,
    body: impl IntoElement,
) -> Sheet {
    Sheet::new("dialog", title, focus, close, div().w_full().child(body))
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
        let reply = io(async move { conversation::post(&client, path, &body).await }).await;
        let _ = this.update(cx, |this, cx| {
            this.form().busy = false;
            match reply {
                Ok(conv) => cx.emit(DialogEvent::Open(Box::new(conv))),
                Err(err) => this.form().error = Some(err.message),
            }
            cx.notify();
        });
    })
    .detach();
}
