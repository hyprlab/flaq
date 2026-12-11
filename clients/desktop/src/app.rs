//! The window's root: the server rail (servers.rs) and the server on
//! screen. Every server signed in to opens and stays connected on its own,
//! so the rail can show what's new on the others. With none yet, signing in
//! fills the window.

use flaq_core::models::ServerInfo;
use flaq_core::session::{Saved, Session, restore};
use flaq_core::vault::{self, Accounts};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, Window, div};

use crate::app_settings::AppSection;
use crate::chrome::{WindowBar, inner_radius, radius};
use crate::palette::{Palette, palette};
use crate::servers::{Entry, label};
use crate::sign_in::{Cancelled, SignIn, SignedIn};
use crate::ui::ghost;
use crate::workspace::{HomeKey, SignedOut, Workspace, start};
use crate::zoom::px;

pub enum State {
    Opening,
    Ready(Entity<Workspace>),
    /// The server signed this app out: sign in again.
    SignIn(Entity<SignIn>),
    /// It couldn't be reached, or answered with an error.
    Failed(String),
}

/// Every server's workspace that is open, for what spans servers: mutual
/// servers on a profile, a friend or block made on each.
#[derive(Default)]
pub struct Signed(pub Vec<gpui_kit::WeakEntity<crate::workspace::Workspace>>);

impl gpui_kit::Global for Signed {}

pub struct Account {
    pub server: String,
    pub state: State,
}

impl Account {
    pub fn entry(&self, cx: &App) -> Entry {
        let server = self.server.clone();
        match &self.state {
            State::Ready(ws) => {
                let ws = ws.read(cx);
                let (unread, mentions) = ws.unread();
                Entry { label: label(&ws.server, &server), server, icon: ws.server_icon.clone(), unread, mentions }
            }
            _ => {
                Entry { label: label(&ServerInfo::default(), &server), server, icon: None, unread: false, mentions: 0 }
            }
        }
    }
}

pub struct FlaqApp {
    pub vault: Accounts,
    pub accounts: Vec<Account>,
    pub active: usize,
    /// Signing in to another server, or the first.
    pub adding: Option<Entity<SignIn>>,
    /// The app's settings, when open (app_settings.rs).
    pub app_settings: Option<AppSection>,
    /// App settings > Voice & Video, while open (voice_settings.rs).
    pub voice_view: Option<Entity<crate::voice_settings::VoiceSettings>>,
    pub settings_focus: FocusHandle,
    /// App settings > Flaq Connect: the Connect being added, and what went wrong.
    pub connect_input: Entity<gpui_kit::component::input::InputState>,
    pub connect_note: Option<String>,
    pub connect_busy: bool,
    /// The settings of the home, a Connect, when open (home_view.rs).
    pub home_settings: Option<(Entity<crate::settings::Settings>, gpui_kit::Subscription)>,
    /// What the home's guide has to say: a result, or what is missing.
    pub home_note: Option<String>,
    /// The account as the home keeps it: whether its address is confirmed.
    pub home_me: Option<flaq_core::models::User>,
    /// The guide's invite link or address to join.
    pub home_join: Entity<gpui_kit::component::input::InputState>,
    /// With no server and no account: the welcome's step (welcome.rs).
    pub welcome_step: crate::welcome::WelcomeStep,
    /// A server found from an invite, to join once a Flaq account is made.
    pub pending_join: Option<String>,
    /// Home, from the rail's mark: direct messages and friends from every server.
    pub home_open: bool,
    /// A server's menu on the rail, from a right click (rail_menu.rs).
    pub rail_menu: Option<usize>,
    /// The place on the rail under the pointer, whose name shows beside it.
    pub rail_hover: Option<gpui_kit::SharedString>,
    /// App settings > Keybinds: the action whose new key is awaited.
    pub capturing: Option<&'static str>,
    /// The tray icon, where the desktop shows one (tray.rs).
    pub tray: Option<crate::tray::Tray>,
    /// A folder's menu on the rail: which, and its name being typed.
    pub folder_menu: Option<(usize, Entity<gpui_kit::component::input::InputState>)>,
    /// The password, asked for once to take the ML-KEM key (kem_prompt.rs).
    pub kem_ask: Option<crate::kem_prompt::KemAsk>,
    /// Not now, for as long as the app is open.
    pub kem_put_off: bool,
    /// Keys on servers too old to keep an ML-KEM key, not asked about.
    pub kem_skip: Vec<crate::kem_prompt::Target>,
}

fn notice(p: &Palette, text: String) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(14.))
        .items_center()
        .justify_center()
        .text_size(px(15.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.muted)
        .child(text)
}

impl FlaqApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let vault = vault::load();
        let theme = if vault.theme.is_empty() { "system" } else { vault.theme.as_str() };
        crate::palette::set_preference(theme, window, cx);
        cx.set_global(crate::embeds_ui::LinkPreviews(!vault.link_previews_off));
        crate::prefs::set(vault.prefs.clone(), cx);
        let settings_focus = cx.focus_handle();
        let connect_input =
            cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).placeholder("connect.example.com"));
        let home_join = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder("https://connect.flaq.dev/your-group")
        });
        cx.subscribe_in(&home_join, window, |this, _, ev: &gpui_kit::component::input::InputEvent, window, cx| {
            if let gpui_kit::component::input::InputEvent::PressEnter { .. } = ev {
                this.join_from_guide(window, cx);
            }
        })
        .detach();
        let mut this = Self {
            vault,
            accounts: Vec::new(),
            active: 0,
            adding: None,
            app_settings: None,
            voice_view: None,
            settings_focus,
            connect_input,
            connect_note: None,
            connect_busy: false,
            home_settings: None,
            home_note: None,
            home_me: None,
            home_join,
            welcome_step: Default::default(),
            pending_join: None,
            home_open: false,
            rail_menu: None,
            rail_hover: None,
            folder_menu: None,
            capturing: None,
            tray: None,
            kem_ask: None,
            kem_put_off: false,
            kem_skip: Vec::new(),
        };
        for saved in this.vault.sessions.clone() {
            this.accounts.push(Account { server: saved.server.clone(), state: State::Opening });
            match restore(&saved) {
                Ok(session) => this.open(session, window, cx),
                Err(err) => this.ask_again(&saved.server, Some(err.message), window, cx),
            }
        }
        this.active = this.vault.active.as_deref().and_then(|s| this.index(s)).unwrap_or(0);
        // With nothing yet, the welcome shows (welcome.rs); with only a
        // Connect account, its guide, which asks whether it's confirmed.
        if this.accounts.is_empty() && this.vault.home.is_some() {
            this.refresh_home(window, cx);
        }
        this.keep_renewing(window, cx);
        this.check_kem(window, cx);
        this.start_tray(window, cx);
        this.open_notified(window, cx);
        this
    }

    pub fn save(&self) {
        let _ = vault::save(&self.vault);
    }

    fn index(&self, server: &str) -> Option<usize> {
        self.accounts.iter().position(|a| a.server == server)
    }

    fn sign_in_view(
        &mut self,
        server: Option<String>,
        error: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SignIn> {
        // Beside servers, or the home's own pane, it can be canceled.
        let adding = server.is_none() && (!self.accounts.is_empty() || self.vault.home.is_some());
        let signed_in_as = self.vault.home.as_ref().filter(|_| server.is_none()).map(|h| {
            tr!(
                "Signed in as {handle}. Add a server, and join it as you where it takes your account.",
                handle = h.handle
            )
        });
        let view = cx.new(|cx| {
            let mut view = SignIn::new(server, error, adding, window, cx);
            view.intro = signed_in_as;
            view
        });
        cx.subscribe_in(&view, window, |this, _, ev: &SignedIn, window, cx| this.signed_in(ev, window, cx)).detach();
        cx.subscribe_in(&view, window, |this, _, _: &Cancelled, _, cx| {
            this.adding = None;
            cx.notify();
        })
        .detach();
        view
    }

    /// The rail's plus: the sign-in form in place of the server on screen.
    pub fn start_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_settings();
        self.adding = Some(self.sign_in_view(None, None, window, cx));
        cx.notify();
    }

    fn ask_again(&mut self, server: &str, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.sign_in_view(Some(server.to_owned()), error, window, cx);
        if let Some(ix) = self.index(server) {
            self.accounts[ix].state = State::SignIn(view);
        }
        cx.notify();
    }

    pub(crate) fn signed_in(&mut self, ev: &SignedIn, window: &mut Window, cx: &mut Context<Self>) {
        if let (true, Some(home)) = (ev.3, ev.2.clone()) {
            // A Connect that is a home: no conversations there, so not on the
            // rail; with no server yet, its own pane shows (home_view.rs).
            self.keep_home(home, window, cx);
            self.adding = None;
            self.home_me = None;
            if let Some(at) = self.pending_join.take() {
                self.home_join.update(cx, |input, cx| input.set_value(at, window, cx));
            }
            self.refresh_home(window, cx);
            return cx.notify();
        }
        self.add_session(ev.0.clone(), ev.1.clone(), true, window, cx);
        if ev.1.home.is_some() {
            self.list_server(&ev.1, cx);
        }
        if let Some(home) = ev.2.clone() {
            self.keep_home(home, window, cx);
        }
    }

    /// A server signed in to goes on the rail, and on screen when `show`.
    pub(crate) fn add_session(
        &mut self,
        session: Session,
        saved: Saved,
        show: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = saved.server.clone();
        if show {
            self.vault.put(saved);
            self.adding = None;
        } else {
            self.vault.keep(saved);
        }
        self.save();
        if self.index(&server).is_none() {
            self.accounts.push(Account { server: server.clone(), state: State::Opening });
        }
        if show {
            self.active = self.index(&server).unwrap_or(0);
        }
        self.open(session, window, cx);
    }

    pub(crate) fn open(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        let server = session.client.server().to_owned();
        if let Some(ix) = self.index(&server) {
            self.accounts[ix].state = State::Opening;
        }
        let task = start(session, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| this.opened(&server, result, window, cx));
        })
        .detach();
        cx.notify();
    }

    fn opened(
        &mut self,
        server: &str,
        result: anyhow::Result<Entity<Workspace>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.index(server) else { return }; // signed out of meanwhile
        match result {
            Ok(ws) => {
                cx.observe(&ws, |_, _, cx| cx.notify()).detach();
                let gone = server.to_owned();
                cx.subscribe_in(&ws, window, move |this, _, _: &SignedOut, window, cx| this.remove(&gone, window, cx))
                    .detach();
                let home_of = server.to_owned();
                cx.subscribe(&ws, move |this, _, key: &HomeKey, _| {
                    if let Some(home) = this.vault.home.as_mut().filter(|h| h.server == home_of) {
                        home.listk = key.0.clone();
                        this.save();
                    }
                })
                .detach();
                self.pin_id(server, &ws.read(cx).server.id);
                self.accounts[ix].state = State::Ready(ws);
            }
            Err(err) if err.downcast_ref::<flaq_core::api::ApiError>().is_some_and(|e| e.is(401)) => {
                self.ask_again(server, Some(tr!("This server signed you out. Sign in again.")), window, cx);
            }
            Err(err) => self.accounts[ix].state = State::Failed(err.to_string()),
        }
        cx.notify();
    }

    /// A session saved before the app kept servers' ids learns its server's
    /// now, and is held to it from then on.
    fn pin_id(&mut self, server: &str, id: &str) {
        let unpinned = self.vault.sessions.iter_mut().find(|s| s.server == server && s.server_id.is_none());
        if let Some(saved) = unpinned.filter(|_| !id.is_empty()) {
            saved.server_id = Some(id.to_owned());
            self.save();
        }
    }

    pub(crate) fn retry(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.accounts[ix].server.clone();
        let saved = self.vault.sessions.iter().find(|s| s.server == server).cloned();
        match saved.map(|s| restore(&s)) {
            Some(Ok(session)) => self.open(session, window, cx),
            Some(Err(err)) => self.ask_again(&server, Some(err.message), window, cx),
            None => self.ask_again(&server, None, window, cx),
        }
    }

    pub fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(account) = self.accounts.get(ix) else { return };
        self.vault.active = Some(account.server.clone());
        self.leave_settings();
        self.save();
        (self.active, self.adding, self.home_open) = (ix, None, false);
        cx.notify();
    }

    /// A click on the server in the rail: the server, at its conversations,
    /// whatever was open over them.
    pub fn open_server(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select(ix, cx);
        if let Some(State::Ready(ws)) = self.accounts.get(ix).map(|a| &a.state) {
            ws.clone().update(cx, |ws, cx| ws.back_to_server(window, cx));
        }
    }

    /// From app settings: signs out the way the server's own sidebar does,
    /// or, where it never opened, just forgets it.
    pub fn sign_out_of(&mut self, server: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.index(server).map(|ix| &self.accounts[ix].state) {
            Some(State::Ready(ws)) => ws.clone().update(cx, |ws, cx| ws.sign_out(cx)),
            Some(_) => self.remove(server, window, cx),
            None => {}
        }
    }

    /// Signed out of `server`: it leaves the rail, and the next one shows.
    fn remove(&mut self, server: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.vault.remove(server);
        self.save();
        if let Some(ix) = self.index(server) {
            self.accounts.remove(ix);
        }
        self.active = self.vault.active.as_deref().and_then(|s| self.index(s)).unwrap_or(0);
        if self.accounts.is_empty() && self.vault.home.is_none() {
            self.app_settings = None;
            self.adding = Some(self.sign_in_view(Some(server.to_owned()), None, window, cx));
        }
        cx.notify();
    }

    /// What fills the window beside the rail, and whether it needs a bar of
    /// its own to move the window and hold its controls.
    fn main(&self, p: &Palette, cx: &mut Context<Self>) -> (AnyElement, bool) {
        if let Some(view) = &self.adding {
            return (view.clone().into_any_element(), true);
        }
        let Some(account) = self.accounts.get(self.active) else {
            return (self.home_pane(p, cx).unwrap_or_else(|| self.welcome(p, cx)), true);
        };
        if self.home_open {
            return (self.home_page(p, cx), true);
        }
        match &account.state {
            State::Ready(ws) => (ws.clone().into_any_element(), false),
            State::SignIn(view) => (view.clone().into_any_element(), true),
            State::Opening => (notice(p, tr!("Opening your messages…")).into_any_element(), true),
            State::Failed(err) => {
                let ix = self.active;
                let retry = ghost(p, "retry", tr!("Try again"))
                    .on_click(cx.listener(move |this, _, window, cx| this.retry(ix, window, cx)));
                (
                    notice(p, tr!("Could not open {server}: {err}", server = account.server, err = err))
                        .child(retry)
                        .into_any_element(),
                    true,
                )
            }
        }
    }
}

impl Render for FlaqApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let corner = radius(window);
        let open = self.accounts.iter().filter_map(|a| match &a.state {
            State::Ready(ws) => Some(ws.downgrade()),
            _ => None,
        });
        cx.set_global(Signed(open.collect()));
        let (main, framed) = self.main(&p, cx);
        let bar = WindowBar::new().h(px(46.)).pr(px(6.));
        let main = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(main)
            .when(framed, |d| d.child(div().absolute().top_0().left_0().right_0().child(bar)))
            .children(self.render_app_settings(window, cx))
            .children(self.home_settings.as_ref().map(|(view, _)| view.clone()));
        // The window's surface and outline, round unless the window fills
        // the screen (chrome.rs); the rail and the views round the corners
        // they touch.
        crate::assets::emoji_fallback(div())
            .relative()
            .flex()
            .size_full()
            .font_family("Inter")
            .text_color(p.ink)
            .bg(p.bg)
            .rounded(corner)
            .capture_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                if this.capture_key(ev, cx) || this.update_prompt_key(ev, cx) || this.kem_prompt_key(ev, cx) {
                    cx.stop_propagation();
                }
            }))
            .when(corner > px(0.), |d| d.border_1().border_color(p.line_strong))
            .child(self.rail(inner_radius(window), cx))
            .child(main)
            .children(self.render_rail_layer(window, cx))
            .children(self.update_prompt(&p, corner, cx))
            .children(self.kem_prompt(&p, corner, cx))
    }
}
