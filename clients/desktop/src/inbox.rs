//! The Inbox, as Discord's, from the tray button in a conversation's bar:
//! For You lists friend requests waiting, then mentions of you and
//! reactions to your messages, each a click from its message; Unreads lists
//! the conversations with something new, each to open or mark read, and
//! all of them at once.

use flaq_core::conversation::open_all;
use flaq_core::lists::{self, Why};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, Pixels, Point, Window, div};

use crate::io::io;
use crate::messages::content;
use crate::palette::Palette;
use crate::popover::Popover;
use crate::timeline::Row;
use crate::ui::{avatar, clickable, ghost, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

pub struct Inbox {
    pub at: Point<Pixels>,
    pub unreads: bool,
    /// For You's entries, once fetched: why each is there, and its message.
    pub items: Option<Vec<(Why, Row)>>,
}

impl Workspace {
    pub fn open_inbox(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_popover(Popover::Inbox(Box::new(Inbox { at, unreads: false, items: None })), window, cx);
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let items = lists::activity(&client).await?;
                let mut out = Vec::new();
                for item in items {
                    let bodies = open_all(&keyring, &item.messages).await;
                    if let (Some(m), Some(body)) = (item.messages.into_iter().next(), bodies.into_iter().next()) {
                        out.push((item.why, Row::new(m, body)));
                    }
                }
                Ok::<_, flaq_core::api::ApiError>(out)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match fetched {
                    Ok(found) => {
                        if let Some(Popover::Inbox(inbox)) = this.popover.as_mut() {
                            inbox.items = Some(found);
                        }
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn inbox_tab(&self, p: &Palette, unreads: bool, now: bool, text: String, cx: &mut Context<Self>) -> AnyElement {
        clickable(div().id(("inbox-tab", unreads as u64)), p.hover)
            .px(px(10.))
            .py(px(4.))
            .rounded(px(8.))
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if now { p.ink } else { p.muted })
            .when(now, |d| d.bg(p.selected))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Popover::Inbox(inbox)) = this.popover.as_mut() {
                    inbox.unreads = unreads;
                }
                cx.notify();
            }))
            .child(text)
            .into_any_element()
    }

    fn for_you(&self, p: &Palette, items: Option<&[(Why, Row)]>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let asked: Vec<i64> = self
            .relations
            .iter()
            .filter(|(_, k)| **k == flaq_core::people::Kind::Incoming)
            .map(|(id, _)| *id)
            .collect();
        let mut out: Vec<AnyElement> = asked
            .into_iter()
            .map(|id| {
                let name = self.user(id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
                entry(p, ("inbox-friend", id as u64))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.close_popover(cx);
                        this.friends_tab = crate::friends_ui::Tab::Pending;
                        this.show_view(crate::views::View::People, window, cx);
                    }))
                    .child(avatar(self.user(id), id, 32., cx))
                    .child(div().text_size(px(14.)).child(tr!("{name} sent you a friend request.", name = name)))
                    .into_any_element()
            })
            .collect();
        match items {
            None => out.push(quiet(p, tr!("Loading…"))),
            Some([]) if out.is_empty() => {
                out.push(quiet(p, tr!("Nothing for you yet. Mentions and reactions to your messages show here.")))
            }
            Some(items) => out.extend(items.iter().map(|(why, row)| self.inbox_item(p, why, row, cx))),
        }
        out
    }

    fn inbox_item(&self, p: &Palette, why: &Why, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let m = &row.m;
        let (conv, id) = (m.conversation_id, m.id);
        let place = self.convs.get(&conv).map(|c| if c.is_channel() { format!("#{}", c.name) } else { self.title(c) });
        let what = match why {
            Why::Reaction { emoji, user_id } => {
                let who = self.user(*user_id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
                tr!("{name} reacted {emoji}", name = who, emoji = emoji)
            }
            _ => {
                let who =
                    m.user_id.and_then(|u| self.user(u)).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
                tr!("{name} mentioned you", name = who)
            }
        };
        let sender = m.user_id.unwrap_or_default();
        entry(p, ("inbox-item", id as u64))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_popover(cx);
                this.jump_to(conv, id, window, cx);
            }))
            .child(avatar(self.user(sender), sender, 32., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .text_size(px(12.5))
                            .text_color(p.muted)
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.ink).child(what))
                            .children(place.map(|t| div().truncate().child(t))),
                    )
                    .child(div().max_h(px(66.)).overflow_hidden().child(content(self, row, cx))),
            )
            .into_any_element()
    }

    fn unreads_list(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut unread: Vec<_> = self.convs.values().filter(|c| c.membership.is_some() && c.unread > 0).collect();
        unread.sort_by(|a, b| b.last_message_at.cmp(&a.last_message_at));
        if unread.is_empty() {
            return vec![quiet(p, tr!("You're all caught up."))];
        }
        let ids: Vec<i64> = unread.iter().map(|c| c.id).collect();
        let all = ghost(p, "inbox-read-all", tr!("Mark All Read")).on_click(cx.listener(move |this, _, _, cx| {
            this.mark_many_read(ids.clone(), cx);
        }));
        let mut out = vec![div().flex().justify_end().pb(px(4.)).child(all).into_any_element()];
        out.extend(unread.into_iter().map(|c| {
            let id = c.id;
            let name = if c.is_channel() { format!("#{}", c.name) } else { self.title(c) };
            entry(p, ("inbox-unread", id as u64))
                .items_center()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_popover(cx);
                    this.open(id, window, cx);
                }))
                .child(icon(if c.is_channel() { "hash" } else { "message" }, 17., p.muted))
                .child(div().flex_1().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(name))
                .child(crate::sidebar::badge(p, c.unread))
                .child(
                    clickable(div().id(("inbox-mark", id as u64)), p.selected)
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(7.))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.mark_read(id, cx);
                        }))
                        .child(icon("done", 15., p.muted)),
                )
                .into_any_element()
        }));
        out
    }

    pub fn inbox_panel(&self, inbox: &Inbox, p: &Palette, cx: &mut Context<Self>) -> Div {
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(10.))
            .child(icon("inbox", 18., p.muted))
            .child(
                div().flex_1().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(tr!("Inbox")),
            )
            .child(self.inbox_tab(p, false, !inbox.unreads, tr!("For You"), cx))
            .child(self.inbox_tab(p, true, inbox.unreads, tr!("Unreads"), cx));
        let body = if inbox.unreads { self.unreads_list(p, cx) } else { self.for_you(p, inbox.items.as_deref(), cx) };
        crate::ui::menu_panel(p, 460.)
            .flex()
            .flex_col()
            .max_h(px(580.))
            .child(head)
            .child(div().id("inbox").flex().flex_col().gap(px(4.)).overflow_y_scroll().children(body))
    }
}

fn entry(p: &Palette, id: (&'static str, u64)) -> gpui_kit::Stateful<Div> {
    clickable(div().id(id), p.hover).flex().gap(px(10.)).p(px(10.)).rounded(px(12.))
}

fn quiet(p: &Palette, text: String) -> AnyElement {
    div().p(px(12.)).text_size(px(14.)).text_color(p.muted).child(text).into_any_element()
}
