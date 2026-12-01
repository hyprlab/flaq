//! Who is in the conversation on screen, from the members button in its
//! bar: each person with their part, their security code, and for the
//! channel's owner or an admin a way to remove them; people are added to a
//! channel from the field at the top. Someone whose keys changed
//! unexpectedly is marked.

use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::keyring::Keyring;
use flaq_core::members::{self, Member};
use flaq_core::models::{Conversation, User};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, EventEmitter, FocusHandle, FontWeight, Stateful, Subscription, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::security_dialog::SecurityCode;
use crate::ui::{avatar, clickable, field, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// How many people the add field offers at once.
const OFFERED: usize = 6;

pub struct Members {
    client: Client,
    keyring: Arc<Keyring>,
    conv: Conversation,
    me: User,
    /// Everyone active here, to add from.
    people: Vec<User>,
    listed: Option<Vec<Member>>,
    query: gpui_kit::Entity<InputState>,
    error: Option<String>,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for Members {}

impl Workspace {
    /// The security code with one person.
    pub fn open_security(&mut self, user_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.user(user_id).map_or_else(|| tr!("this person"), |u| u.display_name.clone());
        let (keyring, accounts) = (self.keyring.clone(), self.accounts(user_id));
        let view = cx.new(|cx| SecurityCode::new(keyring, user_id, name, accounts, cx));
        self.show_dialog(view, window, cx);
    }

    /// Who is in the conversation on screen.
    pub fn open_members(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv) = self.active.and_then(|id| self.convs.get(&id)).cloned() else { return };
        let people = self.users.values().filter(|u| u.is_active).cloned().collect();
        let both = (self.client.clone(), self.keyring.clone());
        let me = self.me.clone();
        let view = cx.new(|cx| Members::new(both, conv, me, people, window, cx));
        self.show_dialog(view, window, cx);
    }
}

impl Workspace {
    /// (mine, theirs): what the security code with `them` names each by.
    pub fn accounts(&self, them: i64) -> (String, String) {
        let theirs = self.user(them).map_or_else(|| them.to_string(), |u| u.account_label());
        (self.me.account_label(), theirs)
    }

    /// The other person in the direct message `conv_id`, if it is one.
    pub fn dm_partner(&self, conv_id: i64) -> Option<i64> {
        let conv = self.convs.get(&conv_id).filter(|c| c.kind == "dm")?;
        conv.member_ids.iter().flatten().copied().find(|id| *id != self.me.id)
    }

    /// Asks the server for the person's keys now, so a change shows when
    /// their direct message opens.
    pub fn check_trust(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(them) = self.dm_partner(conv_id) else { return };
        let (keyring, ids) = (self.keyring.clone(), self.accounts(them));
        cx.spawn(async move |this, cx| {
            let _ = io(async move { keyring.trust_in(them, (&ids.0, &ids.1)).await }).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Over a direct message: a warning when the person's keys changed
    /// unexpectedly, or a quiet notice after a password reset.
    pub fn trust_banner(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let them = self.dm_partner(self.active?)?;
        let (changed, renewed) = self.keyring.flags(them);
        let name = self.user(them).map_or_else(|| tr!("This person"), |u| u.display_name.clone());
        let (text, color) = if changed {
            (
                tr!(
                    "{name}'s keys changed in a way that is not expected. Check your security code with them.",
                    name = name
                ),
                p.danger,
            )
        } else if renewed {
            (tr!("{name}'s security code changed, usually because their password was reset.", name = name), p.muted)
        } else {
            return None;
        };
        let dismiss = (!changed).then(|| {
            clickable(div().id("trust-dismiss"), p.hover)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.keyring.dismiss_renewed(them);
                    cx.notify();
                }))
                .child(icon("close", 14., p.muted))
        });
        Some(
            clickable(div().id("trust-banner"), p.hover)
                .flex()
                .items_center()
                .gap(px(10.))
                .mx(px(20.))
                .mt(px(10.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(10.))
                .border_1()
                .border_color(if changed { p.danger } else { p.line })
                .text_size(px(13.5))
                .text_color(color)
                .on_click(cx.listener(move |this, _, window, cx| this.open_security(them, window, cx)))
                .child(icon(if changed { "alert" } else { "info" }, 17., color))
                .child(div().flex_1().child(text))
                .children(dismiss),
        )
    }
}

impl Members {
    pub fn new(
        (client, keyring): (Client, Arc<Keyring>),
        conv: Conversation,
        me: User,
        mut people: Vec<User>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        people.sort_by_key(|u| u.display_name.to_lowercase());
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Add someone by name or @handle")));
        let sub = cx.subscribe_in(&query, window, |_, _, _: &InputEvent, _, cx| cx.notify());
        let focus = cx.focus_handle();
        let mut this = Self { client, keyring, conv, me, people, listed: None, query, error: None, focus, _sub: sub };
        this.reload(cx);
        this
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let (client, conv_id) = (self.client.clone(), self.conv.id);
        cx.spawn(async move |this, cx| {
            let got = io(async move { members::members(&client, conv_id).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => this.listed = Some(list),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Adds or removes someone, then lists the members again.
    fn change(&mut self, user_id: i64, adding: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (client, conv_id) = (self.client.clone(), self.conv.id);
        if adding {
            self.query.update(cx, |q, cx| q.set_value("", window, cx));
        }
        self.error = None;
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                if adding {
                    members::add(&client, conv_id, &[user_id]).await
                } else {
                    members::remove(&client, conv_id, user_id).await
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.reload(cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// People may be added: a channel you're in, other than the one everyone is in.
    fn can_add(&self) -> bool {
        self.conv.is_channel() && self.conv.membership.is_some() && !self.conv.is_default && !self.conv.archived
    }

    fn can_remove(&self) -> bool {
        let owner = self.conv.membership.as_ref().is_some_and(|m| m.role == "owner");
        self.conv.is_channel() && !self.conv.is_default && (owner || self.me.is_admin)
    }

    /// Who the add field offers for what was typed.
    fn offered(&self, cx: &Context<Self>) -> Vec<&User> {
        let typed = self.query.read(cx).value().trim().trim_start_matches('@').to_lowercase();
        if typed.is_empty() {
            return Vec::new();
        }
        let listed = self.listed.as_deref().unwrap_or_default();
        self.people
            .iter()
            .filter(|u| !listed.iter().any(|m| m.user.id == u.id))
            .filter(|u| u.display_name.to_lowercase().contains(&typed) || u.handle.contains(&typed))
            .take(OFFERED)
            .collect()
    }

    fn adder(&self, p: &Palette, u: &User, cx: &mut Context<Self>) -> impl IntoElement {
        let id = u.id;
        clickable(div().id(("add", id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(10.))
            .on_click(cx.listener(move |this, _, window, cx| this.change(id, true, window, cx)))
            .child(avatar(Some(u), id, 28., cx))
            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(u.display_name.clone()))
            .child(div().text_size(px(13.)).text_color(p.muted).child(format!("@{}", u.handle)))
            .child(div().ml_auto().child(icon("plus", 16., p.muted)))
    }

    fn row(&self, p: &Palette, m: &Member, removable: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, me) = (m.user.id, m.user.id == self.me.id);
        let changed = !me && self.keyring.flags(id).0;
        let part = if m.role == "owner" {
            tr!("Owner")
        } else if m.user.is_admin {
            tr!("Admin")
        } else {
            String::new()
        };
        let button = |name: &'static str, glyph: &'static str| {
            clickable(div().id((name, id as u64)), p.hover)
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .child(icon(glyph, 17., if changed && name == "code" { p.danger } else { p.muted }))
        };
        let code = (!me).then(|| {
            button("code", if changed { "alert" } else { "shield" })
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(DialogEvent::Security(id))))
        });
        let out = (removable && !me).then(|| {
            button("remove", "close").on_click(cx.listener(move |this, _, w, cx| this.change(id, false, w, cx)))
        });
        let name = if me { tr!("{name} (you)", name = m.user.display_name) } else { m.user.display_name.clone() };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(6.))
            .child(avatar(Some(&m.user), id, 30., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(name))
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(format!("@{}", m.user.handle))),
            )
            .child(div().ml_auto().text_size(px(12.5)).text_color(p.muted).child(part))
            .children(code)
            .children(out)
    }
}

impl Render for Members {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let removable = self.can_remove();
        let adders: Vec<_> = self.offered(cx).into_iter().map(|u| self.adder(&p, u, cx).into_any_element()).collect();
        let rows: Vec<_> = match &self.listed {
            Some(list) => list.iter().map(|m| self.row(&p, m, removable, cx).into_any_element()).collect(),
            None => vec![div().px(px(10.)).text_color(p.muted).child(tr!("Loading…")).into_any_element()],
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .when(self.can_add(), |d| {
                d.child(field(&p, tr!("Add people"), &self.query)).child(div().flex().flex_col().children(adders))
            })
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(div().flex().flex_col().children(rows));
        frame(&p, tr!("Members"), &self.focus, closer(cx), body)
    }
}
