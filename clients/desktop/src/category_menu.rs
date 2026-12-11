//! A category's menu, from a right click on its header (admins): a channel
//! in it, a new category, renaming it, and removing it, which leaves its
//! channels outside any category. On the "Channels" header (id 0) only the
//! first two. Names are asked for in a small dialog (NameDialog).

use flaq_core::layout;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{AppContext, Context, Div, Entity, EventEmitter, FocusHandle, Subscription, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::palette::{Palette, palette};
use crate::ui::{field, menu_item, menu_panel, menu_separator, primary_button};
use crate::workspace::Workspace;
use crate::zoom::px;

pub fn menu(ws: &Workspace, id: i64, p: &Palette, cx: &mut Context<Workspace>) -> Option<Div> {
    let named = ws.category(id).map(|c| c.name.clone());
    let item =
        |key: &'static str, glyph: &'static str, text: String, danger: bool| menu_item(p, key, glyph, text, danger);
    let create =
        item("cat-channel", "plus", tr!("Create Channel"), false).on_click(cx.listener(move |this, _, window, cx| {
            this.close_popover(cx);
            this.open_new_channel_in((id != 0).then_some(id), window, cx);
        }));
    let add = item("cat-new", "list", tr!("Create Category"), false).on_click(cx.listener(|this, _, window, cx| {
        this.close_popover(cx);
        this.ask_name(Naming::NewCategory, window, cx);
    }));
    let own = named.map(|name| {
        let rename = item("cat-rename", "edit", tr!("Rename Category"), false).on_click(cx.listener(
            move |this, _, window, cx| {
                this.close_popover(cx);
                this.ask_name(Naming::Category(id, name.clone()), window, cx);
            },
        ));
        let perms = ws.can(None, "manage_roles").then(|| {
            item("cat-perms", "lock", tr!("Category Permissions"), false).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_popover(cx);
                    this.open_category_settings(id, window, cx);
                },
            ))
        });
        let remove =
            item("cat-delete", "delete", tr!("Delete Category"), true).on_click(cx.listener(move |this, _, _, cx| {
                this.close_popover(cx);
                let client = this.client.clone();
                this.run(async move { layout::remove_category(&client, id).await }, cx);
            }));
        div().flex().flex_col().gap(px(2.)).child(menu_separator(p)).child(rename).children(perms).child(remove)
    });
    let channels = ws.channels_in(id);
    let unread = channels.iter().any(|c| ws.convs.get(c).is_some_and(|c| c.unread > 0));
    let read = unread.then(|| {
        let ids = channels.clone();
        item("cat-read", "done", tr!("Mark As Read"), false).on_click(cx.listener(move |this, _, _, cx| {
            this.close_popover(cx);
            this.mark_many_read(ids.clone(), cx);
        }))
    });
    let open = matches!(ws.popover_shown(), Some(crate::popover::Popover::Category { more: true, .. }));
    let mute = (!channels.is_empty()).then(|| {
        item("cat-mute", "bell-off", tr!("Mute Category"), false)
            .child(div().ml_auto().child(crate::ui::icon("chevron-down", 15., p.muted)))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(crate::popover::Popover::Category { more, .. }) = this.popover.as_mut() {
                    *more = !*more;
                }
                cx.notify();
            }))
    });
    let mute_for = if open { ws.mute_choices(p, channels, cx) } else { Vec::new() };
    Some(
        menu_panel(p, 240.)
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(read)
            .children(mute)
            .children(mute_for)
            .child(menu_separator(p))
            .child(create)
            .child(add)
            .children(own),
    )
}

/// What a name is asked for.
#[derive(Clone)]
pub enum Naming {
    NewCategory,
    /// A category's new name: its id, and the name it has.
    Category(i64, String),
    /// A thread's name: the message it starts from, and the name it has.
    Thread(Box<flaq_core::models::Message>, String),
    /// An upload's description (alt text): its composer, which of its
    /// uploads, and the one it has. It may be left empty.
    Attachment(gpui_kit::WeakEntity<crate::composer::Composer>, u64, String),
    /// Someone's nickname here: who, and the one they have. It may be empty.
    Nickname(i64, String),
}

pub struct Named(pub String);

/// One name, asked for: a field and a button.
pub struct NameDialog {
    naming: Naming,
    input: Entity<InputState>,
    focus: FocusHandle,
    _sub: Subscription,
}

impl EventEmitter<DialogEvent> for NameDialog {}
impl EventEmitter<Named> for NameDialog {}

impl NameDialog {
    pub fn new(naming: Naming, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let now = match &naming {
            Naming::Category(_, name)
            | Naming::Thread(_, name)
            | Naming::Attachment(_, _, name)
            | Naming::Nickname(_, name) => name.clone(),
            Naming::NewCategory => String::new(),
        };
        let input = cx.new(|cx| InputState::new(window, cx).default_value(now));
        let sub = cx.subscribe(&input, |this, _, ev: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.done(cx);
            }
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        Self { naming, input, focus: cx.focus_handle(), _sub: sub }
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        let name = self.input.read(cx).value().trim().to_owned();
        if !name.is_empty() || matches!(self.naming, Naming::Attachment(..) | Naming::Nickname(..)) {
            cx.emit(Named(name));
        }
    }
}

impl Render for NameDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let (title, button, what) = match &self.naming {
            Naming::NewCategory => (tr!("Create Category"), tr!("Create"), tr!("Category name")),
            Naming::Category(..) => (tr!("Rename Category"), tr!("Save"), tr!("Category name")),
            Naming::Thread(_, now) if now.is_empty() => (tr!("Create Thread"), tr!("Create"), tr!("Thread name")),
            Naming::Thread(..) => (tr!("Rename Thread"), tr!("Save"), tr!("Thread name")),
            Naming::Attachment(..) => (tr!("Describe It"), tr!("Save"), tr!("Description (alt text)")),
            Naming::Nickname(..) => (tr!("Change Nickname"), tr!("Save"), tr!("Nickname, or nothing for their name")),
        };
        let body = div().flex().flex_col().gap(px(16.)).child(field(&p, what, &self.input)).child(
            div().flex().justify_end().child(
                primary_button(&p, "name-done", button, false).on_click(cx.listener(|this, _, _, cx| this.done(cx))),
            ),
        );
        frame(title, &self.focus, closer(cx), body)
    }
}

impl Workspace {
    pub fn ask_name(&mut self, naming: Naming, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.new(|cx| NameDialog::new(naming.clone(), window, cx));
        let named = cx.subscribe_in(&view, window, move |this, _, ev: &Named, window, cx| {
            let (client, name) = (this.client.clone(), ev.0.clone());
            match &naming {
                Naming::NewCategory => this.run(async move { layout::add_category(&client, &name).await }, cx),
                Naming::Category(id, _) => {
                    let id = *id;
                    this.run(async move { layout::rename_category(&client, id, &name).await }, cx)
                }
                Naming::Thread(root, _) => this.rename_thread((**root).clone(), name, cx),
                Naming::Attachment(composer, key, _) => {
                    let _ = composer.update(cx, |c, cx| c.set_alt(*key, name, cx));
                }
                Naming::Nickname(id, _) => {
                    let id = *id;
                    this.run(async move { flaq_core::moderation::set_nickname(&client, id, &name).await }, cx)
                }
            }
            this.close_overlay(window, cx);
        });
        named.detach();
        self.show_dialog(view, window, cx);
    }
}
