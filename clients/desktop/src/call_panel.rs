//! What a call looks like in the sidebar, as on Discord: the people in each
//! voice channel under it, speaking rings and all; the Voice Connected panel
//! above your name while you're in one; and the mute, deafen and settings
//! buttons beside your name.

use flaq_core::call::VoiceState;
use flaq_core::models::Conversation;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, Stateful, div};

use crate::call::{Status, current};
use crate::chrome::owns_press;
use crate::palette::{Palette, palette};
use crate::sidebar::iconbtn;
use crate::ui::{avatar, clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// Your mute and deafen, kept between calls as Discord keeps them: muting
/// while deafened undeafens too; deafening mutes, and undeafening leaves
/// your mute as it was.
pub fn toggle_mute(cx: &mut App) {
    let v = &crate::prefs::prefs(cx).voice;
    let (muted, deafened) = if v.deafened { (false, false) } else { (!v.muted, false) };
    crate::call::sound(if muted { crate::sounds::Sound::Mute } else { crate::sounds::Sound::Unmute }, cx);
    set_voice(muted, deafened, cx);
}

pub fn toggle_deafen(cx: &mut App) {
    let v = &crate::prefs::prefs(cx).voice;
    let (muted, deafened) = (v.muted, !v.deafened);
    crate::call::sound(if deafened { crate::sounds::Sound::Deafen } else { crate::sounds::Sound::Undeafen }, cx);
    set_voice(muted, deafened, cx);
}

/// The push-to-talk key, down or let go: the microphone opens while it is
/// held, in push-to-talk mode.
pub fn push_to_talk(down: bool, cx: &mut App) {
    if let Some(call) = current(cx) {
        call.read(cx).engine.controls.held.store(down, std::sync::atomic::Ordering::Relaxed);
    }
}

fn set_voice(muted: bool, deafened: bool, cx: &mut App) {
    if let Some(call) = current(cx) {
        call.update(cx, |call, cx| call.set_self(muted || deafened, deafened, cx));
    }
    cx.defer(move |cx| {
        if let Some(app) = crate::links::app(cx) {
            app.update(cx, |app, cx| {
                app.change_prefs(
                    |p| {
                        p.voice.muted = muted;
                        p.voice.deafened = deafened;
                    },
                    cx,
                )
            });
        }
    });
}

/// A call's small icon button, red while it is on (muted, deafened).
fn voice_button(p: &Palette, id: &'static str, name: &str, red: bool) -> Stateful<Div> {
    clickable(owns_press(div().id(id)), p.hover)
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .child(icon(name, 19., if red { p.danger } else { p.muted }))
}

/// A face in a ring that turns green while they're heard.
pub fn speaking_ring(face: Div, speaking: bool, p: &Palette) -> Div {
    div()
        .flex_none()
        .p(px(1.5))
        .rounded_full()
        .border_2()
        .border_color(if speaking { p.online } else { gpui_kit::transparent_black() })
        .child(face)
}

impl Workspace {
    /// Mute, deafen and App settings, beside your name.
    pub fn voice_buttons(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let v = crate::prefs::prefs(cx).voice.clone();
        let held = current(cx).map_or((false, false), |c| c.read(cx).held());
        let (muted, deafened) = (v.muted || v.deafened || held.0, v.deafened || held.1);
        let tip = |text: String| {
            move |window: &mut gpui_kit::Window, cx: &mut App| {
                gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
            }
        };
        let mute = voice_button(&p, "self-mute", if muted { "mic-off" } else { "mic" }, muted)
            .tooltip(tip(if muted { tr!("Unmute") } else { tr!("Mute") }))
            .on_click(cx.listener(|_, _, _, cx| toggle_mute(cx)));
        let deafen = voice_button(&p, "self-deafen", if deafened { "headphones-off" } else { "headphones" }, deafened)
            .tooltip(tip(if deafened { tr!("Undeafen") } else { tr!("Deafen") }))
            .on_click(cx.listener(|_, _, _, cx| toggle_deafen(cx)));
        let settings = voice_button(&p, "voice-settings", "settings", false)
            .tooltip(tip(tr!("User Settings")))
            .on_click(cx.listener(|_, _, window, cx| {
                window.defer(cx, |window, cx| {
                    if let Some(app) = crate::links::app(cx) {
                        app.update(cx, |app, cx| {
                            app.open_app_settings(crate::app_settings::AppSection::Voice, window, cx)
                        });
                    }
                });
            }));
        div().flex().items_center().child(mute).child(deafen).child(settings)
    }

    /// Above your name while you're in a call, on whichever server.
    pub fn render_call_panel(&self, cx: &mut Context<Self>) -> Option<Div> {
        let call = current(cx)?;
        let p = palette(cx);
        let c = call.read(cx);
        let (status, color) = match &c.status {
            Status::Connected => (tr!("Voice Connected"), p.online),
            Status::Connecting => (tr!("Connecting"), p.idle),
            Status::Reconnecting => (tr!("Reconnecting"), p.idle),
            Status::Failed(_) => (tr!("No Route"), p.danger),
        };
        let here = c.server == self.client.server();
        let place = if here {
            let name = self.convs.get(&c.conv_id).map(|conv| self.title(conv)).unwrap_or_default();
            format!("{name} / {}", crate::servers::label(&self.server, self.client.server()))
        } else {
            c.server.clone()
        };
        let reason = if let Status::Failed(why) = &c.status { Some(why.clone()) } else { None };
        let conv_id = c.conv_id;
        let line = div()
            .id("call-place")
            .text_size(px(12.))
            .text_color(p.muted)
            .truncate()
            .when(here, |d| {
                d.cursor_pointer()
                    .hover(|s| s.text_color(p.ink))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(conv_id, window, cx)))
            })
            .child(place);
        let hang_up = clickable(iconbtn(&p, "hang-up", "phone-off", 20.), p.hover)
            .size(px(32.))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Disconnect")).build(window, cx))
            .on_click(cx.listener(|_, _, _, cx| {
                if let Some(call) = current(cx) {
                    call.update(cx, |call, cx| call.hang_up(cx));
                }
            }));
        let camera = c.camera_on();
        let connected = c.status == Status::Connected;
        let video = clickable(div().id("panel-video"), p.hover)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(if camera { p.selected } else { p.wash })
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!connected, |d| d.opacity(0.5))
            .on_click(cx.listener(move |_, _, _, cx| {
                if let Some(call) = current(cx).filter(|_| connected) {
                    call.update(cx, |call, cx| call.set_camera(!camera, cx));
                }
            }))
            .child(icon(if camera { "video" } else { "video-off" }, 16., p.ink))
            .child(tr!("Video"));
        let streaming = c.streaming();
        let screen = clickable(div().id("panel-screen"), p.hover)
            .flex()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(if streaming { p.selected } else { p.wash })
            .text_size(px(12.5))
            .font_weight(FontWeight::SEMIBOLD)
            .when(!connected, |d| d.opacity(0.5))
            .on_click(cx.listener(move |this, _, window, cx| {
                if connected {
                    crate::go_live::share_screen(this, window, cx);
                }
            }))
            .child(icon("screen", 16., if streaming { p.online } else { p.ink }))
            .child(tr!("Screen"));
        let sounds = clickable(div().id("panel-sounds"), p.hover)
            .flex()
            .items_center()
            .justify_center()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(p.wash)
            .when(!connected, |d| d.opacity(0.5))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Soundboard")).build(window, cx))
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                if connected {
                    this.open_soundboard(ev.position(), window, cx);
                }
            }))
            .child(icon("soundboard", 16., p.ink));
        let top = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon("signal", 18., color))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(status))
                    .children(reason.map(|r| div().text_size(px(11.5)).text_color(p.danger).truncate().child(r)))
                    .child(line),
            )
            .child(hang_up);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .mb(px(6.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(14.))
                .border_1()
                .border_color(p.line)
                .bg(p.bg)
                .child(top)
                .child(div().flex().gap(px(6.)).child(video).child(screen).child(sounds)),
        )
    }

    /// The people in a voice channel, listed under it in the sidebar.
    pub fn voice_rows(&self, c: &Conversation, cx: &mut Context<Self>) -> Option<Div> {
        let info = self.calls.get(&c.id).filter(|_| c.is_call_channel())?;
        let speaking = self.speaking_in(c.id, cx);
        let p = palette(cx);
        let status = (!c.voice_status.is_empty()).then(|| {
            div().ml(px(40.)).pr(px(8.)).text_size(px(12.)).text_color(p.muted).truncate().child(c.voice_status.clone())
        });
        let rows: Vec<_> =
            info.voice_states.iter().map(|s| self.voice_row(s, speaking.contains(&s.user_id), cx)).collect();
        Some(div().flex().flex_col().gap(px(1.)).pb(px(4.)).children(status).children(rows))
    }

    /// "2/10" beside a voice channel with a user limit.
    pub fn voice_count(&self, c: &Conversation, p: &Palette) -> Option<Div> {
        (c.is_call_channel() && c.user_limit > 0).then(|| {
            let now = self.calls.get(&c.id).map_or(0, |i| i.voice_states.len());
            div()
                .ml_auto()
                .px(px(6.))
                .rounded(px(6.))
                .bg(p.wash)
                .text_size(px(11.))
                .text_color(p.muted)
                .child(format!("{now}/{}", c.user_limit))
        })
    }

    /// Who is heard now in this conversation's call: only known for the
    /// call you're in.
    pub fn speaking_in(&self, conv_id: i64, cx: &App) -> Vec<i64> {
        self.my_call(cx)
            .filter(|c| c.read(cx).conv_id == conv_id)
            .map(|c| c.read(cx).speaking.clone())
            .unwrap_or_default()
    }

    fn voice_row(&self, s: &VoiceState, speaking: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(cx);
        let user = self.user(s.user_id);
        let name = user.map(|u| u.display_name.clone()).unwrap_or_default();
        let face = speaking_ring(avatar(user, s.user_id, 20., cx).rounded_full(), speaking, &p);
        let mark = |name: &str, server: bool| icon(name, 15., if server { p.danger } else { p.muted });
        let uid = s.user_id;
        clickable(div().id(("voice", uid as u64)), p.hover)
            .flex()
            .items_center()
            .gap(px(8.))
            .ml(px(26.))
            .px(px(8.))
            .py(px(3.))
            .rounded(px(8.))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_voice_menu(uid, ev.position, window, cx);
                }),
            )
            .child(face)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .text_color(if speaking { p.ink } else { p.muted })
                    .child(name),
            )
            .when(s.mute || s.self_mute, |d| d.child(mark("mic-off", s.mute)))
            .when(s.deaf || s.self_deaf, |d| d.child(mark("headphones-off", s.deaf)))
    }
}
