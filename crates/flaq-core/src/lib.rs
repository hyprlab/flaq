//! Flaq without a user interface, for every app: the end-to-end encryption
//! in docs/ENCRYPTION.md, byte for byte as `tools/flaqcrypto.py` does it, and
//! the client for the API in docs/API.md.

pub mod api;
pub mod codec;
pub mod conversation;
pub mod emoji;
pub mod envelope;
pub mod file;
pub mod identity;
pub mod keyring;
pub mod lists;
pub mod markup;
pub mod members;
pub mod message;
pub mod models;
pub mod notify;
pub mod outgoing;
pub mod safety;
pub mod search;
pub mod session;
pub mod socket;
pub mod trust;
pub mod uploads;
pub mod vault;

/// A signature or a ciphertext that doesn't check out, or a malformed value.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("bad signature")]
    Signature,
    #[error("ciphertext does not open")]
    Ciphertext,
    #[error("malformed {0}")]
    Malformed(&'static str),
}

pub type Result<T> = std::result::Result<T, Refused>;
