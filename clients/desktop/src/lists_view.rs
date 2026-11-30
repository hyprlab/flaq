//! Threads, Activity and Saved:
//! messages from across your conversations, opened here like any other,
//! each under its conversation and why it's listed. A card opens its
//! conversation.

use flaq_core::api::ApiError;
use flaq_core::conversation::{self, Body, open_all};
use flaq_core::lists::{self, Why};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, FontWeight, div, px};

use crate::io::io;
use crate::messages::content;
use crate::palette::Palette;
use crate::time;
use crate::timeline::Row;
use crate::ui::{avatar, clickable, icon};
use crate::views::View;
use crate::workspace::Workspace;

/// A list entry with its messages opened.
pub struct Listed {
    pub why: Why,
    pub at: String,
    pub rows: Vec<Row>,
}

fn empty_text(view: View) -> String {
    match view {
        View::Threads => tr!("Threads you start or reply to show here."),
        View::Activity => tr!("Mentions of you and reactions to your messages show here."),
        View::Search => {
            tr!("Nothing found. Search covers the messages you can read and matches whole words and their beginnings.")
        }
        _ => tr!("Messages you save show here."),
    }
}

impl Workspace {
    pub fn load_list(&mut self, view: View, cx: &mut Context<Self>) {
        self.listing = None;
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let items = match view {
                    View::Threads => lists::threads(&client).await?,
                    View::Activity => lists::activity(&client).await?,
                    _ => lists::saved(&client).await?,
                };
                let mut opened = Vec::new();
                for item in items {
                    let bodies = open_all(&keyring, &item.messages).await;
                    opened.push((item, bodies));
                }
                Ok::<_, ApiError>(opened)
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match fetched {
                    Ok(items) => {
                        let listed = items.into_iter().map(|(item, bodies)| Listed {
                            why: item.why,
                            at: item.at,
                            rows: item.messages.into_iter().zip(bodies).map(|(m, b)| Row::new(m, b)).collect(),
                        });
                        this.listing = Some(listed.collect());
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Why it's listed, and the emoji of a reaction, drawn after the words.
    fn why_text(&self, why: &Why) -> (String, Option<String>) {
        let text = match why {
            Why::Saved => tr!("Saved"),
            Why::Mention => tr!("Mentioned you"),
            Why::Reaction { emoji, user_id } => {
                let who = self.user(*user_id).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
                return (tr!("{name} reacted", name = who), Some(emoji.clone()));
            }
            Why::Thread { unread: 0 } => tr!("Thread"),
            Why::Thread { unread } => trn!("{n} new reply", "{n} new replies", *unread),
            Why::Found => String::new(),
        };
        (text, None)
    }

    fn listed_message(&self, p: &Palette, row: &Row, reply: bool, cx: &mut Context<Self>) -> Div {
        let sender = row.m.user_id.unwrap_or_default();
        let name = self.user(sender).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let when = time::parse(&row.m.created_at).map(|t| time::clock(&t)).unwrap_or_default();
        div()
            .flex()
            .gap(px(10.))
            .when(reply, |d| d.pl(px(38.)))
            .child(avatar(self.user(sender), sender, if reply { 24. } else { 30. }, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(6.))
                            .child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).child(name))
                            .child(div().text_size(px(12.)).text_color(p.faint).child(when)),
                    )
                    .child(content(self, row, cx)),
            )
    }

    fn listed_card(&self, p: &Palette, ix: usize, item: &Listed, cx: &mut Context<Self>) -> impl IntoElement {
        let conv_id = item.rows.first().map_or(0, |r| r.m.conversation_id);
        let conv = self.convs.get(&conv_id);
        let place = conv.map_or(String::new(), |c| if c.is_channel() { format!("#{}", c.name) } else { self.title(c) });
        let ago = time::parse(&item.at).map(|t| time::ago(&t)).unwrap_or_default();
        let unread = matches!(item.why, Why::Thread { unread } if unread > 0);
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.5))
            .text_color(p.muted)
            .child(icon(if conv.is_some_and(|c| c.is_channel()) { "hash" } else { "message" }, 14., p.muted))
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.ink).child(place))
            .child({
                let (why, emoji) = self.why_text(&item.why);
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_color(if unread { p.accent } else { p.muted })
                    .when(!why.is_empty(), |d| d.child(format!("· {why}")))
                    .children(emoji.map(|e| crate::emoji::glyph(e, 13.)))
            })
            .child(div().ml_auto().text_color(p.faint).child(ago));
        let messages: Vec<_> =
            item.rows.iter().enumerate().map(|(i, row)| self.listed_message(p, row, i > 0, cx)).collect();
        clickable(div().id(("listed", ix as u64)), p.hover)
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(14.))
            .border_1()
            .border_color(p.line)
            .on_click(cx.listener(move |this, _, window, cx| this.open(conv_id, window, cx)))
            .child(head)
            .children(messages)
    }

    /// Searches for what is typed in the view's box (flaq_core::conversation::search).
    pub fn run_search(&mut self, cx: &mut Context<Self>) {
        let typed = self.view_query.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            return;
        }
        (self.listing, self.searched) = (None, Some(typed.clone()));
        cx.notify();
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let found = conversation::search(&client, &keyring, &typed, 0).await?;
                let bodies = open_all(&keyring, &found.messages).await;
                Ok::<_, ApiError>((found, bodies))
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match fetched {
                    Ok((found, bodies)) => {
                        for c in found.conversations {
                            this.convs.entry(c.id).or_insert(c);
                        }
                        let rows = found.messages.into_iter().zip(bodies).map(|(m, b)| Row::new(m, b));
                        let listed =
                            rows.map(|row| Listed { why: Why::Found, at: row.m.created_at.clone(), rows: vec![row] });
                        this.listing = Some(listed.collect());
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn render_found(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if self.searched.is_none() {
            // Translators: from:, in:, has:, before:, after: and on: are typed as they are, in any language.
            let hint = tr!(
                "Type what to find and press Enter. Words match their beginnings too; from:, in:, has:, before:, after: and on: narrow it."
            );
            return div().p(px(14.)).text_color(p.muted).child(hint);
        }
        self.render_list(p, View::Search, "", cx)
    }

    pub fn render_list(&self, p: &Palette, view: View, typed: &str, cx: &mut Context<Self>) -> Div {
        let Some(listing) = &self.listing else {
            return div().p(px(14.)).text_color(p.muted).child(tr!("Loading…"));
        };
        let says = |row: &Row| matches!(&row.body, Body::Text { text, .. } if text.to_lowercase().contains(typed));
        let cards: Vec<_> = listing
            .iter()
            .enumerate()
            .filter(|(_, item)| typed.is_empty() || item.rows.iter().any(says))
            .map(|(ix, item)| self.listed_card(p, ix, item, cx).into_any_element())
            .collect();
        let empty = cards.is_empty().then(|| {
            let text = if typed.is_empty() { empty_text(view) } else { tr!("Nothing matches.") };
            div().p(px(14.)).text_color(p.muted).child(text)
        });
        div().flex().flex_col().gap(px(10.)).pt(px(4.)).children(cards).children(empty)
    }
}
