//! Server settings' Server admin group, for the server's admins: what the
//! admin console in the browser does, here (flaq_core::admin). Overview's
//! numbers and facts, Sign-up and limits, Email and Security are here; the
//! accounts are settings_admin_people.rs. Turning Turnstile on needs
//! Cloudflare's widget in a web page, so that one opens the console.

use flaq_core::admin::{self, Person};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{ClipboardItem, Context, Div, Entity, FontWeight, SharedString, Window, div};
use serde_json::{Value, json};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{chip, field, ghost, label, primary_button, switch, text_box};
use crate::zoom::px;

/// What the group holds once loaded, and its fields.
#[derive(Default)]
pub struct State {
    pub state: Option<admin::State>,
    pub people: Option<Vec<Person>>,
    pub fields: Option<Fields>,
    pub mail_security: String,
    pub policy: String,
}

pub struct Fields {
    pub search: Entity<InputState>,
    pub upload: Entity<InputState>,
    pub worker: Entity<InputState>,
    pub gif_key: Entity<InputState>,
    /// Host, port, user name, password and sender.
    pub mail: [Entity<InputState>; 5],
    pub homes: Entity<InputState>,
    pub handle: Entity<InputState>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<Settings>) -> Self {
        let mut input = |placeholder: String, masked: bool| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(masked))
        };
        Self {
            search: input(tr!("Search accounts"), false),
            upload: input(String::new(), false),
            worker: input(String::new(), false),
            gif_key: input(tr!("A KLIPY API key"), false),
            mail: [
                input("smtp.example.org".into(), false),
                input("587".into(), false),
                input(String::new(), false),
                input(String::new(), true),
                input("flaq@example.org".into(), false),
            ],
            homes: input("chat.example.org friends.example.net".into(), false),
            handle: input("@ana@chat.example.org".into(), false),
        }
    }
}

fn read(input: &Entity<InputState>, cx: &Context<Settings>) -> String {
    input.read(cx).value().trim().to_owned()
}

fn set(input: &Entity<InputState>, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Settings>) {
    let value = value.into();
    input.update(cx, |i, cx| i.set_value(value, window, cx));
}

/// A titled part of a pane.
pub fn part(p: &Palette, title: String) -> Div {
    div().flex().flex_col().gap(px(10.)).pt(px(10.)).child(label(p, title))
}

/// A fact as a label over its value.
fn fact(p: &Palette, name: String, value: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w(px(150.))
        .child(div().text_size(px(12.5)).text_color(p.muted).child(name))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(value))
}

impl Settings {
    /// The group's fields, then what the server says now.
    pub fn load_admin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.admin.fields.is_none() {
            let fields = Fields::new(window, cx);
            cx.observe(&fields.search, |_, _, cx| cx.notify()).detach();
            self.admin.fields = Some(fields);
        }
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let got = io(async move { admin::state(&client).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match got {
                    Ok(state) => this.fill_admin(state, window, cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn fill_admin(&mut self, state: admin::State, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.admin.fields {
            set(&f.upload, state.max_upload_mb.to_string(), window, cx);
            set(&f.worker, state.worker_minutes.to_string(), window, cx);
            let m = &state.mail;
            for (input, value) in f.mail.iter().zip([&m.host, &m.port, &m.username, &String::new(), &m.from]) {
                set(input, value.clone(), window, cx);
            }
            let saved = if m.has_password { tr!("Saved. Leave it empty to keep it.") } else { String::new() };
            f.mail[3].update(cx, |i, cx| i.set_placeholder(saved, window, cx));
            set(&f.homes, state.homes.homes.join(" "), window, cx);
            let key = if state.gifs { tr!("Saved. Enter a new one to replace it.") } else { tr!("A KLIPY API key") };
            f.gif_key.update(cx, |i, cx| i.set_placeholder(key, window, cx));
        }
        self.admin.mail_security =
            if state.mail.security.is_empty() { "starttls".to_owned() } else { state.mail.security.clone() };
        self.admin.policy = state.homes.policy.clone();
        self.admin.state = Some(state);
    }

    /// Posts `body` to one of the console's routes, then reads it all again.
    pub fn admin_save(&mut self, path: &'static str, body: Value, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        (self.error, self.notice) = (None, None);
        cx.spawn_in(window, async move |this, cx| {
            let done = io(async move { admin::save(&client, path, &body).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                match done {
                    Ok(()) => {
                        this.notice = Some(tr!("Saved."));
                        this.load_admin(window, cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Overview's numbers and how the server runs, under its name and icon.
    pub fn server_facts(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.admin.state.as_ref()?;
        let numbers = [
            (tr!("People"), s.stats.people.to_string()),
            (tr!("Channels"), s.stats.channels.to_string()),
            (tr!("Messages"), s.stats.messages.to_string()),
            (tr!("File storage"), s.stats.storage.clone()),
            (tr!("Online now"), s.stats.sockets.to_string()),
        ];
        let database = if s.database == "postgresql" { "PostgreSQL".to_owned() } else { "SQLite".to_owned() };
        let events = if s.shared_events { tr!("Shared through Redis") } else { tr!("Within one process") };
        let facts = [(tr!("Version"), s.version.clone()), (tr!("Database"), database), (tr!("Live updates"), events)];
        let address = s.address.clone();
        let copy = ghost(p, "admin-copy-address", tr!("Copy")).on_click(cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(address.clone()));
            this.notice = Some(tr!("Address copied."));
            cx.notify();
        }));
        let grid = |items: Vec<(String, String)>| {
            div().flex().flex_wrap().gap(px(18.)).children(items.into_iter().map(|(n, v)| fact(p, n, v)))
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(part(p, tr!("This server")).child(grid(numbers.into())).child(grid(facts.into())))
                .child(
                    part(p, tr!("Address for the apps"))
                        .child(div().flex().items_center().gap(px(10.)).child(s.address.clone()).child(copy))
                        .child(hint(p, tr!("Server id: {id}", id = s.server_id.clone()))),
                ),
        )
    }

    /// Who may make an account, the largest upload, the background job, GIFs.
    pub fn signup_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let (Some(s), Some(f)) = (&self.admin.state, &self.admin.fields) else { return hint(p, tr!("Loading…")) };
        let open = s.registration_open;
        let number = |id: &'static str, input: &Entity<InputState>, key: &'static str, cx: &mut Context<Self>| {
            let input2 = input.clone();
            div().flex().gap(px(8.)).child(div().w(px(120.)).child(text_box(p, input))).child(
                ghost(p, id, tr!("Save")).on_click(cx.listener(move |this, _, window, cx| {
                    let n = read(&input2, cx).parse::<i64>().unwrap_or(-1);
                    this.admin_save("/admin/instance", json!({ key: n }), window, cx);
                })),
            )
        };
        let key = f.gif_key.clone();
        let gifs = div()
            .flex()
            .gap(px(8.))
            .child(div().flex_1().child(text_box(p, &f.gif_key)))
            .child(ghost(p, "admin-gif-save", tr!("Save")).on_click(cx.listener(move |this, _, window, cx| {
                let key = read(&key, cx);
                this.admin_save("/admin/gifs", json!({ "key": key }), window, cx);
            })))
            .when(s.gifs, |d| {
                d.child(ghost(p, "admin-gif-off", tr!("Turn off")).on_click(
                    cx.listener(|this, _, window, cx| this.admin_save("/admin/gifs", json!({ "key": "" }), window, cx)),
                ))
            });
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_w(px(520.))
            .child(switch(
                p,
                "admin-signup",
                tr!("Open sign-up"),
                open,
                cx.listener(move |this, _, window, cx| {
                    this.admin_save("/admin/registration", json!({ "open": !open }), window, cx)
                }),
            ))
            .child(hint(
                p,
                tr!("Anyone who can reach this server can create an account in the app. When it is off, people join \
                     by invite link, or an admin makes their account."),
            ))
            .child(part(p, tr!("Largest upload (MB)")).child(number("admin-upload", &f.upload, "max_upload_mb", cx)))
            .child(
                part(p, tr!("Background work every (minutes)"))
                    .child(number("admin-worker", &f.worker, "worker_minutes", cx))
                    .child(hint(
                        p,
                        tr!(
                            "Background work clears statuses whose time is up and removes files that were uploaded but \
                             never sent. 0 turns it off. A change takes effect after the current wait."
                        ),
                    )),
            )
            .child(
                part(p, if s.gifs { tr!("GIFs: on") } else { tr!("GIFs: off") })
                    .child(gifs)
                    .child(hint(
                        p,
                        tr!(
                            "With an API key from KLIPY, the apps get a GIF picker. Searches and the pictures shown go \
                             through this server, so KLIPY never sees anyone's address; what is searched for is not \
                             encrypted. A GIF sent is encrypted like any picture."
                        ),
                    ))
                    .child(div().flex().child(ghost(p, "admin-klipy", tr!("Get a KLIPY key")).on_click(
                        |_, window, cx| crate::links::open("https://partner.klipy.com/api-keys", window, cx),
                    ))),
            )
            .children(self.notice.clone().map(|n| hint(p, n)))
    }

    /// The mail server, for password-reset links.
    pub fn email_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let Some(f) = &self.admin.fields else { return hint(p, tr!("Loading…")) };
        let names = [tr!("Mail server"), tr!("Port"), tr!("User name"), tr!("Password"), tr!("Sender address")];
        let fields: Vec<_> = names.into_iter().zip(&f.mail).map(|(name, input)| field(p, name, input)).collect();
        let ways = [("starttls", "STARTTLS"), ("tls", "TLS"), ("none", tr_noop!("None"))].map(|(value, name)| {
            let on = self.admin.mail_security == value;
            chip(p, ("mail-security", value.len() as u64), on, tr_dyn!(name)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.admin.mail_security = value.to_owned();
                    cx.notify();
                },
            ))
        });
        let inputs = f.mail.clone();
        let save = primary_button(p, "admin-mail-save", tr!("Save"), false).on_click(cx.listener(
            move |this, _, window, cx| {
                let [host, port, username, password, from] = inputs.clone().map(|i| read(&i, cx));
                let security = this.admin.mail_security.clone();
                let body = json!({"host": host, "port": port, "security": security, "username": username,
                                  "password": password, "from": from});
                this.admin_save("/admin/mail", body, window, cx);
            },
        ));
        let test = ghost(p, "admin-mail-test", tr!("Send me a test message"))
            .on_click(cx.listener(|this, _, _, cx| this.send_test_mail(cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .max_w(px(520.))
            .child(hint(
                p,
                tr!("With a mail server, people who forget their password get a link to set a new one. \
                     Leave the server empty to send no email."),
            ))
            .children(fields)
            .child(part(p, tr!("Connection")).child(div().flex().gap(px(6.)).children(ways)))
            .children(self.admin.state.as_ref().filter(|s| !s.mail.links.is_empty()).map(|s| {
                hint(
                    p,
                    tr!(
                        "Links in email open {address}, the address these were saved from.",
                        address = s.mail.links.clone()
                    ),
                )
            }))
            .child(div().flex().gap(px(8.)).child(save).child(test))
            .children(self.notice.clone().map(|n| hint(p, n)))
    }

    fn send_test_mail(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        (self.error, self.notice) = (None, None);
        cx.spawn(async move |this, cx| {
            let done = io(async move { admin::test_mail(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.notice = Some(tr!("Sent. Look in your inbox.")),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
