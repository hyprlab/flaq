//! The composer's microphone: a voice message recorded and sent, as
//! Discord's phone app does. While recording the composer shows how long,
//! Cancel and Send; Send encodes it (recorder.rs) and sends it on its own,
//! sealed like any file, with its length and waveform.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};

use crate::composer::Composer;
use crate::palette::Palette;
use crate::ui::{clickable, icon};
use crate::zoom::px;

impl Composer {
    pub fn start_voice(&mut self, cx: &mut Context<Self>) {
        match crate::recorder::start() {
            Ok(recording) => {
                self.recording = Some(recording);
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                        let Ok(on) = this.update(cx, |this, cx| {
                            cx.notify();
                            let long = this.recording.as_ref().is_some_and(|r| r.seconds() >= crate::recorder::LONGEST);
                            if long {
                                this.stop_voice(true, cx);
                            }
                            this.recording.is_some()
                        }) else {
                            return;
                        };
                        if !on {
                            return;
                        }
                    }
                })
                .detach();
            }
            Err(err) => cx.emit(crate::composer::Refused(err)),
        }
        cx.notify();
    }

    /// Stops recording; with `send`, encodes it and sends it once uploaded.
    pub fn stop_voice(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(recording) = self.recording.take() else { return };
        cx.notify();
        if !send {
            recording.cancel();
            return;
        }
        cx.spawn(async move |this, cx| {
            let samples = cx.background_spawn(async move { recording.finish() }).await;
            // Under a quarter second: no microphone, or nothing said.
            if samples.len() < crate::recorder::RATE as usize / 4 {
                let _ = this.update(cx, |_, cx| {
                    cx.emit(crate::composer::Refused(tr!(
                        "No sound came from the microphone. Check it's connected and allowed."
                    )))
                });
                return;
            }
            let ogg = cx.background_spawn(async move { crate::recorder::encode(&samples) }).await;
            let _ = this.update(cx, |this, cx| match ogg {
                Some(bytes) => {
                    // Translators: the file name a voice message is sent with.
                    let name = format!("{}.ogg", tr!("voice-message"));
                    this.voice_key = Some(this.attach_bytes(name, bytes, cx));
                }
                None => cx.emit(crate::composer::Refused(tr!("The recording couldn't be encoded."))),
            });
        })
        .detach();
    }

    /// Where the tools were, while recording.
    pub fn render_recording(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let recording = self.recording.as_ref()?;
        let s = recording.seconds() as u64;
        let button = |id: &'static str, glyph: &'static str, fill, ink| {
            clickable(div().id(id), p.hover)
                .size(px(32.))
                .rounded(px(9.))
                .bg(fill)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, 16., ink))
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .pt(px(4.))
                .pb(px(6.))
                .child(div().size(px(10.)).rounded_full().bg(p.dnd))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.ink)
                        .child(tr!("Recording {time}", time = format!("{}:{:02}", s / 60, s % 60))),
                )
                .child(
                    button("voice-cancel", "close", p.field, p.muted)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_voice(false, cx))),
                )
                .child(
                    button("voice-send", "send", p.accent_fill, p.accent_ink)
                        .on_click(cx.listener(|this, _, _, cx| this.stop_voice(true, cx))),
                ),
        )
    }
}
