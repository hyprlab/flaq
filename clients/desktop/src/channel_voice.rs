//! A voice channel's own settings in its Overview, as Discord's: the
//! bitrate (8 kbps to the admin's highest), the user limit (none, or up to
//! 99), and the camera quality (Auto, or 720p). Each is saved as it is let go.

use flaq_core::models::Conversation;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, Subscription, div};
use serde_json::json;

use crate::channel_settings::ChannelSettings;
use crate::palette::Palette;
use crate::settings_frame::hint;
use crate::ui::{chip, label};
use crate::zoom::px;

/// The highest bitrate offered: the server refuses more than its admin allows.
const MOST_KBPS: f32 = 384.;

pub struct VoiceSliders {
    bitrate: Entity<SliderState>,
    limit: Entity<SliderState>,
    _subs: Vec<Subscription>,
}

impl VoiceSliders {
    pub fn new(conv: &Conversation, cx: &mut Context<ChannelSettings>) -> Self {
        let bitrate =
            cx.new(|_| SliderState::new().min(8.).max(MOST_KBPS).step(1.).default_value(conv.bitrate.max(8) as f32));
        let limit = cx.new(|_| SliderState::new().min(0.).max(99.).step(1.).default_value(conv.user_limit as f32));
        let save = |field: &'static str| {
            move |this: &mut ChannelSettings,
                  _: Entity<SliderState>,
                  ev: &SliderEvent,
                  cx: &mut Context<ChannelSettings>| {
                if let SliderEvent::Release(value) = ev {
                    this.patch(json!({ field: value.start().round() as i64 }), false, cx);
                }
            }
        };
        let subs = vec![cx.subscribe(&bitrate, save("bitrate")), cx.subscribe(&limit, save("user_limit"))];
        Self { bitrate, limit, _subs: subs }
    }
}

impl ChannelSettings {
    pub fn voice_settings(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let sliders = self.voice.as_ref()?;
        let kbps = sliders.bitrate.read(cx).value().start().round();
        let limit = sliders.limit.read(cx).value().start().round() as i64;
        let quality = |id: &'static str, value: &'static str, text: String, cx: &mut Context<Self>| {
            chip(
                p,
                id,
                self.conv.video_quality == value || (value == "auto" && self.conv.video_quality.is_empty()),
                text,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.conv.video_quality = value.to_owned();
                this.patch(json!({"video_quality": value}), false, cx);
            }))
        };
        let limit_text = if limit == 0 { tr!("No limit") } else { trn!("{n} user", "{n} users", limit) };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .pt(px(14.))
                .border_t_1()
                .border_color(p.line)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(label(p, tr!("Bitrate")))
                        .child(hint(p, format!("{kbps} kbps"))),
                )
                .child(Slider::new(&sliders.bitrate))
                .child(hint(
                    p,
                    tr!("Higher sounds better and takes more of everyone's connection. 64 kbps suits most."),
                ))
                .child(div().flex().justify_between().child(label(p, tr!("User Limit"))).child(hint(p, limit_text)))
                .child(Slider::new(&sliders.limit))
                .child(hint(p, tr!("How many may be in the channel at once. Move Members goes past it.")))
                .child(label(p, tr!("Video Quality")))
                .child(div().flex().gap(px(6.)).child(quality("vq-auto", "auto", tr!("Auto"), cx)).child(quality(
                    "vq-full",
                    "full",
                    tr!("720p"),
                    cx,
                ))),
        )
    }
}
