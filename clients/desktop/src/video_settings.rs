//! App settings > Voice & Video's Video Settings, as Discord's: the camera,
//! Test Video, which shows what it sees before anyone else does, and Video
//! Background (camera_background.rs).

use std::sync::Arc;
use std::time::Duration;

use flaq_core::vault::Voice;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, ObjectFit, PathPromptOptions, RenderImage, Stateful, div, img};

use crate::call_video::Camera;
use crate::camera_pictures::{self, CUSTOM, PRESETS};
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
            .child(div().pt(px(10.)).child(label(p, tr!("Video Background"))))
            .child(self.backgrounds(p, &v.video_background, cx))
    }

    /// None, Blur, the app's pictures, yours, and a tile to choose yours.
    fn backgrounds(&self, p: &Palette, chosen: &str, cx: &mut Context<Self>) -> Div {
        let mut tiles = vec![
            self.background_tile(p, "", tr!("None"), None, chosen, cx),
            self.background_tile(p, "blur", tr!("Blur"), None, chosen, cx),
        ];
        let pictures = PRESETS.iter().zip(camera_pictures::preset_thumbnails());
        for ((name, shown, _, _), picture) in pictures {
            tiles.push(self.background_tile(p, name, tr_dyn!(shown), Some(picture.clone()), chosen, cx));
        }
        if let Some(yours) = camera_pictures::custom_tile() {
            tiles.push(self.background_tile(p, CUSTOM, tr!("Yours"), Some(yours), chosen, cx));
        }
        let add = clickable(div().id("background-add"), p.hover)
            .w(px(112.))
            .h(px(63.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(4.))
            .rounded(px(8.))
            .border_1()
            .border_color(p.line)
            .text_size(px(12.5))
            .on_click(cx.listener(|this, _, _, cx| this.choose_background(cx)))
            .child(icon("plus", 18., p.ink))
            .child(tr!("Choose a picture"));
        let error = self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e));
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().flex().flex_wrap().gap(px(10.)).max_w(px(500.)).children(tiles).child(add))
            .children(error)
    }

    fn background_tile(
        &self,
        p: &Palette,
        name: &'static str,
        shown: String,
        picture: Option<Arc<RenderImage>>,
        chosen: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let face = match picture {
            Some(picture) => img(picture).size_full().object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.wash)
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(shown.clone())
                .into_any_element(),
        };
        clickable(div().id(("background", name.len() as u64 * 31 + name.bytes().map(u64::from).sum::<u64>())), p.hover)
            .w(px(112.))
            .h(px(63.))
            .rounded(px(8.))
            .overflow_hidden()
            .border_2()
            .border_color(if chosen == name { p.accent } else { gpui_kit::transparent_black() })
            .on_click(cx.listener(move |this, _, _, cx| this.set_background(name, cx)))
            .child(face)
    }

    /// A background chosen: it shows in the preview at once.
    fn set_background(&mut self, name: &'static str, cx: &mut Context<Self>) {
        crate::voice_settings::change_voice(move |v| v.video_background = name.to_owned(), cx);
        if self.preview.is_none() && !name.is_empty() {
            self.toggle_preview(cx);
        }
    }

    fn choose_background(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let saved = crate::io::io(async move { camera_pictures::save_custom(&path) }).await;
            let _ = this.update(cx, |this, cx| {
                this.error = saved.clone().err();
                if saved.is_ok() {
                    crate::camera_background::changed();
                    this.set_background(CUSTOM, cx);
                }
                cx.notify();
            });
        })
        .detach();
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
