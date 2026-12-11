//! Passwords and the identity (docs/ENCRYPTION.md#passwords-and-the-identity).

use p256::SecretKey;
use serde::{Deserialize, Serialize};

use crate::codec::{b64d, b64e, gcm_open, gcm_seal, hkdf, load_private, new_key, pkcs8, spki};
use crate::kem::{self, Seed};
use crate::{Refused, Result};

/// What a password gives: the sign-in secret as sent, and two keys that
/// never leave the app, for the key backup and for the sealed list of the
/// account's servers (docs/IDENTITY.md).
pub struct Derived {
    pub auth: String,
    pub backupk: [u8; 32],
    pub listk: [u8; 32],
}

pub fn derive_all(password: &str, salt: &[u8], iterations: u32) -> Derived {
    let mut master = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(password.as_bytes(), salt, iterations, &mut master);
    Derived {
        auth: b64e(&hkdf(&master, "flaq/auth")),
        backupk: hkdf(&master, "flaq/backup"),
        listk: hkdf(&master, "flaq/servers"),
    }
}

/// (auth, backupk): the sign-in secret as sent, and the key the backup is
/// sealed with.
pub fn derive(password: &str, salt: &[u8], iterations: u32) -> (String, [u8; 32]) {
    let d = derive_all(password, salt, iterations);
    (d.auth, d.backupk)
}

/// A person's key pairs: ECDH and ML-KEM for receiving keys, ECDSA for
/// signing. `kem` is None for an identity made before ML-KEM, until an app
/// with the password adds one (crate::session::add_kem).
#[derive(Clone)]
pub struct Identity {
    pub ecdh: SecretKey,
    pub signing: SecretKey,
    pub kem: Option<Seed>,
}

#[derive(Serialize, Deserialize)]
struct Backup {
    ecdh: String,
    sign: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kem: Option<String>,
}

fn load_seed(text: &str) -> Result<Seed> {
    b64d(text)?.try_into().map_err(|_| Refused::Malformed("ML-KEM key"))
}

fn backup_aad(user_id: i64) -> Vec<u8> {
    format!("flaq/backup|{user_id}").into_bytes()
}

impl Identity {
    pub fn generate() -> Self {
        Self { ecdh: new_key(), signing: new_key(), kem: Some(kem::new_seed()) }
    }

    /// The ML-KEM public key, in base64url.
    pub fn kem_key(&self) -> Option<String> {
        self.kem.as_ref().map(kem::public_key)
    }

    /// The identity's signature over its ML-KEM key, which apps check.
    pub fn kem_sig(&self) -> Option<String> {
        let key = self.kem_key()?;
        Some(kem::signature(&self.signing, &key).expect("a key just encoded decodes"))
    }

    pub fn public_key(&self) -> String {
        spki(&self.ecdh.public_key())
    }

    pub fn signing_key(&self) -> String {
        spki(&self.signing.public_key())
    }

    pub fn backup(&self, backupk: &[u8; 32], user_id: i64) -> String {
        let keys = Backup { ecdh: pkcs8(&self.ecdh), sign: pkcs8(&self.signing), kem: self.export_kem() };
        let plain = serde_json::to_vec(&keys).expect("strings serialize");
        let (nonce, ct) = gcm_seal(backupk, &plain, &backup_aad(user_id));
        b64e(&[nonce.as_slice(), &ct].concat())
    }

    pub fn from_backup(backup: &str, backupk: &[u8; 32], user_id: i64) -> Result<Self> {
        let raw = b64d(backup)?;
        if raw.len() < 12 {
            return Err(Refused::Malformed("backup"));
        }
        let plain = gcm_open(backupk, &raw[..12], &raw[12..], &backup_aad(user_id))?;
        let keys: Backup = serde_json::from_slice(&plain).map_err(|_| Refused::Malformed("backup"))?;
        let kem = keys.kem.as_deref().map(load_seed).transpose()?;
        Ok(Self { ecdh: load_private(&keys.ecdh)?, signing: load_private(&keys.sign)?, kem })
    }

    /// The two P-256 private keys, for the platform's secure storage.
    pub fn export(&self) -> (String, String) {
        (pkcs8(&self.ecdh), pkcs8(&self.signing))
    }

    /// The ML-KEM seed, for the same storage, if the identity has one.
    pub fn export_kem(&self) -> Option<String> {
        self.kem.as_ref().map(|seed| b64e(seed))
    }

    pub fn import(ecdh: &str, signing: &str, kem: Option<&str>) -> Result<Self> {
        let kem = kem.map(load_seed).transpose()?;
        Ok(Self { ecdh: load_private(ecdh)?, signing: load_private(signing)?, kem })
    }

    /// What you wrote about someone, sealed so only your apps open it
    /// (docs/ENCRYPTION.md#notes).
    pub fn seal_note(&self, about_id: i64, text: &str) -> String {
        let (nonce, ct) = gcm_seal(&self.note_key(), text.as_bytes(), &note_aad(about_id));
        b64e(&[nonce.as_slice(), &ct].concat())
    }

    pub fn open_note(&self, about_id: i64, sealed: &str) -> Result<String> {
        let raw = b64d(sealed)?;
        if raw.len() < 12 {
            return Err(Refused::Malformed("note"));
        }
        let plain = gcm_open(&self.note_key(), &raw[..12], &raw[12..], &note_aad(about_id))?;
        String::from_utf8(plain).map_err(|_| Refused::Malformed("note"))
    }

    fn note_key(&self) -> [u8; 32] {
        hkdf(&self.ecdh.to_bytes(), "flaq/notes")
    }
}

fn note_aad(about_id: i64) -> Vec<u8> {
    format!("flaq/note|{about_id}").into_bytes()
}
