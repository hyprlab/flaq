//! Forwarding, as Discord does it: a message said again in another
//! conversation, sealed under that conversation's keys, marked with where it
//! came from, and mentioning no one. Its files and its previews' pictures
//! are uploaded again under new keys, since a file belongs to one message
//! and its key reaches only that conversation's members.

use serde::{Deserialize, Serialize};

use crate::api::{ApiError, ApiResult, Client};
use crate::conversation::{Body, Outgoing};
use crate::models::{FileEntry, Message};
use crate::uploads::{download, upload};

/// Where a forwarded message came from: its conversation and message, for
/// those who may see it to jump there, and when it was first said.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Forward {
    pub conversation_id: i64,
    pub message_id: i64,
    pub at: String,
}

async fn copy(client: &Client, f: &FileEntry) -> ApiResult<FileEntry> {
    let data = download(client, f).await?;
    let copied = upload(client, data, &f.name).await?;
    Ok(FileEntry { mime: f.mime.clone(), spoiler: f.spoiler, alt: f.alt.clone(), ..copied })
}

/// The message `m`, which says `body`, ready to send elsewhere.
pub async fn outgoing(client: &Client, m: &Message, body: &Body) -> ApiResult<Outgoing> {
    let Body::Text { text, files, fmt, embeds, sticker, poll: None, .. } = body else {
        return Err(ApiError::new(tr!("This message can't be forwarded.")));
    };
    let mut copies = Vec::with_capacity(files.len());
    for f in files {
        copies.push(copy(client, f).await?);
    }
    let mut previews = embeds.clone();
    for e in &mut previews {
        if let Some(image) = e.image.take() {
            e.image = copy(client, &image).await.ok();
        }
    }
    let from = Forward { conversation_id: m.conversation_id, message_id: m.id, at: m.created_at.clone() };
    Ok(Outgoing {
        text: text.clone(),
        files: copies,
        embeds: previews,
        forward: Some(from),
        fmt: Some(*fmt),
        sticker: sticker.clone(),
        ..Outgoing::default()
    })
}
