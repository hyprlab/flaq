//! The Go Live picker, as Discord's: Applications and Screens with a
//! picture of each, then the stream's resolution and frame rate (up to the
//! admin's highest) and Go Live. On Wayland the desktop's own picker
//! chooses what is shared, so this asks only how.

use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, EventEmitter, FocusHandle, FontWeight, ObjectFit, Render, RenderImage, Window, div, img};

use crate::call_screen::{Pick, portal_only, sources};
use crate::call_stream::Quality;
use crate::dialog::{DialogEvent, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::ui::{chip, clickable, label, primary_button};
use crate::zoom::px;

/// The resolutions offered (lines; 2160 is shown as Source) and frame rates.
const LINES: [u32; 4] = [720, 1080, 1440, 2160];
const RATES: [u32; 3] = [15, 30, 60];

struct Shown {
    pick: Pick,
    title: String,
    thumbnail: Option<Arc<RenderImage>>,
}

pub struct GoLive {
    screens: bool,
    found: Option<Vec<Shown>>,
    chosen: Option<Pick>,
    quality: Quality,
    /// The admin's highest resolution and frame rate.
    caps: (u32, u32),
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for GoLive {}

impl GoLive {
    pub fn new(caps: (u32, u32), window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let quality = Quality { lines: caps.0.min(1080), fps: caps.1.min(30), sound: true };
        let mut this = Self { screens: false, found: None, chosen: None, quality, caps, focus };
        if portal_only() {
            this.chosen = Some(Pick::Portal);
        } else {
            this.look(cx);
        }
        this
    }

    /// The applications' windows, or the screens, found in the background.
    fn look(&mut self, cx: &mut Context<Self>) {
        let screens = self.screens;
        self.found = None;
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async move { sources(screens) }).await;
            let _ = this.update(cx, |this, cx| {
                let shown = found.into_iter().map(|s| Shown {
                    pick: s.pick,
                    title: s.title,
                    thumbnail: s.thumbnail.and_then(|p| {
                        let buffer = image::RgbaImage::from_raw(p.width, p.height, p.bgra)?;
                        Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
                    }),
                });
                this.found = Some(shown.collect());
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        let Some(pick) = self.chosen.clone() else { return };
        let quality = self.quality;
        if let Some(call) = crate::call::current(cx) {
            call.update(cx, |call, cx| call.go_live(Some((pick, quality)), cx));
        }
        cx.emit(DialogEvent::Close);
    }

    fn tabs(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let tab = |id: &'static str, text: String, screens: bool, cx: &mut Context<Self>| {
            chip(p, id, self.screens == screens, text).on_click(cx.listener(move |this, _, _, cx| {
                if this.screens != screens {
                    (this.screens, this.chosen) = (screens, None);
                    this.look(cx);
                }
            }))
        };
        div().flex().gap(px(6.)).child(tab("live-apps", tr!("Applications"), false, cx)).child(tab(
            "live-screens",
            tr!("Screens"),
            true,
            cx,
        ))
    }

    fn grid(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let Some(found) = &self.found else {
            return div().h(px(240.)).flex().items_center().justify_center().text_color(p.muted).child(tr!("Looking…"));
        };
        if found.is_empty() {
            return div()
                .h(px(240.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child(tr!("Nothing to share was found."));
        }
        let cards = found.iter().enumerate().map(|(n, s)| {
            let chosen = self.chosen.as_ref() == Some(&s.pick);
            let pick = s.pick.clone();
            let picture = match s.thumbnail.clone() {
                Some(t) => img(t).size_full().object_fit(ObjectFit::Contain).into_any_element(),
                None => div().into_any_element(),
            };
            clickable(div().id(("live-source", n)), p.hover)
                .w(px(196.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(6.))
                .rounded(px(12.))
                .border_2()
                .border_color(if chosen { p.accent } else { gpui_kit::transparent_black() })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.chosen = Some(pick.clone());
                    cx.notify();
                }))
                .child(div().h(px(110.)).rounded(px(8.)).overflow_hidden().bg(gpui_kit::black()).child(picture))
                .child(div().text_size(px(12.5)).truncate().child(s.title.clone()))
        });
        div().child(
            div().id("live-grid").flex().flex_wrap().gap(px(8.)).max_h(px(300.)).overflow_y_scroll().children(cards),
        )
    }

    fn quality_choices(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let row = |values: &[u32], cap: u32, lines: bool, cx: &mut Context<Self>| {
            let chips: Vec<_> = values
                .iter()
                .filter(|v| **v <= cap)
                .map(|&v| {
                    let now = if lines { self.quality.lines } else { self.quality.fps };
                    let text = match (lines, v) {
                        (true, 2160) => tr!("Source"),
                        (true, _) => format!("{v}p"),
                        (false, _) => tr!("{fps} FPS", fps = v),
                    };
                    let id = gpui_kit::SharedString::from(format!("live-{lines}-{v}"));
                    chip(p, id, now == v, text).on_click(cx.listener(move |this, _, _, cx| {
                        if lines {
                            this.quality.lines = v
                        } else {
                            this.quality.fps = v
                        }
                        cx.notify();
                    }))
                })
                .collect();
            div().flex().gap(px(6.)).children(chips)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(p, tr!("Resolution")))
            .child(row(&LINES, self.caps.0, true, cx))
            .child(label(p, tr!("Frame Rate")))
            .child(row(&RATES, self.caps.1, false, cx))
            .child(crate::ui::switch(p, "live-sound", tr!("Share sound"), self.quality.sound, {
                let this = cx.entity().downgrade();
                move |_, _, cx| {
                    let _ = this.update(cx, |this, cx| {
                        this.quality.sound = !this.quality.sound;
                        cx.notify();
                    });
                }
            }))
    }
}

impl Render for GoLive {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let ready = self.chosen.is_some();
        let picker = (!portal_only())
            .then(|| div().flex().flex_col().gap(px(10.)).child(self.tabs(&p, cx)).child(self.grid(&p, cx)));
        let note = portal_only().then(|| {
            div()
                .text_size(px(13.))
                .text_color(p.muted)
                .child(tr!("Your desktop asks which screen or window to share after you choose Go Live."))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .w(px(640.))
            .children(picker)
            .children(note)
            .child(self.quality_choices(&p, cx))
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "go-live", tr!("Go Live"), !ready)
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(|this, _, _, cx| this.go(cx))),
                ),
            );
        let close = crate::dialog::closer(cx);
        frame(tr!("Screen Share"), &self.focus, close, body)
    }
}

/// Opens the picker over the window, or stops the stream going out.
pub fn share_screen(
    ws: &mut crate::workspace::Workspace,
    window: &mut Window,
    cx: &mut Context<crate::workspace::Workspace>,
) {
    let Some(call) = crate::call::current(cx) else { return };
    if call.read(cx).streaming() {
        call.update(cx, |call, cx| call.go_live(None, cx));
        return;
    }
    let caps = ws.stream_caps;
    let view = cx.new(|cx| GoLive::new(caps, window, cx));
    ws.show_dialog(view, window, cx);
}
