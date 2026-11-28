//! Admission (docs/CONNECT.md#reaching-a-server-admission): how an app that
//! may reach a server learns its addresses, through a Connect that can read
//! neither the request's secret nor the answer. The app proves it holds an
//! invite secret or its device's route secret; the server answers sealed to
//! a fresh key of the app's, with a key only the server's own derives.

use hmac::{Hmac, Mac};
use p256::SecretKey;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::codec::{b64d, b64e, ecdh, gcm_open, gcm_seal, hkdf, load_public, new_key, random, spki};
use crate::{Refused, Result};

const AAD: &[u8] = b"flaq/admit";

/// How the app says it may reach the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Invite,
    Device,
    Public,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    /// A fresh P-256 public key of the app's, base64url SPKI.
    pub eph: String,
    pub nonce: String,
    pub by: By,
    /// The app's token id, for `Device`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<String>,
}

/// One way to reach the server, in the order to try them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Route {
    /// A public address and port, checked from outside by a Connect.
    Quic { addr: String },
    /// Both sides behind routers: punch through this Connect.
    Punch { via: String },
    /// The server's relay; then it is the only route.
    Relay { addr: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub routes: Vec<Route>,
    /// Changes whenever the invite link is reset.
    pub invite_epoch: u64,
    /// What the app shows a Connect to punch through to the server: it
    /// proves this app was admitted, so only such an app learns where to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<String>,
}

/// The answer as it crosses the Connect.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sealed {
    pub iv: String,
    pub ct: String,
}

/// The secret an app proves it holds.
pub enum Secret<'a> {
    Invite(&'a [u8]),
    Device(i64, &'a [u8]),
    Public,
}

fn proof(secret: &[u8], id: &str, eph: &[u8], nonce: &[u8]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC takes any key");
    for part in [b"flaq/admit|".as_slice(), id.as_bytes(), eph, nonce] {
        mac.update(part);
    }
    mac
}

fn key_for(shared: &[u8; 32], id: &str, nonce: &str) -> [u8; 32] {
    hkdf(shared, &format!("flaq/admit|{id}|{nonce}"))
}

/// What the app keeps while its request is out, to open the answer.
pub struct Pending {
    eph: SecretKey,
    request: Request,
}

/// A request to reach server `id`, and what opens its answer.
pub fn ask(id: &str, secret: &Secret) -> Pending {
    let (eph, nonce) = (new_key(), random::<16>());
    let eph_spki = spki(&eph.public_key());
    let raw = b64d(&eph_spki).expect("our own encoding");
    let (by, device, key) = match secret {
        Secret::Invite(s) => (By::Invite, None, Some(*s)),
        Secret::Device(token, s) => (By::Device, Some(*token), Some(*s)),
        Secret::Public => (By::Public, None, None),
    };
    let proof = key.map(|s| b64e(&proof(s, id, &raw, &nonce).finalize().into_bytes()));
    let request = Request { id: id.to_owned(), eph: eph_spki, nonce: b64e(&nonce), by, device, proof };
    Pending { eph, request }
}

impl Pending {
    /// A request made elsewhere, with its key: for checking vectors.
    pub fn resume(eph: SecretKey, request: Request) -> Self {
        Self { eph, request }
    }

    /// The ephemeral key, exported for checking vectors.
    pub fn eph(&self) -> &SecretKey {
        &self.eph
    }

    pub fn request(&self) -> &Request {
        &self.request
    }

    /// The routes, if the server, and only the server, sealed them.
    pub fn open(&self, server_key: &str, sealed: &Sealed) -> Result<Answer> {
        let shared = ecdh(&self.eph, &load_public(server_key)?);
        let key = key_for(&shared, &self.request.id, &self.request.nonce);
        let plain = gcm_open(&key, &b64d(&sealed.iv)?, &b64d(&sealed.ct)?, AAD)?;
        serde_json::from_slice(&plain).map_err(|_| Refused::Malformed("admission answer"))
    }
}

/// The server's check: `secret` is what it holds for the request's `by`,
/// none for `Public`, which proves nothing (whether the server is public is
/// the caller's to check). Compared in constant time.
pub fn proven(request: &Request, secret: Option<&[u8]>) -> bool {
    let (Some(secret), Some(given)) = (secret, &request.proof) else { return request.by == By::Public };
    let (Ok(eph), Ok(nonce), Ok(given)) = (b64d(&request.eph), b64d(&request.nonce), b64d(given)) else {
        return false;
    };
    request.by != By::Public && proof(secret, &request.id, &eph, &nonce).verify_slice(&given).is_ok()
}

/// The server's answer, sealed to the request's key.
pub fn seal(server: &SecretKey, request: &Request, answer: &Answer) -> Result<Sealed> {
    let shared = ecdh(server, &load_public(&request.eph)?);
    let key = key_for(&shared, &request.id, &request.nonce);
    let (iv, ct) = gcm_seal(&key, &serde_json::to_vec(answer).expect("an answer serializes"), AAD);
    Ok(Sealed { iv: b64e(&iv), ct: b64e(&ct) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::id_of;

    fn answer() -> Answer {
        Answer { routes: vec![Route::Quic { addr: "203.0.113.5:4433".into() }], invite_epoch: 3, ticket: None }
    }

    #[test]
    fn an_invited_app_gets_routes_only_the_server_could_seal() {
        let server = new_key();
        let (id, key) = (id_of(&server.public_key()), spki(&server.public_key()));
        let invite = random::<32>();
        let pending = ask(&id, &Secret::Invite(&invite));
        assert!(proven(pending.request(), Some(&invite)));
        assert!(!proven(pending.request(), Some(&random::<32>())), "an old or wrong link");
        let sealed = seal(&server, pending.request(), &answer()).unwrap();
        assert_eq!(pending.open(&key, &sealed).unwrap(), answer());

        let impostor = new_key();
        let faked = seal(&impostor, pending.request(), &answer()).unwrap();
        assert!(pending.open(&key, &faked).is_err(), "a Connect can't answer for the server");
    }

    #[test]
    fn public_asks_prove_nothing_and_proofs_cant_be_moved() {
        let server = new_key();
        let id = id_of(&server.public_key());
        let open_ask = ask(&id, &Secret::Public);
        assert!(proven(open_ask.request(), None) && open_ask.request().proof.is_none());
        let device = random::<32>();
        let mut moved = ask(&id, &Secret::Device(7, &device)).request().clone();
        assert!(proven(&moved, Some(&device)));
        moved.id = id_of(&new_key().public_key());
        assert!(!proven(&moved, Some(&device)), "bound to the server's id");
    }
}
