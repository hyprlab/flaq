//! Changing a message: editing your own, sealed again under the current
//! epoch, and deleting, which can't be undone and so asks first.

use std::collections::HashMap;
use std::sync::Arc;

use flaq_core::api::Client;
use flaq_core::conversation::{self, Outgoing};
use flaq_core::embeds::Embed;
use flaq_core::keyring::Keyring;
use flaq_core::models::{FileEntry, Message};
use flaq_core::outgoing::Names;
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{App, AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Window, div};

use crate::autocomplete::{RoleMention, apply_roles};
use crate::dialog::{DialogEvent, Form, FormState, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::ui::{ghost, primary_button};
use crate::zoom::px;

/// Who `@handle` and `#channel` name, both ways.
pub struct NameMaps {
    pub handles: HashMap<String, i64>,
    pub channels: HashMap<String, i64>,
    /// The roles `@Role` names.
    pub roles: Vec<RoleMention>,
}

/// What a message holds beside its text, kept through an edit: its files,
/// the rules its text follows, its link previews, and whether links new to
/// it get previews (embeds_ui.rs).
#[derive(Clone)]
pub struct Said {
    pub files: Vec<FileEntry>,
    pub fmt: u8,
    pub embeds: Vec<Embed>,
    pub previews: bool,
}

pub struct EditMessage {
    client: Client,
    keyring: Arc<Keyring>,
    message: Message,
    said: Said,
    names: NameMaps,
    input: Entity<TextareaState>,
    form: FormState,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for EditMessage {}

impl Form for EditMessage {
    fn form(&mut self) -> &mut FormState {
        &mut self.form
    }
}

fn buttons(cancel: Div, action: impl IntoElement) -> Div {
    div().flex().justify_end().gap(px(8.)).child(cancel).child(action)
}

fn error(p: &Palette, form: &FormState) -> Option<Div> {
    form.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e))
}

impl EditMessage {
    pub fn new(
        (client, keyring): (Client, Arc<Keyring>),
        (message, said): (Message, Said),
        typed: String,
        names: NameMaps,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(3, 14).default_value(typed));
        input.update(cx, |i, cx| i.focus(window, cx));
        let focus = cx.focus_handle();
        Self { client, keyring, message, said, names, input, form: FormState::default(), focus }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().trim().to_owned();
        if self.form.busy {
            return;
        }
        if typed.is_empty() && self.said.files.is_empty() {
            self.form.error = Some(tr!("A message needs some text. To remove it, delete it instead."));
            return cx.notify();
        }
        (self.form.busy, self.form.error) = (true, None);
        cx.notify();
        let (client, keyring, m, said) =
            (self.client.clone(), self.keyring.clone(), self.message.clone(), self.said.clone());
        let (handles, channels) = (self.names.handles.clone(), self.names.channels.clone());
        let roles = self.names.roles.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                let names = Names { handles: &handles, channels: &channels };
                let embeds = flaq_core::embeds::remake(&client, &typed, &said.embeds, said.previews).await;
                let mut out =
                    Outgoing { text: typed, files: said.files, embeds, fmt: Some(said.fmt), ..Outgoing::default() };
                apply_roles(&mut out, &roles);
                conversation::edit(&client, &keyring, &m, &out, &names).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.form.busy = false;
                match done {
                    Ok(()) => cx.emit(DialogEvent::Close),
                    Err(err) => this.form.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for EditMessage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let close = closer(cx);
        let cancel =
            ghost(&p, "edit-cancel", tr!("Cancel")).on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Close)));
        let save =
            primary_button(&p, "edit-save", if self.form.busy { tr!("Saving…") } else { tr!("Save") }, self.form.busy)
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(
                div()
                    .px(px(12.))
                    .py(px(10.))
                    .rounded(px(10.))
                    .bg(p.field)
                    .text_size(px(15.))
                    .child(Textarea::new(&self.input).appearance(false)),
            )
            .children(error(&p, &self.form))
            .child(buttons(div().child(cancel), save));
        frame(&p, tr!("Edit message"), &self.focus, close, body)
    }
}

pub struct DeleteMessage {
    client: Client,
    message_id: i64,
    form: FormState,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for DeleteMessage {}

impl DeleteMessage {
    pub fn new(client: Client, message_id: i64, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self { client, message_id, form: FormState::default(), focus }
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.form.busy {
            return;
        }
        (self.form.busy, self.form.error) = (true, None);
        cx.notify();
        let (client, id) = (self.client.clone(), self.message_id);
        cx.spawn(async move |this, cx| {
            let done = io(async move { conversation::delete(&client, id).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.form.busy = false;
                match done {
                    Ok(()) => cx.emit(DialogEvent::Close),
                    Err(err) => this.form.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for DeleteMessage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let this = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |_, cx| cx.emit(DialogEvent::Close));
        };
        let cancel =
            ghost(&p, "delete-cancel", tr!("Cancel")).on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Close)));
        let label = if self.form.busy { tr!("Deleting…") } else { tr!("Delete") };
        let delete = primary_button(&p, "delete-confirm", label, self.form.busy)
            .bg(p.danger)
            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(div().text_size(px(15.)).child(tr!("Delete this message for everyone? This cannot be undone.")))
            .children(error(&p, &self.form))
            .child(buttons(div().child(cancel), delete));
        frame(&p, tr!("Delete message"), &self.focus, close, body)
    }
}
