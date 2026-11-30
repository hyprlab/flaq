//! One message as Flaq draws it: the face
//! and name unless it continues the one before, the time, the text, and a
//! thread's summary; with a day divider where the day changes, and a
//! toolbar under the pointer (msgbar.rs).

use flaq_core::conversation::Body;
use flaq_core::system_line;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, MouseButton, Stateful, div, px, relative, rgb};

use crate::msgbar::toolbar;
use crate::palette::{Palette, palette};
use crate::rich::{Names, body};
use crate::time;
use crate::timeline::{Row, Timeline};
use crate::ui::avatar;
use crate::workspace::Workspace;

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

fn thread_summary(ws: &Workspace, row: &Row, p: &Palette, cx: &App) -> Stateful<Div> {
    let m = &row.m;
    let (conv, root, weak) = (m.conversation_id, m.id, ws.weak.clone());
    let faces = m.reply_user_ids.iter().take(4).map(|id| avatar(ws.user(*id), *id, 22., cx));
    let count = trn!("{n} reply", "{n} replies", m.reply_count);
    let when = m.last_reply_at.as_deref().and_then(time::parse).map(|t| tr!("Last reply {when}", when = time::ago(&t)));
    div()
        .id(("thread", m.id as u64))
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(4.))
        .py(px(4.))
        .pl(px(4.))
        .pr(px(8.))
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(p.surface))
        .on_click(move |_, window, cx| {
            let _ = weak.update(cx, |ws, cx| ws.open_thread(conv, root, window, cx));
        })
        .child(div().flex().gap(px(3.)).children(faces))
        .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(p.mention_ink).child(count))
        .children(when.map(|w| div().text_size(px(12.5)).text_color(p.faint).child(w)))
}

/// A message's text, or what stands in for it.
pub fn content(ws: &Workspace, row: &Row, cx: &App) -> Div {
    let p = palette(cx);
    match &row.body {
        Body::Text { me, .. } => {
            let names = Names { users: &ws.users, convs: &ws.convs, me: ws.me.id, emoji: &ws.custom_emoji };
            let text = body(format!("m{}", row.m.id), &row.blocks, &names, cx);
            if *me { text.italic() } else { text }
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
    let (before, after) = system_line::sentence(&row.m, channel);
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

fn mentions_me(ws: &Workspace, row: &Row) -> bool {
    row.m.user_id != Some(ws.me.id) && (row.m.mentions.contains(&ws.me.id) || row.m.mention_all.is_some())
}

fn message(ws: &Workspace, row: &Row, continued: bool, in_thread: bool, cx: &App) -> AnyElement {
    let p = palette(cx);
    let m = &row.m;
    let sender = m.user_id.unwrap_or_default();
    let when = time::parse(&m.created_at).map(|t| time::clock(&t)).unwrap_or_default();
    let gutter = if continued {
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
        div().pt(px(2.)).child(avatar(ws.user(sender), sender, 36., cx))
    };
    let head = div()
        .flex()
        .items_baseline()
        .gap(px(7.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(p.ink)
                .child(ws.user(sender).map_or_else(|| tr!("Someone"), |u| u.display_name.clone())),
        )
        .child(div().text_size(px(12.)).text_color(p.faint).child(when));
    let main = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .when(!continued, |d| d.child(head))
        .child(content(ws, row, cx))
        .when(m.edited_at.is_some() && !m.deleted, |d| {
            d.child(div().text_size(px(12.)).text_color(p.faint).child(tr!("(edited)")))
        })
        .children(crate::message_files::files(ws, row, &p))
        .children(crate::reactions::chips(ws, m, &p, cx))
        .when(m.reply_count > 0 && !in_thread, |d| d.child(thread_summary(ws, row, &p, cx)));
    let hover = p.msg_hover;
    let (weak, menu_for) = (ws.weak.clone(), m.clone());
    let flash = ws.flash == Some(m.id);
    let mut out = div()
        .id(("msg", m.id as u64))
        .group("msg")
        .relative()
        .w_full()
        .flex()
        .gap(px(10.))
        .px(px(20.))
        .pt(px(if continued { 1. } else { 7. }))
        .pb(px(if continued { 3. } else { 5. }))
        .hover(move |s| s.bg(hover))
        .when(flash, |d| d.bg(p.wash))
        .on_mouse_down(MouseButton::Right, move |ev, window, cx| {
            let _ = weak.update(cx, |ws, cx| ws.message_menu_at(&menu_for, ev.position, in_thread, window, cx));
        })
        .child(gutter)
        .child(main)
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
