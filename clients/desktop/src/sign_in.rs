//! Signing in (templates/login.html): which server, then the email and
//! password. The password never leaves this computer; only what is
//! derived from it does (flaq_core::session).

use flaq_core::session::{Saved, Session, sign_in};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, FontWeight, SharedString, Subscription, Window, div, px};

use crate::io::io;
use crate::palette::palette;
use crate::ui::{field, ghost, mark, primary_button};

pub struct SignedIn(pub Session, pub Saved);

/// Adding a server, the person changed their mind.
pub struct Cancelled;

pub struct SignIn {
    server: Entity<InputState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    /// Adding a server beside others: it can be canceled.
    adding: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SignedIn> for SignIn {}
impl EventEmitter<Cancelled> for SignIn {}

fn device_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty());
    format!("Flaq desktop on {}", host.unwrap_or_else(|| std::env::consts::OS.to_owned()))
}

impl SignIn {
    /// `server` fills the address in; `error` says why signing in is asked
    /// for again; `adding` offers Cancel.
    pub fn new(
        server: Option<String>,
        error: Option<String>,
        adding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let server_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("chat.example.com");
            match server {
                Some(server) => state.default_value(server),
                None => state,
            }
        });
        let email = cx.new(|cx| InputState::new(window, cx).placeholder("you@example.com"));
        let password = cx.new(|cx| InputState::new(window, cx).masked(true));
        let subs = [&server_input, &email, &password]
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.submit(window, cx);
                    }
                })
            })
            .into();
        Self { server: server_input, email, password, busy: false, error, adding, _subs: subs }
    }

    fn value(input: &Entity<InputState>, cx: &Context<Self>) -> String {
        input.read(cx).value().trim().to_owned()
    }

    fn problem(server: &str, email: &str, password: &str) -> Option<&'static str> {
        if server.is_empty() {
            Some("Enter your server's address.")
        } else if email.is_empty() {
            Some("Enter your email.")
        } else if password.is_empty() {
            Some("Enter your password.")
        } else {
            None
        }
    }

    fn submit(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (server, email) = (Self::value(&self.server, cx), Self::value(&self.email, cx));
        let password = self.password.read(cx).value().to_string();
        self.error = Self::problem(&server, &email, &password).map(str::to_owned);
        if self.error.is_some() {
            return cx.notify();
        }
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = io(async move { sign_in(&server, &email, &password, &device_name()).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((session, saved)) => cx.emit(SignedIn(session, saved)),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let label: SharedString = if self.busy { "Signing in…".into() } else { "Sign in".into() };
        let button = primary_button(&p, "sign-in", label, self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let error = self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e));
        let card =
            div()
                .w(px(400.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .p(px(40.))
                .rounded(px(22.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .child(div().flex().justify_center().child(mark(44.)))
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .text_size(px(26.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(p.ink)
                        .child("Flaq"),
                )
                .child(div().flex().justify_center().text_size(px(15.)).text_color(p.muted).child(if self.adding {
                    "Sign in to another server."
                } else {
                    "Sign in to your conversations."
                }))
                .child(field(&p, "SERVER", &self.server))
                .child(field(&p, "EMAIL", &self.email))
                .child(field(&p, "PASSWORD", &self.password))
                .children(error)
                .child(button)
                .when(self.adding, |card| {
                    card.child(div().flex().justify_center().child(
                        ghost(&p, "cancel-add", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(Cancelled))),
                    ))
                });
        div().size_full().flex().items_center().justify_center().child(card)
    }
}
