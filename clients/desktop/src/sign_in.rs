//! Adding a server, in two steps: its address, then an account on it. The
//! address is asked what it is (`/.well-known/flaq`, docs/CONNECT.md); a
//! server that takes new accounts offers Create account beside Sign in, one
//! that doesn't offers Sign in alone. The password never leaves this
//! computer; only what is derived from it does (flaq_core::session). The
//! view is sign_in_view.rs.

use std::sync::Arc;

use flaq_core::api::{Client, probe};
use flaq_core::models::{ServerInfo, WellKnown};
use flaq_core::session::{Saved, Session, password_problem, sign_in, sign_up};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Image, ImageFormat, Subscription, Window};

use crate::io::io;

pub struct SignedIn(pub Session, pub Saved);

/// Adding a server, the person changed their mind.
pub struct Cancelled;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    SignIn,
    SignUp,
}

/// The server the address led to, once it answered.
pub struct Found {
    pub origin: String,
    pub info: ServerInfo,
    pub icon: Option<Arc<Image>>,
}

pub struct SignIn {
    pub server: Entity<InputState>,
    pub name: Entity<InputState>,
    pub email: Entity<InputState>,
    pub password: Entity<InputState>,
    pub again: Entity<InputState>,
    /// None while the address is being asked for.
    pub found: Option<Found>,
    pub mode: Mode,
    pub busy: bool,
    pub error: Option<String>,
    /// Adding a server beside others: it can be canceled.
    pub adding: bool,
    /// A server already on the rail, asked about again to sign back in.
    known: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SignedIn> for SignIn {}
impl EventEmitter<Cancelled> for SignIn {}

fn device_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty());
    format!("Flaq desktop on {}", host.unwrap_or_else(|| std::env::consts::OS.to_owned()))
}

const CONNECT_LATER: &str = "That's a Flaq Connect address. This version of the app can't use those yet: \
     ask the server's admin for its own address.";

impl SignIn {
    /// `server` fills the address in and asks it at once, for signing in
    /// again; `error` says why; `adding` offers Cancel.
    pub fn new(
        server: Option<String>,
        error: Option<String>,
        adding: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = |placeholder: &'static str, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(masked))
        };
        let server_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("chat.example.com");
            match &server {
                Some(server) => state.default_value(server.clone()),
                None => state,
            }
        });
        let name = input("Ada Lovelace", false, window, cx);
        let email = input("you@example.com", false, window, cx);
        let password = input("", true, window, cx);
        let again = input("", true, window, cx);
        let subs = [&server_input, &name, &email, &password, &again]
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.submit(window, cx);
                    }
                })
            })
            .into();
        let mut this = Self {
            server: server_input,
            name,
            email,
            password,
            again,
            found: None,
            mode: Mode::SignIn,
            busy: false,
            error: None,
            adding,
            known: server.is_some(),
            _subs: subs,
        };
        if server.is_some() {
            this.ask(cx);
        }
        this.error = error.or(this.error);
        this
    }

    fn value(input: &Entity<InputState>, cx: &Context<Self>) -> String {
        input.read(cx).value().trim().to_owned()
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.found.is_none() {
            return self.ask(cx);
        }
        self.account(window, cx);
    }

    /// Back to the address, to try another server.
    pub fn change_server(&mut self, cx: &mut Context<Self>) {
        (self.found, self.error) = (None, None);
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        (self.mode, self.error) = (mode, None);
        cx.notify();
    }

    /// Step one: what is at this address?
    fn ask(&mut self, cx: &mut Context<Self>) {
        let typed = Self::value(&self.server, cx);
        if typed.is_empty() {
            self.error = Some("Enter your server's address.".into());
            return cx.notify();
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = io(async move { probe(&typed).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(probed) => match probed.answer {
                        WellKnown::Server(info) => this.found_server(probed.origin, info, cx),
                        WellKnown::Connect { .. } => this.error = Some(CONNECT_LATER.into()),
                    },
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn found_server(&mut self, origin: String, info: ServerInfo, cx: &mut Context<Self>) {
        // A server you're signing in to again, or one that takes no one new,
        // starts at Sign in; one you're adding that does, at Create account.
        self.mode = if info.takes_accounts() && !self.known { Mode::SignUp } else { Mode::SignIn };
        let icon_url = info.icon_url.clone();
        self.found = Some(Found { origin: origin.clone(), info, icon: None });
        let Some(url) = icon_url else { return };
        cx.spawn(async move |this, cx| {
            let client = Client::new(&origin, None);
            let Ok(bytes) = io(async move { client.bytes(&url).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(found) = this.found.as_mut().filter(|f| f.origin == origin) {
                    found.icon = Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes)));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn problem(&self, cx: &Context<Self>) -> Option<String> {
        let (email, password) = (Self::value(&self.email, cx), self.password.read(cx).value().to_string());
        if self.mode == Mode::SignUp && Self::value(&self.name, cx).is_empty() {
            return Some("Enter your full name.".into());
        }
        if email.is_empty() {
            return Some("Enter your email.".into());
        }
        if self.mode == Mode::SignIn {
            return password.is_empty().then(|| "Enter your password.".into());
        }
        password_problem(&password, &self.again.read(cx).value())
    }

    /// Step two: sign in, or make the account.
    fn account(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.error = self.problem(cx);
        if self.error.is_some() {
            return cx.notify();
        }
        let Some(found) = &self.found else { return };
        let (server, mode) = (found.origin.clone(), self.mode);
        let (name, email) = (Self::value(&self.name, cx), Self::value(&self.email, cx));
        let password = self.password.read(cx).value().to_string();
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = io(async move {
                match mode {
                    Mode::SignIn => sign_in(&server, &email, &password, &device_name()).await,
                    Mode::SignUp => sign_up(&server, &name, &email, &password, &device_name()).await,
                }
            })
            .await;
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
