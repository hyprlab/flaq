//! The password, asked for once on an app signed in before Flaq's
//! encryption took on ML-KEM (docs/ENCRYPTION.md#passwords-and-the-identity).
//! An identity's ML-KEM key lives in the backup only the password opens, so
//! an app that kept the other keys from an earlier sign-in needs the password
//! one more time: it opens the backup and takes the key from it, or adds one.
//! The vault keeps it from then on, beside the other keys.

use flaq_core::api::Client;
use flaq_core::vault::Accounts;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, KeyDownEvent, MouseButton, Pixels, Window, div, hsla};

use crate::app::FlaqApp;
use crate::io::io;
use crate::motion::{SMOOTH, arrive, fade_in};
use crate::palette::Palette;
use crate::settings_modal::frame;
use crate::ui::{field, ghost, primary_button};
use crate::zoom::px;

/// Whose keys the password opens: the account's home's, or those of a
/// server signed in to with a password.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Home,
    Server(String),
}

pub struct KemAsk {
    target: Target,
    input: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

/// The next keys without an ML-KEM key, if any, passing over `skip`.
fn target(vault: &Accounts, skip: &[Target]) -> Option<Target> {
    let home = vault.home.as_ref().filter(|h| h.kem.is_none()).map(|_| Target::Home);
    let servers = vault.sessions.iter().filter(|s| s.kem.is_none() && s.home.is_none());
    home.into_iter().chain(servers.map(|s| Target::Server(s.server.clone()))).find(|t| !skip.contains(t))
}

/// Gives `kem` to every saved copy of the identity whose signing key is
/// `sign`; the servers whose sessions took it.
fn spread(vault: &mut Accounts, sign: &str, kem: &str) -> Vec<String> {
    if let Some(home) = vault.home.as_mut().filter(|h| h.sign == sign) {
        home.kem = Some(kem.to_owned());
    }
    let lacking = vault.sessions.iter_mut().filter(|s| s.sign == sign && s.kem.is_none());
    lacking
        .map(|s| {
            s.kem = Some(kem.to_owned());
            s.server.clone()
        })
        .collect()
}

impl FlaqApp {
    /// Where the vault lacks an ML-KEM key: from the home, if it has one
    /// now, or else the password asked for, where the server takes one.
    pub fn check_kem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((sign, kem)) = self.vault.home.as_ref().and_then(|h| Some((h.sign.clone(), h.kem.clone()?))) {
            let took = spread(&mut self.vault, &sign, &kem);
            self.reopen(took, window, cx);
        }
        if self.kem_ask.is_some() || self.kem_put_off {
            return;
        }
        let Some(target) = target(&self.vault, &self.kem_skip) else { return };
        let Some(client) = self.kem_client(&target) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let takes = io(async move { flaq_core::session::takes_kem(&client).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if takes {
                    if this.kem_ask.is_none() {
                        this.ask_kem(target, window, cx);
                    }
                } else {
                    // A server too old to keep the key: the next, if any.
                    this.kem_skip.push(target);
                    this.check_kem(window, cx);
                }
            });
        })
        .detach();
    }

    fn kem_client(&self, target: &Target) -> Option<Client> {
        match target {
            Target::Home => self.vault.home.as_ref().map(|h| h.client()),
            Target::Server(server) => {
                let saved = self.vault.sessions.iter().find(|s| &s.server == server)?;
                Some(Client::new(&saved.server, Some(saved.token.clone())))
            }
        }
    }

    fn ask_kem(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.unlock_kem(window, cx);
            }
        })
        .detach();
        input.update(cx, |i, cx| i.focus(window, cx));
        self.kem_ask = Some(KemAsk { target, input, busy: false, error: None });
        cx.notify();
    }

    fn unlock_kem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.kem_ask.as_ref().filter(|a| !a.busy) else { return };
        let (password, target) = (ask.input.read(cx).value().to_string(), ask.target.clone());
        let Some(client) = self.kem_client(&target) else { return };
        let ask = self.kem_ask.as_mut().expect("asking");
        if password.is_empty() {
            ask.error = Some(tr!("Enter your password."));
            return cx.notify();
        }
        (ask.busy, ask.error) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let done = io(async move { flaq_core::session::add_kem(&client, &password).await }).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(identity) => {
                    let (sign, kem) = (identity.export().1, identity.export_kem().unwrap_or_default());
                    this.kem_ask = None;
                    let took = spread(&mut this.vault, &sign, &kem);
                    this.save();
                    this.reopen(took, window, cx);
                    this.check_kem(window, cx);
                }
                Err(err) => {
                    if let Some(ask) = this.kem_ask.as_mut() {
                        (ask.busy, ask.error) = (false, Some(err.message));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Opens again the sessions of these servers, with the keys the vault
    /// has for them now.
    fn reopen(&mut self, servers: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if servers.is_empty() {
            return;
        }
        self.save();
        for server in servers {
            if let Some(ix) = self.accounts.iter().position(|a| a.server == server) {
                self.retry(ix, window, cx);
            }
        }
    }

    /// The card over the whole window, whose corners are `corner`, while
    /// the update prompt isn't showing.
    pub fn kem_prompt(&self, p: &Palette, corner: Pixels, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let ask = self.kem_ask.as_ref().filter(|_| !crate::update_prompt::showing(cx))?;
        let line =
            tr!("Flaq now also protects your messages against computers of the future that could break today's \
             encryption. Enter your password once to turn this on here.");
        let failed = ask.error.clone().map(|why| div().text_size(px(13.5)).text_color(p.danger).child(why));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().text_size(px(14.5)).text_color(p.muted).child(line))
            .child(field(p, tr!("Password"), &ask.input))
            .children(failed);
        let later = ghost(p, "kem-later", tr!("Not now"))
            .h(px(40.))
            .px(px(16.))
            .flex()
            .items_center()
            .on_click(cx.listener(|this, _, _, cx| this.put_off_kem(cx)));
        let go = primary_button(p, "kem-go", tr!("Turn on"), ask.busy)
            .on_click(cx.listener(|this, _, window, cx| this.unlock_kem(window, cx)));
        let buttons = div().w_full().flex().justify_end().gap(px(8.)).child(later).child(go);
        let card = frame(p, tr!("Stronger encryption"), body, buttons)
            .w(px(460.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let layer = div()
            .id("kem-prompt")
            .occlude()
            .absolute()
            .inset_0()
            .rounded(corner)
            .bg(hsla(0., 0., 0., 0.45))
            .flex()
            .items_center()
            .justify_center()
            .child(arrive(card, "kem-card", 10., SMOOTH));
        Some(fade_in(layer, "kem-prompt-in", SMOOTH))
    }

    /// Not now: asked again the next time the app opens.
    fn put_off_kem(&mut self, cx: &mut Context<Self>) {
        self.kem_ask = None;
        self.kem_put_off = true;
        cx.notify();
    }

    /// Escape is Not now.
    pub fn kem_prompt_key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.kem_ask.is_none() || ev.keystroke.key != "escape" {
            return false;
        }
        self.put_off_kem(cx);
        true
    }
}
