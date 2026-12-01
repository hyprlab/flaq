//! Forum and media channels, as Discord has them: every message starts a
//! post, a thread with a title. The channel shows its posts, the most
//! recently active first, as cards (forum) or as a grid of their pictures
//! (media), filtered by the forum's tags; a post opens in the thread pane.
//! A new post is written at the top: its title, the usual composer with its
//! files, and its tags. Titles and posts are sealed (flaq_core::threads).

use std::collections::HashSet;

use flaq_core::conversation::{Body, Outgoing, open_all};
use flaq_core::outgoing::Names;
use flaq_core::threads;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, ObjectFit, Stateful, div, img};

use crate::io::io;
use crate::palette::{Palette, palette};
use crate::time;
use crate::timeline::Row;
use crate::ui::{avatar, clickable, field, icon};
use crate::workspace::Workspace;
use crate::zoom::px;

/// A forum channel's state in this app: its posts once loaded, and the
/// tags chosen to filter them by.
#[derive(Default)]
pub struct Forum {
    pub posts: Option<Vec<Row>>,
    pub filter: HashSet<i64>,
    pub tags: HashSet<i64>,
}

impl Workspace {
    /// In a forum the composer sends nothing until the post has a title.
    pub fn gate_composer(&mut self, cx: &mut Context<Self>) {
        let forum = self.active.is_some_and(|id| self.is_forum(id));
        let untitled = self.post_title.read(cx).value().trim().is_empty();
        let why = (forum && untitled).then(|| tr!("Give the post a title first."));
        self.composer.update(cx, |c, _| c.blocked = why);
    }

    pub fn is_forum(&self, conv_id: i64) -> bool {
        self.convs.get(&conv_id).is_some_and(|c| matches!(c.channel_type(), "forum" | "media"))
    }

    /// Loads a forum's posts and opens them.
    pub fn load_posts(&mut self, conv_id: i64, cx: &mut Context<Self>) {
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let got = io(async move {
                let found = threads::list(&client, conv_id, false).await?;
                let bodies = open_all(&keyring, &found).await;
                Ok::<_, flaq_core::api::ApiError>(found.into_iter().zip(bodies).collect::<Vec<_>>())
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match got {
                    Ok(found) => {
                        let messages: Vec<_> = found.iter().map(|(m, _)| m.clone()).collect();
                        this.note_threads(&messages, cx);
                        let rows = found.into_iter().map(|(m, b)| Row::new(m, b)).collect();
                        this.forums.entry(conv_id).or_default().posts = Some(rows);
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A new or changed post, from the socket: kept in its forum's list,
    /// the most recently active first.
    pub fn take_post(&mut self, row: Row) {
        let Some(posts) = self.forums.get_mut(&row.m.conversation_id).and_then(|f| f.posts.as_mut()) else { return };
        posts.retain(|r| r.m.id != row.m.id);
        posts.insert(0, row);
        let active = |r: &Row| r.m.last_reply_at.clone().unwrap_or_else(|| r.m.created_at.clone());
        posts.sort_by_key(|r| std::cmp::Reverse(active(r)));
    }

    /// Sends what the composer holds as a new post, with the title typed.
    pub fn send_post(&mut self, conv_id: i64, out: Outgoing, cx: &mut Context<Self>) {
        let title = self.post_title.read(cx).value().trim().to_owned();
        let tags: Vec<i64> = self.forums.get(&conv_id).map(|f| f.tags.iter().copied().collect()).unwrap_or_default();
        let (handles, channels) = self.name_maps();
        let (client, keyring) = (self.client.clone(), self.keyring.clone());
        cx.spawn(async move |this, cx| {
            let sent = io(async move {
                let names = Names { handles: &handles, channels: &channels };
                threads::post(&client, &keyring, conv_id, &title, &out, &names, &tags).await
            })
            .await;
            let _ = this.update(cx, |this, cx| {
                match sent {
                    Ok(_) => {
                        if let Some(f) = this.forums.get_mut(&conv_id) {
                            f.tags.clear();
                        }
                        this.clear_title = true;
                    }
                    Err(err) => this.error = Some(err.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The forum in place of a conversation's messages and composer.
    pub fn render_forum(&self, conv_id: i64, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(cx);
        let Some(conv) = self.convs.get(&conv_id) else { return div().into_any_element() };
        let media = conv.channel_type() == "media";
        let forum = self.forums.get(&conv_id);
        let filter = forum.map(|f| f.filter.clone()).unwrap_or_default();
        let shown: Vec<&Row> = forum
            .and_then(|f| f.posts.as_ref())
            .map(|posts| {
                posts
                    .iter()
                    .filter(|r| {
                        filter.is_empty()
                            || r.m.thread.as_ref().is_some_and(|t| t.tag_ids.iter().any(|i| filter.contains(i)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let loading = forum.and_then(|f| f.posts.as_ref()).is_none();
        let cards: Vec<AnyElement> = if media {
            vec![
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .children(shown.iter().map(|r| self.media_card(r, &p, cx)))
                    .into_any_element(),
            ]
        } else {
            shown.iter().map(|r| self.post_card(r, &p, cx).into_any_element()).collect()
        };
        let empty = (!loading && shown.is_empty()).then(|| {
            div().py(px(40.)).flex().justify_center().text_size(px(15.)).text_color(p.muted).child(
                if filter.is_empty() {
                    tr!("No posts yet. Start the first one above.")
                } else {
                    tr!("No posts have these tags.")
                },
            )
        });
        div()
            .id("forum")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(20.))
            .py(px(16.))
            .gap(px(10.))
            .child(self.post_composer(conv_id, &p, cx))
            .children(self.tag_row(conv_id, &p, false, cx))
            .children(empty)
            .children(cards)
            .into_any_element()
    }

    /// The new post: its title, the composer, and the tags it will have.
    fn post_composer(&self, conv_id: i64, p: &Palette, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(14.))
            .rounded(px(14.))
            .bg(p.panel)
            .border_1()
            .border_color(p.line)
            .child(field(p, tr!("New post"), &self.post_title))
            .child(self.composer.clone())
            .children(self.tag_row(conv_id, p, true, cx))
    }

    /// The forum's tags as chips: to filter the posts by, or (`choosing`)
    /// to give the new post.
    fn tag_row(&self, conv_id: i64, p: &Palette, choosing: bool, cx: &mut Context<Self>) -> Option<Div> {
        let tags = &self.convs.get(&conv_id)?.forum_tags;
        if tags.is_empty() {
            return None;
        }
        let forum = self.forums.get(&conv_id);
        let chips = tags.iter().map(|t| {
            let id = t.id;
            let on = forum.is_some_and(|f| if choosing { f.tags.contains(&id) } else { f.filter.contains(&id) });
            let key = gpui_kit::SharedString::from(format!("tag-{}-{id}", if choosing { "give" } else { "filter" }));
            clickable(div().id(key), p.hover)
                .flex()
                .items_center()
                .gap(px(5.))
                .px(px(10.))
                .py(px(4.))
                .rounded_full()
                .border_1()
                .border_color(if on { p.accent } else { p.line_strong })
                .when(on, |d| d.bg(p.wash))
                .text_size(px(12.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if on { p.ink } else { p.muted })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let f = this.forums.entry(conv_id).or_default();
                    let set = if choosing { &mut f.tags } else { &mut f.filter };
                    if !set.remove(&id) {
                        set.insert(id);
                    }
                    cx.notify();
                }))
                .children((!t.emoji.is_empty()).then(|| crate::emoji::glyph(t.emoji.clone(), 14.)))
                .child(t.name.clone())
        });
        let what = if choosing { tr!("Tags") } else { tr!("Show") };
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(12.5)).text_color(p.faint).child(what))
                .children(chips),
        )
    }

    fn post_card(&self, row: &Row, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = &row.m;
        let (conv, root) = (m.conversation_id, m.id);
        let title = self.thread_name(m.id).map_or_else(|| tr!("Untitled post"), str::to_owned);
        let excerpt = match &row.body {
            Body::Text { text, .. } => text.lines().next().unwrap_or_default().chars().take(180).collect::<String>(),
            _ => String::new(),
        };
        let author = m.user_id.unwrap_or_default();
        let name = self.user(author).map_or_else(|| tr!("Someone"), |u| u.display_name.clone());
        let active = m.last_reply_at.as_deref().unwrap_or(&m.created_at);
        let when = time::parse(active).map(|t| time::ago(&t)).unwrap_or_default();
        let thumb = row.thumbs.values().next().cloned();
        clickable(div().id(("post", m.id as u64)), p.hover)
            .flex()
            .gap(px(14.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .on_click(cx.listener(move |this, _, window, cx| this.open_thread(conv, root, window, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(self.post_tags(m, p))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(title),
                    )
                    .child(div().text_size(px(14.)).text_color(p.muted).truncate().child(excerpt))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.5))
                            .text_color(p.faint)
                            .child(avatar(self.user(author), author, 18., cx))
                            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.muted).child(name))
                            .child(icon("message", 14., p.faint))
                            .child(m.reply_count.to_string())
                            .child(when),
                    ),
            )
            .children(thumb.map(|t| img(t).size(px(84.)).rounded(px(10.)).object_fit(ObjectFit::Cover)))
    }

    fn media_card(&self, row: &Row, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let m = &row.m;
        let (conv, root) = (m.conversation_id, m.id);
        let title = self.thread_name(m.id).map_or_else(|| tr!("Untitled post"), str::to_owned);
        let picture = row.thumbs.values().next().cloned();
        let face = match picture {
            Some(t) => img(t).w(px(220.)).h(px(160.)).object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .w(px(220.))
                .h(px(160.))
                .bg(p.field)
                .flex()
                .items_center()
                .justify_center()
                .child(icon("image", 28., p.faint))
                .into_any_element(),
        };
        clickable(div().id(("media", m.id as u64)), p.hover)
            .w(px(220.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .overflow_hidden()
            .bg(p.surface)
            .border_1()
            .border_color(p.line)
            .on_click(cx.listener(move |this, _, window, cx| this.open_thread(conv, root, window, cx)))
            .child(face)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .p(px(10.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.ink)
                            .truncate()
                            .child(title),
                    )
                    .child(div().text_size(px(12.5)).text_color(p.faint).child(trn!(
                        "{n} message",
                        "{n} messages",
                        m.reply_count
                    ))),
            )
    }

    /// A post's tags, as small chips.
    fn post_tags(&self, m: &flaq_core::models::Message, p: &Palette) -> Div {
        let tags = self.convs.get(&m.conversation_id).map(|c| c.forum_tags.clone()).unwrap_or_default();
        let ids = m.thread.as_ref().map(|t| t.tag_ids.clone()).unwrap_or_default();
        div().flex().gap(px(5.)).children(tags.into_iter().filter(|t| ids.contains(&t.id)).map(|t| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(7.))
                .py(px(1.))
                .rounded_full()
                .bg(p.field)
                .text_size(px(11.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.muted)
                .children((!t.emoji.is_empty()).then(|| crate::emoji::glyph(t.emoji.clone(), 12.)))
                .child(t.name)
        }))
    }
}
