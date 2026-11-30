//! Files attached in the composer: chosen with the system's file chooser,
//! each sealed and uploaded at once (flaq_core::uploads), waiting in a tray
//! with its name, size and state until the message that carries them is
//! sent. One that failed says why and can be taken out.

use std::path::PathBuf;

use flaq_core::models::FileEntry;
use flaq_core::uploads::upload;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, PathPromptOptions, Window, div, px};

use crate::composer::Composer;
use crate::io::io;
use crate::palette::Palette;
use crate::ui::{clickable, icon};

pub enum State {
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

    fn start_upload(&mut self, name: String, size: u64, source: Source, cx: &mut Context<Self>) {
        let key = self.tray.iter().map(|u| u.key + 1).max().unwrap_or(0);
        self.tray.push(Upload { name: name.clone(), size, state: State::Uploading, key });
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                let data = match source {
                    Source::Path(path) => {
                        tokio::fs::read(&path).await.map_err(|e| flaq_core::api::ApiError::new(e.to_string()))?
                    }
                    Source::Bytes(bytes) => bytes,
                };
                upload(&client, data, &name).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                if let Some(u) = this.tray.iter_mut().find(|u| u.key == key) {
                    u.state = match done {
                        Ok(entry) => State::Ready(entry),
                        Err(err) => State::Failed(err.message),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The files to send, or None while any is still uploading.
    pub fn ready_files(&self) -> Option<Vec<FileEntry>> {
        let mut out = Vec::new();
        for u in &self.tray {
            match &u.state {
                State::Uploading => return None,
                State::Ready(entry) => out.push(entry.clone()),
                State::Failed(_) => {}
            }
        }
        Some(out)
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
                State::Uploading => (tr!("Uploading…"), p.muted),
                State::Ready(_) => (size_text(u.size), p.muted),
                State::Failed(why) => (why.clone(), p.danger),
            };
            let key = u.key;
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
                    clickable(div().id(("tray-remove", key)), p.hover)
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(6.))
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(key, cx)))
                        .child(icon("close", 14., p.muted)),
                )
        });
        Some(div().flex().flex_wrap().gap(px(6.)).px(px(12.)).pb(px(6.)).children(items))
    }
}
