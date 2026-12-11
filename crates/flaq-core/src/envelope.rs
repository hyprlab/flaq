//! Envelopes: an epoch's secret wrapped for one person
//! (docs/ENCRYPTION.md#conversation-keys).

use serde::{Deserialize, Serialize};

use crate::codec::{b64d, b64e, ecdh, gcm_open, gcm_seal, key32, load_public, new_key, sign, spki, verify};
use crate::identity::Identity;
use crate::kem;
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
    /// The ML-KEM ciphertext, in a hybrid envelope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kem: Option<String>,
}

/// Who a key is for: a member's id, identity version and public keys, the
/// ML-KEM one checked against their signature (crate::keyring).
pub struct Recipient<'a> {
    pub id: i64,
    pub version: i64,
    pub public_key: &'a str,
    pub kem_key: Option<&'a str>,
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

/// What the wrapper signs: in a hybrid envelope, the ML-KEM ciphertext
/// too, so it can't be dropped to leave an envelope that looks classic.
struct Signed<'a> {
    eph: &'a [u8],
    kct: &'a [u8],
    nonce: &'a [u8],
    ct: &'a [u8],
}

fn signed(label: &str, by: i64, kv: i64, s: Signed) -> Vec<u8> {
    [label.as_bytes(), format!("|{by}|{kv}").as_bytes(), s.eph, s.kct, s.nonce, s.ct].concat()
}

pub fn wrap(secret: &[u8; 32], conv_id: i64, epoch: i64, to: &Recipient, by: &Wrapper) -> Result<Envelope> {
    wrap_labeled(secret, &label(conv_id, epoch, to.id, to.version), to, by)
}

/// An envelope under any label: a conversation's (above) or a call's
/// (crate::call_key).
pub fn wrap_labeled(secret: &[u8; 32], label: &str, to: &Recipient, by: &Wrapper) -> Result<Envelope> {
    let eph = new_key();
    let (kct, kss) = match to.kem_key {
        Some(key) => kem::encapsulate(key).map(|(ct, ss)| (ct, Some(ss)))?,
        None => (Vec::new(), None),
    };
    let kek = kem::kek(ecdh(&eph, &load_public(to.public_key)?), kss, label);
    let (nonce, ct) = gcm_seal(&kek, secret, label.as_bytes());
    let eph_spki = spki(&eph.public_key());
    let data = signed(label, by.id, by.version, Signed { eph: &b64d(&eph_spki)?, kct: &kct, nonce: &nonce, ct: &ct });
    Ok(Envelope {
        eph: eph_spki,
        iv: b64e(&nonce),
        ct: b64e(&ct),
        by: by.id,
        kv: by.version,
        rv: to.version,
        sig: sign(&by.identity.signing, &data),
        kem: kss.map(|_| b64e(&kct)),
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
    let kct = env.kem.as_deref().map(b64d).transpose()?.unwrap_or_default();
    verify(
        wrapper_signing_key,
        &signed(label, env.by, env.kv, Signed { eph: &eph, kct: &kct, nonce: &nonce, ct: &ct }),
        &env.sig,
    )?;
    let kss = kem::received(me.kem.as_ref(), env.kem.as_deref())?;
    let kek = kem::kek(ecdh(&me.ecdh, &load_public(&env.eph)?), kss, label);
    key32(&gcm_open(&kek, &nonce, &ct, label.as_bytes())?).map_err(|_| Refused::Malformed("secret"))
}

pub fn new_secret() -> [u8; 32] {
    crate::codec::random::<32>()
}
