//! Moving through a conversation's history: older messages loaded as you
//! scroll up to them, the "New" line above what arrived since you last read,
//! and "Jump to present" once scrolled away from the newest.

use flaq_core::conversation::open_all;
use flaq_core::models::MessagePage;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, ListOffset, Window, div};

use crate::io::io;
use crate::palette::Palette;
use crate::timeline::{Row, Timeline};
use crate::ui::icon;
use crate::workspace::Workspace;
use crate::zoom::px;

/// Older messages start loading this many rows before the top is reached.
const AHEAD: usize = 8;

impl Workspace {
    /// Follows a conversation's scrolling: older messages near the top, and
    /// whether the newest is in view. The list calls this while it is busy,
    /// so the work waits for it to finish.
    pub fn watch_scroll(&self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(t) = self.timelines.get(&conv_id) else { return };
        let weak = cx.entity().downgrade();
        t.list.set_scroll_handler(move |ev, _, cx| {
            let (near_top, at_end) = (ev.visible_range.start < AHEAD, !ev.is_scrolled);
            let weak = weak.clone();
            cx.defer(move |cx| {
                let _ = weak.update(cx, |ws, cx| ws.scrolled(conv_id, near_top, at_end, cx));
            });
        });
    }

    fn scrolled(&mut self, conv_id: i64, near_top: bool, at_end: bool, cx: &mut Context<Self>) {
        let Some(t) = self.timelines.get_mut(&conv_id) else { return };
        if near_top && t.loaded && t.more_before && !t.loading_older {
            self.load_older(conv_id, cx);
        } else if at_end && t.loaded && t.more_after && !t.loading_newer {
            self.load_newer(conv_id, cx);
        }
    }

    fn load_newer(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(t) = self.timelines.get_mut(&conv_id) else { return };
        let Some(last) = t.rows.last().map(|r| r.m.id) else { return };
        t.loading_newer = true;
        let path = format!("/api/v1/conversations/{conv_id}/messages?limit=50&after={last}");
        self.fetch_page(conv_id, path, cx, |t, rows, page| t.append(rows, page.more_after));
    }

    /// Fetches a page of a conversation's messages, opens them, and hands
    /// them to `put` if the timeline is still the one that asked.
    pub fn fetch_page(
        &mut self,
        conv_id: i64,
        path: String,
        cx: &mut Context<Self>,
        put: impl FnOnce(&mut Timeline, Vec<Row>, &MessagePage) + 'static,
    ) {
        let Some(token) = self.timelines.get(&conv_id).map(|t| t.token) else { return };
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let mut page: MessagePage = client.get(&path).await?;
                let bodies = open_all(&keyring, &page.messages).await;
                let rows: Vec<Row> =
                    std::mem::take(&mut page.messages).into_iter().zip(bodies).map(|(m, b)| Row::new(m, b)).collect();
                Ok::<_, flaq_core::api::ApiError>((rows, page))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                let Some(t) = this.timelines.get_mut(&conv_id).filter(|t| t.token == token) else { return };
                match fetched {
                    Ok((rows, page)) => {
                        let started: Vec<_> =
                            rows.iter().filter(|r| r.m.thread.is_some()).map(|r| r.m.clone()).collect();
                        let hooks: Vec<_> =
                            rows.iter().filter(|r| r.m.kind == "webhook").map(|r| r.m.clone()).collect();
                        put(t, rows, &page);
                        this.note_threads(&started, cx);
                        this.seal_webhooks(&hooks);
                    }
                    Err(err) => {
                        (t.loading_older, t.loading_newer) = (false, false);
                        this.error = Some(err.message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows a message in its conversation: scrolled to if it is loaded,
    /// else loaded with those around it; then lit up for a moment.
    pub fn jump_to(&mut self, conv_id: i64, msg_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if !self.convs.contains_key(&conv_id) {
            self.error = Some(tr!("That message is in a conversation you're not in."));
            cx.notify();
            return;
        }
        if self.active != Some(conv_id) || self.view.is_some() {
            self.open(conv_id, window, cx);
        }
        if let Some(t) = self.timelines.get(&conv_id)
            && let Some(ix) = t.rows.iter().position(|r| r.m.id == msg_id)
        {
            t.list.scroll_to(ListOffset { item_ix: ix.saturating_sub(2), offset_in_item: px(0.) });
            self.light_up(msg_id, cx);
            return;
        }
        let read_up_to = self.timelines.get(&conv_id).and_then(|t| t.read_up_to);
        let mut fresh = Timeline::new();
        fresh.read_up_to = read_up_to;
        self.timelines.insert(conv_id, fresh);
        self.watch_scroll(conv_id, cx);
        let path = format!("/api/v1/conversations/{conv_id}/messages?limit=50&around={msg_id}");
        self.fetch_page(conv_id, path, cx, move |t, rows, page| {
            t.replace(rows, page.more_before);
            t.more_after = page.more_after;
            if let Some(ix) = t.rows.iter().position(|r| r.m.id == msg_id) {
                t.list.scroll_to(ListOffset { item_ix: ix.saturating_sub(2), offset_in_item: px(0.) });
            }
        });
        self.light_up(msg_id, cx);
    }

    /// The message jumped to shows lit for a couple of seconds.
    fn light_up(&mut self, msg_id: i64, cx: &mut Context<Self>) {
        self.flash = Some(msg_id);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2200)).await;
            let _ = this.update(cx, |this, cx| {
                if this.flash == Some(msg_id) {
                    this.flash = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// The address that opens a message: in this app it jumps there, and
    /// in a browser the server offers to open the app (links.rs).
    pub fn message_link(&self, conv_id: i64, msg_id: i64) -> String {
        format!("{}/c/{conv_id}/{msg_id}", self.client.server())
    }

    fn load_older(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let Some(t) = self.timelines.get_mut(&conv_id) else { return };
        let Some(first) = t.rows.first().map(|r| r.m.id) else { return };
        t.loading_older = true;
        let path = format!("/api/v1/conversations/{conv_id}/messages?limit=50&before={first}");
        self.fetch_page(conv_id, path, cx, |t, rows, page| t.prepend(rows, page.more_before));
    }

    /// Back to the newest message, following new ones again.
    pub fn jump_to_present(&mut self, cx: &mut Context<Self>) {
        let Some(conv_id) = self.active else { return };
        let Some(t) = self.timelines.get_mut(&conv_id) else { return };
        if t.more_after {
            self.reload(conv_id, cx);
            return;
        }
        t.list.scroll_to_end();
        cx.notify();
    }

    /// The bar over the bottom of the messages once scrolled up from them.
    pub fn present_bar(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let t = self.active.and_then(|id| self.timelines.get(&id))?;
        // Drawn again on every scroll, so this is current.
        let at_end = t.list.is_scrolled_to_end().unwrap_or(true);
        if (at_end && !t.more_after) || !t.loaded {
            return None;
        }
        let bar = div()
            .id("present")
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(14.))
            .h(px(30.))
            .rounded(px(10.))
            .bg(p.accent_fill)
            .text_color(p.accent_ink)
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .shadow_md()
            .on_click(cx.listener(|this, _, _, cx| this.jump_to_present(cx)))
            .child(tr!("You're viewing older messages"))
            .child(div().flex().items_center().gap(px(4.)).child(tr!("Jump to present")).child(icon(
                "arrow-down",
                14.,
                p.accent_ink,
            )));
        Some(div().absolute().bottom(px(10.)).left_0().right_0().flex().justify_center().child(bar))
    }
}

impl Workspace {
    /// The top of a conversation's history, above its first message: what
    /// it is, and that nothing came before.
    pub fn beginning(&self, conv_id: i64, cx: &gpui_kit::App) -> Option<Div> {
        let c = self.convs.get(&conv_id)?;
        let p = crate::palette::palette(cx);
        let (face, title, line) = if c.is_channel() {
            let glyph = crate::categories::channel_icon(c);
            let face = div()
                .size(px(68.))
                .rounded_full()
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, 38., p.ink));
            let title = tr!("Welcome to #{channel}!", channel = c.name);
            let line = tr!("This is the start of the #{channel} channel.", channel = c.name);
            (face, title, line)
        } else {
            let other = c.member_ids.iter().flatten().copied().find(|u| *u != self.me.id).unwrap_or(self.me.id);
            let face = crate::ui::avatar(self.user(other), other, 68., cx);
            let name = self.title(c);
            let line = tr!("This is the beginning of your conversation with {name}.", name = name);
            (face, name, line)
        };
        let about = c.purpose.clone().filter(|s| !s.trim().is_empty());
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .px(px(20.))
                .pt(px(24.))
                .pb(px(12.))
                .child(face)
                .child(
                    div()
                        .mt(px(8.))
                        .text_size(px(28.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(p.ink)
                        .child(title),
                )
                .child(div().text_size(px(15.)).text_color(p.muted).child(line))
                .children(about.map(|a| div().text_size(px(15.)).text_color(p.muted).child(a))),
        )
    }
}

/// The line above the first message that arrived since you last read.
pub fn new_line(p: &Palette) -> Div {
    div().flex().items_center().gap(px(8.)).mx(px(20.)).my(px(6.)).child(div().flex_1().h(px(1.)).bg(p.accent)).child(
        div()
            .px(px(6.))
            .rounded(px(4.))
            .bg(p.accent_fill)
            .text_color(p.accent_ink)
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .child(tr!("New")),
    )
}
