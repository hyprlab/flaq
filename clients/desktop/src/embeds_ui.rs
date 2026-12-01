//! Link previews (flaq_core::embeds), as Discord shows them: made by your
//! app as you send, when Show link previews is on (App settings >
//! Appearance) and the channel allows Embed Links, and drawn from the
//! message alone: a bar in the page's color, its site, its title linking to
//! it, its description and its picture. A link to a picture shows the
//! picture. The author can take a preview away.

use flaq_core::conversation::{self, Body, Outgoing};
use flaq_core::embeds::Embed;
use flaq_core::outgoing::Names;
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, FontWeight, Global, Hsla, div, rgb};

use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::{clickable, icon, shown_on_hover};
use crate::workspace::Workspace;
use crate::zoom::px;

/// Show link previews, from App settings: on unless turned off.
pub struct LinkPreviews(pub bool);

impl Global for LinkPreviews {}

pub fn previews_on(cx: &App) -> bool {
    cx.try_global::<LinkPreviews>().is_none_or(|p| p.0)
}

fn color_of(hex: Option<&str>) -> Option<Hsla> {
    let digits = hex?.strip_prefix('#')?;
    u32::from_str_radix(digits, 16).ok().map(|c| rgb(c).into())
}

impl Workspace {
    /// Whether your app makes previews for a message in `conv_id`.
    pub fn makes_previews(&self, conv_id: i64, cx: &App) -> bool {
        previews_on(cx) && self.can(self.convs.get(&conv_id), "embed_links")
    }

    /// The author takes one preview off a message: sealed again without it.
    fn drop_embed(&mut self, message_id: i64, url: &str, cx: &mut Context<Self>) {
        let Some(row) = self.row_of(message_id) else { return };
        let m = row.m.clone();
        let Some((text, said)) = self.text_of(&m) else { return };
        let kept: Vec<Embed> = said.embeds.iter().filter(|e| e.url != url).cloned().collect();
        let typed = self.typed_form(&text);
        let (handles, channels) = self.name_maps();
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        let mut out =
            Outgoing { text: typed, files: said.files, embeds: kept, fmt: Some(said.fmt), ..Outgoing::default() };
        crate::autocomplete::apply_roles(&mut out, &self.mentionable());
        self.run(
            async move {
                let names = Names { handles: &handles, channels: &channels };
                conversation::edit(&client, &keyring, &m, &out, &names).await
            },
            cx,
        );
    }
}

fn remover(ws: &Workspace, message_id: i64, url: &str, p: &Palette) -> Div {
    let (weak, url) = (ws.weak.clone(), url.to_owned());
    shown_on_hover("embed").absolute().top(px(6.)).right(px(6.)).child(
        clickable(div().id(("embed-drop", message_id as u64)), p.hover)
            .p(px(4.))
            .rounded(px(6.))
            .tooltip(|window, cx| gpui_kit::component::tooltip::Tooltip::new(tr!("Remove preview")).build(window, cx))
            .on_click(move |_, _, cx| {
                let _ = weak.update(cx, |ws, cx| ws.drop_embed(message_id, &url, cx));
            })
            .child(icon("close", 14., p.muted)),
    )
}

fn card(ws: &Workspace, row: &Row, e: &Embed, p: &Palette) -> Div {
    let picture = e.image.as_ref().and_then(|f| crate::message_files::picture(ws, row, f));
    if e.bare {
        return picture.unwrap_or_else(div);
    }
    let url = e.url.clone();
    let title = (!e.title.is_empty()).then(|| {
        div()
            .id(("embed-title", row.m.id as u64))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.accent)
            .cursor_pointer()
            .hover(|s| s.underline())
            .on_click(move |_, window, cx| crate::links::open(&url, window, cx))
            .child(e.title.clone())
    });
    let words = (!e.description.is_empty())
        .then(|| div().text_size(px(14.)).text_color(p.muted).line_height(px(19.)).child(e.description.clone()));
    let mine = row.m.user_id == Some(ws.me.id);
    div()
        .group("embed")
        .relative()
        .max_w(px(432.))
        .flex()
        .rounded(px(8.))
        .overflow_hidden()
        .bg(p.surface)
        .border_1()
        .border_color(p.line)
        .child(div().w(px(4.)).flex_none().bg(color_of(e.color.as_deref()).unwrap_or(p.line_strong)))
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .gap(px(6.))
                .p(px(12.))
                .pr(px(28.))
                .when(!e.site.is_empty(), |d| {
                    d.child(div().text_size(px(12.5)).text_color(p.faint).child(e.site.clone()))
                })
                .children(title)
                .children(words)
                .children(fields(e, p))
                .children(picture)
                .when(!e.footer.is_empty(), |d| {
                    d.child(div().text_size(px(12.)).text_color(p.faint).child(e.footer.clone()))
                }),
        )
        .when(mine && e.fields.is_empty(), |d| d.child(remover(ws, row.m.id, &e.url, p)))
}

/// A bot's or webhook's fields: name over value, inline ones side by side.
fn fields(e: &Embed, p: &Palette) -> Option<Div> {
    if e.fields.is_empty() {
        return None;
    }
    let one = |f: &flaq_core::embeds::EmbedField| {
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(f.inline, |d| d.w(px(120.)))
            .when(!f.inline, |d| d.w_full())
            .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(p.ink).child(f.name.clone()))
            .child(div().text_size(px(13.5)).text_color(p.muted).child(f.value.clone()))
    };
    Some(div().flex().flex_wrap().gap(px(8.)).children(e.fields.iter().map(one)))
}

/// A message's link previews, under its text.
pub fn embeds(ws: &Workspace, row: &Row, p: &Palette, cx: &App) -> Option<Div> {
    let Body::Text { embeds, .. } = &row.body else { return None };
    let from_app = row.m.webhook.is_some() || ws.user(row.m.user_id.unwrap_or_default()).is_some_and(|u| u.is_bot);
    if embeds.is_empty() || !(previews_on(cx) || from_app) {
        return None;
    }
    let cards = embeds.iter().map(|e| card(ws, row, e, p));
    Some(div().flex().flex_col().gap(px(6.)).mt(px(6.)).children(cards))
}

#[cfg(test)]
mod tests {
    #[test]
    fn colors_from_the_page() {
        assert!(super::color_of(Some("#5F35F3")).is_some());
        assert!(super::color_of(Some("5F35F3")).is_none());
        assert!(super::color_of(None).is_none());
    }
}
