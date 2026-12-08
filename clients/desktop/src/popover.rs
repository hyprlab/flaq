//! What opens over the workspace at a point and closes on a click anywhere
//! else or Escape: a message's menu (a right click, or its toolbar's "more")
//! and a conversation's pinned messages.

use flaq_core::conversation::{Body, open_all};
use flaq_core::models::{Message, MessagePage};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, Animation, AnimationExt, AnyElement, App, ClipboardItem, Context, Div, FontWeight, MouseButton, Pixels,
    Point, SharedString, Window, anchored, deferred, div, point,
};

use crate::dialog::on_escape;
use crate::emoji_picker::QUICK;
use crate::io::io;
use crate::messages::content;
use crate::motion::{self, LEAVE, Leaving, ease_out, inert};
use crate::msgbar::Action;
use crate::palette::{Palette, palette};
use crate::time;
use crate::timeline::Row;
use crate::ui::{avatar, clickable, icon, menu_item, menu_panel, menu_separator, shown_on_hover};
use crate::workspace::Workspace;
use crate::zoom::px;

/// How far a popover travels as it opens.
const RISE: f32 = 6.;

pub enum Popover {
    /// A message's menu, at the pointer.
    Message { m: Box<Message>, at: Point<Pixels>, in_thread: bool },
    /// A conversation's pinned messages, under the button; None while they load.
    Pins { at: Point<Pixels>, rows: Option<Vec<Row>> },
    /// A conversation's menu, from a right click on it in the sidebar, and
    /// its submenu open: 1 muting, 2 notifications.
    Conversation { conv_id: i64, at: Point<Pixels>, more: u8 },
    /// A channel's threads, active or archived; None while they load.
    Threads { conv_id: i64, at: Point<Pixels>, archived: bool, list: Option<Vec<Message>> },
    /// A category's menu (category_menu.rs); 0 is the "Channels" header.
    Category { id: i64, at: Point<Pixels>, more: bool },
    /// Someone's profile card (profile.rs).
    Profile(Box<crate::profile::Card>),
    /// The Inbox (inbox.rs).
    Inbox(Box<crate::inbox::Inbox>),
    /// The server's scheduled events (events_ui.rs).
    Events { at: Point<Pixels> },
    /// What may be done to someone (moderation_ui.rs), with its timeouts open.
    Member { user_id: i64, at: Point<Pixels>, timeouts: bool },
    /// Someone in voice: their volume for you and what may be done (voice_menu.rs).
    Voice { user_id: i64, at: Point<Pixels>, volume: gpui_kit::Entity<gpui_kit::component::slider::SliderState> },
    /// The soundboard's grid (soundboard.rs).
    Soundboard { at: Point<Pixels> },
}

impl Popover {
    /// Names the popover's opening, so a new one plays it again: which
    /// kind it is and where it opened.
    fn key(&self) -> SharedString {
        let (kind, at) = match self {
            Popover::Message { at, .. } => ("message", *at),
            Popover::Pins { at, .. } => ("pins", *at),
            Popover::Conversation { at, .. } => ("conversation", *at),
            Popover::Threads { at, .. } => ("threads", *at),
            Popover::Category { at, .. } => ("category", *at),
            Popover::Profile(card) => ("profile", card.at),
            Popover::Inbox(inbox) => ("inbox", inbox.at),
            Popover::Events { at } => ("events", *at),
            Popover::Member { at, .. } => ("member", *at),
            Popover::Voice { at, .. } => ("voice", *at),
            Popover::Soundboard { at } => ("soundboard", *at),
        };
        format!("popover-{kind}-{}-{}", f32::from(at.x), f32::from(at.y)).into()
    }
}

/// Copy ID, in developer mode (App settings > Advanced).
pub fn copy_id(
    p: &Palette,
    key: &'static str,
    text: String,
    id: i64,
    cx: &mut Context<Workspace>,
) -> gpui_kit::Stateful<Div> {
    menu_item(p, key, "copy", text, false).on_click(cx.listener(move |this, _, _, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string(id.to_string()));
        this.close_popover(cx);
    }))
}

impl Workspace {
    pub fn show_popover(&mut self, popover: Popover, window: &mut Window, cx: &mut Context<Self>) {
        self.menu_focus.focus(window, cx);
        self.popover = Some(popover);
        self.popover_leaving = None;
        cx.notify();
    }

    /// Closes what is open; it fades out (workspace_motion.rs).
    pub fn close_popover(&mut self, cx: &mut Context<Self>) {
        self.keep_note(cx);
        self.popover_leaving = self.popover.take().map(Leaving::new);
        cx.notify();
    }

    /// What is open, or what is fading out.
    pub fn popover_shown(&self) -> Option<&Popover> {
        self.popover.as_ref().or(self.popover_leaving.as_ref().map(|l| &l.what))
    }

    pub fn open_pins(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(conv_id) = self.active else { return };
        self.show_popover(Popover::Pins { at, rows: None }, window, cx);
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let page: MessagePage = client.get(&format!("/api/v1/conversations/{conv_id}/pins")).await?;
                let bodies = open_all(&keyring, &page.messages).await;
                Ok::<_, flaq_core::api::ApiError>(page.messages.into_iter().zip(bodies).map(|(m, b)| Row::new(m, b)))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match fetched {
                    Ok(found) => {
                        if let Some(Popover::Pins { rows, .. }) = this.popover.as_mut() {
                            *rows = Some(found.collect());
                        }
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What is open, over everything, with the layer that closes it: it
    /// fades in as it slides the last few pixels away from where it was
    /// opened, and out when it closes.
    pub fn render_popover(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let popover = self.popover_shown()?;
        let p = palette(cx);
        let (panel, at, corner) = match popover {
            Popover::Message { m, at, in_thread } => (self.message_menu(m, *in_thread, &p, cx), *at, Anchor::TopLeft),
            Popover::Pins { at, rows, .. } => (self.pins_panel(rows.as_deref(), &p, cx), *at, Anchor::TopRight),
            Popover::Threads { at, archived, list, .. } => {
                (self.threads_panel(*archived, list.as_deref(), &p, cx), *at, Anchor::TopRight)
            }
            Popover::Events { at } => (self.events_panel(&p, cx), *at, Anchor::TopLeft),
            Popover::Member { user_id, at, timeouts } => {
                (self.member_menu(*user_id, *at, *timeouts, &p, cx), *at, Anchor::TopLeft)
            }
            Popover::Voice { user_id, at, volume } => (self.voice_menu(*user_id, volume, &p, cx), *at, Anchor::TopLeft),
            Popover::Soundboard { at } => (self.soundboard_panel(&p, cx), *at, Anchor::BottomLeft),
            Popover::Inbox(inbox) => (self.inbox_panel(inbox, &p, cx), inbox.at, Anchor::TopRight),
            Popover::Profile(card) => {
                let corner = if card.left { Anchor::TopRight } else { Anchor::TopLeft };
                (self.profile_card(card, &p, cx), card.at, corner)
            }
            Popover::Category { id, at, .. } => (crate::category_menu::menu(self, *id, &p, cx)?, *at, Anchor::TopLeft),
            Popover::Conversation { conv_id, at, .. } => {
                (crate::conversation_menu::menu(self, *conv_id, &p, window, cx)?, *at, Anchor::TopLeft)
            }
        };
        let panel = panel
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        // It opens RISE short of its place, toward the point it opens from.
        let below = matches!(corner, Anchor::TopLeft | Anchor::TopRight);
        let start = at + point(px(0.), px(if below { -RISE } else { RISE }));
        let shift = move |el: Div, t: f32| if below { el.pt(px(RISE * t)) } else { el.pb(px(RISE * t)) };
        let shown = match &self.popover_leaving {
            Some(leaving) if self.popover.is_none() => {
                shift(div().relative().child(panel).child(inert()), 1.).opacity(leaving.left(LEAVE)).into_any_element()
            }
            _ => div()
                .child(panel)
                .with_animation(popover.key(), Animation::new(motion::QUICK).with_easing(ease_out), move |el, t| {
                    shift(el, t).opacity(t)
                })
                .into_any_element(),
        };
        let placed = anchored().position(start).anchor(corner).snap_to_window_with_margin(px(8.)).child(shown);
        if self.popover.is_none() {
            return Some(deferred(placed).with_priority(1).into_any_element());
        }
        let size = window.viewport_size();
        let layer = div()
            .w(size.width)
            .h(size.height)
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_popover(cx)))
            .on_mouse_down(MouseButton::Right, cx.listener(|this, _, _, cx| this.close_popover(cx)));
        let weak = cx.entity().downgrade();
        let escape = move |_: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.close_popover(cx));
        };
        let both = div().child(anchored().position(point(px(0.), px(0.))).child(layer)).child(placed);
        Some(deferred(on_escape(both, &self.menu_focus, escape)).with_priority(1).into_any_element())
    }

    fn message_menu(&self, m: &Message, in_thread: bool, p: &Palette, cx: &mut Context<Self>) -> Div {
        let row = self.row_of(m.id);
        let readable = row.is_some_and(|r| matches!(r.body, Body::Text { .. }));
        let mine = m.user_id == Some(self.me.id);
        let saved = self.saved.contains(&m.id);
        let conv = self.convs.get(&m.conversation_id);
        let can_pin = self.can(conv, "pin_messages") || self.can(conv, "manage_messages");
        let quick = div().flex().gap(px(4.)).p(px(4.)).children(QUICK.iter().take(5).map(|e| {
            let (emoji, id) = (e.to_string(), m.id);
            clickable(div().id(SharedString::from(format!("quick-{e}"))), p.hover)
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .bg(p.field)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_popover(cx);
                    this.toggle_reaction(id, &emoji, cx);
                }))
                .child(crate::emoji::glyph(e.to_string(), 20.))
        }));
        let item =
            |id: &'static str, glyph: &'static str, text: String, danger: bool| menu_item(p, id, glyph, text, danger);
        let developer = crate::prefs::developer().then(|| copy_id(p, "m-id", tr!("Copy Message ID"), m.id, cx));
        let act = |act: Action, m: &Message| {
            let m = m.clone();
            cx.listener(move |this: &mut Workspace, _, window, cx| {
                this.close_popover(cx);
                this.act_on(act, &m, window, cx);
            })
        };
        let text = row.and_then(|r| match &r.body {
            Body::Text { text, .. } => Some(text.clone()),
            _ => None,
        });
        let (conv, id) = (m.conversation_id, m.id);
        menu_panel(p, 240.)
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(readable, |d| d.child(quick))
            .when(readable, |d| {
                d.child(item("m-react", "emoji-add", tr!("Add Reaction"), false).on_click(act(Action::React, m)))
            })
            .when(readable && !in_thread, |d| {
                d.child(item("m-reply", "reply", tr!("Reply"), false).on_click(act(Action::Reply, m)))
            })
            .when(readable && m.poll.is_none(), |d| {
                d.child(item("m-forward", "forward", tr!("Forward"), false).on_click(act(Action::Forward, m)))
            })
            .when(mine && readable, |d| {
                d.child(item("m-edit", "edit", tr!("Edit Message"), false).on_click(act(Action::Edit, m)))
            })
            .when(!in_thread && m.thread_id.is_none(), |d| {
                let root = m.clone();
                let start = item("m-new-thread", "thread", tr!("Create Thread"), false).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.close_popover(cx);
                        this.open_thread(root.conversation_id, root.id, window, cx);
                        let naming = crate::category_menu::Naming::Thread(Box::new(root.clone()), String::new());
                        this.ask_name(naming, window, cx);
                    },
                ));
                let reply = item("m-thread", "message", tr!("Reply in Thread"), false).on_click(act(Action::Thread, m));
                d.when(m.thread.as_ref().is_none_or(|t| t.name.is_none()), |d| d.child(start)).child(reply)
            })
            .when(can_pin, |d| {
                d.child(
                    item("m-pin", if m.pinned { "unpin" } else { "pin" }, pin_label(m.pinned), false)
                        .on_click(act(Action::Pin, m)),
                )
            })
            .child(
                item("m-save", if saved { "bookmark-filled" } else { "bookmark" }, save_label(saved), false)
                    .on_click(act(Action::Save, m)),
            )
            .child(menu_separator(p))
            .children(text.map(|text| {
                item("m-copy", "copy", tr!("Copy Text"), false).on_click(cx.listener(move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                    this.close_popover(cx);
                }))
            }))
            .child(item("m-unread", "unread", tr!("Mark Unread"), false).on_click(act(Action::MarkUnread, m)))
            .child(item("m-link", "link", tr!("Copy Message Link"), false).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(this.message_link(conv, id)));
                    this.close_popover(cx);
                },
            )))
            .children(developer)
            .when(mine || self.can(self.convs.get(&m.conversation_id), "manage_messages"), |d| {
                d.child(menu_separator(p))
                    .child(item("m-delete", "delete", tr!("Delete Message"), true).on_click(act(Action::Delete, m)))
            })
    }

    fn pins_panel(&self, rows: Option<&[Row]>, p: &Palette, cx: &mut Context<Self>) -> Div {
        let head = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(10.))
            .child(icon("pin", 18., p.muted))
            .child(
                div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(tr!("Pinned Messages")),
            );
        let body = match rows {
            None => vec![note(p, tr!("Loading…"))],
            Some([]) => vec![note(p, tr!("Nothing is pinned here yet. Pin a message from its menu to keep it here."))],
            Some(rows) => rows.iter().map(|r| self.pinned(r, p, cx).into_any_element()).collect(),
        };
        menu_panel(p, 440.)
            .flex()
            .flex_col()
            .max_h(px(560.))
            .child(head)
            .child(div().id("pins").flex().flex_col().gap(px(6.)).overflow_y_scroll().children(body))
    }

    fn pinned(&self, row: &Row, p: &Palette, cx: &mut Context<Self>) -> Div {
        let m = &row.m;
        let sender = m.user_id.unwrap_or_default();
        let when = time::parse(&m.created_at).map(|t| time::day(t.date_naive())).unwrap_or_default();
        let (conv, id, unpin) = (m.conversation_id, m.id, m.clone());
        div()
            .group("pinned")
            .relative()
            .flex()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(12.))
            .bg(p.field)
            .child(avatar(self.user(sender), sender, 32., cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(7.))
                            .child(
                                div().text_size(px(14.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(
                                    self.user(sender).map_or_else(|| tr!("Someone"), |u| u.display_name.clone()),
                                ),
                            )
                            .child(div().text_size(px(12.)).text_color(p.faint).child(when)),
                    )
                    .child(content(self, row, cx)),
            )
            .child(
                shown_on_hover("pinned")
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .flex()
                    .gap(px(4.))
                    .child(
                        clickable(div().id(("pin-jump", id as u64)), p.hover)
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(7.))
                            .bg(p.surface)
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.ink)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popover(cx);
                                this.jump_to(conv, id, window, cx);
                            }))
                            .child(tr!("Jump")),
                    )
                    .child(
                        clickable(div().id(("pin-off", id as u64)), p.hover)
                            .size(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(7.))
                            .bg(p.surface)
                            .tooltip(|window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tr!("Unpin")).build(window, cx)
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popover(cx);
                                this.act_on(Action::Pin, &unpin, window, cx);
                            }))
                            .child(icon("close", 14., p.muted)),
                    ),
            )
    }
}

impl Workspace {
    /// Adds your reaction, or takes it back if it is there.
    pub fn toggle_reaction(&mut self, message_id: i64, emoji: &str, cx: &mut Context<Self>) {
        let me = self.me.id;
        let mine = self
            .row_of(message_id)
            .is_some_and(|r| r.m.reactions.iter().any(|x| x.emoji == emoji && x.user_ids.contains(&me)));
        self.react(message_id, emoji, !mine, cx);
    }
}

fn pin_label(pinned: bool) -> String {
    if pinned { tr!("Unpin Message") } else { tr!("Pin Message") }
}

fn save_label(saved: bool) -> String {
    if saved { tr!("Remove from Saved") } else { tr!("Save Message") }
}

fn note(p: &Palette, text: String) -> AnyElement {
    div().px(px(8.)).py(px(16.)).text_size(px(13.5)).text_color(p.muted).child(text).into_any_element()
}
