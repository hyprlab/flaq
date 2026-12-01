//! Reactions: the chips under a message, each an emoji and how many chose
//! it, yours outlined in the accent; a click on one adds yours or takes it
//! back, and the toolbar's React opens the emoji picker. The server tells
//! every member's app, this one included, so the chips change from the
//! socket's events (reaction.added, reaction.removed).

use flaq_core::conversation;
use flaq_core::models::{Message, Reaction};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, FontWeight, Window, div};
use serde_json::Value;

use crate::composer::Composer;
use crate::emoji::glyph;
use crate::emoji_picker::{EmojiPicker, Picked};
use crate::io::io;
use crate::palette::Palette;
use crate::workspace::Workspace;
use crate::zoom::px;

/// A reaction's emoji: the character, or a custom one's picture (`:name:`),
/// or its name while the app doesn't know it.
fn face(ws: &Workspace, emoji: &str, cx: &gpui_kit::App) -> Div {
    let name = emoji.strip_prefix(':').and_then(|e| e.strip_suffix(':'));
    match name.map(|n| ws.custom_emoji.get(n)) {
        Some(Some(url)) => crate::emoji::custom(url, 18., cx),
        Some(None) => div().text_size(px(13.)).child(emoji.to_owned()),
        None => glyph(emoji.to_owned(), 16.),
    }
}

pub fn chips(ws: &Workspace, m: &Message, p: &Palette, cx: &gpui_kit::App) -> Option<Div> {
    if m.reactions.is_empty() || m.deleted {
        return None;
    }
    let me = ws.me.id;
    let chips = m.reactions.iter().map(|r| {
        let mine = r.user_ids.contains(&me);
        let (weak, id, emoji) = (ws.weak.clone(), m.id, r.emoji.clone());
        let who: Vec<String> = r.user_ids.iter().filter_map(|u| ws.user(*u)).map(|u| u.display_name.clone()).collect();
        let tip = tr!("{names} reacted with {emoji}", names = who.join(", "), emoji = r.emoji);
        div()
            .id(gpui_kit::ElementId::Name(format!("reaction-{id}-{}", r.emoji).into()))
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(26.))
            .px(px(8.))
            .rounded_full()
            .border_1()
            .border_color(if mine { p.accent } else { p.line })
            .bg(if mine { p.wash } else { p.surface })
            .cursor_pointer()
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |ws, cx| ws.react(id, &emoji, !mine, cx));
            })
            .child(face(ws, &r.emoji, cx))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if mine { p.mention_ink } else { p.muted })
                    .child(r.count.to_string()),
            )
    });
    Some(div().flex().flex_wrap().gap(px(5.)).mt(px(5.)).children(chips))
}

/// `reaction.added` or `.removed`: someone's emoji on a message, changed.
fn apply(reactions: &mut Vec<Reaction>, emoji: &str, user: i64, added: bool) {
    match reactions.iter().position(|r| r.emoji == emoji) {
        Some(i) => {
            let r = &mut reactions[i];
            r.user_ids.retain(|u| *u != user);
            if added {
                r.user_ids.push(user);
            }
            r.count = r.user_ids.len() as i64;
            if r.count == 0 {
                reactions.remove(i);
            }
        }
        None if added => reactions.push(Reaction { emoji: emoji.to_owned(), count: 1, user_ids: vec![user] }),
        None => {}
    }
}

impl Workspace {
    pub fn react(&mut self, message_id: i64, emoji: &str, on: bool, cx: &mut Context<Self>) {
        let (client, emoji) = (self.client.clone(), emoji.to_owned());
        cx.spawn(async move |this, cx| {
            let done = io(async move { conversation::react(&client, message_id, &emoji, on).await }).await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The server's own emoji, by name, for the picker.
    fn custom_choices(&self) -> Vec<(String, String)> {
        let mut out: Vec<_> = self.custom_emoji.iter().map(|(n, u)| (n.clone(), u.clone())).collect();
        out.sort();
        out
    }

    pub fn open_reactions(&mut self, m: Message, window: &mut Window, cx: &mut Context<Self>) {
        let custom = self.custom_choices();
        let view = cx.new(|cx| EmojiPicker::new(tr!("Add a reaction"), custom, window, cx));
        let (id, mine): (i64, Vec<String>) =
            (m.id, m.reactions.iter().filter(|r| r.user_ids.contains(&self.me.id)).map(|r| r.emoji.clone()).collect());
        let picked = cx.subscribe_in(&view, window, move |this, _, ev: &Picked, window, cx| {
            this.react(id, &ev.0, !mine.contains(&ev.0), cx);
            this.close_overlay(window, cx);
        });
        picked.detach();
        self.show_dialog(view, window, cx);
    }

    /// The composer's emoji button: the picker, then the emoji at its cursor.
    pub fn pick_emoji_for(&mut self, composer: Entity<Composer>, window: &mut Window, cx: &mut Context<Self>) {
        let custom = self.custom_choices();
        let view = cx.new(|cx| EmojiPicker::new(tr!("Insert an emoji"), custom, window, cx));
        let picked = cx.subscribe_in(&view, window, move |this, _, ev: &Picked, window, cx| {
            this.close_overlay(window, cx);
            composer.update(cx, |c, cx| c.insert(&ev.0, window, cx));
        });
        picked.detach();
        self.show_dialog(view, window, cx);
    }

    /// A reaction event from the socket, applied wherever the message shows.
    pub fn on_reaction(&mut self, e: &Value, added: bool) {
        let (id, user) = (e["message_id"].as_i64().unwrap_or_default(), e["user_id"].as_i64().unwrap_or_default());
        let emoji = e["emoji"].as_str().unwrap_or_default();
        let conv = e["conversation_id"].as_i64().unwrap_or_default();
        let timelines = self.timelines.get_mut(&conv).into_iter();
        let thread = self.thread.as_mut().map(|t| &mut t.timeline);
        for t in timelines.chain(thread) {
            t.update(id, |m| apply(&mut m.reactions, emoji, user, added));
        }
    }
}
