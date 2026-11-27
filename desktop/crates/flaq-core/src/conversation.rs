//! Messages as the app shows them: opened where the keys allow, and sent
//! sealed with the facts the server needs beside them (docs/API.md#messages).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::keyring::Keyring;
use crate::message::{Sender, open, seal};
use crate::models::{Conversation, Message, MessagePage};
use crate::outgoing::{Names, mentions_of, normalize};
use crate::search::index_tokens;

/// What a message says, once this app has tried to open it.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text {
        text: String,
        me: bool,
    },
    /// A system line: "joined", "renamed the channel to #x".
    System(String),
    /// No key for it yet; it opens when a member's app shares one.
    Locked,
    /// The signature or ciphertext doesn't check out: never shown.
    Broken,
    Deleted,
}

pub async fn open_body(keyring: &Keyring, m: &Message) -> Body {
    if m.deleted {
        return Body::Deleted;
    }
    let Some(cipher) = &m.cipher else { return Body::System(m.text.clone()) };
    let Some(keys) = keyring.keys_for(m.conversation_id, cipher.epoch).await else { return Body::Locked };
    let sender = m.user_id.unwrap_or_default();
    let Ok(them) = keyring.identity_of(sender, cipher.kv).await else { return Body::Broken };
    match open(cipher, &keys, m.conversation_id, sender, &them.signing_key) {
        Ok(payload) => {
            Body::Text { text: payload["text"].as_str().unwrap_or_default().to_owned(), me: payload["kind"] == "me" }
        }
        Err(_) => Body::Broken,
    }
}

pub async fn open_all(keyring: &Keyring, messages: &[Message]) -> Vec<Body> {
    let mut out = Vec::with_capacity(messages.len());
    for m in messages {
        out.push(open_body(keyring, m).await);
    }
    out
}

pub async fn latest(client: &Client, conv_id: i64) -> ApiResult<MessagePage> {
    client.get(&format!("/api/v1/conversations/{conv_id}/messages?limit=50")).await
}

pub async fn before(client: &Client, conv_id: i64, before: i64) -> ApiResult<MessagePage> {
    client.get(&format!("/api/v1/conversations/{conv_id}/messages?limit=50&before={before}")).await
}

#[derive(Deserialize)]
struct Posted {
    message: Message,
}

async fn post_once(
    client: &Client,
    keyring: &Arc<Keyring>,
    conv_id: i64,
    text: &str,
    local_id: &str,
) -> ApiResult<Message> {
    let (epoch, keys) = keyring.send_key(conv_id).await?;
    let me = Sender { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    let cipher = seal(&json!({"text": text, "kind": "text", "files": []}), &keys, conv_id, epoch, &me);
    let (mentions, mention_all) = mentions_of(text);
    let body: Value = json!({
        "cipher": cipher,
        "mentions": mentions,
        "mention_all": mention_all,
        "tokens": index_tokens(text, &keys.search),
        "thread_id": null,
        "broadcast": false,
        "file_ids": [],
        "local_id": local_id,
    });
    let posted: Posted = client.post(&format!("/api/v1/conversations/{conv_id}/messages"), &body).await?;
    Ok(posted.message)
}

/// Seals and sends; sealing again once if the epoch changed meanwhile (409).
pub async fn send(
    client: &Client,
    keyring: &Arc<Keyring>,
    conv_id: i64,
    typed: &str,
    names: &Names<'_>,
    local_id: &str,
) -> ApiResult<Message> {
    let text = normalize(typed, names);
    match post_once(client, keyring, conv_id, &text, local_id).await {
        Err(err) if err.is(409) => {
            keyring.forget_epoch(conv_id);
            post_once(client, keyring, conv_id, &text, local_id).await
        }
        other => other,
    }
}

#[derive(Deserialize)]
struct Reply {
    conversation: Conversation,
}

/// POSTs to a route that answers with a conversation: a new channel or
/// direct message, or joining one.
pub async fn post(client: &Client, path: &str, body: &Value) -> ApiResult<Conversation> {
    Ok(client.call::<Reply>(Method::POST, path, Some(body)).await?.conversation)
}

/// Every public channel and the private ones you're in, with member counts.
pub async fn browse(client: &Client) -> ApiResult<Vec<Conversation>> {
    #[derive(Deserialize)]
    struct Channels {
        channels: Vec<Conversation>,
    }
    Ok(client.get::<Channels>("/api/v1/channels").await?.channels)
}
