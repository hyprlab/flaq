//! Files attached in the composer: chosen with the system's file chooser,
//! each sealed and uploaded at once (flaq_core::uploads), waiting in a tray
//! with its name, size and state until the message that carries them is
//! sent. One that failed says why and can be taken out. A video others
//! couldn't all play (HEVC) is converted to H.264 first (convert.rs).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use flaq_core::models::FileEntry;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, PathPromptOptions, Stateful, Window, div};

use crate::composer::Composer;
use crate::io::io;
use crate::palette::Palette;
use crate::ui::{clickable, icon};
use crate::zoom::px;

pub enum State {
    /// Being converted to H.264: how far along, in percent.
    Converting(Arc<AtomicU8>),
    Uploading,
    Ready(FileEntry),
    Failed(String),
}

/// Where an attached file's bytes come from.
enum Source {
    Path(PathBuf),
    Bytes(Vec<u8>),
}

pub struct Upload {
    pub name: String,
    pub size: u64,
    pub state: State,
    /// Which of the tray's uploads this is, for when one finishes.
    pub key: u64,
    /// Sent as a spoiler (or named SPOILER_..., as Discord takes it), and
    /// its description, for those who can't see it.
    pub spoiler: bool,
    pub alt: String,
}

/// The describe button on an upload: the workspace asks for its alt text.
pub struct Describe {
    pub key: u64,
    pub alt: String,
}

impl gpui_kit::EventEmitter<Describe> for Composer {}

fn tray_button(p: &Palette, id: (&'static str, u64), glyph: &'static str, color: gpui_kit::Hsla) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .size(px(22.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .child(icon(glyph, 14., color))
}

/// 3.4 MB, 820 KB, 12 bytes, with the language's decimal point.
pub fn size_text(bytes: u64) -> String {
    if bytes < 1000 {
        return trn!("{n} byte", "{n} bytes", bytes);
    }
    let (mut n, mut unit) = (bytes as f64 / 1024., 0);
    while n >= 1000. && unit < 2 {
        (n, unit) = (n / 1024., unit + 1);
    }
    let size = flaq_i18n::formats::number(n, if n < 10. { 1 } else { 0 }, crate::I18N_DOMAIN);
    match unit {
        // Translators: a file's size in kilobytes; {size} is the number.
        0 => tr!("{size} KB", size = size),
        1 => tr!("{size} MB", size = size),
        _ => tr!("{size} GB", size = size),
    }
}

impl Composer {
    pub fn choose_files(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: true, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let _ = this.update(cx, |this, cx| {
                for path in paths {
                    this.attach(path, cx);
                }
            });
        })
        .detach();
    }

    /// A file from this computer: chosen, or dropped on the conversation.
    pub fn attach(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or_default();
        self.start_upload(name, size, Source::Path(path), cx);
    }

    /// A picture pasted from the clipboard.
    pub fn attach_pasted(&mut self, image: gpui_kit::Image, cx: &mut Context<Self>) {
        let ext = match image.format {
            gpui_kit::ImageFormat::Jpeg => "jpg",
            gpui_kit::ImageFormat::Gif => "gif",
            gpui_kit::ImageFormat::Webp => "webp",
            _ => "png",
        };
        // Translators: the name a pasted picture is sent with; {ext} is its kind, such as png.
        let name = tr!("pasted-image.{ext}", ext = ext);
        self.start_upload(name, image.bytes.len() as u64, Source::Bytes(image.bytes), cx);
    }

    /// Bytes made here (a voice message): the tray's key it uploads under.
    pub fn attach_bytes(&mut self, name: String, bytes: Vec<u8>, cx: &mut Context<Self>) -> u64 {
        let size = bytes.len() as u64;
        self.start_upload(name, size, Source::Bytes(bytes), cx)
    }

    fn start_upload(&mut self, name: String, size: u64, source: Source, cx: &mut Context<Self>) -> u64 {
        let key = self.tray.iter().map(|u| u.key + 1).max().unwrap_or(0);
        let spoiler = name.starts_with("SPOILER_");
        self.tray.push(Upload { name: name.clone(), size, state: State::Uploading, key, spoiler, alt: String::new() });
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let read = io(async move {
                match source {
                    Source::Path(path) => {
                        tokio::fs::read(&path).await.map_err(|e| flaq_core::api::ApiError::new(e.to_string()))
                    }
                    Source::Bytes(bytes) => Ok(bytes),
                }
            })
            .await;
            let done = match read {
                Err(err) => Err(err),
                Ok(data) => {
                    let (data, name) = if crate::convert::wanted(&data, flaq_core::uploads::mime_of(&name)) {
                        let progress = Arc::new(AtomicU8::new(0));
                        let _ = this.update(cx, |this, cx| this.converting(key, progress.clone(), cx));
                        let (data, name) = io(converted(data, name, progress)).await;
                        let size = data.len() as u64;
                        let _ = this.update(cx, |this, cx| {
                            if let Some(u) = this.tray.iter_mut().find(|u| u.key == key) {
                                (u.name, u.size, u.state) = (name.clone(), size, State::Uploading);
                            }
                            cx.notify();
                        });
                        (data, name)
                    } else {
                        (data, name)
                    };
                    io(async move {
                        let facts = crate::media_facts::of(&data, &name).await;
                        flaq_core::uploads::upload_with(&client, data, &name, facts).await
                    })
                    .await
                }
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(u) = this.tray.iter_mut().find(|u| u.key == key) {
                    u.state = match done {
                        Ok(entry) => State::Ready(entry),
                        Err(err) => State::Failed(err.message),
                    };
                }
                this.send_voice(key, cx);
                cx.notify();
            });
        })
        .detach();
        key
    }

    /// An upload being converted, redrawn as it goes.
    fn converting(&mut self, key: u64, progress: Arc<AtomicU8>, cx: &mut Context<Self>) {
        if let Some(u) = self.tray.iter_mut().find(|u| u.key == key) {
            u.state = State::Converting(progress);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let still = this.update(cx, |this, cx| {
                    cx.notify();
                    this.tray.iter().any(|u| u.key == key && matches!(u.state, State::Converting(_)))
                });
                if !matches!(still, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// A voice message uploaded: sent at once, on its own.
    fn send_voice(&mut self, key: u64, cx: &mut Context<Self>) {
        if self.voice_key != Some(key) {
            return;
        }
        self.voice_key = None;
        let Some(at) = self.tray.iter().position(|u| u.key == key) else { return };
        if let State::Ready(entry) = self.tray.remove(at).state {
            let out = flaq_core::conversation::Outgoing { files: vec![entry], ..Default::default() };
            cx.emit(crate::composer::Submit(out, false));
        }
    }

    /// The files to send, or None while any is still uploading.
    pub fn ready_files(&self) -> Option<Vec<FileEntry>> {
        let mut out = Vec::new();
        for u in &self.tray {
            match &u.state {
                State::Converting(_) | State::Uploading => return None,
                State::Ready(entry) => out.push(FileEntry { spoiler: u.spoiler, alt: u.alt.clone(), ..entry.clone() }),
                State::Failed(_) => {}
            }
        }
        Some(out)
    }

    pub fn set_alt(&mut self, key: u64, alt: String, cx: &mut Context<Self>) {
        if let Some(u) = self.tray.iter_mut().find(|u| u.key == key) {
            u.alt = alt;
            cx.notify();
        }
    }

    fn toggle_spoiler(&mut self, key: u64, cx: &mut Context<Self>) {
        if let Some(u) = self.tray.iter_mut().find(|u| u.key == key) {
            u.spoiler = !u.spoiler;
            cx.notify();
        }
    }

    fn remove(&mut self, key: u64, cx: &mut Context<Self>) {
        self.tray.retain(|u| u.key != key);
        cx.notify();
    }

    pub fn render_tray(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        if self.tray.is_empty() {
            return None;
        }
        let items = self.tray.iter().map(|u| {
            let (status, color) = match &u.state {
                State::Converting(done) => {
                    (tr!("Converting to H.264… {n}%", n = done.load(Ordering::Relaxed)), p.muted)
                }
                State::Uploading => (tr!("Uploading…"), p.muted),
                State::Ready(_) => (size_text(u.size), p.muted),
                State::Failed(why) => (why.clone(), p.danger),
            };
            let (key, spoiler, alt) = (u.key, u.spoiler, u.alt.clone());
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .max_w(px(260.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(10.))
                .bg(p.field)
                .border_1()
                .border_color(p.line)
                .child(icon("file", 18., p.muted))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).truncate().child(u.name.clone()),
                        )
                        .child(div().text_size(px(12.)).text_color(color).truncate().child(status)),
                )
                .child(
                    tray_button(
                        p,
                        ("tray-spoiler", key),
                        if u.spoiler { "eye-off" } else { "eye" },
                        if u.spoiler { p.accent } else { p.muted },
                    )
                    .tooltip(move |window, cx| {
                        let tip = if spoiler { tr!("Show it") } else { tr!("Mark as spoiler") };
                        gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
                    })
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_spoiler(key, cx))),
                )
                .child(
                    tray_button(p, ("tray-describe", key), "edit", if u.alt.is_empty() { p.muted } else { p.accent })
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(tr!("Describe it")).build(window, cx)
                        })
                        .on_click(cx.listener(move |_, _, _, cx| cx.emit(Describe { key, alt: alt.clone() }))),
                )
                .child(
                    tray_button(p, ("tray-remove", key), "close", p.muted)
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(key, cx))),
                )
        });
        Some(div().flex().flex_wrap().gap(px(6.)).px(px(12.)).pb(px(6.)).children(items))
    }
}

/// A video converted to H.264 (convert.rs), named .mp4; as it was if it
/// can't be.
async fn converted(data: Vec<u8>, name: String, progress: Arc<AtomicU8>) -> (Vec<u8>, String) {
    let Ok(library) = crate::h264::library().await else { return (data, name) };
    let data = Arc::new(data);
    let source = data.clone();
    let made = tokio::task::spawn_blocking(move || {
        let tell = |done: f32| progress.store((done * 100.0) as u8, Ordering::Relaxed);
        crate::convert::convert(&source, &library, &tell)
    })
    .await;
    match made {
        Ok(Ok(mp4)) => {
            let stem = name.rsplit_once('.').map_or(name.as_str(), |(stem, _)| stem);
            (mp4, format!("{stem}.mp4"))
        }
        _ => (Arc::try_unwrap(data).unwrap_or_else(|shared| (*shared).clone()), name),
    }
}
