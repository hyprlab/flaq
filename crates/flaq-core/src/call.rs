//! Calls (docs/API.md#calls): who is in them, joining and leaving, ringing,
//! moderation, and the call key, made and opened as
//! docs/ENCRYPTION.md#calls says.

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::api::{ApiError, ApiResult, Client};
use crate::call_key::{Generation, media_key, unwrap, wrap};
use crate::envelope::{Envelope, Recipient, Wrapper, new_secret};
use crate::keyring::Keyring;

/// One person in a call, as everyone sees them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct VoiceState {
    pub user_id: i64,
    /// The identity their call key is wrapped for.
    pub keys_version: i64,
    pub joined_at: String,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub self_video: bool,
    pub self_stream: bool,
    /// Muted or deafened by the server, until someone lifts it.
    pub mute: bool,
    pub deaf: bool,
    /// Stage channels: in the audience, and a raised hand.
    pub suppress: bool,
    pub request_to_speak_at: Option<String>,
}

impl VoiceState {
    pub fn muted(&self) -> bool {
        self.mute || self.self_mute || self.deafened()
    }

    pub fn deafened(&self) -> bool {
        self.deaf || self.self_deaf
    }
}

/// A call going on in a conversation.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Call {
    pub id: i64,
    pub conversation_id: i64,
    pub started_by: Option<i64>,
    pub started_at: String,
    /// Direct and group messages: who is being rung, since rung_at.
    pub ringing: Vec<i64>,
    pub rung_at: Option<String>,
    pub key_gen: i64,
    /// In the order they joined.
    pub voice_states: Vec<VoiceState>,
}

impl Call {
    pub fn state(&self, user_id: i64) -> Option<&VoiceState> {
        self.voice_states.iter().find(|s| s.user_id == user_id)
    }

    pub fn has(&self, user_id: i64) -> bool {
        self.state(user_id).is_some()
    }

    /// Who makes the next call key: whoever has been in the call longest.
    pub fn keeper(&self) -> Option<i64> {
        self.voice_states
            .iter()
            .min_by(|a, b| (&a.joined_at, a.user_id).cmp(&(&b.joined_at, b.user_id)))
            .map(|s| s.user_id)
    }

    /// The people in it, for noticing when they change.
    pub fn people(&self) -> Vec<(i64, i64)> {
        let mut found: Vec<(i64, i64)> = self.voice_states.iter().map(|s| (s.user_id, s.keys_version)).collect();
        found.sort_unstable();
        found
    }
}

/// What joining answers: the call, and what to connect to LiveKit with.
#[derive(Clone, Debug, Deserialize)]
pub struct Joined {
    pub call: Call,
    pub token: String,
    pub identity: String,
}

/// The address an SDK connects to: the server's own, over WebSockets.
pub fn rtc_url(client: &Client) -> String {
    let base = client.base();
    match base.split_once("://") {
        Some(("http", rest)) => format!("ws://{rest}"),
        Some((_, rest)) => format!("wss://{rest}"),
        None => format!("wss://{base}"),
    }
}

pub async fn join(client: &Client, conv_id: i64, self_mute: bool, self_deaf: bool) -> ApiResult<Joined> {
    let body = json!({"self_mute": self_mute, "self_deaf": self_deaf});
    client.post(&format!("/api/v1/calls/{conv_id}/join"), &body).await
}

pub async fn leave(client: &Client, conv_id: i64) -> ApiResult<()> {
    client.act(Method::POST, &format!("/api/v1/calls/{conv_id}/leave"), Some(&json!({}))).await
}

/// Your own mute, deafen, camera and stream, as the others see them.
pub async fn set_state(client: &Client, conv_id: i64, state: Value) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/calls/{conv_id}/state"), Some(&state)).await
}

/// Rings everyone in the conversation not in the call, or just these.
pub async fn ring(client: &Client, conv_id: i64, user_ids: Option<&[i64]>) -> ApiResult<()> {
    let body = user_ids.map_or_else(|| json!({}), |ids| json!({"user_ids": ids}));
    client.act(Method::POST, &format!("/api/v1/calls/{conv_id}/ring"), Some(&body)).await
}

pub async fn decline(client: &Client, conv_id: i64) -> ApiResult<()> {
    client.act(Method::POST, &format!("/api/v1/calls/{conv_id}/decline"), Some(&json!({}))).await
}

/// A stage's audience asking to speak, or not any more.
pub async fn raise_hand(client: &Client, conv_id: i64, raised: bool) -> ApiResult<()> {
    client.act(Method::POST, &format!("/api/v1/calls/{conv_id}/hand"), Some(&json!({"raised": raised}))).await
}

/// Up on a stage, or down to its audience.
pub async fn set_speaker(client: &Client, conv_id: i64, user_id: i64, speaker: bool) -> ApiResult<()> {
    let path = format!("/api/v1/calls/{conv_id}/speakers/{user_id}");
    client.act(Method::PATCH, &path, Some(&json!({"speaker": speaker}))).await
}

/// Server mute or deafen (`{"mute": true}`), or move (`{"channel_id": id}`,
/// null to disconnect).
pub async fn moderate(client: &Client, user_id: i64, change: Value) -> ApiResult<()> {
    client.act(Method::PATCH, &format!("/api/v1/voice/{user_id}"), Some(&change)).await
}

fn at(call: &Call, generation: i64) -> Generation {
    Generation { conv_id: call.conversation_id, call_id: call.id, generation }
}

/// A new call key for everyone in the call, posted as the generation after
/// the call's: what this app sends and hears with once the server takes it.
/// Refused (409) when someone else made one first or the people changed.
pub async fn rekey(keyring: &Keyring, client: &Client, call: &Call) -> ApiResult<(i64, [u8; 32])> {
    let (secret, next) = (new_secret(), call.key_gen + 1);
    let me = Wrapper { id: keyring.user_id, version: keyring.version, identity: keyring.identity() };
    let mut keys = Map::new();
    for s in &call.voice_states {
        let them = keyring.identity_of(s.user_id, s.keys_version).await?;
        let to = Recipient {
            id: s.user_id,
            version: s.keys_version,
            public_key: &them.public_key,
            kem_key: them.kem_key.as_deref(),
        };
        let env = wrap(&secret, at(call, next), &to, &me)?;
        keys.insert(s.user_id.to_string(), serde_json::to_value(env).expect("envelopes serialize"));
    }
    let body = json!({"gen": next, "keys": keys});
    client.act(Method::POST, &format!("/api/v1/calls/{}/keys", call.conversation_id), Some(&body)).await?;
    Ok((next, media_key(&secret, at(call, next))))
}

/// A call key sent to this app (call.key, or GET .../key), opened into the
/// key its media is sealed with: only from someone in the call.
pub async fn open_key(keyring: &Keyring, call: &Call, generation: i64, env: &Envelope) -> ApiResult<[u8; 32]> {
    if !call.has(env.by) {
        return Err(ApiError::new("a call key from someone not in the call"));
    }
    let wrapper = keyring.identity_of(env.by, env.kv).await?;
    let secret =
        unwrap(env, at(call, generation), keyring.user_id, keyring.version, keyring.identity(), &wrapper.signing_key)?;
    Ok(media_key(&secret, at(call, generation)))
}

/// The current call key wrapped for you, for an app that missed call.key.
pub async fn fetch_key(client: &Client, conv_id: i64) -> ApiResult<(i64, Envelope)> {
    #[derive(Deserialize)]
    struct Got {
        #[serde(rename = "gen")]
        generation: i64,
        envelope: Envelope,
    }
    let got: Got = client.get(&format!("/api/v1/calls/{conv_id}/key")).await?;
    Ok((got.generation, got.envelope))
}

#[cfg(test)]
mod tests {
    use super::{Call, VoiceState, rtc_url};
    use crate::api::Client;

    fn state(user_id: i64, joined_at: &str) -> VoiceState {
        VoiceState { user_id, joined_at: joined_at.into(), keys_version: 1, ..Default::default() }
    }

    #[test]
    fn the_keeper_has_been_in_longest() {
        let call = Call {
            voice_states: vec![state(7, "2026-12-06T10:00:01Z"), state(3, "2026-12-06T10:00:00Z")],
            ..Default::default()
        };
        assert_eq!(call.keeper(), Some(3));
        assert_eq!(call.people(), vec![(3, 1), (7, 1)]);
        assert_eq!(Call::default().keeper(), None);
    }

    #[test]
    fn calls_connect_to_the_servers_own_address() {
        assert_eq!(rtc_url(&Client::new("https://chat.example", None)), "wss://chat.example");
        assert_eq!(rtc_url(&Client::new("http://10.0.1.14:8105", None)), "ws://10.0.1.14:8105");
    }
}

/// A sound of the server's soundboard (docs/API.md#soundboard).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Sound {
    pub id: i64,
    pub name: String,
    pub emoji: String,
    /// 0 to 1.
    pub volume: f32,
    /// Its file, a path on the server.
    pub url: String,
    pub user_id: Option<i64>,
}

/// A sound to play: the server's, or one the apps ship, by name.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundRef {
    Server(i64),
    Default(String),
}

pub async fn play_sound(client: &Client, conv_id: i64, sound: &SoundRef) -> ApiResult<()> {
    let body = match sound {
        SoundRef::Server(id) => json!({"sound_id": id}),
        SoundRef::Default(name) => json!({"default": name}),
    };
    client.act(Method::POST, &format!("/api/v1/calls/{conv_id}/sound"), Some(&body)).await
}

pub async fn sounds(client: &Client) -> ApiResult<Vec<Sound>> {
    #[derive(Deserialize)]
    struct Got {
        sounds: Vec<Sound>,
    }
    Ok(client.get::<Got>("/api/v1/soundboard").await?.sounds)
}

/// `bytes` in `mime` (audio/mpeg, audio/ogg or audio/wav), named.
pub async fn add_sound(client: &Client, name: &str, emoji: &str, bytes: Vec<u8>, mime: &str) -> ApiResult<()> {
    let part = reqwest::multipart::Part::bytes(bytes).file_name("sound").mime_str(mime).map_err(ApiError::from)?;
    let form = reqwest::multipart::Form::new()
        .text("name", name.to_owned())
        .text("emoji", emoji.to_owned())
        .part("sound", part);
    client.upload::<Value>("/api/v1/soundboard", form).await.map(|_| ())
}

pub async fn remove_sound(client: &Client, id: i64) -> ApiResult<()> {
    client.act(Method::DELETE, &format!("/api/v1/soundboard/{id}"), None).await
}
