//! The signed-in app: everything the server told us at start-up, kept
//! current by the socket, and the conversation on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::conversation::{self, Outgoing, Place, open_all};
use flaq_core::keyring::Keyring;
use flaq_core::models::{Bootstrap, Conversation, ServerInfo, User};
use flaq_core::session::Session;
use flaq_core::socket;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyView, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Image, ImageFormat, Render, Subscription,
    Task, WeakEntity, Window,
};

use crate::composer::{Composer, PickEmoji, Submit};
use crate::dialog::DialogEvent;
use crate::io::io;
use crate::lists_view::Listed;
use crate::new_channel::NewChannel;
use crate::new_dm::NewDm;
use crate::settings::{Settings, SettingsEvent};
use crate::thread::Thread;
use crate::timeline::{Row, Timeline};
use crate::views::View;

/// Asks the app to show the sign-in screen again.
pub struct SignedOut;

/// The password changed on this server, which may be the account's home:
/// the new key for its list of servers (docs/IDENTITY.md).
pub struct HomeKey(pub String);

pub struct Workspace {
    pub client: Client,
    pub keyring: Arc<Keyring>,
    pub me: User,
    pub users: HashMap<i64, User>,
    pub convs: HashMap<i64, Conversation>,
    pub presence: HashSet<i64>,
    pub active: Option<i64>,
    pub timelines: HashMap<i64, Timeline>,
    pub composer: Entity<Composer>,
    /// The thread open beside the conversation, and its composer.
    pub thread: Option<Thread>,
    pub thread_composer: Entity<Composer>,
    pub connected: bool,
    pub error: Option<String>,
    /// The sidebar view shown instead of a conversation, its search box, and
    /// the channels list it fetched.
    pub view: Option<View>,
    pub view_query: Entity<InputState>,
    pub browse: Option<Vec<Conversation>>,
    pub listing: Option<Vec<Listed>>,
    /// What the search view last searched for.
    pub searched: Option<String>,
    /// The server's own name and icon, for the rail and the sidebar.
    pub server: ServerInfo,
    pub server_icon: Option<Arc<Image>>,
    /// The dialog over the app, if one is open, and what it tells us.
    pub overlay: Option<(AnyView, Subscription)>,
    /// The menu under your name, while open; true with pausing's choices shown.
    pub me_menu: Option<bool>,
    /// This workspace, for what is drawn outside its own render (list rows).
    pub weak: WeakEntity<Workspace>,
    /// The window is in front, so what is on screen needs no notification.
    pub window_active: bool,
    pub menu_focus: FocusHandle,
    _tasks: Vec<Task<()>>,
}

impl EventEmitter<SignedOut> for Workspace {}
impl EventEmitter<HomeKey> for Workspace {}

impl Workspace {
    pub fn new(session: Session, boot: Bootstrap, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| Composer::new(session.client.clone(), window, cx));
        let submit = cx.subscribe(&composer, |this: &mut Self, _, ev: &Submit, cx| this.send(ev.0.clone(), cx));
        let thread_composer = cx.new(|cx| Composer::new(session.client.clone(), window, cx).in_thread());
        let reply = cx
            .subscribe(&thread_composer, |this: &mut Self, _, ev: &Submit, cx| this.send_reply(ev.0.clone(), ev.1, cx));
        let emoji = [&composer, &thread_composer].map(|c| {
            cx.subscribe_in(c, window, |this: &mut Self, c, _: &PickEmoji, window, cx| {
                this.pick_emoji_for(c.clone(), window, cx)
            })
        });
        let view_query = cx.new(|cx| InputState::new(window, cx));
        let typed = cx.subscribe(&view_query, |this: &mut Self, _, ev: &InputEvent, cx| match ev {
            InputEvent::PressEnter { .. } if this.view == Some(crate::views::View::Search) => this.run_search(cx),
            _ => cx.notify(),
        });
        let mut this = Self {
            client: session.client,
            keyring: session.keyring,
            me: boot.me.clone(),
            users: HashMap::new(),
            convs: HashMap::new(),
            presence: boot.presence.active.iter().copied().collect(),
            active: None,
            timelines: HashMap::new(),
            composer,
            thread: None,
            thread_composer,
            connected: false,
            error: None,
            view: None,
            view_query,
            browse: None,
            listing: None,
            searched: None,
            overlay: None,
            me_menu: None,
            weak: cx.entity().downgrade(),
            window_active: window.is_window_active(),
            menu_focus: cx.focus_handle(),
            server: ServerInfo::default(),
            server_icon: None,
            _tasks: Vec::new(),
        };
        cx.observe_window_activation(window, |this, window, _| this.window_active = window.is_window_active()).detach();
        submit.detach();
        reply.detach();
        emoji.into_iter().for_each(Subscription::detach);
        typed.detach();
        this.take_bootstrap(boot, cx);
        let listening = this.listen(cx);
        this._tasks.push(listening);
        let first = this.sidebar_order().0.first().map(|c| c.id);
        let mut defaults: Vec<&Conversation> = this.convs.values().filter(|c| c.is_default).collect();
        defaults.sort_by_key(|c| (c.name != "general", c.id));
        let general = defaults.first().map(|c| c.id).or(first);
        if let Some(id) = general {
            this.open(id, window, cx);
        }
        this
    }

    pub fn take_bootstrap(&mut self, boot: Bootstrap, cx: &mut Context<Self>) {
        if boot.server.icon_url != self.server.icon_url {
            self.load_icon(boot.server.icon_url.clone(), cx);
        }
        self.server = boot.server;
        self.users = boot.users.into_iter().map(|u| (u.id, u)).collect();
        self.users.insert(boot.me.id, boot.me.clone());
        self.me = boot.me;
        self.convs.clear();
        for c in boot.conversations {
            self.take_conversation(c);
        }
        self.presence = boot.presence.active.into_iter().collect();
    }

    /// The admin console in the browser, signed in already where the server
    /// can hand the app a link for that.
    pub fn open_admin(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |_, cx| {
            let url = io(async move { flaq_core::api::admin_console(&client).await }).await;
            cx.update(|cx| cx.open_url(&url));
        })
        .detach();
    }

    fn load_icon(&mut self, url: Option<String>, cx: &mut Context<Self>) {
        let Some(url) = url else {
            self.server_icon = None;
            return;
        };
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(bytes) = io(async move { client.bytes(&url).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.server_icon = Some(Arc::new(Image::from_bytes(ImageFormat::Webp, bytes)));
                cx.notify();
            });
        })
        .detach();
    }

    /// For the rail: whether anything unmuted is unread, and how many
    /// mentions and direct messages wait.
    pub fn unread(&self) -> (bool, i64) {
        let (channels, dms) = self.sidebar_order();
        let unmuted = |c: &&&Conversation| !c.membership.as_ref().is_some_and(|m| m.muted);
        let unread = channels.iter().chain(&dms).filter(unmuted).any(|c| c.unread > 0);
        let waiting = channels.iter().map(|c| c.mentions).sum::<i64>() + dms.iter().map(|c| c.unread).sum::<i64>();
        (unread, waiting)
    }

    pub fn take_conversation(&mut self, c: Conversation) {
        self.keyring.note_conversation(c.id, c.current_epoch, c.needs_rotation);
        self.convs.insert(c.id, c);
    }

    /// (channels, direct messages) as the sidebar lists them.
    pub fn sidebar_order(&self) -> (Vec<&Conversation>, Vec<&Conversation>) {
        let visible = |c: &&Conversation| c.membership.as_ref().is_some_and(|m| !m.hidden) && !c.archived;
        let mut channels: Vec<_> = self.convs.values().filter(|c| c.is_channel()).filter(visible).collect();
        channels.sort_by(|a, b| a.name.cmp(&b.name));
        let mut dms: Vec<_> = self.convs.values().filter(|c| !c.is_channel()).filter(visible).collect();
        dms.sort_by(|a, b| b.last_message_at.cmp(&a.last_message_at));
        (channels, dms)
    }

    /// A conversation's name as people read it: #channel, or the others in a DM.
    pub fn title(&self, c: &Conversation) -> String {
        if c.is_channel() {
            return c.name.clone();
        }
        let others: Vec<&str> = c
            .member_ids
            .iter()
            .flatten()
            .filter(|id| **id != self.me.id)
            .filter_map(|id| self.users.get(id).map(|u| u.display_name.as_str()))
            .collect();
        if others.is_empty() { tr!("{name} (you)", name = self.me.display_name) } else { others.join(", ") }
    }

    pub fn open(&mut self, conv_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.active = Some(conv_id);
        self.view = None;
        if self.thread.as_ref().is_some_and(|t| t.conv_id != conv_id) {
            self.thread = None;
        }
        let placeholder = self.convs.get(&conv_id).map(|c| {
            if c.is_channel() {
                tr!("Message #{channel}", channel = c.name)
            } else {
                tr!("Message {name}", name = self.title(c))
            }
        });
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder.unwrap_or_default(), cx);
            composer.focus(window, cx);
        });
        if !self.timelines.contains_key(&conv_id) {
            self.reload(conv_id, cx);
        }
        self.mark_read(conv_id, cx);
        self.check_trust(conv_id, cx);
        cx.notify();
    }

    pub fn reload(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        self.timelines.insert(conv_id, Timeline::new());
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let page = conversation::latest(&client, conv_id).await?;
                let bodies = open_all(&keyring, &page.messages).await;
                Ok::<_, flaq_core::api::ApiError>((page, bodies))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match fetched {
                    Ok((page, bodies)) => {
                        let rows = page.messages.into_iter().zip(bodies).map(|(m, b)| Row::new(m, b)).collect();
                        if let Some(t) = this.timelines.get_mut(&conv_id) {
                            t.replace(rows, page.more_before);
                        }
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn mark_read(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(&conv_id) else { return };
        let Some(last) = c.last_message_id else { return };
        if c.unread == 0 && c.mentions == 0 {
            return;
        }
        (c.unread, c.mentions) = (0, 0);
        let client = self.client.clone();
        let body = serde_json::json!({"message_id": last});
        cx.background_spawn(io(async move {
            let path = format!("/api/v1/conversations/{conv_id}/read");
            let _ = client.act(flaq_core::api::Method::POST, &path, Some(&body)).await;
        }))
        .detach();
    }

    fn send(&mut self, out: Outgoing, cx: &mut Context<Self>) {
        let Some(conv_id) = self.active else { return };
        self.send_to(conv_id, out, Place::default(), cx);
    }

    /// Who `@handle` and `#channel` name, for turning them into mentions.
    pub fn name_maps(&self) -> (HashMap<String, i64>, HashMap<String, i64>) {
        let handles = self.users.values().map(|u| (u.handle.clone(), u.id)).collect();
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.name.clone(), c.id)).collect();
        (handles, channels)
    }

    fn listen(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let client = self.client.clone();
        cx.background_spawn(io(socket::run(client, tx))).detach();
        cx.spawn(async move |this, cx| {
            while let Some(live) = rx.recv().await {
                if this.update(cx, |this, cx| this.on_live(live, cx)).is_err() {
                    return;
                }
            }
        })
    }

    pub fn sign_out(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.background_spawn(io(async move {
            let _ = flaq_core::session::sign_out(&client).await;
        }))
        .detach();
        cx.emit(SignedOut);
    }

    pub fn close_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = None;
        self.composer.update(cx, |composer, cx| composer.focus(window, cx));
        cx.notify();
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (client, me) = (self.client.clone(), self.me.clone());
        let name = crate::servers::label(&self.server, self.client.server());
        let view = cx.new(|cx| Settings::new(client, name, me, window, cx));
        self.show_account_view(view, window, cx);
    }

    /// Your account as the server now keeps it.
    pub fn take_me(&mut self, user: User) {
        self.users.insert(user.id, user.clone());
        self.me = user;
    }

    /// A dialog that changes your account: settings, or your status.
    pub fn show_account_view<T: EventEmitter<SettingsEvent> + Render>(
        &mut self,
        view: Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sub = cx.subscribe_in(&view, window, |this, _, ev: &SettingsEvent, window, cx| match ev {
            SettingsEvent::Close => this.close_overlay(window, cx),
            SettingsEvent::Saved(user) => {
                this.take_me((**user).clone());
                cx.notify();
            }
            SettingsEvent::ListKey(listk) => cx.emit(HomeKey(listk.clone())),
        });
        self.overlay = Some((view.into(), sub));
        cx.notify();
    }

    pub fn show_dialog<T: EventEmitter<DialogEvent> + Render>(
        &mut self,
        view: Entity<T>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sub = cx.subscribe_in(&view, window, |this, _, ev: &DialogEvent, window, cx| match ev {
            DialogEvent::Close => this.close_overlay(window, cx),
            DialogEvent::Open(conv) => {
                let id = conv.id;
                this.take_conversation((**conv).clone());
                this.close_overlay(window, cx);
                this.open(id, window, cx);
            }
            DialogEvent::Security(user_id) => this.open_security(*user_id, window, cx),
        });
        self.overlay = Some((view.into(), sub));
        cx.notify();
    }

    pub fn open_new_dm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (client, me) = (self.client.clone(), self.me.id);
        let people = self.users.values().filter(|u| u.id != me).cloned().collect();
        let view = cx.new(|cx| NewDm::new(client, people, window, cx));
        self.show_dialog(view, window, cx);
    }

    pub fn open_new_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let view = cx.new(|cx| NewChannel::new(client, window, cx));
        self.show_dialog(view, window, cx);
    }

    pub fn user(&self, id: i64) -> Option<&User> {
        self.users.get(&id)
    }
}

pub fn local_id() -> String {
    format!("desktop-{}", chrono::Local::now().timestamp_nanos_opt().unwrap_or_default())
}

/// The workspace for a session that has just signed in or was restored.
pub fn start(session: Session, window: &mut Window, cx: &mut App) -> Task<anyhow::Result<Entity<Workspace>>> {
    let (client, keyring, pinned) = (session.client.clone(), session.keyring.clone(), session.server_id.clone());
    let boot = io(async move {
        let boot: Bootstrap = client.get("/api/v1/bootstrap").await?;
        flaq_core::session::check_server(pinned.as_deref(), &boot.server)?;
        let _ = keyring.load_envelopes().await;
        Ok::<_, flaq_core::api::ApiError>(boot)
    });
    window.spawn(cx, async move |cx| {
        let boot = boot.await?;
        let ws = cx.update(|window, cx| cx.new(|cx| Workspace::new(session, boot, window, cx)))?;
        Ok(ws)
    })
}
