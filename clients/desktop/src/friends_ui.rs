//! Friends, as Discord has them: the Friends page (Online, All, Pending,
//! Blocked, and Everyone on the server), adding a friend by username, and
//! the buttons on a profile card. Who is a friend, asked or blocked comes
//! from the server and changes live; a blocked person's messages fold away
//! (messages.rs). Notes about people arrive sealed and open here.

use flaq_core::people::{self, Kind};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Stateful, Window, div};
use serde_json::Value;

use crate::io::io;
use crate::palette::Palette;
use crate::ui::{avatar, clickable, ghost, icon, primary_button, text_box};
use crate::workspace::Workspace;
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Online,
    All,
    Pending,
    Blocked,
    Everyone,
    Add,
}

impl Workspace {
    pub fn relation(&self, user_id: i64) -> Option<Kind> {
        self.relations.get(&user_id).copied()
    }

    pub fn is_blocked(&self, user_id: i64) -> bool {
        self.relation(user_id) == Some(Kind::Blocked)
    }

    /// Friends, requests and blocks, and your notes, from the server.
    pub fn load_relations(&mut self, cx: &mut Context<Self>) {
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let relations = people::relationships(&client).await?;
                let notes = people::notes(&client, keyring.identity()).await.unwrap_or_default();
                Ok::<_, flaq_core::api::ApiError>((relations, notes))
            })
            .await;
            if let Ok((relations, notes)) = got {
                let _ = this.update(cx, |this, cx| {
                    (this.relations, this.notes) = (relations, notes);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// relationship.changed and note.changed, from the socket.
    pub fn on_relation(&mut self, e: &Value) {
        let Some(id) = e["user_id"].as_i64() else { return };
        if e["type"] == "note.changed" {
            match e["note"].as_str().and_then(|s| self.keyring.identity().open_note(id, s).ok()) {
                Some(text) => self.notes.insert(id, text),
                None => self.notes.remove(&id),
            };
            return;
        }
        match e["relationship"].as_str().and_then(Kind::parse) {
            Some(kind) => self.relations.insert(id, kind),
            None => self.relations.remove(&id),
        };
    }

    /// Asks, accepts, blocks (Some) or ends what there is (None), here and
    /// on your other servers where the same account is.
    pub fn relate(&mut self, user_id: i64, kind: Option<Kind>, cx: &mut Context<Self>) {
        self.relate_here(user_id, kind, cx);
        let Some(account) = self.user(user_id).and_then(|u| u.account.clone()) else { return };
        for ws in self.elsewhere(cx) {
            let account = account.clone();
            ws.update(cx, |ws, cx| {
                let found = ws.users.values().find(|u| u.account.as_deref() == Some(account.as_str()) && u.is_active);
                if let Some(id) = found.map(|u| u.id) {
                    ws.relate_here(id, kind, cx);
                }
            });
        }
    }

    /// Your other servers' workspaces.
    pub fn elsewhere(&self, cx: &gpui_kit::App) -> Vec<gpui_kit::Entity<Workspace>> {
        let me = self.weak.entity_id();
        cx.try_global::<crate::app::Signed>()
            .map(|s| s.0.iter().filter(|w| w.entity_id() != me).filter_map(|w| w.upgrade()).collect())
            .unwrap_or_default()
    }

    /// The servers besides this one where an account is, by name.
    pub fn mutual_servers(&self, account: &str, cx: &gpui_kit::App) -> Vec<String> {
        self.elsewhere(cx)
            .into_iter()
            .filter_map(|ws| {
                let ws = ws.read(cx);
                let there = ws.users.values().any(|u| u.account.as_deref() == Some(account) && u.is_active);
                there.then(|| crate::servers::label(&ws.server, ws.client.server()))
            })
            .collect()
    }

    fn relate_here(&mut self, user_id: i64, kind: Option<Kind>, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                match kind {
                    Some(kind) => people::relate(&client, user_id, kind).await,
                    None => people::unrelate(&client, user_id).await,
                }
            })
            .await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The direct message with someone, opened, and `text` sent in it.
    pub fn message_and_say(&mut self, user_id: i64, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let body = serde_json::json!({"user_ids": [user_id]});
            let conv = io(async move { flaq_core::conversation::post(&client, "/api/v1/dms", &body).await }).await;
            let _ = this.update_in(cx, |this, window, cx| match conv {
                Ok(conv) => {
                    let id = conv.id;
                    this.take_conversation(conv);
                    this.open(id, window, cx);
                    let out = flaq_core::conversation::Outgoing { text, ..Default::default() };
                    this.send_to(id, out, flaq_core::conversation::Place::default(), cx);
                }
                Err(err) => {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A profile card's friend and block buttons.
    pub fn relation_bar(&self, p: &Palette, user_id: i64, cx: &mut Context<Self>) -> Div {
        let relation = self.relation(user_id);
        let friend = match relation {
            Some(Kind::Blocked) => None,
            Some(Kind::Friend) => None,
            Some(Kind::Outgoing) => Some(("profile-cancel", "clock", tr!("Request Sent"), None)),
            Some(Kind::Incoming) => Some(("profile-accept", "plus", tr!("Accept Request"), Some(Kind::Friend))),
            None => Some(("profile-befriend", "plus", tr!("Add Friend"), Some(Kind::Friend))),
        };
        let friend = friend.map(|(id, glyph, text, then)| {
            pill(p, id, glyph, text, then.is_some())
                .on_click(cx.listener(move |this, _, _, cx| this.relate(user_id, then, cx)))
        });
        let blocked = relation == Some(Kind::Blocked);
        let block = pill(p, "profile-block", "block", if blocked { tr!("Unblock") } else { tr!("Block") }, false)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.relate(user_id, if blocked { None } else { Some(Kind::Blocked) }, cx)
            }));
        let friends = (relation == Some(Kind::Friend)).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(4.))
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.online)
                .child(icon("tick", 15., p.online))
                .child(tr!("Friends"))
        });
        div().flex().items_center().gap(px(8.)).children(friends).children(friend).child(block)
    }

    fn friend_row(&self, p: &Palette, user_id: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let user = self.user(user_id);
        let name = user.map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let shown = self.shown(user_id);
        let line = match self.relation(user_id) {
            Some(Kind::Incoming) => tr!("Incoming Friend Request"),
            Some(Kind::Outgoing) => tr!("Outgoing Friend Request"),
            Some(Kind::Blocked) => tr!("Blocked"),
            _ => match user.map(|u| u.status.text.clone()).filter(|t| !t.is_empty()) {
                Some(text) => text,
                None => shown.label(),
            },
        };
        let button = |id: &'static str, glyph: &'static str, color| {
            clickable(div().id((id, user_id as u64)), p.selected)
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(p.field)
                .child(icon(glyph, 18., color))
        };
        let actions: Vec<Stateful<Div>> = match self.relation(user_id) {
            Some(Kind::Incoming) => vec![
                button("accept", "tick", p.online)
                    .on_click(cx.listener(move |this, _, _, cx| this.relate(user_id, Some(Kind::Friend), cx))),
                button("decline", "close", p.danger)
                    .on_click(cx.listener(move |this, _, _, cx| this.relate(user_id, None, cx))),
            ],
            Some(Kind::Outgoing) | Some(Kind::Blocked) => {
                vec![
                    button("undo", "close", p.muted)
                        .on_click(cx.listener(move |this, _, _, cx| this.relate(user_id, None, cx))),
                ]
            }
            _ => vec![
                button("message", "message", p.muted)
                    .on_click(cx.listener(move |this, _, window, cx| this.message_person(user_id, window, cx))),
                button("unfriend", "close", p.muted)
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr!("Remove Friend")).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.relate(user_id, None, cx))),
            ],
        };
        clickable(div().id(("friend", user_id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .py(px(9.))
            .rounded(px(10.))
            .border_t_1()
            .border_color(p.line)
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                this.open_profile(user_id, ev.position(), false, window, cx)
            }))
            .child(avatar(user, user_id, 36., cx).relative().child(crate::presence::corner(p, shown, p.chat, 14.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(p.ink).child(name))
                    .child(div().text_size(px(13.)).text_color(p.muted).truncate().child(line)),
            )
            .child(div().flex().gap(px(8.)).children(actions))
    }

    fn tab_button(&self, p: &Palette, tab: Tab, text: String, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.friends_tab == tab;
        let pending = self.relations.values().filter(|k| **k == Kind::Incoming).count();
        let base = if tab == Tab::Add {
            primary_button(p, "friends-add", text, false).h(px(32.)).px(px(12.))
        } else {
            clickable(div().id(("friends-tab", tab as u64)), p.hover)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(8.))
                .text_size(px(14.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if chosen { p.ink } else { p.muted })
                .when(chosen, |d| d.bg(p.selected))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(text)
                .when(tab == Tab::Pending && pending > 0, |d| d.child(crate::sidebar::badge(p, pending as i64)))
        };
        base.on_click(cx.listener(move |this, _, window, cx| {
            this.friends_tab = tab;
            if tab == Tab::Add {
                this.add_friend.update(cx, |q, cx| q.focus(window, cx));
            }
            cx.notify();
        }))
    }

    /// The tabs along the top of the Friends page.
    pub fn friends_tabs(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let tabs = [
            (Tab::Online, tr!("Online")),
            (Tab::All, tr!("All")),
            (Tab::Pending, tr!("Pending")),
            (Tab::Blocked, tr!("Blocked")),
            (Tab::Everyone, tr!("Everyone")),
            (Tab::Add, tr!("Add Friend")),
        ];
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .children(tabs.into_iter().map(|(t, text)| self.tab_button(p, t, text, cx)))
    }

    pub fn send_request(&mut self, cx: &mut Context<Self>) {
        let handle = self.add_friend.read(cx).value().trim().to_string();
        if handle.is_empty() {
            return;
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let sent = io(async move { people::befriend_handle(&client, &handle).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.friend_note = Some(match sent {
                    Ok(_) => (true, tr!("Your friend request was sent.")),
                    Err(err) => (false, err.message),
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn add_friend_form(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let note = self
            .friend_note
            .clone()
            .map(|(ok, text)| div().text_size(px(13.5)).text_color(if ok { p.online } else { p.danger }).child(text));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(tr!("Add Friend")))
            .child(div().text_size(px(14.)).text_color(p.muted).child(tr!("You can add friends with their username.")))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .items_center()
                    .child(div().flex_1().child(text_box(p, &self.add_friend)))
                    .child(
                        primary_button(p, "friends-send", tr!("Send Friend Request"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.send_request(cx))),
                    ),
            )
            .children(note)
    }

    /// The Friends page's list for the tab chosen, filtered by what was typed.
    pub fn friends_list(&self, p: &Palette, typed: &str, cx: &mut Context<Self>) -> Div {
        let tab = self.friends_tab;
        if tab == Tab::Add {
            return self.add_friend_form(p, cx);
        }
        if tab == Tab::Everyone {
            return self.people(p, typed, cx);
        }
        let mut ids: Vec<i64> = self
            .relations
            .iter()
            .filter(|(id, kind)| match tab {
                Tab::Online => **kind == Kind::Friend && self.shown(**id).is_on(),
                Tab::All => **kind == Kind::Friend,
                Tab::Pending => matches!(kind, Kind::Incoming | Kind::Outgoing),
                _ => **kind == Kind::Blocked,
            })
            .map(|(id, _)| *id)
            .filter(|id| self.user(*id).is_some_and(|u| crate::views::found(typed, &[&u.display_name, &u.handle])))
            .collect();
        ids.sort_by_cached_key(|id| self.user(*id).map(|u| u.display_name.to_lowercase()).unwrap_or_default());
        let count = match tab {
            Tab::Online => tr!("Online — {n}", n = ids.len()),
            Tab::All => tr!("All friends — {n}", n = ids.len()),
            Tab::Pending => tr!("Pending — {n}", n = ids.len()),
            _ => tr!("Blocked — {n}", n = ids.len()),
        };
        let empty = ids.is_empty().then(|| {
            let text = match tab {
                Tab::Pending => tr!("There are no pending friend requests."),
                Tab::Blocked => tr!("You haven't blocked anyone."),
                Tab::Online if self.relations.values().any(|k| *k == Kind::Friend) => {
                    tr!("None of your friends are online right now.")
                }
                _ => tr!("No friends to show here yet. Add one by their username."),
            };
            div().py(px(24.)).text_size(px(14.)).text_color(p.muted).child(text)
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .pb(px(10.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.muted)
                    .child(count.to_uppercase()),
            )
            .children(ids.into_iter().map(|id| self.friend_row(p, id, cx)))
            .children(empty)
    }
}

/// A small button on the profile card; `strong` in the accent.
fn pill(p: &Palette, id: &'static str, glyph: &'static str, text: String, strong: bool) -> Stateful<Div> {
    let color = if strong { p.accent_ink } else { p.ink };
    let base = if strong { clickable(div().id(id), p.accent).bg(p.accent_fill) } else { ghost(p, id, "") };
    base.flex()
        .items_center()
        .gap(px(6.))
        .px(px(12.))
        .py(px(6.))
        .rounded(px(8.))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(icon(glyph, 15., color))
        .child(text)
}
