//! App settings > Voice & Video, as Discord lays it out: the microphone and
//! speakers and their volumes, a microphone test you hear yourself in,
//! voice activity or push to talk with its sensitivity, WebRTC's echo
//! cancellation, noise suppression and automatic gain, the call sounds, and
//! the camera (video_settings.rs).

use std::sync::atomic::Ordering;
use std::time::Duration;

use flaq_core::vault::Voice;
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, Div, Entity, FontWeight, MouseButton, Render, SharedString, Subscription, Task, Window, deferred, div,
};

use crate::call_audio::{Engine, SELF_TEST};
use crate::motion::{QUICK, arrive};
use crate::palette::{Palette, palette};
use crate::settings_frame::hint;
use crate::ui::{chip, clickable, icon, label, switch};
use crate::zoom::px;

/// Which device a picker chooses.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Input,
    Output,
    Camera,
}

#[derive(Clone, Copy, PartialEq)]
enum Slide {
    Input,
    Output,
    Sensitivity,
    Release,
}

pub struct VoiceSettings {
    sliders: Vec<(Slide, Entity<SliderState>)>,
    /// The device lists, and which is open for choosing.
    inputs: Vec<String>,
    outputs: Vec<String>,
    pub(crate) cameras: Vec<String>,
    choosing: Option<Kind>,
    /// The microphone test, while it runs.
    test: Option<Engine>,
    /// Test Video: the camera, what it shows, and its picture (video_settings.rs).
    pub(crate) preview: Option<crate::call_video::Camera>,
    pub(crate) preview_feed: crate::call_video::Pictures,
    pub(crate) preview_seen: std::collections::HashMap<i64, u64>,
    pub(crate) preview_image: Option<std::sync::Arc<gpui_kit::RenderImage>>,
    /// Why a picture chosen for the background could not be used.
    pub(crate) error: Option<String>,
    _subs: Vec<Subscription>,
    _meter: Option<Task<()>>,
}

fn voice(cx: &App) -> Voice {
    crate::prefs::prefs(cx).voice.clone()
}

/// Changes App settings' voice settings, keeps them, and gives them to the
/// call going on.
pub fn change_voice(change: impl FnOnce(&mut Voice) + 'static, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(app) = crate::links::app(cx) else { return };
        app.update(cx, |app, cx| app.change_prefs(|p| change(&mut p.voice), cx));
        let v = voice(cx);
        if let Some(call) = crate::call::current(cx) {
            call.read(cx).engine.controls.apply(&v);
        }
    });
}

impl VoiceSettings {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let v = voice(cx);
        let made = [
            (Slide::Input, 0., 200., v.input_volume * 100.),
            (Slide::Output, 0., 200., v.output_volume * 100.),
            (Slide::Sensitivity, -100., 0., v.sensitivity_db),
            (Slide::Release, 0., 2000., v.release_ms as f32),
        ];
        let mut subs = Vec::new();
        let sliders = made
            .into_iter()
            .map(|(which, min, max, value)| {
                let state = cx.new(|_| SliderState::new().min(min).max(max).step(1.).default_value(value));
                subs.push(cx.subscribe(&state, move |this, _, ev: &SliderEvent, cx| this.slid(which, ev, cx)));
                (which, state)
            })
            .collect();
        Self {
            sliders,
            inputs: crate::call_audio::device_names(true),
            outputs: crate::call_audio::device_names(false),
            cameras: crate::call_video::camera_names(),
            choosing: None,
            preview: None,
            preview_feed: Default::default(),
            preview_seen: Default::default(),
            preview_image: None,
            error: None,
            test: None,
            _subs: subs,
            _meter: None,
        }
    }

    fn slider(&self, which: Slide) -> Entity<SliderState> {
        self.sliders.iter().find(|(w, _)| *w == which).map(|(_, s)| s.clone()).expect("every slider is made")
    }

    fn slid(&mut self, which: Slide, ev: &SliderEvent, cx: &mut Context<Self>) {
        let SliderEvent::Release(value) = ev else { return };
        let value = value.start();
        change_voice(
            move |v| match which {
                Slide::Input => v.input_volume = value / 100.,
                Slide::Output => v.output_volume = value / 100.,
                Slide::Sensitivity => v.sensitivity_db = value,
                Slide::Release => v.release_ms = value as u32,
            },
            cx,
        );
        if let Some(test) = &self.test {
            let mut now = voice(cx);
            match which {
                Slide::Input => now.input_volume = value / 100.,
                Slide::Output => now.output_volume = value / 100.,
                Slide::Sensitivity => now.sensitivity_db = value,
                Slide::Release => now.release_ms = value as u32,
            }
            test.controls.apply(&now);
        }
    }

    /// "Let's Check": hear yourself, and see the meter move.
    fn toggle_test(&mut self, cx: &mut Context<Self>) {
        if self.test.take().is_some() {
            self._meter = None;
            cx.notify();
            return;
        }
        let (sink, _) = tokio::sync::mpsc::unbounded_channel();
        let mut v = voice(cx);
        (v.muted, v.deafened) = (false, false);
        let engine = Engine::start(&v, sink);
        engine.controls.loopback.store(true, Ordering::Relaxed);
        engine.voices.set_volume(SELF_TEST, 1.);
        self.test = Some(engine);
        self._meter = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(60)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        }));
        cx.notify();
    }

    pub(crate) fn device(&self, p: &Palette, kind: Kind, now: &str, cx: &mut Context<Self>) -> Div {
        let shown = if now.is_empty() { tr!("Default") } else { now.to_owned() };
        let open = self.choosing == Some(kind);
        let id = match kind {
            Kind::Input => "input-device",
            Kind::Output => "output-device",
            Kind::Camera => "camera-device",
        };
        let head = clickable(div().id(id), p.hover)
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .py(px(9.))
            .rounded(px(10.))
            .border_1()
            .border_color(p.line_strong)
            .bg(p.field)
            .text_size(px(14.))
            // On the press, and from what was drawn: the open list's
            // press-outside has already closed it by now.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.choosing = (!open).then_some(kind);
                    cx.notify();
                }),
            )
            .child(div().truncate().child(shown))
            .child(icon(if open { "chevron-up" } else { "chevron-down" }, 14., p.muted));
        let names = match kind {
            Kind::Input => &self.inputs,
            Kind::Output => &self.outputs,
            Kind::Camera => &self.cameras,
        };
        let rows = std::iter::once(String::new()).chain(names.iter().cloned()).map(|name| {
            let chosen = name == now;
            let text = if name.is_empty() { tr!("Default") } else { name.clone() };
            let key = SharedString::from(format!("dev-{id}-{name}"));
            clickable(div().id(key), p.hover)
                .px(px(12.))
                .py(px(7.))
                .rounded(px(8.))
                .text_size(px(13.5))
                .when(chosen, |d| d.bg(p.selected).font_weight(FontWeight::SEMIBOLD))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let name = name.clone();
                    let chosen = name.clone();
                    change_voice(
                        move |v| match kind {
                            Kind::Input => v.input_device = chosen,
                            Kind::Output => v.output_device = chosen,
                            Kind::Camera => v.camera_device = chosen,
                        },
                        cx,
                    );
                    this.choosing = None;
                    if kind == Kind::Camera {
                        this.restart_preview(&name, cx);
                    } else {
                        this.restart_test(cx);
                    }
                    cx.notify();
                }))
                .child(text)
        });
        // Over what follows, not pushing it down.
        let list = open.then(|| {
            let rows = div()
                .p(px(4.))
                .rounded(px(10.))
                .border_1()
                .border_color(p.line)
                .bg(p.surface)
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.choosing = None;
                    cx.notify();
                }))
                .children(rows);
            let over = div().absolute().top_full().left_0().right_0().pt(px(4.));
            deferred(over.child(arrive(rows, SharedString::from(format!("{id}-list")), -4., QUICK))).with_priority(1)
        });
        div().relative().flex().flex_col().flex_1().min_w_0().child(head).children(list)
    }

    fn restart_test(&mut self, cx: &mut Context<Self>) {
        if self.test.is_some() {
            self.test = None;
            self.toggle_test(cx);
        }
    }

    /// The level meter: the microphone's level, and where the sensitivity cuts.
    fn meter(&self, p: &Palette, v: &Voice) -> Div {
        let level = self.test.as_ref().map_or(-100., |t| t.controls.level_db());
        let open = self.test.as_ref().is_some_and(|t| t.controls.open.load(Ordering::Relaxed));
        let share = |db: f32| ((db + 100.) / 100.).clamp(0., 1.);
        div()
            .relative()
            .h(px(8.))
            .rounded_full()
            .bg(p.line)
            .overflow_hidden()
            .child(div().absolute().left_0().top_0().bottom_0().w(gpui_kit::relative(share(level))).bg(if open {
                p.online
            } else {
                p.idle
            }))
            .when(!v.auto_sensitivity && !v.push_to_talk, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .w(px(2.))
                        .left(gpui_kit::relative(share(v.sensitivity_db)))
                        .bg(p.ink),
                )
            })
    }

    fn mode(&self, p: &Palette, v: &Voice, cx: &mut Context<Self>) -> Div {
        let choice = |id: &'static str, text: String, ptt: bool, cx: &mut Context<Self>| {
            chip(p, id, v.push_to_talk == ptt, text)
                .on_click(cx.listener(move |_, _, _, cx| change_voice(move |v| v.push_to_talk = ptt, cx)))
        };
        div().flex().gap(px(6.)).child(choice("mode-vad", tr!("Voice Activity"), false, cx)).child(choice(
            "mode-ptt",
            tr!("Push to Talk"),
            true,
            cx,
        ))
    }

    fn toggles(&self, p: &Palette, v: &Voice) -> Div {
        let row = |id: &'static str, text: String, on: bool, flip: fn(&mut Voice)| {
            switch(p, id, text, on, move |_, _, cx| change_voice(flip, cx))
        };
        div()
            .flex()
            .flex_col()
            .child(row("echo", tr!("Echo Cancellation"), v.echo_cancellation, |v| {
                v.echo_cancellation = !v.echo_cancellation
            }))
            .child(row("noise", tr!("Noise Suppression"), v.noise_suppression, |v| {
                v.noise_suppression = !v.noise_suppression
            }))
            .child(row("gain", tr!("Automatic Gain Control"), v.auto_gain, |v| v.auto_gain = !v.auto_gain))
            .child(row("call-sounds", tr!("Join, leave, mute and deafen sounds"), !v.call_sounds_off, |v| {
                v.call_sounds_off = !v.call_sounds_off
            }))
    }
}

impl Render for VoiceSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let v = voice(cx);
        let slider = |which| Slider::new(&self.slider(which));
        let testing = self.test.is_some();
        let test = clickable(div().id("mic-test"), p.hover)
            .px(px(14.))
            .py(px(8.))
            .rounded(px(10.))
            .bg(if testing { p.selected } else { p.accent_fill })
            .text_color(if testing { p.ink } else { p.accent_ink })
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_test(cx)))
            .child(if testing { tr!("Stop Testing") } else { tr!("Let's Check") });
        let auto = switch(
            &p,
            "auto-sensitivity",
            tr!("Automatically determine input sensitivity"),
            v.auto_sensitivity,
            |_, _, cx| change_voice(|v| v.auto_sensitivity = !v.auto_sensitivity, cx),
        );
        let devices = div()
            .flex()
            .gap(px(16.))
            .child(
                div().flex().flex_col().flex_1().gap(px(6.)).child(label(&p, tr!("Input Device"))).child(self.device(
                    &p,
                    Kind::Input,
                    &v.input_device,
                    cx,
                )),
            )
            .child(
                div().flex().flex_col().flex_1().gap(px(6.)).child(label(&p, tr!("Output Device"))).child(self.device(
                    &p,
                    Kind::Output,
                    &v.output_device,
                    cx,
                )),
            );
        let volumes = div()
            .flex()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(8.))
                    .child(label(&p, tr!("Input Volume")))
                    .child(slider(Slide::Input)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .gap(px(8.))
                    .child(label(&p, tr!("Output Volume")))
                    .child(slider(Slide::Output)),
            );
        let sensitivity = if v.push_to_talk {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(&p, tr!("Push to Talk Release Delay")))
                .child(slider(Slide::Release))
                .child(hint(
                    &p,
                    tr!("{ms} ms after you let go of the key. Set the key in Keybinds.", ms = v.release_ms),
                ))
                .child(hint(&p, background_hint()))
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(label(&p, tr!("Input Sensitivity")))
                .child(auto)
                .when(!v.auto_sensitivity, |d| d.child(slider(Slide::Sensitivity)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(devices)
            .child(volumes)
            .child(label(&p, tr!("Mic Test")))
            .child(hint(
                &p,
                tr!("Having mic issues? Start a test and say something fun. We'll play your voice back to you."),
            ))
            .child(div().flex().items_center().gap(px(14.)).child(test).child(div().flex_1().child(self.meter(&p, &v))))
            .child(label(&p, tr!("Input Mode")))
            .child(self.mode(&p, &v, cx))
            .child(sensitivity)
            .child(label(&p, tr!("Voice Processing")))
            .child(self.toggles(&p, &v))
            .child(self.video_section(&p, &v, cx))
    }
}

/// Where push to talk works: Wayland asks the desktop (ptt_global.rs).
fn background_hint() -> String {
    if crate::call_screen::portal_only() {
        tr!(
            "It works while Flaq is in the background too: the first time, your desktop asks to allow it, and its own settings change the key after that."
        )
    } else {
        tr!("It works while Flaq is in the background too.")
    }
}
