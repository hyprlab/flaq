//! One server's settings, as two sheets from the menu at your name: Account
//! settings, your profile, password and signed-in apps on it; and Server
//! settings, the server's own. What is the app's own, the theme and the
//! servers, is in app_settings.rs.
//! settings_view.rs draws it.

use flaq_core::api::{ApiError, Client, Method};
use flaq_core::models::{Device, User, UserReply};
use flaq_core::session::{change_password, password_problem};
use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::{AppContext, Context, Entity, EventEmitter, FocusHandle, PathPromptOptions, Window};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::io::io;

pub enum SettingsEvent {
    Close,
    /// The account as the server keeps it after a change.
    Saved(Box<User>),
    /// A new password: the new key for the list of the account's servers.
    ListKey(String),
    /// The server's new name or icon (an admin's change).
    Server(Box<flaq_core::models::ServerInfo>),
    /// View Server As Role, from the role's settings.
    ViewAs(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Profile,
    Notifications,
    Privacy,
    Account,
    Devices,
    Overview,
    Roles,
    Emoji,
    Stickers,
    Soundboard,
    Members,
    Bans,
    AuditLog,
    AutoMod,
    Community,
    Invites,
    Integrations,
    /// Server admin's (settings_admin.rs), for the server's admins.
    Accounts,
    SignUp,
    Email,
    Security,
}

/// Yours on this server, in Account settings; the rest, the server's own,
/// are Server settings.
pub const ACCOUNT: [Section; 5] =
    [Section::Profile, Section::Notifications, Section::Privacy, Section::Account, Section::Devices];
/// An account at a Connect, which has no conversations: its password and devices.
pub const HOME_ACCOUNT: [Section; 2] = [Section::Account, Section::Devices];

impl Section {
    /// Whether it is one of Account settings', not Server settings'.
    pub fn is_account(self) -> bool {
        ACCOUNT.contains(&self)
    }

    /// Its name (marked with tr_noop!), icon, and whether the desktop app has it yet.
    pub fn about(self) -> (&'static str, &'static str, bool) {
        match self {
            Section::Profile => (tr_noop!("Profile"), "account", true),
            Section::Notifications => (tr_noop!("Notifications"), "bell", true),
            Section::Privacy => (tr_noop!("Privacy & Safety"), "shield", true),
            Section::Account => (tr_noop!("Account"), "key", true),
            Section::Devices => (tr_noop!("Devices"), "devices", true),
            Section::Overview => (tr_noop!("Overview"), "settings", true),
            Section::Roles => (tr_noop!("Roles"), "people", true),
            Section::Emoji => (tr_noop!("Emoji"), "emoji", true),
            Section::Stickers => (tr_noop!("Stickers"), "sticker", true),
            Section::Soundboard => (tr_noop!("Soundboard"), "volume", true),
            Section::Members => (tr_noop!("Members"), "people", true),
            Section::Bans => (tr_noop!("Bans"), "block", true),
            Section::AuditLog => (tr_noop!("Audit Log"), "list", true),
            Section::AutoMod => (tr_noop!("AutoMod"), "shield", true),
            Section::Community => (tr_noop!("Community"), "announce", true),
            Section::Invites => (tr_noop!("Invites"), "link", true),
            Section::Integrations => (tr_noop!("Integrations"), "code", true),
            Section::Accounts => (tr_noop!("Accounts"), "account", true),
            Section::SignUp => (tr_noop!("Sign-up and limits"), "sliders", true),
            Section::Email => (tr_noop!("Email"), "send", true),
            Section::Security => (tr_noop!("Security"), "security", true),
        }
    }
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
    /// The account at a Connect that is its home (docs/IDENTITY.md), with
    /// no server around it: its handle, password and devices only.
    pub home_handle: Option<String>,
    pub name: Entity<InputState>,
    pub handle: Entity<InputState>,
    pub title: Entity<InputState>,
    /// Profile: pronouns, About Me, and the accent color chosen, not yet saved.
    pub pronouns: Entity<InputState>,
    pub bio: Entity<TextareaState>,
    pub accent: Option<i64>,
    pub devices: Option<Vec<Device>>,
    /// Emoji: the server's own, once fetched, and the name for a new one.
    pub emoji: Option<Vec<crate::settings_pictures::Named>>,
    pub emoji_name: Entity<InputState>,
    /// Stickers: the same.
    pub stickers: Option<Vec<crate::settings_pictures::Named>>,
    pub sticker_name: Entity<InputState>,
    /// Soundboard: the server's sounds, and the name and emoji for a new one.
    pub sounds: Option<Vec<flaq_core::call::Sound>>,
    pub sound_name: Entity<InputState>,
    pub sound_emoji: Entity<InputState>,
    /// Overview (admins): the server's name.
    pub server_name: Entity<InputState>,
    /// Roles (Manage Roles): the server's roles once fetched, the one open,
    /// its tab and name, everyone on the server, and whether you may.
    pub roles: Option<Vec<flaq_core::models::Role>>,
    pub role_open: Option<i64>,
    pub role_tab: crate::settings_roles::RoleTab,
    pub role_name: Entity<InputState>,
    /// The role whose name `role_name` was filled with (settings_roles.rs).
    pub role_named: Option<i64>,
    pub people: Vec<User>,
    pub can_roles: bool,
    /// Moderation's and the community's sections (settings_moderation.rs,
    /// settings_community.rs).
    pub moderation: crate::settings_moderation::State,
    pub community: crate::settings_community::State,
    pub integrations: crate::settings_integrations::State,
    /// Server admin's group, and the card over the sheet (settings_modal.rs).
    pub admin: crate::settings_admin::State,
    pub modal: Option<crate::settings_modal::Modal>,
    /// Community > Onboarding's questions, being written.
    pub onboarding: Vec<crate::settings_onboarding::Draft>,
    /// The server's channels, for choosing one (Integrations' webhooks).
    pub channels: Vec<(i64, String)>,
    /// Account: the current password, the new one, and the new one again.
    pub passwords: [Entity<InputState>; 3],
    pub busy: bool,
    pub error: Option<String>,
    /// What went right, where the result isn't visible otherwise.
    pub notice: Option<String>,
    pub focus: FocusHandle,
}

impl EventEmitter<SettingsEvent> for Settings {}

impl Settings {
    pub fn new(client: Client, server_label: String, me: User, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |value: &str, placeholder: String| {
            let value = value.to_owned();
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
        };
        let (name, handle, title, emoji_name, sticker_name, server_name, role_name) = (
            input(&me.name, String::new()),
            input(&me.handle, String::new()),
            input(&me.title, tr!("A few words about you")),
            input("", tr!("party_parrot")),
            input("", tr!("Big wave")),
            input(&server_label, String::new()),
            input("", String::new()),
        );
        let pronouns = input(&me.pronouns, tr!("they/them"));
        let (sound_name, sound_emoji) = (input("", tr!("Drum roll")), input("", "🥁".into()));
        let bio = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder(tr!("A little about you"))
                .default_value(me.bio.clone())
        });
        let accent = me.accent_color;
        let passwords = [(); 3].map(|_| cx.new(|cx| InputState::new(window, cx).masked(true)));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            client,
            server_label,
            me,
            section: Section::Profile,
            home_handle: None,
            name,
            handle,
            title,
            pronouns,
            bio,
            accent,
            devices: None,
            emoji: None,
            emoji_name,
            stickers: None,
            sticker_name,
            sounds: None,
            sound_name,
            sound_emoji,
            server_name,
            roles: None,
            role_open: None,
            role_tab: Default::default(),
            role_name,
            role_named: None,
            people: Vec::new(),
            can_roles: false,
            moderation: Default::default(),
            community: Default::default(),
            integrations: Default::default(),
            admin: Default::default(),
            modal: None,
            onboarding: Vec::new(),
            channels: Vec::new(),
            passwords,
            busy: false,
            error: None,
            notice: None,
            focus,
        }
    }

    /// The settings of an account at a Connect: `handle` heads them.
    pub fn for_home(mut self, handle: String) -> Self {
        (self.home_handle, self.section) = (Some(handle), Section::Account);
        self
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        (self.error, self.notice) = (None, None);
        if section == Section::Devices {
            self.load_devices(cx);
        }
        if section == Section::Emoji {
            self.load_pictures(crate::settings_pictures::Kind::Emoji, cx);
        }
        if section == Section::Stickers {
            self.load_pictures(crate::settings_pictures::Kind::Sticker, cx);
        }
        if section == Section::Soundboard {
            self.load_sounds(cx);
        }
        if matches!(section, Section::Roles | Section::Members | Section::Account) && self.home_handle.is_none() {
            self.load_roles(cx);
        }
        if section == Section::Bans {
            self.load_bans(cx);
        }
        if section == Section::AuditLog {
            self.load_audit(false, cx);
        }
        cx.notify();
    }

    /// A section, with what it needs the window for: its fields.
    pub fn open_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.show(section, cx);
        if section == Section::Community {
            self.load_roles(cx);
        }
        if matches!(section, Section::AutoMod | Section::Community | Section::Invites) {
            self.load_community(window, cx);
        }
        if section == Section::Integrations {
            self.load_integrations(self.channels.clone(), window, cx);
        }
        if matches!(
            section,
            Section::Overview | Section::Accounts | Section::SignUp | Section::Email | Section::Security
        ) && self.me.is_admin
        {
            self.load_admin(window, cx);
        }
        if section == Section::Accounts {
            self.load_accounts(cx);
        }
        if section == Section::Members && self.moderation.search.is_none() {
            let search = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search members")));
            cx.observe(&search, |_, _, cx| cx.notify()).detach();
            self.moderation.search = Some(search);
        }
    }

    /// Escape and the back arrow: the card over the sheet first, if any.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.modal.is_some() {
            return self.dismiss(cx);
        }
        cx.emit(SettingsEvent::Close);
    }

    pub fn save_profile(&mut self, cx: &mut Context<Self>) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let body = json!({
            "name": text(&self.name),
            "handle": text(&self.handle),
            "title": text(&self.title),
            "pronouns": text(&self.pronouns),
            "bio": self.bio.read(cx).value().trim().to_owned(),
            "accent_color": self.accent,
        });
        self.patch(body, cx);
    }

    /// Your picture, or with `banner` your profile's banner: chosen from the
    /// files on this computer, then uploaded.
    pub fn choose_picture(&mut self, banner: bool, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let _ = this.update(cx, |this, cx| match std::fs::read(&path) {
                Ok(bytes) => this.put_picture(banner, Some(bytes), cx),
                Err(err) => {
                    this.error = Some(err.to_string());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Uploads a new picture or banner, or with None removes it.
    pub fn put_picture(&mut self, banner: bool, image: Option<Vec<u8>>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let reply = io(async move {
                if banner {
                    flaq_core::uploads::set_banner(&client, image).await
                } else {
                    flaq_core::uploads::set_avatar(&client, image).await
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match reply {
                    Ok(user) => {
                        this.me = user.clone();
                        cx.emit(SettingsEvent::Saved(Box::new(user)));
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "all", "mentions" or "none", for this server.
    pub fn set_notify(&mut self, level: &'static str, cx: &mut Context<Self>) {
        self.me.notify = Some(level.into());
        self.patch(json!({"notify": level}), cx);
    }

    pub fn patch(&mut self, body: Value, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let reply =
                io(async move { client.call::<UserReply>(Method::PATCH, "/api/v1/me", Some(&body)).await }).await;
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

    /// The keys stay the same: their backup is sealed again under the new
    /// password here (flaq_core::session::change_password).
    pub fn change_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let [current, new, again] = self.passwords.clone().map(|i| i.read(cx).value().to_string());
        self.error =
            if current.is_empty() { Some(tr!("Enter your current password.")) } else { password_problem(&new, &again) };
        if self.busy || self.error.is_some() {
            return cx.notify();
        }
        (self.busy, self.notice) = (true, None);
        cx.notify();
        let (client, user_id, email) = (self.client.clone(), self.me.id, self.me.email.clone().unwrap_or_default());
        cx.spawn_in(window, async move |this, cx| {
            let done = io(async move { change_password(&client, user_id, &email, &current, &new).await }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match done {
                    Ok(listk) => {
                        cx.emit(SettingsEvent::ListKey(listk));
                        for input in &this.passwords {
                            input.update(cx, |i, cx| i.set_value("", window, cx));
                        }
                        this.notice = Some(tr!("Password changed. Your other apps were signed out."));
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
