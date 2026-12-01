//! The files a message carries: a picture's preview (opened in the
//! viewer on a click, viewer.rs), and a card for any other file (saved to
//! Downloads on a click). Each is downloaded and opened with the key the
//! message holds (flaq_core::uploads::download).

use std::path::PathBuf;

use flaq_core::models::FileEntry;
use flaq_core::uploads::{download, kind_of};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, ObjectFit, div, img};

use crate::composer_files::size_text;
use crate::io::io;
use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::icon;
use crate::workspace::Workspace;
use crate::zoom::px;

/// Opening for a look (a picture): the cache. Keeping: Downloads.
#[derive(Clone, Copy)]
pub enum Fetch {
    View,
    Keep,
}

/// A file name someone else chose, made safe to save on every system: no
/// folders (`/`, and on Windows `\` and a drive's `:`), none of the
/// characters Windows refuses, none of its device names (CON, NUL, COM1),
/// and no dots or spaces at the end, which Windows drops.
fn safe_name(name: &str) -> String {
    let clean: String =
        name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    match clean {
        "" => "file".to_owned(),
        c if device => format!("_{c}"),
        c => c.to_owned(),
    }
}

/// A name for `name` in `dir` that doesn't overwrite anything there.
fn free_path(dir: PathBuf, name: &str) -> PathBuf {
    let clean = safe_name(name);
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_owned(), format!(".{e}")),
        _ => (clean.clone(), String::new()),
    };
    (0..)
        .map(|n| dir.join(if n == 0 { clean.clone() } else { format!("{stem} ({n}){ext}") }))
        .find(|p| !p.exists())
        .expect("some name is free")
}

fn place_for(entry: &FileEntry, fetch: Fetch) -> PathBuf {
    match fetch {
        Fetch::View => {
            let dir = std::env::temp_dir().join("flaq-files");
            let _ = std::fs::create_dir_all(&dir);
            dir.join(format!("{}-{}", entry.id, safe_name(&entry.name)))
        }
        Fetch::Keep => {
            let dir = directories::UserDirs::new()
                .and_then(|d| d.download_dir().map(|p| p.to_path_buf()))
                .unwrap_or_else(std::env::temp_dir);
            free_path(dir, &entry.name)
        }
    }
}

impl Workspace {
    pub fn fetch_file(&mut self, entry: FileEntry, fetch: Fetch, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let path = place_for(&entry, fetch);
        cx.spawn(async move |this, cx| {
            let saved = io(async move {
                let data = download(&client, &entry).await?;
                tokio::fs::write(&path, data).await.map_err(|e| flaq_core::api::ApiError::new(e.to_string()))?;
                Ok::<_, flaq_core::api::ApiError>(path)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match saved {
                    Ok(path) => match fetch {
                        Fetch::View => cx.open_with_system(&path),
                        Fetch::Keep => cx.reveal_path(&path),
                    },
                    Err(err) => this.error = Some(tr!("Could not open the file: {error}", error = err.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// A label over a picture: SPOILER in its middle, ALT in its corner.
fn badge(text: String) -> Div {
    div()
        .px(px(7.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(gpui_kit::hsla(0., 0., 0., 0.7))
        .text_color(gpui_kit::white())
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .child(text)
}

pub fn picture(ws: &Workspace, row: &Row, f: &FileEntry) -> Option<Div> {
    let shown = row.thumbs.get(&f.id)?.clone();
    let hidden = f.spoiler && !ws.revealed_files.contains(&f.id);
    let image = if hidden { row.veils.get(&f.id).cloned() } else { Some(shown) };
    let (w, h) = (f.width.unwrap_or(400).max(1) as f32, f.height.unwrap_or(300).max(1) as f32);
    let scale = (360. / w).min(280. / h).min(1.);
    let (weak, id, alt) = (ws.weak.clone(), f.id, f.alt.clone());
    let face = div()
        .id(("picture", f.id as u64))
        .relative()
        .w(px(w * scale))
        .h(px(h * scale))
        .rounded(px(10.))
        .overflow_hidden()
        .bg(gpui_kit::hsla(0., 0., 0.5, 0.3))
        .cursor_pointer()
        .on_click(move |_, window, cx: &mut App| {
            let _ = weak.update(cx, |ws, cx| {
                if hidden {
                    ws.revealed_files.insert(id);
                    cx.notify();
                } else {
                    ws.view_picture(id, window, cx);
                }
            });
        })
        .children(image.map(|i| img(i).size_full().rounded(px(10.)).object_fit(ObjectFit::Cover)))
        .when(!hidden && crate::animated::moves(f), |d| {
            // The id keeps which frame it's on between draws.
            let playing = img(crate::animated::source(&ws.client, f))
                .id(("playing", id as u64))
                .size_full()
                .object_fit(ObjectFit::Cover);
            d.child(div().absolute().inset_0().rounded(px(10.)).overflow_hidden().child(playing))
        })
        .when(hidden, |d| {
            d.child(div().absolute().inset_0().flex().items_center().justify_center().child(badge(tr!("SPOILER"))))
        })
        .when(!hidden && !alt.is_empty(), |d| {
            d.child(
                div()
                    .id(("alt", id as u64))
                    .absolute()
                    .left(px(8.))
                    .bottom(px(8.))
                    .tooltip(move |window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(alt.clone()).build(window, cx)
                    })
                    .child(badge(tr!("ALT"))),
            )
        });
    Some(div().child(face))
}

fn card(ws: &Workspace, f: &FileEntry, p: &Palette) -> Div {
    let glyph = match kind_of(&f.mime) {
        "image" => "image",
        "video" => "video",
        "audio" => "volume",
        _ => "file",
    };
    let (weak, entry, hover) = (ws.weak.clone(), f.clone(), p.hover);
    // A video plays in the computer's own player until the app plays one in place.
    let video = glyph == "video";
    let (tip, fetch) = if video {
        (tr!("Play {name} in your video player", name = f.name), Fetch::View)
    } else {
        (tr!("Save {name} to Downloads", name = f.name), Fetch::Keep)
    };
    div().child(
        div()
            .id(("file", f.id as u64))
            .flex()
            .items_center()
            .gap(px(10.))
            .w(px(320.))
            .px(px(12.))
            .py(px(9.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .tooltip(move |window, cx| gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
            .on_click(move |_, _, cx: &mut App| {
                let _ = weak.update(cx, |ws, cx| ws.fetch_file(entry.clone(), fetch, cx));
            })
            .child(
                div()
                    .size(px(36.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(9.))
                    .bg(p.field)
                    .child(icon(glyph, 18., p.muted)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(f.name.clone()))
                    .child(div().text_size(px(12.5)).text_color(p.muted).child(size_text(f.size.max(0) as u64))),
            )
            .child(div().ml_auto().child(icon(if video { "play" } else { "download" }, 17., p.muted))),
    )
}

/// The files under a message's text.
pub fn files(ws: &Workspace, row: &Row, p: &Palette) -> Option<Div> {
    let flaq_core::conversation::Body::Text { files, .. } = &row.body else { return None };
    if files.is_empty() {
        return None;
    }
    let items = files.iter().map(|f| {
        picture(ws, row, f).unwrap_or_else(|| match kind_of(&f.mime) {
            "audio" => ws.audio_card(f, p),
            "video" if matches!(f.mime.as_str(), "video/mp4" | "video/quicktime") => ws.video_card(f, p),
            _ => card(ws, f, p),
        })
    });
    Some(div().flex().flex_col().gap(px(6.)).mt(px(6.)).children(items))
}

#[cfg(test)]
mod tests {
    use super::safe_name;

    #[test]
    fn names_stay_in_their_folder() {
        assert_eq!(safe_name("report.pdf"), "report.pdf");
        assert_eq!(safe_name("../../.bashrc"), ".._.._.bashrc");
        assert_eq!(safe_name("..\\..\\evil.exe"), ".._.._evil.exe");
        assert_eq!(safe_name("C:\\Windows\\x.dll"), "C__Windows_x.dll");
        assert_eq!(safe_name("a<b>c?.txt"), "a_b_c_.txt");
        assert_eq!(safe_name("notes. . "), "notes");
        assert_eq!(safe_name(".."), "file");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("COM1"), "_COM1");
        assert_eq!(safe_name("company.txt"), "company.txt");
    }
}
