//! A video under a message, played in place as Discord does: its poster
//! (the first picture, which the sender's app made) until played, then the
//! pictures as they decode (video.rs) with the sound (audio.rs) on the same
//! clock; a bar to pause, jump along and see the time, and a button to open
//! it in the computer's player. One plays at a time; a video this can't
//! decode (HEVC, say) opens in the computer's player instead.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::Instant;

use flaq_core::models::FileEntry;
use flaq_core::uploads::{download, thumb_bytes};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Image, ImageSource, ObjectFit, RenderImage, div, img};

use crate::audio::{self, Pcm};
use crate::io::io;
use crate::message_files::Fetch;
use crate::palette::Palette;
use crate::ui::icon;
use crate::video::{self, Clip, Frame};
use crate::workspace::Workspace;
use crate::zoom::px;

const WIDE: f32 = 400.;
const SEGMENTS: usize = 40;

/// A video ready to play: its picture track, its sound, and the decoder.
pub struct Opened {
    clip: Arc<Clip>,
    sound: Option<Arc<Pcm>>,
    /// OpenH264's, fetched only for H.264.
    library: Option<PathBuf>,
}

/// Videos opened (None while one is fetched), by file.
pub type Clips = HashMap<i64, Option<Arc<Opened>>>;

/// The video playing or paused.
pub struct Film {
    pub file_id: i64,
    opened: Arc<Opened>,
    rx: Option<Receiver<Frame>>,
    stop: Arc<AtomicBool>,
    started: Instant,
    from: f32,
    /// Where it stopped, while paused.
    paused: Option<f32>,
    shown: Option<Arc<RenderImage>>,
    waiting: Option<Frame>,
}

impl Film {
    fn at(&self) -> f32 {
        self.paused.unwrap_or_else(|| (self.from + self.started.elapsed().as_secs_f32()).min(self.opened.clip.seconds))
    }
}

fn clock(seconds: f32) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Workspace {
    /// Plays, pauses, or with `fraction` jumps; fetching and opening it first.
    pub fn play_video(&mut self, f: &FileEntry, fraction: Option<f32>, cx: &mut Context<Self>) {
        if fraction.is_none()
            && let Some(film) = self.film.as_mut().filter(|x| x.file_id == f.id)
        {
            match film.paused {
                Some(at) if at < film.opened.clip.seconds - 0.05 => return self.start_film(f.id, at, cx),
                Some(_) => return self.start_film(f.id, 0.0, cx),
                None => return self.pause_film(cx),
            }
        }
        match self.clips.get(&f.id) {
            Some(Some(opened)) => {
                let from = fraction.map_or(0.0, |x| x * opened.clip.seconds);
                self.start_film(f.id, from, cx);
            }
            Some(None) => {}
            None => self.open_video(f.clone(), cx),
        }
    }

    fn open_video(&mut self, f: FileEntry, cx: &mut Context<Self>) {
        self.clips.insert(f.id, None);
        cx.notify();
        let client = self.client.clone();
        let entry = f.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let bytes = download(&client, &entry).await.map_err(|e| e.message)?;
                let ext = if entry.mime.contains("webm") || entry.mime.contains("matroska") { "webm" } else { "mp4" };
                let (clip, sound) = tokio::task::spawn_blocking(move || {
                    let sound = audio::decode(bytes.clone(), ext).map(Arc::new);
                    video::open(bytes).map(|clip| (Arc::new(clip), sound))
                })
                .await
                .map_err(|e| e.to_string())??;
                let library = if clip.needs_h264() { Some(crate::h264::library().await?) } else { None };
                Ok::<_, String>(Opened { clip, sound, library })
            })
            .await;
            let _ = this.update(cx, |this, cx| match got {
                Ok(opened) => {
                    this.clips.insert(f.id, Some(Arc::new(opened)));
                    this.play_video(&f, Some(0.0), cx);
                }
                Err(err) => {
                    this.clips.remove(&f.id);
                    this.error = Some(err);
                    this.fetch_file(f.clone(), Fetch::View, cx);
                }
            });
        })
        .detach();
    }

    fn start_film(&mut self, file_id: i64, from: f32, cx: &mut Context<Self>) {
        let Some(Some(opened)) = self.clips.get(&file_id).cloned() else { return };
        self.stop_film(cx);
        audio::stop();
        self.playing = None;
        let (tx, rx) = sync_channel(6);
        let stop = Arc::new(AtomicBool::new(false));
        let (clip, library, halt) = (opened.clip.clone(), opened.library.clone(), stop.clone());
        std::thread::spawn(move || video::decode(clip, library, from, tx, halt));
        if let Some(pcm) = &opened.sound {
            audio::play(pcm.clone(), from);
        }
        let started = Instant::now();
        self.film =
            Some(Film { file_id, opened, rx: Some(rx), stop, started, from, paused: None, shown: None, waiting: None });
        self.tick_film(cx);
        cx.notify();
    }

    fn pause_film(&mut self, cx: &mut Context<Self>) {
        if let Some(film) = self.film.as_mut() {
            film.paused = Some(film.at());
            film.stop.store(true, Ordering::Relaxed);
            film.rx = None;
            audio::stop();
        }
        cx.notify();
    }

    /// The film let go: its decoding stopped, its picture dropped.
    fn stop_film(&mut self, cx: &mut Context<Self>) {
        if let Some(film) = self.film.take() {
            film.stop.store(true, Ordering::Relaxed);
            if let Some(shown) = film.shown {
                cx.drop_image(shown, None);
            }
        }
    }

    /// The picture for now; false once it ended or was paused.
    fn advance_film(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(film) = self.film.as_mut() else { return false };
        let Some(rx) = &film.rx else { return false };
        let at = film.at();
        loop {
            if film.waiting.is_none() {
                match rx.try_recv() {
                    Ok(frame) => film.waiting = Some(frame),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if at >= film.opened.clip.seconds - 0.05 {
                            film.paused = Some(film.opened.clip.seconds);
                            film.rx = None;
                            return false;
                        }
                        break;
                    }
                }
            }
            match film.waiting.take() {
                Some(frame) if frame.at <= at => {
                    if let Some(old) = film.shown.replace(frame.image) {
                        cx.drop_image(old, None);
                    }
                }
                other => {
                    film.waiting = other;
                    break;
                }
            }
        }
        cx.notify();
        true
    }

    fn tick_film(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(15)).await;
                let Ok(going) = this.update(cx, |this, cx| this.advance_film(cx)) else { return };
                if !going {
                    let _ = this.update(cx, |_, cx| cx.notify());
                    return;
                }
            }
        })
        .detach();
    }

    pub fn video_card(&self, f: &FileEntry, p: &Palette) -> Div {
        let film = self.film.as_ref().filter(|x| x.file_id == f.id);
        let (w, h) = (f.width.unwrap_or(16).max(1) as f32, f.height.unwrap_or(9).max(1) as f32);
        let height = (WIDE * h / w).clamp(120., 520.);
        let poster = f.thumb.as_deref().and_then(thumb_bytes).map(|(bytes, head)| {
            let format = if head.contains("webp") { gpui_kit::ImageFormat::Webp } else { gpui_kit::ImageFormat::Jpeg };
            Arc::new(Image::from_bytes(format, bytes))
        });
        let picture = match film.and_then(|x| x.shown.clone()) {
            Some(frame) => Some(
                img(ImageSource::Render(frame))
                    .id(("film", f.id as u64))
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
            ),
            None => poster.map(|i| img(i).size_full().object_fit(ObjectFit::Cover).into_any_element()),
        };
        let playing = film.is_some_and(|x| x.paused.is_none());
        let loading = matches!(self.clips.get(&f.id), Some(None));
        let length = film.map(|x| x.opened.clip.seconds).or(f.duration.map(|d| d as f32));
        let at = film.map(|x| x.at()).unwrap_or(0.0);
        let (weak, entry) = (self.weak.clone(), f.clone());
        let big = (!playing).then(|| {
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .size(px(56.))
                    .rounded_full()
                    .bg(gpui_kit::hsla(0., 0., 0., 0.6))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(if loading { "loading" } else { "play" }, 26., gpui_kit::white())),
            )
        });
        let screen = div()
            .id(("video", f.id as u64))
            .relative()
            .w(px(WIDE))
            .h(px(height))
            .bg(gpui_kit::black())
            .cursor_pointer()
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |ws, cx| ws.play_video(&entry, None, cx));
            })
            .children(picture)
            .children(big);
        div().child(
            div()
                .flex()
                .flex_col()
                .w(px(WIDE))
                .rounded(px(10.))
                .overflow_hidden()
                .border_1()
                .border_color(p.line)
                .child(screen)
                .child(self.video_bar(f, p, playing, at, length)),
        )
    }

    fn video_bar(&self, f: &FileEntry, p: &Palette, playing: bool, at: f32, length: Option<f32>) -> Div {
        let heard = length.map_or(0.0, |l| if l > 0.0 { at / l } else { 0.0 });
        let segments = (0..SEGMENTS).map(|ix| {
            let lit = (ix as f32 + 0.5) / SEGMENTS as f32 <= heard;
            let (weak, entry) = (self.weak.clone(), f.clone());
            div()
                .id(("video-seek", (f.id as u64) << 8 | ix as u64))
                .flex_1()
                .h(px(20.))
                .flex()
                .items_center()
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let _ = weak.update(cx, |ws, cx| ws.play_video(&entry, Some(ix as f32 / SEGMENTS as f32), cx));
                })
                .child(div().w_full().h(px(4.)).bg(if lit { p.accent } else { p.line_strong }))
        });
        let (weak, entry) = (self.weak.clone(), f.clone());
        let (open_weak, open_entry) = (self.weak.clone(), f.clone());
        let time = match length {
            Some(l) => format!("{} / {}", clock(at), clock(l)),
            None => clock(at),
        };
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .py(px(6.))
            .bg(p.surface)
            .child(
                div()
                    .id(("video-toggle", f.id as u64))
                    .cursor_pointer()
                    .on_click(move |_, _, cx| {
                        let _ = weak.update(cx, |ws, cx| ws.play_video(&entry, None, cx));
                    })
                    .child(icon(if playing { "pause" } else { "play" }, 16., p.ink)),
            )
            .child(div().flex().flex_1().children(segments))
            .child(div().text_size(px(12.)).text_color(p.muted).child(time))
            .child(
                div()
                    .id(("video-open", f.id as u64))
                    .cursor_pointer()
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(tr!("Open in your video player")).build(window, cx)
                    })
                    .on_click(move |_, _, cx| {
                        let _ = open_weak.update(cx, |ws, cx| ws.fetch_file(open_entry.clone(), Fetch::View, cx));
                    })
                    .child(icon("external", 15., p.muted)),
            )
    }
}
