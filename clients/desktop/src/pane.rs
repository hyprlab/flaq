//! The conversation pane: its title bar, the messages and the composer.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Pixels, div, list};

use crate::chrome::{WindowBar, inner_radius, owns_press};
use crate::messages::render_row;
use crate::motion::{QUICK, SMOOTH, arrive, fade_in, slide_open};
use crate::palette::{Palette, palette};
use crate::sidebar::iconbtn;
use crate::ui::{clickable, icon};
use crate::views::View;
use crate::workspace::Workspace;
use crate::zoom::px;

/// The bar along the top of the pane: it moves the window and holds its
/// controls, and `content` (a conversation's title, a view's name). `ends`
/// says which ends' window controls it draws: (left, right).
pub fn pane_bar(p: &Palette, corner: Pixels, ends: (bool, bool), content: Div) -> Div {
    div()
        .flex_none()
        .border_b_1()
        .border_color(p.line)
        .child(WindowBar::new().ends(ends.0, ends.1).h(px(58.)).bg(p.bg).rounded_tr(corner).pr(px(6.)).child(content))
}

impl Workspace {
    fn topbar(&self, corner: Pixels, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let conv = self.active.and_then(|id| self.convs.get(&id));
        let title = conv.map(|c| self.title(c)).unwrap_or_default();
        let glyph = conv.filter(|c| c.is_channel()).map(|c| icon(crate::categories::channel_icon(c), 19., p.muted));
        let topic = conv.and_then(|c| c.topic.clone()).filter(|t| !t.trim().is_empty());
        let listing = self.member_list;
        let members = conv.filter(|c| c.kind != "dm" && !c.is_call_channel()).map(|_| {
            clickable(iconbtn(&p, "members", "people", 20.), p.hover)
                .when(listing, |d| d.bg(p.selected))
                .tooltip(move |window, cx| {
                    let tip = if listing { tr!("Hide Member List") } else { tr!("Show Member List") };
                    gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
                })
                .on_click(cx.listener(|this, _, _, cx| this.toggle_member_list(cx)))
        });
        let partner = self.active.and_then(|id| self.dm_partner(id));
        let security = partner.map(|them| {
            let changed = self.keyring.flags(them).0;
            clickable(owns_press(div().id("security")), p.hover)
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tr!("Security code")).build(window, cx)
                })
                .on_click(cx.listener(move |this, _, window, cx| this.open_security(them, window, cx)))
                .child(icon(if changed { "alert" } else { "shield" }, 20., if changed { p.danger } else { p.muted }))
        });
        let content = div()
            .flex()
            .flex_1()
            .items_center()
            .gap(px(12.))
            .h_full()
            .pl(px(36.))
            .pr(px(12.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(6.))
                    .children(glyph)
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink)
                            .truncate()
                            .max_w(px(320.))
                            .child(title),
                    )
                    .children(topic.map(|t| {
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap(px(10.))
                            .ml(px(6.))
                            .child(div().w(px(1.)).h(px(20.)).bg(p.line_strong))
                            .child(div().min_w_0().truncate().text_size(px(13.5)).text_color(p.muted).child(t))
                    })),
            )
            .children(self.call_button(&p, conv, cx))
            .children(members)
            .children(security)
            .children(conv.filter(|c| c.is_channel()).map(|_| {
                clickable(iconbtn(&p, "threads", "thread", 20.), p.hover)
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Threads")).build(window, cx))
                    .on_click(cx.listener(|this, ev: &gpui_kit::ClickEvent, window, cx| {
                        let at = ev.position() + gpui_kit::point(px(18.), px(24.));
                        this.open_threads_list(at, window, cx);
                    }))
            }))
            .children(conv.map(|_| {
                clickable(iconbtn(&p, "pins", "pin", 20.), p.hover)
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr!("Pinned Messages")).build(window, cx)
                    })
                    .on_click(cx.listener(|this, ev: &gpui_kit::ClickEvent, window, cx| {
                        let at = ev.position() + gpui_kit::point(px(18.), px(24.));
                        this.open_pins(at, window, cx);
                    }))
            }))
            .child(
                clickable(iconbtn(&p, "inbox", "inbox", 20.), p.hover)
                    .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Inbox")).build(window, cx))
                    .on_click(cx.listener(|this, ev: &gpui_kit::ClickEvent, window, cx| {
                        let at = ev.position() + gpui_kit::point(px(18.), px(24.));
                        this.open_inbox(at, window, cx);
                    })),
            )
            .child(
                clickable(iconbtn(&p, "search", "search", 20.), p.hover)
                    .on_click(cx.listener(|this, _, window, cx| this.show_view(View::Search, window, cx))),
            );
        pane_bar(&p, corner, (true, self.thread.is_none()), content)
    }

    /// The pane, with `side` (the member list) beside all but its bar.
    pub fn render_pane(
        &self,
        corner: Pixels,
        side: Option<gpui_kit::AnyElement>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        if let Some(view) = self.view {
            return self.render_view(view, corner, cx).into_any_element();
        }
        // A thread beside it takes the window's right corners.
        let corner = if self.thread.is_some() { px(0.) } else { corner };
        let p = palette(cx);
        let forum = self.active.filter(|id| self.is_forum(*id));
        let messages = match self.active.and_then(|id| self.timelines.get(&id).map(|t| (id, t))) {
            _ if forum.is_some() => self.render_forum(forum.unwrap_or_default(), cx),
            // Nothing said yet: the top of its history, at the bottom.
            Some((conv_id, t)) if t.loaded && t.rows.is_empty() => {
                div().flex().flex_col().flex_1().justify_end().children(self.beginning(conv_id, cx)).into_any_element()
            }
            Some((conv_id, t)) => {
                let weak = cx.entity().downgrade();
                list(t.list.clone(), move |ix, _, cx| match weak.upgrade() {
                    Some(ws) => {
                        let ws = ws.read(cx);
                        match ws.timelines.get(&conv_id) {
                            Some(t) => render_row(ws, t, ix, false, cx),
                            None => div().into_any_element(),
                        }
                    }
                    None => div().into_any_element(),
                })
                .flex_1()
                .size_full()
                .into_any_element()
            }
            None => div().flex_1().into_any_element(),
        };
        let drop = p.wash;
        div()
            .id("pane")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.chat)
            .rounded_tr(corner)
            .rounded_br(corner)
            .drag_over::<gpui_kit::ExternalPaths>(move |s, _, _, _| s.bg(drop))
            .on_drop(cx.listener(|this, paths: &gpui_kit::ExternalPaths, _, cx| {
                let paths = paths.paths().to_vec();
                this.composer.update(cx, |c, cx| paths.into_iter().for_each(|path| c.attach(path, cx)));
            }))
            .child(self.topbar(corner, cx))
            .children(self.active.and_then(|id| self.render_call_strip_for(id, cx)))
            .child(self.pane_main(&p, corner, messages, forum.is_some(), side, cx))
            .into_any_element()
    }

    /// Under the bar: the messages and the member list, or a voice
    /// channel's call with its chat beside it when shown.
    fn pane_main(
        &self,
        p: &Palette,
        corner: Pixels,
        messages: gpui_kit::AnyElement,
        forum: bool,
        side: Option<gpui_kit::AnyElement>,
        cx: &mut Context<Self>,
    ) -> Div {
        let main = div().flex().flex_1().min_h_0().rounded_br(corner).overflow_hidden();
        let voice = self.active.filter(|id| self.convs.get(id).is_some_and(|c| c.is_call_channel()));
        let Some(conv_id) = voice else {
            // Clipping is square: the member list rounds the window's corner itself.
            return main.child(self.pane_body(p, messages, forum, cx)).children(side);
        };
        let stage = self.render_voice_stage(conv_id, cx).when(!self.voice_chat, |d| d.rounded_br(corner));
        main.child(stage).when(self.voice_chat, |d| {
            d.child(
                div()
                    .flex()
                    .flex_none()
                    .w(px(400.))
                    .border_l_1()
                    .border_color(p.line)
                    .child(self.pane_body(p, messages, false, cx)),
            )
        })
    }

    fn pane_body(&self, p: &Palette, messages: gpui_kit::AnyElement, forum: bool, cx: &mut Context<Self>) -> Div {
        let banner = self.error.clone().map(|e| {
            div()
                .id("error")
                .mx(px(20.))
                .mb(px(8.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(p.surface)
                .border_1()
                .border_color(p.danger)
                .text_color(p.danger)
                .text_size(px(13.5))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.error = None;
                    cx.notify();
                }))
                .child(e)
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .children(self.newer_server_notice(p, cx))
            .children(self.trust_banner(p, cx))
            .child(
                // A conversation's messages fade in as it opens.
                fade_in(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .child(messages)
                        .children(self.present_bar(p, cx)),
                    gpui_kit::SharedString::from(format!("conv-{}", self.active.unwrap_or_default())),
                    QUICK,
                ),
            )
            .children(banner.map(|b| arrive(div().child(b), "error-banner", -6., QUICK)))
            .when(!forum, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(20.))
                        .children(self.reply_bar(p, cx))
                        .child(self.composer_or_notice(p, cx))
                        .child(self.typing_line((self.active.unwrap_or_default(), None), p)),
                )
            })
    }
}

impl Workspace {
    /// The composer, or in an announcement channel for someone who can't
    /// post there, why not.
    fn composer_or_notice(&self, p: &crate::palette::Palette, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let conv = self.active.and_then(|id| self.convs.get(&id));
        let closed = conv.is_some_and(|c| !self.can(Some(c), "send_messages"));
        let gate = self.active.and_then(|id| self.post_gate(id, p, cx));
        if !closed {
            return match gate {
                Some((true, notice)) => notice,
                Some((false, line)) => div().child(line).child(self.composer.clone()).into_any_element(),
                None => self.composer.clone().into_any_element(),
            };
        }
        let announcing = conv.is_some_and(|c| c.channel_type() == "announcement");
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(14.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .text_size(px(14.))
            .text_color(p.muted)
            .child(icon(if announcing { "announce" } else { "lock" }, 18., p.muted))
            .child(if announcing {
                tr!("Only some people post here. Reply to a post in its thread.")
            } else {
                tr!("You don't have permission to post in this channel.")
            })
            .into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.clear_title) {
            self.post_title.update(cx, |t, cx| t.set_value("", window, cx));
        }
        let corner = inner_radius(window);
        self.keep_moving(window);
        let side = self.render_member_list(corner, cx);
        div()
            .relative()
            .flex()
            .size_full()
            .capture_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, window, cx| this.on_key(ev, window, cx)))
            .capture_key_up(cx.listener(|this, ev: &gpui_kit::KeyUpEvent, _, cx| this.on_key_up(ev, cx)))
            .child(self.render_sidebar(cx))
            .child(self.render_pane(corner, side, cx))
            .children(self.view.is_none().then(|| self.render_thread(corner, cx)).flatten().map(|thread| {
                // It slides open beside the conversation.
                slide_open(thread, "thread-pane", crate::thread::WIDTH)
            }))
            .children(self.render_ring(cx).map(|ring| arrive(ring, "ring", -12., SMOOTH)))
            .children(self.render_popover(window, cx))
            .children(self.render_viewer(window, cx))
            .children(self.overlay.as_ref().map(|(view, _)| view.clone()))
            .children(self.render_account_foot(cx))
            .children(self.render_me_menu(cx))
    }
}
