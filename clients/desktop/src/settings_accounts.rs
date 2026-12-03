//! An admin's forms for other people's accounts, on the card over Settings
//! (settings_modal.rs): a new account on the server, and a new password for
//! someone who asked. The password becomes the sign-in secret here, as the
//! person's own app would make it (flaq_core::admin), so the server never
//! sees it.

use flaq_core::admin;
use flaq_core::session::password_problem;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, Window, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_modal::{Modal, buttons, frame};
use crate::ui::field;
use crate::zoom::px;

pub struct AccountForm {
    email: Entity<InputState>,
    name: Entity<InputState>,
    password: Entity<InputState>,
    again: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

pub struct PasswordForm {
    user_id: i64,
    email: String,
    name: String,
    password: Entity<InputState>,
    again: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

fn input(masked: bool, window: &mut Window, cx: &mut Context<Settings>) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).masked(masked))
}

fn value(input: &Entity<InputState>, cx: &Context<Settings>) -> String {
    input.read(cx).value().to_string()
}

fn problem(p: &Palette, error: &Option<String>) -> Option<Div> {
    error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e))
}

impl Settings {
    pub fn open_new_account(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = AccountForm {
            email: input(false, window, cx),
            name: input(false, window, cx),
            password: input(true, window, cx),
            again: input(true, window, cx),
            busy: false,
            error: None,
        };
        form.email.update(cx, |i, cx| i.focus(window, cx));
        self.modal = Some(Modal::NewAccount(form));
        cx.notify();
    }

    pub fn open_password(&mut self, person: &admin::Person, window: &mut Window, cx: &mut Context<Self>) {
        let form = PasswordForm {
            user_id: person.user.id,
            email: person.email.clone(),
            name: person.user.display_name.clone(),
            password: input(true, window, cx),
            again: input(true, window, cx),
            busy: false,
            error: None,
        };
        form.password.update(cx, |i, cx| i.focus(window, cx));
        self.modal = Some(Modal::Password(form));
        cx.notify();
    }

    pub fn account_card(&self, p: &Palette, f: &AccountForm, cx: &mut Context<Self>) -> Div {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(p, tr!("Email address"), &f.email))
            .child(field(p, tr!("Display name"), &f.name))
            .child(field(p, tr!("Password"), &f.password))
            .child(field(p, tr!("Password again"), &f.again))
            .child(crate::settings_frame::hint(
                p,
                tr!("Give them the address and password to sign in with. They can change the password in Account settings."),
            ))
            .children(problem(p, &f.error));
        let label = if f.busy { tr!("Creating…") } else { tr!("Create account") };
        frame(p, tr!("Create an account"), body, buttons(p, label, false, f.busy, cx))
    }

    pub fn password_card(&self, p: &Palette, f: &PasswordForm, cx: &mut Context<Self>) -> Div {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(crate::settings_frame::hint(
                p,
                tr!(
                    "{name} signs in with {email} and this password. Their apps are signed out now. \
                     Conversations they were in open again once another member's app shares the keys.",
                    name = f.name.clone(),
                    email = f.email.clone()
                ),
            ))
            .child(field(p, tr!("New password"), &f.password))
            .child(field(p, tr!("New password again"), &f.again))
            .children(problem(p, &f.error));
        let label = if f.busy { tr!("Changing…") } else { tr!("Change password") };
        frame(p, tr!("Change {name}'s password", name = f.name.clone()), body, buttons(p, label, false, f.busy, cx))
    }

    pub fn send_account(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::NewAccount(f)) = &mut self.modal else { return };
        let (email, name) = (value(&f.email, cx).trim().to_owned(), value(&f.name, cx).trim().to_owned());
        let (password, again) = (value(&f.password, cx), value(&f.again, cx));
        f.error = if email.is_empty() {
            Some(tr!("Enter their email address."))
        } else {
            password_problem(&password, &again)
        };
        if f.busy || f.error.is_some() {
            return cx.notify();
        }
        f.busy = true;
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let made = io(async move { admin::create_account(&client, &email, &name, &password).await }).await;
            let _ = this.update(cx, |this, cx| {
                match made {
                    Ok(user) => {
                        this.modal = None;
                        this.notice = Some(tr!("{name} can sign in now.", name = user.display_name.clone()));
                        this.people.push(user);
                        this.load_accounts(cx);
                    }
                    Err(err) => {
                        if let Some(Modal::NewAccount(f)) = &mut this.modal {
                            (f.busy, f.error) = (false, Some(err.message));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn send_password(&mut self, cx: &mut Context<Self>) {
        let Some(Modal::Password(f)) = &mut self.modal else { return };
        let (password, again) = (value(&f.password, cx), value(&f.again, cx));
        f.error = password_problem(&password, &again);
        if f.busy || f.error.is_some() {
            return cx.notify();
        }
        f.busy = true;
        cx.notify();
        let (client, user_id, email, name) = (self.client.clone(), f.user_id, f.email.clone(), f.name.clone());
        cx.spawn(async move |this, cx| {
            let done = io(async move { admin::set_password(&client, user_id, &email, &password).await }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => {
                        this.modal = None;
                        this.notice = Some(tr!("{name}'s password is changed.", name = name));
                    }
                    Err(err) => {
                        if let Some(Modal::Password(f)) = &mut this.modal {
                            (f.busy, f.error) = (false, Some(err.message));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
