//! The toolbar over a message under the pointer: reply in a thread, react,
//! and, on your own, edit or delete (an admin may delete anyone's).

use flaq_core::conversation::Body;
use flaq_core::models::{FileEntry, Message};
use flaq_core::outgoing::editable;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, StyleRefinement, Visibility, Window, div, px};

use crate::message_dialogs::{DeleteMessage, EditMessage, NameMaps};
use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::icon;
use crate::workspace::Workspace;

#[derive(Clone, Copy)]
pub enum Action {
    Reply,
    React,
    Edit,
    Delete,
}

impl Action {
    fn icon(self) -> &'static str {
        match self {
            Action::Reply => "thread",
            Action::React => "emoji-add",
            Action::Edit => "edit",
            Action::Delete => "delete",
        }
    }

    /// Marked with tr_noop!: the button's id as it is, its tooltip translated.
    fn tip(self) -> &'static str {
        match self {
            Action::Reply => tr_noop!("Reply in thread"),
            Action::React => tr_noop!("Add a reaction"),
            Action::Edit => tr_noop!("Edit"),
            Action::Delete => tr_noop!("Delete"),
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
    if !in_thread && m.thread_id.is_none() {
        out.push(Action::Reply);
    }
    if readable {
        out.push(Action::React);
    }
    if mine && readable {
        out.push(Action::Edit);
    }
    if mine || ws.me.is_admin {
        out.push(Action::Delete);
    }
    out
}

fn hidden() -> Div {
    let mut d = div();
    d.style().visibility = Some(Visibility::Hidden);
    d
}

/// Shown while the pointer is over its message ("msg" group).
pub fn toolbar(ws: &Workspace, row: &Row, in_thread: bool, p: &Palette) -> Option<Div> {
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
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |ws, cx| ws.act_on(act, &m, window, cx));
            })
            .child(icon(act.icon(), 17., p.muted))
    });
    Some(
        hidden()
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
            .group_hover("msg", |mut s: StyleRefinement| {
                s.visibility = Some(Visibility::Visible);
                s
            })
            .children(buttons),
    )
}

impl Workspace {
    pub fn act_on(&mut self, act: Action, m: &Message, window: &mut Window, cx: &mut Context<Self>) {
        match act {
            Action::Reply => self.open_thread(m.conversation_id, m.id, window, cx),
            Action::React => self.open_reactions(m.clone(), window, cx),
            Action::Edit => {
                let Some((text, files)) = self.text_of(m) else { return };
                let handles = self.users.values().map(|u| (u.id, u.handle.clone())).collect();
                let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.id, c.name.clone())).collect();
                let typed = editable(&text, &handles, &channels);
                let (handles, channels) = self.name_maps();
                let names = NameMaps { handles, channels };
                let both = (self.client.clone(), self.keyring.clone());
                let view = cx.new(|cx| EditMessage::new(both, (m.clone(), files), typed, names, window, cx));
                self.show_dialog(view, window, cx);
            }
            Action::Delete => {
                let client = self.client.clone();
                let view = cx.new(|cx| DeleteMessage::new(client, m.id, window, cx));
                self.show_dialog(view, window, cx);
            }
        }
    }

    /// A message's opened text and files, from the conversation or the
    /// thread it shows in.
    fn text_of(&self, m: &Message) -> Option<(String, Vec<FileEntry>)> {
        let in_conv = self.timelines.get(&m.conversation_id).map(|t| &t.rows);
        let in_thread = self.thread.as_ref().map(|t| &t.timeline.rows);
        let row = in_conv.into_iter().chain(in_thread).flatten().find(|r| r.m.id == m.id)?;
        match &row.body {
            Body::Text { text, files, .. } => Some((text.clone(), files.clone())),
            _ => None,
        }
    }
}
