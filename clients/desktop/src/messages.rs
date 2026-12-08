//! One message as Flaq draws it: the face
//! and name unless it continues the one before, the time, the text, and a
//! thread's summary; with a day divider where the day changes, and a
//! toolbar under the pointer (msgbar.rs).

use flaq_core::conversation::Body;
use flaq_core::system_line;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, MouseButton, div, relative, rgb};

use crate::motion::{SMOOTH, arrive};
use crate::msgbar::toolbar;
use crate::palette::{Palette, palette};
use crate::rich::{Names, body};
use crate::time;
use crate::timeline::{Row, Timeline};
use crate::ui::avatar;
use crate::workspace::Workspace;
use crate::zoom::px;

/// How long after a message arrives it may still ease in, when first drawn.
const FRESH: std::time::Duration = std::time::Duration::from_secs(2);

fn day_divider(p: &Palette, label: String) -> Div {
    div()
        .relative()
        .flex()
        .justify_center()
        .mt(px(14.))
        .mb(px(4.))
        .child(div().absolute().left_0().right_0().top(relative(0.5)).h(px(1.)).bg(p.line))
        .child(
            div()
                .relative()
                .px(px(12.))
                .py(px(3.))
                .rounded_full()
                .bg(p.chat)
                .border_1()
                .border_color(p.line)
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.muted)
                .child(label),
        )
}

/// What stands in for text the app can't show.
fn stand_in(p: &Palette, text: String) -> Div {
    div().text_size(px(15.)).line_height(px(22.5)).italic().text_color(p.faint).child(text)
}

fn has_spoiler(blocks: &[flaq_core::markup::Block]) -> bool {
    use flaq_core::markup::Block;
    let line = |l: &flaq_core::markup::Line| l.iter().any(|s| s.style.spoiler);
    blocks.iter().any(|b| match b {
        Block::Line(l) | Block::Heading(_, l) | Block::Subtext(l) => line(l),
        Block::Item { line: l, .. } => line(l),
        Block::Quote(lines) => lines.iter().any(line),
        _ => false,
    })
}

/// A message's text, or what stands in for it.
pub fn content(ws: &Workspace, row: &Row, cx: &App) -> Div {
    let p = palette(cx);
    match &row.body {
        Body::Text { poll: Some(_), .. } => div(),
        Body::Text { sticker: Some(s), .. } => crate::sticker_picker::sticker_face(ws, s, row.m.id, cx),
        // Only files: no empty line above them.
        Body::Text { text, files, .. } if text.trim().is_empty() && !files.is_empty() => div(),
        Body::Text { me, .. } => {
            let revealed = ws.revealed.contains(&row.m.id);
            let names = Names {
                users: &ws.users,
                convs: &ws.convs,
                me: ws.me.id,
                emoji: &ws.custom_emoji,
                roles: &ws.roles,
                revealed,
            };
            let text = body(format!("m{}", row.m.id), &row.blocks, &names, cx);
            let text = if *me { text.italic() } else { text };
            if revealed || !has_spoiler(&row.blocks) {
                return text;
            }
            // A click shows the message's spoilers.
            let (id, weak) = (row.m.id, ws.weak.clone());
            div().child(text.id(("spoilers", id as u64)).cursor_pointer().on_click(move |_, _, cx| {
                let _ = weak.update(cx, |ws, cx| {
                    ws.revealed.insert(id);
                    cx.notify();
                });
            }))
        }
        Body::Locked => {
            stand_in(&p, tr!("This message will appear when another member's app is online to share its key."))
        }
        Body::Broken => stand_in(&p, tr!("This message could not be verified, so it is not shown.")),
        Body::Deleted => stand_in(&p, tr!("This message was deleted.")),
        Body::System(text) => div().child(text.clone()),
    }
}

fn system_line(ws: &Workspace, row: &Row, p: &Palette) -> Div {
    let name = row.m.user_id.and_then(|id| ws.user(id)).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
    let when = time::parse(&row.m.created_at).map(|t| time::clock(&t)).unwrap_or_default();
    let channel = ws.convs.get(&row.m.conversation_id).is_some_and(|c| c.is_channel());
    let (before, after) = system_line::sentence(&row.m, channel, ws.me.id);
    div()
        .flex()
        .items_baseline()
        .gap(px(5.))
        .py(px(3.))
        .pr(px(20.))
        .pl(px(66.))
        .text_size(px(13.5))
        .text_color(p.muted)
        .children((!before.is_empty()).then(|| div().child(before)))
        .child(div().font_weight(FontWeight::BOLD).text_color(p.ink).child(name))
        .child(div().child(after))
        .child(div().ml(px(3.)).text_size(px(12.)).text_color(p.faint).child(when))
}

/// What a message says: its text, files and link previews.
pub fn said(ws: &Workspace, row: &Row, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_col()
        .child(content(ws, row, cx))
        .children(crate::message_files::files(ws, row, &p))
        .children(crate::embeds_ui::embeds(ws, row, &p, cx))
}

/// Whether a message has a thread to show: replies, or a name.
fn starts_thread(ws: &Workspace, m: &flaq_core::models::Message) -> bool {
    m.reply_count > 0 || ws.thread_name(m.id).is_some()
}

fn mentions_me(ws: &Workspace, row: &Row) -> bool {
    row.m.user_id != Some(ws.me.id) && (row.m.mentions.contains(&ws.me.id) || row.m.mention_all.is_some())
}

/// A name or picture that opens its person's profile card beside it.
fn opens_profile(ws: &Workspace, el: gpui_kit::Stateful<Div>, user_id: i64) -> gpui_kit::Stateful<Div> {
    let (weak, menu) = (ws.weak.clone(), ws.weak.clone());
    el.on_click(move |ev, window, cx| {
        let at = ev.position() + gpui_kit::point(px(12.), px(-40.));
        let _ = weak.update(cx, |ws, cx| ws.open_profile(user_id, at, false, window, cx));
    })
    .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
        cx.stop_propagation();
        let _ = menu.update(cx, |ws, cx| ws.open_member_menu(user_id, ev.position, window, cx));
    })
}

/// A blocked person's message, folded to one line that shows it on a click.
fn blocked(ws: &Workspace, m: &flaq_core::models::Message, p: &Palette, why: String) -> AnyElement {
    let (weak, id) = (ws.weak.clone(), m.id);
    div()
        .id(("blocked", m.id as u64))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(20.))
        .pl(px(66.))
        .py(px(4.))
        .text_size(px(13.5))
        .text_color(p.muted)
        .cursor_pointer()
        .on_click(move |_, _, cx| {
            let _ = weak.update(cx, |ws, cx| {
                ws.shown_blocked.insert(id);
                cx.notify();
            });
        })
        .child(crate::ui::icon("block", 15., p.muted))
        .child(why)
        .child(div().text_color(p.accent).child(tr!("Show message")))
        .into_any_element()
}

fn message(ws: &Workspace, row: &Row, continued: bool, in_thread: bool, cx: &App) -> AnyElement {
    let p = palette(cx);
    let m = &row.m;
    let sender = m.user_id.unwrap_or_default();
    // A press on a bot's button is for the bot; nothing to show.
    if let Body::Text { interaction: Some(i), .. } = &row.body
        && i.kind == "component"
    {
        return div().into_any_element();
    }
    if ws.is_blocked(sender) && !ws.shown_blocked.contains(&m.id) {
        return blocked(ws, m, &p, tr!("Blocked message"));
    }
    if let Body::Text { text, .. } = &row.body
        && !ws.shown_blocked.contains(&m.id)
        && ws.automod_breaks(sender, text).is_some()
    {
        return blocked(ws, m, &p, tr!("Blocked by AutoMod"));
    }
    let when = time::parse(&m.created_at).map(|t| time::clock(&t)).unwrap_or_default();
    let compact = crate::prefs::compact();
    let gutter = if compact {
        // Compact: no picture, every line headed by its time.
        div().w(px(56.)).flex_none().child(
            div()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .text_size(px(11.))
                .line_height(px(22.))
                .text_color(p.faint)
                .child(when.clone()),
        )
    } else if continued {
        div().w(px(36.)).flex_none().child(
            div()
                .flex()
                .justify_end()
                .whitespace_nowrap()
                .text_size(px(11.))
                .line_height(px(22.))
                .text_color(gpui_kit::transparent_black())
                .group_hover("msg", |s| s.text_color(p.faint))
                .child(when.clone()),
        )
    } else {
        let face = div().id(("face", m.id as u64)).cursor_pointer().child(avatar(ws.user(sender), sender, 36., cx));
        div().pt(px(2.)).child(opens_profile(ws, face, sender))
    };
    let head = div()
        .flex()
        .items_baseline()
        .gap(px(7.))
        .child(opens_profile(
            ws,
            div()
                .id(("author", m.id as u64))
                .cursor_pointer()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(ws.name_color(sender).unwrap_or(p.ink))
                .hover(|s| s.underline())
                .child(
                    Workspace::webhook_name(row)
                        .or_else(|| ws.user(sender).map(|u| u.display_name.clone()))
                        .unwrap_or_else(|| tr!("Someone")),
                ),
            sender,
        ))
        .when(ws.is_bot(sender), |d| d.child(crate::bots_ui::badge(&p, tr!("BOT"))))
        .when(m.webhook.is_some(), |d| d.child(crate::bots_ui::badge(&p, tr!("APP"))))
        .when(!compact, |d| d.child(div().text_size(px(12.)).text_color(p.faint).child(when)));
    let main = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .when(!continued, |d| d.child(head))
        .child(crate::forward_ui::forwarded(ws, row, said(ws, row, cx), &p))
        .when(m.edited_at.is_some() && !m.deleted, |d| {
            d.child(div().text_size(px(12.)).text_color(p.faint).child(tr!("(edited)")))
        })
        .children(crate::polls_ui::poll_card(ws, row, &p))
        .children(ws.bot_parts(row, &p))
        .children(crate::reactions::chips(ws, m, &p, cx))
        .when(starts_thread(ws, m) && !in_thread, |d| d.child(crate::threads_ui::thread_chip(ws, row, &p, cx)));
    let hover = p.msg_hover;
    let (weak, menu_for, pointer) = (ws.weak.clone(), m.clone(), ws.weak.clone());
    let id = m.id;
    let flash = ws.flash == Some(m.id);
    let replied = crate::replies::reply_line(ws, m, &p, cx);
    let mut out = div()
        .id(("msg", m.id as u64))
        .group("msg")
        .relative()
        .w_full()
        .flex()
        .flex_col()
        .px(px(20.))
        .pt(px(if continued || compact { 1. } else { 7. }))
        .pb(px(if continued || compact { 2. } else { 5. }))
        .hover(move |s| s.bg(hover))
        .when(flash, |d| d.bg(p.wash))
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            let _ = weak.update(cx, |ws, cx| ws.message_menu_at(&menu_for, ev.position, in_thread, window, cx));
        })
        .on_hover(move |over, _, cx| {
            let _ = pointer.update(cx, |ws, cx| ws.hover_message(id, *over, cx));
        })
        .children(replied)
        .child(div().flex().gap(px(10.)).w_full().child(gutter).child(main))
        .children(toolbar(ws, row, in_thread, &p));
    if mentions_me(ws, row) {
        out = out.bg(p.highlight).border_l(px(3.)).border_color(rgb(0xE6A700)).pl(px(17.));
    }
    out.into_any_element()
}

/// Row `ix` of a timeline (a conversation's, or a thread's with its first
/// message on top), with its day divider.
pub fn render_row(ws: &Workspace, t: &Timeline, ix: usize, in_thread: bool, cx: &App) -> AnyElement {
    let Some(row) = t.rows.get(ix) else { return div().into_any_element() };
    let prev = ix.checked_sub(1).and_then(|i| t.rows.get(i));
    let p = palette(cx);
    let divider = row.new_day(prev).then(|| {
        let date = time::parse(&row.m.created_at).map(|t| t.date_naive()).unwrap_or_default();
        day_divider(&p, time::day(date))
    });
    let item = if row.m.kind == "system" {
        system_line(ws, row, &p).into_any_element()
    } else {
        let continued = row.continues(prev) && divider.is_none() && !(in_thread && ix == 1);
        message(ws, row, continued, in_thread, cx)
    };
    // One that just arrived rises into place as it fades in.
    let item = match row.arrived.filter(|at| at.elapsed() < FRESH) {
        Some(_) => arrive(div().child(item), ("arrived", row.m.id as u64), 8., SMOOTH).into_any_element(),
        None => item,
    };
    // In a thread, a line under its first message counts the replies.
    let replies = (in_thread && ix == 0 && t.rows.len() > 1).then(|| {
        let n = t.rows.len() - 1;
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(20.))
            .py(px(6.))
            .text_size(px(12.5))
            .text_color(p.muted)
            .child(trn!("{n} reply", "{n} replies", n))
            .child(div().flex_1().h(px(1.)).bg(p.line))
    });
    let last = ix + 1 == t.rows.len();
    let new = (!in_thread && t.first_new(ws.me.id) == Some(row.m.id)).then(|| crate::history::new_line(&p));
    let start = (!in_thread && ix == 0 && !t.more_before).then(|| ws.beginning(row.m.conversation_id, cx)).flatten();
    div()
        .w_full()
        .flex()
        .flex_col()
        .when(ix == 0, |d| d.pt(px(12.)))
        .when(last, |d| d.pb(px(6.)))
        .children(start)
        .children(divider)
        .children(new)
        .child(item)
        .children(replies)
        .into_any_element()
}
