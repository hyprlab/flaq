//! A server's record (docs/CONNECT.md#the-record): what it is called, who may
//! reach it and which Connects list it, signed with its key over the exact
//! bytes of the JSON, so no Connect can forge or change one. It holds no
//! address.

use chrono::{DateTime, Duration, Utc};
use p256::SecretKey;
use serde::{Deserialize, Serialize};

use crate::codec::{b64d, b64e, load_public, sign, spki, verify};
use crate::id::{id_for, id_of};
use crate::{Refused, Result};

/// The most bytes a record's body may have.
pub const MOST_BYTES: usize = 4096;
/// The longest a record may live.
pub const LONGEST: Duration = Duration::hours(24);
const LABEL: &[u8] = b"flaq/record|";

/// Who may be told the server's addresses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    /// Only apps holding an invite secret or a device's route secret.
    #[default]
    Invite,
    /// Anyone who asks.
    Public,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    pub v: u32,
    pub id: String,
    /// The server's public key, base64url SPKI.
    pub key: String,
    pub seq: u64,
    pub issued_at: String,
    pub expires_at: String,
    pub name: String,
    pub access: Access,
    /// The server's own HTTPS address, for one that has a domain too.
    pub https: Option<String>,
    /// The Connects it is listed on, by host.
    pub connect: Vec<String>,
}

/// As stored and handed out: the body's exact bytes and the signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub body: String,
    pub sig: String,
}

fn stamp(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn when(text: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text).map(|t| t.with_timezone(&Utc)).map_err(|_| Refused::Malformed("time"))
}

/// What the gate fills in; the rest comes from its key and the clock.
pub struct Draft<'a> {
    pub seq: u64,
    pub name: &'a str,
    pub access: Access,
    pub https: Option<&'a str>,
    pub connect: &'a [String],
}

/// A record for the server holding `key`, living `life` from `now`.
pub fn make(key: &SecretKey, draft: &Draft, now: DateTime<Utc>, life: Duration) -> Record {
    let public = key.public_key();
    let body = Body {
        v: 1,
        id: id_of(&public),
        key: spki(&public),
        seq: draft.seq,
        issued_at: stamp(now),
        expires_at: stamp(now + life.min(LONGEST)),
        name: draft.name.to_owned(),
        access: draft.access,
        https: draft.https.map(str::to_owned),
        connect: draft.connect.to_vec(),
    };
    let bytes = serde_json::to_vec(&body).expect("a record serializes");
    Record { sig: sign(key, &[LABEL, &bytes].concat()), body: b64e(&bytes) }
}

/// What an app or a Connect requires of a record beyond its signature.
#[derive(Default)]
pub struct Expect<'a> {
    /// The id asked for, or pinned.
    pub id: Option<&'a str>,
    /// The highest `seq` seen before for this id.
    pub seq: u64,
}

/// The body of a record that checks out: its size, signature, key and id,
/// the id and `seq` expected, and its times.
pub fn open(record: &Record, expect: &Expect, now: DateTime<Utc>) -> Result<Body> {
    let bytes = b64d(&record.body)?;
    if bytes.len() > MOST_BYTES {
        return Err(Refused::Record("too large"));
    }
    let body: Body = serde_json::from_slice(&bytes).map_err(|_| Refused::Malformed("record"))?;
    if body.v != 1 {
        return Err(Refused::Record("unknown version"));
    }
    verify(&body.key, &[LABEL, &bytes].concat(), &record.sig)?;
    load_public(&body.key)?;
    if id_for(&b64d(&body.key)?) != body.id {
        return Err(Refused::Record("key and id differ"));
    }
    if expect.id.is_some_and(|id| id != body.id) {
        return Err(Refused::Record("another server's"));
    }
    if body.seq < expect.seq {
        return Err(Refused::Record("older than one already seen"));
    }
    let (issued, expires) = (when(&body.issued_at)?, when(&body.expires_at)?);
    if expires <= now || expires - issued > LONGEST || issued > now + Duration::minutes(10) {
        return Err(Refused::Record("expired or out of date"));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::new_key;

    fn draft(seq: u64) -> Draft<'static> {
        Draft { seq, name: "Ana's server", access: Access::Invite, https: None, connect: &[] }
    }

    #[test]
    fn a_record_checks_out_and_a_changed_one_does_not() {
        let (key, now) = (new_key(), Utc::now());
        let record = make(&key, &draft(5), now, Duration::hours(1));
        let body = open(&record, &Expect::default(), now).unwrap();
        assert_eq!((body.seq, body.id.len()), (5, 26));

        let mut forged: Body = serde_json::from_slice(&b64d(&record.body).unwrap()).unwrap();
        forged.name = "Mallory".into();
        let tampered = Record { body: b64e(&serde_json::to_vec(&forged).unwrap()), ..record.clone() };
        assert!(matches!(open(&tampered, &Expect::default(), now), Err(Refused::Signature)));

        let other = make(&new_key(), &draft(9), now, Duration::hours(1));
        let pinned = Expect { id: Some(&body.id), seq: 0 };
        assert!(matches!(open(&other, &pinned, now), Err(Refused::Record("another server's"))));
        assert!(open(&record, &Expect { id: None, seq: 6 }, now).is_err(), "a rollback");
        assert!(open(&record, &Expect::default(), now + Duration::hours(2)).is_err(), "expired");
    }

    #[test]
    fn a_record_signed_by_another_key_than_its_own_is_refused() {
        let (key, thief, now) = (new_key(), new_key(), Utc::now());
        let record = make(&key, &draft(1), now, Duration::hours(1));
        let bytes = b64d(&record.body).unwrap();
        let stolen = Record { sig: sign(&thief, &[LABEL, &bytes].concat()), ..record };
        assert!(open(&stolen, &Expect::default(), now).is_err());
    }
}
