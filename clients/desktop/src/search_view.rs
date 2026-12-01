//! Search, as Discord has it: words to find and filters (from:, mentions:,
//! in:, has:, pinned:, before:, during:, after:), offered as chips under the
//! box; newest or oldest first; how many match. The words go to the server
//! only as hashes (flaq_core::conversation::search).

use flaq_core::api::ApiError;
use flaq_core::conversation::{self, open_all};
use flaq_core::lists::Why;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Window, div};

use crate::io::io;
use crate::lists_view::Listed;
use crate::palette::Palette;
use crate::timeline::Row;
use crate::ui::chip;
use crate::views::View;
use crate::workspace::Workspace;
use crate::zoom::px;

/// The filters offered under the box, as typed.
const FILTERS: [&str; 8] = ["from:", "mentions:", "in:", "has:", "pinned:true", "before:", "during:", "after:"];

/// The last search's order and how many it found.
#[derive(Default)]
pub struct SearchFacts {
    pub oldest: bool,
    pub total: Option<i64>,
}

impl Workspace {
    /// Searches for what is typed in the view's box.
    pub fn run_search(&mut self, cx: &mut Context<Self>) {
        let typed = self.view_query.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            return;
        }
        (self.listing, self.searched, self.search.total) = (None, Some(typed.clone()), None);
        cx.notify();
        let (client, keyring, oldest) = (self.client.clone(), self.keyring.clone(), self.search.oldest);
        cx.spawn(async move |this, cx| {
            let fetched = io(async move {
                let found = conversation::search(&client, &keyring, &typed, 0, oldest).await?;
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
                        this.search.total = Some(found.total);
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

    /// A filter chip's text put at the end of what is typed.
    fn add_filter(&mut self, filter: &str, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.view_query.read(cx).value().trim_end().to_owned();
        let text = if typed.is_empty() { filter.to_owned() } else { format!("{typed} {filter}") };
        self.view_query.update(cx, |q, cx| {
            q.set_value(text, window, cx);
            q.focus(window, cx);
        });
    }

    fn set_oldest(&mut self, oldest: bool, cx: &mut Context<Self>) {
        self.search.oldest = oldest;
        if self.searched.is_some() {
            self.run_search(cx);
        }
        cx.notify();
    }

    /// Under the box: the filters, then the count and the order.
    pub fn search_tools(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let filters = FILTERS.iter().enumerate().map(|(ix, f)| {
            chip(p, ("search-filter", ix as u64), false, *f)
                .on_click(cx.listener(move |this, _, window, cx| this.add_filter(FILTERS[ix], window, cx)))
        });
        let count = self
            .search
            .total
            .map(|n| div().text_size(px(13.)).text_color(p.muted).child(trn!("{n} result", "{n} results", n)));
        let order = [(false, tr!("Newest")), (true, tr!("Oldest"))].map(|(oldest, text)| {
            chip(p, ("search-order", u64::from(oldest)), self.search.oldest == oldest, text)
                .on_click(cx.listener(move |this, _, _, cx| this.set_oldest(oldest, cx)))
        });
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pt(px(10.))
            .child(div().flex().flex_wrap().gap(px(6.)).flex_1().children(filters))
            .children(count)
            .children(order)
    }

    pub fn render_found(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        if self.searched.is_none() {
            // Translators: the filters are typed as they are, in any language.
            let hint = tr!(
                "Type what to find and press Enter. Words match their beginnings too; the filters above narrow it, such as from:@ana has:image during:today."
            );
            return div().p(px(14.)).text_color(p.muted).child(hint);
        }
        self.render_list(p, View::Search, "", cx)
    }
}
