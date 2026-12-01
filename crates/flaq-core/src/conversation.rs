//! Messages as the app shows them: opened where the keys allow, and sent
//! sealed with the facts the server needs beside them (docs/API.md#messages).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::keyring::Keyring;
use crate::message::{Sender, open, seal};
use crate::models::{Conversation, FileEntry, Message, MessagePage, ThreadPage};
use crate::outgoing::{Names, mentions_of, normalize};
use crate::search::index_tokens;

/// What a message says, once this app has tried to open it.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Text {
        text: String,
        me: bool,
        files: Vec<FileEntry>,
        /// Which rules the text follows: 1, Flaq's first (markup.rs), or 2,
        /// Discord's (markdown.rs).
        fmt: u8,
        /// A poll's question and answers.
        poll: Option<PollText>,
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
        Ok(payload) => Body::Text {
            text: payload["text"].as_str().unwrap_or_default().to_owned(),
            me: payload["kind"] == "me",
            files: serde_json::from_value(payload["files"].clone()).unwrap_or_default(),
            fmt: payload["fmt"].as_u64().map_or(1, |f| f.min(2) as u8),
            poll: serde_json::from_value(payload["poll"].clone()).ok(),
        },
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

/// Where a message goes: the conversation itself, or a thread in it, and
/// then also to the conversation when `broadcast`; and the message it
/// answers inline, if any, with its author to mention (Discord's ping).
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    pub thread: Option<i64>,
    pub broadcast: bool,
    pub reply_to: Option<i64>,
    pub ping: Option<i64>,
}

/// What a message says: its text as typed, and the files it carries, already
/// uploaded (uploads::upload).
#[derive(Clone, Debug, Default)]
pub struct Outgoing {
    pub text: String,
    pub files: Vec<FileEntry>,
    /// People it mentions beyond those its text names: a role's holders.
    pub mentions: Vec<i64>,
    pub poll: Option<PollDraft>,
}

/// A poll's words, sealed in its message.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, Deserialize)]
#[serde(default)]
pub struct PollText {
    pub question: String,
    pub answers: Vec<String>,
}

/// A new poll: its words, whether several answers may be chosen, and how
/// many hours it runs (1, 4, 8, 24, 72 or 168).
#[derive(Clone, Debug, Default)]
pub struct PollDraft {
    pub text: PollText,
    pub multi: bool,
    pub hours: i64,
}

/// The rules new messages' text follows: Discord's (markdown.rs).
pub const FMT: u8 = 2;

/// Blocks from a message's text, by the rules it was written to.
pub fn blocks(text: &str, fmt: u8) -> Vec<crate::markup::Block> {
    if fmt >= 2 { crate::markdown::parse(text) } else { crate::markup::parse(text) }
}

/// The cipher and the facts beside it that a new message and an edit share.
pub(crate) async fn sealed(
    keyring: &Arc<Keyring>,
    conv_id: i64,
    text: &str,
    files: &[FileEntry],
    fmt: u8,
    poll: Option<&PollText>,
) -> ApiResult<Value> {
    let (epoch, keys) = keyring.send_key(conv_id).await?;
    let me = Sender { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    let mut payload = json!({"text": text, "kind": "text", "files": files});
    if fmt >= 2 {
        payload["fmt"] = json!(fmt);
    }
    if let Some(poll) = poll {
        payload["poll"] = json!(poll);
    }
    let cipher = seal(&payload, &keys, conv_id, epoch, &me);
    let (mentions, mention_all) = mentions_of(text);
    Ok(json!({
        "cipher": cipher,
        "mentions": mentions,
        "mention_all": mention_all,
        "tokens": index_tokens(text, &keys.search),
    }))
}

async fn post_once(
    client: &Client,
    keyring: &Arc<Keyring>,
    conv_id: i64,
    out: &Outgoing,
    place: Place,
    local_id: &str,
) -> ApiResult<Message> {
    let mut body = sealed(keyring, conv_id, &out.text, &out.files, FMT, out.poll.as_ref().map(|p| &p.text)).await?;
    if let Some(poll) = &out.poll {
        body["poll"] = json!({"answers": poll.text.answers.len(), "multi": poll.multi, "hours": poll.hours});
    }
    body["thread_id"] = json!(place.thread);
    body["broadcast"] = json!(place.broadcast && place.thread.is_some());
    body["reply_to"] = json!(place.reply_to);
    if let Some(list) = body["mentions"].as_array_mut() {
        for id in &out.mentions {
            if !list.iter().any(|m| m.as_i64() == Some(*id)) {
                list.push(json!(id));
            }
        }
    }
    if let (Some(author), Some(list)) = (place.ping, body["mentions"].as_array_mut())
        && !list.iter().any(|m| m.as_i64() == Some(author))
    {
        list.push(json!(author));
    }
    body["file_ids"] = json!(out.files.iter().map(|f| f.id).collect::<Vec<_>>());
    body["local_id"] = json!(local_id);
    let posted: Posted = client.post(&format!("/api/v1/conversations/{conv_id}/messages"), &body).await?;
    Ok(posted.message)
}

/// Seals and sends; sealing again once if the epoch changed meanwhile (409).
pub async fn send(
    client: &Client,
    keyring: &Arc<Keyring>,
    conv_id: i64,
    typed: &Outgoing,
    names: &Names<'_>,
    place: Place,
    local_id: &str,
) -> ApiResult<Message> {
    let out = Outgoing { text: normalize(&typed.text, names), ..typed.clone() };
    match post_once(client, keyring, conv_id, &out, place, local_id).await {
        Err(err) if err.is(409) => {
            keyring.forget_epoch(conv_id);
            post_once(client, keyring, conv_id, &out, place, local_id).await
        }
        other => other,
    }
}

/// Your own message, said again: sealed afresh under the current epoch,
/// with the files it carried.
pub async fn edit(
    client: &Client,
    keyring: &Arc<Keyring>,
    m: &Message,
    typed: &str,
    files: &[FileEntry],
    names: &Names<'_>,
    fmt: u8,
) -> ApiResult<()> {
    let text = normalize(typed, names);
    let body = sealed(keyring, m.conversation_id, &text, files, fmt, None).await?;
    client.act(Method::PATCH, &format!("/api/v1/messages/{}", m.id), Some(&body)).await
}

/// Your vote on a poll: the answers chosen, or none to take it back.
pub async fn vote(client: &Client, message_id: i64, answers: &[i64]) -> ApiResult<()> {
    let body = json!({"answers": answers});
    client.act(Method::PUT, &format!("/api/v1/messages/{message_id}/votes"), Some(&body)).await
}

pub async fn end_poll(client: &Client, message_id: i64) -> ApiResult<()> {
    client.act(Method::POST, &format!("/api/v1/messages/{message_id}/poll/end"), None).await
}

/// Your own message, or any as an admin.
pub async fn delete(client: &Client, message_id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/messages/{message_id}"), None).await
}

/// Adds or takes back your reaction: `emoji` is the character, or `:name:`.
pub async fn react(client: &Client, message_id: i64, emoji: &str, on: bool) -> ApiResult<()> {
    let method = if on { Method::POST } else { Method::DELETE };
    let body = json!({"emoji": emoji});
    client.act(method, &format!("/api/v1/messages/{message_id}/reactions"), Some(&body)).await
}

/// A page of search results (POST /api/v1/search).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Found {
    pub messages: Vec<Message>,
    pub more: bool,
    pub page: i64,
    pub conversations: Vec<Conversation>,
}

/// The server allows this many hashes for one word.
const MOST_KEYS: usize = 5000;

/// Searches for `typed` (docs/API.md#lists-and-search): each word as its
/// hashes under every epoch this app holds, so the server never sees it.
pub async fn search(client: &Client, keyring: &Keyring, typed: &str, page: i64) -> ApiResult<Found> {
    let parsed = crate::search::parse_query(typed);
    let mut keys = Vec::new();
    for (conv, epoch) in keyring.held_epochs().into_iter().take(MOST_KEYS) {
        if let Some(k) = keyring.keys_for(conv, epoch).await {
            keys.push(k.search);
        }
    }
    let groups = |words: &[String]| -> Vec<Vec<String>> {
        words.iter().take(10).map(|w| crate::search::group(w, &keys)).collect()
    };
    let link: Vec<String> = if parsed.link {
        ["http", "www"].iter().flat_map(|w| crate::search::group(w, &keys)).collect()
    } else {
        Vec::new()
    };
    let body = json!({
        "q": parsed.q,
        "words": groups(&parsed.words),
        "exclude": groups(&parsed.exclude),
        "link": link,
        "page": page,
    });
    client.post("/api/v1/search", &body).await
}

/// A thread: its root and every reply, oldest first.
pub async fn replies(client: &Client, root_id: i64) -> ApiResult<ThreadPage> {
    client.get(&format!("/api/v1/messages/{root_id}/replies")).await
}

/// The thread is read up to `message_id`, and followed or not.
pub async fn thread_read(client: &Client, root_id: i64, message_id: i64) -> ApiResult<()> {
    let body = json!({"message_id": message_id});
    client.act(Method::POST, &format!("/api/v1/messages/{root_id}/thread/read"), Some(&body)).await
}

pub async fn follow(client: &Client, root_id: i64, following: bool) -> ApiResult<()> {
    let body = json!({"following": following});
    client.act(Method::POST, &format!("/api/v1/messages/{root_id}/follow"), Some(&body)).await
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
