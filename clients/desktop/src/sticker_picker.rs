//! Stickers, as Discord has them: the composer's sticker button opens the
//! server's stickers, a click sends one on its own, and a sticker message
//! draws it large. Which sticker is sealed in the message; the pictures are
//! the server's (flaq_core::stickers), added in Server settings > Stickers.

use flaq_core::conversation::{Outgoing, Place};
use flaq_core::models::Sticker;
use flaq_core::stickers::StickerRef;
use gpui_kit::prelude::*;
use gpui_kit::{App, AppContext, Context, Div, EventEmitter, FocusHandle, ObjectFit, Window, div, img};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::palette;
use crate::workspace::Workspace;
use crate::zoom::px;

const TILE: f32 = 100.;
const SHOWN: f32 = 160.;

/// The sticker chosen, to send.
pub struct StickerChosen(pub StickerRef);

pub struct StickerPicker {
    /// Each sticker, its picture's full address.
    stickers: Vec<(Sticker, String)>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for StickerPicker {}
impl EventEmitter<StickerChosen> for StickerPicker {}

impl Render for StickerPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let tiles = self.stickers.iter().map(|(s, url)| {
            let chosen = StickerRef { id: s.id, name: s.name.clone() };
            let name = s.name.clone();
            div()
                .id(("sticker-pick", s.id as u64))
                .size(px(TILE))
                .p(px(6.))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|d| d.bg(p.hover))
                .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(name.clone()).build(window, cx))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(StickerChosen(chosen.clone()))))
                .children(crate::pictures::picture(url, cx).map(|i| {
                    img(i).id(("sticker-pick-picture", s.id as u64)).size_full().object_fit(ObjectFit::Contain)
                }))
        });
        let body = if self.stickers.is_empty() {
            div()
                .text_size(px(14.))
                .text_color(p.muted)
                .child(tr!("No stickers here yet. Anyone can add one in Server settings > Stickers."))
        } else {
            div().w(px(4. * TILE + 18.)).flex().flex_wrap().gap(px(6.)).children(tiles)
        };
        frame(&p, tr!("Stickers"), &self.focus, closer(cx), body)
    }
}

/// A sticker in its message, large; its name when the server no longer has it.
pub fn sticker_face(ws: &Workspace, s: &StickerRef, message_id: i64, cx: &App) -> Div {
    let p = palette(cx);
    let picture =
        ws.stickers.iter().find(|(known, _)| known.id == s.id).and_then(|(_, url)| crate::pictures::picture(url, cx));
    match picture {
        Some(i) => div()
            .size(px(SHOWN))
            .child(img(i).id(("sticker", message_id as u64)).size_full().object_fit(ObjectFit::Contain)),
        None => div().text_size(px(14.)).italic().text_color(p.muted).child(tr!("Sticker: {name}", name = s.name)),
    }
}

impl Workspace {
    /// The server's stickers, their pictures fetched.
    pub fn take_stickers(&mut self, list: Vec<Sticker>, cx: &mut Context<Self>) {
        self.stickers = list
            .into_iter()
            .map(|s| {
                let url = self.full_address(&s.url);
                self.fetch_picture(&url, cx);
                (s, url)
            })
            .collect();
    }

    /// Someone added or removed a sticker: the list again.
    pub fn reload_stickers(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(list) = io(async move { flaq_core::stickers::list(&client).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.take_stickers(list, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn open_stickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stickers = self.stickers.clone();
        let view = cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            StickerPicker { stickers, focus }
        });
        let chosen = cx.subscribe_in(&view, window, |this, _, ev: &StickerChosen, window, cx| {
            this.close_overlay(window, cx);
            if let Some(conv) = this.active {
                let out = Outgoing { sticker: Some(ev.0.clone()), ..Outgoing::default() };
                this.send_to(conv, out, Place::default(), cx);
            }
        });
        chosen.detach();
        self.show_dialog(view, window, cx);
    }
}
