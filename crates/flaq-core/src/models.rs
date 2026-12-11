//! The API's shapes (docs/API.md#shapes). Every field has a default, so a
//! newer server that adds fields, or leaves one out, still reads.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::message::Cipher;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Status {
    pub emoji: String,
    pub text: String,
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct User {
    pub id: i64,
    pub handle: String,
    pub name: String,
    pub display_name: String,
    /// Shown in place of the name on this server; empty for none.
    pub nickname: String,
    pub title: String,
    pub is_admin: bool,
    /// The server's owner: the admin no other admin can remove.
    pub is_owner: bool,
    pub is_bot: bool,
    pub is_active: bool,
    /// The roles they hold (docs/API.md#roles).
    pub role_ids: Vec<i64>,
    /// At a Connect that is a home: whether the email address is confirmed,
    /// which joining servers waits for. A server doesn't say.
    pub confirmed: Option<bool>,
    pub avatar_url: Option<String>,
    pub status: Status,
    pub away: bool,
    /// Their profile beside the name (docs/API.md#users).
    pub pronouns: String,
    pub bio: String,
    pub accent_color: Option<i64>,
    pub banner_url: Option<String>,
    pub joined_at: Option<String>,
    /// Timed out until then: can read, not post (docs/API.md#moderation).
    pub timeout_until: Option<String>,
    pub dnd_until: Option<String>,
    pub timezone: String,
    pub public_key: Option<String>,
    pub signing_key: Option<String>,
    pub keys_version: Option<i64>,
    /// The permanent account id the security code is made from
    /// (docs/IDENTITY.md); none from a server too old to send it.
    pub account: Option<String>,
    /// For an account from another home: that home, and its name there.
    pub home: Option<String>,
    pub home_name: Option<String>,
    // Me only.
    pub email: Option<String>,
    /// What you chose to show as: online, idle, dnd or invisible.
    pub presence: Option<String>,
    pub theme: Option<String>,
    pub enter_sends: Option<bool>,
    pub compact: Option<bool>,
    /// Which messages notify: "all", "mentions" or "none".
    pub notify: Option<String>,
    /// Whether @everyone and @here, and role mentions, call on you.
    pub suppress_everyone: Option<bool>,
    pub suppress_roles: Option<bool>,
    /// Privacy: new direct messages from anyone here, and friend requests.
    pub allow_dms: Option<bool>,
    pub allow_friend_requests: Option<bool>,
    /// The server's rules accepted, and onboarding answered.
    pub rules_accepted: Option<bool>,
    pub onboarded: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Membership {
    pub role: String,
    pub last_read_id: Option<i64>,
    pub notify: String,
    pub muted: bool,
    /// A mute for a while ends then; none while muted until unmuted.
    pub muted_until: Option<String>,
    pub starred: bool,
    pub hidden: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Conversation {
    pub id: i64,
    pub kind: String,
    pub name: String,
    pub topic: Option<String>,
    pub purpose: Option<String>,
    pub is_default: bool,
    pub archived: bool,
    pub created_by: Option<i64>,
    pub last_message_id: Option<i64>,
    pub last_message_at: Option<String>,
    pub member_count: Option<i64>,
    pub member_ids: Option<Vec<i64>>,
    pub unread: i64,
    pub mentions: i64,
    pub membership: Option<Membership>,
    pub current_epoch: i64,
    pub needs_rotation: bool,
    /// Channels: their category, their place in it, and what they are for
    /// ("text", "announcement", "forum" or "media"; empty from an older server).
    pub category_id: Option<i64>,
    pub position: i64,
    /// Seconds each person waits between messages; 0 for none.
    pub slowmode: i64,
    pub channel_type: String,
    /// A forum's tags.
    pub forum_tags: Vec<ForumTag>,
    /// Voice and stage channels: the audio bitrate in kbps, how many may
    /// join (0: anyone), the camera quality ("auto" or "full") and a status.
    pub bitrate: i64,
    pub user_limit: i64,
    pub video_quality: String,
    pub voice_status: String,
    /// What you may do in it, as bits (docs/API.md#roles); none from a
    /// server older than roles.
    pub permissions: Option<i64>,
    pub overwrites: Vec<Overwrite>,
}

/// A role (docs/API.md#roles).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Role {
    pub id: i64,
    pub name: String,
    /// 0xRRGGBB; 0 for none.
    pub color: i64,
    pub position: i64,
    pub hoist: bool,
    pub mentionable: bool,
    pub permissions: i64,
    /// @everyone, which everyone holds.
    pub everyone: bool,
    /// Admin, which the server's admins hold: giving it makes an admin.
    pub admin: bool,
    /// Owner, which the server's owner holds: it moves only when they hand
    /// the server to another admin.
    pub owner: bool,
}

/// What a category or channel allows and denies a role, or one person.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Overwrite {
    pub role_id: Option<i64>,
    pub user_id: Option<i64>,
    pub allow: i64,
    pub deny: i64,
}

/// A named group of channels in the sidebar.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub position: i64,
    /// What it allows and denies roles and people, for its channels.
    pub overwrites: Vec<Overwrite>,
}

impl User {
    /// What the security code names this person by: the account id, or on
    /// a server too old to send one, the user id, as codes were made there.
    pub fn account_label(&self) -> String {
        self.account.clone().unwrap_or_else(|| self.id.to_string())
    }
}

impl Conversation {
    pub fn is_channel(&self) -> bool {
        self.kind == "channel" || self.kind == "private"
    }

    /// What the channel is for: "text" unless the server says otherwise.
    pub fn channel_type(&self) -> &str {
        if self.channel_type.is_empty() { "text" } else { &self.channel_type }
    }

    /// A voice or stage channel, which is a call to join.
    pub fn is_call_channel(&self) -> bool {
        self.is_channel() && matches!(self.channel_type(), "voice" | "stage")
    }

    /// A direct or group message, which may have a call too.
    pub fn is_direct(&self) -> bool {
        self.kind == "dm" || self.kind == "group"
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Reaction {
    pub emoji: String,
    pub count: i64,
    pub user_ids: Vec<i64>,
}

/// A file as a message's sealed payload carries it (docs/ENCRYPTION.md#files):
/// what only the members may know, the key that opens the blob included.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct FileEntry {
    pub id: i64,
    pub key: String,
    pub name: String,
    pub mime: String,
    pub size: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// A small preview, a `data:` URL (WebP or JPEG).
    pub thumb: Option<String>,
    /// Hidden until clicked, as Discord's spoiler attachments are.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spoiler: bool,
    /// What a picture shows, for those who can't see it (alt text).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub alt: String,
    /// A sound's or video's length in seconds, and a sound's loudness as
    /// 64 bytes (base64), for its waveform before it is downloaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waveform: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FileInfo {
    pub id: i64,
    pub size: i64,
    pub kind: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Message {
    pub id: i64,
    pub conversation_id: i64,
    pub user_id: Option<i64>,
    pub thread_id: Option<i64>,
    pub broadcast: bool,
    /// The message an inline reply answers.
    pub reply_to: Option<i64>,
    pub kind: String,
    pub cipher: Option<Cipher>,
    /// A system line in English, for a line from before `event`.
    pub text: String,
    /// What a system line says happened, for the app to word.
    pub event: Option<Event>,
    /// A webhook's message: {webhook: {id, name}, sealed} as the server
    /// sealed it, {webhook} once a member's app sealed it again, or from
    /// before sealing, in plain: {webhook, content, embeds}.
    pub webhook: Option<Value>,
    /// This reader's wrapped key to a webhook's message the server sealed.
    pub webhook_key: Option<crate::webhook::WrappedKey>,
    /// Seen only by this person and its author (a bot's ephemeral reply).
    pub visible_to: Option<i64>,
    /// Its link previews, sealed apart after it was sent.
    pub embed_cipher: Option<Cipher>,
    /// A webhook's message: the member whose app sealed it.
    pub sealed_by: Option<i64>,
    pub mention_all: Option<String>,
    pub mentions: Vec<i64>,
    pub created_at: String,
    pub edited_at: Option<String>,
    pub deleted: bool,
    pub reply_count: i64,
    pub last_reply_at: Option<String>,
    pub reply_user_ids: Vec<i64>,
    pub pinned: bool,
    pub reactions: Vec<Reaction>,
    pub files: Vec<FileInfo>,
    /// A message that can start a thread: that thread; none for a reply.
    pub thread: Option<ThreadInfo>,
    /// Its poll's shape and votes; the words are in the cipher.
    pub poll: Option<PollInfo>,
}

/// A poll as the server keeps it (docs/API.md#messages).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PollInfo {
    pub answers: i64,
    pub multi: bool,
    pub ends_at: Option<String>,
    pub ended: bool,
    pub votes: Vec<Vote>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Vote {
    pub user_id: i64,
    pub answer: i64,
}

/// A thread as Discord has them (docs/API.md#messages): its name, sealed by
/// whoever gave it (`by`), whether it is archived and after how many quiet
/// minutes it archives itself, and a forum post's tags.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ThreadInfo {
    pub name: Option<Cipher>,
    pub by: Option<i64>,
    pub archived: bool,
    pub archive_after: i64,
    pub tag_ids: Vec<i64>,
}

/// One of a forum's tags.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct ForumTag {
    pub id: i64,
    pub name: String,
    pub emoji: String,
}

/// A channel event: `joined`, `left`, `removed`, `renamed` (with `name`),
/// `topic` and `description` (with `value`, empty when cleared), `archived`
/// and `unarchived`.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Event {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub value: String,
    /// A call: how long it lasted, once over, and who was in it.
    pub seconds: Option<i64>,
    pub joined: Vec<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Presence {
    pub active: Vec<i64>,
    /// Everyone shown online, as "online", "idle" or "dnd", by id; none
    /// from a server older than these.
    pub status: HashMap<String, String>,
}

/// A sticker, sent on its own (docs/API.md#stickers).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Sticker {
    pub id: i64,
    pub name: String,
    /// The picture, a path on the server.
    pub url: String,
    pub user_id: Option<i64>,
}

/// A custom emoji, `:name:` in text and reactions (docs/API.md#custom-emoji).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct CustomEmoji {
    pub name: String,
    /// The image, a path on the server.
    pub url: String,
    pub user_id: Option<i64>,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Bootstrap {
    pub server: ServerInfo,
    pub me: User,
    pub users: Vec<User>,
    pub conversations: Vec<Conversation>,
    pub presence: Presence,
    pub saved_ids: Vec<i64>,
    pub thread_unreads: HashMap<String, i64>,
    pub limits: Value,
    pub custom_emoji: Vec<CustomEmoji>,
    pub stickers: Vec<Sticker>,
    pub categories: Vec<Category>,
    pub roles: Vec<Role>,
    /// Your permissions on the server; none from a server older than roles.
    pub permissions: Option<i64>,
    pub features: Features,
    pub community: crate::moderation::Community,
    pub automod: Vec<crate::moderation::Rule>,
    pub app_commands: Vec<crate::bots::AppCommand>,
    /// The calls going on in your conversations, and the soundboard's sounds.
    pub calls: Vec<crate::call::Call>,
    pub soundboard: Vec<crate::call::Sound>,
}

/// What this server offers that it may not: GIF search (with a KLIPY key),
/// and calls.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Features {
    pub gifs: bool,
    pub calls: bool,
}

/// A thread (GET /api/v1/messages/<id>/replies).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ThreadPage {
    pub root: Message,
    pub replies: Vec<Message>,
    pub following: bool,
    pub last_read_id: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct MessagePage {
    pub messages: Vec<Message>,
    pub more_before: bool,
    pub more_after: bool,
}

/// Your identity as the server holds it (docs/API.md#signing-in).
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct IdentityInfo {
    pub public_key: Option<String>,
    pub signing_key: Option<String>,
    pub kem_key: Option<String>,
    pub key_backup: Option<String>,
    pub keys_version: Option<i64>,
}

/// What the routes that change your account answer: you, as now saved.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct UserReply {
    pub user: User,
}

/// The server's own name and icon (GET /api/v1/server), set in its admin
/// console. A server too old to say has neither.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ServerInfo {
    /// "connect" for a Flaq Connect that is a home, signed in to for its
    /// accounts alone; empty for a Flaq Server.
    pub kind: String,
    pub name: String,
    pub icon_url: Option<String>,
    /// The server's id, from its key (docs/CONNECT.md); empty from a server
    /// too old to have one.
    pub id: String,
    /// "open" when it takes new accounts, "closed" when it doesn't.
    pub registration: String,
    /// This server as a home for its accounts (docs/IDENTITY.md), if it is one.
    pub home: Option<HomeInfo>,
    /// The homes it takes accounts from.
    pub accounts_from: Option<AccountsFrom>,
    /// Whether "Forgot your password?" emails a link from here.
    #[serde(default)]
    pub email_resets: bool,
    /// Flaq's version on the server; empty from one too old to say. An app
    /// older than it offers to update, for the features it lacks.
    pub version: String,
    /// The code of the server's own invite link the address came with
    /// (docs/API.md, invites): it lets a new account in where sign-up is
    /// closed. The app's, never the server's to say.
    #[serde(skip)]
    pub invite: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct HomeInfo {
    pub domain: String,
    pub key: String,
    /// Whether its accounts may join other servers.
    pub passports: bool,
    /// Where the apps sign in, when that isn't the address `domain` names:
    /// a Connect whose handles name another domain (docs/IDENTITY.md#handles).
    pub server: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct AccountsFrom {
    /// "local", "list" or "any".
    pub policy: String,
    pub homes: Vec<String>,
}

impl ServerInfo {
    /// A Connect that is a home, not a server to talk on.
    pub fn is_home_only(&self) -> bool {
        self.kind == "connect"
    }

    /// Whether a forgotten password can be set again from the app: a
    /// Connect home emails a link, and so does a server with email set.
    pub fn resets_by_email(&self) -> bool {
        self.is_home_only() || self.email_resets
    }

    pub fn takes_accounts(&self) -> bool {
        self.registration == "open" || self.invite.is_some()
    }

    /// Whether an account from `domain` may join this server.
    pub fn accepts(&self, domain: &str) -> bool {
        self.accounts_from
            .as_ref()
            .is_some_and(|a| a.policy == "any" || (a.policy == "list" && a.homes.iter().any(|h| h == domain)))
    }
}

/// What an address answers at `/.well-known/flaq` (docs/CONNECT.md): a
/// Flaq Server, or a Flaq Connect directory.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WellKnown {
    Server(Box<ServerInfo>),
    Connect {
        #[serde(default)]
        version: i64,
        /// When the Connect keeps accounts (docs/IDENTITY.md): it is a home.
        #[serde(default)]
        home: Option<HomeInfo>,
        /// Whether it takes new accounts now.
        #[serde(default)]
        sign_ups: bool,
    },
}

/// One of the person's signed-in apps (GET /api/v1/auth/tokens).
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Device {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    /// The app that asked: this one.
    pub current: bool,
}
