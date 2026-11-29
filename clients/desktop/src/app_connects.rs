//! App settings > Flaq Connect: the Connects this app looks a typed name up
//! on (docs/CONNECT.md#names): Flaq's own, always, and any added here. A
//! server joined by an invite link needs none of these; its link names its
//! Connect.

use flaq_core::reach::{DEFAULT_CONNECT, check_connect};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div, px};

use crate::app::FlaqApp;
use crate::io::io;
use crate::palette::Palette;
use crate::settings_frame::hint;
use crate::ui::{field, ghost, primary_button};

impl FlaqApp {
    fn connect_row(&self, p: &Palette, ix: usize, host: &str, cx: &mut Context<Self>) -> Div {
        let built_in = host == DEFAULT_CONNECT;
        let gone = host.to_owned();
        let remove = (!built_in).then(|| {
            ghost(p, ("remove-connect", ix as u64), tr!("Remove")).on_click(cx.listener(move |this, _, _, cx| {
                this.vault.connects.retain(|c| *c != gone);
                this.save();
                cx.notify();
            }))
        });
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(host.to_owned()))
                    .children(built_in.then(|| hint(p, tr!("Flaq's own, built in")))),
            )
            .children(remove)
    }

    /// Adds the Connect typed, once it answers as one.
    fn add_connect(&mut self, cx: &mut Context<Self>) {
        let typed = self.connect_input.read(cx).value().trim().to_lowercase();
        let host = typed.trim_start_matches("https://").trim_end_matches('/').to_owned();
        if host.is_empty() || self.connect_busy {
            return;
        }
        (self.connect_busy, self.connect_note) = (true, None);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let checked = io({
                let host = host.clone();
                async move { check_connect(&host).await }
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                this.connect_busy = false;
                match checked {
                    Ok(()) if host == DEFAULT_CONNECT || this.vault.connects.contains(&host) => {}
                    Ok(()) => {
                        this.vault.connects.push(host);
                        this.save();
                    }
                    Err(why) => this.connect_note = Some(why),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn connects(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let all = flaq_core::reach::connects(&self.vault.connects);
        let rows: Vec<_> = all.iter().enumerate().map(|(ix, host)| self.connect_row(p, ix, host, cx)).collect();
        let label = if self.connect_busy { tr!("Checking…") } else { tr!("Add") };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(hint(
                p,
                tr!("Typing a server's name where its address goes looks it up on these, in this order. \
                     Invite links already say which Connect they are on."),
            ))
            .child(div().flex().flex_col().children(rows))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(8.))
                    .child(div().flex_1().child(field(p, tr!("Add a Connect"), &self.connect_input)))
                    .child(
                        primary_button(p, "add-connect", label, self.connect_busy)
                            .px(px(18.))
                            .on_click(cx.listener(|this, _, _, cx| this.add_connect(cx))),
                    ),
            )
            .children(self.connect_note.clone().map(|n| div().text_size(px(13.)).text_color(p.danger).child(n)))
    }
}
