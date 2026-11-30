//! Adding a server, in two steps: its address, then an account on it. The
//! address is asked what it is (`/.well-known/flaq`, docs/CONNECT.md); a
//! server that takes new accounts offers Create account beside Sign in, one
//! that doesn't offers Sign in alone. The password never leaves this
//! computer; only what is derived from it does (flaq_core::session). With a
//! home (docs/IDENTITY.md), a server that takes its accounts offers to join
//! as that account instead, with no password at all. The view is
//! sign_in_view.rs.

use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::home::{Home, join_invited, move_home};
use flaq_core::models::ServerInfo;
use flaq_core::reach::find;
use flaq_core::session::{NewAccount, Saved, Session, password_problem, sign_in, sign_up};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Image, ImageFormat, Subscription, Window};

use crate::io::io;

/// Signed in: the session, what to keep, the account's home when the
/// server is one, and whether that is all it is: a Connect, which keeps
/// accounts but has no conversations.
pub struct SignedIn(pub Session, pub Saved, pub Option<Home>, pub bool);

/// Adding a server, the person changed their mind.
pub struct Cancelled;

/// The account moved to a new home: it, and the servers joined from it.
pub struct Moved(pub Home, pub Vec<(Session, Saved)>);

/// A server that takes Flaq accounts, found by someone with none: they
/// chose to make one first and join this server with it (its address).
pub struct WantsFlaqAccount(pub String);

/// What the card is for, which sets its words and where it starts.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Purpose {
    /// Adding a server: the rail's plus, or the home's guide.
    #[default]
    Add,
    /// From the welcome: an invite link or a server's address.
    Invite,
    /// From the welcome: an account there is already.
    Account,
    /// From the welcome: a new Flaq account, at Flaq's own Connect.
    FlaqAccount,
}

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
    /// The new account's username: the name in its handle.
    pub handle: Entity<InputState>,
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
    /// The account's home, to join servers that take its accounts.
    pub home: Option<Home>,
    /// Chose to use an account on the server rather than the home's.
    pub own_account: bool,
    /// What happened, said quietly: not an error.
    pub notice: Option<String>,
    /// Said under the address only: which account the app is signed in as.
    pub intro: Option<String>,
    /// Moving the account away from this home: the new one is being made.
    pub moving: Option<Home>,
    pub purpose: Purpose,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SignedIn> for SignIn {}
impl EventEmitter<Cancelled> for SignIn {}
impl EventEmitter<Moved> for SignIn {}
impl EventEmitter<WantsFlaqAccount> for SignIn {}

/// `@name@home` typed where an address goes: the home is asked, and the
/// handle signed in with.
fn typed_handle(typed: &str) -> Option<flaq_proto::account::Handle> {
    typed.starts_with('@').then(|| flaq_proto::account::Handle::parse(typed).ok()).flatten()
}

pub fn device_name() -> String {
    let host = std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty());
    tr!("Flaq desktop on {computer}", computer = host.unwrap_or_else(|| std::env::consts::OS.to_owned()))
}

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
        let input = |placeholder: String, masked: bool, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(masked))
        };
        let server_input = cx.new(|cx| {
            let state = InputState::new(window, cx).placeholder("chat.example.com");
            match &server {
                Some(server) => state.default_value(server.clone()),
                None => state,
            }
        });
        // Translators: an example of a person's full name.
        let name = input(tr!("Ada Lovelace"), false, window, cx);
        // Translators: an example of a username, the name in a handle such as @ada@example.com.
        let handle = input(tr!("ada"), false, window, cx);
        let email = input("you@example.com".into(), false, window, cx);
        let password = input(String::new(), true, window, cx);
        let again = input(String::new(), true, window, cx);
        let mut subs: Vec<Subscription> = [&server_input, &name, &handle, &email, &password, &again]
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.submit(window, cx);
                    }
                })
            })
            .into();
        // The handle it will make is shown as the username is typed.
        subs.push(cx.subscribe(&handle, |_, _, ev: &InputEvent, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        }));
        let mut this = Self {
            server: server_input,
            name,
            handle,
            email,
            password,
            again,
            found: None,
            mode: Mode::SignIn,
            busy: false,
            error: None,
            adding,
            known: server.is_some(),
            home: flaq_core::vault::load().home,
            own_account: false,
            notice: None,
            intro: None,
            moving: None,
            purpose: Purpose::Add,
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
            let typed = Self::value(&self.server, cx);
            if typed_handle(&typed).is_some() {
                self.email.update(cx, |input, cx| input.set_value(typed, window, cx));
            }
            return self.ask(cx);
        }
        if self.joining_only() {
            return self.join_as_home(cx);
        }
        self.account(window, cx);
    }

    /// Back to the address, to try another server.
    pub fn change_server(&mut self, cx: &mut Context<Self>) {
        (self.found, self.error, self.own_account) = (None, None, false);
        cx.notify();
    }

    /// An account on the server instead of the home's.
    pub fn use_own_account(&mut self, cx: &mut Context<Self>) {
        (self.own_account, self.error) = (true, None);
        cx.notify();
    }

    /// Someone new, from the welcome with an invite, at a server that takes
    /// Flaq accounts: it can offer to make one first (welcome.rs).
    pub fn offers_flaq_account(&self) -> bool {
        let takes = self
            .found
            .as_ref()
            .is_some_and(|f| !f.info.is_home_only() && f.info.accepts(flaq_core::reach::DEFAULT_HOME));
        flaq_core::reach::CONNECT && takes && self.home.is_none() && self.purpose == Purpose::Invite
    }

    /// Whether the card offers only joining as the home's account.
    pub fn joining_only(&self) -> bool {
        self.joinable().is_some() && !self.own_account && self.moving.is_none()
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        (self.mode, self.error) = (mode, None);
        cx.notify();
    }

    /// Step one: what is at this address? A handle, `@name@home`, asks its
    /// home, and fills itself in to sign in with.
    fn ask(&mut self, cx: &mut Context<Self>) {
        let mut typed = Self::value(&self.server, cx);
        if let Some(handle) = typed_handle(&typed) {
            typed = handle.home;
        }
        if typed.is_empty() {
            self.error = Some(tr!("Enter your server's address."));
            return cx.notify();
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let connects = flaq_core::reach::connects(&flaq_core::vault::load().connects);
            let result = io(async move { find(&typed, &connects).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((address, info)) => this.found_server(address, info, cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn found_server(&mut self, origin: String, info: ServerInfo, cx: &mut Context<Self>) {
        if self.moving.is_some() && (info.home.is_none() || !info.takes_accounts()) {
            self.error = Some(tr!("That address does not take new accounts for people to move to."));
            return;
        }
        // A server you're signing in to again, or one that takes no one new,
        // starts at Sign in; one you're adding that does, at Create account.
        self.mode = match self.purpose {
            Purpose::FlaqAccount if info.takes_accounts() => Mode::SignUp,
            Purpose::Account => Mode::SignIn,
            _ if info.takes_accounts() && !self.known => Mode::SignUp,
            _ => Mode::SignIn,
        };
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
            return Some(tr!("Enter your full name."));
        }
        if self.mode == Mode::SignUp && Self::value(&self.handle, cx).trim_start_matches('@').is_empty() {
            return Some(tr!("Choose a username."));
        }
        if email.is_empty() {
            return Some(tr!("Enter your email."));
        }
        if self.mode == Mode::SignIn {
            return password.is_empty().then(|| tr!("Enter your password."));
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
        let (server, mode, home_only) = (found.origin.clone(), self.mode, found.info.is_home_only());
        let (name, handle, email) =
            (Self::value(&self.name, cx), Self::value(&self.handle, cx), Self::value(&self.email, cx));
        let password = self.password.read(cx).value().to_string();
        let invite = found.info.invite.clone();
        self.busy = true;
        cx.notify();
        if let Some(old) = self.moving.clone() {
            return self.move_to(old, server, [name, handle, email, password], cx);
        }
        cx.spawn(async move |this, cx| {
            let result = io(async move {
                let invite = invite.as_deref();
                let new = NewAccount { name: &name, handle: &handle, email: &email, password: &password, invite };
                match mode {
                    Mode::SignIn => sign_in(&server, &email, &password, &device_name()).await,
                    Mode::SignUp => sign_up(&server, &new, &device_name()).await,
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(signed) => cx.emit(SignedIn(signed.session, signed.saved, signed.home, home_only)),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl SignIn {
    /// The home whose accounts the server found takes, unless it is that home.
    pub fn joinable(&self) -> Option<&Home> {
        let found = self.found.as_ref()?;
        let home = self.home.as_ref()?;
        let itself = found.info.home.as_ref().is_some_and(|h| h.domain == home.domain);
        (found.info.accepts(&home.domain) && !itself).then_some(home)
    }

    /// Joins the server as the home's account: no password.
    pub fn join_as_home(&mut self, cx: &mut Context<Self>) {
        let (Some(home), Some(found)) = (self.joinable().cloned(), self.found.as_ref()) else { return };
        if self.busy {
            return;
        }
        let (server, invite) = (found.origin.clone(), found.info.invite.clone());
        (self.busy, self.error) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = io(async move { join_invited(&home, &server, &device_name(), invite.as_deref()).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((session, saved)) => cx.emit(SignedIn(session, saved, None, false)),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl SignIn {
    /// A link to set a new password, emailed: from a Connect that is a
    /// home, or a server with email set.
    pub fn forgot(&mut self, cx: &mut Context<Self>) {
        let (Some(found), email) = (self.found.as_ref(), Self::value(&self.email, cx)) else { return };
        if email.is_empty() {
            self.error = Some(tr!("Enter your email address first."));
            return cx.notify();
        }
        let home = found.origin.clone();
        (self.busy, self.error, self.notice) = (true, None, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = io(async move { flaq_core::session::forgot(&home, &email).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(()) => {
                        this.notice = Some(tr!(
                            "If that address has an account here, a link to set a new password is on its way."
                        ))
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl SignIn {
    /// Makes the account at the new home, which takes this one's keys, and
    /// moves the list of servers there (flaq_core::home::move_home).
    fn move_to(&mut self, old: Home, server: String, fields: [String; 4], cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = io(async move {
                let [name, handle, email, password] = &fields;
                let new = NewAccount { name, handle, email, password, invite: None };
                move_home(&old, &server, &new, &device_name()).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok((home, joined)) => cx.emit(Moved(home, joined)),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
