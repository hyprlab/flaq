//! The lists across conversations (docs/API.md, "Lists and search"): the
//! threads you follow, your activity (mentions of you and reactions to your
//! messages) and what you saved, as one shape for an app to draw.

use serde::Deserialize;

use crate::api::{ApiResult, Client};
use crate::models::Message;

/// Why a message is on the list.
#[derive(Clone, Debug)]
pub enum Why {
    Saved,
    Mention,
    Reaction {
        emoji: String,
        user_id: i64,
    },
    /// A followed thread, and how many replies you haven't read.
    Thread {
        unread: i64,
    },
    /// A search found it.
    Found,
}

/// One entry: the message, and for a thread its latest replies after it.
#[derive(Clone, Debug)]
pub struct Item {
    pub why: Why,
    pub at: String,
    pub messages: Vec<Message>,
}

#[derive(Deserialize)]
struct Saved {
    items: Vec<SavedItem>,
}

#[derive(Deserialize)]
struct SavedItem {
    saved_at: String,
    message: Message,
}

pub async fn saved(client: &Client) -> ApiResult<Vec<Item>> {
    let reply: Saved = client.get("/api/v1/saved").await?;
    Ok(reply.items.into_iter().map(|i| Item { why: Why::Saved, at: i.saved_at, messages: vec![i.message] }).collect())
}

#[derive(Deserialize)]
struct Activity {
    items: Vec<ActivityItem>,
}

#[derive(Deserialize)]
struct ActivityItem {
    kind: String,
    at: String,
    #[serde(default)]
    emoji: String,
    #[serde(default)]
    user_id: i64,
    message: Message,
}

pub async fn activity(client: &Client) -> ApiResult<Vec<Item>> {
    let reply: Activity = client.get("/api/v1/activity").await?;
    Ok(reply
        .items
        .into_iter()
        .map(|i| {
            let why = match i.kind.as_str() {
                "reaction" => Why::Reaction { emoji: i.emoji, user_id: i.user_id },
                _ => Why::Mention,
            };
            Item { why, at: i.at, messages: vec![i.message] }
        })
        .collect())
}

#[derive(Deserialize)]
struct Threads {
    threads: Vec<Thread>,
}

#[derive(Deserialize)]
struct Thread {
    root: Message,
    replies: Vec<Message>,
    unread: i64,
}

pub async fn threads(client: &Client) -> ApiResult<Vec<Item>> {
    let reply: Threads = client.get("/api/v1/threads").await?;
    Ok(reply
        .threads
        .into_iter()
        .map(|t| {
            let at = t.replies.last().unwrap_or(&t.root).created_at.clone();
            let mut messages = vec![t.root];
            messages.extend(t.replies);
            Item { why: Why::Thread { unread: t.unread }, at, messages }
        })
        .collect())
}
