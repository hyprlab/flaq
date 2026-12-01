//! Desktop notifications for new messages, by the person's level and each
//! conversation's (flaq_core::notify): not while the window is in front with
//! that conversation on screen, never for your own, and not while
//! notifications are paused. The text is the message's, opened here; the
//! server never sees it. On Windows they are GPUI's toasts, under the app's
//! own identity, and a click opens the conversation.

use flaq_core::conversation::Body;
use flaq_core::models::Message;
use flaq_core::notify::{Seen, level, wanted};
use flaq_core::outgoing::editable;
use gpui_kit::{Context, SystemNotification, Window};

use crate::app::{FlaqApp, State};
use crate::time;
use crate::workspace::Workspace;

/// Longest a notification's text runs before it is cut.
const LONGEST: usize = 180;

impl Workspace {
    /// Whether this message is worth telling the person about now.
    fn should_notify(&self, m: &Message, text: &str) -> bool {
        let me = self.me.id;
        let Some(conv) = self.convs.get(&m.conversation_id) else { return false };
        if m.user_id == Some(me) || m.kind == "system" {
            return false;
        }
        let looking = self.window_active
            && self.view.is_none()
            && (self.active == Some(m.conversation_id) && m.thread_id.is_none()
                || self.thread.as_ref().is_some_and(|t| m.thread_id == Some(t.root_id)));
        if looking {
            return false;
        }
        let paused = self.me.presence.as_deref() == Some("dnd")
            || self.me.dnd_until.as_deref().and_then(time::parse).is_some_and(|t| t > chrono::Local::now());
        let membership = conv.membership.as_ref();
        let person = self.me.notify.as_deref().unwrap_or("all");
        let lvl = level(person, membership.map_or("", |m| m.notify.as_str()));
        let seen = Seen {
            named: text.contains(&format!("<@{me}>")),
            called: m.mention_all.is_some(),
            direct: !conv.is_channel(),
            reply: m.thread_id.is_some() && !m.broadcast,
            following: m.thread_id.is_some_and(|root| self.takes_part_in(m.conversation_id, root)),
        };
        wanted(lvl, membership.is_some_and(|m| m.muted), paused, seen)
    }

    /// You started the thread, or have replied in it, as far as this app knows.
    fn takes_part_in(&self, conv_id: i64, root: i64) -> bool {
        let me = self.me.id;
        let rows = self.timelines.get(&conv_id).map(|t| t.rows.as_slice()).unwrap_or_default();
        rows.iter().any(|r| r.m.id == root && (r.m.user_id == Some(me) || r.m.reply_user_ids.contains(&me)))
    }

    /// Shows a notification for a new message, if it is wanted.
    pub fn notify(&mut self, m: &Message, body: &Body, cx: &mut Context<Self>) {
        let Body::Text { text, files, .. } = body else { return };
        if !self.should_notify(m, text) {
            return;
        }
        let Some(conv) = self.convs.get(&m.conversation_id) else { return };
        let sender = m.user_id.and_then(|id| self.user(id)).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let title = if conv.is_channel() { format!("#{}", conv.name) } else { self.title(conv) };
        let names = self.users.values().map(|u| (u.id, u.display_name.clone())).collect();
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.id, c.name.clone())).collect();
        let mut said = editable(text, &names, &channels);
        if said.trim().is_empty() && !files.is_empty() {
            said = trn!("Shared a file", "Shared {n} files", files.len());
        }
        if said.chars().count() > LONGEST {
            said = said.chars().take(LONGEST).collect::<String>() + "…";
        }
        let many = conv.is_channel() || conv.kind == "group";
        // Translators: a notification's text, in a conversation of more than two: who said what.
        let shown = if many { tr!("{name}: {message}", name = sender, message = said) } else { said };
        if cfg!(target_os = "windows") {
            let tag = format!("{}#{}#{}", self.client.server(), m.conversation_id, m.id).into();
            cx.show_system_notification(SystemNotification {
                tag,
                title: title.into(),
                body: shown.into(),
                actions: vec![],
            });
            return;
        }
        // notify-rust blocks on its D-Bus call, which stalls inside GPUI's
        // executor: a thread of its own.
        std::thread::spawn(move || {
            let shown = notify_rust::Notification::new()
                .appname("Flaq")
                .icon("org.hyprlab.Flaq")
                .summary(&title)
                .body(&shown)
                .show();
            if let Err(err) = shown {
                eprintln!("flaq: couldn't show a notification: {err}");
            }
        });
    }
}

impl FlaqApp {
    /// A click on one of the app's toasts brings the window forward on that
    /// server and conversation (the tag is `server#conversation#message`).
    pub fn open_notified(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (app, handle) = (cx.entity().downgrade(), window.window_handle());
        cx.on_system_notification_response(move |response, cx| {
            let mut parts = response.tag.rsplitn(3, '#').skip(1);
            let (Some(conv), Some(server)) = (parts.next(), parts.next()) else { return };
            let Ok(conv_id) = conv.parse::<i64>() else { return };
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                let _ = app.update(cx, |app, cx| {
                    let Some(ix) = app.accounts.iter().position(|a| a.server == server) else { return };
                    app.select(ix, cx);
                    if let State::Ready(ws) = &app.accounts[ix].state {
                        ws.clone().update(cx, |ws, cx| ws.open(conv_id, window, cx));
                    }
                });
            });
        });
    }
}
