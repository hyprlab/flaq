//! The member list beside a channel or group, as Discord has it: shown and
//! hidden from the bar, people grouped under their highest hoisted role
//! while online, then Online and Offline. Only the rows on screen are drawn,
//! so a server of thousands scrolls as one of ten. A click on someone opens
//! their profile card (profile.rs).

use std::collections::HashMap;

use flaq_core::members;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Pixels, div, point, uniform_list};

use crate::io::io;
use crate::motion::{Leaving, SMOOTH, slide_open};
use crate::palette::{Palette, palette};
use crate::presence::corner;
use crate::ui::{avatar, clickable, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

pub const WIDTH: f32 = 248.;
const ROW: f32 = 44.;

#[derive(Clone)]
enum Item {
    Head(String),
    Person(i64),
}

impl Workspace {
    /// Whether the list shows beside what is open now.
    pub fn member_list_shown(&self) -> bool {
        self.member_list && self.member_list_fits()
    }

    /// Whether what is open has room for the list: a channel or group,
    /// with no thread or view beside it.
    fn member_list_fits(&self) -> bool {
        let conv = self.active.and_then(|id| self.convs.get(&id));
        self.view.is_none() && self.thread.is_none() && conv.is_some_and(|c| c.kind != "dm")
    }

    /// Shows or hides the list; it slides open and shut.
    pub fn toggle_member_list(&mut self, cx: &mut Context<Self>) {
        self.member_leaving = self.member_list_shown().then(|| Leaving::new(()));
        self.member_list = !self.member_list;
        cx.notify();
    }

    /// Who is in the conversation, fetched once and again when its count
    /// changes; a group's members are in it already.
    fn members_of(&mut self, conv_id: i64, cx: &mut Context<Self>) -> Option<Vec<i64>> {
        let conv = self.convs.get(&conv_id)?;
        if let Some(ids) = conv.member_ids.clone() {
            return Some(ids);
        }
        let count = conv.member_count.unwrap_or_default();
        match self.members.get(&conv_id) {
            // Being fetched, or fetched at this count.
            Some((n, ids)) if *n == -1 || *n == count => return ids.clone(),
            _ => {}
        }
        let stale = self.members.get(&conv_id).and_then(|(_, ids)| ids.clone());
        self.members.insert(conv_id, (-1, stale.clone()));
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { members::members(&client, conv_id).await }).await;
            let _ = this.update(cx, |this, cx| {
                let ids = got.ok().map(|list| list.into_iter().map(|m| m.user.id).collect());
                this.members.insert(conv_id, (count, ids));
                cx.notify();
            });
        })
        .detach();
        stale
    }

    /// The rows: hoisted roles' people, then Online, then Offline, each by name.
    fn member_items(&self, ids: &[i64]) -> Vec<Item> {
        let mut hoisted: Vec<_> = self.roles.iter().filter(|r| r.hoist && !r.everyone).collect();
        hoisted.sort_by_key(|r| -r.position);
        let mut groups: HashMap<Option<i64>, Vec<i64>> = HashMap::new();
        let mut offline = Vec::new();
        for id in ids {
            if !self.shown(*id).is_on() {
                offline.push(*id);
                continue;
            }
            let held = self.user(*id).map(|u| u.role_ids.clone()).unwrap_or_default();
            let role = hoisted.iter().find(|r| held.contains(&r.id)).map(|r| r.id);
            groups.entry(role).or_default().push(*id);
        }
        let by_name = |list: &mut Vec<i64>| {
            list.sort_by_cached_key(|id| self.user(*id).map(|u| u.display_name.to_lowercase()).unwrap_or_default())
        };
        let mut items = Vec::new();
        let mut section = |name: String, mut list: Vec<i64>| {
            if !list.is_empty() {
                by_name(&mut list);
                items.push(Item::Head(format!("{name} — {}", list.len())));
                items.extend(list.into_iter().map(Item::Person));
            }
        };
        for role in &hoisted {
            section(role.name.clone(), groups.remove(&Some(role.id)).unwrap_or_default());
        }
        section(tr!("Online"), groups.remove(&None).unwrap_or_default());
        section(tr!("Offline"), offline);
        items
    }

    fn member_row(&self, p: &Palette, user_id: i64, cx: &mut Context<Self>) -> AnyElement {
        let user = self.user(user_id);
        let shown = self.shown(user_id);
        let name = user.map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let status = user.map(|u| u.status.clone()).filter(|s| !s.text.is_empty() || !s.emoji.is_empty());
        let line = status.map(|s| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .text_size(px(12.))
                .text_color(p.muted)
                .when(!s.emoji.is_empty(), |d| d.child(crate::emoji::glyph(s.emoji.clone(), 12.)))
                .child(div().truncate().child(s.text))
        });
        clickable(div().id(("member", user_id as u64)), p.hover)
            .h(px(ROW - 2.))
            .mt(px(2.))
            .mx(px(8.))
            .px(px(8.))
            .flex()
            .items_center()
            .gap(px(12.))
            .rounded(px(8.))
            .when(!shown.is_on(), |d| d.opacity(0.45))
            .on_click(cx.listener(move |this, ev: &gpui_kit::ClickEvent, window, cx| {
                // Beside the list, level with the row.
                let left = window.viewport_size().width - px(WIDTH + 8.);
                this.open_profile(user_id, point(left, ev.position().y - px(20.)), true, window, cx);
            }))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                    this.open_member_menu(user_id, ev.position, window, cx)
                }),
            )
            .child(avatar(user, user_id, 32., cx).relative().flex_none().child(corner(p, shown, p.panel, 14.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(self.name_color(user_id).unwrap_or(p.ink))
                                    .truncate()
                                    .child(name),
                            )
                            .when(self.is_bot(user_id), |d| d.child(crate::bots_ui::badge(p, tr!("BOT")))),
                    )
                    .children(line),
            )
            .into_any_element()
    }

    /// The list, rounding the window's corner `corner`: sliding open as it
    /// appears, or shut while it leaves.
    pub fn render_member_list(&mut self, corner: Pixels, cx: &mut Context<Self>) -> Option<AnyElement> {
        let leaving = self.member_leaving.as_ref().filter(|_| !self.member_list).map(|l| l.left(SMOOTH));
        if !self.member_list_fits() || !(self.member_list || leaving.is_some()) {
            return None;
        }
        let conv_id = self.active?;
        let p = palette(cx);
        let ids = self.members_of(conv_id, cx);
        let items = ids.as_deref().map(|ids| self.member_items(ids)).unwrap_or_default();
        let manage = self.convs.get(&conv_id).filter(|c| c.is_channel() && !c.is_default).map(|_| {
            clickable(div().id("manage-members"), p.hover)
                .mx(px(8.))
                .mt(px(10.))
                .px(px(10.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .text_size(px(13.5))
                .text_color(p.muted)
                .on_click(cx.listener(|this, _, window, cx| this.open_members(window, cx)))
                .child(icon("people", 16., p.muted))
                .child(tr!("Manage members"))
        });
        let weak = cx.entity().downgrade();
        let list = uniform_list("member-list", items.len(), move |range, _, cx| {
            let Some(ws) = weak.upgrade() else { return Vec::new() };
            let p = palette(cx);
            range
                .map(|ix| match &items[ix] {
                    Item::Head(text) => div()
                        .h(px(ROW))
                        .px(px(16.))
                        .pb(px(4.))
                        .flex()
                        .items_end()
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.muted)
                        .child(text.to_uppercase())
                        .into_any_element(),
                    Item::Person(id) => ws.update(cx, |ws, cx| ws.member_row(&p, *id, cx)),
                })
                .collect::<Vec<AnyElement>>()
        })
        .flex_1()
        .pb(px(12.));
        let panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .bg(p.panel)
            .border_l_1()
            .border_color(p.line)
            .rounded_br(corner)
            .children(manage)
            .child(list);
        Some(match leaving {
            Some(left) => {
                div().flex_none().h_full().overflow_hidden().w(px(WIDTH * left)).child(panel).into_any_element()
            }
            None => slide_open(panel, "member-list", WIDTH).into_any_element(),
        })
    }
}
