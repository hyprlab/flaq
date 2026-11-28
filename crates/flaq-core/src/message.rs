//! Messages (docs/ENCRYPTION.md#messages).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::codec::{b64d, b64e, gcm_open, gcm_seal, hkdf, sign, verify};
use crate::identity::Identity;
use crate::{Refused, Result};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Cipher {
    pub v: i64,
    pub epoch: i64,
    pub kv: i64,
    pub iv: String,
    pub ct: String,
    pub sig: String,
}

/// An epoch's message key and search key, from its secret.
#[derive(Clone)]
pub struct EpochKeys {
    pub msg: [u8; 32],
    pub search: [u8; 32],
}

pub fn keys_for(secret: &[u8; 32], conv_id: i64, epoch: i64) -> EpochKeys {
    EpochKeys {
        msg: hkdf(secret, &format!("flaq/msg|{conv_id}|{epoch}")),
        search: hkdf(secret, &format!("flaq/search|{conv_id}|{epoch}")),
    }
}

fn aad(conv_id: i64, epoch: i64, sender_id: i64, kv: i64) -> Vec<u8> {
    format!("flaq/msg|{conv_id}|{epoch}|{sender_id}|{kv}").into_bytes()
}

/// The sender: their id, identity version and keys.
pub struct Sender<'a> {
    pub id: i64,
    pub version: i64,
    pub identity: &'a Identity,
}

/// Seals `payload` (`{"text", "kind", "files"}`) under an epoch.
pub fn seal(payload: &Value, keys: &EpochKeys, conv_id: i64, epoch: i64, me: &Sender) -> Cipher {
    let aad = aad(conv_id, epoch, me.id, me.version);
    let plain = serde_json::to_vec(payload).expect("JSON values serialize");
    let (nonce, ct) = gcm_seal(&keys.msg, &plain, &aad);
    let sig = sign(&me.identity.signing, &[aad.as_slice(), &nonce, &ct].concat());
    Cipher { v: 1, epoch, kv: me.version, iv: b64e(&nonce), ct: b64e(&ct), sig }
}

/// `sender_signing_key`: the signing key of identity `cipher.kv` of the sender.
pub fn open(
    cipher: &Cipher,
    keys: &EpochKeys,
    conv_id: i64,
    sender_id: i64,
    sender_signing_key: &str,
) -> Result<Value> {
    let aad = aad(conv_id, cipher.epoch, sender_id, cipher.kv);
    let (nonce, ct) = (b64d(&cipher.iv)?, b64d(&cipher.ct)?);
    verify(sender_signing_key, &[aad.as_slice(), &nonce, &ct].concat(), &cipher.sig)?;
    let plain = gcm_open(&keys.msg, &nonce, &ct, &aad)?;
    serde_json::from_slice(&plain).map_err(|_| Refused::Malformed("payload"))
}
