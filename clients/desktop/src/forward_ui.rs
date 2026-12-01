//! Forward, from a message's menu, as Discord has it: up to five
//! conversations chosen from a searchable list, an optional message sent
//! after it, and the forwarded message drawn with where it came from
//! (flaq_core::forward). Polls are not forwarded.

use flaq_core::conversation::{self, Body, Outgoing, Place as Where};
use flaq_core::models::Message;
use flaq_core::outgoing::Names;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Subscription, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::switcher::{Place, matching, place_row};
use crate::timeline::Row;
use crate::ui::{clickable, field, icon, primary_button, text_box, tick_box};
use crate::workspace::Workspace;
use crate::zoom::px;

/// As many conversations as one forward reaches, as in Discord.
const MOST: usize = 5;

/// Where to forward to, and what to say after it.
pub struct Forwarding {
    pub to: Vec<i64>,
    pub comment: String,
}

pub struct ForwardDialog {
    places: Vec<Place>,
    /// Who said the message, and its first words.
    quoted: (String, String),
    query: Entity<InputState>,
    comment: Entity<InputState>,
    chosen: Vec<i64>,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for ForwardDialog {}
impl EventEmitter<Forwarding> for ForwardDialog {}

impl ForwardDialog {
    pub fn new(places: Vec<Place>, quoted: (String, String), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search")));
        let comment = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Add an optional message…")));
        let sub = cx.subscribe(&query, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        Self { places, quoted, query, comment, chosen: Vec::new(), focus: cx.focus_handle(), _sub: sub }
    }

    fn toggle(&mut self, conv: i64, cx: &mut Context<Self>) {
        if let Some(at) = self.chosen.iter().position(|c| *c == conv) {
            self.chosen.remove(at);
        } else if self.chosen.len() < MOST {
            self.chosen.push(conv);
        }
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        if !self.chosen.is_empty() {
            let comment = self.comment.read(cx).value().trim().to_owned();
            cx.emit(Forwarding { to: self.chosen.clone(), comment });
        }
    }

    fn quote(&self, p: &Palette) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(p.field)
            .border_l(px(3.))
            .border_color(p.line_strong)
            .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).child(self.quoted.0.clone()))
            .child(div().text_size(px(14.)).text_color(p.muted).truncate().child(self.quoted.1.clone()))
    }
}

impl Render for ForwardDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let found: Vec<Place> = matching(&self.places, &self.query.read(cx).value(), 7).into_iter().cloned().collect();
        let full = self.chosen.len() >= MOST;
        let rows = found.iter().map(|place| {
            let (id, on) = (place.conv.id, self.chosen.contains(&place.conv.id));
            place_row(&p, ("forward-to", id as u64), place)
                .when(full && !on, |d| d.opacity(0.5))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(id, cx)))
                .child(tick_box(&p, on, 18., false))
        });
        let send = primary_button(&p, "forward-send", tr!("Send"), self.chosen.is_empty())
            .on_click(cx.listener(|this, _, _, cx| this.send(cx)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(&p, tr!("Forward to"), &self.query))
            .child(div().text_size(px(12.5)).text_color(p.faint).child(tr!("Choose up to five.")))
            .child(div().flex().flex_col().gap(px(2.)).children(rows))
            .child(self.quote(&p))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().child(text_box(&p, &self.comment)))
                    .child(send),
            );
        frame(&p, tr!("Forward"), &self.focus, closer(cx), body)
    }
}

impl Workspace {
    pub fn open_forward(&mut self, m: &Message, window: &mut Window, cx: &mut Context<Self>) {
        let who = m.user_id.and_then(|id| self.user(id)).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let quoted = (who, crate::replies::excerpt(self, m.id).unwrap_or_default());
        let view = cx.new(|cx| ForwardDialog::new(self.places(), quoted, window, cx));
        let m = m.clone();
        let sent = cx.subscribe_in(&view, window, move |this, _, ev: &Forwarding, window, cx| {
            this.forward(&m, &ev.to, &ev.comment, cx);
            this.close_overlay(window, cx);
        });
        sent.detach();
        self.show_dialog(view, window, cx);
    }

    fn forward(&mut self, m: &Message, to: &[i64], comment: &str, cx: &mut Context<Self>) {
        let Some(body) = self.row_of(m.id).map(|r| r.body.clone()) else { return };
        for conv in to.iter().copied() {
            let (client, keyring, m, body) = (self.client.clone(), self.keyring.clone(), m.clone(), body.clone());
            let (handles, channels) = self.name_maps();
            let comment = (!comment.is_empty()).then(|| Outgoing { text: comment.to_owned(), ..Outgoing::default() });
            self.run(
                async move {
                    let names = Names { handles: &handles, channels: &channels };
                    let out = flaq_core::forward::outgoing(&client, &m, &body).await?;
                    let local = crate::workspace::local_id();
                    conversation::send(&client, &keyring, conv, &out, &names, Where::default(), &local).await?;
                    if let Some(said) = comment {
                        let local = crate::workspace::local_id();
                        conversation::send(&client, &keyring, conv, &said, &names, Where::default(), &local).await?;
                    }
                    Ok(())
                },
                cx,
            );
        }
    }
}

/// A forwarded message's frame: "Forwarded" over what it says, and where it
/// came from under it, a click away when you can see it there.
pub fn forwarded(ws: &Workspace, row: &Row, said: Div, p: &Palette) -> Div {
    let Body::Text { forward: Some(from), .. } = &row.body else { return said };
    let place = ws
        .convs
        .get(&from.conversation_id)
        .map(|c| if c.is_channel() { format!("#{}", ws.title(c)) } else { ws.title(c) });
    let when = crate::time::parse(&from.at).map(|t| crate::time::stamp(t.timestamp(), 'f')).unwrap_or_default();
    let origin = match &place {
        Some(name) => format!("{name} · {when}"),
        None => when,
    };
    let (weak, conv, msg) = (ws.weak.clone(), from.conversation_id, from.message_id);
    let footer = clickable(div().id(("forwarded-from", row.m.id as u64)), p.hover)
        .px(px(4.))
        .rounded(px(5.))
        .text_size(px(12.5))
        .text_color(p.faint)
        .when(place.is_some(), |d| {
            d.on_click(move |_, window, cx| {
                let _ = weak.update(cx, |ws, cx| ws.jump_to(conv, msg, window, cx));
            })
        })
        .child(origin);
    let head = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .italic()
        .text_color(p.muted)
        .child(icon("forward", 14., p.muted))
        .child(tr!("Forwarded"));
    div()
        .mt(px(2.))
        .pl(px(12.))
        .border_l(px(3.))
        .border_color(p.line_strong)
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(head)
        .child(said)
        .child(div().flex().child(footer))
}
