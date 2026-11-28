//! The control connection between a server's gate and a Connect
//! (docs/CONNECT.md#the-gate-and-connect): JSON messages, each framed by its
//! length as a 4-byte big-endian number, on one QUIC stream the gate opens.
//! The gate first proves it holds the server's key by signing Connect's
//! challenge, bound to Connect's host so the proof can't be replayed to
//! another Connect.

use serde::{Deserialize, Serialize};

use crate::admit::{Request, Sealed};
use crate::codec::{b64d, sign, verify};
use crate::record::Record;
use crate::{Refused, Result};

/// ALPN of the control connection.
pub const ALPN: &[u8] = b"flaq-connect/1";
/// ALPN of an app's connection to a server.
pub const APP_ALPN: &[u8] = b"flaq/1";
/// ALPN of an app's short connection to a Connect, to punch through.
pub const PUNCH_ALPN: &[u8] = b"flaq-punch/1";
/// ALPN of a gate's tunnel to its relay.
pub const RELAY_ALPN: &[u8] = b"flaq-relay/1";
/// The largest message either side sends.
pub const MOST_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Message {
    /// Gate: who it is.
    Hello { id: String, key: String },
    /// Connect: sign this.
    Challenge { nonce: String },
    /// Gate: the signature over the challenge.
    Proof { sig: String },
    /// Connect: the gate is listed, and this is the address it is seen from.
    Observed { addr: String },
    /// Gate: try a handshake to this address, which it believes is public.
    Probe { addr: String },
    /// Connect: whether that worked.
    ProbeResult { addr: String, ok: bool },
    /// Gate: a new record to store.
    Record { record: Record },
    /// Connect: an app's admission request.
    Admit {
        #[serde(rename = "ref")]
        reference: u64,
        request: Request,
    },
    /// Gate: the sealed answer, or none when the app may not reach it.
    Admitted {
        #[serde(rename = "ref")]
        reference: u64,
        answer: Option<Sealed>,
    },
    /// Connect: an app at `addr`, holding `ticket`, wants to punch through.
    Punch {
        #[serde(rename = "ref")]
        reference: u64,
        addr: String,
        ticket: String,
    },
    /// Gate: whether the ticket is one it gave out; if so it is sending to the app.
    Punched {
        #[serde(rename = "ref")]
        reference: u64,
        ok: bool,
    },
    /// App, on its own connection to a Connect: let me punch through to server `id`.
    PunchAsk { id: String, ticket: String },
    /// Connect: the server's outside address; send to it now.
    PunchGo { addr: String },
    /// Gate: list the server under `name` (empty: under none), with a
    /// way for the Connect's operator to reach its admin.
    Claim { name: String, contact: String },
    /// Connect: how that went.
    Claimed { name: String, ok: bool, error: String },
    /// Gate, to its relay: admit me with this access key.
    RelayHello { key: String },
    /// Relay: the public address apps reach the gate at, through the relay,
    /// and the bytes carried for this key this month.
    RelayReady { addr: String, used: u64, quota: u64 },
    /// Either side: what went wrong, for a person to read in a log.
    Error { error: String },
}

/// A message with its length in front.
pub fn frame(message: &Message) -> Vec<u8> {
    let json = serde_json::to_vec(message).expect("a message serializes");
    let mut out = (json.len() as u32).to_be_bytes().to_vec();
    out.extend(json);
    out
}

/// A frame's length from its first four bytes, if it isn't too large.
pub fn frame_len(head: [u8; 4]) -> Result<usize> {
    let len = u32::from_be_bytes(head) as usize;
    if len > MOST_BYTES {
        return Err(Refused::Malformed("control message too large"));
    }
    Ok(len)
}

pub fn parse(json: &[u8]) -> Result<Message> {
    serde_json::from_slice(json).map_err(|_| Refused::Malformed("control message"))
}

fn signed(host: &str, nonce: &str) -> Result<Vec<u8>> {
    Ok([b"flaq/control|".as_slice(), host.as_bytes(), &b64d(nonce)?].concat())
}

/// The gate's proof for Connect `host`'s challenge.
pub fn prove(key: &p256::SecretKey, host: &str, nonce: &str) -> Result<String> {
    Ok(sign(key, &signed(host, nonce)?))
}

/// Connect's check of that proof, against the key the gate said hello with.
pub fn check(key: &str, host: &str, nonce: &str, sig: &str) -> Result<()> {
    verify(key, &signed(host, nonce)?, sig)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{b64e, new_key, random, spki};

    #[test]
    fn messages_frame_and_parse_as_the_spec_spells_them() {
        let m = Message::Admitted { reference: 4, answer: None };
        let framed = frame(&m);
        let len = frame_len(framed[..4].try_into().unwrap()).unwrap();
        assert_eq!(parse(&framed[4..4 + len]).unwrap(), m);
        assert_eq!(String::from_utf8(framed[4..].to_vec()).unwrap(), r#"{"type":"admitted","ref":4,"answer":null}"#);
        assert!(frame_len((MOST_BYTES as u32 + 1).to_be_bytes()).is_err());
    }

    #[test]
    fn a_proof_holds_for_one_connect_only() {
        let (key, nonce) = (new_key(), b64e(&random::<16>()));
        let public = spki(&key.public_key());
        let sig = prove(&key, "connect.example", &nonce).unwrap();
        assert!(check(&public, "connect.example", &nonce, &sig).is_ok());
        assert!(check(&public, "connect.other.org", &nonce, &sig).is_err());
    }
}
