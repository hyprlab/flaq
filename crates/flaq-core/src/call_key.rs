//! Call keys (docs/ENCRYPTION.md#calls): a random key for each generation of
//! a call, wrapped for each person in it, and the key its media frames are
//! sealed with. tools/flaqcall.py is the reference.

use crate::Result;
use crate::codec::hkdf;
use crate::envelope::{Envelope, Recipient, Wrapper, unwrap_labeled, wrap_labeled};
use crate::identity::Identity;

/// Which call key: the conversation, the call, and the generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation {
    pub conv_id: i64,
    pub call_id: i64,
    pub generation: i64,
}

fn label(at: Generation, recipient_id: i64, version: i64) -> String {
    format!("flaq/call|{}|{}|{}|{recipient_id}|{version}", at.conv_id, at.call_id, at.generation)
}

pub fn wrap(secret: &[u8; 32], at: Generation, to: &Recipient, by: &Wrapper) -> Result<Envelope> {
    wrap_labeled(secret, &label(at, to.id, to.version), to, by)
}

/// `wrapper_signing_key`: the signing key of identity `env.kv` of `env.by`;
/// the caller also checks that the wrapper is in the call.
pub fn unwrap(
    env: &Envelope,
    at: Generation,
    me_id: i64,
    version: i64,
    me: &Identity,
    wrapper_signing_key: &str,
) -> Result<[u8; 32]> {
    unwrap_labeled(env, &label(at, me_id, version), me, wrapper_signing_key)
}

/// What LiveKit's frame encryption is given for this generation.
pub fn media_key(secret: &[u8; 32], at: Generation) -> [u8; 32] {
    hkdf(secret, &format!("flaq/media|{}|{}|{}", at.conv_id, at.call_id, at.generation))
}
