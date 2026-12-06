//! A stage channel, as Discord shows it: the topic, the speakers as tiles,
//! and the audience below, a hand beside those asking to speak. The
//! audience raises a hand; speakers can step down; moderators bring people
//! up or move them down from the menu on someone (voice_menu.rs).

use flaq_core::call::VoiceState;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Stateful, div};

use crate::palette::palette;
use crate::ui::{avatar, clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

impl Workspace {
    /// A stage channel's pane.
    pub fn render_stage(&self, conv_id: i64, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let states = self.calls.get(&conv_id).map(|c| c.voice_states.clone()).unwrap_or_default();
        let (speakers, audience): (Vec<_>, Vec<_>) = states.into_iter().partition(|s| !s.suppress);
        let speaking = self.speaking_in(conv_id, cx);
        let topic = self.convs.get(&conv_id).map(|c| c.voice_status.clone()).filter(|t| !t.is_empty());
        let white = gpui_kit::white();
        let dim = gpui_kit::hsla(0., 0., 1., 0.65);
        let tiles: Vec<Stateful<Div>> =
            speakers.iter().map(|s| self.tile(s, speaking.contains(&s.user_id), (240., 135.), cx)).collect();
        let listeners: Vec<Stateful<Div>> = audience.iter().map(|s| self.listener(s, cx)).collect();
        let joined = self.my_call(cx).is_some_and(|c| c.read(cx).conv_id == conv_id);
        let bar = if joined {
            self.stage_controls(conv_id, &audience, cx).into_any_element()
        } else {
            self.join_button(&p, conv_id, cx).into_any_element()
        };
        let stage = div()
            .id("stage")
            .flex()
            .flex_col()
            .flex_1()
            .size_full()
            .overflow_y_scroll()
            .bg(gpui_kit::hsla(240. / 360., 0.08, 0.09, 1.))
            .p(px(24.))
            .gap(px(18.))
            .children(topic.map(|t| div().text_size(px(22.)).font_weight(FontWeight::BOLD).text_color(white).child(t)))
            .child(div().text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(dim).child(tr!("SPEAKERS")))
            .child(div().flex().flex_wrap().gap(px(10.)).children(tiles))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(dim)
                    .child(tr!("IN THE AUDIENCE — {n}", n = audience.len())),
            )
            .child(div().flex().flex_wrap().gap(px(14.)).children(listeners))
            .child(div().flex_1())
            .child(div().flex().justify_center().child(bar));
        div().flex().flex_1().size_full().child(stage)
    }

    /// Someone in the audience: their face and name, a hand when raised.
    fn listener(&self, s: &VoiceState, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(cx);
        let user = self.user(s.user_id);
        let name = user.map(|u| u.display_name.clone()).unwrap_or_default();
        let uid = s.user_id;
        let hand = s.request_to_speak_at.is_some().then(|| {
            div()
                .absolute()
                .top_0()
                .right_0()
                .size(px(22.))
                .rounded_full()
                .bg(p.bg)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("hand", 14., p.ink))
        });
        div()
            .id(("listener", uid as u64))
            .w(px(84.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_voice_menu(uid, ev.position, window, cx)
                }),
            )
            .child(div().relative().child(avatar(user, uid, 56., cx).rounded_full()).children(hand))
            .child(
                div().w_full().text_center().truncate().text_size(px(12.5)).text_color(gpui_kit::white()).child(name),
            )
    }

    /// Raise Hand, or Move to Audience, then Disconnect.
    fn stage_controls(&self, conv_id: i64, audience: &[VoiceState], cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let me = self.me.id;
        let listening = audience.iter().find(|s| s.user_id == me);
        let raised = listening.is_some_and(|s| s.request_to_speak_at.is_some());
        let action = match listening {
            Some(_) => (if raised { tr!("Lower Hand") } else { tr!("Raise Hand") }, "hand"),
            None => (tr!("Move to Audience"), "volume"),
        };
        let button = clickable(div().id("stage-action"), gpui_kit::hsla(0., 0., 1., 0.2))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(if raised { p.accent_fill } else { gpui_kit::hsla(0., 0., 1., 0.12) })
            .text_color(gpui_kit::white())
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |this, _, _, _| {
                let client = this.client.clone();
                let in_audience = listening_now(this, conv_id, me);
                crate::io::spawn(async move {
                    let _ = match in_audience {
                        Some(raised) => flaq_core::call::raise_hand(&client, conv_id, !raised).await,
                        None => flaq_core::call::set_speaker(&client, conv_id, me, false).await,
                    };
                });
            }))
            .child(icon(action.1, 18., gpui_kit::white()))
            .child(action.0);
        let leave = clickable(div().id("stage-leave"), p.hover)
            .px(px(16.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(p.danger)
            .text_color(gpui_kit::white())
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(|_, _, _, cx| {
                if let Some(call) = crate::call::current(cx) {
                    call.update(cx, |call, cx| call.hang_up(cx));
                }
            }))
            .child(tr!("Leave Quietly"));
        // Speakers have the call's own controls; the audience leaves quietly.
        match listening {
            Some(_) => div().flex().gap(px(12.)).child(button).child(leave),
            None => div().flex().items_center().gap(px(12.)).child(button).child(self.call_controls(&p, cx)),
        }
    }
}

/// In the audience: Some(whether the hand is up); a speaker: None.
fn listening_now(ws: &Workspace, conv_id: i64, me: i64) -> Option<bool> {
    let state = ws.calls.get(&conv_id)?.state(me)?;
    state.suppress.then_some(state.request_to_speak_at.is_some())
}
