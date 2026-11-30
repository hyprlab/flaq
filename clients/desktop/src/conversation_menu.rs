//! A conversation's menu in the sidebar, from a right click: mark it read,
//! mute it, its settings, leave a channel or close a direct message.

use flaq_core::api::Method;
use flaq_core::models::Conversation;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Window, px};
use serde_json::{Value, json};

use crate::channel_settings::ChannelSettings;
use crate::io::io;
use crate::palette::Palette;
use crate::ui::{menu_item, menu_panel, menu_separator};
use crate::workspace::Workspace;

pub fn menu(ws: &Workspace, conv_id: i64, p: &Palette, _: &mut Window, cx: &mut Context<Workspace>) -> Option<Div> {
    let c = ws.convs.get(&conv_id)?;
    let muted = c.membership.as_ref().is_some_and(|m| m.muted);
    let item =
        |id: &'static str, glyph: &'static str, text: String, danger: bool| menu_item(p, id, glyph, text, danger);
    let read = (c.unread > 0).then(|| {
        item("c-read", "done", tr!("Mark As Read"), false).on_click(cx.listener(move |this, _, _, cx| {
            this.close_popover(cx);
            this.mark_read(conv_id, cx);
        }))
    });
    let mute = item("c-mute", if muted { "bell" } else { "bell-off" }, mute_label(c.is_channel(), muted), false)
        .on_click(cx.listener(move |this, _, _, cx| {
            this.close_popover(cx);
            this.change_conversation(conv_id, "/membership", json!({"muted": !muted}), cx);
        }));
    let edit = c.is_channel().then(|| {
        item("c-edit", "settings", tr!("Edit Channel"), false).on_click(cx.listener(move |this, _, window, cx| {
            this.close_popover(cx);
            this.open_channel_settings(conv_id, window, cx);
        }))
    });
    let leave = if c.is_channel() {
        (!c.is_default).then(|| {
            item("c-leave", "sign-out", tr!("Leave Channel"), true).on_click(cx.listener(move |this, _, _, cx| {
                this.close_popover(cx);
                this.leave(conv_id, cx);
            }))
        })
    } else {
        Some(item("c-close", "close", tr!("Close Conversation"), false).on_click(cx.listener(move |this, _, _, cx| {
            this.close_popover(cx);
            this.change_conversation(conv_id, "/membership", json!({"hidden": true}), cx);
        })))
    };
    Some(
        menu_panel(p, 230.)
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(read)
            .child(mute)
            .children(edit)
            .when(leave.is_some(), |d| d.child(menu_separator(p)))
            .children(leave),
    )
}

fn mute_label(channel: bool, muted: bool) -> String {
    match (channel, muted) {
        (true, true) => tr!("Unmute Channel"),
        (true, false) => tr!("Mute Channel"),
        (false, true) => tr!("Unmute Conversation"),
        (false, false) => tr!("Mute Conversation"),
    }
}

impl Workspace {
    /// May rename, archive and arrange it: Manage Channels there, or its owner.
    pub fn can_manage(&self, c: &Conversation) -> bool {
        self.can(Some(c), "manage_channels") || c.membership.as_ref().is_some_and(|m| m.role == "owner")
    }

    pub fn open_channel_settings(&mut self, conv_id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get(&conv_id).cloned() else { return };
        let (client, manage, can_roles) =
            (self.client.clone(), self.can_manage(&c), self.can(Some(&c), "manage_roles"));
        let names = crate::channel_perms::Names {
            roles: self.roles.clone(),
            people: self.users.values().cloned().collect(),
            me: self.me.id,
        };
        let view = cx.new(|cx| ChannelSettings::new(client, c, (manage, can_roles), names, window, cx));
        self.show_dialog(view, window, cx);
    }

    /// PATCHes the conversation (`what` "") or your membership of it
    /// ("/membership"); the socket's conversation.updated shows the change.
    pub fn change_conversation(&mut self, conv_id: i64, what: &str, body: Value, cx: &mut Context<Self>) {
        let (client, path) = (self.client.clone(), format!("/api/v1/conversations/{conv_id}{what}"));
        self.run(async move { client.act(Method::PATCH, &path, Some(&body)).await }, cx);
    }

    fn leave(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let (client, path) = (self.client.clone(), format!("/api/v1/conversations/{conv_id}/leave"));
        self.run(async move { client.act(Method::POST, &path, None).await }, cx);
    }

    /// Runs a request whose result the socket will show, and shows its refusal.
    pub fn run(
        &mut self,
        request: impl std::future::Future<Output = flaq_core::api::ApiResult<()>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            if let Err(err) = io(request).await {
                let _ = this.update(cx, |this, cx| {
                    this.error = Some(err.message);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
