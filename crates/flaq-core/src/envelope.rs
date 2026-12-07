//! Envelopes: an epoch's secret wrapped for one person
//! (docs/ENCRYPTION.md#conversation-keys).

use serde::{Deserialize, Serialize};

use crate::codec::{b64d, b64e, ecdh, gcm_open, gcm_seal, hkdf, key32, load_public, new_key, sign, spki, verify};
use crate::identity::Identity;
use crate::{Refused, Result};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub eph: String,
    pub iv: String,
    pub ct: String,
    pub by: i64,
    pub kv: i64,
    pub rv: i64,
    pub sig: String,
}

/// Who a key is for: a member's id, identity version and ECDH public key.
pub struct Recipient<'a> {
    pub id: i64,
    pub version: i64,
    pub public_key: &'a str,
}

/// Who is wrapping: their id, identity version and keys.
pub struct Wrapper<'a> {
    pub id: i64,
    pub version: i64,
    pub identity: &'a Identity,
}

fn label(conv_id: i64, epoch: i64, recipient_id: i64, version: i64) -> String {
    format!("flaq/wrap|{conv_id}|{epoch}|{recipient_id}|{version}")
}

fn signed(label: &str, by: i64, kv: i64, eph: &[u8], nonce: &[u8], ct: &[u8]) -> Vec<u8> {
    [label.as_bytes(), format!("|{by}|{kv}").as_bytes(), eph, nonce, ct].concat()
}

pub fn wrap(secret: &[u8; 32], conv_id: i64, epoch: i64, to: &Recipient, by: &Wrapper) -> Result<Envelope> {
    wrap_labeled(secret, &label(conv_id, epoch, to.id, to.version), to, by)
}

/// An envelope under any label: a conversation's (above) or a call's
/// (crate::call_key).
pub fn wrap_labeled(secret: &[u8; 32], label: &str, to: &Recipient, by: &Wrapper) -> Result<Envelope> {
    let eph = new_key();
    let kek = hkdf(&ecdh(&eph, &load_public(to.public_key)?), label);
    let (nonce, ct) = gcm_seal(&kek, secret, label.as_bytes());
    let eph_spki = spki(&eph.public_key());
    let data = signed(label, by.id, by.version, &b64d(&eph_spki)?, &nonce, &ct);
    Ok(Envelope {
        eph: eph_spki,
        iv: b64e(&nonce),
        ct: b64e(&ct),
        by: by.id,
        kv: by.version,
        rv: to.version,
        sig: sign(&by.identity.signing, &data),
    })
}

/// `wrapper_signing_key`: the signing key of identity `env.kv` of `env.by`.
/// The caller also checks that the wrapper is a member.
pub fn unwrap(
    env: &Envelope,
    conv_id: i64,
    epoch: i64,
    me_id: i64,
    version: i64,
    me: &Identity,
    wrapper_signing_key: &str,
) -> Result<[u8; 32]> {
    unwrap_labeled(env, &label(conv_id, epoch, me_id, version), me, wrapper_signing_key)
}

pub fn unwrap_labeled(env: &Envelope, label: &str, me: &Identity, wrapper_signing_key: &str) -> Result<[u8; 32]> {
    let (nonce, ct, eph) = (b64d(&env.iv)?, b64d(&env.ct)?, b64d(&env.eph)?);
    verify(wrapper_signing_key, &signed(label, env.by, env.kv, &eph, &nonce, &ct), &env.sig)?;
    let kek = hkdf(&ecdh(&me.ecdh, &load_public(&env.eph)?), label);
    key32(&gcm_open(&kek, &nonce, &ct, label.as_bytes())?).map_err(|_| Refused::Malformed("secret"))
}

pub fn new_secret() -> [u8; 32] {
    crate::codec::random::<32>()
}
