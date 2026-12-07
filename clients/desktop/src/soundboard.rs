//! The soundboard in the call you're in, as Discord's: a grid of sounds,
//! Flaq's own and the server's, that plays the one chosen to everyone in the
//! call. Flaq's own are made here, as its chimes are; the server's are
//! fetched once and kept. Each plays mixed into the call's sound, so it
//! goes to the call's speakers and stays quiet while you're deafened.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use flaq_core::call::SoundRef;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Pixels, Point, Window, div};

use crate::call_audio::{FRAME, RATE, Voices};
use crate::palette::Palette;
use crate::popover::Popover;
use crate::ui::{clickable, label, menu_panel};
use crate::workspace::Workspace;
use crate::zoom::px;

/// Flaq's own sounds: their names on the server, emoji, and names shown.
pub const DEFAULTS: [(&str, &str, &str); 4] = [
    ("ding", "🔔", tr_noop!("Ding")),
    ("tada", "🎉", tr_noop!("Ta-da")),
    ("boing", "🦘", tr_noop!("Boing")),
    ("applause", "👏", tr_noop!("Applause")),
];

/// Sounds play under keys of their own, apart from everyone's voices.
const KEY: i64 = -1_000_000_000;

/// One of Flaq's own, made: 48 kHz mono.
fn made(name: &str) -> Vec<i16> {
    let seconds = if name == "applause" { 2.2 } else { 1.2 };
    let n = (RATE as f32 * seconds) as usize;
    let mut seed = 12_345u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 9) as f32 / (1 << 22) as f32 - 1.
    };
    (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let s = match name {
                "ding" => {
                    [1., 2.76, 5.4]
                        .iter()
                        .zip([1., 0.4, 0.2])
                        .map(|(f, a)| a * (TAU * 1046.5 * f * t).sin())
                        .sum::<f32>()
                        * (-t * 3.5).exp()
                }
                "tada" => {
                    let note = [523.3, 659.3, 784.0, 1046.5][((t / 0.12) as usize).min(3)];
                    let (wave, start) =
                        ((TAU * note * t).sin() + 0.3 * (TAU * note * 2. * t).sin(), (t / 0.12).floor() * 0.12);
                    wave * (-(t - start) * if note > 1000. { 2.5 } else { 9. }).exp()
                }
                "boing" => {
                    (TAU * (180. + 600. * (-t * 6.).exp()) * t + 4. * (TAU * 12. * t).sin()).sin() * (-t * 2.8).exp()
                }
                _ => {
                    // Claps: bursts of noise, many at once, thinning out.
                    let clap =
                        ((t * 23.).fract() < 0.18) as i32 as f32 + ((t * 31. + 0.3).fract() < 0.15) as i32 as f32;
                    noise() * 0.5 * clap * (1. - t / seconds).max(0.)
                }
            };
            (s * 0.35 * 32_767.).clamp(-32_768., 32_767.) as i16
        })
        .collect()
}

/// The server's sounds, decoded at 48 kHz mono, by id.
fn decoded() -> &'static Mutex<HashMap<i64, Arc<Vec<i16>>>> {
    static CACHE: OnceLock<Mutex<HashMap<i64, Arc<Vec<i16>>>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// A decoded file as 48 kHz mono, at its volume.
fn to_call(pcm: &crate::audio::Pcm, volume: f32) -> Vec<i16> {
    let channels = pcm.channels.max(1) as usize;
    let step = pcm.rate as f32 / RATE as f32;
    let frames = pcm.samples.len() / channels;
    let out_len = (frames as f32 / step) as usize;
    (0..out_len)
        .map(|i| {
            let at = ((i as f32 * step) as usize).min(frames.saturating_sub(1)) * channels;
            let sum: i32 = pcm.samples[at..at + channels].iter().map(|s| *s as i32).sum();
            ((sum / channels as i32) as f32 * volume) as i16
        })
        .collect()
}

/// Plays samples into the call's sound as fast as it plays, staying 60
/// milliseconds ahead so the speakers never run dry of it.
fn feed(voices: Voices, samples: Arc<Vec<i16>>, slot: i64) {
    std::thread::spawn(move || {
        for (n, chunk) in samples.chunks(FRAME * 2).enumerate() {
            voices.push(slot, chunk);
            if n >= 2 {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        std::thread::sleep(Duration::from_millis(200));
        voices.remove(slot);
    });
}

impl Workspace {
    /// call.sound: someone in your call played a sound; it plays here.
    pub fn on_call_sound(&mut self, e: &serde_json::Value, cx: &mut Context<Self>) {
        let conv_id = e["conversation_id"].as_i64().unwrap_or_default();
        let Some(call) = self.my_call(cx).filter(|c| c.read(cx).conv_id == conv_id) else { return };
        let voices = call.read(cx).engine.voices.clone();
        let slot = KEY - e["user_id"].as_i64().unwrap_or_default();
        if let Some(name) = e["default"].as_str() {
            return feed(voices, Arc::new(made(name)), slot);
        }
        let Some(sound) = e["sound_id"].as_i64().and_then(|id| self.soundboard.iter().find(|s| s.id == id)).cloned()
        else {
            return;
        };
        if let Some(ready) = decoded().lock().unwrap().get(&sound.id).cloned() {
            return feed(voices, ready, slot);
        }
        let client = self.client.clone();
        crate::io::spawn(async move {
            let Ok(bytes) = client.bytes(&sound.url).await else { return };
            let Some(pcm) = crate::audio::decode(bytes, "") else { return };
            let ready = Arc::new(to_call(&pcm, sound.volume));
            decoded().lock().unwrap().insert(sound.id, ready.clone());
            feed(voices, ready, slot);
        });
    }

    /// soundboard.changed: the server's sounds, again.
    pub fn load_soundboard(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(list) = crate::io::io(async move { flaq_core::call::sounds(&client).await }).await {
                let _ = this.update(cx, |this, cx| {
                    this.soundboard = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn open_soundboard(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_popover(Popover::Soundboard { at }, window, cx);
    }

    /// The grid: Flaq's own sounds, then the server's.
    pub fn soundboard_panel(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let own =
            DEFAULTS.map(|(name, emoji, shown)| (SoundRef::Default(name.into()), emoji.to_owned(), tr_dyn!(shown)));
        let server = self.soundboard.iter().map(|s| (SoundRef::Server(s.id), s.emoji.clone(), s.name.clone()));
        let tiles: Vec<_> = own
            .into_iter()
            .chain(server)
            .enumerate()
            .map(|(n, (sound, emoji, name))| {
                clickable(div().id(("sound", n)), p.hover)
                    .w(px(96.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(4.))
                    .py(px(10.))
                    .rounded(px(10.))
                    .bg(p.wash)
                    .on_click(cx.listener(move |this, _, _, cx| this.play_sound(sound.clone(), cx)))
                    .child(div().text_size(px(22.)).child(emoji))
                    .child(
                        div()
                            .w_full()
                            .px(px(6.))
                            .text_center()
                            .truncate()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
            })
            .collect();
        menu_panel(p, 336.)
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().px(px(4.)).child(label(p, tr!("Soundboard"))))
            .child(div().flex().flex_wrap().gap(px(8.)).children(tiles))
    }

    fn play_sound(&mut self, sound: SoundRef, cx: &mut Context<Self>) {
        let Some(call) = self.my_call(cx) else { return };
        let (client, conv_id) = (self.client.clone(), call.read(cx).conv_id);
        cx.spawn(async move |this, cx| {
            let done = crate::io::io(async move { flaq_core::call::play_sound(&client, conv_id, &sound).await }).await;
            if let Err(err) = done {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
