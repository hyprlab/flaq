//! The toolbar over a message under the pointer: reply in a thread, react,
//! and, on your own, edit or delete (an admin may delete anyone's).

use flaq_core::conversation::Body;
use flaq_core::models::Message;
use flaq_core::outgoing::editable;
use gpui_kit::prelude::*;
use gpui_kit::{AnimationElement, AppContext, Context, Div, Window, div};

use crate::io::io;
use crate::message_dialogs::{DeleteMessage, EditMessage, NameMaps, Said};
use crate::motion::{QUICK, arrive};
use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::icon;
use crate::workspace::Workspace;
use crate::zoom::px;

#[derive(Clone, Copy)]
pub enum Action {
    /// Inline, as Discord replies.
    Reply,
    /// In the message's thread.
    Thread,
    React,
    Edit,
    Delete,
    Pin,
    Save,
    MarkUnread,
    Forward,
    /// The menu of everything else (popover.rs).
    More,
}

impl Action {
    fn icon(self) -> &'static str {
        match self {
            Action::Reply => "reply",
            Action::Thread => "thread",
            Action::React => "emoji-add",
            Action::Edit => "edit",
            Action::Delete => "delete",
            Action::Pin => "pin",
            Action::Save => "bookmark",
            Action::MarkUnread => "unread",
            Action::Forward => "forward",
            Action::More => "more",
        }
    }

    /// Marked with tr_noop!: the button's id as it is, its tooltip translated.
    fn tip(self) -> &'static str {
        match self {
            Action::Reply => tr_noop!("Reply"),
            Action::Thread => tr_noop!("Reply in thread"),
            Action::React => tr_noop!("Add a reaction"),
            Action::Edit => tr_noop!("Edit"),
            Action::Delete => tr_noop!("Delete"),
            Action::Pin => tr_noop!("Pin"),
            Action::Save => tr_noop!("Save"),
            Action::MarkUnread => tr_noop!("Mark unread"),
            Action::Forward => tr_noop!("Forward"),
            Action::More => tr_noop!("More"),
        }
    }
}

/// What can be done to this message, by you, here.
fn actions(ws: &Workspace, row: &Row, in_thread: bool) -> Vec<Action> {
    let m = &row.m;
    if m.deleted || m.kind == "system" {
        return Vec::new();
    }
    let mine = m.user_id == Some(ws.me.id);
    let readable = matches!(row.body, Body::Text { .. });
    let mut out = Vec::new();
    if readable {
        out.push(Action::React);
    }
    // As in Discord, a poll isn't edited.
    if mine && readable && m.poll.is_none() {
        out.push(Action::Edit);
    }
    if readable && !in_thread {
        out.push(Action::Reply);
    }
    if !in_thread && m.thread_id.is_none() {
        out.push(Action::Thread);
    }
    out.push(Action::More);
    out
}

/// Shown while the pointer is over its message: it drops the last few
/// pixels into place as it fades in.
pub fn toolbar(ws: &Workspace, row: &Row, in_thread: bool, p: &Palette) -> Option<AnimationElement<Div>> {
    if ws.hovered_msg != Some(row.m.id) {
        return None;
    }
    let acts = actions(ws, row, in_thread);
    if acts.is_empty() {
        return None;
    }
    let (m, hover) = (row.m.clone(), p.hover);
    let buttons = acts.into_iter().map(|act| {
        let (weak, m) = (ws.weak.clone(), m.clone());
        div()
            .id((act.tip(), m.id as u64))
            .size(px(30.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tr_dyn!(act.tip())).build(window, cx))
            .on_click(move |ev, window, cx| {
                let _ = weak.update(cx, |ws, cx| match act {
                    Action::More => ws.message_menu_at(&m, ev.position(), in_thread, window, cx),
                    _ => ws.act_on(act, &m, window, cx),
                });
            })
            .child(icon(act.icon(), 17., p.muted))
    });
    let bar = div()
        .absolute()
        .top(px(-14.))
        .right(px(20.))
        .flex()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(10.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .shadow_sm()
        .children(buttons);
    Some(arrive(bar, ("msgbar", m.id as u64), -4., QUICK))
}

impl Workspace {
    /// Notes the message the pointer is over, or that it left `id`.
    pub fn hover_message(&mut self, id: i64, over: bool, cx: &mut Context<Self>) {
        match (over, self.hovered_msg == Some(id)) {
            (true, false) => self.hovered_msg = Some(id),
            (false, true) => self.hovered_msg = None,
            _ => return,
        }
        cx.notify();
    }

    pub fn act_on(&mut self, act: Action, m: &Message, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Action::Thread => self.open_thread(m.conversation_id, m.id, window, cx),
            Action::Reply => {
                // Discord mentions whoever you answer, unless it is you.
                let ping = m.user_id.filter(|id| *id != self.me.id);
                self.replying = Some((Box::new(m.clone()), ping.is_some()));
                self.composer.update(cx, |c, cx| c.focus(window, cx));
                cx.notify();
            }
            Action::React => self.open_reactions(m.clone(), window, cx),
            Action::Forward => self.open_forward(m, window, cx),
            Action::Edit => {
                let Some((text, mut said)) = self.text_of(m) else { return };
                said.previews = self.makes_previews(m.conversation_id, cx);
                let typed = self.typed_form(&text);
                let (handles, channels) = self.name_maps();
                let names = NameMaps { handles, channels, roles: self.mentionable() };
                let both = (self.client.clone(), self.keyring.clone());
                let view = cx.new(|cx| EditMessage::new(both, (m.clone(), said), typed, names, window, cx));
                self.show_dialog(view, window, cx);
            }
            Action::Delete => {
                let client = self.client.clone();
                let view = cx.new(|cx| DeleteMessage::new(client, m.id, window, cx));
                self.show_dialog(view, window, cx);
            }
            Action::Pin => self.toggle(&format!("/api/v1/messages/{}/pin", m.id), !m.pinned, cx),
            Action::Save => {
                let on = !self.saved.contains(&m.id);
                self.toggle(&format!("/api/v1/messages/{}/save", m.id), on, cx);
            }
            Action::MarkUnread => self.mark_unread(m, cx),
            Action::More => {}
        }
    }

    pub fn message_menu_at(
        &mut self,
        m: &Message,
        at: gpui_kit::Point<gpui_kit::Pixels>,
        in_thread: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if m.deleted || m.kind == "system" {
            return;
        }
        self.show_popover(crate::popover::Popover::Message { m: Box::new(m.clone()), at, in_thread }, window, cx);
    }

    /// POST to turn something on, DELETE to turn it off; the event that
    /// follows shows the change.
    fn toggle(&mut self, path: &str, on: bool, cx: &mut Context<Self>) {
        let (client, path) = (self.client.clone(), path.to_owned());
        let method = if on { flaq_core::api::Method::POST } else { flaq_core::api::Method::DELETE };
        cx.spawn(async move |this, cx| {
            let done = io(async move { client.act(method, &path, None).await }).await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Reads up to the message before this one, so it and what follows count
    /// as unread again: the conversation is left, as Discord does, so it shows.
    fn mark_unread(&mut self, m: &Message, cx: &mut Context<Self>) {
        let conv_id = m.conversation_id;
        let Some(t) = self.timelines.get(&conv_id) else { return };
        let before = t.rows.iter().rev().map(|r| r.m.id).find(|id| *id < m.id).unwrap_or(0);
        let after = t.rows.iter().filter(|r| r.m.id >= m.id && r.m.user_id != Some(self.me.id)).count() as i64;
        if let Some(c) = self.convs.get_mut(&conv_id) {
            c.unread = after.max(1);
            if let Some(mine) = c.membership.as_mut() {
                mine.last_read_id = Some(before);
            }
        }
        if let Some(t) = self.timelines.get_mut(&conv_id) {
            t.read_up_to = Some(before);
        }
        let client = self.client.clone();
        let body = serde_json::json!({"message_id": before});
        cx.background_spawn(io(async move {
            let path = format!("/api/v1/conversations/{conv_id}/read");
            let _ = client.act(flaq_core::api::Method::POST, &path, Some(&body)).await;
        }))
        .detach();
        cx.notify();
    }

    /// The message with this id, wherever it shows: the conversation on
    /// screen, another loaded, or the thread.
    pub fn row_of(&self, id: i64) -> Option<&Row> {
        let thread = self.thread.as_ref().map(|t| &t.timeline);
        self.timelines.values().chain(thread).flat_map(|t| &t.rows).find(|r| r.m.id == id)
    }

    /// Your newest message in the conversation on screen, to edit.
    pub fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.active.and_then(|id| self.timelines.get(&id)) else { return };
        let mine = |r: &&Row| r.m.user_id == Some(self.me.id) && !r.m.deleted && matches!(r.body, Body::Text { .. });
        if let Some(m) = t.rows.iter().rev().find(mine).map(|r| r.m.clone()) {
            self.act_on(Action::Edit, &m, window, cx);
        }
    }

    /// A message's text as it would be typed: people by handle, channels by
    /// name.
    pub fn typed_form(&self, text: &str) -> String {
        let handles = self.users.values().map(|u| (u.id, u.handle.clone())).collect();
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.id, c.name.clone())).collect();
        crate::autocomplete::typed_roles(&editable(text, &handles, &channels), &self.mentionable())
    }

    /// A message's opened text and files, from the conversation or the
    /// thread it shows in.
    pub fn text_of(&self, m: &Message) -> Option<(String, Said)> {
        match &self.row_of(m.id)?.body {
            Body::Text { text, files, fmt, embeds, .. } => {
                let said = Said { files: files.clone(), fmt: *fmt, embeds: embeds.clone(), previews: false };
                Some((text.clone(), said))
            }
            _ => None,
        }
    }
}
