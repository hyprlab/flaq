//! Who is typing where: the socket's `typing` events, each shown under the
//! composer for a few seconds or until that person's message arrives, and
//! this app's own typing told to the server, at most every few seconds.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use flaq_core::models::Message;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};
use serde_json::{Value, json};

use crate::palette::Palette;
use crate::workspace::Workspace;
use crate::zoom::px;

/// A conversation, or a thread in it.
pub type Place = (i64, Option<i64>);

/// How long a `typing` event shows; apps send one every few seconds.
const SHOWN: Duration = Duration::from_secs(6);
/// The server passes on one per place every 2.5 seconds; this app sends no more.
const EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Typists {
    /// Who is typing in each place, and when they were last heard.
    heard: HashMap<Place, Vec<(i64, Instant)>>,
    /// When this app last said it was typing there.
    said: HashMap<Place, Instant>,
}

impl Workspace {
    pub fn on_typing(&mut self, e: &Value, cx: &mut Context<Self>) {
        let (Some(conv), Some(user)) = (e["conversation_id"].as_i64(), e["user_id"].as_i64()) else { return };
        if user == self.me.id {
            return;
        }
        let place = (conv, e["thread_id"].as_i64());
        let here = self.typists.heard.entry(place).or_default();
        here.retain(|(id, _)| *id != user);
        here.push((user, Instant::now()));
        // Drawn again once this one has run out, to take it away.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SHOWN).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Their message arrived, so they have stopped typing it.
    pub fn stopped_typing(&mut self, m: &Message) {
        let Some(user) = m.user_id else { return };
        if let Some(here) = self.typists.heard.get_mut(&(m.conversation_id, m.thread_id)) {
            here.retain(|(id, _)| *id != user);
        }
    }

    /// You typed in the composer of `place`.
    pub fn typed(&mut self, place: Place) {
        let now = Instant::now();
        if self.typists.said.get(&place).is_some_and(|at| now.duration_since(*at) < EVERY) {
            return;
        }
        self.typists.said.insert(place, now);
        let _ = self.say.send(json!({"type": "typing", "conversation_id": place.0, "thread_id": place.1}));
    }

    /// The names of those typing in `place` now, oldest first.
    fn typing_in(&self, place: Place) -> Vec<String> {
        let Some(here) = self.typists.heard.get(&place) else { return Vec::new() };
        here.iter()
            .filter(|(_, at)| at.elapsed() < SHOWN)
            .filter_map(|(id, _)| self.user(*id).map(|u| u.display_name.clone()))
            .collect()
    }

    /// The line under a composer: who is typing, or nothing, at one height
    /// either way so the composer doesn't move.
    pub fn typing_line(&self, place: Place, p: &Palette) -> Div {
        let names = self.typing_in(place);
        let said = match names.as_slice() {
            [] => None,
            [a] => Some(tr!("{name} is typing...", name = a)),
            [a, b] => Some(tr!("{first} and {second} are typing...", first = a, second = b)),
            [a, b, c] => Some(tr!("{first}, {second} and {third} are typing...", first = a, second = b, third = c)),
            _ => Some(tr!("Several people are typing...")),
        };
        div()
            .h(px(22.))
            .flex()
            .items_center()
            .px(px(4.))
            .text_size(px(12.5))
            .text_color(p.muted)
            .truncate()
            .children(said.map(|s| div().font_weight(FontWeight::MEDIUM).child(s)))
    }
}
