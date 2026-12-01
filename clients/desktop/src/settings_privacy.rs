//! A server's settings that are switches on your account there: in
//! Notifications, whether @everyone and @here and role mentions call on
//! you; in Privacy & Safety, who may start a direct message with you or ask
//! to be friends, and the people you blocked (friends_ui.rs).

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, div};
use serde_json::json;

use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{label, switch};
use crate::zoom::px;

impl Settings {
    /// A switch that PATCHes one of your account's flags.
    fn flag(
        &self,
        p: &Palette,
        field: &'static str,
        now: bool,
        text: String,
        note: String,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .pb(px(8.))
            .child(switch(p, field, text, now, cx.listener(move |this, _, _, cx| this.patch_flag(field, !now, cx))))
            .child(hint(p, note))
    }

    fn patch_flag(&mut self, field: &'static str, on: bool, cx: &mut Context<Self>) {
        self.patch(json!({ field: on }), cx);
    }

    pub fn suppressions(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .pt(px(12.))
            .child(label(p, tr!("Mentions")))
            .child(self.flag(
                p,
                "suppress_everyone",
                self.me.suppress_everyone == Some(true),
                tr!("Suppress @everyone and @here"),
                tr!("Messages that call on everyone don't count as mentioning you."),
                cx,
            ))
            .child(self.flag(
                p,
                "suppress_roles",
                self.me.suppress_roles == Some(true),
                tr!("Suppress all role @mentions"),
                tr!("Mentions of a role you hold don't count as mentioning you."),
                cx,
            ))
    }

    pub fn privacy(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .max_w(px(520.))
            .child(self.flag(
                p,
                "allow_dms",
                self.me.allow_dms != Some(false),
                tr!("Allow direct messages from people on this server"),
                tr!("Off, only your friends can start a direct message with you. Ones already open stay open."),
                cx,
            ))
            .child(self.flag(
                p,
                "allow_friend_requests",
                self.me.allow_friend_requests != Some(false),
                tr!("Allow friend requests"),
                tr!("Off, no one can ask to be your friend; you can still ask them."),
                cx,
            ))
            .child(hint(
                p,
                tr!("People you block can't message you, and their messages fold away. See them under Friends > Blocked."),
            ))
    }
}
