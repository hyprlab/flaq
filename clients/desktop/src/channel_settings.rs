//! A channel's settings, from its menu in the sidebar (Edit Channel): its
//! name, topic and description, and archiving it. Any member sets the topic
//! and description; renaming and archiving are for its owner or an admin
//! (docs/API.md#conversations). The socket's conversation.updated brings
//! the change everywhere, this window included.

use flaq_core::api::{Client, Method};
use flaq_core::models::Conversation;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Render, Window, div};
use serde_json::{Value, json};

use crate::dialog::{DialogEvent, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::settings_frame::{Pane, card, hint, nav_row, rail};
use crate::ui::{clickable, field, ghost, label, primary_button};
use crate::zoom::px;

/// The channel settings' sections.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChannelSection {
    Overview,
    Permissions,
}

pub struct ChannelSettings {
    pub(crate) client: Client,
    pub(crate) conv: Conversation,
    section: ChannelSection,
    /// Permissions (channel_perms.rs): the roles and people to name, you,
    /// the channel's overwrites as they stand, the one open, and whether you
    /// may change them.
    pub(crate) roles: Vec<flaq_core::models::Role>,
    pub(crate) people: Vec<flaq_core::models::User>,
    pub(crate) me: i64,
    pub(crate) overwrites: Vec<flaq_core::models::Overwrite>,
    pub(crate) perm_target: Option<crate::channel_perms::Target>,
    /// A category's permissions, edited here as a channel's are.
    pub(crate) category: Option<i64>,
    can_roles: bool,
    /// Its owner, or an admin: may rename and archive it.
    manage: bool,
    name: Entity<InputState>,
    topic: Entity<InputState>,
    purpose: Entity<InputState>,
    busy: bool,
    pub(crate) error: Option<String>,
    focus: FocusHandle,
    /// A voice channel's bitrate and user limit (channel_voice.rs).
    pub(crate) voice: Option<crate::channel_voice::VoiceSliders>,
}

impl EventEmitter<DialogEvent> for ChannelSettings {}

impl ChannelSettings {
    pub fn new(
        client: Client,
        conv: Conversation,
        (manage, can_roles): (bool, bool),
        names: crate::channel_perms::Names,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut input = |value: Option<&str>, placeholder: String| {
            let value = value.unwrap_or_default().to_owned();
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
        };
        let (name, topic, purpose) = (
            input(Some(&conv.name), String::new()),
            input(conv.topic.as_deref(), tr!("What's being talked about now")),
            input(conv.purpose.as_deref(), tr!("What this channel is for")),
        );
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let overwrites = conv.overwrites.clone();
        let voice = (conv.is_call_channel() && manage).then(|| crate::channel_voice::VoiceSliders::new(&conv, cx));
        let mut this = Self {
            client,
            conv,
            section: ChannelSection::Overview,
            roles: names.roles,
            people: names.people,
            me: names.me,
            overwrites,
            perm_target: None,
            category: None,
            can_roles,
            manage,
            name,
            topic,
            purpose,
            busy: false,
            error: None,
            focus,
            voice: None,
        };
        this.voice = voice;
        this
    }

    /// A category's settings: its permissions alone, for its channels.
    pub fn for_category(
        client: Client,
        category: &flaq_core::models::Category,
        names: crate::channel_perms::Names,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let conv = Conversation {
            name: category.name.clone(),
            overwrites: category.overwrites.clone(),
            ..Conversation::default()
        };
        let mut this = Self::new(client, conv, (false, true), names, window, cx);
        (this.category, this.section) = (Some(category.id), ChannelSection::Permissions);
        this
    }

    pub(crate) fn patch(&mut self, body: Value, then_close: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        (self.busy, self.error) = (true, None);
        cx.notify();
        let (client, id) = (self.client.clone(), self.conv.id);
        cx.spawn(async move |this, cx| {
            let path = format!("/api/v1/conversations/{id}");
            let done = io(async move { client.act(Method::PATCH, &path, Some(&body)).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match done {
                    Ok(()) if then_close => cx.emit(DialogEvent::Close),
                    Ok(()) => {}
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_owned();
        let mut body = json!({"topic": text(&self.topic), "purpose": text(&self.purpose)});
        let name = text(&self.name).trim_start_matches('#').to_owned();
        if self.manage && name != self.conv.name {
            body["name"] = json!(name);
        }
        self.patch(body, true, cx);
    }

    fn overview(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let saving = if self.busy { tr!("Saving…") } else { tr!("Save changes") };
        let name = if self.manage {
            field(p, tr!("Channel name"), &self.name)
        } else {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(label(p, tr!("Channel name")))
                .child(div().text_size(px(15.)).child(format!("#{}", self.conv.name)))
                .child(hint(p, tr!("Only its owner or an admin can rename it.")))
        };
        let archive = (self.manage && !self.conv.is_default).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .pt(px(14.))
                .border_t_1()
                .border_color(p.line)
                .child(label(p, tr!("Archive")))
                .child(hint(
                    p,
                    tr!(
                        "Archiving hides the channel from everyone's sidebar and stops new messages. Its history stays."
                    ),
                ))
                .child(
                    div().flex().child(
                        ghost(p, "channel-archive", tr!("Archive channel"))
                            .text_color(p.danger)
                            .on_click(cx.listener(|this, _, _, cx| this.patch(json!({"archived": true}), true, cx))),
                    ),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .max_w(px(480.))
            .child(name)
            .child(field(p, tr!("Topic"), &self.topic))
            .child(field(p, tr!("Description"), &self.purpose))
            .children(self.voice_settings(p, cx))
            .child(
                div().flex().child(
                    primary_button(p, "channel-save", saving, self.busy)
                        .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                ),
            )
            .children(archive)
    }
}

impl Render for ChannelSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut gpui_kit::App| {
            let _ = this.update(cx, |_, cx| cx.emit(DialogEvent::Close));
        };
        let section = self.section;
        let nav = |which: ChannelSection, text: &'static str, glyph: &'static str, cx: &mut Context<Self>| {
            clickable(nav_row(&p, text, glyph, section == which), p.hover).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.section = which;
                    cx.notify();
                },
            ))
        };
        let (head, kind) = match self.category {
            Some(_) => (self.conv.name.to_uppercase(), tr!("Category settings")),
            None => (format!("#{}", self.conv.name), tr!("Channel settings")),
        };
        let rail = rail(&p, head, Some(kind))
            .when(self.category.is_none(), |d| {
                d.child(nav(ChannelSection::Overview, tr_noop!("Overview"), "settings", cx))
            })
            .when(self.can_roles, |d| d.child(nav(ChannelSection::Permissions, tr_noop!("Permissions"), "lock", cx)));
        let (title, body) = match section {
            ChannelSection::Permissions => (tr!("Permissions"), self.permissions_pane(&p, cx)),
            ChannelSection::Overview => (tr!("Overview"), self.overview(&p, cx)),
        };
        let pane = Pane { title, error: self.error.clone(), body };
        card(&p, "channel-settings", rail, pane, &self.focus, close)
    }
}
