//! The security code with one person (docs/ENCRYPTION.md#trusting-keys):
//! twelve groups of five digits made from both identities, to compare in
//! person or on a call. The same code on both screens means nobody, the
//! server included, swapped a key between them; then it can be marked as
//! verified. Keys that changed unexpectedly are said plainly here.

use std::sync::Arc;

use flaq_core::keyring::Keyring;
use flaq_core::trust::Trust;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, EventEmitter, FocusHandle, FontWeight, Window, div};

use crate::dialog::{DialogEvent, closer, frame, keep_focus};
use crate::io::io;
use crate::palette::{Palette, palette};
use crate::ui::{ghost, icon, primary_button};
use crate::zoom::px;

pub struct SecurityCode {
    keyring: Arc<Keyring>,
    user_id: i64,
    name: String,
    accounts: (String, String),
    trust: Option<Trust>,
    error: Option<String>,
    busy: bool,
    focus: FocusHandle,
}

impl EventEmitter<DialogEvent> for SecurityCode {}

/// The line over the code: verified, a warning, or a quiet notice.
fn standing(p: &Palette, name: &str, t: &Trust) -> Option<Div> {
    let (glyph, color, text) = if t.changed {
        let said = tr!(
            "{name}'s keys changed in a way that is not expected. Compare this code with them before trusting new messages.",
            name = name
        );
        ("alert", p.danger, said)
    } else if t.verified {
        ("shield-check", p.online, tr!("You and {name} compared this code and it matched.", name = name))
    } else if t.renewed {
        ("info", p.muted, tr!("{name}'s security code changed, usually because their password was reset.", name = name))
    } else {
        return None;
    };
    Some(
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(if t.changed { p.danger } else { p.line })
            .child(icon(glyph, 18., color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(13.5))
                    .text_color(if t.changed { p.danger } else { p.ink })
                    .child(text),
            ),
    )
}

/// The twelve groups, four to a row.
fn digits(p: &Palette, code: &[String], mono: gpui_kit::SharedString) -> Div {
    let rows = code
        .chunks(4)
        .map(|row| div().flex().justify_center().gap(px(18.)).children(row.iter().map(|g| div().child(g.clone()))));
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .py(px(16.))
        .rounded(px(12.))
        .bg(p.field)
        .font_family(mono)
        .text_size(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.ink)
        .children(rows)
}

impl SecurityCode {
    /// `accounts` is (mine, theirs), as `User::account_label` gives them.
    pub fn new(
        keyring: Arc<Keyring>,
        user_id: i64,
        name: String,
        accounts: (String, String),
        cx: &mut Context<Self>,
    ) -> Self {
        let (k, ids) = (keyring.clone(), accounts.clone());
        cx.spawn(async move |this, cx| {
            let got = io(async move { k.trust_in(user_id, (&ids.0, &ids.1)).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(t) => this.trust = Some(t),
                    Err(err) => this.error = Some(tr!("Could not make the code: {error}", error = err.message)),
                }
                cx.notify();
            });
        })
        .detach();
        let focus = cx.focus_handle();
        Self { keyring, user_id, name, accounts, trust: None, error: None, busy: false, focus }
    }

    fn verify(&mut self, cx: &mut Context<Self>) {
        let Some(code) = self.trust.as_ref().map(|t| t.code.clone()) else { return };
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (keyring, user_id, ids) = (self.keyring.clone(), self.user_id, self.accounts.clone());
        cx.spawn(async move |this, cx| {
            let done = io(async move {
                keyring.mark_verified(user_id, &code).await?;
                keyring.trust_in(user_id, (&ids.0, &ids.1)).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match done {
                    Ok(t) => this.trust = Some(t),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for SecurityCode {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        keep_focus(&self.focus, window, cx);
        let p = palette(cx);
        let mono = gpui_kit::component::theme::Theme::global(cx).mono_font_family.clone();
        let name = self.name.as_str();
        let about = tr!(
            "Compare this code with {name} in person or on a call. If it is the same on both screens, nobody else can read what you send each other, not even the server.",
            name = name
        );
        let mut body = div().flex().flex_col().gap(px(14.));
        match &self.trust {
            Some(t) => {
                body = body
                    .children(standing(&p, name, t))
                    .child(digits(&p, &t.code, mono))
                    .child(div().text_size(px(13.5)).text_color(p.muted).child(about));
            }
            None if self.error.is_none() => body = body.child(div().text_color(p.muted).child(tr!("Making the code…"))),
            None => {}
        }
        body = body.children(self.error.clone().map(|e| div().text_size(px(13.5)).text_color(p.danger).child(e)));
        let done =
            ghost(&p, "security-close", tr!("Close")).on_click(cx.listener(|_, _, _, cx| cx.emit(DialogEvent::Close)));
        let can_verify = self.trust.as_ref().is_some_and(|t| !t.verified || t.changed);
        let verify = can_verify.then(|| {
            primary_button(&p, "security-verify", tr!("Mark as verified"), self.busy)
                .on_click(cx.listener(|this, _, _, cx| this.verify(cx)))
        });
        body = body.child(div().flex().justify_end().items_center().gap(px(8.)).child(done).children(verify));
        frame(&p, tr!("Security code"), &self.focus, closer(cx), body)
    }
}
