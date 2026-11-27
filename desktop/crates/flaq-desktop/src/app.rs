//! The window's root: signing in, opening, or the signed-in app.

use flaq_core::session::{Session, restore};
use flaq_core::vault;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, FontWeight, Window, div, px};

use crate::chrome::{WindowBar, radius};
use crate::palette::palette;
use crate::sign_in::{SignIn, SignedIn};
use crate::workspace::{SignedOut, Workspace, start};

enum Screen {
    SignIn(Entity<SignIn>),
    Opening,
    Main(Entity<Workspace>),
}

pub struct FlaqApp {
    screen: Screen,
}

impl FlaqApp {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { screen: Screen::Opening };
        match vault::load().and_then(|saved| restore(&saved).ok()) {
            Some(session) => this.open(session, window, cx),
            None => this.ask(None, None, window, cx),
        }
        this
    }

    fn ask(&mut self, server: Option<String>, error: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let _ = error;
        let view = cx.new(|cx| SignIn::new(server, window, cx));
        cx.subscribe_in(&view, window, |this, _, ev: &SignedIn, window, cx| {
            let _ = vault::save(&ev.1);
            let session = Session { client: ev.0.client.clone(), user_id: ev.0.user_id, keyring: ev.0.keyring.clone() };
            this.open(session, window, cx);
        })
        .detach();
        self.screen = Screen::SignIn(view);
        cx.notify();
    }

    fn open(&mut self, session: Session, window: &mut Window, cx: &mut Context<Self>) {
        self.screen = Screen::Opening;
        let server = session.client.server().to_owned();
        let task = start(session, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(ws) => {
                    cx.subscribe_in(&ws, window, move |this, ws, _: &SignedOut, window, cx| {
                        let server = ws.read(cx).client.server().to_owned();
                        vault::clear();
                        this.ask(Some(server), None, window, cx);
                    })
                    .detach();
                    this.screen = Screen::Main(ws);
                    cx.notify();
                }
                Err(err) => {
                    if err.to_string().contains("signed out") {
                        vault::clear();
                    }
                    this.ask(Some(server), Some(err.to_string()), window, cx);
                }
            });
        })
        .detach();
    }
}

impl Render for FlaqApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let corner = radius(window);
        let body = match &self.screen {
            Screen::SignIn(view) => view.clone().into_any_element(),
            Screen::Main(view) => view.clone().into_any_element(),
            Screen::Opening => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.muted)
                .child("Opening your messages…")
                .into_any_element(),
        };
        // Before the workspace there is no top bar to hold the window
        // controls, so a bare one lies over the top of the screen.
        let framed = !matches!(self.screen, Screen::Main(_));
        let bar = WindowBar::new().h(px(46.)).pr(px(6.));
        // The window's surface and outline, round unless the window fills
        // the screen (chrome.rs); the views round the corners they touch.
        div()
            .relative()
            .size_full()
            .font_family("Inter")
            .text_color(p.ink)
            .bg(p.bg)
            .rounded(corner)
            .when(corner > px(0.), |d| d.border_1().border_color(p.line_strong))
            .child(body)
            .when(framed, |d| d.child(div().absolute().top_0().left_0().right_0().child(bar)))
    }
}
