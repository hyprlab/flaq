//! A thread beside the conversation: its first message, every reply, and a
//! composer that answers in it, with "Also send to the conversation". It
//! opens from a message's toolbar or its reply count, and stays open while
//! that conversation is on screen.

use flaq_core::conversation::{self, Outgoing, Place, open_all};
use flaq_core::outgoing::Names;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Pixels, Window, div, list};

use crate::chrome::owns_press;
use crate::io::io;
use crate::messages::render_row;
use crate::palette::palette;
use crate::pane::pane_bar;
use crate::sidebar::iconbtn;
use crate::timeline::{Row, Timeline};
use crate::ui::clickable;
use crate::workspace::Workspace;
use crate::zoom::px;

/// The thread pane's width.
pub const WIDTH: f32 = 400.;

pub struct Thread {
    pub conv_id: i64,
    pub root_id: i64,
    pub timeline: Timeline,
    pub following: bool,
}

impl Workspace {
    pub fn open_thread(&mut self, conv_id: i64, root_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.thread.as_ref().is_some_and(|t| t.root_id == root_id) {
            return;
        }
        self.thread = Some(Thread { conv_id, root_id, timeline: Timeline::new(), following: false });
        let forum = self.is_forum(conv_id);
        self.thread_composer.update(cx, |c, cx| {
            c.offer_broadcast(!forum, cx);
            c.set_placeholder(tr!("Reply…"), cx);
            c.focus(window, cx);
        });
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let page = conversation::replies(&client, root_id).await?;
                let all: Vec<_> = std::iter::once(page.root.clone()).chain(page.replies.clone()).collect();
                let bodies = open_all(&keyring, &all).await;
                if let Some(last) = all.last() {
                    let _ = conversation::thread_read(&client, root_id, last.id).await;
                }
                Ok::<_, flaq_core::api::ApiError>((page.following, all, bodies))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let Some(thread) = this.thread.as_mut().filter(|t| t.root_id == root_id) else { return };
                match fetched {
                    Ok((following, all, bodies)) => {
                        let root = all.first().cloned();
                        thread.following = following;
                        let rows = all.into_iter().zip(bodies).map(|(m, b)| Row::new(m, b)).collect();
                        thread.timeline.replace(rows, false);
                        this.note_threads(root.as_ref(), cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn close_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.thread = None;
        self.composer.update(cx, |c, cx| c.focus(window, cx));
        cx.notify();
    }

    fn toggle_follow(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.thread.as_mut() else { return };
        thread.following = !thread.following;
        let (client, root, on) = (self.client.clone(), thread.root_id, thread.following);
        cx.background_spawn(io(async move {
            let _ = conversation::follow(&client, root, on).await;
        }))
        .detach();
        cx.notify();
    }

    pub fn send_reply(&mut self, out: Outgoing, broadcast: bool, cx: &mut Context<Self>) {
        let Some((conv_id, root)) = self.thread.as_ref().map(|t| (t.conv_id, t.root_id)) else { return };
        self.send_to(conv_id, out, Place { thread: Some(root), broadcast, ..Place::default() }, cx);
    }

    pub fn send_to(&mut self, conv_id: i64, mut out: Outgoing, place: Place, cx: &mut Context<Self>) {
        self.role_mentions(&mut out);
        let (handles, channels) = self.name_maps();
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        let previews = self.makes_previews(conv_id, cx);
        cx.spawn(async move |this, cx| {
            // The message goes at once; its link previews follow, sealed apart.
            let sent = io(async move {
                let names = Names { handles: &handles, channels: &channels };
                let local = crate::workspace::local_id();
                let m = conversation::send(&client, &keyring, conv_id, &out, &names, place, &local).await?;
                let embeds = if previews { flaq_core::embeds::make(&client, &out.text).await } else { Vec::new() };
                if !embeds.is_empty() {
                    conversation::set_previews(&client, &keyring, &m, &embeds).await?;
                }
                Ok::<(), flaq_core::api::ApiError>(())
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Err(err) = sent {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn render_thread(&self, corner: Pixels, cx: &mut Context<Self>) -> Option<Div> {
        let thread = self.thread.as_ref()?;
        let p = palette(cx);
        let title = self.convs.get(&thread.conv_id).map(|c| self.title(c)).unwrap_or_default();
        let name = self.thread_name(thread.root_id).map_or_else(|| tr!("Thread"), str::to_owned);
        let root = thread.timeline.rows.first().map(|r| r.m.clone());
        let archived = root.as_ref().and_then(|m| m.thread.as_ref()).is_some_and(|t| t.archived);
        let tools = root.map(|root| {
            let (named, id) = (self.thread_name(root.id).map(str::to_owned).unwrap_or_default(), root.id);
            let rename = clickable(iconbtn(&p, "thread-rename", "edit", 18.), p.hover)
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tr!("Name the thread")).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let naming = crate::category_menu::Naming::Thread(Box::new(root.clone()), named.clone());
                    this.ask_name(naming, window, cx);
                }));
            let archive = clickable(iconbtn(&p, "thread-archive", "archive", 18.), p.hover)
                .tooltip(move |window, cx| {
                    let tip = if archived { tr!("Unarchive") } else { tr!("Archive") };
                    gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, _, cx| this.set_archived(id, !archived, cx)));
            div().flex().items_center().child(rename).child(archive)
        });
        let follow = clickable(owns_press(div().id("thread-follow")), p.hover)
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.line)
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.muted)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_follow(cx)))
            .child(if thread.following { tr!("Following") } else { tr!("Follow") });
        let close = clickable(iconbtn(&p, "thread-close", "close", 20.), p.hover)
            .on_click(cx.listener(|this, _, window, cx| this.close_thread(window, cx)));
        let head = div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(10.))
            .h_full()
            .pl(px(18.))
            .pr(px(10.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).truncate().child(name))
                    .child(div().text_size(px(12.5)).text_color(p.muted).truncate().child(title)),
            )
            .children(tools)
            .child(follow)
            .child(close);
        let weak = cx.entity().downgrade();
        let rows = list(thread.timeline.list.clone(), move |ix, _, cx| match weak.upgrade() {
            Some(ws) => {
                let ws = ws.read(cx);
                match &ws.thread {
                    Some(t) => render_row(ws, &t.timeline, ix, true, cx),
                    None => div().into_any_element(),
                }
            }
            None => div().into_any_element(),
        })
        .flex_1()
        .size_full();
        Some(
            div()
                .flex()
                .flex_col()
                .w(px(WIDTH))
                .flex_none()
                .h_full()
                .bg(p.chat)
                .border_l_1()
                .border_color(p.line)
                .rounded_tr(corner)
                .rounded_br(corner)
                .child(pane_bar(&p, corner, (false, true), head))
                .child(div().flex().flex_col().flex_1().min_h_0().child(rows))
                .child(
                    div()
                        .flex_none()
                        .px(px(14.))
                        .child(self.thread_composer.clone())
                        .child(self.typing_line((thread.conv_id, Some(thread.root_id)), &p)),
                ),
        )
    }
}
