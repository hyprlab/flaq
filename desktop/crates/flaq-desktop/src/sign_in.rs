//! Signing in (templates/login.html): which server, then the email and
//! password. The password never leaves this computer; only what is
//! derived from it does (flaq_core::session).

use flaq_core::session::{Saved, Session, sign_in};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, EventEmitter, FontWeight, SharedString, Subscription, Window, div, px};

use crate::io::io;
use crate::palette::{Palette, palette};
use crate::ui::mark;

pub struct SignedIn(pub Session, pub Saved);

pub struct SignIn {
    server: Entity<InputState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SignedIn> for SignIn {}

fn device_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty());
    format!("Flaq desktop on {}", host.unwrap_or_else(|| std::env::consts::OS.to_owned()))
}

impl SignIn {
    pub fn new(server: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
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
        Self { server: server_input, email, password, busy: false, error: None, _subs: subs }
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

fn field(p: &Palette, label: &'static str, input: &Entity<InputState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(p.muted).child(label))
        .child(Input::new(input).h(px(45.)).bg(p.field).rounded(px(10.)).text_size(px(15.)))
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let label: SharedString = if self.busy { "Signing in…".into() } else { "Sign in".into() };
        let button = div()
            .id("sign-in")
            .h(px(41.))
            .rounded(px(10.))
            .bg(p.accent_fill)
            .when(self.busy, |d| d.opacity(0.7))
            .text_color(p.accent_ink)
            .font_weight(FontWeight::BOLD)
            .text_size(px(15.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
            .child(label);
        let error = self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e));
        let card = div()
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
            .child(
                div()
                    .flex()
                    .justify_center()
                    .text_size(px(15.))
                    .text_color(p.muted)
                    .child("Sign in to your conversations."),
            )
            .child(field(&p, "SERVER", &self.server))
            .child(field(&p, "EMAIL", &self.email))
            .child(field(&p, "PASSWORD", &self.password))
            .children(error)
            .child(button);
        div().size_full().flex().items_center().justify_center().bg(p.bg).child(card)
    }
}
