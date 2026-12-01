//! Threads as Discord has them (docs/API.md#messages): a name, sealed like a
//! message with `kind: "thread"` by whoever gives it; archiving; a channel's
//! list of threads; and in a forum or media channel, posts with a title and
//! tags, and the forum's tags.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::conversation::{Extras, Outgoing, sealed};
use crate::keyring::Keyring;
use crate::message::{Cipher, Sender, open, seal};
use crate::models::{ForumTag, Message};
use crate::outgoing::{Names, normalize};

/// A name sealed under the conversation's current epoch, as a thread's.
async fn seal_name(keyring: &Arc<Keyring>, conv_id: i64, name: &str) -> ApiResult<Cipher> {
    let (epoch, keys) = keyring.send_key(conv_id).await?;
    let me = Sender { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    Ok(seal(&json!({"text": name, "kind": "thread", "files": []}), &keys, conv_id, epoch, &me))
}

/// A thread's name, opened and checked against whoever gave it; None when
/// it has none, or it can't be opened yet.
pub async fn name_of(keyring: &Keyring, m: &Message) -> Option<String> {
    let thread = m.thread.as_ref()?;
    let (cipher, by) = (thread.name.as_ref()?, thread.by?);
    let keys = keyring.keys_for(m.conversation_id, cipher.epoch).await?;
    let them = keyring.identity_of(by, cipher.kv).await.ok()?;
    let payload = open(cipher, &keys, m.conversation_id, by, &them.signing_key).ok()?;
    (payload["kind"] == "thread").then(|| payload["text"].as_str().unwrap_or_default().to_owned())
}

/// Names the thread `root` starts, or renames it.
pub async fn name(client: &Client, keyring: &Arc<Keyring>, root: &Message, name: &str) -> ApiResult<()> {
    let cipher = seal_name(keyring, root.conversation_id, name).await?;
    let path = format!("/api/v1/messages/{}/thread", root.id);
    client.act(Method::POST, &path, Some(&json!({"cipher": cipher}))).await
}

/// `{archived, archive_after, tag_ids}`, any of them.
pub async fn change(client: &Client, root_id: i64, body: &Value) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/messages/{root_id}/thread"), Some(body)).await
}

#[derive(Deserialize)]
struct Listing {
    messages: Vec<Message>,
}

/// A channel's threads, or a forum's posts, the most recently active first.
pub async fn list(client: &Client, conv_id: i64, archived: bool) -> ApiResult<Vec<Message>> {
    let path = format!("/api/v1/conversations/{conv_id}/threads{}", if archived { "?archived=1" } else { "" });
    Ok(client.get::<Listing>(&path).await?.messages)
}

/// A new post in a forum: its title, its first message, and its tags.
pub async fn post(
    client: &Client,
    keyring: &Arc<Keyring>,
    conv_id: i64,
    title: &str,
    typed: &Outgoing,
    names: &Names<'_>,
    tag_ids: &[i64],
) -> ApiResult<Message> {
    #[derive(Deserialize)]
    struct Posted {
        message: Message,
    }
    let text = normalize(&typed.text, names);
    let mut body = sealed(keyring, conv_id, &text, Extras::new(&typed.files, &typed.embeds)).await?;
    body["thread_name"] = json!(seal_name(keyring, conv_id, title).await?);
    body["tag_ids"] = json!(tag_ids);
    body["file_ids"] = json!(typed.files.iter().map(|f| f.id).collect::<Vec<_>>());
    let posted: Posted = client.post(&format!("/api/v1/conversations/{conv_id}/messages"), &body).await?;
    Ok(posted.message)
}

/// A forum's tags, in order; one with id 0 is new.
pub async fn set_tags(client: &Client, conv_id: i64, tags: &[ForumTag]) -> ApiResult<()> {
    let tags: Vec<Value> =
        tags.iter().map(|t| if t.id == 0 { json!({"name": t.name, "emoji": t.emoji}) } else { json!(t) }).collect();
    client.act(Method::PUT, &format!("/api/v1/conversations/{conv_id}/tags"), Some(&json!({"tags": tags}))).await
}
