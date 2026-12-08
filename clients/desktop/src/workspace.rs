//! The signed-in app: everything the server told us at start-up, kept
//! current by the socket, and the conversation on screen.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::conversation::{Outgoing, Place};
use flaq_core::keyring::Keyring;
use flaq_core::models::{Bootstrap, Conversation, ServerInfo, User};
use flaq_core::session::Session;
use flaq_core::socket;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyView, App, AppContext, Context, Entity, EventEmitter, FocusHandle, Image, ImageFormat, Render, Subscription,
    Task, WeakEntity, Window,
};

use crate::composer::{Composer, EditLast, PickEmoji, PickGif, PickPoll, PickSticker, Refused, Submit, Typed};
use crate::composer_files::Describe;
use crate::dialog::DialogEvent;
use crate::io::io;
use crate::lists_view::Listed;
use crate::new_channel::NewChannel;
use crate::new_dm::NewDm;
use crate::settings::{Settings, SettingsEvent};
use crate::thread::Thread;
use crate::timeline::Timeline;
use crate::typing::Typists;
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
    pub presence: HashMap<i64, crate::presence::Shown>,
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
    /// What the search view last searched for, its order and its count.
    pub searched: Option<String>,
    pub search: crate::search_view::SearchFacts,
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
    /// Who is typing where, and when this app last said you were.
    pub typists: Typists,
    /// What this app tells the server over the socket (typing.rs).
    pub say: tokio::sync::mpsc::UnboundedSender<serde_json::Value>,
    /// What was typed and not sent in each conversation, kept while away.
    pub drafts: HashMap<i64, String>,
    /// The menu or popout open over everything, if one is (popover.rs).
    pub popover: Option<crate::popover::Popover>,
    /// The one just closed, fading out (workspace_motion.rs).
    pub popover_leaving: Option<crate::motion::Leaving<crate::popover::Popover>>,
    /// The message under the pointer, which shows its toolbar (msgbar.rs).
    pub hovered_msg: Option<i64>,
    /// The messages you saved for later.
    pub saved: HashSet<i64>,
    /// A message just jumped to, lit for a moment.
    pub flash: Option<i64>,
    /// The server's own emoji: name and picture's full address.
    pub custom_emoji: HashMap<String, String>,
    /// The server's stickers, each with its picture's full address.
    pub stickers: Vec<(flaq_core::models::Sticker, String)>,
    /// The picture viewer, while open.
    pub viewer: Option<crate::viewer::Viewer>,
    /// Forum and media channels' posts, and the new post's title (forum.rs).
    pub forums: HashMap<i64, crate::forum::Forum>,
    pub post_title: Entity<InputState>,
    /// The title was sent with its post: empty it at the next render.
    pub clear_title: bool,
    /// Threads' names, opened: by the thread's first message, with the
    /// sealed name's nonce, to notice a rename.
    pub thread_names: HashMap<i64, (String, String)>,
    /// Messages whose spoilers were clicked to show.
    pub revealed: HashSet<i64>,
    /// Spoiler pictures shown with a click, by file id.
    pub revealed_files: HashSet<i64>,
    /// The message being answered inline, and whether to mention its author.
    pub replying: Option<(Box<flaq_core::models::Message>, bool)>,
    /// The server's roles, and your permissions on it (perms.rs).
    pub roles: Vec<flaq_core::models::Role>,
    pub my_perms: Option<i64>,
    /// The sidebar's categories, and those folded away.
    pub categories: Vec<flaq_core::models::Category>,
    pub collapsed: HashSet<i64>,
    /// The member list shows beside channels and groups; who is in each,
    /// with the member count it was fetched at (-1 while fetching).
    pub member_list: bool,
    /// The member list just hidden, sliding shut (workspace_motion.rs).
    pub member_leaving: Option<crate::motion::Leaving<()>>,
    pub members: HashMap<i64, (i64, Option<Vec<i64>>)>,
    /// Friends, requests and blocks, and your notes about people (friends_ui.rs).
    pub relations: HashMap<i64, flaq_core::people::Kind>,
    pub notes: HashMap<i64, String>,
    /// The Friends page's tab, its Add Friend box and what sending said.
    pub friends_tab: crate::friends_ui::Tab,
    pub add_friend: Entity<InputState>,
    pub friend_note: Option<(bool, String)>,
    /// Blocked people's messages shown anyway, with a click.
    pub shown_blocked: HashSet<i64>,
    /// The server's community settings and AutoMod rules, its events, when
    /// you last sent in each slowmode channel, and whether onboarding showed.
    pub community: flaq_core::moderation::Community,
    pub automod: Vec<flaq_core::moderation::Rule>,
    pub events: Vec<flaq_core::moderation::ScheduledEvent>,
    pub sent_at: HashMap<i64, std::time::Instant>,
    pub onboarding_shown: bool,
    /// Bots' slash commands (bots_ui.rs).
    pub app_commands: Vec<flaq_core::bots::AppCommand>,
    /// Sounds decoded (None while fetched), their waveforms, and what plays.
    pub sounds: HashMap<i64, crate::audio_ui::Decoded>,
    pub waveforms: HashMap<i64, Vec<f32>>,
    pub playing: Option<crate::audio::Playing>,
    /// Videos opened, and the one playing or paused (video_ui.rs).
    pub clips: crate::video_ui::Clips,
    pub film: Option<crate::video_ui::Film>,
    /// View Server As Role: the role the server is shown as, for an admin.
    pub viewing_as: Option<i64>,
    /// The calls going on in your conversations (call.rs), the voice
    /// channel's chat shown beside its call, and the call watched for redraws.
    pub calls: HashMap<i64, flaq_core::call::Call>,
    pub calls_on: bool,
    /// The server's soundboard sounds (soundboard.rs).
    pub soundboard: Vec<flaq_core::call::Sound>,
    /// Go Live's highest resolution (lines) and frame rate, as the admin allows.
    pub stream_caps: (u32, u32),
    pub voice_chat: bool,
    pub call_watch: Option<Subscription>,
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
        for c in [&composer, &thread_composer] {
            let describe = cx.subscribe_in(c, window, |this: &mut Self, c, ev: &Describe, window, cx| {
                let naming = crate::category_menu::Naming::Attachment(c.downgrade(), ev.key, ev.alt.clone());
                this.ask_name(naming, window, cx);
            });
            describe.detach();
        }
        let typed = [
            cx.subscribe(&composer, |this: &mut Self, _, _: &Typed, _| {
                if let Some(id) = this.active {
                    this.typed((id, None));
                }
            }),
            cx.subscribe(&thread_composer, |this: &mut Self, _, _: &Typed, _| {
                if let Some(place) = this.thread.as_ref().map(|t| (t.conv_id, Some(t.root_id))) {
                    this.typed(place);
                }
            }),
        ];
        let edit_last = cx.subscribe_in(&composer, window, |this: &mut Self, _, _: &EditLast, window, cx| {
            this.edit_last(window, cx);
        });
        edit_last.detach();
        let poll = cx
            .subscribe_in(&composer, window, |this: &mut Self, _, _: &PickPoll, window, cx| this.open_poll(window, cx));
        let gif = cx
            .subscribe_in(&composer, window, |this: &mut Self, _, _: &PickGif, window, cx| this.open_gifs(window, cx));
        gif.detach();
        let sticker = cx.subscribe_in(&composer, window, |this: &mut Self, _, _: &PickSticker, window, cx| {
            this.open_stickers(window, cx)
        });
        sticker.detach();
        poll.detach();
        let suggest = [&composer, &thread_composer].map(|c| {
            cx.subscribe(c, |this: &mut Self, c, ev: &crate::composer_suggest::Suggest, cx| {
                let list = ev.0.as_ref().map(|(kind, q)| this.suggestions(*kind, q)).unwrap_or_default();
                c.update(cx, |c, cx| c.set_suggestions(list, cx));
            })
        });
        suggest.into_iter().for_each(Subscription::detach);
        let refused = cx.subscribe(&composer, |this: &mut Self, _, ev: &Refused, cx| {
            this.error = Some(ev.0.clone());
            cx.notify();
        });
        refused.detach();
        let add_friend = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Their username, such as ada")));
        let asked = cx.subscribe(&add_friend, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::PressEnter { .. }) {
                this.send_request(cx);
            }
        });
        asked.detach();
        let post_title = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("What is it about?")));
        let titled = cx.subscribe(&post_title, |this: &mut Self, _, _: &InputEvent, cx| this.gate_composer(cx));
        titled.detach();
        let (say, said) = tokio::sync::mpsc::unbounded_channel();
        let view_query = cx.new(|cx| InputState::new(window, cx));
        let searched = cx.subscribe(&view_query, |this: &mut Self, _, ev: &InputEvent, cx| match ev {
            InputEvent::PressEnter { .. } if this.view == Some(crate::views::View::Search) => this.run_search(cx),
            _ => cx.notify(),
        });
        let mut this = Self {
            client: session.client,
            keyring: session.keyring,
            me: boot.me.clone(),
            users: HashMap::new(),
            convs: HashMap::new(),
            presence: crate::presence::from_map(&boot.presence),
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
            search: Default::default(),
            overlay: None,
            me_menu: None,
            weak: cx.entity().downgrade(),
            window_active: window.is_window_active(),
            menu_focus: cx.focus_handle(),
            server: ServerInfo::default(),
            server_icon: None,
            typists: Typists::default(),
            say,
            drafts: HashMap::new(),
            popover: None,
            popover_leaving: None,
            hovered_msg: None,
            saved: HashSet::new(),
            flash: None,
            custom_emoji: HashMap::new(),
            stickers: Vec::new(),
            viewer: None,
            forums: HashMap::new(),
            post_title,
            clear_title: false,
            thread_names: HashMap::new(),
            revealed: HashSet::new(),
            revealed_files: HashSet::new(),
            replying: None,
            roles: Vec::new(),
            my_perms: None,
            categories: Vec::new(),
            collapsed: HashSet::new(),
            member_list: true,
            member_leaving: None,
            members: HashMap::new(),
            relations: HashMap::new(),
            notes: HashMap::new(),
            friends_tab: Default::default(),
            add_friend,
            friend_note: None,
            shown_blocked: HashSet::new(),
            community: Default::default(),
            automod: Vec::new(),
            events: Vec::new(),
            sent_at: HashMap::new(),
            onboarding_shown: false,
            app_commands: Vec::new(),
            sounds: HashMap::new(),
            waveforms: HashMap::new(),
            playing: None,
            clips: HashMap::new(),
            film: None,
            viewing_as: None,
            calls: HashMap::new(),
            calls_on: false,
            soundboard: Vec::new(),
            stream_caps: (2160, 60),
            voice_chat: false,
            call_watch: None,
            _tasks: Vec::new(),
        };
        cx.observe_global::<crate::call::Calling>(|this, cx| this.watch_call(cx)).detach();
        cx.observe_window_activation(window, |this, window, _| this.window_active = window.is_window_active()).detach();
        submit.detach();
        reply.detach();
        emoji.into_iter().for_each(Subscription::detach);
        searched.detach();
        typed.into_iter().for_each(Subscription::detach);
        this.take_bootstrap(boot, cx);
        let listening = this.listen(said, cx);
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
        self.users = boot.users.into_iter().map(|u| self.take_user(u, cx)).map(|u| (u.id, u)).collect();
        let me = self.take_user(boot.me, cx);
        self.users.insert(me.id, me.clone());
        self.me = me;
        self.convs.clear();
        for c in boot.conversations {
            self.take_conversation(c);
        }
        self.presence = crate::presence::from_map(&boot.presence);
        self.calls = boot.calls.into_iter().map(|c| (c.conversation_id, c)).collect();
        self.refresh_call(cx);
        self.saved = boot.saved_ids.into_iter().collect();
        self.categories = boot.categories;
        self.roles = boot.roles;
        self.my_perms = boot.permissions;
        self.take_custom_emoji(boot.custom_emoji, cx);
        self.take_stickers(boot.stickers, cx);
        self.load_relations(cx);
        (self.community, self.automod, self.app_commands) = (boot.community, boot.automod, boot.app_commands);
        self.load_events(cx);
        let gifs = boot.features.gifs;
        self.calls_on = boot.features.calls;
        self.soundboard = boot.soundboard;
        let cap = |key: &str, most: u64| boot.limits[key].as_u64().unwrap_or(most) as u32;
        self.stream_caps = (cap("stream_height", 2160), cap("stream_fps", 60));
        self.composer.update(cx, |c, cx| {
            c.gifs = gifs;
            cx.notify();
        });
    }

    /// The server's own emoji, their pictures fetched.
    pub fn take_custom_emoji(&mut self, list: Vec<flaq_core::models::CustomEmoji>, cx: &mut Context<Self>) {
        self.custom_emoji.clear();
        for e in list {
            let url = self.full_address(&e.url);
            self.fetch_picture(&url, cx);
            self.custom_emoji.insert(e.name, url);
        }
    }

    /// Someone added or removed an emoji: the list again.
    pub fn reload_custom_emoji(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(list) = io(async move { flaq_core::uploads::custom_emoji(&client).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.take_custom_emoji(list, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The server's own name and icon, as it now has them.
    pub fn take_server(&mut self, server: ServerInfo, cx: &mut Context<Self>) {
        if server.icon_url != self.server.icon_url {
            self.load_icon(server.icon_url.clone(), cx);
        }
        self.server = server;
        cx.notify();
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
        let channels: Vec<_> = self.channel_sections().into_iter().flat_map(|(_, list)| list).collect();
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
        self.maybe_onboard(window, cx);
        if self.active != Some(conv_id) {
            self.replying = None;
            let draft = self.drafts.remove(&conv_id).unwrap_or_default();
            let left = self.composer.update(cx, |c, cx| {
                let left = c.text(cx);
                c.set_text(&draft, window, cx);
                left
            });
            if let Some(id) = self.active
                && !left.trim().is_empty()
            {
                self.drafts.insert(id, left);
            }
        }
        self.active = Some(conv_id);
        self.view = None;
        if self.thread.as_ref().is_some_and(|t| t.conv_id != conv_id) {
            self.thread = None;
        }
        let placeholder = self.convs.get(&conv_id).map(|c| {
            if matches!(c.channel_type(), "forum" | "media") {
                tr!("Write the post's first message")
            } else if c.is_channel() {
                tr!("Message #{channel}", channel = c.name)
            } else {
                tr!("Message {name}", name = self.title(c))
            }
        });
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder.unwrap_or_default(), cx);
            composer.focus(window, cx);
        });
        if self.is_forum(conv_id) {
            if self.forums.get(&conv_id).is_none_or(|f| f.posts.is_none()) {
                self.load_posts(conv_id, cx);
            }
        } else if !self.timelines.contains_key(&conv_id) {
            self.reload(conv_id, cx);
        }
        let unread = self.convs.get(&conv_id).filter(|c| c.unread > 0);
        let read_up_to = unread.and_then(|c| c.membership.as_ref()?.last_read_id);
        if let Some(t) = self.timelines.get_mut(&conv_id) {
            t.read_up_to = read_up_to;
        }
        self.mark_read(conv_id, cx);
        self.check_trust(conv_id, cx);
        self.gate_composer(cx);
        cx.notify();
    }

    pub fn reload(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let read_up_to = self.timelines.get(&conv_id).and_then(|t| t.read_up_to);
        let mut fresh = Timeline::new();
        fresh.read_up_to = read_up_to;
        self.timelines.insert(conv_id, fresh);
        self.watch_scroll(conv_id, cx);
        let path = format!("/api/v1/conversations/{conv_id}/messages?limit=50");
        self.fetch_page(conv_id, path, cx, |t, rows, page| t.replace(rows, page.more_before));
    }

    pub fn mark_read(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(&conv_id) else { return };
        let Some(last) = c.last_message_id else { return };
        if c.unread == 0 && c.mentions == 0 {
            return;
        }
        (c.unread, c.mentions) = (0, 0);
        if let Some(m) = c.membership.as_mut() {
            m.last_read_id = Some(last);
        }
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
        if self.is_forum(conv_id) {
            return self.send_post(conv_id, out, cx);
        }
        let place = match self.replying.take().filter(|(m, _)| m.conversation_id == conv_id) {
            Some((m, ping)) => Place { reply_to: Some(m.id), ping: m.user_id.filter(|_| ping), ..Place::default() },
            None => Place::default(),
        };
        let mut out = out;
        out.interaction = self.as_command(&out.text);
        if let Some(rule) = self.automod_breaks(self.me.id, &out.text) {
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(out.text.clone()));
            self.error = Some(tr!(
                "Blocked by AutoMod ({rule}): your message wasn't sent. It is copied, to change and send again.",
                rule = rule
            ));
            cx.notify();
            return;
        }
        self.note_sent(conv_id, cx);
        self.send_to(conv_id, out, place, cx);
    }

    /// Who `@handle` and `#channel` name, for turning them into mentions.
    pub fn name_maps(&self) -> (HashMap<String, i64>, HashMap<String, i64>) {
        let handles = self.users.values().map(|u| (u.handle.clone(), u.id)).collect();
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.name.clone(), c.id)).collect();
        (handles, channels)
    }

    fn listen(
        &mut self,
        said: tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let client = self.client.clone();
        cx.background_spawn(io(socket::run(client, tx, said))).detach();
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

    /// Back to the conversations, from a click on this server in the rail:
    /// settings, the status dialog, a popover, the menu at your name and the
    /// picture viewer all close.
    pub fn back_to_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popover.is_some() {
            self.close_popover(cx);
        }
        (self.me_menu, self.viewer) = (None, None);
        if self.overlay.is_some() {
            self.close_overlay(window, cx);
        }
        cx.notify();
    }

    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_at(crate::settings::Section::Profile, window, cx);
    }

    /// Account or Server settings, whichever has `section`.
    pub fn open_settings_at(&mut self, section: crate::settings::Section, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_with(move |_| section, window, cx);
    }

    /// Server settings, at the first section you may open.
    pub fn open_server_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_with(Settings::first_server_section, window, cx);
    }

    fn open_settings_with(
        &mut self,
        pick: impl FnOnce(&Settings) -> crate::settings::Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (client, me) = (self.client.clone(), self.me.clone());
        let name = crate::servers::label(&self.server, self.client.server());
        let view = cx.new(|cx| Settings::new(client, name, me, window, cx));
        let own = self.server.name.clone();
        let (people, can_roles) = (self.users.values().cloned().collect(), self.can(None, "manage_roles"));
        let perms = self.my_perms.unwrap_or_default();
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.id, c.name.clone())).collect();
        view.update(cx, |s, cx| {
            s.server_name_is(&own, window, cx);
            (s.people, s.can_roles) = (people, can_roles);
            s.moderation.perms = perms;
            s.channels = channels;
            let section = pick(s);
            s.open_section(section, window, cx);
        });
        self.show_account_view(view, window, cx);
    }

    /// Your account as the server now keeps it.
    pub fn take_me(&mut self, user: User, cx: &mut Context<Self>) {
        let user = self.take_user(user, cx);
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
                this.take_me((**user).clone(), cx);
                cx.notify();
            }
            SettingsEvent::ListKey(listk) => cx.emit(HomeKey(listk.clone())),
            SettingsEvent::Server(server) => this.take_server((**server).clone(), cx),
            SettingsEvent::ViewAs(role) => {
                this.close_overlay(window, cx);
                this.view_as(Some(*role), cx);
            }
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

    /// A new channel, in `category` if one is given.
    pub fn open_new_channel_in(&mut self, category: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let view = cx.new(|cx| NewChannel::new(client, category, window, cx));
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
