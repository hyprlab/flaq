//! Inline replies, as Discord has them: the bar over the composer while
//! answering a message (with whether to mention its author), and the line
//! above a reply naming what it answers, which jumps there on a click.

use flaq_core::conversation::Body;
use flaq_core::markup::{Atom, Block};
use flaq_core::models::Message;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, Stateful, div};

use crate::palette::Palette;
use crate::ui::{avatar, clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// A message's first line as plain words, its marks left out.
fn first_words(blocks: &[Block]) -> String {
    let spans = blocks.iter().find_map(|b| match b {
        Block::Line(l) | Block::Heading(_, l) | Block::Subtext(l) | Block::Item { line: l, .. } => Some(l),
        Block::Quote(lines) => lines.first(),
        _ => None,
    });
    let words = spans.into_iter().flatten().map(|s| match &s.atom {
        Atom::Text(t) | Atom::Code(t) | Atom::Link(t) => t.clone(),
        Atom::Masked { label, .. } => label.clone(),
        Atom::Emoji(name) => format!(":{name}:"),
        _ => String::new(),
    });
    words.collect::<String>().chars().take(120).collect()
}

/// The first line of a message, as a reply's line or bar quotes it.
pub fn excerpt(ws: &Workspace, id: i64) -> Option<String> {
    let row = ws.row_of(id)?;
    match &row.body {
        Body::Text { sticker: Some(s), .. } => Some(tr!("Sticker: {name}", name = s.name)),
        Body::Text { files, .. } => {
            let line = first_words(&row.blocks);
            Some(if line.is_empty() && !files.is_empty() { tr!("Click to see the attachment") } else { line })
        }
        Body::Deleted => Some(tr!("The original message was deleted.")),
        _ => None,
    }
}

impl Workspace {
    /// Over the composer while answering a message.
    pub fn reply_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let (m, ping) = self.replying.as_ref()?;
        let name = m.user_id.and_then(|id| self.user(id)).map_or_else(|| tr!("someone"), |u| u.display_name.clone());
        let mine = m.user_id == Some(self.me.id);
        let toggle = (!mine).then(|| {
            clickable(div().id("reply-ping"), p.hover)
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(7.))
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(if *ping { p.accent } else { p.faint })
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some((_, ping)) = this.replying.as_mut() {
                        *ping = !*ping;
                    }
                    cx.notify();
                }))
                .child(icon("at", 14., if *ping { p.accent } else { p.faint }))
                .child(if *ping { tr!("On") } else { tr!("Off") })
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .py(px(7.))
                .mb(px(-6.))
                .pb(px(13.))
                .rounded_t(px(14.))
                .bg(p.panel)
                .border_1()
                .border_color(p.line)
                .text_size(px(13.))
                .text_color(p.muted)
                .child(div().flex_1().min_w_0().truncate().child(tr!("Replying to {name}", name = name)))
                .children(toggle)
                .child(
                    clickable(div().id("reply-cancel"), p.hover)
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.replying = None;
                            cx.notify();
                        }))
                        .child(icon("close", 14., p.muted)),
                ),
        )
    }
}

/// Above a reply: who and what it answers, jumping there on a click.
pub fn reply_line(ws: &Workspace, m: &Message, p: &Palette, cx: &App) -> Option<Stateful<Div>> {
    let answered = m.reply_to?;
    let original = ws.row_of(answered).map(|r| r.m.clone());
    let author = original.as_ref().and_then(|o| o.user_id);
    let name = author.and_then(|id| ws.user(id)).map(|u| u.display_name.clone());
    let text = excerpt(ws, answered).unwrap_or_else(|| tr!("Click to see the original message"));
    let (conv, weak) = (m.conversation_id, ws.weak.clone());
    Some(
        div()
            .id(("replied", m.id as u64))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(18.))
            .pb(px(2.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(p.muted)
            .on_click(move |_, window, cx| {
                let _ = weak.update(cx, |ws, cx| ws.jump_to(conv, answered, window, cx));
            })
            .child(
                div()
                    .w(px(28.))
                    .h(px(10.))
                    .mt(px(8.))
                    .border_t_2()
                    .border_l_2()
                    .border_color(p.line_strong)
                    .rounded_tl(px(6.)),
            )
            .children(author.map(|id| avatar(ws.user(id), id, 16., cx)))
            .children(name.map(|n| {
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(author.and_then(|id| ws.name_color(id)).unwrap_or(p.ink))
                    .child(format!("@{n}"))
            }))
            .child(div().min_w_0().truncate().child(text)),
    )
}
