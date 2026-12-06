//! App settings > Voice & Video's Video Settings, as Discord's: the camera,
//! and Test Video, which shows what it sees before anyone else does.

use std::sync::Arc;
use std::time::Duration;

use flaq_core::vault::Voice;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, ObjectFit, RenderImage, div, img};

use crate::call_video::Camera;
use crate::palette::Palette;
use crate::ui::{clickable, icon, label};
use crate::voice_settings::{Kind, VoiceSettings};
use crate::zoom::px;

/// The preview's pictures are kept under this id.
const PREVIEW: i64 = 0;

impl VoiceSettings {
    pub(crate) fn video_section(&self, p: &Palette, v: &Voice, cx: &mut Context<Self>) -> Div {
        let on = self.preview.is_some();
        let stage = div()
            .relative()
            .w(px(480.))
            .h(px(270.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(gpui_kit::hsla(240. / 360., 0.08, 0.09, 1.))
            .child(match self.preview_image.clone() {
                Some(picture) => img(picture).size_full().object_fit(ObjectFit::Cover).into_any_element(),
                None => icon("video", 40., gpui_kit::hsla(0., 0., 1., 0.5)).into_any_element(),
            });
        let button = clickable(div().id("test-video"), p.hover)
            .px(px(14.))
            .py(px(8.))
            .rounded(px(10.))
            .bg(if on { p.selected } else { p.accent_fill })
            .text_color(if on { p.ink } else { p.accent_ink })
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_preview(cx)))
            .child(if on { tr!("Stop Video") } else { tr!("Test Video") });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .pt(px(8.))
            .child(label(p, tr!("Camera")))
            .child(div().max_w(px(480.)).child(self.device(p, Kind::Camera, &v.camera_device, cx)))
            .child(stage)
            .child(div().flex().child(button))
    }

    fn toggle_preview(&mut self, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            self.drop_preview(cx);
            return;
        }
        let device = crate::prefs::prefs(cx).voice.camera_device.clone();
        self.start_preview(&device, cx);
    }

    /// The camera chosen now, in place of the one previewing.
    pub(crate) fn restart_preview(&mut self, device: &str, cx: &mut Context<Self>) {
        if self.preview.take().is_some() {
            self.start_preview(device, cx);
        }
    }

    fn start_preview(&mut self, device: &str, cx: &mut Context<Self>) {
        self.preview = Some(Camera::start(device, None, self.preview_feed.clone(), PREVIEW));
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(33)).await;
                let going = this.update(cx, |this, cx| {
                    this.take_preview(cx);
                    this.preview.is_some()
                });
                if !going.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn take_preview(&mut self, cx: &mut Context<Self>) {
        let Some((_, p)) = self.preview_feed.take_new(&mut self.preview_seen).pop() else { return };
        let Some(buffer) = image::RgbaImage::from_raw(p.width, p.height, p.bgra) else { return };
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        if let Some(old) = self.preview_image.replace(image) {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    fn drop_preview(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.preview_image.take() {
            cx.drop_image(old, None);
        }
        cx.notify();
    }
}
