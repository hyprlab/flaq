//! Server settings > Emoji and Stickers: the server's own pictures, which
//! anyone there can add, emoji to use as `:name:` and stickers to send on
//! their own; whoever added one, or an admin, can remove it.

use flaq_core::api::{ApiError, ApiResult, Client};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, ObjectFit, PathPromptOptions, div, img};

use crate::io::io;
use crate::palette::Palette;
use crate::settings::Settings;
use crate::settings_frame::hint;
use crate::ui::{field, ghost, primary_button};
use crate::zoom::px;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Emoji,
    Sticker,
}

/// One of the server's pictures, as the pane lists it.
#[derive(Clone)]
pub struct Named {
    /// What removes it: an emoji's name, a sticker's id.
    pub key: String,
    pub label: String,
    pub url: String,
    pub user_id: Option<i64>,
}

impl Kind {
    async fn list(self, client: Client) -> ApiResult<Vec<Named>> {
        Ok(match self {
            Kind::Emoji => flaq_core::uploads::custom_emoji(&client)
                .await?
                .into_iter()
                .map(|e| Named { key: e.name.clone(), label: format!(":{}:", e.name), url: e.url, user_id: e.user_id })
                .collect(),
            Kind::Sticker => flaq_core::stickers::list(&client)
                .await?
                .into_iter()
                .map(|s| Named { key: s.id.to_string(), label: s.name, url: s.url, user_id: s.user_id })
                .collect(),
        })
    }

    async fn add(self, client: Client, name: String, image: Vec<u8>) -> ApiResult<()> {
        match self {
            Kind::Emoji => flaq_core::uploads::add_emoji(&client, &name, image).await,
            Kind::Sticker => flaq_core::stickers::add(&client, &name, image).await,
        }
    }

    async fn remove(self, client: Client, key: String) -> ApiResult<()> {
        match self {
            Kind::Emoji => flaq_core::uploads::remove_emoji(&client, &key).await,
            Kind::Sticker => flaq_core::stickers::remove(&client, key.parse().unwrap_or_default()).await,
        }
    }

    fn about(self) -> (String, String, String) {
        match self {
            Kind::Emoji => (
                tr!(
                    "Anyone on this server can add an emoji for everyone here to use in messages and reactions as :name:. A PNG, JPEG, GIF or WebP; animated ones stay animated."
                ),
                tr!("No one has added an emoji here yet."),
                tr!("Give the emoji a name first."),
            ),
            Kind::Sticker => (
                tr!(
                    "Anyone on this server can add a sticker for everyone here to send from the composer's sticker button. A PNG, JPEG, GIF or WebP, shown up to 320 pixels; animated ones stay animated."
                ),
                tr!("No one has added a sticker here yet."),
                tr!("Give the sticker a name first."),
            ),
        }
    }
}

impl Settings {
    fn listed(&mut self, kind: Kind) -> &mut Option<Vec<Named>> {
        match kind {
            Kind::Emoji => &mut self.emoji,
            Kind::Sticker => &mut self.stickers,
        }
    }

    fn shown(&self, kind: Kind) -> Option<&Vec<Named>> {
        match kind {
            Kind::Emoji => self.emoji.as_ref(),
            Kind::Sticker => self.stickers.as_ref(),
        }
    }

    pub fn load_pictures(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let got = io(kind.list(client)).await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(list) => *this.listed(kind) = Some(list),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The name typed, then an image chosen from this computer, uploaded.
    fn add_picture(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let input = if kind == Kind::Emoji { &self.emoji_name } else { &self.sticker_name };
        let typed = input.read(cx).value().trim().to_owned();
        let name = if kind == Kind::Emoji { typed.trim_matches(':').to_lowercase() } else { typed };
        if name.is_empty() {
            self.error = Some(kind.about().2);
            return cx.notify();
        }
        let options = PathPromptOptions { files: true, directories: false, multiple: false, prompt: None };
        let chosen = cx.prompt_for_paths(options);
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else { return };
            let Some(path) = paths.into_iter().next() else { return };
            let added = io(async move {
                let bytes = std::fs::read(&path).map_err(|e| ApiError::new(e.to_string()))?;
                kind.add(client, name, bytes).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match added {
                    Ok(()) => {
                        this.error = None;
                        this.load_pictures(kind, cx);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_picture(&mut self, kind: Kind, key: String, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let done = io(kind.remove(client, key)).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.load_pictures(kind, cx),
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn picture_row(&self, p: &Palette, kind: Kind, n: &Named, cx: &mut Context<Self>) -> Div {
        let url = format!("{}{}", self.client.server(), n.url);
        let removable = n.user_id == Some(self.me.id) || self.me.is_admin;
        let face = match kind {
            Kind::Emoji => crate::emoji::custom(&url, 32., cx),
            Kind::Sticker => {
                let shown = crate::pictures::picture(&url, cx);
                crate::pictures::fetch(&self.client, &url, cx);
                div()
                    .size(px(64.))
                    .flex_none()
                    .children(shown.map(|i| img(i).size_full().object_fit(ObjectFit::Contain)))
            }
        };
        let key = n.key.clone();
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .py(px(10.))
            .border_b_1()
            .border_color(p.line)
            .child(face)
            .child(
                div().flex_1().min_w_0().text_size(px(14.5)).font_weight(FontWeight::SEMIBOLD).child(n.label.clone()),
            )
            .when(removable, |row| {
                row.child(
                    ghost(p, gpui_kit::SharedString::from(format!("picture-remove-{}", n.key)), tr!("Remove"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let key = key.clone();
                            this.confirm(
                                tr!("Delete this sticker"),
                                tr!("Messages that sent it show it no longer. This can't be undone."),
                                tr!("Delete"),
                                move |this, _, cx| this.remove_picture(kind, key.clone(), cx),
                                cx,
                            );
                        })),
                )
            })
    }

    pub fn pictures_pane(&self, p: &Palette, kind: Kind, cx: &mut Context<Self>) -> Div {
        let (about, none, _) = kind.about();
        let list = match self.shown(kind) {
            None => div().child(hint(p, tr!("Loading…"))),
            Some(list) if list.is_empty() => div().child(hint(p, none)),
            Some(list) => div().flex().flex_col().children(list.iter().map(|n| self.picture_row(p, kind, n, cx))),
        };
        let input = if kind == Kind::Emoji { &self.emoji_name } else { &self.sticker_name };
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .max_w(px(520.))
            .child(hint(p, about))
            .child(
                div().flex().items_end().gap(px(10.)).child(div().flex_1().child(field(p, tr!("Name"), input))).child(
                    primary_button(p, "picture-add", tr!("Choose image…"), false)
                        .on_click(cx.listener(move |this, _, _, cx| this.add_picture(kind, cx))),
                ),
            )
            .child(list)
    }
}
