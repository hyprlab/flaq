//! A webhook's message, sealed by the server the moment it arrives
//! (docs/ENCRYPTION.md#webhooks), byte for byte as the server's
//! `webhook_crypto.py`: its words under a fresh key, and the key wrapped for
//! each member as an epoch's secret is, hybrid where the member has an
//! ML-KEM key, but unsigned. The first member's app
//! to open it seals it again as a message of its own (conversation.rs).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::codec::{b64d, b64e, ecdh, gcm_open, gcm_seal, key32, load_public, new_key, random, spki};
use crate::identity::Identity;
use crate::kem;
use crate::{Refused, Result};

/// The words, sealed under the message's key.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Sealed {
    pub iv: String,
    pub ct: String,
}

/// The message's key, wrapped for one member (`for`, when the server says).
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct WrappedKey {
    #[serde(rename = "for", default, skip_serializing_if = "Option::is_none")]
    pub for_id: Option<i64>,
    pub eph: String,
    pub iv: String,
    pub ct: String,
    pub rv: i64,
    /// The ML-KEM ciphertext, where the member has an ML-KEM key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kem: Option<String>,
}

fn label(conv_id: i64, msg_id: i64) -> String {
    format!("flaq/webhook|{conv_id}|{msg_id}")
}

fn key_label(conv_id: i64, msg_id: i64, user_id: i64, version: i64) -> String {
    format!("{}|{user_id}|{version}", label(conv_id, msg_id))
}

/// One member a webhook's message is sealed for.
pub struct Member<'a> {
    pub id: i64,
    pub version: i64,
    pub public_key: &'a str,
    pub kem_key: Option<&'a str>,
}

/// What the server does as a webhook's message arrives; here for the test
/// vectors.
pub fn seal(said: &Value, conv_id: i64, msg_id: i64, members: &[Member]) -> Result<(Sealed, Vec<(i64, WrappedKey)>)> {
    let key = random::<32>();
    let (nonce, ct) = gcm_seal(&key, said.to_string().as_bytes(), label(conv_id, msg_id).as_bytes());
    let mut wrapped = Vec::with_capacity(members.len());
    for m in members {
        let (eph, there) = (new_key(), key_label(conv_id, msg_id, m.id, m.version));
        let encapsulated = m.kem_key.map(kem::encapsulate).transpose()?;
        let kek = kem::kek(ecdh(&eph, &load_public(m.public_key)?), encapsulated.as_ref().map(|e| e.1), &there);
        let (iv, ct) = gcm_seal(&kek, &key, there.as_bytes());
        let (eph, kem) = (spki(&eph.public_key()), encapsulated.map(|e| b64e(&e.0)));
        let (iv, ct, rv) = (b64e(&iv), b64e(&ct), m.version);
        wrapped.push((m.id, WrappedKey { for_id: None, eph, iv, ct, rv, kem }));
    }
    Ok((Sealed { iv: b64e(&nonce), ct: b64e(&ct) }, wrapped))
}

/// The words, opened with this member's wrapped key.
pub fn open(
    sealed: &Sealed,
    wrapped: &WrappedKey,
    conv_id: i64,
    msg_id: i64,
    me_id: i64,
    me: &Identity,
) -> Result<Value> {
    let there = key_label(conv_id, msg_id, me_id, wrapped.rv);
    let kss = kem::received(me.kem.as_ref(), wrapped.kem.as_deref())?;
    let kek = kem::kek(ecdh(&me.ecdh, &load_public(&wrapped.eph)?), kss, &there);
    let key = key32(&gcm_open(&kek, &b64d(&wrapped.iv)?, &b64d(&wrapped.ct)?, there.as_bytes())?)?;
    let plain = gcm_open(&key, &b64d(&sealed.iv)?, &b64d(&sealed.ct)?, label(conv_id, msg_id).as_bytes())?;
    serde_json::from_slice(&plain).map_err(|_| Refused::Malformed("webhook message"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_opens_what_was_sealed_for_them_alone() {
        let (ada, bob) = (Identity { kem: None, ..Identity::generate() }, Identity::generate());
        let said = serde_json::json!({"content": "Deployed", "embeds": []});
        let (a, b, bk) = (ada.public_key(), bob.public_key(), bob.kem_key());
        let refs = [
            Member { id: 1, version: 1, public_key: &a, kem_key: None },
            Member { id: 2, version: 3, public_key: &b, kem_key: bk.as_deref() },
        ];
        let (sealed, wrapped) = seal(&said, 7, 9, &refs).unwrap();
        assert!(wrapped[0].1.kem.is_none() && wrapped[1].1.kem.is_some(), "hybrid where the member has ML-KEM");
        assert_eq!(open(&sealed, &wrapped[0].1, 7, 9, 1, &ada).unwrap(), said);
        assert_eq!(open(&sealed, &wrapped[1].1, 7, 9, 2, &bob).unwrap(), said);
        let without = Identity { kem: None, ..bob.clone() };
        assert!(open(&sealed, &wrapped[1].1, 7, 9, 2, &without).is_err(), "the ML-KEM half is needed");
        assert!(open(&sealed, &wrapped[0].1, 7, 9, 2, &bob).is_err(), "another's key");
        assert!(open(&sealed, &wrapped[1].1, 7, 10, 2, &bob).is_err(), "another message");
    }
}
