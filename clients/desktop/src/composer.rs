//! The composer: a growing text box, the formatting and
//! tools row, and the send button. Enter sends, Shift+Enter breaks a line.
//! In a thread it also offers to send the reply to the conversation.

use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Focusable, Subscription, Window, div, px};

use crate::palette::palette;
use crate::ui::{icon, unbuilt};

/// Text the person asked to send, and whether a thread's reply also goes
/// to the conversation.
pub struct Submit(pub String, pub bool);

pub struct Composer {
    input: Entity<TextareaState>,
    pending_placeholder: Option<String>,
    /// In a thread: whether "Also send to the conversation" is ticked.
    broadcast: Option<bool>,
    _sub: Subscription,
}

impl EventEmitter<Submit> for Composer {}

impl Composer {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { shift: false, .. } = ev {
                this.submit(window, cx);
            }
        });
        Self { input, pending_placeholder: None, broadcast: None, _sub: sub }
    }

    /// A thread's composer, with "Also send to the conversation".
    pub fn in_thread(mut self) -> Self {
        self.broadcast = Some(false);
        self
    }

    /// Applied on the next render, where a window is at hand.
    pub fn set_placeholder(&mut self, text: String, cx: &mut Context<Self>) {
        self.pending_placeholder = Some(text);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        let broadcast = self.broadcast.unwrap_or(false);
        if self.broadcast.is_some() {
            self.broadcast = Some(false);
        }
        cx.emit(Submit(text, broadcast));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }
}

const FORMAT: [&str; 6] = ["bold", "italic", "strike", "code", "codeblock", "list"];
const TOOLS: [&str; 2] = ["attach", "emoji"];

fn tool(p: &crate::palette::Palette, name: &'static str) -> gpui_kit::Stateful<gpui_kit::Div> {
    unbuilt(div().id(name))
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .child(icon(name, 16., p.muted))
}

impl Render for Composer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        if let Some(text) = self.pending_placeholder.take() {
            self.input.update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let send = div()
            .id("send")
            .ml_auto()
            .w(px(34.))
            .h(px(32.))
            .rounded(px(9.))
            .bg(p.accent_fill)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
            .child(icon("send", 17., p.accent_ink));
        let bar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(6.))
            .pt(px(4.))
            .pb(px(6.))
            .child(
                div()
                    .flex()
                    .gap(px(1.))
                    .pr(px(6.))
                    .mr(px(4.))
                    .border_r_1()
                    .border_color(p.line)
                    .children(FORMAT.map(|n| tool(&p, n))),
            )
            .child(div().flex().gap(px(1.)).children(TOOLS.map(|n| tool(&p, n))))
            .child(send);
        let also = self.broadcast.map(|on| {
            div()
                .id("broadcast")
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .pb(px(4.))
                .text_size(px(13.))
                .text_color(p.muted)
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.broadcast = this.broadcast.map(|on| !on);
                    cx.notify();
                }))
                .child(
                    div()
                        .size(px(16.))
                        .rounded(px(4.))
                        .border_1()
                        .border_color(if on { p.accent } else { p.line_strong })
                        .when(on, |d| d.bg(p.accent_fill))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| d.child(icon("tick", 12., p.accent_ink))),
                )
                .child("Also send to the conversation")
        });
        div()
            .flex()
            .flex_col()
            .rounded(px(14.))
            .border_1()
            .border_color(if focused { p.accent.opacity(0.6) } else { p.line_strong })
            .when(focused, |d| {
                d.shadow(vec![gpui_kit::BoxShadow {
                    color: p.wash,
                    offset: gpui_kit::point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(3.),
                    inset: false,
                }])
            })
            .bg(p.surface)
            .child(
                div()
                    .px(px(14.))
                    .pt(px(12.))
                    .pb(px(6.))
                    .text_size(px(15.))
                    .child(Textarea::new(&self.input).appearance(false)),
            )
            .children(also)
            .child(bar)
    }
}
