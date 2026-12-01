//! The server's scheduled events, as Discord's: an Events row at the top
//! of the sidebar with how many are coming, the list (each with when,
//! where, who is interested, and Interested to be told when it starts), and
//! Create Event. When one starts, the interested get a notification.

use chrono::{Local, NaiveDateTime, TimeZone};
use flaq_core::moderation::{self, ScheduledEvent};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, EventEmitter, FocusHandle, FontWeight, Stateful, Window, div};
use serde_json::json;

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::popover::Popover;
use crate::ui::{clickable, field, ghost, icon, menu_panel, primary_button};
use crate::workspace::Workspace;
use crate::zoom::px;

impl Workspace {
    pub fn load_events(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(list) = io(async move { moderation::events(&client).await }).await {
                let _ = this.update(cx, |this, cx| {
                    this.events = list;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// event.started, for someone interested: a notification.
    pub fn event_started(&self, title: &str) {
        let (title, body) = (tr!("Event starting"), title.to_owned());
        std::thread::spawn(move || {
            let _ = notify_rust::Notification::new().appname("Flaq").summary(&title).body(&body).show();
        });
    }

    /// The sidebar's Events row, when there are events or you may make one.
    pub fn events_row(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let may = self.can(None, "manage_server") || self.can(None, "create_invite");
        if self.events.is_empty() && !may {
            return None;
        }
        let count = self.events.len();
        Some(
            clickable(div().id("events-row"), p.hover)
                .flex()
                .items_center()
                .gap(px(11.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .on_click(cx.listener(|this, ev: &gpui_kit::ClickEvent, window, cx| {
                    this.show_popover(Popover::Events { at: ev.position() }, window, cx);
                }))
                .child(icon("calendar", 18., p.muted))
                .child(div().flex_1().child(if count == 0 {
                    tr!("Events")
                } else {
                    trn!("{n} Event", "{n} Events", count)
                })),
        )
    }

    fn event_card(&self, p: &Palette, e: &ScheduledEvent, cx: &mut Context<Self>) -> Div {
        let when = crate::time::parse(&e.starts_at)
            .map(|t| format!("{} · {}", crate::time::day(t.date_naive()), crate::time::clock(&t)))
            .unwrap_or_default();
        let place = match e.channel_id.and_then(|id| self.convs.get(&id)) {
            Some(c) => format!("#{}", c.name),
            None => e.location.clone(),
        };
        let (id, yes) = (e.id, !e.me_interested);
        let mine = e.created_by == Some(self.me.id) || self.can(None, "manage_server");
        let interest = ghost(
            p,
            ("event-interest", id as u64),
            if e.me_interested { tr!("Interested ✓") } else { tr!("Interested") },
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            let client = this.client.clone();
            this.run(async move { moderation::interested(&client, id, yes).await }, cx);
        }));
        let cancel = mine.then(|| {
            ghost(p, ("event-cancel", id as u64), tr!("Cancel Event")).on_click(cx.listener(move |this, _, _, cx| {
                let client = this.client.clone();
                this.run(async move { moderation::cancel_event(&client, id).await }, cx);
            }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.field)
            .child(div().text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD).text_color(p.accent).child(when))
            .child(div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(e.title.clone()))
            .when(!e.description.is_empty(), |d| {
                d.child(div().text_size(px(13.5)).text_color(p.muted).child(e.description.clone()))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(p.muted)
                    .when(!place.is_empty(), |d| d.child(icon("hash", 14., p.muted)).child(place))
                    .child(div().flex_1())
                    .child(trn!("{n} interested", "{n} interested", e.interested)),
            )
            .child(div().flex().gap(px(8.)).child(interest).children(cancel))
    }

    pub fn events_panel(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let may = self.can(None, "manage_server") || self.can(None, "create_invite");
        let create = may.then(|| {
            primary_button(p, "event-create", tr!("Create Event"), false).on_click(cx.listener(
                |this, _, window, cx| {
                    this.close_popover(cx);
                    this.open_new_event(window, cx);
                },
            ))
        });
        let cards: Vec<_> = self.events.clone().iter().map(|e| self.event_card(p, e, cx).into_any_element()).collect();
        menu_panel(p, 440.)
            .flex()
            .flex_col()
            .gap(px(10.))
            .max_h(px(560.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(6.))
                    .child(icon("calendar", 18., p.muted))
                    .child(div().flex_1().text_size(px(16.)).font_weight(FontWeight::BOLD).child(tr!("Events")))
                    .children(create),
            )
            .when(cards.is_empty(), |d| {
                d.child(div().p(px(10.)).text_color(p.muted).child(tr!("No events coming up.")))
            })
            .child(div().id("events").flex().flex_col().gap(px(8.)).overflow_y_scroll().children(cards))
    }

    fn open_new_event(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let channels = self.convs.values().filter(|c| c.is_channel()).map(|c| (c.name.clone(), c.id)).collect();
        let client = self.client.clone();
        let view = cx.new(|cx| NewEvent::new(client, channels, window, cx));
        self.show_dialog(view, window, cx);
    }
}

/// Create Event: a title, when (as "2026-12-05 19:30", in your time), how
/// long, where (#channel or a place), and what about.
pub struct NewEvent {
    client: flaq_core::api::Client,
    channels: Vec<(String, i64)>,
    title: Entity<InputState>,
    when: Entity<InputState>,
    hours: Entity<InputState>,
    place: Entity<InputState>,
    about: Entity<InputState>,
    error: Option<String>,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for NewEvent {}

impl NewEvent {
    fn new(
        client: flaq_core::api::Client,
        channels: Vec<(String, i64)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let soon = (Local::now() + chrono::Duration::hours(1)).format("%Y-%m-%d %H:00").to_string();
        let mut input = |value: String, hint: String| {
            cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value))
        };
        let title = input(String::new(), tr!("What's happening?"));
        let when = input(soon, "2026-12-05 19:30".into());
        let hours = input("1".into(), tr!("Hours"));
        let place = input(String::new(), tr!("#channel, or a place"));
        let about = input(String::new(), tr!("Tell people more"));
        title.update(cx, |t, cx| t.focus(window, cx));
        Self { client, channels, title, when, hours, place, about, error: None, focus: cx.focus_handle() }
    }

    fn create(&mut self, cx: &mut Context<Self>) {
        let text = |i: &Entity<InputState>| i.read(cx).value().trim().to_string();
        let Ok(at) = NaiveDateTime::parse_from_str(&text(&self.when), "%Y-%m-%d %H:%M") else {
            self.error = Some(tr!("Write when it starts as year-month-day hour:minute, such as 2026-12-05 19:30."));
            return cx.notify();
        };
        let Some(starts) = Local.from_local_datetime(&at).single() else { return };
        let hours: f64 = text(&self.hours).parse().unwrap_or(1.0);
        let ends = starts + chrono::Duration::minutes((hours.clamp(0.25, 72.0) * 60.0) as i64);
        let place = text(&self.place);
        let channel =
            place.strip_prefix('#').and_then(|n| self.channels.iter().find(|(name, _)| name == n)).map(|(_, id)| *id);
        let body = json!({
            "title": text(&self.title),
            "description": text(&self.about),
            "starts_at": starts.to_utc().to_rfc3339(),
            "ends_at": ends.to_utc().to_rfc3339(),
            "channel_id": channel,
            "location": if channel.is_some() { String::new() } else { place },
        });
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let made = io(async move { moderation::make_event(&client, &body).await }).await;
            let _ = this.update(cx, |this, cx| match made {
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

impl Render for NewEvent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let body = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(field(&p, tr!("Title"), &self.title))
            .child(
                div()
                    .flex()
                    .gap(px(10.))
                    .child(div().flex_1().child(field(&p, tr!("Starts"), &self.when)))
                    .child(div().w(px(100.)).child(field(&p, tr!("Hours"), &self.hours))),
            )
            .child(field(&p, tr!("Where"), &self.place))
            .child(field(&p, tr!("Description"), &self.about))
            .children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)))
            .child(
                div().flex().justify_end().child(
                    primary_button(&p, "event-make", tr!("Create Event"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.create(cx))),
                ),
            );
        frame(&p, tr!("Create Event"), &self.focus, closer(cx), body)
    }
}
