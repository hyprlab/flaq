//! A call on screen, as Discord shows it: a voice channel's whole pane, or
//! the strip above a direct message's messages. Everyone is a tile, outlined
//! green while heard; under them, your mute, deafen and Disconnect. Not in
//! the call yet: who is, and Join.

use flaq_core::call::VoiceState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Hsla, Stateful, div};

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
        let (w, h) = match states.len() {
            0..=2 => (420., 236.),
            3..=4 => (320., 180.),
            _ => (240., 135.),
        };
        let mut tiles: Vec<Div> =
            states.iter().map(|s| self.tile(s, speaking.contains(&s.user_id), (w * scale, h * scale), cx)).collect();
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
            .child(div().flex().flex_wrap().justify_center().gap(px(10.)).children(tiles))
            .child(bar)
    }

    fn tile(&self, s: &VoiceState, speaking: bool, (w, h): (f32, f32), cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let user = self.user(s.user_id);
        let name = user.map(|u| u.display_name.clone()).unwrap_or_default();
        let face = avatar(user, s.user_id, (h * 0.42).clamp(40., 96.), cx).rounded_full();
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
            .relative()
            .w(px(w))
            .h(px(h))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .bg(tile_bg())
            .border_2()
            .border_color(if speaking { p.online } else { gpui_kit::transparent_black() })
            .child(face)
            .child(tag)
    }

    fn call_controls(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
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
        let leave = control(p, "call-leave", "phone-off", p.danger, white).on_click(cx.listener(|_, _, _, cx| {
            if let Some(call) = current(cx) {
                call.update(cx, |call, cx| call.hang_up(cx));
            }
        }));
        div().flex().gap(px(12.)).child(mute).child(deafen).child(leave)
    }

    fn join_button(&self, p: &Palette, conv_id: i64, cx: &mut Context<Self>) -> Stateful<Div> {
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
