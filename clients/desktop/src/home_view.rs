//! Signed in at a Connect that is the account's home, with no server yet:
//! the window shows the account, with adding a server, its settings
//! (settings.rs, its password and devices), and signing out to use another
//! account. The rail stays, with App settings at its foot.

use flaq_core::api::Client;
use flaq_core::models::UserReply;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, Window, div, px};

use crate::app::FlaqApp;
use crate::io::io;
use crate::palette::Palette;
use crate::settings::{Settings, SettingsEvent};
use crate::ui::{ghost, mark, primary_button};

impl FlaqApp {
    /// What fills the window beside the rail while the home is all there is.
    pub(crate) fn home_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.vault.home.as_ref()?;
        let add = primary_button(p, "home-add-server", tr!("Add a server"), false)
            .on_click(cx.listener(|this, _, window, cx| this.start_adding(window, cx)));
        let settings = ghost(p, "home-settings", tr!("Account settings"))
            .on_click(cx.listener(|this, _, window, cx| this.open_home_settings(window, cx)));
        let other = ghost(p, "home-other-account", tr!("Use another account"))
            .on_click(cx.listener(|this, _, window, cx| this.sign_out_home(window, cx)));
        let note = self.home_note.clone().map(|n| div().text_size(px(13.5)).text_color(p.danger).child(n));
        let card = div()
            .w(px(440.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .p(px(40.))
            .rounded(px(18.))
            .border_1()
            .border_color(p.line)
            .bg(p.surface)
            .child(mark(48.))
            .child(div().text_size(px(22.)).font_weight(FontWeight::EXTRA_BOLD).child(home.handle.clone()))
            .child(div().w_full().text_center().text_size(px(14.5)).text_color(p.muted).child(tr!(
                "You are signed in to your Flaq account. Add a server by its address or invite link: where it takes your account, you join as this handle with no password."
            )))
            .children(note)
            .child(div().pt(px(6.)).child(add))
            .child(div().flex().gap(px(8.)).child(settings).child(other));
        Some(centered(card).into_any_element())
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
                Err(err) if err.is(401) => {
                    this.sign_out_home(window, cx);
                    if let Some(view) = this.adding.clone() {
                        view.update(cx, |view, cx| {
                            view.error = Some(tr!("Your account signed this app out. Sign in again."));
                            cx.notify();
                        });
                    }
                }
                Err(err) => this.home_note = Some(err.message),
            });
        })
        .detach();
    }

    fn show_home_settings(
        &mut self,
        client: Client,
        handle: String,
        me: flaq_core::models::User,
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
                SettingsEvent::Saved(_) => {}
            }
            cx.notify();
        });
        (self.home_note, self.home_settings) = (None, Some((view, sub)));
        cx.notify();
    }
}

fn centered(card: Div) -> Div {
    div().size_full().flex().items_center().justify_center().child(card)
}
