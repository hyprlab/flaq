//! Someone's profile card, as Discord's popout: their banner or accent
//! color, picture and how they show, name, username and pronouns, status,
//! About Me, roles (given and taken here by those allowed), when they
//! joined, your private note about them, and a box to message them. A
//! click on a name or picture, in messages or the member list, opens it.

use flaq_core::people::Kind;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, FontWeight, ObjectFit, Pixels, Point, Subscription, Window, div, img};

use crate::palette::Palette;
use crate::popover::Popover;
use crate::presence::corner;
use crate::ui::{avatar, clickable, icon, text_box};
use crate::workspace::Workspace;
use crate::zoom::px;

pub const WIDTH: f32 = 320.;
const BANNER: f32 = 112.;

pub struct Card {
    pub user_id: i64,
    pub at: Point<Pixels>,
    /// Opens to the left of `at` (from the member list), else to its right.
    pub left: bool,
    pub note: Entity<InputState>,
    pub say: Entity<InputState>,
    /// The list of roles to give, while open.
    pub roles_open: bool,
    /// The friends you share, once fetched.
    pub mutual: Option<Vec<i64>>,
    _subs: Vec<Subscription>,
}

impl Workspace {
    pub fn open_profile(
        &mut self,
        user_id: i64,
        at: Point<Pixels>,
        left: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.user(user_id).map(|u| u.display_name.clone()).unwrap_or_default();
        let written = self.notes.get(&user_id).cloned().unwrap_or_default();
        let note =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Click to add a note")).default_value(written));
        let say = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Message @{name}", name = name)));
        let sent = cx.subscribe_in(&say, window, move |this, say, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                let text = say.read(cx).value().trim().to_string();
                if !text.is_empty() {
                    this.close_popover(cx);
                    this.message_and_say(user_id, text, window, cx);
                }
            }
        });
        let kept = cx.subscribe(&note, move |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.keep_note(cx);
            }
        });
        if let Some(url) = self.user(user_id).and_then(|u| u.banner_url.clone()) {
            self.fetch_picture(&url, cx);
        }
        let card = Card { user_id, at, left, note, say, roles_open: false, mutual: None, _subs: vec![sent, kept] };
        self.show_popover(Popover::Profile(Box::new(card)), window, cx);
        if user_id != self.me.id {
            let client = self.client.clone();
            cx.spawn(async move |this, cx| {
                let got = crate::io::io(async move { flaq_core::people::mutual(&client, user_id).await }).await;
                let _ = this.update(cx, |this, cx| {
                    if let (Ok(ids), Some(Popover::Profile(card))) = (got, this.popover.as_mut()) {
                        card.mutual = Some(ids);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// The note in the open card, kept if it changed.
    pub fn keep_note(&mut self, cx: &mut Context<Self>) {
        let Some(Popover::Profile(card)) = &self.popover else { return };
        let (user_id, text) = (card.user_id, card.note.read(cx).value().trim().to_string());
        if self.notes.get(&user_id).map_or("", |n| n.as_str()) == text {
            return;
        }
        if text.is_empty() {
            self.notes.remove(&user_id);
        } else {
            self.notes.insert(user_id, text.clone());
        }
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let saved =
                crate::io::io(
                    async move { flaq_core::people::set_note(&client, keyring.identity(), user_id, &text).await },
                )
                .await;
            if let Err(err) = saved {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn toggle_role(&mut self, user_id: i64, role_id: i64, cx: &mut Context<Self>) {
        let Some(user) = self.user(user_id) else { return };
        let mut ids = user.role_ids.clone();
        if let Some(at) = ids.iter().position(|r| *r == role_id) {
            ids.remove(at);
        } else {
            ids.push(role_id);
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = crate::io::io(async move { flaq_core::roles::give(&client, user_id, &ids).await }).await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn banner(&self, p: &Palette, user_id: i64, cx: &Context<Self>) -> Div {
        let user = self.user(user_id);
        let picture = user.and_then(|u| u.banner_url.as_deref()).and_then(|url| crate::pictures::picture(url, cx));
        let fill = user
            .and_then(|u| u.accent_color)
            .map(|c| gpui_kit::rgb(c as u32).into())
            .or_else(|| self.name_color(user_id))
            .unwrap_or(p.accent);
        div()
            .h(px(BANNER))
            .w_full()
            .bg(fill)
            .rounded_t(px(14.))
            .overflow_hidden()
            .children(picture.map(|i| img(i).size_full().object_fit(ObjectFit::Cover)))
    }

    fn roles_part(&self, p: &Palette, card: &Card, cx: &mut Context<Self>) -> Option<Div> {
        let user_id = card.user_id;
        let held = self.user(user_id)?.role_ids.clone();
        let may = self.can(None, "manage_roles");
        let mut roles: Vec<_> = self.roles.iter().filter(|r| !r.everyone).collect();
        roles.sort_by_key(|r| -r.position);
        if held.is_empty() && !may {
            return None;
        }
        let (me, owner) = ((self.me.id, self.me.is_admin), self.user(user_id)?.is_owner);
        // Admin is given and taken by admins only, not by themselves and not
        // from the owner; Owner moves only when the owner hands the server on.
        let fixed = move |r: &flaq_core::models::Role| r.owner || (r.admin && (!me.1 || user_id == me.0 || owner));
        let chip = |r: &flaq_core::models::Role, has: bool, cx: &mut Context<Self>| {
            let (role_id, color) = (r.id, if r.color != 0 { gpui_kit::rgb(r.color as u32).into() } else { p.faint });
            let may = may && !fixed(r);
            clickable(div().id(("profile-role", r.id as u64)), p.hover)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(6.))
                .bg(p.field)
                .text_size(px(12.5))
                .text_color(p.ink)
                .when(may, |d| d.on_click(cx.listener(move |this, _, _, cx| this.toggle_role(user_id, role_id, cx))))
                .child(div().size(px(10.)).rounded_full().bg(color))
                .child(r.name.clone())
                .when(may && has, |d| d.child(icon("close", 11., p.muted)))
        };
        let shown: Vec<_> = roles.iter().filter(|r| held.contains(&r.id)).map(|r| chip(r, true, cx)).collect();
        let offered: Vec<_> = if card.roles_open {
            let offer = |r: &&&flaq_core::models::Role| !held.contains(&r.id) && !fixed(r);
            roles.iter().filter(offer).map(|r| chip(r, false, cx).opacity(0.7)).collect()
        } else {
            Vec::new()
        };
        let add = may.then(|| {
            clickable(div().id("profile-add-role"), p.hover)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .bg(p.field)
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(Popover::Profile(card)) = this.popover.as_mut() {
                        card.roles_open = !card.roles_open;
                    }
                    cx.notify();
                }))
                .child(icon(if card.roles_open { "chevron-up" } else { "plus" }, 13., p.muted))
        });
        Some(
            section(p, tr!("Roles"))
                .child(div().flex().flex_wrap().gap(px(4.)).children(shown).children(add))
                .when(!offered.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(4.)).children(offered))),
        )
    }

    pub fn profile_card(&self, card: &Card, p: &Palette, cx: &mut Context<Self>) -> Div {
        let user_id = card.user_id;
        let user = self.user(user_id);
        let me = user_id == self.me.id;
        let name = user.map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let mut handle = user.map(|u| format!("@{}", u.handle)).unwrap_or_default();
        if let Some(pronouns) = user.map(|u| u.pronouns.clone()).filter(|s| !s.is_empty()) {
            handle = format!("{handle} · {pronouns}");
        }
        let status = user.map(|u| u.status.clone()).filter(|s| !s.text.is_empty() || !s.emoji.is_empty());
        let bio = user.map(|u| u.bio.clone()).filter(|b| !b.trim().is_empty());
        let joined = user.and_then(|u| u.joined_at.as_deref()).and_then(crate::time::parse);
        // The picture keeps its shape, a rounded square, in a ring of the
        // card's color that the status mark sits on.
        let face = div()
            .flex_none()
            .p(px(4.))
            .rounded(px(26.))
            .bg(p.surface)
            .child(avatar(user, user_id, 84., cx).relative().child(corner(p, self.shown(user_id), p.surface, 24.)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .px(px(16.))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(name))
                            .when(self.is_bot(user_id), |d| d.child(crate::bots_ui::badge(p, tr!("BOT")))),
                    )
                    .child(div().text_size(px(13.5)).text_color(p.muted).child(handle))
                    .children(status.map(|s| {
                        div()
                            .mt(px(8.))
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(13.5))
                            .text_color(p.ink)
                            .when(!s.emoji.is_empty(), |d| d.child(crate::emoji::glyph(s.emoji.clone(), 15.)))
                            .child(s.text)
                    })),
            )
            .child(div().h(px(1.)).bg(p.line))
            .children(bio.map(|b| section(p, tr!("About Me")).child(self.bio_text(user_id, &b, cx))))
            .children(joined.map(|t| {
                let date = t.format("%b %-d, %Y").to_string();
                section(p, tr!("Member Since")).child(div().text_size(px(13.5)).text_color(p.ink).child(date))
            }))
            .children(self.roles_part(p, card, cx))
            .children(self.mutual_part(p, card, cx))
            .when(!me, |d| d.child(section(p, tr!("Note")).child(text_box(p, &card.note))))
            .children((!me).then(|| self.relation_bar(p, user_id, cx)))
            .when(!me && self.relation(user_id) != Some(Kind::Blocked), |d| d.child(text_box(p, &card.say)))
            .when(crate::prefs::developer(), |d| {
                d.child(crate::popover::copy_id(p, "profile-id", tr!("Copy User ID"), user_id, cx))
            });
        div()
            .w(px(WIDTH))
            .rounded(px(14.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line_strong)
            .shadow_lg()
            .flex()
            .flex_col()
            .child(self.banner(p, user_id, cx))
            .child(div().flex().px(px(12.)).mt(px(-46.)).child(face))
            .child(body)
    }
}

impl Workspace {
    /// Someone's About Me, drawn as a message is: emoji as pictures, and
    /// Markdown by Discord's rules, mentions and links.
    fn bio_text(&self, user_id: i64, bio: &str, cx: &mut Context<Self>) -> Div {
        let names = crate::rich::Names {
            users: &self.users,
            convs: &self.convs,
            me: self.me.id,
            emoji: &self.custom_emoji,
            roles: &self.roles,
            revealed: true,
        };
        crate::rich::body(format!("bio-{user_id}"), &flaq_core::markdown::parse(bio), &names, cx)
    }

    /// Mutual Friends and Mutual Servers, where there are any.
    fn mutual_part(&self, p: &Palette, card: &Card, cx: &mut Context<Self>) -> Option<Div> {
        let friends: Vec<i64> = card.mutual.clone().unwrap_or_default();
        let account = self.user(card.user_id).and_then(|u| u.account.clone());
        let servers = account.map(|a| self.mutual_servers(&a, cx)).unwrap_or_default();
        if friends.is_empty() && servers.is_empty() {
            return None;
        }
        let faces: Vec<_> = friends.iter().take(8).map(|id| avatar(self.user(*id), *id, 24., cx)).collect();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .when(!friends.is_empty(), |d| {
                    d.child(
                        section(p, tr!("Mutual Friends — {n}", n = friends.len()))
                            .child(div().flex().gap(px(4.)).children(faces)),
                    )
                })
                .when(!servers.is_empty(), |d| {
                    d.child(
                        section(p, tr!("Mutual Servers — {n}", n = servers.len()))
                            .child(div().text_size(px(13.5)).text_color(p.ink).child(servers.join(", "))),
                    )
                }),
        )
    }
}

/// A part of the card under its small heading.
fn section(p: &Palette, title: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(div().text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(p.muted).child(title.to_uppercase()))
}
