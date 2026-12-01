//! A member's side of the server's community settings (flaq_core's
//! `moderation::Community`): in place of the composer, why they can't post
//! yet (a timeout, the rules to accept, a verification wait) and slowmode's
//! count; the rules to read and accept; onboarding, once, with the welcome,
//! its channels, and questions whose answers give roles; and AutoMod's
//! keyword and link rules, checked here on what is sent and read.

use std::collections::HashSet;

use flaq_core::moderation::{self, Community};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, AppContext, Context, Div, EventEmitter, FocusHandle, FontWeight, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::ui::{chip, ghost, icon, primary_button};
use crate::workspace::Workspace;
use crate::zoom::px;

impl Workspace {
    /// Why you can't post in `conv_id` yet, if you can't, with what to do
    /// (true: in place of the composer), or slowmode's line over it (false).
    pub fn post_gate(&self, conv_id: i64, p: &Palette, cx: &mut Context<Self>) -> Option<(bool, AnyElement)> {
        let c = self.convs.get(&conv_id).filter(|c| c.is_channel())?;
        let exempt = self.can(None, "manage_server");
        let (glyph, text, action) = if let Some(t) = self.me.timeout_until.as_deref().and_then(crate::time::parse) {
            (
                "clock",
                tr!("You're timed out until {time}. You can read but not post.", time = crate::time::clock(&t)),
                None,
            )
        } else if !exempt
            && self.community.screening
            && !self.community.rules.is_empty()
            && self.me.rules_accepted != Some(true)
        {
            let read = ghost(p, "read-rules", tr!("Read the rules"))
                .on_click(cx.listener(|this, _, window, cx| this.open_rules(window, cx)));
            ("shield", tr!("Accept this server's rules to post."), Some(read))
        } else {
            let slow = (c.slowmode > 0 && !self.can(Some(c), "manage_messages")).then_some(c.slowmode)?;
            let left = self.slow_left(conv_id);
            let text = if left > 0 {
                trn!(
                    "Slowmode is on: you can post again in {n} second.",
                    "Slowmode is on: you can post again in {n} seconds.",
                    left
                )
            } else {
                trn!(
                    "Slowmode is on: one message every {n} second.",
                    "Slowmode is on: one message every {n} seconds.",
                    slow
                )
            };
            let line = div().px(px(4.)).pb(px(4.)).text_size(px(12.5)).text_color(p.muted).child(text);
            return Some((false, line.into_any_element()));
        };
        Some((
            true,
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(16.))
                .py(px(14.))
                .rounded(px(14.))
                .bg(p.surface)
                .border_1()
                .border_color(p.line)
                .text_size(px(14.))
                .text_color(p.muted)
                .child(icon(glyph, 18., p.muted))
                .child(div().flex_1().child(text))
                .children(action)
                .into_any_element(),
        ))
    }

    /// Seconds before slowmode lets you post in `conv_id` again.
    fn slow_left(&self, conv_id: i64) -> i64 {
        let Some(c) = self.convs.get(&conv_id) else { return 0 };
        self.sent_at.get(&conv_id).map_or(0, |at| (c.slowmode - at.elapsed().as_secs() as i64).max(0))
    }

    /// Notes a send, and counts slowmode down on screen.
    pub fn note_sent(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        if self.convs.get(&conv_id).is_none_or(|c| c.slowmode == 0) {
            return;
        }
        self.sent_at.insert(conv_id, std::time::Instant::now());
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let Ok(left) = this.update(cx, |this, cx| {
                    cx.notify();
                    this.slow_left(conv_id)
                }) else {
                    return;
                };
                if left == 0 {
                    return;
                }
            }
        })
        .detach();
    }

    /// AutoMod's keyword or link rule a message from `user_id` breaks.
    pub fn automod_breaks(&self, user_id: i64, text: &str) -> Option<String> {
        let roles = self.user(user_id).map(|u| u.role_ids.clone()).unwrap_or_default();
        if self.users.get(&user_id).is_some_and(|u| u.is_admin) {
            return None;
        }
        moderation::breaks(&self.automod, text, &roles).map(|r| r.name.clone())
    }

    pub fn open_rules(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| Rules::new(self.client.clone(), self.community.clone(), cx));
        self.show_dialog(view, window, cx);
    }

    /// Onboarding, once, for someone who hasn't answered it.
    pub fn maybe_onboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let c = &self.community;
        let has = !c.onboarding.is_empty() || !c.welcome.description.is_empty();
        if !has || self.me.onboarded == Some(true) || self.onboarding_shown || self.overlay.is_some() {
            return;
        }
        self.onboarding_shown = true;
        let channels =
            c.welcome.channel_ids.iter().filter_map(|id| self.convs.get(id)).map(|c| (c.id, c.name.clone())).collect();
        let (client, community, server) = (self.client.clone(), c.clone(), self.server.name.clone());
        let view = cx.new(|cx| Onboarding::new(client, community, server, channels, cx));
        let opened = cx.subscribe_in(&view, window, |this, _, ev: &Go, window, cx| {
            this.close_overlay(window, cx);
            this.open(ev.0, window, cx);
        });
        opened.detach();
        self.show_dialog(view, window, cx);
    }
}

/// The rules, to read and accept.
pub struct Rules {
    client: flaq_core::api::Client,
    community: Community,
    error: Option<String>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for Rules {}

impl Rules {
    fn new(client: flaq_core::api::Client, community: Community, cx: &mut Context<Self>) -> Self {
        Self { client, community, error: None, focus: cx.focus_handle() }
    }

    fn accept(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move { moderation::accept_rules(&client).await }).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => cx.emit(DialogEvent::Close),
                Err(err) => {
                    this.error = Some(err.message);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Rules {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let rules = self.community.rules.iter().enumerate().map(|(n, rule)| {
            div()
                .flex()
                .gap(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(p.line)
                .child(div().w(px(22.)).font_weight(FontWeight::BOLD).text_color(p.muted).child(format!("{}.", n + 1)))
                .child(div().flex_1().text_size(px(14.5)).child(rule.clone()))
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().flex().flex_col().children(rules))
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "rules-accept", tr!("I've read and agree to the rules"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.accept(cx))),
                ),
            );
        frame(&p, tr!("Server rules"), &self.focus, closer(cx), body)
    }
}

/// A channel chosen from the welcome, to open.
pub struct Go(pub i64);

/// Onboarding: the welcome, its channels, and questions giving roles.
pub struct Onboarding {
    client: flaq_core::api::Client,
    community: Community,
    server: String,
    channels: Vec<(i64, String)>,
    chosen: HashSet<String>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for Onboarding {}
impl EventEmitter<Go> for Onboarding {}

impl Onboarding {
    fn new(
        client: flaq_core::api::Client,
        community: Community,
        server: String,
        channels: Vec<(i64, String)>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self { client, community, server, channels, chosen: HashSet::new(), focus: cx.focus_handle() }
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        let (client, chosen): (_, Vec<String>) = (self.client.clone(), self.chosen.iter().cloned().collect());
        cx.background_spawn(io(async move {
            let _ = moderation::onboard(&client, &chosen).await;
        }))
        .detach();
        cx.emit(DialogEvent::Close);
    }

    fn question(&self, p: &Palette, q: &moderation::Question, cx: &mut Context<Self>) -> Div {
        let options = q.options.iter().map(|o| {
            let key = format!("{}.{}", q.id, o.id);
            let on = self.chosen.contains(&key);
            chip(p, gpui_kit::SharedString::from(format!("ob-{key}")), on, o.label.clone()).on_click(cx.listener(
                move |this, _, _, cx| {
                    if !this.chosen.remove(&key) {
                        this.chosen.insert(key.clone());
                    }
                    cx.notify();
                },
            ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(q.title.clone()))
            .child(div().flex().flex_wrap().gap(px(6.)).children(options))
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let welcome = self.community.welcome.description.clone();
        let channels: Vec<_> = self
            .channels
            .iter()
            .map(|(id, name)| {
                let id = *id;
                ghost(&p, ("ob-channel", id as u64), format!("#{name}"))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(Go(id))))
            })
            .collect();
        let questions: Vec<_> = self.community.onboarding.clone().iter().map(|q| self.question(&p, q, cx)).collect();
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .when(!welcome.is_empty(), |d| d.child(div().text_size(px(14.5)).text_color(p.muted).child(welcome)))
            .when(!self.channels.is_empty(), |d| d.child(div().flex().flex_wrap().gap(px(6.)).children(channels)))
            .children(questions)
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "ob-finish", tr!("Finish"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.finish(cx))),
                ),
            );
        frame(&p, tr!("Welcome to {server}", server = self.server), &self.focus, closer(cx), body)
    }
}

impl Workspace {
    /// community.changed and automod.changed: both fetched again.
    pub fn reload_community(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let community: Community = client.get("/api/v1/community").await?;
                let rules = moderation::rules(&client).await?;
                Ok::<_, flaq_core::api::ApiError>((community, rules))
            })
            .await;
            if let Ok((community, rules)) = got {
                let _ = this.update(cx, |this, cx| {
                    (this.community, this.automod) = (community, rules);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}
