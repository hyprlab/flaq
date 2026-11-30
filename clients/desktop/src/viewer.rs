//! The picture viewer: a picture in a message opens over the whole window,
//! as large as fits, with the conversation's other pictures a Left or Right
//! away. A click on it shows it at full size, scrolled; Escape closes it.
//! Each picture is downloaded and opened with its message's key
//! (flaq_core::uploads::download); its preview shows until it arrives.

use std::collections::HashMap;
use std::sync::Arc;

use flaq_core::conversation::Body;
use flaq_core::models::FileEntry;
use flaq_core::uploads::{download, kind_of};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, FontWeight, Image, KeyDownEvent, MouseButton, ObjectFit, Window, anchored, deferred, div,
    hsla, img, point, px,
};

use crate::dialog::on_escape;
use crate::io::io;
use crate::message_files::Fetch;
use crate::pictures::format_of;
use crate::ui::icon;
use crate::workspace::Workspace;

pub struct Viewer {
    /// The conversation's pictures, oldest first, with their previews.
    pictures: Vec<(FileEntry, Option<Arc<Image>>)>,
    at: usize,
    /// Pictures downloaded and opened, by file id.
    full: HashMap<i64, Arc<Image>>,
    /// At full size rather than fitted.
    zoomed: bool,
}

impl Workspace {
    /// Opens the viewer on a picture of the conversation on screen.
    pub fn view_picture(&mut self, file_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(t) = self.active.and_then(|id| self.timelines.get(&id)) else { return };
        let mut pictures = Vec::new();
        for row in &t.rows {
            if let Body::Text { files, .. } = &row.body {
                for f in files.iter().filter(|f| kind_of(&f.mime) == "image") {
                    pictures.push((f.clone(), row.thumbs.get(&f.id).cloned()));
                }
            }
        }
        let Some(at) = pictures.iter().position(|(f, _)| f.id == file_id) else {
            // A picture in a thread: the system's viewer, as before.
            if let Some(entry) = self.thread_picture(file_id) {
                self.fetch_file(entry, Fetch::View, cx);
            }
            return;
        };
        self.viewer = Some(Viewer { pictures, at, full: HashMap::new(), zoomed: false });
        self.menu_focus.focus(window, cx);
        self.load_picture(cx);
        cx.notify();
    }

    fn thread_picture(&self, file_id: i64) -> Option<FileEntry> {
        let rows = &self.thread.as_ref()?.timeline.rows;
        rows.iter().find_map(|r| match &r.body {
            Body::Text { files, .. } => files.iter().find(|f| f.id == file_id).cloned(),
            _ => None,
        })
    }

    fn load_picture(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.viewer.as_ref() else { return };
        let entry = v.pictures[v.at].0.clone();
        if v.full.contains_key(&entry.id) {
            return;
        }
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let id = entry.id;
            let got = io(async move { download(&client, &entry).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(bytes) => {
                        if let Some(v) = this.viewer.as_mut() {
                            v.full.insert(id, Arc::new(Image::from_bytes(format_of(&bytes), bytes)));
                        }
                    }
                    Err(err) => this.error = Some(tr!("Could not open the file: {error}", error = err.message)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn step_picture(&mut self, by: isize, cx: &mut Context<Self>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let n = v.pictures.len() as isize;
        let at = v.at as isize + by;
        if (0..n).contains(&at) {
            (v.at, v.zoomed) = (at as usize, false);
            self.load_picture(cx);
            cx.notify();
        }
    }

    fn close_viewer(&mut self, cx: &mut Context<Self>) {
        self.viewer = None;
        cx.notify();
    }

    pub fn render_viewer(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let v = self.viewer.as_ref()?;
        let (entry, thumb) = &v.pictures[v.at];
        let image = v.full.get(&entry.id).cloned().or_else(|| thumb.clone())?;
        let size = window.viewport_size();
        let (w, h) = (entry.width.unwrap_or(800).max(1) as f32, entry.height.unwrap_or(600).max(1) as f32);
        let fit = (f32::from(size.width) * 0.86 / w).min((f32::from(size.height) - 140.) / h).min(1.);
        let scale = if v.zoomed { 1. } else { fit };
        let picture = div()
            .id("viewer-picture")
            .w(px(w * scale))
            .h(px(h * scale))
            .flex_none()
            .when(fit < 1., |d| d.cursor_pointer())
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(v) = this.viewer.as_mut() {
                    v.zoomed = !v.zoomed;
                }
                cx.notify();
            }))
            .child(img(image).size_full().object_fit(ObjectFit::Contain));
        let stage = div()
            .id("viewer-stage")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_scroll()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_viewer(cx)))
            .child(div().on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).child(picture));
        let arrow = |id: &'static str, glyph: &'static str, by: isize, shown: bool| {
            div()
                .id(id)
                .size(px(44.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .when(shown, |d| d.bg(hsla(0., 0., 1., 0.12)).cursor_pointer())
                .when(!shown, |d| d.opacity(0.))
                .on_click(cx.listener(move |this, _, _, cx| this.step_picture(by, cx)))
                .child(icon(glyph, 22., gpui_kit::white()))
        };
        let n = v.pictures.len();
        let (open, keep) = (entry.clone(), entry.clone());
        let button = |id: &'static str, text: String| {
            div()
                .id(id)
                .px(px(12.))
                .py(px(6.))
                .rounded(px(9.))
                .bg(hsla(0., 0., 1., 0.12))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(text)
        };
        let foot = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .px(px(20.))
            .py(px(14.))
            .text_color(gpui_kit::white())
            .child(arrow("viewer-back", "back", -1, v.at > 0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).truncate().child(entry.name.clone()),
                    )
                    .child(div().text_size(px(12.5)).text_color(hsla(0., 0., 1., 0.7)).child(tr!(
                        "{at} of {count}",
                        at = v.at + 1,
                        count = n
                    ))),
            )
            .child(button("viewer-open", tr!("Open in another app")).on_click(cx.listener(move |this, _, _, cx| {
                this.fetch_file(open.clone(), Fetch::View, cx);
            })))
            .child(button("viewer-save", tr!("Save to Downloads")).on_click(cx.listener(move |this, _, _, cx| {
                this.fetch_file(keep.clone(), Fetch::Keep, cx);
            })))
            .child(arrow("viewer-next", "next", 1, v.at + 1 < n));
        let weak = cx.entity().downgrade();
        let escape = move |_: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.close_viewer(cx));
        };
        let layer = div()
            .w(size.width)
            .h(size.height)
            .occlude()
            .bg(hsla(0., 0., 0., 0.88))
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "left" => this.step_picture(-1, cx),
                "right" => this.step_picture(1, cx),
                _ => {}
            }))
            .child(stage)
            .child(foot);
        let layer = on_escape(layer, &self.menu_focus, escape);
        Some(deferred(anchored().position(point(px(0.), px(0.))).child(layer)).with_priority(2).into_any_element())
    }
}
