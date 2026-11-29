//! A new channel: its name, what it's for, and whether only
//! the people added can find it. It opens once made.

use flaq_core::api::Client;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Subscription, Window, div, px,
};
use serde_json::json;

use crate::dialog::{DialogEvent, Form, FormState, closer, create, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::ui::{clickable, field, icon, primary_button};

pub struct NewChannel {
    client: Client,
    name: Entity<InputState>,
    purpose: Entity<InputState>,
    private: bool,
    state: FormState,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<DialogEvent> for NewChannel {}

impl Form for NewChannel {
    fn form(&mut self) -> &mut FormState {
        &mut self.state
    }
}

impl NewChannel {
    pub fn new(client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // Translators: an example of a channel's name, in lower case.
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("plans")));
        let purpose = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("What it is for (optional)")));
        let subs = [&name, &purpose]
            .map(|input| {
                cx.subscribe(input, |this: &mut Self, _, ev: &InputEvent, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.submit(cx);
                    }
                })
            })
            .into();
        name.update(cx, |n, cx| n.focus(window, cx));
        let focus = cx.focus_handle();
        Self { client, name, purpose, private: false, state: FormState::default(), focus, _subs: subs }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let name = text(&self.name).trim_start_matches('#').to_owned();
        if name.is_empty() {
            self.state.error = Some(tr!("Give the channel a name."));
            return cx.notify();
        }
        let body = json!({"name": name, "purpose": text(&self.purpose), "private": self.private, "member_ids": []});
        let client = self.client.clone();
        create(self, &client, "/api/v1/channels", body, cx);
    }

    fn privacy(&self, p: &Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let box_ = div()
            .size(px(18.))
            .flex_none()
            .rounded(px(5.))
            .border_1()
            .border_color(if self.private { p.accent } else { p.line_strong })
            .when(self.private, |d| d.bg(p.accent_fill))
            .flex()
            .items_center()
            .justify_center()
            .when(self.private, |d| d.child(icon("tick", 13., p.accent_ink)));
        clickable(div().id("private"), p.hover)
            .flex()
            .items_start()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(10.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.private = !this.private;
                cx.notify();
            }))
            .child(box_)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(tr!("Private")))
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(p.muted)
                            .child(tr!("Only the people added can find it and read it.")),
                    ),
            )
    }

    fn body(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let label = if self.state.busy { tr!("Creating…") } else { tr!("Create channel") };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(field(p, tr!("Name"), &self.name))
            .child(field(p, tr!("Purpose"), &self.purpose))
            .child(self.privacy(p, cx))
            .children(self.state.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div().flex().justify_end().child(
                    primary_button(p, "create-channel", label, self.state.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                ),
            )
    }
}

impl Render for NewChannel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let body = self.body(&p, cx);
        frame(&p, tr!("New channel"), &self.focus, closer(cx), body)
    }
}
