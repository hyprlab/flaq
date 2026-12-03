//! A small card over Settings: the question before something is deleted for
//! good, and the short forms an admin fills in there (settings_accounts.rs).
//! The card dims the sheet below it; Escape, Cancel or a click beside it
//! puts it away.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, KeyDownEvent, MouseButton, Stateful, Window, div, hsla};

use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_accounts::{AccountForm, PasswordForm};
use crate::ui::{ghost, primary_button};
use crate::zoom::px;

/// What a confirmed card does.
pub type Act = Rc<dyn Fn(&mut Settings, &mut Window, &mut Context<Settings>)>;

pub enum Modal {
    /// Delete something? A title, what goes, the button's word, and the deed.
    Confirm { title: String, text: String, button: String, act: Act },
    /// A new account on the server, for someone else.
    NewAccount(AccountForm),
    /// A new password for someone who asked for one.
    Password(PasswordForm),
}

/// The card's frame: a title, `body`, and its buttons at the right.
pub fn frame(p: &Palette, title: String, body: impl IntoElement, buttons: Div) -> Div {
    div()
        .w(px(440.))
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child(title))
        .child(body)
        .child(buttons.flex().justify_end().gap(px(8.)).pt(px(6.)))
}

/// Cancel, and the card's own button: red for a deletion.
pub fn buttons(p: &Palette, label: String, danger: bool, busy: bool, cx: &mut Context<Settings>) -> Div {
    let cancel = ghost(p, "modal-cancel", tr!("Cancel"))
        .h(px(40.))
        .px(px(16.))
        .flex()
        .items_center()
        .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx)));
    let go = primary_button(p, "modal-go", label, busy)
        .when(danger, |b| b.bg(p.danger))
        .on_click(cx.listener(|this, _, window, cx| this.modal_go(window, cx)));
    div().child(cancel).child(go)
}

impl Settings {
    /// Asks before `act`, which deletes something for good.
    pub fn confirm(
        &mut self,
        title: String,
        text: String,
        button: String,
        act: impl Fn(&mut Settings, &mut Window, &mut Context<Settings>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.modal = Some(Modal::Confirm { title, text, button, act: Rc::new(act) });
        cx.notify();
    }

    pub fn dismiss(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    /// The card's button: the deed, or the form's sending.
    fn modal_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.modal {
            Some(Modal::Confirm { act, .. }) => {
                let act = act.clone();
                self.modal = None;
                act(self, window, cx);
                cx.notify();
            }
            Some(Modal::NewAccount(_)) => self.send_account(cx),
            Some(Modal::Password(_)) => self.send_password(cx),
            None => {}
        }
    }

    /// The card, over the whole sheet, while there is one.
    pub fn render_modal(&self, p: &Palette, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let card = match self.modal.as_ref()? {
            Modal::Confirm { title, text, button, .. } => frame(
                p,
                title.clone(),
                div().text_size(px(14.5)).text_color(p.muted).child(text.clone()),
                buttons(p, button.clone(), true, false, cx),
            ),
            Modal::NewAccount(form) => self.account_card(p, form, cx),
            Modal::Password(form) => self.password_card(p, form, cx),
        };
        let card = card.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .id("settings-modal")
                .occlude()
                .absolute()
                .inset_0()
                .bg(hsla(0., 0., 0., 0.45))
                .flex()
                .items_center()
                .justify_center()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.dismiss(cx)))
                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                    if ev.keystroke.key == "escape" {
                        this.dismiss(cx);
                        cx.stop_propagation();
                    }
                }))
                .child(card),
        )
    }
}
