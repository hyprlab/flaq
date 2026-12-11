//! The sidebar's views, shown in place of a conversation: Channels, every
//! public channel and your private ones, to join or open; People, everyone
//! here, to message; and the
//! lists of Threads, Activity and Saved (lists_view.rs).

use flaq_core::conversation;
use flaq_core::models::{Conversation, User};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Pixels, Window, div};
use serde_json::{Value, json};

use crate::chrome::owns_press;
use crate::io::io;
use crate::motion::{SMOOTH, arrive};
use crate::palette::{Palette, palette};
use crate::pane::pane_bar;
use crate::ui::{avatar, clickable, ghost, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Threads,
    Activity,
    Saved,
    Channels,
    People,
    /// Messages found by a search, from the conversation bar's magnifier.
    Search,
}

impl View {
    /// The sidebar's order: the view, its name (marked with tr_noop!, and
    /// its row's id as it is) and its icon.
    pub const ALL: [(View, &'static str, &'static str); 5] = [
        (View::Threads, tr_noop!("Threads"), "thread"),
        (View::Activity, tr_noop!("Activity"), "activity"),
        (View::Saved, tr_noop!("Saved"), "bookmark"),
        (View::Channels, tr_noop!("Channels"), "hash"),
        (View::People, tr_noop!("Friends"), "people"),
    ];

    /// What the view's search box says before anything is typed.
    fn placeholder(self) -> String {
        match self {
            View::Threads => tr!("Search threads"),
            View::Activity => tr!("Search activity"),
            View::Saved => tr!("Search saved"),
            View::Channels => tr!("Search channels"),
            View::People => tr!("Search"),
            // Translators: from:, in:, has: and before: are typed as they are, in any language.
            View::Search => tr!("Words to find, and filters such as from:@name in:#channel has:image"),
        }
    }
}

/// Whether any of `fields` holds what was typed, ignoring case.
pub fn found(typed: &str, fields: &[&str]) -> bool {
    typed.is_empty() || fields.iter().any(|f| f.to_lowercase().contains(typed))
}

impl Workspace {
    pub fn show_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.view = Some(view);
        let hint = view.placeholder();
        self.view_query.update(cx, |q, cx| {
            q.set_value("", window, cx);
            q.set_placeholder(hint, window, cx);
            q.focus(window, cx);
        });
        if view == View::Search {
            (self.listing, self.searched) = (None, None);
        } else if view != View::Channels && view != View::People {
            self.load_list(view, cx);
        } else if view == View::Channels {
            let client = self.client.clone();
            cx.spawn(async move |this, cx| {
                let list = io(async move { conversation::browse(&client).await }).await;
                let _ = this.update(cx, |this, cx| {
                    match list {
                        Ok(list) => this.browse = Some(list),
                        Err(err) => this.error = Some(err.message),
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    /// POSTs to a route that answers with a conversation, then shows it.
    fn post_and_open(&mut self, path: String, body: Value, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let conv = io(async move { conversation::post(&client, &path, &body).await }).await;
            let _ = this.update_in(cx, |this, window, cx| match conv {
                Ok(conv) => {
                    let id = conv.id;
                    this.take_conversation(conv);
                    this.open(id, window, cx);
                }
                Err(err) => {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn join(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.post_and_open(format!("/api/v1/conversations/{id}/join"), json!({}), window, cx);
    }

    pub fn message_person(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.post_and_open("/api/v1/dms".into(), json!({"user_ids": [id]}), window, cx);
    }

    fn channel_row(&self, p: &Palette, c: &Conversation, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, joined) = (c.id, c.membership.is_some());
        let purpose = c.purpose.clone().unwrap_or_default();
        let members = c.member_count.unwrap_or(0);
        let action = if joined {
            div().text_size(px(13.)).text_color(p.muted).child(tr!("Joined")).into_any_element()
        } else {
            ghost(p, ("join", id as u64), tr!("Join"))
                .on_click(cx.listener(move |this, _, window, cx| this.join(id, window, cx)))
                .into_any_element()
        };
        clickable(div().id(("channel", id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(12.))
            .on_click(cx.listener(
                move |this, _, window, cx| {
                    if joined { this.open(id, window, cx) } else { this.join(id, window, cx) }
                },
            ))
            .child(icon(if c.kind == "private" { "lock" } else { "hash" }, 18., p.muted))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(c.name.clone()))
                    .when(!purpose.is_empty(), |d| {
                        d.child(div().text_size(px(13.)).text_color(p.muted).truncate().child(purpose))
                    }),
            )
            .child(div().text_size(px(13.)).text_color(p.muted).child(trn!("{n} member", "{n} members", members)))
            .child(action)
    }

    fn channels(&self, p: &Palette, typed: &str, cx: &mut Context<Self>) -> Div {
        let Some(list) = &self.browse else {
            return div().p(px(14.)).text_color(p.muted).child(tr!("Loading…"));
        };
        let rows: Vec<_> = list
            .iter()
            .filter(|c| found(typed, &[&c.name, c.purpose.as_deref().unwrap_or("")]))
            .map(|c| self.channel_row(p, c, cx).into_any_element())
            .collect();
        let empty = rows.is_empty().then(|| div().p(px(14.)).text_color(p.muted).child(tr!("No channels match.")));
        div().flex().flex_col().gap(px(2.)).children(rows).children(empty)
    }

    fn person_card(&self, p: &Palette, u: &User, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, me) = (u.id, u.id == self.me.id);
        let name = if me { tr!("{name} (you)", name = u.display_name) } else { u.display_name.clone() };
        let line = if u.title.is_empty() { format!("@{}", u.handle) } else { u.title.clone() };
        let card = div()
            .id(("person", id as u64))
            .w(px(208.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .p(px(16.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .child(avatar(Some(u), id, 56., cx).relative().child(crate::presence::corner(
                p,
                self.shown(id),
                p.chat,
                16.,
            )))
            .child(div().mt(px(6.)).text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
            .child(div().text_size(px(13.)).text_color(p.muted).truncate().child(line));
        if me {
            card
        } else {
            clickable(card, p.hover)
                .on_click(cx.listener(move |this, _, window, cx| this.message_person(id, window, cx)))
        }
    }

    pub fn people(&self, p: &Palette, typed: &str, cx: &mut Context<Self>) -> Div {
        let mut everyone: Vec<&User> = self.users.values().filter(|u| u.is_active).collect();
        everyone.sort_by_key(|u| u.display_name.to_lowercase());
        let cards: Vec<_> = everyone
            .into_iter()
            .filter(|u| found(typed, &[&u.display_name, &u.handle, &u.title]))
            .map(|u| self.person_card(p, u, cx).into_any_element())
            .collect();
        let empty = cards.is_empty().then(|| div().p(px(14.)).text_color(p.muted).child(tr!("No one matches.")));
        div().flex().flex_wrap().gap(px(12.)).children(cards).children(empty)
    }

    pub fn render_view(&self, view: View, corner: Pixels, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let typed = self.view_query.read(cx).value().trim().trim_start_matches(['#', '@']).to_lowercase();
        let (_, name, glyph) =
            View::ALL.into_iter().find(|(v, _, _)| *v == view).unwrap_or((View::Search, tr_noop!("Search"), "search"));
        let title = div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(8.))
            .child(icon(glyph, 19., p.muted))
            .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(tr_dyn!(name)));
        let new_channel = (view == View::Channels).then(|| {
            owns_press(ghost(&p, "view-new-channel", tr!("New channel")))
                .on_click(cx.listener(|this, _, window, cx| this.open_new_channel_in(None, window, cx)))
        });
        let tabs = (view == View::People).then(|| self.friends_tabs(&p, cx));
        let content = div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(16.))
            .h_full()
            .pl(px(36.))
            .pr(px(12.))
            .child(title)
            .children(tabs)
            .children(new_channel);
        let list = match view {
            View::Channels => self.channels(&p, &typed, cx),
            View::People => self.friends_list(&p, &typed, cx),
            View::Search => self.render_found(&p, cx),
            _ => self.render_list(&p, view, &typed, cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.chat)
            .rounded_tr(corner)
            .rounded_br(corner)
            .child(pane_bar(&p, corner, (true, true), content))
            .child(
                div()
                    .px(px(36.))
                    .pt(px(20.))
                    .pb(px(12.))
                    .child(crate::ui::text_box(&p, &self.view_query))
                    .when(view == View::Search, |d| d.child(self.search_tools(&p, cx))),
            )
            .child(div().id("view-list").flex_1().min_h_0().overflow_y_scroll().px(px(26.)).pb(px(24.)).child(arrive(
                div().child(list),
                gpui_kit::SharedString::from(format!("view-{name}")),
                10.,
                SMOOTH,
            )))
    }
}
