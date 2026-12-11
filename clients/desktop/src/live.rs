//! The socket's events, applied to the workspace (docs/API.md#events), and
//! the keys they call for shared (flaq_core::keyring).

use std::time::Duration;

use flaq_core::conversation::{open_all, open_body};
use flaq_core::keyring::envelope_of;
use flaq_core::models::{Conversation, Message, User};
use flaq_core::socket::Live;
use gpui_kit::{AppContext, Context};
use serde_json::Value;

use crate::io::io;
use crate::timeline::Row;
use crate::workspace::{SignedOut, Workspace};

fn parse<T: serde::de::DeserializeOwned>(v: &Value) -> Option<T> {
    serde_json::from_value(v.clone()).ok()
}

impl Workspace {
    pub fn on_live(&mut self, live: Live, cx: &mut Context<Self>) {
        match live {
            Live::Connected { again } => {
                self.connected = true;
                if again {
                    self.catch_up(cx);
                }
                self.share_soon(cx);
                self.publish_kem(cx);
            }
            Live::Disconnected => self.connected = false,
            Live::SignedOut => cx.emit(SignedOut),
            Live::Event(event) => self.on_event(&event, cx),
        }
        cx.notify();
    }

    fn on_event(&mut self, e: &Value, cx: &mut Context<Self>) {
        let id = |key: &str| e[key].as_i64().unwrap_or_default();
        match e["type"].as_str().unwrap_or_default() {
            "message.new" | "message.updated" => {
                if let Some(m) = parse::<Message>(&e["message"]) {
                    self.take_message(m, e["type"] == "message.new", cx);
                }
            }
            "conversation.added" | "conversation.updated" => {
                if let Some(c) = parse::<Conversation>(&e["conversation"]) {
                    self.take_conversation(c);
                }
            }
            "call.updated" => self.on_call_updated(id("conversation_id"), parse(&e["call"]), cx),
            "call.key" => self.on_call_key(e, cx),
            "call.move" => self.join_call(id("conversation_id"), cx),
            "call.sound" => self.on_call_sound(e, cx),
            "soundboard.changed" => self.load_soundboard(cx),
            "conversation.removed" => {
                self.convs.remove(&id("conversation_id"));
            }
            "conversation.read" => self.on_read(id("conversation_id"), e["last_read_id"].as_i64()),
            "saved" => {
                if e["saved"].as_bool().unwrap_or_default() {
                    self.saved.insert(id("message_id"));
                } else {
                    self.saved.remove(&id("message_id"));
                }
            }
            "presence" => {
                let said = e["status"].as_str().or(e["presence"].as_str()).unwrap_or_default();
                match crate::presence::Shown::parse(said) {
                    crate::presence::Shown::Offline => self.presence.remove(&id("user_id")),
                    shown => self.presence.insert(id("user_id"), shown),
                };
            }
            "user.updated" => {
                if let Some(u) = parse::<User>(&e["user"]) {
                    let u = self.take_user(u, cx);
                    self.keyring.forget_person(u.id);
                    if u.id == self.me.id {
                        self.me = u.clone();
                    }
                    self.users.insert(u.id, u);
                }
            }
            "keys.added" => {
                if let Some((conv, epoch, env)) = envelope_of(e) {
                    self.keyring.add_envelope(conv, epoch, env);
                    self.reopen_locked(conv, cx);
                }
            }
            "reaction.added" | "reaction.removed" => self.on_reaction(e, e["type"] == "reaction.added"),
            "typing" => self.on_typing(e, cx),
            "emoji.changed" => self.reload_custom_emoji(cx),
            "stickers.changed" => self.reload_stickers(cx),
            "layout.changed" => self.reload_layout(cx),
            "roles.changed" => self.reload_roles(cx),
            "relationship.changed" | "note.changed" => self.on_relation(e),
            "event.changed" => self.load_events(cx),
            "commands.changed" => self.reload_commands(cx),
            "event.started" => self.event_started(e["title"].as_str().unwrap_or_default()),
            "automod.changed" | "community.changed" => self.reload_community(cx),
            "server.updated" => {
                if let Some(server) = parse(&e["server"]) {
                    self.take_server(server, cx);
                }
            }
            "keys.needed" => self.share_soon(cx),
            "conversation.epoch" => self.keyring.note_epoch(id("conversation_id"), id("epoch")),
            "conversation.rotate" => self.keyring.note_rotate(id("conversation_id")),
            _ => {}
        }
    }

    /// A new or changed message: opened, then put in its place: the
    /// conversation, unless it is a reply kept to its thread, and the thread
    /// open beside it, if it belongs there.
    fn take_message(&mut self, m: Message, new: bool, cx: &mut Context<Self>) {
        // A webhook's message the server sealed: an event carries no one's
        // key to it, so it is fetched again with this reader's.
        if flaq_core::conversation::webhook_needs_key(&self.keyring, &m) {
            let client = self.client.clone();
            cx.spawn(async move |this, cx| {
                let full = io(async move { flaq_core::conversation::message(&client, m.id).await }).await;
                let _ = this.update(cx, |this, cx| this.take_message_now(full.unwrap_or(m), new, cx));
            })
            .detach();
            return;
        }
        self.take_message_now(m, new, cx);
    }

    fn take_message_now(&mut self, m: Message, new: bool, cx: &mut Context<Self>) {
        let in_conv = m.thread_id.is_none() || m.broadcast;
        // A reply elsewhere is opened only to say it arrived, if it should.
        if !in_conv && !self.in_open_thread(&m) && !new {
            return;
        }
        if new {
            self.stopped_typing(&m);
        }
        self.seal_webhooks([&m]);
        if new && in_conv {
            self.count_new(&m);
        }
        let keyring = self.keyring.clone();
        cx.spawn(async move |this, cx| {
            let body = io(async move {
                let body = open_body(&keyring, &m).await;
                (m, body)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let (m, body) = body;
                if new {
                    this.notify(&m, &body, cx);
                }
                this.note_threads([&m], cx);
                if this.in_open_thread(&m)
                    && let Some(thread) = this.thread.as_mut()
                {
                    thread.timeline.upsert(Row::new(m.clone(), body.clone()));
                }
                if m.thread_id.is_none() && this.is_forum(m.conversation_id) {
                    this.take_post(Row::new(m.clone(), body.clone()));
                }
                if in_conv && let Some(t) = this.timelines.get_mut(&m.conversation_id) {
                    t.upsert(Row::new(m, body));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The thread open beside the conversation: its first message, or a reply.
    fn in_open_thread(&self, m: &Message) -> bool {
        self.thread.as_ref().is_some_and(|t| m.id == t.root_id || m.thread_id == Some(t.root_id))
    }

    fn count_new(&mut self, m: &Message) {
        let (me, active) = (self.me.id, self.active);
        let Some(c) = self.convs.get_mut(&m.conversation_id) else { return };
        c.last_message_id = Some(m.id);
        c.last_message_at = Some(m.created_at.clone());
        if m.user_id == Some(me) || active == Some(m.conversation_id) {
            return;
        }
        c.unread += 1;
        if m.mentions.contains(&me) || !c.is_channel() {
            c.mentions += 1;
        }
    }

    /// Read somewhere, maybe on another device: all of it, or back to a
    /// message marked unread.
    fn on_read(&mut self, conv_id: i64, last_read: Option<i64>) {
        let Some(c) = self.convs.get_mut(&conv_id) else { return };
        if let (Some(m), Some(read)) = (c.membership.as_mut(), last_read) {
            m.last_read_id = Some(read);
        }
        let all = match (last_read, c.last_message_id) {
            (Some(read), Some(last)) => read >= last,
            _ => true,
        };
        if all {
            (c.unread, c.mentions) = (0, 0);
        } else {
            c.unread = c.unread.max(1);
        }
    }

    /// Keys arrived: open what was waiting for them.
    fn reopen_locked(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let in_thread = self.thread.as_ref().filter(|t| t.conv_id == conv_id).map(|t| t.timeline.locked_messages());
        let in_conv = self.timelines.get(&conv_id).map(|t| t.locked_messages());
        let locked: Vec<Message> = in_conv.into_iter().chain(in_thread).flatten().collect();
        if locked.is_empty() {
            return;
        }
        let keyring = self.keyring.clone();
        cx.spawn(async move |this, cx| {
            let opened = io(async move {
                let bodies = open_all(&keyring, &locked).await;
                locked.into_iter().zip(bodies).collect::<Vec<_>>()
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                for (m, body) in opened {
                    if this.in_open_thread(&m)
                        && let Some(thread) = this.thread.as_mut()
                    {
                        thread.timeline.upsert(Row::new(m.clone(), body.clone()));
                    }
                    if (m.thread_id.is_none() || m.broadcast)
                        && let Some(t) = this.timelines.get_mut(&conv_id)
                    {
                        t.upsert(Row::new(m, body));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Many apps hear the same nudge: a random pause spreads their answers.
    fn share_soon(&mut self, cx: &mut Context<Self>) {
        let keyring = self.keyring.clone();
        let pause = Duration::from_millis(800 + u64::from(chrono::Local::now().timestamp_subsec_millis() % 2500));
        cx.background_spawn(io(async move {
            tokio::time::sleep(pause).await;
            let _ = keyring.share_all().await;
        }))
        .detach();
    }

    /// The server takes this identity's ML-KEM key if it lacks it: one
    /// updated since, or another home's account (flaq_core's `publish_kem`).
    /// Each connect, so a server updated while the app is open learns it on
    /// the reconnect after its restart.
    fn publish_kem(&mut self, cx: &mut Context<Self>) {
        let keyring = self.keyring.clone();
        cx.background_spawn(io(async move { keyring.publish_kem().await })).detach();
    }

    /// After a reconnect: what may have changed while away.
    fn catch_up(&mut self, cx: &mut Context<Self>) {
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let _ = keyring.load_envelopes().await;
                client.get::<flaq_core::models::Bootstrap>("/api/v1/bootstrap").await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(boot) = got {
                    this.take_bootstrap(boot, cx);
                }
                this.timelines.clear();
                if let Some(id) = this.active {
                    this.reload(id, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
