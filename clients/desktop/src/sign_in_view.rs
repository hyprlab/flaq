//! The sign-in card (sign_in.rs): the address, then the server's face and
//! name with Create account and Sign in, or Sign in alone where the server
//! takes no one new.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, SharedString, Stateful, Window, div};

use crate::palette::{Palette, palette};
use crate::servers::{face, host, label, whereabouts};
use crate::sign_in::{Cancelled, Found, Mode, Purpose, SignIn, WantsFlaqAccount};
use crate::ui::{field, ghost, mark, primary_button};
use crate::zoom::px;

const CLOSED: &str =
    tr_noop!("This server is not taking new accounts. If you do not have one, ask its admin to add you.");
const CONNECT_CLOSED: &str = tr_noop!("This Flaq Connect is not taking new accounts right now.");

fn title(p: &Palette, text: String) -> Div {
    div()
        .flex()
        .justify_center()
        .text_center()
        .text_size(px(24.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(p.ink)
        .child(text)
}

fn subtitle(p: &Palette, text: impl Into<SharedString>) -> Div {
    // A block the card's width, not a flex row, so a long line wraps.
    div().w_full().text_center().text_size(px(14.5)).text_color(p.muted).child(text.into())
}

impl SignIn {
    /// `text` is marked with tr_noop!, and is the tab's id as it is.
    fn tab(&self, p: &Palette, mode: Mode, text: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let on = self.mode == mode;
        div()
            .id(text)
            .flex_1()
            .flex()
            .justify_center()
            .py(px(8.))
            .rounded(px(9.))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .text_color(if on { p.ink } else { p.muted })
            .when(on, |d| d.bg(p.surface).shadow_sm())
            .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
            .child(tr_dyn!(text))
    }

    fn tabs(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .gap(px(4.))
            .p(px(4.))
            .rounded(px(12.))
            .bg(p.hover)
            .child(self.tab(p, Mode::SignUp, tr_noop!("Create account"), cx))
            .child(self.tab(p, Mode::SignIn, tr_noop!("Sign in"), cx))
    }

    /// The address step's heading and the line under it.
    fn address_words(&self) -> (String, String) {
        match self.purpose {
            Purpose::Invite => (
                tr!("Join a server"),
                tr!("Paste the invite link you were sent, or type the server's address, such as chat.example.com."),
            ),
            Purpose::Account if flaq_core::reach::CONNECT => (
                tr!("Sign in"),
                tr!("Type your handle, such as @you@flaq.dev, or the address of the server your account is on."),
            ),
            Purpose::Account => (
                tr!("Sign in"),
                tr!(
                    "Type the address of the server your account is on, such as chat.example.com, or your handle there."
                ),
            ),
            Purpose::FlaqAccount => (tr!("Create a Flaq account"), tr!("Flaq Connect could not be reached.")),
            Purpose::Add if self.moving.is_some() && flaq_core::reach::CONNECT => (
                "Flaq".into(),
                tr!("Your new home's address: a Flaq server that takes new accounts, or a Flaq Connect."),
            ),
            Purpose::Add if self.moving.is_some() => {
                ("Flaq".into(), tr!("Your new home's address: a Flaq server that takes new accounts."))
            }
            Purpose::Add if self.adding => ("Flaq".into(), tr!("Add a server by its address or invite link.")),
            Purpose::Add => ("Flaq".into(), tr!("Enter your server's address or invite link.")),
        }
    }

    fn address_step(&self, p: &Palette, card: Div) -> Div {
        let (heading, intro) = self.address_words();
        let signed_in_as = self.intro.clone().map(|i| div().text_size(px(13.5)).text_color(p.muted).child(i));
        let what = match self.purpose {
            Purpose::Invite => tr!("Invite link or address"),
            Purpose::Account => tr!("Handle or server address"),
            _ => tr!("Server"),
        };
        card.child(div().flex().justify_center().child(mark(44.)))
            .child(title(p, heading))
            .child(subtitle(p, intro))
            .child(field(p, what, &self.server))
            .children(signed_in_as)
    }

    fn account_step(&self, p: &Palette, found: &Found, card: Div, cx: &mut Context<Self>) -> Div {
        let name = label(&found.info, &found.origin);
        let open = found.info.takes_accounts();
        let card = card
            .child(div().flex().justify_center().child(self.face_of(&name, found)))
            .child(title(p, name))
            .child(subtitle(p, self.whereabouts(found)));
        if self.joining_only() {
            return card.children(self.join_choice(p, cx));
        }
        let card = card.when(open && self.moving.is_none(), |c| c.child(self.tabs(p, cx)));
        let card = match self.mode {
            Mode::SignUp => card
                .child(field(p, tr!("Full name"), &self.name))
                .child(self.handle_field(p, found, cx))
                .child(field(p, tr!("Email"), &self.email))
                .child(field(p, tr!("Password"), &self.password))
                .child(field(p, tr!("Password again"), &self.again)),
            Mode::SignIn => {
                card.child(field(p, tr!("Email"), &self.email)).child(field(p, tr!("Password"), &self.password))
            }
        };
        let forgot = (found.info.resets_by_email() && self.mode == Mode::SignIn).then(|| {
            ghost(p, "forgot", tr!("Forgot your password?")).on_click(cx.listener(|this, _, _, cx| this.forgot(cx)))
        });
        let closed = if found.info.is_home_only() { CONNECT_CLOSED } else { CLOSED };
        card.when(!open && !found.info.registration.is_empty(), |c| {
            c.child(div().text_size(px(13.5)).text_color(p.muted).child(tr_dyn!(closed)))
        })
        .children(forgot.map(|f| div().flex().child(f)))
    }

    /// With a home this server takes accounts from: join as that account,
    /// no password needed, or use an account on the server instead.
    fn join_choice(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let home = self.joinable()?;
        let label = if self.busy { tr!("Joining…") } else { tr!("Join as {handle}", handle = home.handle) };
        let button = primary_button(p, "join-as-home", label, self.busy)
            .on_click(cx.listener(|this, _, _, cx| this.join_as_home(cx)));
        let other = ghost(p, "own-account", tr!("Use an account on this server"))
            .on_click(cx.listener(|this, _, _, cx| this.use_own_account(cx)));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(subtitle(p, tr!("This server takes accounts from {home}.", home = home.domain)))
                .child(button)
                .child(div().flex().justify_center().child(other)),
        )
    }

    /// The server's icon, or Flaq's mark for a Connect, which has none.
    fn face_of(&self, name: &str, found: &Found) -> gpui_kit::AnyElement {
        if found.info.is_home_only() && found.icon.is_none() {
            return mark(56.).into_any_element();
        }
        face(name, &found.origin, found.icon.clone(), 56., 16.).into_any_element()
    }

    /// At a server that takes Flaq accounts, for someone with none yet.
    fn flaq_account_offer(&self, p: &Palette, found: &Found, cx: &mut Context<Self>) -> Option<Div> {
        if !self.offers_flaq_account() {
            return None;
        }
        let origin = found.origin.clone();
        let make = ghost(p, "flaq-account-instead", tr!("Create a Flaq account instead"))
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(WantsFlaqAccount(origin.clone()))));
        let why = tr!(
            "This server also takes Flaq accounts. One works here and on every other server that takes them, with one password."
        );
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(4.))
                .border_t_1()
                .border_color(p.line)
                .child(div().pt(px(8.)).text_size(px(13.5)).text_color(p.muted).child(why))
                .child(div().flex().child(make)),
        )
    }

    /// The username, with the handle it makes below it.
    fn handle_field(&self, p: &Palette, found: &Found, cx: &Context<Self>) -> Div {
        let preview = div().text_size(px(13.)).text_color(p.muted).child(self.handle_preview(found, cx));
        div().flex().flex_col().gap(px(6.)).child(field(p, tr!("Username"), &self.handle)).child(preview)
    }

    /// The handle the account will have, as the username is typed.
    fn handle_preview(&self, found: &Found, cx: &Context<Self>) -> String {
        let typed = self.handle.read(cx).value().trim().trim_start_matches('@').to_lowercase();
        let name = if typed.is_empty() { tr!("name") } else { typed };
        let domain = found.info.home.as_ref().map(|h| h.domain.clone());
        let domain = domain.unwrap_or_else(|| host(&found.origin).to_owned());
        tr!("Your handle: @{name}@{domain}", name = name, domain = domain)
    }

    /// Where the card is: a server's address, or for a Connect that is a
    /// home, what signing in there is for.
    fn whereabouts(&self, found: &Found) -> String {
        if found.info.is_home_only() {
            let host = whereabouts(&found.origin);
            return tr!("Your Flaq account at {host}: sign in once, and join servers with it.", host = host);
        }
        if found.info.invite.is_some() {
            return tr!("You're invited to join, at {host}.", host = whereabouts(&found.origin));
        }
        whereabouts(&found.origin)
    }

    fn button_label(&self) -> String {
        match (self.found.is_some(), self.mode, self.busy) {
            (false, _, false) => tr!("Continue"),
            (false, _, true) => tr!("Finding the server…"),
            (true, Mode::SignIn, false) => tr!("Sign in"),
            (true, Mode::SignIn, true) => tr!("Signing in…"),
            (true, Mode::SignUp, false) => tr!("Create account"),
            (true, Mode::SignUp, true) => tr!("Creating your account…"),
        }
    }
}

impl Render for SignIn {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let button = primary_button(&p, "sign-in", self.button_label(), self.busy)
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
        let error = self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e));
        let notice = self.notice.clone().map(|n| div().text_size(px(13.5)).text_color(p.muted).child(n));
        let card = div()
            .w(px(400.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .p(px(40.))
            .rounded(px(22.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line);
        let card = match &self.found {
            Some(found) => self.account_step(&p, found, card, cx),
            None => self.address_step(&p, card),
        };
        // Making a Flaq account is at Flaq's own Connect, not another server.
        let back = (self.found.is_some() && self.purpose != Purpose::FlaqAccount).then(|| {
            ghost(&p, "change-server", tr!("Use another server"))
                .on_click(cx.listener(|this, _, _, cx| this.change_server(cx)))
        });
        // From the welcome, going back is to its choices; anywhere else, Cancel.
        let leave = if self.purpose == Purpose::Add { tr!("Cancel") } else { tr!("Back") };
        let cancel =
            self.adding.then(|| ghost(&p, "cancel-add", leave).on_click(cx.listener(|_, _, _, cx| cx.emit(Cancelled))));
        let offer = self.found.as_ref().and_then(|found| self.flaq_account_offer(&p, found, cx));
        let card = card
            .children(notice)
            .children(error)
            .when(!self.joining_only() || self.found.is_none(), |c| c.child(button))
            .children(offer)
            .child(div().flex().justify_center().gap(px(8.)).children(back).children(cancel));
        // Taller than the window, the card scrolls, clear of the window's bar.
        let fits = div().min_h_full().flex().items_center().justify_center().py(px(56.)).child(card);
        div().id("sign-in").size_full().overflow_y_scroll().child(fits)
    }
}
