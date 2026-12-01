//! Signed in at a Connect that is the account's home, with no server yet:
//! the window guides the next steps, confirming the email address and
//! joining a first server with the account, and keeps its settings
//! (settings.rs, its password and devices) and signing out to use another
//! account at hand. The rail stays, with App settings at its foot.

use flaq_core::api::{Client, Method};
use flaq_core::models::{User, UserReply};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, Window, div};

use crate::app::FlaqApp;
use crate::io::io;
use crate::palette::Palette;
use crate::settings::{Settings, SettingsEvent};
use crate::sign_in::Purpose;
use crate::ui::{field, ghost, icon, mark, primary_button};
use crate::zoom::px;

/// A step of the guide: its number, or a tick once done, beside what to do.
fn step(p: &Palette, number: &str, done: bool, name: String, body: Div) -> Div {
    let badge = div()
        .flex_none()
        .size(px(28.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(13.5))
        .font_weight(FontWeight::BOLD);
    let badge = if done {
        badge.bg(p.selected).child(icon("done", 15., p.accent))
    } else {
        badge.bg(p.accent_fill).text_color(p.accent_ink).child(number.to_owned())
    };
    div().flex().gap(px(14.)).child(badge).child(
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .child(div().pt(px(3.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(name))
            .child(body),
    )
}

fn words(p: &Palette, text: String) -> Div {
    div().text_size(px(14.)).text_color(p.muted).child(text)
}

impl FlaqApp {
    /// What fills the window beside the rail while the home is all there is.
    pub(crate) fn home_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.vault.home.as_ref()?;
        let settings = ghost(p, "home-settings", tr!("Account settings"))
            .on_click(cx.listener(|this, _, window, cx| this.open_home_settings(window, cx)));
        let other = ghost(p, "home-other-account", tr!("Use another account"))
            .on_click(cx.listener(|this, _, window, cx| this.sign_out_home(window, cx)));
        let note = self.home_note.clone().map(|n| div().text_size(px(13.5)).text_color(p.muted).child(n));
        let card = div()
            .w(px(520.))
            .flex()
            .flex_col()
            .gap(px(18.))
            .p(px(40.))
            .rounded(px(22.))
            .border_1()
            .border_color(p.line)
            .bg(p.surface)
            .child(div().flex().justify_center().child(mark(48.)))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(24.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .child(tr!("Your Flaq account is ready")),
            )
            .child(div().w_full().text_center().text_size(px(15.)).text_color(p.muted).child(home.handle.clone()))
            .child(self.confirm_step(p, cx))
            .child(self.join_step(p, cx))
            .children(note)
            .child(div().pt(px(4.)).flex().justify_center().gap(px(8.)).child(settings).child(other));
        let fits = div().min_h_full().flex().items_center().justify_center().py(px(56.)).child(card);
        Some(div().id("home-guide").size_full().overflow_y_scroll().child(fits).into_any_element())
    }

    /// Whether the home said the address is confirmed: a home that doesn't
    /// say, a server, never blocks the way. None until it has answered.
    fn confirmed(&self) -> Option<bool> {
        self.home_me.as_ref().map(|me| me.confirmed.unwrap_or(true))
    }

    fn confirm_step(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        match self.confirmed() {
            Some(true) => {
                return step(
                    p,
                    "1",
                    true,
                    tr!("Confirm your email"),
                    words(p, tr!("Done: your address is confirmed.")),
                );
            }
            None => return step(p, "1", false, tr!("Confirm your email"), words(p, tr!("Checking your account…"))),
            Some(false) => {}
        }
        let email = self.home_me.as_ref().and_then(|me| me.email.clone()).unwrap_or_default();
        let check = ghost(p, "home-check-confirmed", tr!("I've confirmed it"))
            .on_click(cx.listener(|this, _, window, cx| this.refresh_home(window, cx)));
        let again = ghost(p, "home-confirm-again", tr!("Send it again"))
            .on_click(cx.listener(|this, _, window, cx| this.confirm_again(window, cx)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(words(
                p,
                tr!("We sent a link to {email}. Open it to confirm your address: servers let you join once it is. It works for an hour.", email = email),
            ))
            .child(div().flex().gap(px(8.)).child(check).child(again));
        step(p, "1", false, tr!("Confirm your email"), body)
    }

    fn join_step(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let handle = self.vault.home.as_ref().map(|h| h.handle.clone()).unwrap_or_default();
        let join = primary_button(p, "home-join", tr!("Join"), false)
            .on_click(cx.listener(|this, _, window, cx| this.join_from_guide(window, cx)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(words(
                p,
                tr!("Paste the invite link you were sent, or type the server's address. A server that takes Flaq accounts lets you in as {handle}, with no new password.", handle = handle),
            ))
            .child(field(p, tr!("Invite link or address"), &self.home_join))
            .child(div().flex().child(join))
            .child(words(p, tr!("No invite yet? Ask the person who runs your group's server for one.")));
        step(p, "2", false, tr!("Join your first server"), body)
    }

    /// The guide's Join: the address goes to the sign-in card, which offers
    /// to join as the account.
    pub(crate) fn join_from_guide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.home_join.read(cx).value().trim().to_owned();
        self.home_note = if typed.is_empty() {
            Some(tr!("Paste an invite link or type a server's address first."))
        } else if self.confirmed() == Some(false) {
            Some(tr!("Confirm your email first: open the link we sent, then choose I've confirmed it."))
        } else {
            None
        };
        if self.home_note.is_some() {
            return cx.notify();
        }
        self.begin(Purpose::Add, Some(&typed), window, cx);
    }

    /// What the home says of the account now: whether its address is confirmed.
    pub(crate) fn refresh_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = self.vault.home.clone() else { return };
        let client = Client::new(&home.server, Some(home.token.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let reply = io(async move { client.get::<UserReply>("/api/v1/me").await }).await;
            let _ = this.update_in(cx, |this, window, cx| match reply {
                Ok(reply) => {
                    let now = reply.user.confirmed == Some(true) && this.confirmed() == Some(false);
                    this.home_note = now.then(|| tr!("Your email address is confirmed."));
                    this.home_me = Some(reply.user);
                    cx.notify();
                }
                Err(err) if err.is(401) => this.signed_out_of_home(window, cx),
                Err(err) => {
                    this.home_note = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn confirm_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = self.vault.home.clone() else { return };
        let client = Client::new(&home.server, Some(home.token.clone()));
        cx.spawn_in(window, async move |this, cx| {
            let sent = io(async move { client.act(Method::POST, "/api/v1/me/confirm", None).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.home_note = Some(match sent {
                    Ok(()) => tr!("Sent. Look in your inbox, and in spam if it isn't there."),
                    Err(err) => err.message,
                });
                this.refresh_home(window, cx);
            });
        })
        .detach();
    }

    /// The home turned this app's token away: sign in again, saying why.
    fn signed_out_of_home(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sign_out_home(window, cx);
        if self.accounts.is_empty() {
            self.begin(Purpose::Account, None, window, cx);
        }
        if let Some(view) = self.adding.clone() {
            view.update(cx, |view, cx| {
                view.error = Some(tr!("Your account signed this app out. Sign in again."));
                cx.notify();
            });
        }
    }

    /// The home's own settings, once it has said who the account is.
    pub(crate) fn open_home_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(home) = self.vault.home.clone() else { return };
        self.app_settings = None;
        let client = Client::new(&home.server, Some(home.token.clone()));
        let asking = client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let reply = io(async move { asking.get::<UserReply>("/api/v1/me").await }).await;
            let _ = this.update_in(cx, |this, window, cx| match reply {
                Ok(reply) => this.show_home_settings(client, home.handle.clone(), reply.user, window, cx),
                Err(err) if err.is(401) => this.signed_out_of_home(window, cx),
                Err(err) => {
                    this.home_note = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn show_home_settings(
        &mut self,
        client: Client,
        handle: String,
        me: User,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = tr!("Your Flaq account");
        let view = cx.new(|cx| Settings::new(client, label, me, window, cx).for_home(handle));
        let sub = cx.subscribe(&view, |this, _, ev: &SettingsEvent, cx| {
            match ev {
                SettingsEvent::Close => this.home_settings = None,
                SettingsEvent::ListKey(listk) => {
                    if let Some(home) = this.vault.home.as_mut() {
                        home.listk = listk.clone();
                    }
                    this.save();
                }
                SettingsEvent::Saved(_) | SettingsEvent::Server(_) | SettingsEvent::ViewAs(_) => {}
            }
            cx.notify();
        });
        (self.home_note, self.home_settings) = (None, Some((view, sub)));
        cx.notify();
    }
}
