//! A new message: choose people, then the direct or group
//! message with exactly them opens, made if it's new.

use flaq_core::api::Client;
use flaq_core::models::User;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, EventEmitter, FocusHandle, FontWeight, Subscription, Window, div};
use serde_json::json;

use crate::dialog::{DialogEvent, Form, FormState, closer, create, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::ui::{avatar, clickable, field, icon, primary_button};
use crate::zoom::px;

/// Up to nine people with you, as the server allows.
const MOST: usize = 8;
const SHOWN: usize = 8;

pub struct NewDm {
    client: Client,
    people: Vec<User>,
    query: gpui_kit::Entity<InputState>,
    chosen: Vec<i64>,
    state: FormState,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for NewDm {}

impl Form for NewDm {
    fn form(&mut self) -> &mut FormState {
        &mut self.state
    }
}

impl NewDm {
    /// `people`: everyone the app knows but you.
    pub fn new(client: Client, mut people: Vec<User>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        people.retain(|u| u.is_active);
        people.sort_by_key(|u| u.display_name.to_lowercase());
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("A name or @handle")));
        let sub = cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => this.start(cx),
            _ => cx.notify(),
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        let focus = cx.focus_handle();
        Self { client, people, query, chosen: Vec::new(), state: FormState::default(), focus, _sub: sub }
    }

    fn toggle(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        match self.chosen.iter().position(|c| *c == id) {
            Some(at) => {
                self.chosen.remove(at);
            }
            None => self.chosen.push(id),
        }
        self.query.update(cx, |q, cx| {
            q.set_value("", window, cx);
            q.focus(window, cx);
        });
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_empty() || self.chosen.len() > MOST {
            return;
        }
        let body = json!({"user_ids": self.chosen});
        let client = self.client.clone();
        create(self, &client, "/api/v1/dms", body, cx);
    }

    /// The people whose name or handle has what was typed, not yet chosen.
    fn matches(&self, cx: &Context<Self>) -> Vec<&User> {
        let typed = self.query.read(cx).value().trim().trim_start_matches('@').to_lowercase();
        self.people
            .iter()
            .filter(|u| !self.chosen.contains(&u.id))
            .filter(|u| typed.is_empty() || u.display_name.to_lowercase().contains(&typed) || u.handle.contains(&typed))
            .take(SHOWN)
            .collect()
    }

    fn person(&self, p: &Palette, u: &User, chosen: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let id = u.id;
        clickable(div().id(("person", id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(10.))
            .when(chosen, |d| d.bg(p.selected))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle(id, window, cx)))
            .child(avatar(Some(u), id, 28., cx))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(u.display_name.clone()))
            .child(div().text_size(px(13.)).text_color(p.muted).child(format!("@{}", u.handle)))
            .when(chosen, |d| d.child(div().ml_auto().child(icon("close", 16., p.muted))))
    }

    fn body(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let chosen: Vec<&User> = self.chosen.iter().filter_map(|id| self.people.iter().find(|u| u.id == *id)).collect();
        let too_many = self.chosen.len() > MOST;
        let note = if too_many {
            Some(tr!("A group message has at most nine people, you included."))
        } else {
            self.state.error.clone()
        };
        let label = if self.state.busy { tr!("Opening…") } else { tr!("Start") };
        let rows: Vec<_> = chosen.iter().map(|u| self.person(p, u, true, cx).into_any_element()).collect();
        let found: Vec<_> =
            self.matches(cx).into_iter().map(|u| self.person(p, u, false, cx).into_any_element()).collect();
        let typed = !self.query.read(cx).value().trim().is_empty();
        let nobody = (typed && found.is_empty())
            .then(|| div().px(px(10.)).text_size(px(13.5)).text_color(p.muted).child(tr!("No one matches.")));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(p, tr!("To"), &self.query))
            .child(div().flex().flex_col().children(rows))
            .child(div().flex().flex_col().children(found).children(nobody))
            .children(note.map(|n| div().text_size(px(13.5)).text_color(p.danger).child(n)))
            .child(
                div().flex().justify_end().child(
                    primary_button(p, "start-dm", label, self.state.busy)
                        .when(self.chosen.is_empty() || too_many, |b| b.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
                ),
            )
    }
}

impl Render for NewDm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let body = self.body(&p, cx);
        frame(&p, tr!("New message"), &self.focus, closer(cx), body)
    }
}
