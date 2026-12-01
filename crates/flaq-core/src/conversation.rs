//! Messages as the app shows them: opened where the keys allow, and sent
//! sealed with the facts the server needs beside them (docs/API.md#messages).

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiResult, Client, Method};
use crate::embeds::Embed;
use crate::forward::Forward;
use crate::keyring::Keyring;
use crate::message::{Cipher, Sender, open, seal};
use crate::models::{Conversation, FileEntry, Message, MessagePage, ThreadPage};
use crate::outgoing::{Names, mentions_of, normalize};
use crate::search::index_tokens;
use crate::stickers::StickerRef;

/// What a message says, once this app has tried to open it.
#[derive(Clone, Debug, PartialEq)]
// Text is what nearly every row holds, so boxing it would only add a step.
#[allow(clippy::large_enum_variant)]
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
        /// Link previews, made by the sender's app (embeds.rs).
        embeds: Vec<Embed>,
        /// Where it was forwarded from (forward.rs).
        forward: Option<Forward>,
        /// The sticker it sends (stickers.rs).
        sticker: Option<StickerRef>,
        /// A command for a bot, or a press on its button (bots.rs).
        interaction: Option<Box<crate::bots::Interaction>>,
        /// A bot's buttons.
        components: Vec<crate::bots::Component>,
    },
    /// A system line: "joined", "renamed the channel to #x".
    System(String),
    /// No key for it yet; it opens when a member's app shares one.
    Locked,
    /// The signature or ciphertext doesn't check out: never shown.
    Broken,
    Deleted,
}

impl Body {
    /// The files a message shows: those it carries, then its link previews'
    /// pictures.
    pub fn files(&self) -> Vec<&FileEntry> {
        match self {
            Body::Text { files, embeds, .. } => {
                files.iter().chain(embeds.iter().filter_map(|e| e.image.as_ref())).collect()
            }
            _ => Vec::new(),
        }
    }
}

pub async fn open_body(keyring: &Keyring, m: &Message) -> Body {
    if m.deleted {
        return Body::Deleted;
    }
    if m.kind == "webhook" && m.cipher.is_none() {
        return webhook_said(keyring, m).map_or(Body::Locked, |said| webhook_body(&said));
    }
    let Some(cipher) = &m.cipher else { return Body::System(m.text.clone()) };
    // A webhook's message is signed by the member whose app sealed it.
    let sender = m.user_id.or(m.sealed_by).unwrap_or_default();
    let Some(payload) = open_sealed(keyring, m.conversation_id, sender, cipher).await else {
        return if keyring.keys_for(m.conversation_id, cipher.epoch).await.is_none() {
            Body::Locked
        } else {
            Body::Broken
        };
    };
    let mut body = body_of(&payload);
    if let (Some(extra), Body::Text { embeds, .. }) = (&m.embed_cipher, &mut body)
        && let Some(sealed) = open_sealed(keyring, m.conversation_id, sender, extra).await
        && sealed["for"].as_i64() == Some(m.id)
    {
        *embeds = serde_json::from_value(sealed["embeds"].clone()).unwrap_or_default();
    }
    body
}

/// A cipher opened and checked, by its sender's key.
async fn open_sealed(keyring: &Keyring, conv_id: i64, sender: i64, cipher: &Cipher) -> Option<Value> {
    let keys = keyring.keys_for(conv_id, cipher.epoch).await?;
    let them = keyring.identity_of(sender, cipher.kv).await.ok()?;
    open(cipher, &keys, conv_id, sender, &them.signing_key).ok()
}

fn body_of(payload: &Value) -> Body {
    Body::Text {
        text: payload["text"].as_str().unwrap_or_default().to_owned(),
        me: payload["kind"] == "me",
        files: serde_json::from_value(payload["files"].clone()).unwrap_or_default(),
        fmt: payload["fmt"].as_u64().map_or(1, |f| f.min(2) as u8),
        poll: serde_json::from_value(payload["poll"].clone()).ok(),
        embeds: serde_json::from_value(payload["embeds"].clone()).unwrap_or_default(),
        forward: serde_json::from_value(payload["forward"].clone()).ok(),
        sticker: serde_json::from_value(payload["sticker"].clone()).ok(),
        interaction: serde_json::from_value(payload["interaction"].clone()).ok().map(Box::new),
        components: serde_json::from_value(payload["components"].clone()).unwrap_or_default(),
    }
}

/// A message's link previews, sealed apart after it was sent (docs/ENCRYPTION.md#messages):
/// they neither hold it up nor mark it edited. An empty list stands over
/// any the message itself carried.
pub async fn set_previews(client: &Client, keyring: &Arc<Keyring>, m: &Message, embeds: &[Embed]) -> ApiResult<()> {
    let (epoch, keys) = keyring.send_key(m.conversation_id).await?;
    let me = Sender { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    let payload = json!({ "for": m.id, "embeds": embeds });
    let cipher = seal(&payload, &keys, m.conversation_id, epoch, &me);
    let body = json!({ "cipher": cipher, "embed_file_ids": embed_file_ids(embeds) });
    client.act(Method::PUT, &format!("/api/v1/messages/{}/embeds", m.id), Some(&body)).await
}

/// A webhook's message the server sealed for its members, or one from before
/// that came in plain, sealed again by this app as a message of its own: the
/// server then drops its copy (docs/API.md#webhooks).
pub async fn seal_webhook(client: &Client, keyring: &Arc<Keyring>, m: &Message) -> ApiResult<()> {
    let Some(said) = webhook_said(keyring, m) else { return Ok(()) };
    let Body::Text { text, embeds, .. } = webhook_body(&said) else { return Ok(()) };
    let extras = Extras::new(&[], &embeds);
    let body = sealed(keyring, m.conversation_id, &text, extras).await?;
    let send = json!({ "cipher": body["cipher"], "tokens": body["tokens"] });
    client.act(Method::POST, &format!("/api/v1/messages/{}/seal", m.id), Some(&send)).await
}

/// Whether a webhook's message the server sealed lacks this reader's key:
/// an event carries none, so the message is fetched again for it.
pub fn webhook_needs_key(keyring: &Keyring, m: &Message) -> bool {
    m.kind == "webhook"
        && m.cipher.is_none()
        && m.webhook.as_ref().is_some_and(|w| w.get("sealed").is_some())
        && m.webhook_key.as_ref().is_none_or(|k| k.for_id != Some(keyring.user_id))
}

/// One message, as the server shows it to this reader.
pub async fn message(client: &Client, id: i64) -> ApiResult<Message> {
    Ok(client.get::<Posted>(&format!("/api/v1/messages/{id}")).await?.message)
}

/// What a webhook said, from the server's sealing with this reader's key,
/// or as it came in plain before sealing; None while the key is missing.
fn webhook_said(keyring: &Keyring, m: &Message) -> Option<Value> {
    let hook = m.webhook.as_ref()?;
    let Some(sealed) = hook.get("sealed") else {
        return hook.get("content").is_some().then(|| hook.clone());
    };
    let key = m.webhook_key.as_ref().filter(|k| k.for_id == Some(keyring.user_id))?;
    let sealed: crate::webhook::Sealed = serde_json::from_value(sealed.clone()).ok()?;
    crate::webhook::open(&sealed, key, m.conversation_id, m.id, keyring.user_id, keyring.identity()).ok()
}

/// A webhook's message, from what it said (docs/API.md#webhooks).
fn webhook_body(said: &Value) -> Body {
    Body::Text {
        text: said["content"].as_str().unwrap_or_default().to_owned(),
        me: false,
        files: Vec::new(),
        fmt: FMT,
        poll: None,
        embeds: serde_json::from_value(said["embeds"].clone()).unwrap_or_default(),
        forward: None,
        sticker: None,
        interaction: None,
        components: Vec::new(),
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
    /// Its link previews, made before sending (embeds::make).
    pub embeds: Vec<Embed>,
    /// Forwarded (forward.rs): where from, and the rules its text was
    /// written to, which it keeps; it mentions no one.
    pub forward: Option<Forward>,
    pub fmt: Option<u8>,
    pub sticker: Option<StickerRef>,
    /// A command for a bot, or a press on its button, sealed with it.
    pub interaction: Option<crate::bots::Interaction>,
    /// Seen only by this person and you: a press goes to its bot alone.
    pub visible_to: Option<i64>,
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

/// What a message seals beside its text.
#[derive(Clone, Copy)]
pub(crate) struct Extras<'a> {
    pub files: &'a [FileEntry],
    pub fmt: u8,
    pub poll: Option<&'a PollText>,
    pub embeds: &'a [Embed],
    pub forward: Option<&'a Forward>,
    pub sticker: Option<&'a StickerRef>,
    pub interaction: Option<&'a crate::bots::Interaction>,
}

impl<'a> Extras<'a> {
    pub fn new(files: &'a [FileEntry], embeds: &'a [Embed]) -> Self {
        Self { files, fmt: FMT, poll: None, embeds, forward: None, sticker: None, interaction: None }
    }
}

/// The ids of previews' pictures, which the server attaches under Embed Links.
fn embed_file_ids(embeds: &[Embed]) -> Vec<i64> {
    embeds.iter().filter_map(|e| e.image.as_ref().map(|f| f.id)).collect()
}

/// The cipher and the facts beside it that a new message and an edit share.
pub(crate) async fn sealed(keyring: &Arc<Keyring>, conv_id: i64, text: &str, extras: Extras<'_>) -> ApiResult<Value> {
    let (epoch, keys) = keyring.send_key(conv_id).await?;
    let me = Sender { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    let mut payload = json!({"text": text, "kind": "text", "files": extras.files});
    if extras.fmt >= 2 {
        payload["fmt"] = json!(extras.fmt);
    }
    if let Some(poll) = extras.poll {
        payload["poll"] = json!(poll);
    }
    if !extras.embeds.is_empty() {
        payload["embeds"] = json!(extras.embeds);
    }
    if let Some(forward) = extras.forward {
        payload["forward"] = json!(forward);
    }
    if let Some(sticker) = extras.sticker {
        payload["sticker"] = json!(sticker);
    }
    if let Some(interaction) = extras.interaction {
        payload["interaction"] = json!(interaction);
    }
    let cipher = seal(&payload, &keys, conv_id, epoch, &me);
    let (mentions, mention_all) = mentions_of(text);
    Ok(json!({
        "cipher": cipher,
        "mentions": mentions,
        "mention_all": mention_all,
        "tokens": index_tokens(text, &keys.search),
        "embed_file_ids": embed_file_ids(extras.embeds),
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
    let extras = Extras {
        poll: out.poll.as_ref().map(|p| &p.text),
        fmt: out.fmt.unwrap_or(FMT),
        forward: out.forward.as_ref(),
        sticker: out.sticker.as_ref(),
        interaction: out.interaction.as_ref(),
        ..Extras::new(&out.files, &out.embeds)
    };
    let mut body = sealed(keyring, conv_id, &out.text, extras).await?;
    if out.forward.is_some() {
        (body["mentions"], body["mention_all"]) = (json!([]), Value::Null);
    }
    also_mention(&mut body, &out.mentions);
    if let Some(poll) = &out.poll {
        body["poll"] = json!({"answers": poll.text.answers.len(), "multi": poll.multi, "hours": poll.hours});
    }
    body["thread_id"] = json!(place.thread);
    body["broadcast"] = json!(place.broadcast && place.thread.is_some());
    body["reply_to"] = json!(place.reply_to);
    also_mention(&mut body, place.ping.as_slice());
    body["file_ids"] = json!(out.files.iter().map(|f| f.id).collect::<Vec<_>>());
    body["local_id"] = json!(local_id);
    if let Some(to) = out.visible_to {
        body["visible_to"] = json!(to);
    }
    let posted: Posted = client.post(&format!("/api/v1/conversations/{conv_id}/messages"), &body).await?;
    Ok(posted.message)
}

/// Adds people to a sealed body's mentions: a role's holders, or the author
/// an inline reply pings.
fn also_mention(body: &mut Value, ids: &[i64]) {
    if let Some(list) = body["mentions"].as_array_mut() {
        for id in ids {
            if !list.iter().any(|m| m.as_i64() == Some(*id)) {
                list.push(json!(id));
            }
        }
    }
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
/// with the files it carried, by the rules it was written to (`fmt`), and
/// its link previews (embeds::remake; those already attached are not sent
/// again).
pub async fn edit(
    client: &Client,
    keyring: &Arc<Keyring>,
    m: &Message,
    typed: &Outgoing,
    names: &Names<'_>,
) -> ApiResult<()> {
    let text = normalize(&typed.text, names);
    let extras = Extras { fmt: typed.fmt.unwrap_or(FMT), ..Extras::new(&typed.files, &typed.embeds) };
    let mut body = sealed(keyring, m.conversation_id, &text, extras).await?;
    also_mention(&mut body, &typed.mentions);
    let embeds = &typed.embeds;
    let attached: Vec<i64> = m.files.iter().map(|f| f.id).collect();
    body["embed_file_ids"] =
        json!(embed_file_ids(embeds).into_iter().filter(|id| !attached.contains(id)).collect::<Vec<_>>());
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
    /// How many match in all.
    pub total: i64,
    pub conversations: Vec<Conversation>,
}

/// The server allows this many hashes for one word.
const MOST_KEYS: usize = 5000;

/// Searches for `typed` (docs/API.md#lists-and-search): each word as its
/// hashes under every epoch this app holds, so the server never sees it;
/// newest first, or with `oldest`, oldest first.
pub async fn search(client: &Client, keyring: &Keyring, typed: &str, page: i64, oldest: bool) -> ApiResult<Found> {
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
        "sort": if oldest { "oldest" } else { "newest" },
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
