//! The menu from your name in the sidebar's foot (memenu.js): your face,
//! name and presence; setting or clearing your status; away or active;
//! pausing notifications; and the way to your profile, the app's
//! preferences and, for an admin, the server's admin console.

use chrono::{Duration, Local, NaiveTime};
use flaq_core::models::UserReply;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, MouseButton, Stateful, Window, div, px};
use serde_json::{Value, json};

use crate::dialog::on_escape;
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::status_dialog::StatusDialog;
use crate::time;
use crate::ui::{avatar, clickable, icon, presence};
use crate::workspace::{OpenAppSettings, Workspace};

/// Minutes until 9:00 tomorrow, and that time as shown.
fn tomorrow_morning() -> (i64, String) {
    let nine = (Local::now().date_naive() + Duration::days(1)).and_time(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    let nine = nine.and_local_timezone(Local).single().unwrap_or_else(Local::now);
    (((nine - Local::now()).num_seconds() / 60).max(1), time::clock(&nine))
}

fn option(p: &Palette, id: &'static str, icon_name: &'static str, text: String) -> Stateful<Div> {
    clickable(div().id(id), p.hover)
        .flex()
        .items_center()
        .gap(px(11.))
        .px(px(10.))
        .py(px(8.))
        .rounded(px(9.))
        .text_size(px(14.5))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.muted)
        .child(icon(icon_name, 18., p.muted))
        .child(text)
}

fn separator(p: &Palette) -> Div {
    div().my(px(6.)).h(px(1.)).bg(p.line)
}

impl Workspace {
    pub fn toggle_me_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.me_menu = match self.me_menu {
            Some(_) => None,
            None => {
                self.menu_focus.focus(window, cx);
                Some(false)
            }
        };
        cx.notify();
    }

    fn close_me_menu(&mut self, cx: &mut Context<Self>) {
        self.me_menu = None;
        cx.notify();
    }

    /// A change to your own account: saved, then shown everywhere you appear.
    fn put_me(&mut self, path: &'static str, body: Value, cx: &mut Context<Self>) {
        self.me_menu = None;
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let reply = io(async move { client.put::<UserReply>(path, &body).await }).await;
            let _ = this.update(cx, |this, cx| {
                match reply {
                    Ok(reply) => this.take_me(reply.user),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_status(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.me_menu = None;
        let (client, status) = (self.client.clone(), self.me.status.clone());
        let view = cx.new(|cx| StatusDialog::new(client, &status, window, cx));
        self.show_account_view(view, window, cx);
    }

    fn head(&self, p: &Palette) -> Div {
        let away = self.me.away || !self.connected;
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(8.))
            .child(avatar(Some(&self.me), self.me.id, 40.).relative().child(presence(p, !away, p.surface, px(12.))))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(15.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(self.me.display_name.clone()),
                    )
                    .child(div().text_size(px(13.5)).text_color(p.muted).child(if away { "Away" } else { "Active" })),
            )
    }

    fn status_button(&self, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let s = &self.me.status;
        let face = if s.emoji.is_empty() {
            icon("emoji", 18., p.muted).into_any_element()
        } else {
            div().text_size(px(16.)).child(s.emoji.clone()).into_any_element()
        };
        let text = if s.text.is_empty() { "Set a status…".to_owned() } else { s.text.clone() };
        clickable(div().id("me-status"), p.hover)
            .flex()
            .items_center()
            .gap(px(10.))
            .mx(px(4.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(11.))
            .border_1()
            .border_color(p.line)
            .text_size(px(14.5))
            .text_color(if s.text.is_empty() { p.muted } else { p.ink })
            .on_click(cx.listener(|this, _, window, cx| this.open_status(window, cx)))
            .child(face)
            .child(div().flex_1().min_w_0().truncate().child(text))
    }

    fn pause_options(&self, p: &Palette, paused: bool, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let (morning, at) = tomorrow_morning();
        let mut choices: Vec<(&'static str, String, Option<i64>)> = vec![
            ("pause-30", "30 minutes".into(), Some(30)),
            ("pause-60", "1 hour".into(), Some(60)),
            ("pause-120", "2 hours".into(), Some(120)),
            ("pause-morning", format!("Until tomorrow, {at}"), Some(morning)),
        ];
        if paused {
            choices.insert(0, ("pause-resume", "Resume notifications".into(), None));
        }
        choices
            .into_iter()
            .map(|(id, text, minutes)| {
                clickable(div().id(id), p.hover)
                    .ml(px(29.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(9.))
                    .text_size(px(14.))
                    .text_color(p.muted)
                    .on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.put_me("/api/v1/me/dnd", json!({"minutes": minutes}), cx)
                        }),
                    )
                    .child(text)
            })
            .collect()
    }

    fn menu(&self, p: &Palette, pause_open: bool, cx: &mut Context<Self>) -> Div {
        let me = &self.me;
        let paused_until = me.dnd_until.as_deref().and_then(time::parse).filter(|t| *t > Local::now());
        let pause_label = match paused_until {
            Some(t) => format!("Paused until {}", time::clock(&t)),
            None => "Pause notifications".into(),
        };
        let away = me.away;
        let pause = option(p, "me-pause", if paused_until.is_some() { "bell-off" } else { "bell" }, pause_label)
            .child(div().ml_auto().child(icon("chevron-down", 16., p.muted)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.me_menu = Some(!pause_open);
                cx.notify();
            }));
        let admin = me.is_admin.then(|| {
            let url = crate::servers::admin_url(self.client.server());
            option(p, "me-admin", "admin", "Server admin".into()).on_click(cx.listener(move |this, _, _, cx| {
                this.close_me_menu(cx);
                cx.open_url(&url);
            }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(self.head(p))
            .child(self.status_button(p, cx))
            .when(!me.status.text.is_empty() || !me.status.emoji.is_empty(), |d| {
                d.child(option(p, "me-clear-status", "close", "Clear status".into()).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.put_me("/api/v1/me/status", json!({"emoji": "", "text": ""}), cx)
                    }),
                ))
            })
            .child(separator(p))
            .child(
                option(
                    p,
                    "me-away",
                    if away { "tick" } else { "moon" },
                    if away { "Set yourself active" } else { "Set yourself away" }.into(),
                )
                .on_click(
                    cx.listener(move |this, _, _, cx| this.put_me("/api/v1/me/away", json!({"away": !away}), cx)),
                ),
            )
            .child(pause)
            .when(pause_open, |d| d.children(self.pause_options(p, paused_until.is_some(), cx)))
            .child(separator(p))
            .child(option(p, "me-profile", "account", "Profile".into()).on_click(cx.listener(|this, _, window, cx| {
                this.close_me_menu(cx);
                this.open_settings(window, cx);
            })))
            .child(option(p, "me-preferences", "settings", "Preferences".into()).on_click(cx.listener(
                |this, _, _, cx| {
                    this.close_me_menu(cx);
                    cx.emit(OpenAppSettings);
                },
            )))
            .children(admin)
    }

    /// The menu over the workspace while open: a click anywhere else, or
    /// Escape, closes it.
    pub fn render_me_menu(&self, cx: &mut Context<Self>) -> Option<Div> {
        let pause_open = self.me_menu?;
        let p = palette(cx);
        let popover = div()
            .absolute()
            .left(px(14.))
            .bottom(px(78.))
            .w(px(260.))
            .p(px(8.))
            .rounded(px(16.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line_strong)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.menu(&p, pause_open, cx));
        let layer = div()
            .absolute()
            .inset_0()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_me_menu(cx)))
            .child(popover);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close_me_menu(cx));
        };
        Some(on_escape(layer, &self.menu_focus, close))
    }
}
