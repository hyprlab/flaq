//! The first thing a new app shows, with no server and no account yet: what
//! Flaq is and three ways to start, an invite link, an account there is
//! already, or a new Flaq account, which is first explained. Each leads to
//! the sign-in card (sign_in.rs) set for it; Back returns here. Below them,
//! a link to flaq.dev's guide to running a server of your own.

use flaq_core::reach::DEFAULT_CONNECT;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, FontWeight, HighlightStyle, InteractiveText, SharedString, Stateful, StyledText, Window,
    div,
};

use crate::app::FlaqApp;
use crate::palette::Palette;
use crate::sign_in::{Cancelled, Purpose, SignIn, SignedIn, WantsFlaqAccount};
use crate::ui::{clickable, ghost, icon, mark, primary_button};
use crate::zoom::px;

const SELF_HOSTING: &str = "https://flaq.dev/docs/install-the-server";
const ENCRYPTION: &str = "https://flaq.dev/docs/how-encryption-works";

/// Where the welcome is.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum WelcomeStep {
    #[default]
    Start,
    /// What a Flaq account is, before making one.
    AboutAccounts,
}

fn heading(p: &Palette, text: String) -> Div {
    div().w_full().text_center().text_size(px(26.)).font_weight(FontWeight::EXTRA_BOLD).text_color(p.ink).child(text)
}

fn lede(p: &Palette, text: impl IntoElement) -> Div {
    div().w_full().text_center().text_size(px(15.)).text_color(p.muted).child(text)
}

fn card(p: &Palette) -> Div {
    div()
        .w(px(480.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(40.))
        .rounded(px(22.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
}

/// One way to start: an icon, what it is, and who it is for if that needs saying.
fn choice(p: &Palette, id: &'static str, icon_name: &str, name: String, about: Option<String>) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .flex()
        .items_center()
        .gap(px(14.))
        .p(px(16.))
        .rounded(px(14.))
        .border_1()
        .border_color(p.line)
        .child(
            div()
                .flex_none()
                .size(px(40.))
                .rounded(px(12.))
                .bg(p.selected)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, 20., p.accent)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(name))
                .children(about.map(|about| div().text_size(px(13.5)).text_color(p.muted).child(about))),
        )
        .child(icon("chevron-right", 16., p.muted))
}

/// A point about Flaq accounts: a short heading and its sentence or two.
fn point(p: &Palette, name: String, text: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(name))
        .child(div().text_size(px(14.)).text_color(p.muted).child(text))
}

/// What to do first, and that messages are sealed, with a link to how.
fn start_lede(p: &Palette) -> Div {
    let text = format!("{} ", tr!("Messages are end-to-end encrypted."));
    let more = text.len()..text.len() + tr!("Learn more").len();
    let link = HighlightStyle { color: Some(p.accent), font_weight: Some(FontWeight::MEDIUM), ..Default::default() };
    let styled = StyledText::new(text + &tr!("Learn more")).with_highlights([(more.clone(), link)]);
    let text = InteractiveText::new("welcome-encryption", styled)
        .on_click(vec![more], |_, window, cx| crate::links::open(ENCRYPTION, window, cx));
    lede(p, div().flex().flex_col().child(tr!("Join a server to get started.")).child(text))
}

/// The guide to running a Messaging Server of your own, on flaq.dev.
fn self_host(p: &Palette) -> Stateful<Div> {
    div()
        .id("welcome-self-host")
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.accent)
        .cursor_pointer()
        .hover(|s| s.underline())
        .on_click(|_, window, cx| crate::links::open(SELF_HOSTING, window, cx))
        .child(tr!("Self-host a server"))
}

fn scrolls(card: Div) -> AnyElement {
    let fits = div().min_h_full().flex().items_center().justify_center().py(px(56.)).child(card);
    div().id("welcome").size_full().overflow_y_scroll().child(fits).into_any_element()
}

impl FlaqApp {
    /// The welcome, at its current step.
    pub(crate) fn welcome(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        match self.welcome_step {
            WelcomeStep::Start => self.welcome_start(p, cx),
            WelcomeStep::AboutAccounts => self.about_accounts(p, cx),
        }
    }

    fn welcome_start(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let invited = choice(p, "welcome-invite", "link", tr!("I have an invite link"), None)
            .on_click(cx.listener(|this, _, window, cx| this.begin(Purpose::Invite, None, window, cx)));
        let create = choice(
            p,
            "welcome-create",
            "account",
            tr!("Create a Flaq account"),
            Some(tr!("One account for every server that takes Flaq accounts.")),
        )
        .on_click(cx.listener(|this, _, _, cx| this.welcome_to(WelcomeStep::AboutAccounts, cx)));
        let existing = choice(p, "welcome-sign-in", "key", tr!("Sign into a server"), None)
            .on_click(cx.listener(|this, _, window, cx| this.begin(Purpose::Account, None, window, cx)));
        scrolls(
            card(p)
                .child(div().flex().justify_center().child(mark(56.)))
                .child(heading(p, tr!("Welcome to Flaq")))
                .child(start_lede(p))
                .child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(invited)
                        // Flaq accounts live at Flaq Connect, paused for now.
                        .when(flaq_core::reach::CONNECT, |d| d.child(create))
                        .child(existing),
                )
                .child(div().flex().justify_center().child(self_host(p))),
        )
    }

    fn about_accounts(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let make = primary_button(p, "welcome-make-account", tr!("Create my Flaq account"), false).on_click(
            cx.listener(|this, _, window, cx| this.begin(Purpose::FlaqAccount, Some(DEFAULT_CONNECT), window, cx)),
        );
        let back = ghost(p, "welcome-back", tr!("Back")).on_click(cx.listener(|this, _, _, cx| {
            this.pending_join = None;
            this.welcome_to(WelcomeStep::Start, cx)
        }));
        let for_server = self.pending_join.as_ref().map(|at| {
            let host = crate::servers::host(at).to_owned();
            point(
                p,
                tr!("Then {server}", server = host),
                tr!("Once your account is made and your email confirmed, Flaq joins {server} with it.", server = host),
            )
        });
        scrolls(
            card(p)
                .child(heading(p, tr!("A Flaq account")))
                .child(lede(p, tr!("Sign in once, and join servers without making an account on each.")))
                .child(
                    div()
                        .pt(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(point(
                            p,
                            tr!("One account, many servers"),
                            tr!("A server that takes Flaq accounts lets you in as your handle, such as @you@flaq.dev, with no new password."),
                        ))
                        .child(point(
                            p,
                            tr!("Kept at Flaq Connect"),
                            tr!("It lives at {connect}, run by the makers of Flaq. It keeps your email address, a check of your password and your keys, locked so only your password opens them. Never your messages: those stay on the servers you join.", connect = DEFAULT_CONNECT),
                        ))
                        .child(point(
                            p,
                            tr!("When you don't need one"),
                            tr!("If your group's server lets you make an account there, an account on that server is enough. You can make a Flaq account later."),
                        ))
                        .children(for_server),
                )
                .child(div().pt(px(8.)).flex().flex_col().gap(px(10.)).child(make).child(div().flex().justify_center().child(back))),
        )
    }

    fn welcome_to(&mut self, step: WelcomeStep, cx: &mut Context<Self>) {
        self.welcome_step = step;
        cx.notify();
    }

    /// The sign-in card, set for one of the welcome's ways to start.
    pub(crate) fn begin(
        &mut self,
        purpose: Purpose,
        server: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = cx.new(|cx| {
            let mut view = SignIn::new(None, None, true, window, cx);
            view.purpose = purpose;
            if let Some(server) = server {
                view.server.update(cx, |input, cx| input.set_value(SharedString::from(server.to_owned()), window, cx));
                view.submit(window, cx);
            }
            view
        });
        cx.subscribe_in(&view, window, |this, _, ev: &SignedIn, window, cx| this.signed_in(ev, window, cx)).detach();
        cx.subscribe_in(&view, window, |this, _, _: &Cancelled, _, cx| {
            this.adding = None;
            cx.notify();
        })
        .detach();
        cx.subscribe_in(&view, window, |this, _, ev: &WantsFlaqAccount, _, cx| {
            (this.pending_join, this.adding, this.welcome_step) =
                (Some(ev.0.clone()), None, WelcomeStep::AboutAccounts);
            cx.notify();
        })
        .detach();
        self.adding = Some(view);
        cx.notify();
    }
}
