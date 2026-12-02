//! Home, from Flaq's mark at the top of the rail, as Discord's: your direct
//! messages from every server you're signed in to, newest first, and your
//! friends who are online there. Each is a click from opening on its own
//! server. Friends and requests are each server's (friends_ui.rs); Home
//! only gathers them.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Entity, FontWeight, Stateful, Window, div};

use crate::app::{FlaqApp, State};
use crate::palette::Palette;
use crate::presence::corner;
use crate::servers::label;
use crate::ui::{avatar, clickable};
use crate::workspace::Workspace;
use crate::zoom::px;

/// A conversation or a person on one of the servers, to list.
struct Found {
    account: usize,
    ws: Entity<Workspace>,
    id: i64,
    at: String,
}

impl FlaqApp {
    /// Home opens or closes; from settings it always opens.
    pub fn toggle_home(&mut self, cx: &mut Context<Self>) {
        self.home_open = self.leave_settings() || !self.home_open;
        self.adding = None;
        cx.notify();
    }

    fn ready(&self) -> impl Iterator<Item = (usize, &Entity<Workspace>)> {
        self.accounts.iter().enumerate().filter_map(|(ix, a)| match &a.state {
            State::Ready(ws) => Some((ix, ws)),
            _ => None,
        })
    }

    /// Opens `conv_id` on account `ix`, or with None its Friends page.
    fn go(&mut self, ix: usize, conv_id: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.home_open = false;
        self.select(ix, cx);
        if let Some(State::Ready(ws)) = self.accounts.get(ix).map(|a| &a.state) {
            ws.update(cx, |ws, cx| match conv_id {
                Some(id) => ws.open(id, window, cx),
                None => ws.show_view(crate::views::View::People, window, cx),
            });
        }
    }

    fn dm_row(&self, p: &Palette, f: &Found, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let ws = f.ws.read(cx);
        let c = ws.convs.get(&f.id)?;
        let other = c.member_ids.iter().flatten().copied().find(|u| *u != ws.me.id).unwrap_or(ws.me.id);
        let server = label(&ws.server, ws.client.server());
        let unread = c.unread > 0;
        let (account, id) = (f.account, f.id);
        Some(
            clickable(div().id(("home-dm", (account as u64) << 40 | id as u64)), p.hover)
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .on_click(cx.listener(move |this, _, window, cx| this.go(account, Some(id), window, cx)))
                .child(avatar(ws.user(other), other, 36., cx).relative().child(corner(p, ws.shown(other), p.chat, 14.)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(if unread { FontWeight::BOLD } else { FontWeight::MEDIUM })
                                .text_color(p.ink)
                                .truncate()
                                .child(ws.title(c)),
                        )
                        .child(div().text_size(px(12.5)).text_color(p.muted).truncate().child(server)),
                )
                .when(unread, |d| d.child(crate::sidebar::badge(p, c.unread))),
        )
    }

    fn friend_row(&self, p: &Palette, f: &Found, cx: &mut Context<Self>) -> Stateful<Div> {
        let ws = f.ws.read(cx);
        let user = ws.user(f.id);
        let name = user.map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let server = label(&ws.server, ws.client.server());
        let (account, user_id, weak) = (f.account, f.id, f.ws.downgrade());
        clickable(div().id(("home-friend", (account as u64) << 40 | user_id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .py(px(8.))
            .rounded(px(10.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.home_open = false;
                this.select(account, cx);
                let _ = weak.update(cx, |ws, cx| ws.message_person(user_id, window, cx));
            }))
            .child(avatar(user, user_id, 36., cx).relative().child(corner(p, ws.shown(user_id), p.chat, 14.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().text_size(px(15.)).font_weight(FontWeight::MEDIUM).text_color(p.ink).child(name))
                    .child(div().text_size(px(12.5)).text_color(p.muted).truncate().child(server)),
            )
    }

    fn found(&self, cx: &Context<Self>) -> (Vec<Found>, Vec<Found>, Vec<(usize, usize)>) {
        let (mut dms, mut friends, mut pending) = (Vec::new(), Vec::new(), Vec::new());
        let mut seen = std::collections::HashSet::new();
        for (account, ws_entity) in self.ready() {
            let ws = ws_entity.read(cx);
            for c in ws.convs.values().filter(|c| !c.is_channel() && c.last_message_id.is_some()) {
                let hidden = c.membership.as_ref().is_some_and(|m| m.hidden);
                if !hidden {
                    let at = c.last_message_at.clone().unwrap_or_default();
                    dms.push(Found { account, ws: ws_entity.clone(), id: c.id, at });
                }
            }
            for (id, kind) in &ws.relations {
                // The same account on two servers is one friend.
                let owner = ws.user(*id).and_then(|u| u.account.clone());
                if owner.as_ref().is_some_and(|a| !seen.insert(a.clone())) {
                    continue;
                }
                if *kind == flaq_core::people::Kind::Friend && ws.shown(*id).is_on() {
                    let at = ws.user(*id).map(|u| u.display_name.to_lowercase()).unwrap_or_default();
                    friends.push(Found { account, ws: ws_entity.clone(), id: *id, at });
                }
            }
            let asked = ws.relations.values().filter(|k| **k == flaq_core::people::Kind::Incoming).count();
            if asked > 0 {
                pending.push((account, asked));
            }
        }
        dms.sort_by(|a, b| b.at.cmp(&a.at));
        friends.sort_by(|a, b| a.at.cmp(&b.at));
        (dms, friends, pending)
    }

    pub fn home_page(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let (dms, friends, pending) = self.found(cx);
        let dm_rows: Vec<_> = dms.iter().filter_map(|f| self.dm_row(p, f, cx)).collect();
        let friend_rows: Vec<_> = friends.iter().map(|f| self.friend_row(p, f, cx)).collect();
        let requests = pending.into_iter().map(|(account, n)| {
            let server = self.accounts.get(account).map(|a| a.entry(cx).label).unwrap_or_default();
            clickable(div().id(("home-requests", account as u64)), p.hover)
                .px(px(12.))
                .py(px(10.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.line)
                .text_size(px(14.))
                .text_color(p.ink)
                .on_click(cx.listener(move |this, _, window, cx| this.go(account, None, window, cx)))
                .child(trn!("{n} friend request on {server}", "{n} friend requests on {server}", n, server = server))
        });
        let heading = |text: String| {
            div()
                .pb(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(text.to_uppercase())
        };
        let empty = |text: String| div().py(px(12.)).text_size(px(14.)).text_color(p.muted).child(text);
        let column = |w: Option<f32>| {
            let d =
                div().id("home-col").flex().flex_col().gap(px(2.)).overflow_y_scroll().h_full().pt(px(70.)).px(px(24.));
            match w {
                Some(w) => d.w(px(w)).flex_none().bg(p.panel).border_r_1().border_color(p.line),
                None => d.flex_1(),
            }
        };
        div()
            .flex()
            .size_full()
            .bg(p.chat)
            .child(
                column(Some(340.))
                    .child(heading(tr!("Direct Messages")))
                    .when(dm_rows.is_empty(), |d| {
                        d.child(empty(tr!("Your direct messages from every server show here.")))
                    })
                    .children(dm_rows),
            )
            .child(
                column(None)
                    .children(requests)
                    .child(div().pt(px(12.)).child(heading(tr!("Online — {n}", n = friend_rows.len()))))
                    .when(friend_rows.is_empty(), |d| d.child(empty(tr!("No friends online right now."))))
                    .children(friend_rows),
            )
            .into_any_element()
    }
}
