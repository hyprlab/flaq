//! Bots and webhooks in the conversation (flaq_core's `bots`): a BOT badge
//! by a bot's name, a webhook's message under its own name, sealed by the
//! first member's app to see it and marked as such, a bot's buttons (a press goes to the bot alone,
//! sealed), "Only you can see this" under an ephemeral reply, and slash
//! commands offered in the composer and sent as sealed invocations.

use flaq_core::bots::{self, AppCommand, Component};
use std::collections::BTreeSet;
use std::sync::Mutex;

use flaq_core::conversation::{self, Body, Outgoing, Place};
use flaq_core::models::Message;
use gpui_kit::prelude::*;
use gpui_kit::{Div, FontWeight, Hsla, div};

use crate::composer_suggest::Suggestion;
use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::icon;
use crate::workspace::Workspace;
use crate::zoom::px;

/// The small badge beside a bot's or an app's name.
pub fn badge(p: &Palette, text: String) -> Div {
    div()
        .px(px(5.))
        .h(px(16.))
        .flex()
        .items_center()
        .rounded(px(4.))
        .bg(p.accent_fill)
        .text_color(p.accent_ink)
        .text_size(px(10.5))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

impl Workspace {
    pub fn reload_commands(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(list) = crate::io::io(async move { bots::commands(&client).await }).await {
                let _ = this.update(cx, |this, cx| {
                    this.app_commands = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Webhook messages the server sealed for the members (or, from before,
    /// kept in plain), sealed again by this app under the conversation's
    /// key; the server then drops its copy. Each is tried once: another
    /// member's app may have sealed it first.
    pub fn seal_webhooks<'a>(&self, messages: impl IntoIterator<Item = &'a Message>) {
        static TRIED: Mutex<BTreeSet<i64>> = Mutex::new(BTreeSet::new());
        let plain: Vec<Message> = messages
            .into_iter()
            .filter(|m| m.kind == "webhook" && m.cipher.is_none() && !m.deleted)
            .filter(|m| !conversation::webhook_needs_key(&self.keyring, m))
            .filter(|m| TRIED.lock().map(|mut t| t.insert(m.id)).unwrap_or(false))
            .cloned()
            .collect();
        if plain.is_empty() {
            return;
        }
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        crate::io::spawn(async move {
            for m in plain {
                let _ = conversation::seal_webhook(&client, &keyring, &m).await;
            }
        });
    }

    pub fn is_bot(&self, user_id: i64) -> bool {
        self.user(user_id).is_some_and(|u| u.is_bot)
    }

    /// A webhook message's name, for its head.
    pub fn webhook_name(row: &Row) -> Option<String> {
        row.m.webhook.as_ref()?["webhook"]["name"].as_str().map(str::to_owned)
    }

    /// The commands offered after `/`, as the bots registered them.
    pub fn command_suggestions(&self, q: &str) -> Vec<Suggestion> {
        self.app_commands
            .iter()
            .filter(|c| c.name.starts_with(q))
            .map(|c| {
                let bot = self.user(c.bot_id).map(|u| u.display_name.clone()).unwrap_or_default();
                let args: Vec<String> = c
                    .options
                    .iter()
                    .map(|o| if o.required { o.name.clone() } else { format!("[{}]", o.name) })
                    .collect();
                let about = if c.description.is_empty() { bot } else { format!("{} · {bot}", c.description) };
                Suggestion {
                    label: format!("/{} {}", c.name, args.join(" ")).trim().to_owned(),
                    detail: about,
                    insert: format!("/{}", c.name),
                    icon: Some("code"),
                    emoji: None,
                    picture: None,
                    color: None,
                }
            })
            .collect()
    }

    /// `/name rest` naming a bot's command: the invocation to seal with it.
    pub fn as_command(&self, text: &str) -> Option<bots::Interaction> {
        let rest = text.strip_prefix('/')?;
        let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let cmd: &AppCommand = self.app_commands.iter().find(|c| c.name == name)?;
        Some(bots::invocation(cmd, args))
    }

    /// A press on a bot's button: sealed, to the bot alone.
    /// `on`: the message's conversation, its id, and its bot.
    fn press(&mut self, on: (i64, i64, i64), c: &Component, cx: &mut gpui_kit::Context<Self>) {
        if c.style == "link" {
            cx.open_url(&c.url);
            return;
        }
        let (conv_id, message_id, bot) = on;
        let out = Outgoing {
            interaction: Some(bots::press(bot, message_id, &c.custom_id)),
            visible_to: Some(bot),
            ..Outgoing::default()
        };
        self.send_to(conv_id, out, Place::default(), cx);
    }

    /// Under a bot's message: its buttons, and for an ephemeral reply who sees it.
    pub fn bot_parts(&self, row: &Row, p: &Palette) -> Option<Div> {
        let Body::Text { components, .. } = &row.body else { return None };
        let ephemeral = row.m.visible_to.is_some() && self.is_bot(row.m.user_id.unwrap_or_default());
        let hook = row.m.webhook.is_some();
        let sealer =
            row.m.sealed_by.map(|id| self.user(id).map(|u| u.display_name.clone()).unwrap_or_else(|| tr!("Someone")));
        let server_sealed = row.m.webhook.as_ref().is_some_and(|w| w.get("sealed").is_some());
        if components.is_empty() && !ephemeral && !hook {
            return None;
        }
        let buttons = components.iter().enumerate().map(|(ix, c)| {
            let (fill, ink): (Hsla, Hsla) = match c.style.as_str() {
                "primary" => (p.accent_fill, p.accent_ink),
                "danger" => (p.danger, gpui_kit::white()),
                _ => (p.field, p.ink),
            };
            let on = (row.m.conversation_id, row.m.id, row.m.user_id.unwrap_or_default());
            let (weak, c) = (self.weak.clone(), c.clone());
            div()
                .id(("bot-button", (on.1 as u64) << 8 | ix as u64))
                .px(px(14.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(fill)
                .text_color(ink)
                .text_size(px(13.5))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .flex()
                .items_center()
                .gap(px(6.))
                .child(c.label.clone())
                .when(c.style == "link", |d| d.child(icon("external", 13., ink)))
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |ws, cx| ws.press(on, &c, cx));
                })
        });
        let note = |glyph: &'static str, text: String| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(p.faint)
                .child(icon(glyph, 13., p.faint))
                .child(text)
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .mt(px(6.))
                .when(!components.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(8.)).children(buttons)))
                .when(ephemeral, |d| d.child(note("eye", tr!("Only you can see this"))))
                .when(hook, |d| {
                    d.child(match sealer {
                        Some(name) => note(
                            "lock",
                            tr!(
                                "Sent by a webhook: the server read it once as it arrived, then {name}'s app sealed it",
                                name = name
                            ),
                        ),
                        None if server_sealed => {
                            note("lock", tr!("Sent by a webhook: the server read it once as it arrived and sealed it"))
                        }
                        None => note("lock", tr!("Not end-to-end encrypted: sent by a webhook")),
                    })
                }),
        )
    }
}
