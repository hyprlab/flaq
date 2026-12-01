//! Acting on someone, as Discord's member menu has it, from a right click on
//! them in the member list or on their name in a message: their profile, a
//! message, Timeout (for 60 seconds to a week), Kick and Ban for those with
//! the permission; Kick and Ban ask for a reason, and Ban how much of what
//! they said to delete (flaq_core::moderation). The server checks each
//! person may, and that their highest role is above the other's.

use flaq_core::moderation;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Pixels, Point, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::popover::Popover;
use crate::ui::{chip, field, menu_item, menu_panel, menu_separator, primary_button};
use crate::workspace::Workspace;
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Kick,
    Ban,
}

const TIMEOUTS: [(i64, &str); 6] = [
    (1, tr_noop!("60 Seconds")),
    (5, tr_noop!("5 Minutes")),
    (10, tr_noop!("10 Minutes")),
    (60, tr_noop!("1 Hour")),
    (1440, tr_noop!("1 Day")),
    (10080, tr_noop!("1 Week")),
];

impl Workspace {
    pub fn open_member_menu(&mut self, user_id: i64, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.show_popover(Popover::Member { user_id, at, timeouts: false }, window, cx);
    }

    pub fn member_menu(
        &self,
        user_id: i64,
        at: Point<Pixels>,
        timeouts: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let me = user_id == self.me.id;
        let item =
            |id: &'static str, glyph: &'static str, text: String, danger: bool| menu_item(p, id, glyph, text, danger);
        let profile =
            item("mm-profile", "account", tr!("Profile"), false).on_click(cx.listener(move |this, _, window, cx| {
                this.close_popover(cx);
                this.open_profile(user_id, at, false, window, cx);
            }));
        let message = (!me).then(|| {
            item("mm-message", "message", tr!("Message"), false).on_click(cx.listener(move |this, _, window, cx| {
                this.close_popover(cx);
                this.message_person(user_id, window, cx);
            }))
        });
        let nick_ok = if me { self.can(None, "change_nickname") } else { self.can(None, "manage_nicknames") };
        let nickname = nick_ok.then(|| {
            let now = self.user(user_id).map(|u| u.nickname.clone()).unwrap_or_default();
            item("mm-nickname", "edit", tr!("Change Nickname"), false).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_popover(cx);
                    this.ask_name(crate::category_menu::Naming::Nickname(user_id, now.clone()), window, cx);
                },
            ))
        });
        let timed_out = self.user(user_id).and_then(|u| u.timeout_until.clone()).is_some();
        let may = |name: &str| !me && self.can(None, name);
        let timeout = may("moderate_members").then(|| {
            if timed_out {
                item("mm-untimeout", "clock", tr!("Remove Timeout"), false).on_click(cx.listener(
                    move |this, _, _, cx| {
                        this.close_popover(cx);
                        this.time_out(user_id, None, cx);
                    },
                ))
            } else {
                item("mm-timeout", "clock", tr!("Timeout"), true).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(Popover::Member { timeouts, .. }) = this.popover.as_mut() {
                        *timeouts = !*timeouts;
                    }
                    cx.notify();
                }))
            }
        });
        let spans: Vec<_> = if timeouts {
            TIMEOUTS
                .into_iter()
                .map(|(minutes, text)| {
                    item("mm-for", "clock", tr_dyn!(text), false).ml(px(20.)).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.close_popover(cx);
                            this.time_out(user_id, Some(minutes), cx);
                        },
                    ))
                })
                .collect()
        } else {
            Vec::new()
        };
        let act = |key: &'static str, text: String, act: Act, cx: &mut Context<Self>| {
            item(key, if act == Act::Ban { "block" } else { "sign-out" }, text, true).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_popover(cx);
                    this.ask_moderation(user_id, act, window, cx);
                },
            ))
        };
        let name = self.user(user_id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let kick = may("kick_members").then(|| act("mm-kick", tr!("Kick {name}", name = name), Act::Kick, cx));
        let ban = may("ban_members").then(|| act("mm-ban", tr!("Ban {name}", name = name), Act::Ban, cx));
        let moderating = timeout.is_some() || kick.is_some() || ban.is_some();
        menu_panel(p, 240.)
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(profile)
            .children(message)
            .children(nickname)
            .when(moderating, |d| d.child(menu_separator(p)))
            .children(timeout)
            .children(spans)
            .children(kick)
            .children(ban)
            .when(crate::prefs::developer(), |d| {
                d.child(crate::popover::copy_id(p, "mm-id", tr!("Copy User ID"), user_id, cx))
            })
    }

    fn time_out(&mut self, user_id: i64, minutes: Option<i64>, cx: &mut Context<Self>) {
        let client = self.client.clone();
        self.run(async move { moderation::timeout(&client, user_id, minutes, "").await }, cx);
    }

    fn ask_moderation(&mut self, user_id: i64, act: Act, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.user(user_id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let client = self.client.clone();
        let view = cx.new(|cx| ModDialog::new(client, user_id, name, act, window, cx));
        self.show_dialog(view, window, cx);
    }
}

/// Kick or ban: the reason, and for a ban how much to delete.
pub struct ModDialog {
    client: flaq_core::api::Client,
    user_id: i64,
    name: String,
    act: Act,
    reason: Entity<InputState>,
    delete_hours: i64,
    busy: bool,
    error: Option<String>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for ModDialog {}

impl ModDialog {
    fn new(
        client: flaq_core::api::Client,
        user_id: i64,
        name: String,
        act: Act,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let reason = cx.new(|cx| InputState::new(window, cx).placeholder(tr!("Seen in the audit log")));
        reason.update(cx, |r, cx| r.focus(window, cx));
        Self { client, user_id, name, act, reason, delete_hours: 0, busy: false, error: None, focus: cx.focus_handle() }
    }

    fn go(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let (client, id, act, hours) = (self.client.clone(), self.user_id, self.act, self.delete_hours);
        let reason = self.reason.read(cx).value().trim().to_string();
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                match act {
                    Act::Kick => moderation::kick(&client, id, &reason).await,
                    Act::Ban => moderation::ban(&client, id, &reason, hours).await,
                }
            })
            .await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => cx.emit(DialogEvent::Close),
                Err(err) => {
                    (this.busy, this.error) = (false, Some(err.message));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for ModDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let (title, note, button) = match self.act {
            Act::Kick => (
                tr!("Kick {name}", name = self.name),
                tr!("They're signed out and can come back with a new invite."),
                tr!("Kick"),
            ),
            Act::Ban => (
                tr!("Ban {name}", name = self.name),
                tr!("They're signed out, and invites won't let them back until they're unbanned."),
                tr!("Ban"),
            ),
        };
        let hours = [
            (0, tr!("Don't delete any")),
            (1, tr!("Previous hour")),
            (24, tr!("Previous 24 hours")),
            (168, tr!("Previous 7 days")),
        ];
        let history = (self.act == Act::Ban).then(|| {
            div().flex().flex_col().gap(px(6.)).child(crate::ui::label(&p, tr!("Delete message history"))).child(
                div().flex().flex_wrap().gap(px(6.)).children(hours.into_iter().map(|(h, text)| {
                    chip(&p, ("ban-hours", h as u64), self.delete_hours == h, text).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.delete_hours = h;
                            cx.notify();
                        },
                    ))
                })),
            )
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(div().text_size(px(14.)).text_color(p.muted).child(note))
            .child(field(&p, tr!("Reason"), &self.reason))
            .children(history)
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "mod-go", button, self.busy)
                        .bg(p.danger)
                        .on_click(cx.listener(|this, _, _, cx| this.go(cx))),
                ),
            );
        frame(&p, title, &self.focus, closer(cx), body)
    }
}
