//! The GIF picker, as Discord's: trending GIFs at first, results as you
//! type, each playing in a grid; a click sends it. Searches and pictures go
//! through your server to KLIPY (flaq_core::gifs), and the GIF is sent
//! sealed like any picture, so readers never reach KLIPY.

use flaq_core::api::Client;
use flaq_core::conversation::Outgoing;
use flaq_core::gifs::{Gif, search, upload_gif};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Entity, EventEmitter, FocusHandle, ObjectFit, Subscription, Window, div, img};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::palette;
use crate::ui::text_box;
use crate::workspace::Workspace;
use crate::zoom::px;

const COLUMNS: usize = 3;
const TILE: f32 = 140.;

/// The GIF chosen, to send.
pub struct GifChosen(pub Gif);

pub struct GifPicker {
    client: Client,
    query: Entity<InputState>,
    found: Option<Vec<Gif>>,
    error: Option<String>,
    /// Which search the shown results answer: a later one wins.
    asked: u64,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for GifPicker {}
impl EventEmitter<GifChosen> for GifPicker {}

impl GifPicker {
    pub fn new(client: Client, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Search KLIPY")));
        let sub = cx.subscribe(&query, |this, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.look(cx);
            }
        });
        query.update(cx, |q, cx| q.focus(window, cx));
        let mut this = Self { client, query, found: None, error: None, asked: 0, focus: cx.focus_handle(), _sub: sub };
        this.look(cx);
        this
    }

    /// Searches for what is typed, a moment after the typing stops.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.asked += 1;
        let (asked, client, q) = (self.asked, self.client.clone(), self.query.read(cx).value().to_string());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            if this.read_with(cx, |this, _| this.asked != asked).unwrap_or(true) {
                return;
            }
            let found = io(async move { search(&client, &q, 1).await }).await;
            let _ = this.update(cx, |this, cx| {
                if this.asked == asked {
                    match found {
                        Ok((gifs, _)) => (this.found, this.error) = (Some(gifs), None),
                        Err(err) => this.error = Some(err.message),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn tile(&self, ix: usize, gif: &Gif, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let url = format!("{}{}", self.client.server(), gif.preview.url);
        crate::pictures::fetch(&self.client, &url, cx);
        let ratio = gif.preview.height.max(1) as f32 / gif.preview.width.max(1) as f32;
        let picture = crate::pictures::picture(&url, cx)
            .map(|i| img(i).id(("gif-preview", ix as u64)).size_full().object_fit(ObjectFit::Cover));
        let chosen = gif.clone();
        div()
            .id(("gif", ix as u64))
            .w(px(TILE))
            .h(px((TILE * ratio).clamp(60., 260.)))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(p.field)
            .cursor_pointer()
            .hover(|s| s.opacity(0.85))
            .tooltip({
                let title = gif.title.clone();
                move |window, cx| gpui_kit::component::tooltip::Tooltip::new(title.clone()).build(window, cx)
            })
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(GifChosen(chosen.clone()))))
            .children(picture)
    }
}

impl Render for GifPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let gifs = self.found.clone().unwrap_or_default();
        // Columns filled in turn, as a masonry grid.
        let mut columns: Vec<Vec<gpui_kit::AnyElement>> = (0..COLUMNS).map(|_| Vec::new()).collect();
        for (ix, gif) in gifs.iter().enumerate() {
            columns[ix % COLUMNS].push(self.tile(ix, gif, cx).into_any_element());
        }
        let grid = div()
            .id("gif-grid")
            .h(px(380.))
            .overflow_y_scroll()
            .flex()
            .gap(px(6.))
            .children(columns.into_iter().map(|c| div().flex().flex_col().gap(px(6.)).children(c)));
        let note = match (&self.error, &self.found) {
            (Some(e), _) => Some(e.clone()),
            (None, None) => Some(tr!("Loading…")),
            (None, Some(list)) if list.is_empty() => Some(tr!("No GIFs match.")),
            _ => None,
        };
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .w(px(COLUMNS as f32 * TILE + (COLUMNS - 1) as f32 * 6.))
            .child(text_box(&p, &self.query))
            .children(note.map(|n| div().text_size(px(13.5)).text_color(p.muted).child(n)))
            .child(grid)
            .child(div().text_size(px(12.)).text_color(p.faint).child(tr!(
                "Powered by KLIPY. Searches go through your server to KLIPY and are not encrypted; a GIF you send is."
            )));
        frame(&p, tr!("GIFs"), &self.focus, closer(cx), body)
    }
}

impl Workspace {
    pub fn open_gifs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| GifPicker::new(self.client.clone(), window, cx));
        let chosen = cx.subscribe_in(&view, window, |this, _, ev: &GifChosen, window, cx| {
            this.close_overlay(window, cx);
            this.send_gif(ev.0.clone(), cx);
        });
        chosen.detach();
        self.show_dialog(view, window, cx);
    }

    /// The GIF, uploaded sealed, then sent where you are.
    fn send_gif(&mut self, gif: Gif, cx: &mut Context<Self>) {
        let Some(conv) = self.active else { return };
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let made = io(async move { upload_gif(&client, &gif).await }).await;
            let _ = this.update(cx, |this, cx| match made {
                Ok(entry) => {
                    let out = Outgoing { files: vec![entry], ..Outgoing::default() };
                    this.send_to(conv, out, flaq_core::conversation::Place::default(), cx);
                }
                Err(err) => {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
