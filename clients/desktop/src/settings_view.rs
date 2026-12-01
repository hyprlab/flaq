//! How a server's settings are drawn, in the frame of settings_frame.rs,
//! over that server's part of the window.

use flaq_core::models::Device;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Stateful, Window, div, px};

use crate::dialog::keep_focus;
use crate::palette::{Palette, palette};
use crate::servers::host;
use crate::settings::{ACCOUNT, HOME_ACCOUNT, Section, Settings};
use crate::settings_frame::{Pane, card, hint, nav_row, rail};
use crate::time;
use crate::ui::{avatar, clickable, field, ghost, icon, label, primary_button, unbuilt};

impl Settings {
    fn nav(&self, p: &Palette, section: Section, cx: &mut Context<Self>) -> Stateful<Div> {
        let (text, icon_name, built) = section.about();
        let row = nav_row(p, text, icon_name, self.section == section);
        if built {
            clickable(row, p.hover).on_click(cx.listener(move |this, _, _, cx| this.show(section, cx)))
        } else {
            unbuilt(row)
        }
    }

    fn rail(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if self.home_handle.is_some() {
            return rail(p, self.server_label.clone(), Some(host(self.client.server()).to_owned()))
                .children(HOME_ACCOUNT.map(|s| self.nav(p, s, cx)));
        }
        rail(p, self.server_label.clone(), Some(host(self.client.server()).to_owned()))
            .child(div().px(px(10.)).pb(px(4.)).child(label(p, tr!("Your account"))))
            .children(ACCOUNT.map(|s| self.nav(p, s, cx)))
            .child(div().px(px(10.)).pt(px(16.)).pb(px(4.)).child(label(p, tr!("This server"))))
            .when(self.me.is_admin, |d| d.child(self.nav(p, Section::Overview, cx)))
            .when(self.can_roles, |d| d.child(self.nav(p, Section::Roles, cx)))
            .child(self.nav(p, Section::Emoji, cx))
            .child(self.nav(p, Section::Stickers, cx))
    }

    fn profile(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let saving = if self.busy { tr!("Saving…") } else { tr!("Save changes") };
        let mut me = self.me.clone();
        me.avatar_url =
            me.avatar_url.map(|u| if u.starts_with('/') { format!("{}{u}", self.client.server()) } else { u });
        let has_picture = me.avatar_url.is_some();
        let picture = div().flex().items_center().gap(px(16.)).child(avatar(Some(&me), me.id, 72., cx)).child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    ghost(p, "avatar-change", tr!("Change picture"))
                        .on_click(cx.listener(|this, _, _, cx| this.choose_avatar(cx))),
                )
                .when(has_picture, |d| {
                    d.child(
                        ghost(p, "avatar-remove", tr!("Remove"))
                            .on_click(cx.listener(|this, _, _, cx| this.put_avatar(None, cx))),
                    )
                }),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(460.))
            .child(picture)
            .child(field(p, tr!("Full name"), &self.name))
            .child(field(p, tr!("Username"), &self.handle))
            .child(field(p, tr!("Title"), &self.title))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(label(p, if self.me.home.is_some() { tr!("Account") } else { tr!("Email") }))
                    .child(div().text_size(px(15.)).child(self.sign_in_name()))
                    .child(hint(p, self.sign_in_hint())),
            )
            .child(
                div().flex().child(
                    primary_button(p, "profile-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save_profile(cx))),
                ),
            )
    }

    /// The email address, or for an account from another home its handle.
    fn sign_in_name(&self) -> String {
        match (&self.me.home, &self.me.home_name) {
            (Some(home), Some(name)) => format!("@{name}@{home}"),
            _ => self.me.email.clone().unwrap_or_default(),
        }
    }

    fn sign_in_hint(&self) -> String {
        match &self.me.home {
            Some(home) => tr!("Your account lives at {home}, where you sign in.", home = home),
            None => tr!("You sign in with it. It cannot be changed here."),
        }
    }

    /// At a Connect: who the account is, above its password.
    fn home_heading(&self, p: &Palette) -> Option<Div> {
        let handle = self.home_handle.clone()?;
        let email = self.me.email.clone().unwrap_or_default();
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .pb(px(8.))
                .child(div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(handle))
                .child(hint(
                    p,
                    tr!(
                        "You sign in with {email}. Servers that take accounts from here let you join as this handle.",
                        email = email
                    ),
                )),
        )
    }

    fn account(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if let Some(home) = &self.me.home {
            let said = tr!("Your password is kept at your home, {home}. Change it there.", home = home);
            return div().max_w(px(460.)).child(hint(p, said));
        }
        let saving = if self.busy { tr!("Changing…") } else { tr!("Change password") };
        let [current, new, again] = &self.passwords;
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(460.))
            .children(self.home_heading(p))
            .child(hint(
                p,
                tr!("Your password unlocks your messages on every device, and never leaves this computer. \
                     Changing it signs your other apps out; they sign in again with the new one."),
            ))
            .child(field(p, tr!("Current password"), current))
            .child(field(p, tr!("New password"), new))
            .child(field(p, tr!("New password again"), again))
            .children(self.notice.clone().map(|n| div().text_size(px(13.5)).text_color(p.accent).child(n)))
            .child(
                div().flex().child(
                    primary_button(p, "password-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, window, cx| this.change_password(window, cx))),
                ),
            )
    }

    fn notifications(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        const LEVELS: [(&str, &str, &str); 3] = [
            ("all", tr_noop!("All new messages"), tr_noop!("Every message in your conversations, as it arrives.")),
            (
                "mentions",
                tr_noop!("Mentions and direct messages"),
                tr_noop!("When someone names you, calls on everyone, or writes to you directly."),
            ),
            ("none", tr_noop!("Nothing"), tr_noop!("No notifications from this server.")),
        ];
        let now = self.me.notify.as_deref().unwrap_or("all");
        let rows = LEVELS.map(|(value, name, about)| {
            let on = now == value;
            clickable(div().id(value), p.hover)
                .flex()
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(if on { p.accent } else { p.line })
                .when(on, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, _, cx| this.set_notify(value, cx)))
                .child(
                    div()
                        .mt(px(3.))
                        .size(px(16.))
                        .flex_none()
                        .rounded_full()
                        .border_1()
                        .border_color(if on { p.accent } else { p.line_strong })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(div().size(px(8.)).rounded_full().bg(p.accent))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(tr_dyn!(name)))
                        .child(hint(p, tr_dyn!(about))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_w(px(520.))
            .child(hint(p, tr!("On this server, notify me about:")))
            .children(rows)
            .child(hint(
                p,
                tr!(
                    "A conversation's own setting, where one is set, wins over this. Pausing notifications from the menu under your name stops them all for a while."
                ),
            ))
    }

    /// `can_sign_out`: the server marks this app's own row, so it can be left out.
    fn device(&self, p: &Palette, d: &Device, can_sign_out: bool, cx: &mut Context<Self>) -> Div {
        let when = match d.last_used_at.as_deref().and_then(time::parse) {
            Some(t) => tr!("Last used {when}", when = time::ago(&t)),
            None => match time::parse(&d.created_at) {
                Some(t) => tr!("Signed in {day}", day = time::day(t.date_naive())),
                None => String::new(),
            },
        };
        let id = d.id;
        let name = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(14.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(d.name.clone())
            .when(d.current, |n| n.child(div().text_size(px(12.)).text_color(p.accent).child(tr!("This app"))));
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(12.))
            .border_b_1()
            .border_color(p.line)
            .child(icon("devices", 20., p.muted))
            .child(div().flex().flex_col().flex_1().min_w_0().gap(px(2.)).child(name).child(hint(p, when)))
            .when(can_sign_out && !d.current, |row| {
                row.child(
                    ghost(p, ("sign-out-device", id as u64), tr!("Sign out"))
                        .on_click(cx.listener(move |this, _, _, cx| this.sign_out_device(id, cx))),
                )
            })
    }

    fn devices(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        // A server older than 1.1 doesn't say which row is this app, and
        // signing this app out from here would end the session mid-use.
        let marked = self.devices.as_ref().is_some_and(|list| list.iter().any(|d| d.current));
        let body = match &self.devices {
            None => div().child(hint(p, tr!("Loading…"))),
            Some(list) => div().flex().flex_col().children(list.iter().map(|d| self.device(p, d, marked, cx))),
        };
        let note = match (&self.devices, marked) {
            (Some(_), false) => Some(hint(
                p,
                tr!(
                    "Your server is too old to say which of these is this app. Ask its admin to update it to sign them out here."
                ),
            )),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(hint(p, tr!("The apps signed in to your account. Signing one out removes its keys from it.")))
            .children(note)
            .child(body)
    }

    fn pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        match self.section {
            Section::Devices => self.devices(p, cx),
            Section::Account => self.account(p, cx),
            Section::Notifications => self.notifications(p, cx),
            Section::Emoji => self.pictures_pane(p, crate::settings_pictures::Kind::Emoji, cx),
            Section::Stickers => self.pictures_pane(p, crate::settings_pictures::Kind::Sticker, cx),
            Section::Overview => self.server_pane(p, cx),
            Section::Roles => self.roles_pane(p, cx),
            Section::Profile => self.profile(p, cx),
        }
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |this, cx| this.close(cx));
        };
        let (rail, body) = (self.rail(&p, cx), self.pane(&p, cx));
        let pane = Pane { title: tr_dyn!(self.section.about().0), error: self.error.clone(), body };
        card(&p, "settings", rail, pane, &self.focus, close)
    }
}
