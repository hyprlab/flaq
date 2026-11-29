//! Choosing an emoji: a search box, the ones used most, and every emoji by
//! group, from the list the server checks shortcodes against
//! (server/flaq/static/emoji/emoji.json, made by tools/emoji-data.py).
//! Reacting to a message opens it.

use std::sync::LazyLock;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Subscription, Window, div, px,
    uniform_list,
};
use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::dialog::{DialogEvent, frame, keep_focus};
use crate::emoji::glyph;
use crate::palette::{Palette, palette};
use crate::ui::field;

/// [character, name, shortcodes, keywords], as emoji.json holds each.
#[derive(Deserialize)]
struct Item(String, String, Vec<String>, String);

/// [key, name, emoji]: the picker lists every group's in order.
#[derive(Deserialize)]
struct Group(IgnoredAny, IgnoredAny, Vec<Item>);

#[derive(Deserialize)]
struct Data {
    groups: Vec<Group>,
}

static DATA: LazyLock<Data> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../server/flaq/static/emoji/emoji.json")).expect("emoji.json parses")
});

/// What reactions start from, before anything has been used here.
pub const QUICK: [&str; 8] = ["👍", "❤️", "😂", "🎉", "😮", "😢", "🙏", "👀"];
const PER_ROW: usize = 9;

/// The emoji someone chose.
pub struct Picked(pub String);

pub struct EmojiPicker {
    title: String,
    query: Entity<InputState>,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<Picked> for EmojiPicker {}
impl EventEmitter<DialogEvent> for EmojiPicker {}

/// Every emoji matching `q` (by name, shortcode or keyword), or all of them.
fn matching(q: &str) -> Vec<&'static str> {
    let q = q.trim().trim_matches(':').to_lowercase();
    DATA.groups
        .iter()
        .flat_map(|g| &g.2)
        .filter(|i| q.is_empty() || i.1.contains(&q) || i.2.iter().any(|c| c.contains(&q)) || i.3.contains(&q))
        .map(|i| i.0.as_str())
        .collect()
}

impl EmojiPicker {
    /// `title`: what choosing is for ("Add a reaction").
    pub fn new(title: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search emoji")));
        let sub = cx.subscribe_in(&query, window, |this, _, ev: &InputEvent, _, cx| match ev {
            InputEvent::PressEnter { .. } => {
                let q = this.query.read(cx).value().to_string();
                if let Some(first) = matching(&q).first() {
                    cx.emit(Picked((*first).to_owned()));
                }
            }
            _ => cx.notify(),
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        Self { title, query, focus: cx.focus_handle(), _sub: sub }
    }
}

fn cell(p: &Palette, emoji: &'static str, picker: gpui_kit::WeakEntity<EmojiPicker>) -> impl IntoElement {
    let hover = p.hover;
    div()
        .id(emoji)
        .size(px(44.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(move |_, _, cx: &mut App| {
            let _ = picker.update(cx, |_, cx| cx.emit(Picked(emoji.to_owned())));
        })
        .child(glyph(emoji, 26.))
}

impl Render for EmojiPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let q = self.query.read(cx).value().to_string();
        let found = matching(&q);
        let weak = cx.entity().downgrade();
        let quick = q.trim().is_empty().then(|| {
            div()
                .flex()
                .flex_wrap()
                .pb(px(8.))
                .mb(px(8.))
                .border_b_1()
                .border_color(p.line)
                .children(QUICK.map(|e| cell(&p, e, weak.clone())))
        });
        let rows = found.len().div_ceil(PER_ROW);
        let grid_weak = weak.clone();
        let grid = uniform_list("emoji-grid", rows, move |range, _, cx| {
            let p = palette(cx);
            range
                .map(|r| {
                    let row = &found[r * PER_ROW..((r + 1) * PER_ROW).min(found.len())];
                    div().flex().children(row.iter().map(|e| cell(&p, e, grid_weak.clone())))
                })
                .collect::<Vec<Div>>()
        })
        .h(px(300.));
        let empty = (rows == 0).then(|| {
            div()
                .py(px(20.))
                .text_size(px(14.))
                .text_color(p.muted)
                .font_weight(FontWeight::MEDIUM)
                .child(tr!("No emoji match that."))
        });
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(DialogEvent::Close));
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(&p, tr!("Emoji"), &self.query))
            .children(quick)
            .children(empty)
            .child(grid);
        frame(&p, self.title.clone(), &self.focus, close, body)
    }
}
