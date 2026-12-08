//! A conversation's messages, oldest first, in a list that draws only what
//! is on screen and keeps to the bottom as new ones arrive.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use flaq_core::conversation::Body;
use flaq_core::markup::Block;
use flaq_core::models::Message;
use flaq_core::uploads::{thumb_bytes, veiled};
use gpui_kit::{Image, ImageFormat, ListAlignment, ListOffset, ListState};

use crate::time;
use crate::zoom::px;

pub struct Row {
    pub m: Message,
    pub body: Body,
    pub blocks: Vec<Block>,
    /// Each file's preview, by file id, from its `data:` URL.
    pub thumbs: HashMap<i64, Arc<Image>>,
    /// Spoiler pictures' blurred stand-ins, by file id.
    pub veils: HashMap<i64, Arc<Image>>,
    /// When it arrived live, at the end: it eases in (messages.rs).
    pub arrived: Option<Instant>,
}

impl Row {
    pub fn new(m: Message, body: Body) -> Self {
        let (blocks, thumbs) = match &body {
            Body::Text { text, fmt, .. } => {
                let thumbs = body
                    .files()
                    .into_iter()
                    .filter_map(|f| {
                        let (bytes, mime) = thumb_bytes(f.thumb.as_deref()?)?;
                        let format = match mime {
                            "image/webp" => ImageFormat::Webp,
                            "image/png" => ImageFormat::Png,
                            _ => ImageFormat::Jpeg,
                        };
                        Some((f.id, Arc::new(Image::from_bytes(format, bytes))))
                    })
                    .collect();
                (flaq_core::conversation::blocks(text, *fmt), thumbs)
            }
            _ => (Vec::new(), HashMap::new()),
        };
        let veils = body
            .files()
            .into_iter()
            .filter(|f| f.spoiler)
            .filter_map(|f| Some((f.id, Arc::new(Image::from_bytes(ImageFormat::Jpeg, veiled(f.thumb.as_deref()?)?)))))
            .collect();
        Self { m, body, blocks, thumbs, veils, arrived: None }
    }

    /// Follows the one before it closely enough to drop the name and face.
    pub fn continues(&self, prev: Option<&Row>) -> bool {
        let Some(prev) = prev else { return false };
        let (a, b) = (&prev.m, &self.m);
        if a.user_id != b.user_id || a.kind == "system" || b.kind == "system" || a.deleted {
            return false;
        }
        if a.broadcast || b.broadcast || b.pinned || b.reply_to.is_some() {
            return false;
        }
        match (time::parse(&a.created_at), time::parse(&b.created_at)) {
            (Some(x), Some(y)) => (y - x).num_seconds().abs() < 300,
            _ => false,
        }
    }

    /// Starts a new day compared with the one before it.
    pub fn new_day(&self, prev: Option<&Row>) -> bool {
        let day = |r: &Row| time::parse(&r.m.created_at).map(|t| t.date_naive());
        prev.is_none_or(|p| day(p) != day(self))
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

pub struct Timeline {
    pub rows: Vec<Row>,
    pub more_before: bool,
    pub loaded: bool,
    /// Older messages are on their way.
    pub loading_older: bool,
    /// Loaded around a message jumped to: newer ones are on the server, not
    /// here yet, and are loaded on reaching the bottom.
    pub more_after: bool,
    pub loading_newer: bool,
    /// Which load this is: a fetch for an earlier one is dropped.
    pub token: u64,
    /// The last message read before the conversation was opened: the "New"
    /// line goes above the first after it, from someone else.
    pub read_up_to: Option<i64>,
    pub list: ListState,
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            more_before: false,
            loaded: false,
            loading_older: false,
            more_after: false,
            loading_newer: false,
            token: NEXT.fetch_add(1, Ordering::Relaxed),
            read_up_to: None,
            list: ListState::new(0, ListAlignment::Bottom, px(600.)),
        }
    }

    pub fn replace(&mut self, rows: Vec<Row>, more_before: bool) {
        self.rows = rows;
        self.more_before = more_before;
        self.loaded = true;
        self.list.reset(self.rows.len());
    }

    /// Older messages, put above the ones here, keeping what is on screen
    /// where it was.
    pub fn prepend(&mut self, older: Vec<Row>, more_before: bool) {
        self.more_before = more_before;
        self.loading_older = false;
        let older: Vec<Row> = older.into_iter().filter(|r| self.rows.first().is_none_or(|f| r.m.id < f.m.id)).collect();
        let n = older.len();
        if n == 0 {
            return;
        }
        let top = self.list.logical_scroll_top();
        self.rows.splice(0..0, older);
        // The first row of before is measured again: it may now continue
        // the one above it, or lose its day divider.
        let old = usize::from(self.rows.len() > n);
        self.list.splice(0..old, n + old);
        self.list.scroll_to(ListOffset { item_ix: top.item_ix + n, offset_in_item: top.offset_in_item });
    }

    /// Newer messages, put below the ones here.
    pub fn append(&mut self, newer: Vec<Row>, more_after: bool) {
        self.more_after = false;
        self.loading_newer = false;
        for row in newer {
            self.put(row, false);
        }
        self.more_after = more_after;
    }

    /// Where the "New" line goes: the first message after `read_up_to`
    /// that someone else wrote.
    pub fn first_new(&self, me: i64) -> Option<i64> {
        let read = self.read_up_to?;
        self.rows.iter().find(|r| r.m.id > read && r.m.user_id != Some(me) && r.m.kind != "system").map(|r| r.m.id)
    }

    /// Adds a message, or replaces the copy already here. A new one past
    /// the end waits while newer messages are still on the server.
    pub fn upsert(&mut self, row: Row) {
        self.put(row, true);
    }

    /// `upsert`; one `live` that lands at the end notes when, to ease in.
    fn put(&mut self, mut row: Row, live: bool) {
        if self.more_after && self.rows.last().is_some_and(|r| r.m.id < row.m.id) {
            return;
        }
        if let Some(i) = self.rows.iter().position(|r| r.m.id == row.m.id) {
            row.arrived = self.rows[i].arrived;
            self.rows[i] = row;
            self.list.splice(i..i + 1, 1);
            // The row after may now continue it, or not.
            if i + 1 < self.rows.len() {
                self.list.splice(i + 1..i + 2, 1);
            }
            return;
        }
        let at = self.rows.iter().position(|r| r.m.id > row.m.id).unwrap_or(self.rows.len());
        if live && at == self.rows.len() {
            row.arrived = Some(Instant::now());
        }
        self.rows.insert(at, row);
        // The row before is measured again: it may have been the last, with
        // the list's bottom padding, or now be continued by this one.
        let from = at.saturating_sub(1);
        self.list.splice(from..at, at - from + 1);
    }

    /// Changes a message in place, as an event says (a reaction).
    pub fn update(&mut self, id: i64, f: impl FnOnce(&mut Message)) {
        if let Some(i) = self.rows.iter().position(|r| r.m.id == id) {
            f(&mut self.rows[i].m);
            self.list.splice(i..i + 1, 1);
        }
    }

    pub fn locked_messages(&self) -> Vec<Message> {
        self.rows.iter().filter(|r| r.body == Body::Locked).map(|r| r.m.clone()).collect()
    }
}
