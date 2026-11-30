//! The sign-in card (sign_in.rs): the address, then the server's face and
//! name with Create account and Sign in, or Sign in alone where the server
//! takes no one new.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, SharedString, Stateful, Window, div, px};

use crate::palette::{Palette, palette};
use crate::servers::{face, host, label, whereabouts};
use crate::sign_in::{Cancelled, Found, Mode, SignIn};
use crate::ui::{field, ghost, mark, primary_button};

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

    fn address_step(&self, p: &Palette, card: Div) -> Div {
        let intro = if self.moving.is_some() {
            tr!("Your new home's address: a Flaq server that takes new accounts, or a Flaq Connect.")
        } else if self.adding {
            tr!("Add a server by its address or invite link.")
        } else {
            tr!("Enter your server's address or invite link.")
        };
        let signed_in_as = self.intro.clone().map(|i| div().text_size(px(13.5)).text_color(p.muted).child(i));
        card.child(div().flex().justify_center().child(mark(44.)))
            .child(title(p, "Flaq".into()))
            .child(subtitle(p, intro))
            .child(field(p, tr!("Server"), &self.server))
            .children(signed_in_as)
    }

    fn account_step(&self, p: &Palette, found: &Found, card: Div, cx: &mut Context<Self>) -> Div {
        let name = label(&found.info, &found.origin);
        let open = found.info.takes_accounts();
        let card = card
            .child(div().flex().justify_center().child(face(&name, &found.origin, found.icon.clone(), 56., 16.)))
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
        let back = self.found.is_some().then(|| {
            ghost(&p, "change-server", tr!("Use another server"))
                .on_click(cx.listener(|this, _, _, cx| this.change_server(cx)))
        });
        let cancel = self
            .adding
            .then(|| ghost(&p, "cancel-add", tr!("Cancel")).on_click(cx.listener(|_, _, _, cx| cx.emit(Cancelled))));
        let card = card
            .children(notice)
            .children(error)
            .when(!self.joining_only() || self.found.is_none(), |c| c.child(button))
            .child(div().flex().justify_center().gap(px(8.)).children(back).children(cancel));
        // Taller than the window, the card scrolls, clear of the window's bar.
        let fits = div().min_h_full().flex().items_center().justify_center().py(px(56.)).child(card);
        div().id("sign-in").size_full().overflow_y_scroll().child(fits)
    }
}
