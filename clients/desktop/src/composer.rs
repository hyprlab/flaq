//! The composer: a growing text box, the formatting and
//! tools row, and the send button. Enter sends, Shift+Enter breaks a line.
//! In a thread it also offers to send the reply to the conversation. Files
//! attached wait in a tray above the tools while they upload
//! (composer_files.rs); the emoji button asks the workspace for the picker.

use flaq_core::api::Client;
use flaq_core::conversation::Outgoing;
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, EventEmitter, Focusable, Subscription, Window, div};

use crate::composer_files::Upload;
use crate::palette::palette;
use crate::ui::{clickable, icon};
use crate::zoom::px;

/// What the person asked to send, and whether a thread's reply also goes
/// to the conversation.
pub struct Submit(pub Outgoing, pub bool);

/// The emoji button: the workspace opens the picker, then calls `insert`.
pub struct PickEmoji;

/// Something was typed, for "is typing..." (typing.rs).
pub struct Typed;

/// Enter while sending is blocked, and why.
pub struct Refused(pub String);

/// Up in an empty composer: edit your last message.
pub struct EditLast;

/// The poll button: the workspace opens the poll dialog.
pub struct PickPoll;

/// The GIF button: the workspace opens the GIF picker.
pub struct PickGif;

/// The sticker button: the workspace opens the sticker picker.
pub struct PickSticker;

pub struct Composer {
    pub client: Client,
    pub(crate) input: Entity<TextareaState>,
    /// What the word at the cursor could become (composer_suggest.rs), the
    /// one chosen, and where that word starts and its kind.
    pub(crate) suggestions: Vec<crate::composer_suggest::Suggestion>,
    pub(crate) picked: usize,
    pub(crate) word: Option<(usize, char)>,
    pending_placeholder: Option<String>,
    /// In a thread: whether "Also send to the conversation" is ticked.
    broadcast: Option<bool>,
    /// Files attached, uploading or ready to go with the message.
    pub tray: Vec<Upload>,
    /// Why nothing can be sent yet, if so: a forum post without its title.
    pub blocked: Option<String>,
    /// The server offers GIF search: the GIF button shows.
    pub gifs: bool,
    /// A voice message being recorded, and the upload that sends one.
    pub recording: Option<crate::recorder::Recording>,
    pub voice_key: Option<u64>,
    _sub: Subscription,
}

impl EventEmitter<Submit> for Composer {}
impl EventEmitter<PickEmoji> for Composer {}
impl EventEmitter<Typed> for Composer {}
impl EventEmitter<Refused> for Composer {}
impl EventEmitter<crate::composer_suggest::Suggest> for Composer {}
impl EventEmitter<EditLast> for Composer {}
impl EventEmitter<PickPoll> for Composer {}
impl EventEmitter<PickGif> for Composer {}
impl EventEmitter<PickSticker> for Composer {}

impl Composer {
    pub fn new(client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 12).submit_on_enter(true));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { shift: false, .. } => this.submit(window, cx),
            InputEvent::Change => {
                if !this.input.read(cx).value().is_empty() {
                    cx.emit(Typed);
                }
                this.look_for_word(cx);
            }
            _ => {}
        });
        Self {
            client,
            input,
            suggestions: Vec::new(),
            picked: 0,
            word: None,
            pending_placeholder: None,
            broadcast: None,
            tray: Vec::new(),
            blocked: None,
            gifs: false,
            recording: None,
            voice_key: None,
            _sub: sub,
        }
    }

    /// A thread's composer, with "Also send to the conversation".
    pub fn in_thread(mut self) -> Self {
        self.broadcast = Some(false);
        self
    }

    /// Offers "Also send to the conversation", or not: a forum's post has no
    /// conversation to send it to.
    pub fn offer_broadcast(&mut self, on: bool, cx: &mut Context<Self>) {
        self.broadcast = on.then_some(false);
        cx.notify();
    }

    /// Applied on the next render, where a window is at hand.
    pub fn set_placeholder(&mut self, text: String, cx: &mut Context<Self>) {
        self.pending_placeholder = Some(text);
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.suggestions.is_empty() {
            return self.accept(self.picked, window, cx);
        }
        if let Some(why) = self.blocked.clone() {
            cx.emit(Refused(why));
            return;
        }
        let text = self.input.read(cx).value().trim().to_owned();
        // Sent once every file is up; until then Enter does nothing.
        let Some(files) = self.ready_files() else { return };
        if text.is_empty() && files.is_empty() {
            return;
        }
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.tray.clear();
        let broadcast = self.broadcast.unwrap_or(false);
        if self.broadcast.is_some() {
            self.broadcast = Some(false);
        }
        cx.emit(Submit(Outgoing { text, files, ..Outgoing::default() }, broadcast));
    }

    /// Puts an emoji, or any text, where the cursor is.
    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.insert(text.to_owned(), window, cx);
        });
    }

    /// Up in an empty box edits your last message; a picture pasted is
    /// attached, where text pasted goes into the box as usual.
    fn key(&mut self, ev: &gpui_kit::KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        if self.suggestion_key(ev, cx) {
            cx.stop_propagation();
        } else if k.key == "up" && k.modifiers.number_of_modifiers() == 0 && self.text(cx).is_empty() {
            cx.emit(EditLast);
            cx.stop_propagation();
        } else if k.key == "v" && k.modifiers.secondary(cx) && !k.modifiers.shift {
            let pasted = cx.read_from_clipboard().and_then(|item| {
                item.into_entries().find_map(|e| match e {
                    gpui_kit::ClipboardEntry::Image(image) => Some(image),
                    _ => None,
                })
            });
            if let Some(image) = pasted {
                self.attach_pasted(image, cx);
                cx.stop_propagation();
            }
        }
    }

    /// What is typed now, sent or not.
    pub fn text(&self, cx: &gpui_kit::App) -> String {
        self.input.read(cx).value().to_string()
    }

    /// Replaces what is typed: a draft coming back.
    pub fn set_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }
}

/// The formatting buttons: icon, and the marks they put around the selection.
const FORMAT: [(&str, &str, &str); 6] = [
    ("bold", "**", "**"),
    ("italic", "*", "*"),
    ("strike", "~~", "~~"),
    ("code", "`", "`"),
    ("codeblock", "```\n", "\n```"),
    ("list", "- ", ""),
];

fn tool(
    p: &crate::palette::Palette,
    el: gpui_kit::Stateful<gpui_kit::Div>,
    name: &'static str,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    el.size(px(28.)).flex().items_center().justify_center().rounded(px(8.)).child(icon(name, 16., p.muted))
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
            .child(div().flex().gap(px(1.)).pr(px(6.)).mr(px(4.)).border_r_1().border_color(p.line).children(
                FORMAT.map(|(n, open, close)| {
                    tool(&p, clickable(div().id(n), p.hover), n)
                        .on_click(cx.listener(move |this, _, window, cx| this.wrap(open, close, window, cx)))
                }),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(1.))
                    .child(
                        tool(&p, clickable(div().id("attach"), p.hover), "attach")
                            .on_click(cx.listener(|this, _, window, cx| this.choose_files(window, cx))),
                    )
                    .child(
                        tool(&p, clickable(div().id("emoji"), p.hover), "emoji")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(PickEmoji))),
                    )
                    .when(self.broadcast.is_none() && self.gifs, |d| {
                        d.child(
                            clickable(div().id("gif"), p.hover)
                                .h(px(28.))
                                .px(px(5.))
                                .flex()
                                .items_center()
                                .rounded(px(8.))
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PickGif)))
                                .child(
                                    div()
                                        .px(px(3.))
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(p.muted)
                                        .text_size(px(9.5))
                                        .font_weight(gpui_kit::FontWeight::BOLD)
                                        .text_color(p.muted)
                                        .child("GIF"),
                                ),
                        )
                    })
                    .when(self.broadcast.is_none(), |d| {
                        d.child(
                            tool(&p, clickable(div().id("voice"), p.hover), "mic")
                                .on_click(cx.listener(|this, _, _, cx| this.start_voice(cx))),
                        )
                        .child(
                            tool(&p, clickable(div().id("sticker"), p.hover), "sticker")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PickSticker))),
                        )
                        .child(
                            tool(&p, clickable(div().id("poll"), p.hover), "poll")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(PickPoll))),
                        )
                    }),
            )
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
                .child(crate::ui::tick_box(&p, on, 16., false))
                .child(tr!("Also send to the conversation"))
        });
        let suggestions = self.render_suggestions(&p, cx);
        div()
            .relative()
            .flex()
            .flex_col()
            .children(suggestions)
            .capture_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| this.key(ev, cx)))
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
            .children(self.render_tray(&p, cx))
            .children(also)
            .map(|d| match self.render_recording(&p, cx) {
                Some(recording) => d.child(recording),
                None => d.child(bar),
            })
    }
}
