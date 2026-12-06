//! A direct or group message's call ringing you, as Discord shows it: a
//! card at the top of the window with who is calling, Decline and Join, and
//! the ring until you answer, it stops after a minute, or you're in.

use std::time::Duration;

use flaq_core::call::Call as Info;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div};

use crate::palette::palette;
use crate::ui::{avatar, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// How long a call rings, as the server has it.
const RING: Duration = Duration::from_secs(60);

fn rung_lately(info: &Info) -> bool {
    let since = info.rung_at.as_deref().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok());
    since.is_some_and(|at| (chrono::Utc::now() - at.with_timezone(&chrono::Utc)).to_std().unwrap_or_default() < RING)
}

impl Workspace {
    /// The call ringing you here, if any: the conversation and who called.
    pub fn ringing(&self, cx: &gpui_kit::App) -> Option<(i64, i64)> {
        let mine = self.my_call(cx).map(|c| c.read(cx).conv_id);
        self.calls
            .values()
            .filter(|c| c.ringing.contains(&self.me.id) && Some(c.conversation_id) != mine && rung_lately(c))
            .map(|c| {
                (c.conversation_id, c.started_by.or(c.voice_states.first().map(|s| s.user_id)).unwrap_or_default())
            })
            .next()
    }

    /// Starts the ring when a call starts ringing you, until it stops.
    pub fn ring_if_called(&mut self, before: bool, cx: &mut Context<Self>) {
        if before || self.ringing(cx).is_none() {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                let still = this.update(cx, |ws, cx| ws.ringing(cx).is_some()).unwrap_or(false);
                if !still {
                    break;
                }
                cx.update(|cx| crate::call::sound(crate::sounds::Sound::Ring, cx));
                cx.background_executor().timer(Duration::from_secs(2)).await;
            }
        })
        .detach();
    }

    pub fn render_ring(&self, cx: &mut Context<Self>) -> Option<gpui_kit::Stateful<Div>> {
        let (conv_id, caller) = self.ringing(cx)?;
        let p = palette(cx);
        let user = self.user(caller);
        let name = user.map(|u| u.display_name.clone()).unwrap_or_default();
        let group = self.convs.get(&conv_id).filter(|c| c.kind == "group").map(|c| self.title(c));
        let round = |id: &'static str, glyph: &'static str, fill| {
            div()
                .id(id)
                .size(px(44.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .bg(fill)
                .hover(|s| s.opacity(0.85))
                .child(icon(glyph, 20., gpui_kit::white()))
        };
        let decline = round("ring-decline", "phone-off", p.danger).on_click(cx.listener(move |this, _, _, cx| {
            let client = this.client.clone();
            crate::io::spawn(async move {
                let _ = flaq_core::call::decline(&client, conv_id).await;
            });
            if let Some(c) = this.calls.get_mut(&conv_id) {
                c.ringing.retain(|id| *id != this.me.id);
            }
            cx.notify();
        }));
        let join = round("ring-join", "phone", p.online).on_click(cx.listener(move |this, _, window, cx| {
            this.join_call(conv_id, cx);
            this.open(conv_id, window, cx);
        }));
        Some(
            div()
                .id("ring")
                .absolute()
                .top(px(16.))
                .right(px(16.))
                .w(px(260.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .p(px(18.))
                .rounded(px(18.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line_strong)
                .shadow_lg()
                .child(avatar(user, caller, 72., cx).rounded_full())
                .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).truncate().child(name))
                .child(
                    div().text_size(px(13.)).text_color(p.muted).child(group.unwrap_or_else(|| tr!("Incoming Call"))),
                )
                .child(div().flex().gap(px(28.)).pt(px(4.)).child(decline).child(join)),
        )
    }
}
