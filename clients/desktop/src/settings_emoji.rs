//! Account settings > Emoji: the server's own emoji, which anyone there can
//! add and use as `:name:`; whoever added one, or an admin, can remove it.

use flaq_core::models::CustomEmoji;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, PathPromptOptions, div};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{field, ghost, primary_button};
use crate::zoom::px;

impl Settings {
    pub fn load_emoji(&mut self, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(async move { flaq_core::uploads::custom_emoji(&client).await }).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => this.emoji = Some(list),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The name typed, then an image chosen from this computer, uploaded.
    fn add_emoji(&mut self, cx: &mut Context<Self>) {
        let name = self.emoji_name.read(cx).value().trim().trim_matches(':').to_lowercase();
        if name.is_empty() {
            self.error = Some(tr!("Give the emoji a name first."));
            cx.notify();
            return;
        }
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let added = io(async move {
                let bytes = std::fs::read(&path).map_err(|e| flaq_core::api::ApiError::new(e.to_string()))?;
                flaq_core::uploads::add_emoji(&client, &name, bytes).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match added {
                    Ok(()) => {
                        this.error = None;
                        this.load_emoji(cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_emoji(&mut self, name: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(async move { flaq_core::uploads::remove_emoji(&client, &name).await }).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.load_emoji(cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn emoji_row(&self, p: &Palette, e: &CustomEmoji, cx: &mut Context<Self>) -> Div {
        let url = format!("{}{}", self.client.server(), e.url);
        let removable = e.user_id == Some(self.me.id) || self.me.is_admin;
        let name = e.name.clone();
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .child(crate::emoji::custom(&url, 32., cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(14.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!(":{}:", e.name)),
            )
            .when(removable, |row| {
                row.child(
                    ghost(p, gpui_kit::SharedString::from(format!("emoji-remove-{}", e.name)), tr!("Remove"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let name = name.clone();
                            this.confirm(
                                tr!("Delete :{name}:", name = name.clone()),
                                tr!("Messages that used it show its name instead. This can't be undone."),
                                tr!("Delete"),
                                move |this, _, cx| this.remove_emoji(name.clone(), cx),
                                cx,
                            );
                        })),
                )
            })
    }

    pub fn emoji_pane(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let list = match &self.emoji {
            None => div().child(hint(p, tr!("Loading…"))),
            Some(list) if list.is_empty() => div().child(hint(p, tr!("No one has added an emoji here yet."))),
            Some(list) => div().flex().flex_col().children(list.iter().map(|e| self.emoji_row(p, e, cx))),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .max_w(px(520.))
            .child(hint(
                p,
                tr!(
                    "Anyone on this server can add an emoji for everyone here to use in messages and reactions as :name:. A PNG, JPEG, GIF or WebP; animated ones stay animated."
                ),
            ))
            .child(
                div().flex().items_end().gap(px(10.)).child(div().flex_1().child(field(p, tr!("Name"), &self.emoji_name))).child(
                    primary_button(p, "emoji-add", tr!("Choose image…"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.add_emoji(cx))),
                ),
            )
            .child(list)
    }
}
