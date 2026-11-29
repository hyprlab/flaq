//! Which conversation keys this app holds, and keeping them flowing
//! (docs/ENCRYPTION.md#conversation-keys), as every app does: envelopes opened into epoch keys, a new epoch made
//! when sending needs one, and keys shared with members who lack them.

use std::collections::HashMap;
use std::sync::Mutex;

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::api::{ApiResult, Client};
use crate::envelope::{Envelope, Recipient, Wrapper, new_secret, unwrap, wrap};
use crate::identity::Identity;
use crate::message::{EpochKeys, keys_for};
use crate::trust::Pins;

/// One identity a person has had.
#[derive(Clone, Debug, Deserialize)]
pub struct KeyVersion {
    pub version: i64,
    pub public_key: String,
    pub signing_key: String,
}

#[derive(Deserialize)]
struct EnvelopeRow {
    id: i64,
    conversation_id: i64,
    epoch: i64,
    envelope: Envelope,
}

#[derive(Deserialize)]
struct EnvelopePage {
    keys: Vec<EnvelopeRow>,
    #[serde(default)]
    more: bool,
}

#[derive(Deserialize)]
struct RecipientRow {
    user_id: i64,
    keys_version: i64,
}

#[derive(Deserialize)]
struct EpochKey {
    epoch: i64,
    envelope: Envelope,
}

#[derive(Deserialize)]
struct SendInfo {
    current_epoch: i64,
    needs_rotation: bool,
    recipients: Vec<RecipientRow>,
    keys: Vec<EpochKey>,
}

#[derive(Deserialize)]
struct ShareRequest {
    conversation_id: i64,
    epoch: i64,
    user_id: i64,
    keys_version: i64,
}

type Slot = (i64, i64);

pub struct Keyring {
    client: Client,
    pub user_id: i64,
    pub version: i64,
    identity: Identity,
    envelopes: Mutex<HashMap<Slot, Envelope>>,
    derived: Mutex<HashMap<Slot, EpochKeys>>,
    histories: Mutex<HashMap<i64, Vec<KeyVersion>>>,
    /// conversation id -> (current epoch, needs rotation), as last heard.
    epochs: Mutex<HashMap<i64, (i64, bool)>>,
    /// Everyone's keys as first seen (crate::trust).
    pub(crate) pins: Mutex<Pins>,
}

impl Keyring {
    pub fn new(client: Client, user_id: i64, version: i64, identity: Identity) -> Self {
        Self {
            client: client.clone(),
            user_id,
            version,
            identity,
            envelopes: Mutex::default(),
            derived: Mutex::default(),
            histories: Mutex::default(),
            epochs: Mutex::default(),
            pins: Mutex::new(Pins::load(client.server(), user_id)),
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.identity
    }

    pub async fn load_envelopes(&self) -> ApiResult<()> {
        let mut after = 0;
        loop {
            let page: EnvelopePage = self.client.get(&format!("/api/v1/keys?after={after}")).await?;
            let mut held = self.envelopes.lock().unwrap();
            for row in page.keys {
                after = row.id;
                held.insert((row.conversation_id, row.epoch), row.envelope);
            }
            if !page.more {
                return Ok(());
            }
        }
    }

    pub fn note_conversation(&self, conv_id: i64, epoch: i64, needs_rotation: bool) {
        self.epochs.lock().unwrap().insert(conv_id, (epoch, needs_rotation));
    }

    /// A key arrived over the socket (`keys.added`).
    pub fn add_envelope(&self, conv_id: i64, epoch: i64, envelope: Envelope) {
        self.envelopes.lock().unwrap().insert((conv_id, epoch), envelope);
        self.derived.lock().unwrap().remove(&(conv_id, epoch));
    }

    pub fn note_epoch(&self, conv_id: i64, epoch: i64) {
        self.note_conversation(conv_id, epoch, false);
    }

    pub fn note_rotate(&self, conv_id: i64) {
        self.epochs.lock().unwrap().entry(conv_id).or_insert((0, true)).1 = true;
    }

    /// The server refused the epoch this app sealed with: ask again next time.
    pub fn forget_epoch(&self, conv_id: i64) {
        self.epochs.lock().unwrap().insert(conv_id, (0, false));
    }

    /// A person's identities changed (`user.updated`): fetch them afresh.
    pub fn forget_person(&self, user_id: i64) {
        self.histories.lock().unwrap().remove(&user_id);
    }

    pub fn held_epochs(&self) -> Vec<Slot> {
        self.envelopes.lock().unwrap().keys().copied().collect()
    }

    /// Every identity a person has had, as the server lists them, checked
    /// against what this app pinned.
    pub(crate) async fn history(&self, user_id: i64, fresh: bool) -> ApiResult<Vec<KeyVersion>> {
        if !fresh && let Some(found) = self.histories.lock().unwrap().get(&user_id) {
            return Ok(found.clone());
        }
        #[derive(Deserialize)]
        struct Keys {
            keys: Vec<KeyVersion>,
        }
        let got: Keys = self.client.get(&format!("/api/v1/users/{user_id}/keys")).await?;
        self.pins.lock().unwrap().note(user_id, &got.keys);
        self.histories.lock().unwrap().insert(user_id, got.keys.clone());
        Ok(got.keys)
    }

    /// Identity `version` of a person, fetching again once if it is newer
    /// than the ones remembered.
    pub async fn identity_of(&self, user_id: i64, version: i64) -> ApiResult<KeyVersion> {
        for fresh in [false, true] {
            if let Some(found) = self.history(user_id, fresh).await?.into_iter().find(|k| k.version == version) {
                return Ok(found);
            }
        }
        Err(crate::api::ApiError::new("unknown identity"))
    }

    async fn secret_for(&self, conv_id: i64, epoch: i64) -> ApiResult<Option<[u8; 32]>> {
        let env = self.envelopes.lock().unwrap().get(&(conv_id, epoch)).cloned();
        let Some(env) = env else { return Ok(None) };
        let wrapper = self.identity_of(env.by, env.kv).await?;
        let secret = unwrap(&env, conv_id, epoch, self.user_id, self.version, &self.identity, &wrapper.signing_key)?;
        Ok(Some(secret))
    }

    /// An epoch's keys, or None while this app holds no key for it.
    pub async fn keys_for(&self, conv_id: i64, epoch: i64) -> Option<EpochKeys> {
        if let Some(keys) = self.derived.lock().unwrap().get(&(conv_id, epoch)) {
            return Some(keys.clone());
        }
        let secret = self.secret_for(conv_id, epoch).await.ok().flatten()?;
        let keys = keys_for(&secret, conv_id, epoch);
        self.derived.lock().unwrap().insert((conv_id, epoch), keys.clone());
        Some(keys)
    }

    fn usable(&self, conv_id: i64, epoch: i64, needs_rotation: bool) -> bool {
        epoch > 0 && !needs_rotation && self.envelopes.lock().unwrap().contains_key(&(conv_id, epoch))
    }

    fn me(&self) -> Wrapper<'_> {
        Wrapper { id: self.user_id, version: self.version, identity: &self.identity }
    }

    async fn envelope_for(
        &self,
        secret: &[u8; 32],
        conv_id: i64,
        epoch: i64,
        user_id: i64,
        version: i64,
    ) -> ApiResult<Envelope> {
        let them = self.identity_of(user_id, version).await?;
        let to = Recipient { id: user_id, version, public_key: &them.public_key };
        Ok(wrap(secret, conv_id, epoch, &to, &self.me())?)
    }

    async fn rotate(&self, conv_id: i64, info: &SendInfo) -> ApiResult<i64> {
        let (epoch, secret) = (info.current_epoch + 1, new_secret());
        let mut made = Map::new();
        for r in &info.recipients {
            let env = self.envelope_for(&secret, conv_id, epoch, r.user_id, r.keys_version).await?;
            made.insert(r.user_id.to_string(), serde_json::to_value(env).expect("envelopes serialize"));
        }
        let body = json!({"epoch": epoch, "envelopes": made});
        self.client.act(Method::POST, &format!("/api/v1/conversations/{conv_id}/epochs"), Some(&body)).await?;
        if let Some(mine) = made.get(&self.user_id.to_string()) {
            let env: Envelope = serde_json::from_value(mine.clone()).expect("ours");
            self.envelopes.lock().unwrap().insert((conv_id, epoch), env);
        }
        self.derived.lock().unwrap().insert((conv_id, epoch), keys_for(&secret, conv_id, epoch));
        Ok(epoch)
    }

    async fn fresh_send_key(&self, conv_id: i64) -> ApiResult<i64> {
        let info: SendInfo = self.client.get(&format!("/api/v1/conversations/{conv_id}/keys")).await?;
        for k in &info.keys {
            self.envelopes.lock().unwrap().insert((conv_id, k.epoch), k.envelope.clone());
        }
        if self.usable(conv_id, info.current_epoch, info.needs_rotation) {
            return Ok(info.current_epoch);
        }
        self.rotate(conv_id, &info).await
    }

    /// (epoch, keys) to seal a message with, making the epoch first if
    /// needed. A second app rotating at the same moment wins; then this one
    /// asks again, once.
    pub async fn send_key(&self, conv_id: i64) -> ApiResult<(i64, EpochKeys)> {
        let known = self.epochs.lock().unwrap().get(&conv_id).copied();
        let epoch = match known {
            Some((epoch, rotate)) if self.usable(conv_id, epoch, rotate) => epoch,
            _ => match self.fresh_send_key(conv_id).await {
                Ok(epoch) => epoch,
                Err(_) => self.fresh_send_key(conv_id).await?,
            },
        };
        self.note_epoch(conv_id, epoch);
        let keys = self.keys_for(conv_id, epoch).await;
        keys.map(|k| (epoch, k)).ok_or_else(|| crate::api::ApiError::new(tr!("This conversation's key did not open.")))
    }

    /// Shares the keys this app holds with members who lack them.
    pub async fn share_all(&self) -> ApiResult<usize> {
        #[derive(Deserialize)]
        struct Asked {
            requests: Vec<ShareRequest>,
        }
        let asked: Asked = self.client.get("/api/v1/keys/requests").await?;
        let mut made = Vec::new();
        for r in asked.requests {
            let Ok(Some(secret)) = self.secret_for(r.conversation_id, r.epoch).await else { continue };
            let Ok(env) = self.envelope_for(&secret, r.conversation_id, r.epoch, r.user_id, r.keys_version).await
            else {
                continue;
            };
            made.push(
                json!({"conversation_id": r.conversation_id, "epoch": r.epoch, "user_id": r.user_id, "envelope": env}),
            );
        }
        for chunk in made.chunks(500) {
            let body = json!({"envelopes": chunk});
            self.client.act(Method::POST, "/api/v1/keys/share", Some(&body)).await?;
        }
        Ok(made.len())
    }
}

/// The JSON a key-related socket event carries, for [`Keyring::add_envelope`].
pub fn envelope_of(event: &Value) -> Option<(i64, i64, Envelope)> {
    let env = serde_json::from_value(event.get("envelope")?.clone()).ok()?;
    Some((event["conversation_id"].as_i64()?, event["epoch"].as_i64()?, env))
}
