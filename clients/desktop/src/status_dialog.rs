//! Set a status: an emoji, a few
//! words, a suggestion to start from, and when it clears. Opened from the
//! menu under your name (me_menu.rs). The emoji is typed or pasted: GNOME's
//! emoji chooser (Ctrl+.) works in the box.

use chrono::{Datelike, Duration, Local, NaiveTime};
use flaq_core::api::Client;
use flaq_core::models::{Status, UserReply};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Subscription, Window, div, px,
};
use serde_json::json;

use crate::dialog::{frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::settings::SettingsEvent;
use crate::time;
use crate::ui::{clickable, ghost, label, primary_button};

/// The emoji, the status (marked with tr_noop!), when it clears, and that said (marked).
const PRESETS: [(&str, &str, &str, &str); 5] = [
    ("🍽️", tr_noop!("Having a meal"), "60", tr_noop!("1 hour")),
    ("🚗", tr_noop!("On the road"), "30", tr_noop!("30 minutes")),
    ("🎮", tr_noop!("Gaming"), "240", tr_noop!("4 hours")),
    ("🤒", tr_noop!("Under the weather"), "today", tr_noop!("Today")),
    ("🌴", tr_noop!("On vacation"), "never", tr_noop!("Do not clear")),
];

/// When a status clears, and that said (marked with tr_noop!).
const CLEARS: [(&str, &str); 6] = [
    ("never", tr_noop!("Do not clear")),
    ("30", tr_noop!("30 minutes")),
    ("60", tr_noop!("1 hour")),
    ("240", tr_noop!("4 hours")),
    ("today", tr_noop!("Today")),
    ("week", tr_noop!("This week")),
];

/// Minutes from now until the end of today, or of this week (Sunday).
fn until_end_of(days_ahead: i64) -> i64 {
    let end =
        (Local::now().date_naive() + Duration::days(days_ahead)).and_time(NaiveTime::from_hms_opt(23, 59, 0).unwrap());
    let end = end.and_local_timezone(Local).single().unwrap_or_else(Local::now);
    ((end - Local::now()).num_seconds() / 60).max(1)
}

pub struct StatusDialog {
    client: Client,
    emoji: Entity<InputState>,
    text: Entity<InputState>,
    clear: &'static str,
    /// What's left of an expiring status, kept unless another time is chosen.
    keep: Option<(i64, String)>,
    busy: bool,
    error: Option<String>,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for StatusDialog {}

impl StatusDialog {
    pub fn new(client: Client, status: &Status, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (emoji_now, text_now) = (status.emoji.clone(), status.text.clone());
        let emoji = cx.new(|cx| InputState::new(window, cx).placeholder("🙂").default_value(emoji_now));
        let text =
            cx.new(|cx| InputState::new(window, cx).placeholder(tr!("What's your status?")).default_value(text_now));
        let subs = [&emoji, &text]
            .map(|input| {
                cx.subscribe(input, |this: &mut Self, _, ev: &InputEvent, cx| {
                    if let InputEvent::PressEnter { .. } = ev {
                        this.save(cx);
                    }
                })
            })
            .into();
        text.update(cx, |t, cx| t.focus(window, cx));
        let keep = status
            .expires_at
            .as_deref()
            .and_then(time::parse)
            .filter(|_| !status.text.is_empty())
            .map(|t| (((t - Local::now()).num_seconds() / 60).max(1), tr!("Until {time}", time = time::clock(&t))));
        let clear = if keep.is_some() { "keep" } else { "never" };
        let focus = cx.focus_handle();
        Self { client, emoji, text, clear, keep, busy: false, error: None, focus, _subs: subs }
    }

    fn minutes(&self) -> Option<i64> {
        match self.clear {
            "never" => None,
            "keep" => self.keep.as_ref().map(|k| k.0),
            "today" => Some(until_end_of(0)),
            "week" => Some(until_end_of(i64::from((7 - Local::now().weekday().num_days_from_sunday()) % 7))),
            n => n.parse().ok(),
        }
    }

    fn preset(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (emoji, text, clear, _) = PRESETS[ix];
        self.emoji.update(cx, |e, cx| e.set_value(emoji, window, cx));
        self.text.update(cx, |t, cx| t.set_value(tr_dyn!(text), window, cx));
        self.clear = clear;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let body = json!({"emoji": value(&self.emoji), "text": value(&self.text), "minutes": self.minutes()});
        (self.busy, self.error) = (true, None);
        cx.notify();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let reply = io(async move { client.put::<UserReply>("/api/v1/me/status", &body).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match reply {
                    Ok(reply) => {
                        cx.emit(SettingsEvent::Saved(Box::new(reply.user)));
                        cx.emit(SettingsEvent::Close); // done, unlike settings, which stay open
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        cx.emit(SettingsEvent::Close);
    }

    fn presets(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let rows = PRESETS.iter().enumerate().map(|(ix, (emoji, text, _, when))| {
            clickable(div().id(("preset", ix as u64)), p.hover)
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(10.))
                .text_size(px(14.))
                .on_click(cx.listener(move |this, _, window, cx| this.preset(ix, window, cx)))
                .child(div().w(px(22.)).child(crate::emoji::glyph(*emoji, 16.)))
                .child(div().flex_1().child(tr_dyn!(text)))
                .child(div().text_size(px(13.)).text_color(p.muted).child(tr_dyn!(when)))
        });
        div().flex().flex_col().gap(px(2.)).child(div().pb(px(4.)).child(label(p, tr!("For example")))).children(rows)
    }

    fn clears(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let keep = self.keep.as_ref().map(|(_, text)| ("keep", text.clone()));
        let choices = keep.into_iter().chain(CLEARS.iter().map(|(v, t)| (*v, tr_dyn!(t)))).map(|(value, text)| {
            let chosen = self.clear == value;
            clickable(div().id(value), p.hover)
                .px(px(12.))
                .py(px(6.))
                .rounded(px(9.))
                .border_1()
                .border_color(if chosen { p.accent } else { p.line })
                .when(chosen, |d| d.bg(p.selected))
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if chosen { p.ink } else { p.muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.clear = value;
                    cx.notify();
                }))
                .child(text)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(label(p, tr!("Clear after")))
            .child(div().flex().flex_wrap().gap(px(6.)).children(choices))
    }

    fn body(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let field =
            |input: &Entity<InputState>| Input::new(input).h(px(45.)).bg(p.field).rounded(px(10.)).text_size(px(15.));
        let saving = if self.busy { tr!("Saving…") } else { tr!("Save") };
        div()
            .flex()
            .flex_col()
            .gap(px(18.))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(div().w(px(64.)).flex_none().child(field(&self.emoji).font_family(crate::emoji::FAMILY)))
                    .child(div().flex_1().child(field(&self.text))),
            )
            .child(self.presets(p, cx))
            .child(self.clears(p, cx))
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        ghost(p, "status-cancel", tr!("Cancel")).on_click(cx.listener(|this, _, _, cx| this.close(cx))),
                    )
                    .child(
                        primary_button(p, "status-save", saving, self.busy)
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}

impl Render for StatusDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let body = self.body(&p, cx);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.close(cx));
        };
        frame(&p, tr!("Set a status"), &self.focus, close, body)
    }
}
