//! A conversation's messages, oldest first, in a list that draws only what
//! is on screen and keeps to the bottom as new ones arrive.

use std::collections::HashMap;
use std::sync::Arc;

use flaq_core::conversation::Body;
use flaq_core::markup::{Block, parse};
use flaq_core::models::Message;
use flaq_core::uploads::thumb_bytes;
use gpui_kit::{Image, ImageFormat, ListAlignment, ListState, px};

use crate::time;

pub struct Row {
    pub m: Message,
    pub body: Body,
    pub blocks: Vec<Block>,
    /// Each file's preview, by file id, from its `data:` URL.
    pub thumbs: HashMap<i64, Arc<Image>>,
}

impl Row {
    pub fn new(m: Message, body: Body) -> Self {
        let (blocks, thumbs) = match &body {
            Body::Text { text, files, .. } => {
                let thumbs = files
                    .iter()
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
                (parse(text), thumbs)
            }
            _ => (Vec::new(), HashMap::new()),
        };
        Self { m, body, blocks, thumbs }
    }

    /// Follows the one before it closely enough to drop the name and face.
    pub fn continues(&self, prev: Option<&Row>) -> bool {
        let Some(prev) = prev else { return false };
        let (a, b) = (&prev.m, &self.m);
        if a.user_id != b.user_id || a.kind == "system" || b.kind == "system" || a.deleted {
            return false;
        }
        if a.broadcast || b.broadcast || b.pinned {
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

pub struct Timeline {
    pub rows: Vec<Row>,
    pub more_before: bool,
    pub loaded: bool,
    pub list: ListState,
}

impl Timeline {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            more_before: false,
            loaded: false,
            list: ListState::new(0, ListAlignment::Bottom, px(600.)),
        }
    }

    pub fn replace(&mut self, rows: Vec<Row>, more_before: bool) {
        self.rows = rows;
        self.more_before = more_before;
        self.loaded = true;
        self.list.reset(self.rows.len());
    }

    /// Adds a message, or replaces the copy already here.
    pub fn upsert(&mut self, row: Row) {
        if let Some(i) = self.rows.iter().position(|r| r.m.id == row.m.id) {
            self.rows[i] = row;
            self.list.splice(i..i + 1, 1);
            // The row after may now continue it, or not.
            if i + 1 < self.rows.len() {
                self.list.splice(i + 1..i + 2, 1);
            }
            return;
        }
        let at = self.rows.iter().position(|r| r.m.id > row.m.id).unwrap_or(self.rows.len());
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
