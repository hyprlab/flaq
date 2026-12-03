//! Server admin's Accounts and Security (settings_admin.rs has the rest):
//! everyone with an account here, adding and changing accounts, and which
//! homes' accounts may join. Turning Turnstile on opens the console.

use flaq_core::admin::{self, Person};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};
use serde_json::json;

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_admin::part;
use crate::settings_frame::hint;
use crate::ui::{avatar, chip, ghost, primary_button, switch, text_box};
use crate::zoom::px;

impl Settings {
    /// Everyone's accounts, as an admin sees them.
    pub fn load_accounts(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { admin::people(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(people) => this.admin.people = Some(people),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn accounts_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (Some(people), Some(f)) = (&self.admin.people, &self.admin.fields) else {
            return hint(p, tr!("Loading…"));
        };
        let typed = f.search.read(cx).value().trim().to_lowercase();
        let rows: Vec<_> = people
            .iter()
            .filter(|w| {
                typed.is_empty()
                    || w.user.display_name.to_lowercase().contains(&typed)
                    || w.email.to_lowercase().contains(&typed)
            })
            .map(|w| self.account_row(p, w, cx))
            .collect();
        let create = primary_button(p, "admin-create", tr!("Create an account"), false)
            .on_click(cx.listener(|this, _, window, cx| this.open_new_account(window, cx)));
        let handle = f.handle.clone();
        let add = ghost(p, "admin-add-handle", tr!("Add")).on_click(cx.listener(move |this, _, _, cx| {
            let typed = handle.read(cx).value().trim().to_owned();
            this.add_from_elsewhere(typed, cx);
        }));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(div().flex().gap(px(8.)).child(div().flex_1().child(text_box(p, &f.search))).child(create))
            .children(self.notice.clone().map(|n| hint(p, n)))
            .child(div().flex().flex_col().children(rows))
            .child(
                part(p, tr!("Someone from another home"))
                    .child(div().flex().gap(px(8.)).child(div().flex_1().child(text_box(p, &f.handle))).child(add))
                    .child(hint(
                        p,
                        tr!("They join with the account they have, even while this server takes no new ones."),
                    )),
            )
    }

    fn account_row(&self, p: &Palette, w: &Person, cx: &mut Context<Self>) -> Div {
        let u = &w.user;
        let (id, active, me) = (u.id, u.is_active, u.id == self.me.id);
        let joined = crate::time::parse(&w.created_at).map(|t| t.format("%b %-d, %Y").to_string()).unwrap_or_default();
        let about = trn!("{n} message", "{n} messages", w.messages) + " · " + &tr!("joined {date}", date = joined);
        let person = w.clone();
        // No other admin can lock out or remove the owner (owner.py).
        let password = (!me && !u.is_owner && u.home.is_none()).then(|| {
            ghost(p, ("admin-password", id as u64), tr!("Change password"))
                .on_click(cx.listener(move |this, _, window, cx| this.open_password(&person, window, cx)))
        });
        let name = u.display_name.clone();
        let hand_on = (self.me.is_owner && !me && u.is_admin && active).then(|| self.hand_on_button(p, id, &name, cx));
        let activity = (!me && !u.is_owner).then(|| {
            let label = if active { tr!("Deactivate") } else { tr!("Reactivate") };
            ghost(p, ("admin-active", id as u64), label).on_click(cx.listener(move |this, _, _, cx| {
                if !active {
                    let c = this.client.clone();
                return this.account_call(None, async move { admin::set_active(&c, id, true).await }, cx);
                }
                this.confirm(
                    tr!("Deactivate {name}", name = name.clone()),
                    tr!("They are signed out everywhere and can't sign in. Their messages stay. You can reactivate them later."),
                    tr!("Deactivate"),
                    move |this, _, cx| {
                        let c = this.client.clone();
                        this.account_call(None, async move { admin::set_active(&c, id, false).await }, cx)
                    },
                    cx,
                );
            }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(9.))
            .border_b_1()
            .border_color(p.line)
            .when(!active, |d| d.opacity(0.55))
            .child(avatar(Some(u), id, 32., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(u.display_name.clone())
                            .when(u.is_admin, |d| {
                                let tag = if u.is_owner { tr!("Owner") } else { tr!("Admin") };
                                d.child(div().text_color(p.accent).child(tag))
                            }),
                    )
                    .child(div().text_size(px(12.5)).text_color(p.muted).truncate().child(w.email.clone()))
                    .child(div().text_size(px(12.5)).text_color(p.faint).child(about)),
            )
            .children(hand_on)
            .children(password)
            .children(activity)
    }

    /// The owner's offer to hand the server to this admin.
    fn hand_on_button(&self, p: &Palette, id: i64, name: &str, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let name = name.to_owned();
        ghost(p, ("admin-owner", id as u64), tr!("Make owner")).on_click(cx.listener(move |this, _, _, cx| {
            let named = name.clone();
            this.confirm(
                tr!("Hand the server to {name}", name = name.clone()),
                tr!("{name} becomes the server's owner, whom no other admin can remove. You stay an admin, and only they can hand it back.", name = name.clone()),
                tr!("Make owner"),
                move |this, _, cx| {
                    this.me.is_owner = false;
                    let done = tr!("{name} owns the server now.", name = named.clone());
                    let c = this.client.clone();
                    this.account_call(Some(done), async move { admin::transfer_owner(&c, id).await }, cx)
                },
                cx,
            );
        }))
    }

    /// An admin's change to someone's account, then the list again, with
    /// `notice` once it is done.
    fn account_call(
        &mut self,
        notice: Option<String>,
        call: impl Future<Output = flaq_core::api::ApiResult<()>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        (self.error, self.notice) = (None, None);
        cx.spawn(async move |this, cx| {
            let done = io(call).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.notice = notice;
                        this.load_accounts(cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn add_from_elsewhere(&mut self, handle: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        (self.error, self.notice) = (None, None);
        cx.spawn(async move |this, cx| {
            let done = io(async move { admin::add_from_elsewhere(&client, &handle, "").await }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(user) => {
                        this.notice = Some(tr!("@{handle} can join now.", handle = user.handle.clone()));
                        this.load_accounts(cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Which homes' accounts may join, and Turnstile.
    pub fn security_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (Some(s), Some(f)) = (&self.admin.state, &self.admin.fields) else { return hint(p, tr!("Loading…")) };
        let policies = [
            ("local", tr!("This server's own accounts")),
            ("list", tr!("And the homes listed")),
            ("any", tr!("Any Flaq home")),
        ]
        .map(|(value, name)| {
            chip(p, ("admin-policy", value.len() as u64), self.admin.policy == value, name).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.admin.policy = value.to_owned();
                    cx.notify();
                },
            ))
        });
        let homes = f.homes.clone();
        let save = primary_button(p, "admin-homes-save", tr!("Save"), false).on_click(cx.listener(
            move |this, _, window, cx| {
                let body = json!({"policy": this.admin.policy, "homes": homes.read(cx).value().trim()});
                this.admin_save("/admin/homes", body, window, cx);
            },
        ));
        let may_leave = s.homes.may_leave;
        let leave = s.homes.domain.is_some().then(|| {
            switch(
                p,
                "admin-may-leave",
                tr!("This server's accounts may join other servers"),
                may_leave,
                cx.listener(move |this, _, window, cx| {
                    this.admin_save("/admin/homes", json!({"may_leave": !may_leave}), window, cx)
                }),
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_w(px(560.))
            .child(
                part(p, tr!("Accounts that may join"))
                    .child(div().flex().flex_wrap().gap(px(6.)).children(policies))
                    .when(self.admin.policy == "list", |d| d.child(text_box(p, &f.homes)))
                    .child(div().flex().child(save)),
            )
            .children(leave)
            .child(self.turnstile_part(p, s.turnstile.on, cx))
            .children(self.notice.clone().map(|n| hint(p, n)))
    }

    fn turnstile_part(&self, p: &Palette, on: bool, cx: &mut Context<Self>) -> Div {
        let browser = ghost(p, "admin-turnstile-web", tr!("Set up in the browser"))
            .on_click(cx.listener(|this, _, _, cx| this.open_console("security", cx)));
        let off = on.then(|| {
            ghost(p, "admin-turnstile-off", tr!("Turn off")).on_click(
                cx.listener(|this, _, window, cx| this.admin_save("/admin/turnstile/disable", json!({}), window, cx)),
            )
        });
        part(p, if on { tr!("Turnstile: on") } else { tr!("Turnstile: off") })
            .child(hint(
                p,
                tr!("Cloudflare's check against automated sign-ups and sign-ins. Setting it up shows Cloudflare's \
                     widget, so it opens in your browser."),
            ))
            .child(div().flex().gap(px(8.)).child(browser).children(off))
    }

    /// The admin console in the browser, signed in, at `page`.
    pub fn open_console(&mut self, page: &'static str, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |_, cx| {
            let url = io(async move { flaq_core::api::admin_console(&client, page).await }).await;
            cx.update(|cx| cx.open_url(&url));
        })
        .detach();
    }
}
