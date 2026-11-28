//! One server's settings (partials/settings.html and settings-*.js), from
//! the gear in its sidebar: your profile and signed-in apps on it. The web
//! app's other sections are listed and say they aren't here yet. What is
//! the app's own, the theme and the servers, is in app_settings.rs.
//! settings_view.rs draws it.

use flaq_core::api::{ApiError, Client, Method};
use flaq_core::models::{Device, User};
use gpui_kit::component::input::InputState;
use gpui_kit::{AppContext, Context, Entity, EventEmitter, FocusHandle, Window};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::io::io;

pub enum SettingsEvent {
    Close,
    /// The account as the server keeps it after a change.
    Saved(Box<User>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Profile,
    Notifications,
    Account,
    Devices,
    Emoji,
}

/// Yours on this server; then the server's own.
pub const ACCOUNT: [Section; 4] = [Section::Profile, Section::Notifications, Section::Account, Section::Devices];

impl Section {
    /// Its name, icon, and whether the desktop app has it yet.
    pub fn about(self) -> (&'static str, &'static str, bool) {
        match self {
            Section::Profile => ("Profile", "account", true),
            Section::Notifications => ("Notifications", "bell", false),
            Section::Account => ("Account", "key", false),
            Section::Devices => ("Devices", "devices", true),
            Section::Emoji => ("Emoji", "emoji", false),
        }
    }
}

#[derive(Deserialize)]
struct MeReply {
    user: User,
}

#[derive(Deserialize)]
struct DevicesReply {
    tokens: Vec<Device>,
}

pub struct Settings {
    pub client: Client,
    /// What the server is called, to head the rail.
    pub server_label: String,
    pub me: User,
    pub section: Section,
    pub name: Entity<InputState>,
    pub handle: Entity<InputState>,
    pub title: Entity<InputState>,
    pub devices: Option<Vec<Device>>,
    pub busy: bool,
    pub error: Option<String>,
    pub focus: FocusHandle,
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    pub fn new(client: Client, server_label: String, me: User, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |value: &str, placeholder: &str| {
            let (value, placeholder) = (value.to_owned(), placeholder.to_owned());
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
        };
        let (name, handle, title) =
            (input(&me.name, ""), input(&me.handle, ""), input(&me.title, "A few words about you"));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            client,
            server_label,
            me,
            section: Section::Profile,
            name,
            handle,
            title,
            devices: None,
            busy: false,
            error: None,
            focus,
        }
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        self.error = None;
        if section == Section::Devices {
            self.load_devices(cx);
        }
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    pub fn save_profile(&mut self, cx: &mut Context<Self>) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let body = json!({"name": text(&self.name), "handle": text(&self.handle), "title": text(&self.title)});
        self.patch(body, cx);
    }

    fn patch(&mut self, body: Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let reply = io(async move { client.call::<MeReply>(Method::PATCH, "/api/v1/me", Some(&body)).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match reply {
                    Ok(reply) => {
                        this.me = reply.user.clone();
                        cx.emit(SettingsEvent::Saved(Box::new(reply.user)));
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_devices(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.fetch_devices(io(async move { client.get::<DevicesReply>("/api/v1/auth/tokens").await }), cx);
    }

    pub fn sign_out_device(&mut self, id: i64, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.fetch_devices(
            io(async move {
                client.act(Method::DELETE, &format!("/api/v1/auth/tokens/{id}"), None).await?;
                client.get::<DevicesReply>("/api/v1/auth/tokens").await
            }),
            cx,
        );
    }

    fn fetch_devices(
        &mut self,
        work: impl Future<Output = Result<DevicesReply, ApiError>> + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let reply = work.await;
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(reply) => this.devices = Some(reply.tokens),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
