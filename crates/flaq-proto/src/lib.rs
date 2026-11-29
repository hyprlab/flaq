//! What every Flaq program shares: the cryptographic building blocks
//! (`codec`), and Flaq Connect's protocol from docs/CONNECT.md, byte for byte
//! as `tools/flaqproto.py` does it: a server's id, its signed record,
//! admission, and the messages between a gate and a Connect; and accounts
//! across servers from docs/IDENTITY.md.

pub mod account;
pub mod admit;
pub mod codec;
pub mod control;
pub mod id;
pub mod names;
pub mod record;
pub mod relay;
#[cfg(feature = "quic")]
pub mod tls;
#[cfg(feature = "quic")]
pub mod wire;

/// A signature or a ciphertext that doesn't check out, or a malformed value.
#[derive(Debug, thiserror::Error)]
pub enum Refused {
    #[error("bad signature")]
    Signature,
    #[error("ciphertext does not open")]
    Ciphertext,
    #[error("malformed {0}")]
    Malformed(&'static str),
    /// A record that is well formed but can't be accepted, and why.
    #[error("record refused: {0}")]
    Record(&'static str),
}

pub type Result<T> = std::result::Result<T, Refused>;
