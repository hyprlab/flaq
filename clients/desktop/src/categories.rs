//! The channels in the sidebar as Discord lays them out: those outside any
//! category first, then each category, its header folding its channels away
//! (the one on screen and any unread stay in sight). Admins drag channels and
//! categories into place, add channels to a category from its plus, and
//! rename or remove a category from its menu (a right click). The order is
//! the server's (docs/API.md#conversations): a change is sent whole, and
//! `layout.changed` brings everyone's apps the new one.

use flaq_core::layout::{self, Layout};
use flaq_core::models::{Category, Conversation};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, Render, Window, div};

use crate::io::io;
use crate::palette::{Palette, palette};
use crate::sidebar::iconbtn;
use crate::ui::{clickable, icon, label};
use crate::workspace::Workspace;
use crate::zoom::px;

/// A channel picked up to be dropped elsewhere.
#[derive(Clone)]
pub struct DraggedChannel {
    pub id: i64,
    pub name: String,
}

/// A category picked up to be dropped elsewhere.
#[derive(Clone)]
pub struct DraggedCategory {
    pub id: i64,
    pub name: String,
}

/// What follows the pointer while dragging: the name, on a card.
pub struct DragPreview(String);

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(9.))
            .bg(p.surface)
            .border_1()
            .border_color(p.accent)
            .shadow_md()
            .text_size(px(13.5))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.ink)
            .child(self.0.clone())
    }
}

/// The icon for what a channel is for, or a lock for a private one.
pub fn channel_icon(c: &Conversation) -> &'static str {
    match c.channel_type() {
        "announcement" => "announce",
        "forum" => "forum",
        "media" => "image",
        "voice" => "volume",
        "stage" => "stage",
        _ if is_private(c) => "lock",
        _ => "hash",
    }
}

/// Hidden from a role (as from @everyone), so only some see it.
pub fn is_private(c: &Conversation) -> bool {
    let view = flaq_core::roles::bit("view_channel");
    c.kind == "private" || c.overwrites.iter().any(|o| o.role_id.is_some() && o.deny & view != 0)
}

impl Workspace {
    /// The channels in sidebar order: outside any category, then each
    /// category in order, each by position and then name.
    pub fn channel_sections(&self) -> Vec<(Option<&Category>, Vec<&Conversation>)> {
        let visible = |c: &&Conversation| c.membership.as_ref().is_some_and(|m| !m.hidden) && !c.archived;
        let in_category = |cat: Option<i64>| {
            let mut list: Vec<&Conversation> = self
                .convs
                .values()
                .filter(|c| c.is_channel())
                .filter(visible)
                .filter(|c| self.viewing_as.is_none() || self.can(Some(c), "view_channel"))
                .filter(|c| c.category_id.filter(|id| self.category(*id).is_some()) == cat)
                .collect();
            list.sort_by(|a, b| (a.position, &a.name).cmp(&(b.position, &b.name)));
            list
        };
        let mut out = vec![(None, in_category(None))];
        let mut cats: Vec<&Category> = self.categories.iter().collect();
        cats.sort_by_key(|c| (c.position, c.id));
        out.extend(cats.into_iter().map(|c| (Some(c), in_category(Some(c.id)))));
        out
    }

    pub fn category(&self, id: i64) -> Option<&Category> {
        self.categories.iter().find(|c| c.id == id)
    }

    /// The layout as the server sent it: categories, and each channel's place.
    pub fn take_layout(&mut self, layout: Layout) {
        self.categories = layout.categories;
        for place in layout.channels {
            if let Some(c) = self.convs.get_mut(&place.id) {
                (c.category_id, c.position) = (place.category_id, place.position);
            }
        }
    }

    pub fn reload_layout(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(layout) = io(async move { layout::fetch(&client).await }).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.take_layout(layout);
                cx.notify();
            });
        })
        .detach();
    }

    /// The sidebar's channels: each section's header and rows.
    pub fn render_channels(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        for (category, channels) in self.channel_sections() {
            let folded = category.is_some_and(|c| self.collapsed.contains(&c.id));
            if let Some(c) = category {
                out.push(self.category_header(c, folded, cx).into_any_element());
            } else if !channels.is_empty() || self.categories.is_empty() {
                out.push(self.loose_header(cx).into_any_element());
            }
            for c in channels {
                let shown = !folded || self.active == Some(c.id) || c.unread > 0;
                if shown {
                    out.push(self.draggable(self.conversation_row(c, cx), c, cx));
                }
                out.extend(self.voice_rows(c, cx).map(|rows| rows.into_any_element()));
            }
        }
        out
    }

    fn loose_header(&self, cx: &mut Context<Self>) -> gpui_kit::Stateful<Div> {
        let p = palette(cx);
        header_row(label(&p, tr!("Channels"))).id("channels-header").child(self.add_button(&p, None, cx)).when(
            self.can(None, "manage_channels"),
            |d| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        let menu = crate::popover::Popover::Category { id: 0, at: ev.position, more: false };
                        this.show_popover(menu, window, cx);
                    }),
                )
            },
        )
    }

    fn add_button(&self, p: &Palette, category: Option<i64>, cx: &mut Context<Self>) -> impl IntoElement {
        let id = gpui_kit::SharedString::from(format!("new-channel-{}", category.unwrap_or(0)));
        clickable(iconbtn(p, id, "plus", 17.), p.hover)
            .size(px(26.))
            .on_click(cx.listener(move |this, _, window, cx| this.open_new_channel_in(category, window, cx)))
    }

    fn category_header(&self, c: &Category, folded: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        let (id, admin) = (c.id, self.can(None, "manage_channels"));
        let title = div()
            .id(("category", id as u64))
            .flex()
            .flex_1()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.collapsed.remove(&id) {
                    this.collapsed.insert(id);
                }
                cx.notify();
            }))
            .child(icon(if folded { "chevron-right" } else { "chevron-down" }, 12., p.muted))
            .child(label(&p, c.name.clone()));
        let title = if admin {
            let dragged = DraggedCategory { id, name: c.name.clone() };
            title.on_drag(dragged, |d, _, _, cx| cx.new(|_| DragPreview(d.name.to_uppercase())))
        } else {
            title
        };
        let drop = p.wash;
        header_row(title).id(("category-row", id as u64)).when(admin, |d| {
            d.child(self.add_button(&p, Some(id), cx))
                .drag_over::<DraggedChannel>(move |s, _, _, _| s.bg(drop))
                .drag_over::<DraggedCategory>(move |s, _, _, _| s.bg(drop))
                .on_drop(
                    cx.listener(move |this, d: &DraggedChannel, _, cx| this.move_channel(d.id, Some(id), None, cx)),
                )
                .on_drop(cx.listener(move |this, d: &DraggedCategory, _, cx| this.move_category(d.id, id, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        let menu = crate::popover::Popover::Category { id, at: ev.position, more: false };
                        this.show_popover(menu, window, cx);
                    }),
                )
        })
    }

    /// A channel's row, which an admin can drag, and drop another on.
    fn draggable(&self, row: gpui_kit::Stateful<Div>, c: &Conversation, cx: &mut Context<Self>) -> AnyElement {
        if !self.can(None, "manage_channels") {
            return row.into_any_element();
        }
        let (id, category) = (c.id, c.category_id.filter(|id| self.category(*id).is_some()));
        let drop = palette(cx).wash;
        row.on_drag(DraggedChannel { id, name: format!("#{}", c.name) }, |d, _, _, cx| {
            cx.new(|_| DragPreview(d.name.clone()))
        })
        .drag_over::<DraggedChannel>(move |s, _, _, _| s.bg(drop))
        .on_drop(cx.listener(move |this, d: &DraggedChannel, _, cx| this.move_channel(d.id, category, Some(id), cx)))
        .into_any_element()
    }

    /// Puts a channel in `category` (None: outside any), just before
    /// `before`, or last; then sends the whole order.
    fn move_channel(&mut self, id: i64, category: Option<i64>, before: Option<i64>, cx: &mut Context<Self>) {
        if before == Some(id) {
            return;
        }
        let mut order = self.order();
        for (_, ids) in &mut order {
            ids.retain(|c| *c != id);
        }
        if let Some((_, ids)) = order.iter_mut().find(|(cat, _)| *cat == category) {
            let at = before.and_then(|b| ids.iter().position(|c| *c == b)).unwrap_or(ids.len());
            ids.insert(at, id);
        }
        self.send_order(order, cx);
    }

    /// Puts a category just before another.
    fn move_category(&mut self, id: i64, before: i64, cx: &mut Context<Self>) {
        if id == before {
            return;
        }
        let mut order = self.order();
        let Some(from) = order.iter().position(|(c, _)| *c == Some(id)) else { return };
        let moved = order.remove(from);
        let at = order.iter().position(|(c, _)| *c == Some(before)).unwrap_or(order.len());
        order.insert(at, moved);
        self.send_order(order, cx);
    }

    /// The order now: each section's category and its channels' ids.
    fn order(&self) -> Vec<(Option<i64>, Vec<i64>)> {
        let sections = self.channel_sections();
        sections.into_iter().map(|(cat, list)| (cat.map(|c| c.id), list.iter().map(|c| c.id).collect())).collect()
    }

    /// Shows the order at once, then sends it; the server's answer, and
    /// everyone else's, comes back as layout.changed.
    fn send_order(&mut self, order: Vec<(Option<i64>, Vec<i64>)>, cx: &mut Context<Self>) {
        let mut position = 0;
        for (cat, ids) in &order {
            if let Some(c) = cat.and_then(|id| self.categories.iter_mut().find(|c| c.id == id)) {
                position += 1;
                c.position = position;
            }
            for (n, id) in ids.iter().enumerate() {
                if let Some(conv) = self.convs.get_mut(id) {
                    (conv.category_id, conv.position) = (*cat, n as i64 + 1);
                }
            }
        }
        let loose = order.iter().find(|(c, _)| c.is_none()).map(|(_, ids)| ids.clone()).unwrap_or_default();
        let groups: Vec<(i64, Vec<i64>)> = order.into_iter().filter_map(|(c, ids)| Some((c?, ids))).collect();
        let client = self.client.clone();
        self.run(async move { layout::arrange(&client, &groups, &loose).await }, cx);
        cx.notify();
    }
}

fn header_row(title: impl IntoElement) -> Div {
    div().flex().items_center().justify_between().mt(px(18.)).mb(px(4.)).px(px(10.)).rounded(px(8.)).child(title)
}
