//! Muting and notification levels from the sidebar's menus, as Discord's
//! submenus: a conversation or a whole category muted for 15 minutes to a
//! day or until unmuted, a conversation's level (the server's default, all
//! messages, mentions only, nothing), and marking a category or the whole
//! server read at once.

use flaq_core::api::Method;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Stateful, div};
use serde_json::json;

use crate::palette::Palette;
use crate::ui::{clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// A choice inside an opened submenu: indented, a tick on the one in use.
fn choice(p: &Palette, id: gpui_kit::ElementId, text: String, ticked: bool) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .flex()
        .items_center()
        .ml(px(29.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(9.))
        .text_size(px(14.))
        .text_color(if ticked { p.ink } else { p.muted })
        .child(div().flex_1().child(text))
        .when(ticked, |d| d.child(icon("tick", 15., p.accent)))
}

impl Workspace {
    /// For 15 minutes, an hour, 8 hours, a day, or until unmuted: each of `ids`.
    pub fn mute_choices(&self, p: &Palette, ids: Vec<i64>, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let spans: [(Option<i64>, String); 5] = [
            (Some(15), tr!("For 15 Minutes")),
            (Some(60), tr!("For 1 Hour")),
            (Some(480), tr!("For 8 Hours")),
            (Some(1440), tr!("For 24 Hours")),
            (None, tr!("Until I turn it back on")),
        ];
        spans
            .into_iter()
            .enumerate()
            .map(|(ix, (minutes, text))| {
                let ids = ids.clone();
                choice(p, ("mute-for", ix as u64).into(), text, false).on_click(cx.listener(move |this, _, _, cx| {
                    this.close_popover(cx);
                    let body = match minutes {
                        Some(m) => json!({"mute_minutes": m}),
                        None => json!({"muted": true}),
                    };
                    for id in &ids {
                        this.change_conversation(*id, "/membership", body.clone(), cx);
                    }
                }))
            })
            .collect()
    }

    /// The conversation's notification level, the one in use ticked.
    pub fn notify_choices(&self, p: &Palette, conv_id: i64, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let now = self.convs.get(&conv_id).and_then(|c| c.membership.as_ref()).map(|m| m.notify.clone());
        let now = now.filter(|n| !n.is_empty()).unwrap_or_else(|| "default".into());
        let levels = [
            ("default", tr!("Use Server Default")),
            ("all", tr!("All Messages")),
            ("mentions", tr!("Only @mentions")),
            ("none", tr!("Nothing")),
        ];
        levels
            .into_iter()
            .enumerate()
            .map(|(ix, (level, text))| {
                choice(p, ("notify-level", ix as u64).into(), text, now == level).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.close_popover(cx);
                        this.change_conversation(conv_id, "/membership", json!({"notify": level}), cx);
                    },
                ))
            })
            .collect()
    }

    /// Each of `ids` read to its newest message, here at once and on the server.
    pub fn mark_many_read(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        for id in &ids {
            if let Some(c) = self.convs.get_mut(id) {
                (c.unread, c.mentions) = (0, 0);
                if let (Some(m), Some(last)) = (c.membership.as_mut(), c.last_message_id) {
                    m.last_read_id = Some(last);
                }
            }
        }
        cx.notify();
        let client = self.client.clone();
        let body = json!({"conversation_ids": ids});
        self.run(async move { client.act(Method::POST, "/api/v1/conversations/read", Some(&body)).await }, cx);
    }

    /// The channels in a category (0: those in none) that you're in.
    pub fn channels_in(&self, category: i64) -> Vec<i64> {
        self.convs
            .values()
            .filter(|c| c.is_channel() && c.membership.is_some())
            .filter(|c| c.category_id.unwrap_or(0) == category)
            .map(|c| c.id)
            .collect()
    }

    /// Every conversation you're in here, for Mark As Read on the server.
    pub fn all_mine(&self) -> Vec<i64> {
        self.convs.values().filter(|c| c.membership.is_some()).map(|c| c.id).collect()
    }
}
