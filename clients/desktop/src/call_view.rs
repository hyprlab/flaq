//! A call on screen, as Discord shows it: a voice channel's whole pane, or
//! the strip above a direct message's messages. Everyone is a tile, outlined
//! green while heard; under them, your mute, deafen and Disconnect. Not in
//! the call yet: who is, and Join.

use flaq_core::call::VoiceState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Hsla, ObjectFit, Stateful, div, img};

use crate::call::current;
use crate::call_panel::{toggle_deafen, toggle_mute};
use crate::chrome::owns_press;
use crate::palette::{Palette, palette};
use crate::ui::{avatar, clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// The stage behind the tiles: dark in either theme, as Discord's.
fn stage() -> Hsla {
    gpui_kit::hsla(240. / 360., 0.08, 0.09, 1.)
}

fn tile_bg() -> Hsla {
    gpui_kit::hsla(240. / 360., 0.07, 0.16, 1.)
}

/// A round control under the tiles.
fn control(p: &Palette, id: &'static str, name: &str, fill: Hsla, ink: Hsla) -> Stateful<Div> {
    let _ = p;
    owns_press(div().id(id))
        .size(px(48.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(fill)
        .hover(|s| s.opacity(0.85))
        .child(icon(name, 22., ink))
}

impl Workspace {
    /// A voice channel's pane: the call, or the way into it.
    pub fn render_voice_stage(&self, conv_id: i64, cx: &mut Context<Self>) -> Div {
        if self.convs.get(&conv_id).is_some_and(|c| c.channel_type() == "stage") {
            return self.render_stage(conv_id, cx);
        }
        div().flex().flex_col().flex_1().min_w_0().size_full().bg(stage()).child(self.call_tiles(conv_id, 1., cx))
    }

    /// Above a direct message's messages while it has a call.
    pub fn render_call_strip(&self, conv_id: i64, cx: &mut Context<Self>) -> Option<Div> {
        self.calls.get(&conv_id)?;
        Some(div().flex_none().h(px(300.)).bg(stage()).child(self.call_tiles(conv_id, 0.7, cx)))
    }

    /// A direct or group message's call, above its messages.
    pub fn render_call_strip_for(&self, conv_id: i64, cx: &mut Context<Self>) -> Option<Div> {
        self.convs.get(&conv_id).filter(|c| c.is_direct())?;
        self.render_call_strip(conv_id, cx)
    }

    /// In the bar: a direct message's Start Call, or a voice channel's chat.
    pub fn call_button(
        &self,
        p: &Palette,
        conv: Option<&flaq_core::models::Conversation>,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let conv = conv?;
        let tip = |text: String| {
            move |window: &mut gpui_kit::Window, cx: &mut gpui_kit::App| {
                gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
            }
        };
        if conv.is_call_channel() {
            let open = self.voice_chat;
            return Some(
                clickable(crate::sidebar::iconbtn(p, "voice-chat", "message", 20.), p.hover)
                    .when(open, |d| d.bg(p.selected))
                    .tooltip(tip(if open { tr!("Hide Chat") } else { tr!("Show Chat") }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.voice_chat = !this.voice_chat;
                        cx.notify();
                    })),
            );
        }
        if !conv.is_direct() || self.in_call(conv.id, cx) || !self.calls_on {
            return None;
        }
        let id = conv.id;
        Some(
            clickable(crate::sidebar::iconbtn(p, "start-call", "phone", 20.), p.hover)
                .tooltip(tip(tr!("Start Voice Call")))
                .on_click(cx.listener(move |this, _, _, cx| this.join_call(id, cx))),
        )
    }

    fn in_call(&self, conv_id: i64, cx: &gpui_kit::App) -> bool {
        self.my_call(cx).is_some_and(|c| c.read(cx).conv_id == conv_id)
    }

    fn call_tiles(&self, conv_id: i64, scale: f32, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let states = self.calls.get(&conv_id).map(|c| c.voice_states.clone()).unwrap_or_default();
        let speaking = self.speaking_in(conv_id, cx);
        let joined = self.in_call(conv_id, cx);
        // A tile for each person, and one for each stream (their id, negated).
        let keys: Vec<i64> =
            states.iter().flat_map(|s| [Some(s.user_id), s.self_stream.then_some(-s.user_id)]).flatten().collect();
        let focused =
            self.my_call(cx).filter(|_| joined).and_then(|c| c.read(cx).focused).filter(|id| keys.contains(id));
        let (w, h) = match (focused, keys.len()) {
            (Some(_), _) => (160., 90.),
            (None, 0..=2) => (420., 236.),
            (None, 3..=4) => (320., 180.),
            _ => (240., 135.),
        };
        let mut tiles: Vec<Stateful<Div>> = Vec::new();
        for key in keys.iter().filter(|k| Some(**k) != focused) {
            tiles.push(self.any_tile(&states, *key, &speaking, (w * scale, h * scale), cx));
        }
        let big = focused.map(|key| self.any_tile(&states, key, &speaking, (880. * scale, 495. * scale), cx));
        let rung = self.calls.get(&conv_id).map(|c| c.ringing.clone()).unwrap_or_default();
        for uid in rung {
            let ringing = VoiceState { user_id: uid, ..Default::default() };
            tiles.push(self.tile(&ringing, false, (w * scale, h * scale), cx).opacity(0.5));
        }
        let title = self.convs.get(&conv_id).map(|c| self.title(c)).unwrap_or_default();
        let empty = states.is_empty().then(|| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .child(
                    div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(gpui_kit::white()).child(title),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(gpui_kit::hsla(0., 0., 0.75, 1.))
                        .child(tr!("No one is currently in voice")),
                )
        });
        let bar = if joined {
            self.call_controls(&p, cx).into_any_element()
        } else {
            self.join_button(&p, conv_id, cx).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .p(px(16.))
            .children(empty)
            .children(big)
            .child(div().flex().flex_wrap().justify_center().gap(px(10.)).children(tiles))
            .child(bar)
    }

    fn any_tile(
        &self,
        states: &[VoiceState],
        key: i64,
        speaking: &[i64],
        size: (f32, f32),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let s = states.iter().find(|s| s.user_id == key.abs()).cloned().unwrap_or_default();
        if key < 0 { self.stream_tile(&s, size, cx) } else { self.tile(&s, speaking.contains(&s.user_id), size, cx) }
    }

    /// Someone in the call: their camera, or their face; a click puts
    /// them in focus.
    pub(crate) fn tile(
        &self,
        s: &VoiceState,
        speaking: bool,
        (w, h): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = palette(cx);
        let user = self.user(s.user_id);
        let name = user.map(|u| u.display_name.clone()).unwrap_or_default();
        // Only while their camera is on: a track that just stopped may leave a dark frame behind.
        let picture = self.my_call(cx).and_then(|c| {
            let c = c.read(cx);
            let on = if s.user_id == self.me.id { c.camera_on() } else { s.self_video };
            on.then(|| c.pictures.get(&s.user_id).cloned()).flatten()
        });
        let face = match picture {
            Some(image) => img(image).absolute().size_full().object_fit(ObjectFit::Cover).into_any_element(),
            // A small tile's face sits higher, clear of the name.
            None => avatar(user, s.user_id, (h * 0.42).clamp(28., 96.), cx)
                .rounded_full()
                .when(h < 120., |d| d.mb(px(h * 0.2)))
                .into_any_element(),
        };
        let uid = s.user_id;
        let tag = div()
            .absolute()
            .left(px(8.))
            .bottom(px(8.))
            .flex()
            .items_center()
            .gap(px(5.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(8.))
            .bg(gpui_kit::hsla(0., 0., 0., 0.55))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(gpui_kit::white())
            .when(s.muted(), |d| d.child(icon("mic-off", 14., if s.mute { p.danger } else { gpui_kit::white() })))
            .when(s.deafened(), |d| {
                d.child(icon("headphones-off", 14., if s.deaf { p.danger } else { gpui_kit::white() }))
            })
            .child(name);
        div()
            .id(("tile", uid as u64))
            .relative()
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .overflow_hidden()
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(call) = this.my_call(cx) {
                    call.update(cx, |call, cx| call.focus(uid, cx));
                }
            }))
            .bg(tile_bg())
            .border_2()
            .border_color(if speaking { p.online } else { gpui_kit::transparent_black() })
            .child(face)
            .child(tag)
    }

    pub(crate) fn call_controls(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let v = crate::prefs::prefs(cx).voice.clone();
        let (muted, deafened) = (v.muted || v.deafened, v.deafened);
        let off = gpui_kit::hsla(0., 0., 1., 0.12);
        let white = gpui_kit::white();
        let mute = control(
            p,
            "call-mute",
            if muted { "mic-off" } else { "mic" },
            if muted { white } else { off },
            if muted { p.danger } else { white },
        )
        .on_click(cx.listener(|_, _, _, cx| toggle_mute(cx)));
        let deafen = control(
            p,
            "call-deafen",
            if deafened { "headphones-off" } else { "headphones" },
            if deafened { white } else { off },
            if deafened { p.danger } else { white },
        )
        .on_click(cx.listener(|_, _, _, cx| toggle_deafen(cx)));
        let (camera, can_video) = self.my_call(cx).map_or((false, false), |c| {
            let c = c.read(cx);
            (c.camera_on(), c.status == crate::call::Status::Connected)
        });
        let video = control(
            p,
            "call-camera",
            if camera { "video" } else { "video-off" },
            if camera { white } else { off },
            if camera { gpui_kit::black() } else { white },
        )
        .when(!can_video, |d| d.opacity(0.4))
        .tooltip(move |window, cx| {
            let tip = if camera { tr!("Turn Off Camera") } else { tr!("Turn On Camera") };
            gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
        })
        .on_click(cx.listener(move |_, _, _, cx| {
            if let Some(call) = current(cx).filter(|_| can_video) {
                call.update(cx, |call, cx| call.set_camera(!camera, cx));
            }
        }));
        let leave = control(p, "call-leave", "phone-off", p.danger, white).on_click(cx.listener(|_, _, _, cx| {
            if let Some(call) = current(cx) {
                call.update(cx, |call, cx| call.hang_up(cx));
            }
        }));
        let streaming = self.my_call(cx).is_some_and(|c| c.read(cx).streaming());
        let screen = control(p, "call-screen", "screen", if streaming { p.online } else { off }, white)
            .when(!can_video, |d| d.opacity(0.4))
            .tooltip(move |window, cx| {
                let tip = if streaming { tr!("Stop Streaming") } else { tr!("Share Your Screen") };
                gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if can_video {
                    crate::go_live::share_screen(this, window, cx);
                }
            }));
        let sounds = control(p, "call-sounds", "soundboard", off, white)
            .when(!can_video, |d| d.opacity(0.4))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Soundboard")).build(window, cx))
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                if can_video {
                    this.open_soundboard(ev.position(), window, cx);
                }
            }));
        div().flex().gap(px(12.)).child(video).child(screen).child(sounds).child(mute).child(deafen).child(leave)
    }

    pub(crate) fn join_button(&self, p: &Palette, conv_id: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let direct = self.convs.get(&conv_id).is_some_and(|c| c.is_direct());
        clickable(div().id("join-voice"), p.hover)
            .px(px(22.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(p.online)
            .text_color(gpui_kit::white())
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |this, _, _, cx| this.join_call(conv_id, cx)))
            .child(if direct { tr!("Join Call") } else { tr!("Join Voice") })
    }
}

impl Workspace {
    /// Someone's stream: what it shows while watched (yours, always), or
    /// Watch Stream; LIVE in red either way, as on Discord.
    fn stream_tile(&self, s: &VoiceState, (w, h): (f32, f32), cx: &mut Context<Self>) -> Stateful<Div> {
        let uid = s.user_id;
        let mine = uid == self.me.id;
        let call = self.my_call(cx);
        let watching = mine || call.as_ref().is_some_and(|c| c.read(cx).is_watching(uid));
        let picture =
            call.as_ref().and_then(|c| c.read(cx).pictures.get(&crate::call_stream::stream_key(uid)).cloned());
        let name = self.user(uid).map(|u| u.display_name.clone()).unwrap_or_default();
        let live = div()
            .absolute()
            .top(px(8.))
            .left(px(8.))
            .px(px(6.))
            .py(px(1.))
            .rounded(px(5.))
            .bg(gpui_kit::rgb(0xED4245))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(gpui_kit::white())
            .child(tr!("LIVE"));
        let shown = match picture.filter(|_| watching) {
            Some(image) => img(image).absolute().size_full().object_fit(ObjectFit::Contain).into_any_element(),
            None if watching => {
                div().text_color(gpui_kit::hsla(0., 0., 1., 0.6)).child(tr!("Starting…")).into_any_element()
            }
            None => clickable(div().id(("watch", uid as u64)), gpui_kit::hsla(0., 0., 1., 0.2))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(gpui_kit::hsla(0., 0., 1., 0.12))
                .text_color(gpui_kit::white())
                .font_weight(FontWeight::SEMIBOLD)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(call) = this.my_call(cx) {
                        call.update(cx, |call, cx| call.watch(uid, true, cx));
                    }
                }))
                .child(tr!("Watch Stream"))
                .into_any_element(),
        };
        let stop = (watching && !mine).then(|| {
            clickable(div().id(("unwatch", uid as u64)), gpui_kit::hsla(0., 0., 0., 0.8))
                .absolute()
                .top(px(8.))
                .right(px(8.))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(8.))
                .bg(gpui_kit::hsla(0., 0., 0., 0.55))
                .text_size(px(12.))
                .text_color(gpui_kit::white())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(call) = this.my_call(cx) {
                        call.update(cx, |call, cx| call.watch(uid, false, cx));
                    }
                }))
                .child(tr!("Stop Watching"))
        });
        let tag = div()
            .absolute()
            .left(px(8.))
            .bottom(px(8.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(8.))
            .bg(gpui_kit::hsla(0., 0., 0., 0.55))
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(gpui_kit::white())
            .child(tr!("{name}'s stream", name = name));
        let key = -uid;
        div()
            .id(("stream", uid as u64))
            .relative()
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .overflow_hidden()
            .cursor_pointer()
            .bg(gpui_kit::black())
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                // A double click fills the screen with it, as Discord's does.
                if ev.click_count() == 2 {
                    window.toggle_fullscreen();
                    return;
                }
                if let Some(call) = this.my_call(cx) {
                    call.update(cx, |call, cx| call.focus(key, cx));
                }
            }))
            .child(shown)
            .child(live)
            .children(stop)
            .child(tag)
    }
}
