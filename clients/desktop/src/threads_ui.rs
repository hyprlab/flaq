//! Threads as Discord shows them: a card under the message that starts one,
//! with its name, how many messages and when the last came; naming one;
//! archiving; and the channel's list of threads from the conversation's bar.
//! Names are sealed like messages (flaq_core::threads) and opened here in
//! the background, then kept by the thread's first message.

use flaq_core::models::Message;
use flaq_core::threads;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, Pixels, Point, Stateful, Window, div};
use serde_json::json;

use crate::io::io;
use crate::palette::Palette;
use crate::time;
use crate::timeline::Row;
use crate::ui::{avatar, clickable, icon, menu_panel};
use crate::workspace::Workspace;
use crate::zoom::px;

impl Workspace {
    /// Opens the names of these messages' threads that aren't known yet, or
    /// were renamed since.
    pub fn note_threads<'a>(&mut self, messages: impl IntoIterator<Item = &'a Message>, cx: &mut Context<Self>) {
        let wanted: Vec<Message> = messages
            .into_iter()
            .filter(|m| {
                let iv = m.thread.as_ref().and_then(|t| t.name.as_ref()).map(|c| c.iv.clone());
                iv.is_some() && self.thread_names.get(&m.id).map(|(seen, _)| seen) != iv.as_ref()
            })
            .cloned()
            .collect();
        if wanted.is_empty() {
            return;
        }
        let keyring = self.keyring.clone();
        cx.spawn(async move |this, cx| {
            let opened = io(async move {
                let mut out = Vec::new();
                for m in wanted {
                    if let Some(name) = threads::name_of(&keyring, &m).await {
                        let iv = m.thread.as_ref().and_then(|t| t.name.as_ref()).map(|c| c.iv.clone());
                        out.push((m.id, iv.unwrap_or_default(), name));
                    }
                }
                out
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                for (id, iv, name) in opened {
                    this.thread_names.insert(id, (iv, name));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A thread's name, once opened.
    pub fn thread_name(&self, root_id: i64) -> Option<&str> {
        self.thread_names.get(&root_id).map(|(_, name)| name.as_str())
    }

    pub fn rename_thread(&mut self, root: Message, name: String, cx: &mut Context<Self>) {
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        self.run(async move { threads::name(&client, &keyring, &root, &name).await }, cx);
    }

    pub fn set_archived(&mut self, root_id: i64, archived: bool, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.run(async move { threads::change(&client, root_id, &json!({"archived": archived})).await }, cx);
    }

    /// The channel's threads, under the bar's button.
    pub fn open_threads_list(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv_id) = self.active else { return };
        let popover = crate::popover::Popover::Threads { conv_id, at, archived: false, list: None };
        self.show_popover(popover, window, cx);
        self.load_threads_list(conv_id, false, cx);
    }

    pub fn load_threads_list(&mut self, conv_id: i64, archived: bool, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { threads::list(&client, conv_id, archived).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(found) => {
                        this.note_threads(&found, cx);
                        if let Some(crate::popover::Popover::Threads { list, archived: shown, .. }) =
                            this.popover.as_mut()
                            && *shown == archived
                        {
                            *list = Some(found);
                        }
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The list's panel: active or archived threads, each opening on a click.
    pub fn threads_panel(&self, archived: bool, list: Option<&[Message]>, p: &Palette, cx: &mut Context<Self>) -> Div {
        let tab = |id: &'static str, text: String, on: bool, cx: &mut Context<Self>| {
            clickable(div().id(id), p.hover)
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { p.ink } else { p.muted })
                .when(on, |d| d.bg(p.selected))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(crate::popover::Popover::Threads { conv_id, archived, list, .. }) = this.popover.as_mut()
                    else {
                        return;
                    };
                    let (conv, want) = (*conv_id, id == "threads-archived");
                    (*archived, *list) = (want, None);
                    this.load_threads_list(conv, want, cx);
                }))
                .child(text)
        };
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(6.))
            .pb(px(8.))
            .child(icon("thread", 18., p.muted))
            .child(
                div().flex_1().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(tr!("Threads")),
            )
            .child(tab("threads-active", tr!("Active"), !archived, cx))
            .child(tab("threads-archived", tr!("Archived"), archived, cx));
        let rows: Vec<_> = match list {
            None => {
                vec![div().p(px(12.)).text_size(px(13.5)).text_color(p.muted).child(tr!("Loading…")).into_any_element()]
            }
            Some([]) => vec![
                div()
                    .p(px(12.))
                    .text_size(px(13.5))
                    .text_color(p.muted)
                    .child(if archived {
                        tr!("No archived threads.")
                    } else {
                        tr!("No threads yet. Start one from a message's menu.")
                    })
                    .into_any_element(),
            ],
            Some(list) => list.iter().map(|m| self.thread_card(m, p, cx).into_any_element()).collect(),
        };
        menu_panel(p, 420.)
            .flex()
            .flex_col()
            .max_h(px(520.))
            .child(head)
            .child(div().id("threads-list").flex().flex_col().gap(px(4.)).overflow_y_scroll().children(rows))
    }

    /// One thread in a list: its name, who started it, how many messages.
    fn thread_card(&self, m: &Message, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let (conv, root) = (m.conversation_id, m.id);
        let name = self.thread_name(m.id).map_or_else(|| tr!("Thread"), str::to_owned);
        let starter = m.user_id.unwrap_or_default();
        clickable(div().id(("thread-card", m.id as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(10.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_popover(cx);
                this.open_thread(conv, root, window, cx);
            }))
            .child(avatar(self.user(starter), starter, 28., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(14.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(name),
                    )
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(trn!(
                        "{n} message",
                        "{n} messages",
                        m.reply_count
                    ))),
            )
    }
}

/// The card under a message that starts a thread: its name, its count and
/// its last reply, opening it on a click.
pub fn thread_chip(ws: &Workspace, row: &Row, p: &Palette, cx: &App) -> Stateful<Div> {
    let m = &row.m;
    let (conv, root, weak) = (m.conversation_id, m.id, ws.weak.clone());
    let name = ws.thread_name(m.id).map_or_else(|| tr!("Thread"), str::to_owned);
    let last = m.last_reply_at.as_deref().and_then(time::parse).map(|t| time::ago(&t));
    let faces = m.reply_user_ids.iter().take(3).map(|id| avatar(ws.user(*id), *id, 18., cx));
    let archived = m.thread.as_ref().is_some_and(|t| t.archived);
    div()
        .id(("thread", m.id as u64))
        .mt(px(6.))
        .max_w(px(460.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(10.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .cursor_pointer()
        .hover(|s| s.border_color(p.line_strong))
        .on_click(move |_, window, cx| {
            let _ = weak.update(cx, |ws, cx| ws.open_thread(conv, root, window, cx));
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("thread", 15., p.muted))
                .child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(p.ink).truncate().child(name))
                .when(archived, |d| d.child(div().text_size(px(12.)).text_color(p.faint).child(tr!("Archived")))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.5))
                .child(div().flex().gap(px(2.)).children(faces))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.mention_ink).child(trn!(
                    "{n} message",
                    "{n} messages",
                    m.reply_count
                )))
                .children(last.map(|l| div().text_color(p.faint).child(l))),
        )
}
