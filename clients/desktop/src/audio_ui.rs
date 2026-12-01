//! A sound file or voice message under a message, as Discord draws it: a
//! play button, the waveform (the part heard in the accent; a click there
//! jumps), the time, and the file's name to save it. The first play
//! downloads and decodes it (audio.rs); one plays at a time.

use std::sync::Arc;

use flaq_core::models::FileEntry;
use flaq_core::uploads::download;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};

use crate::audio::{self, Pcm, Playing};
use crate::io::io;
use crate::message_files::Fetch;
use crate::palette::Palette;
use crate::ui::icon;
use crate::workspace::Workspace;
use crate::zoom::px;

const BARS: usize = crate::media_facts::BARS;
const BAR_W: f32 = 2.5;
const GAP: f32 = 2.;

/// A sound decoded, or being fetched (None).
pub type Decoded = Option<Arc<Pcm>>;

fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Workspace {
    /// Plays the file from `fraction` of the way in, or pauses it.
    pub fn play_audio(&mut self, f: &FileEntry, fraction: Option<f32>, cx: &mut Context<Self>) {
        if fraction.is_none() && self.playing.as_ref().is_some_and(|p| p.file_id == f.id) {
            audio::stop();
            self.playing = None;
            return cx.notify();
        }
        match self.sounds.get(&f.id) {
            Some(Some(pcm)) => {
                let pcm = pcm.clone();
                let from = fraction.map_or(0.0, |x| x * pcm.seconds());
                audio::play(pcm.clone(), from);
                self.playing =
                    Some(Playing { file_id: f.id, from, started: std::time::Instant::now(), length: pcm.seconds() });
                self.tick_audio(cx);
            }
            Some(None) => {}
            None => self.load_audio(f.clone(), true, cx),
        }
        cx.notify();
    }

    fn load_audio(&mut self, f: FileEntry, then_play: bool, cx: &mut Context<Self>) {
        self.sounds.insert(f.id, None);
        let client = self.client.clone();
        let ext = f.name.rsplit('.').next().unwrap_or_default().to_lowercase();
        cx.spawn(async move |this, cx| {
            let entry = f.clone();
            let bytes = io(async move { download(&client, &entry).await }).await;
            let pcm = match bytes {
                Ok(bytes) => cx.background_spawn(async move { audio::decode(bytes, &ext) }).await,
                Err(_) => None,
            };
            let _ = this.update(cx, |this, cx| match pcm {
                Some(pcm) => {
                    this.waveforms.insert(f.id, pcm.waveform(BARS));
                    this.sounds.insert(f.id, Some(Arc::new(pcm)));
                    if then_play {
                        this.play_audio(&f, Some(0.0), cx);
                    }
                }
                None => {
                    this.sounds.remove(&f.id);
                    this.error = Some(tr!("This sound can't be played here. Save it to play it in another app."));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Redraws while something plays, and stops at its end.
    fn tick_audio(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(150)).await;
                let Ok(going) = this.update(cx, |this, cx| {
                    cx.notify();
                    match &this.playing {
                        Some(p) if p.done() => {
                            this.playing = None;
                            false
                        }
                        Some(_) => true,
                        None => false,
                    }
                }) else {
                    return;
                };
                if !going {
                    return;
                }
            }
        })
        .detach();
    }

    pub fn audio_card(&self, f: &FileEntry, p: &Palette) -> Div {
        let playing = self.playing.as_ref().filter(|x| x.file_id == f.id);
        let length =
            self.sounds.get(&f.id).and_then(|s| s.as_ref()).map(|pcm| pcm.seconds()).or(f.duration.map(|d| d as f32));
        let at = playing.map(|x| x.at()).unwrap_or(0.0);
        let heard = length.map_or(0.0, |l| if l > 0.0 { at / l } else { 0.0 });
        let bars = self
            .waveforms
            .get(&f.id)
            .cloned()
            .or_else(|| crate::media_facts::bars(f))
            .unwrap_or_else(|| vec![0.25; BARS]);
        let loading = matches!(self.sounds.get(&f.id), Some(None));
        let (weak, entry) = (self.weak.clone(), f.clone());
        let button = div()
            .id(("audio-play", f.id as u64))
            .size(px(36.))
            .flex_none()
            .rounded_full()
            .bg(p.accent_fill)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |ws, cx| ws.play_audio(&entry, None, cx));
            })
            .child(icon(
                if loading {
                    "loading"
                } else if playing.is_some() {
                    "pause"
                } else {
                    "play"
                },
                18.,
                p.accent_ink,
            ));
        // Each bar a place to jump to, its whole height a target.
        let count = bars.len();
        let wave = bars.iter().enumerate().map(|(ix, h)| {
            let lit = (ix as f32 + 0.5) / count as f32 <= heard;
            let (weak, entry) = (self.weak.clone(), f.clone());
            div()
                .id(("audio-bar", (f.id as u64) << 8 | ix as u64))
                .w(px(BAR_W + GAP))
                .h_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |ws, cx| ws.play_audio(&entry, Some(ix as f32 / count as f32), cx));
                })
                .child(div().w(px(BAR_W)).h(px((24. * h).max(3.))).rounded(px(2.)).bg(if lit {
                    p.accent
                } else {
                    p.line_strong
                }))
        });
        let waveform = div().h(px(28.)).flex().items_center().children(wave);
        let time = match length {
            Some(l) => format!("{} / {}", clock(at), clock(l)),
            None => clock(0.0),
        };
        let (weak, keep) = (self.weak.clone(), f.clone());
        div().child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .w(px(380.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(f.name.clone()),
                        )
                        .child(
                            div()
                                .id(("audio-save", f.id as u64))
                                .cursor_pointer()
                                .on_click(move |_, _, cx| {
                                    let _ = weak.update(cx, |ws, cx| ws.fetch_file(keep.clone(), Fetch::Keep, cx));
                                })
                                .child(icon("download", 16., p.muted)),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(button)
                        .child(waveform)
                        .child(div().text_size(px(12.5)).text_color(p.muted).child(time)),
                ),
        )
    }
}
