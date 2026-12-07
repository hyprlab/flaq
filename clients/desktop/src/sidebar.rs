//! The sidebar (docs/DESIGN.md): the server's face and name,
//! the views, channels and direct messages, and the account row.

use flaq_core::models::Conversation;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, Stateful, div, relative};

use crate::chrome::{drag_region, owns_press};
use crate::palette::{Palette, palette};
use crate::presence::corner;
use crate::servers::{face, label as server_label};
use crate::ui::{avatar, clickable, icon, label};
use crate::views::View;
use crate::workspace::Workspace;
use crate::zoom::px;

/// The sidebar's width, which a settings sheet's sections take too, so
/// moving between the two doesn't shift the line beside them.
pub const SIDEBAR_W: f32 = 276.;
/// The room between the sidebar's edges and what it holds.
pub const EDGE: f32 = 14.;
/// The box at the sidebar's foot with your name, which a settings sheet
/// shows in the same place.
pub const ACCOUNT_H: f32 = 56.;

/// The short accent bar beside a chosen row, halfway between its left edge
/// and the sidebar's.
fn active_bar(p: &Palette) -> Div {
    const W: f32 = 3.;
    let left = -(EDGE + W) / 2.;
    div().absolute().left(px(left)).top(relative(0.2)).bottom(relative(0.2)).w(px(W)).rounded_full().bg(p.accent)
}

/// A sidebar row's shape; `clickable` makes it work.
fn row(p: &Palette, id: impl Into<gpui_kit::ElementId>, active: bool) -> Stateful<Div> {
    let base =
        div().id(id).relative().flex().items_center().rounded(px(10.)).text_color(if active { p.ink } else { p.muted });
    if active { base.bg(p.selected).child(active_bar(p)) } else { base }
}

pub fn badge(p: &Palette, n: i64) -> Div {
    div()
        .ml_auto()
        .min_w(px(20.))
        .px(px(6.))
        .py(px(1.))
        .rounded_full()
        .bg(p.accent_fill)
        .text_color(p.accent_ink)
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .flex()
        .justify_center()
        .child(n.to_string())
}

/// An icon button's shape; `clickable` or `unbuilt` says whether it works.
pub fn iconbtn(p: &Palette, id: impl Into<gpui_kit::ElementId>, name: &str, size: f32) -> Stateful<Div> {
    owns_press(div().id(id))
        .size(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .child(icon(name, size, p.muted))
}

impl Workspace {
    /// Beside the server rail, so its left corners are square.
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let (_, dms) = self.sidebar_order();
        let server = self.client.server();
        let (name, logo) = (server_label(&self.server, server), self.server_icon.clone());
        let head = drag_region(div())
            .flex()
            .items_center()
            .justify_between()
            .px(px(8.))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(9.))
                    .child(face(&name, server, logo, 28., 8.))
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(name.clone()),
                    ),
            )
            .child(
                clickable(iconbtn(&p, "new-message", "edit", 20.), p.hover)
                    .on_click(cx.listener(|this, _, window, cx| this.open_new_dm(window, cx))),
            );
        let pending = self.relations.values().filter(|k| **k == flaq_core::people::Kind::Incoming).count() as i64;
        let views = View::ALL.map(|(view, name, icon_name)| {
            let waiting = if view == View::People { pending } else { 0 };
            clickable(row(&p, name, self.view == Some(view)), p.hover)
                .on_click(cx.listener(move |this, _, window, cx| this.show_view(view, window, cx)))
                .gap(px(11.))
                .px(px(10.))
                .py(px(8.))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .child(icon(icon_name, 18., p.muted))
                .child(div().flex_1().child(tr_dyn!(name)))
                .when(waiting > 0, |d| d.child(badge(&p, waiting)))
        });
        let section = |title: String, id: &'static str, cx: &mut Context<Self>| {
            let add = clickable(iconbtn(&p, id, "plus", 17.), p.hover)
                .size(px(26.))
                .on_click(cx.listener(move |this, _, window, cx| this.open_new_dm(window, cx)));
            div()
                .flex()
                .items_center()
                .justify_between()
                .mt(px(22.))
                .mb(px(6.))
                .px(px(10.))
                .child(label(&p, title))
                .child(add)
        };
        let viewing = self.viewing_as.and_then(|id| self.roles.iter().find(|r| r.id == id)).map(|r| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .mb(px(10.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .bg(p.wash)
                .text_size(px(13.))
                .child(div().flex_1().child(tr!("Viewing as {role}", role = format!("@{}", r.name))))
                .child(
                    clickable(div().id("view-as-back"), p.hover)
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(7.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent)
                        .on_click(cx.listener(|this, _, _, cx| this.view_as(None, cx)))
                        .child(tr!("Back")),
                )
        });
        let scroll = div()
            .id("sidebar-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .mx(px(-10.))
            .px(px(10.))
            .child(div().flex().flex_col().gap(px(2.)).children(views).children(self.events_row(&p, cx)))
            .children(self.render_channels(cx))
            .child(section(tr!("Direct messages"), "new-dm", cx))
            .children(dms.into_iter().map(|c| self.conversation_row(c, cx)));
        div()
            .w(px(SIDEBAR_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.panel)
            .border_r_1()
            .border_color(p.line)
            .pt(px(18.))
            .px(px(EDGE))
            .pb(px(EDGE))
            .child(head)
            .children(viewing)
            .child(scroll)
            .children(self.render_call_panel(cx).map(|panel| panel.mt(px(10.))))
            .child(self.account_row(cx).mt(px(if crate::call::current(cx).is_some() { 0. } else { 10. })))
    }

    pub fn conversation_row(&self, c: &Conversation, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = palette(cx);
        let active = self.view.is_none() && self.active == Some(c.id);
        let unread = c.unread > 0 && !active;
        let id = c.id;
        let face = if c.is_channel() {
            div().w(px(20.)).flex().justify_center().child(icon(crate::categories::channel_icon(c), 16., p.muted))
        } else {
            let other = c.member_ids.iter().flatten().copied().find(|u| *u != self.me.id).unwrap_or(self.me.id);
            avatar(self.user(other), other, 20., cx).relative().child(corner(&p, self.shown(other), p.panel, 10.))
        };
        let weight = if active {
            FontWeight::SEMIBOLD
        } else if unread {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        };
        let mentions = if active { 0 } else { c.mentions };
        let muted = c.membership.as_ref().is_some_and(|m| m.muted);
        clickable(row(&p, ("conv", c.id as u64), active), p.hover)
            .gap(px(10.))
            .px(px(10.))
            .py(px(7.))
            .mt(px(2.))
            .text_size(px(13.5))
            .font_weight(weight)
            .when(unread && !muted, |d| d.text_color(p.ink))
            .when(muted && !active, |d| d.opacity(0.55))
            .on_click(cx.listener(move |this, _, window, cx| {
                if this.convs.get(&id).is_some_and(|c| c.is_call_channel()) {
                    this.join_call(id, cx);
                }
                this.open(id, window, cx);
            }))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, ev: &gpui_kit::MouseDownEvent, window, cx| {
                    let menu = crate::popover::Popover::Conversation { conv_id: id, at: ev.position, more: 0 };
                    this.show_popover(menu, window, cx);
                }),
            )
            .child(face)
            .child(div().flex_1().min_w_0().truncate().child(self.title(c)))
            .children(self.voice_count(c, &p))
            .when(mentions > 0, |d| d.child(badge(&p, mentions)))
    }

    /// Over Account or Server settings, the box with your name where the
    /// sidebar has it, so its menu is at hand there too. Its own id keeps
    /// its controls' clicks apart from the sidebar's under the sheet.
    pub fn render_account_foot(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (view, _) = self.overlay.as_ref()?;
        (view.entity_type() == std::any::TypeId::of::<crate::settings::Settings>()).then(|| {
            div()
                .id("account-foot")
                .absolute()
                .left_0()
                .bottom_0()
                .w(px(SIDEBAR_W - 1.))
                .px(px(EDGE))
                .pb(px(EDGE))
                .child(self.account_row(cx))
        })
    }

    /// Your face, name and handle in a box of the rail's color, as Discord's,
    /// opening the menu at your name; and signing out.
    fn account_row(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let me = &self.me;
        let face = avatar(Some(me), me.id, 36., cx).relative().child(corner(&p, self.shown(me.id), p.bg, 13.));
        let meta = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.ink)
                    .truncate()
                    .child(me.display_name.clone()),
            )
            .child(div().text_size(px(11.5)).text_color(p.faint).truncate().child(format!("@{}", me.handle)));
        div()
            .flex()
            .items_center()
            .flex_none()
            .h(px(ACCOUNT_H))
            .gap(px(4.))
            .px(px(6.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .bg(p.bg)
            .child(
                clickable(div().id("me"), p.hover)
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(9.))
                    .p(px(4.))
                    .rounded(px(10.))
                    .when(self.me_menu.is_some(), |d| d.bg(p.selected))
                    .on_click(cx.listener(|this, _, window, cx| this.toggle_me_menu(window, cx)))
                    .child(face)
                    .child(meta),
            )
            .child(self.voice_buttons(cx))
    }
}
