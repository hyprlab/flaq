//! Accounts across servers (docs/IDENTITY.md): an account's id and handle,
//! the passport its home signs, the proofs its signing key makes when it
//! joins a server or moves home, and the sealed list of its servers.

use std::fmt;

use chrono::{DateTime, Duration, Utc};
use p256::SecretKey;
use serde::{Deserialize, Serialize};

use crate::codec::{b64d, b64e, gcm_open, gcm_seal, load_public, sign, verify};
use crate::id::{id_for, looks_like_id};
use crate::{Refused, Result};

/// The longest a passport may live.
pub const LONGEST: Duration = Duration::hours(24);
/// The most bytes a passport's body may have.
pub const MOST_BYTES: usize = 4096;
const PASSPORT: &[u8] = b"flaq/passport|";

/// The id of the account whose first signing key is `sign_spki` (base64url
/// SPKI): made as a server's id is, and kept when the keys change.
pub fn account_id(sign_spki: &str) -> Result<String> {
    Ok(id_for(&b64d(sign_spki)?))
}

/// `@name@home`: the account's name at its home, and the home's domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handle {
    pub name: String,
    pub home: String,
}

impl Handle {
    /// `@jason@connect.flaq.dev`, or the same without the first `@`.
    pub fn parse(text: &str) -> Result<Handle> {
        let text = text.trim().strip_prefix('@').unwrap_or(text.trim());
        let (name, home) = text.split_once('@').ok_or(Refused::Malformed("handle"))?;
        if !name_ok(name) || !home_ok(home) {
            return Err(Refused::Malformed("handle"));
        }
        Ok(Handle { name: name.to_owned(), home: home.to_owned() })
    }
}

impl fmt::Display for Handle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "@{}@{}", self.name, self.home)
    }
}

/// A username's rule on every Flaq server: a letter or digit, then up to 39
/// letters, digits, dots, dashes and underscores, all lower case.
pub fn name_ok(name: &str) -> bool {
    let first = name.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first
        && name.len() <= 40
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// A home: a lower-case host name, with a port for a server on one.
pub fn home_ok(home: &str) -> bool {
    let (host, port) = home.rsplit_once(':').map_or((home, None), |(h, p)| (h, Some(p)));
    let port_ok = port.is_none_or(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()));
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    port_ok && !host.is_empty() && host.len() <= 253 && host.split('.').all(label_ok)
}

/// An account's two public keys, base64url SPKI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Keys {
    pub ecdh: String,
    pub sign: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Body {
    pub v: u32,
    pub handle: String,
    pub account: String,
    pub keys: Keys,
    pub keys_version: u64,
    pub issued_at: String,
    pub expires_at: String,
}

/// As a home hands it out: the body's exact bytes and the home's signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passport {
    pub body: String,
    pub sig: String,
}

fn stamp(t: DateTime<Utc>) -> String {
    t.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn when(text: &str) -> Result<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text).map(|t| t.with_timezone(&Utc)).map_err(|_| Refused::Malformed("time"))
}

/// What a home vouches for.
pub struct Draft<'a> {
    pub handle: &'a Handle,
    pub account: &'a str,
    pub keys: &'a Keys,
    pub keys_version: u64,
}

/// A passport signed by the home holding `home_key`, living `life` from `now`.
pub fn issue(home_key: &SecretKey, draft: &Draft, now: DateTime<Utc>, life: Duration) -> Passport {
    let body = Body {
        v: 1,
        handle: draft.handle.to_string(),
        account: draft.account.to_owned(),
        keys: draft.keys.clone(),
        keys_version: draft.keys_version,
        issued_at: stamp(now),
        expires_at: stamp(now + life.min(LONGEST)),
    };
    let bytes = serde_json::to_vec(&body).expect("a passport serializes");
    Passport { sig: sign(home_key, &[PASSPORT, &bytes].concat()), body: b64e(&bytes) }
}

/// The body of a passport signed by the home whose key is `home_key`
/// (base64url SPKI), well formed and current; its handle, parsed.
pub fn open(passport: &Passport, home_key: &str, now: DateTime<Utc>) -> Result<(Body, Handle)> {
    let bytes = b64d(&passport.body)?;
    if bytes.len() > MOST_BYTES {
        return Err(Refused::Record("too large"));
    }
    verify(home_key, &[PASSPORT, &bytes].concat(), &passport.sig)?;
    let body: Body = serde_json::from_slice(&bytes).map_err(|_| Refused::Malformed("passport"))?;
    if body.v != 1 {
        return Err(Refused::Record("unknown version"));
    }
    let handle = Handle::parse(&body.handle)?;
    if !looks_like_id(&body.account) {
        return Err(Refused::Malformed("account id"));
    }
    load_public(&body.keys.ecdh)?;
    load_public(&body.keys.sign)?;
    let (issued, expires) = (when(&body.issued_at)?, when(&body.expires_at)?);
    if expires <= now || expires - issued > LONGEST || issued > now + Duration::minutes(10) {
        return Err(Refused::Record("expired or out of date"));
    }
    Ok((body, handle))
}

fn joining(server_id: &str, nonce: &str) -> Result<Vec<u8>> {
    Ok([b"flaq/join|".as_slice(), server_id.as_bytes(), &b64d(nonce)?].concat())
}

/// The account's proof, for server `server_id`'s challenge, that it holds
/// the signing key its passport names.
pub fn join_proof(sign_key: &SecretKey, server_id: &str, nonce: &str) -> Result<String> {
    Ok(sign(sign_key, &joining(server_id, nonce)?))
}

pub fn join_check(sign_spki: &str, server_id: &str, nonce: &str, sig: &str) -> Result<()> {
    verify(sign_spki, &joining(server_id, nonce)?, sig)
}

fn moving(account: &str, handle: &Handle) -> Vec<u8> {
    [b"flaq/move|".as_slice(), account.as_bytes(), handle.to_string().as_bytes()].concat()
}

/// The account's own word that it now lives at `handle`, so no home can
/// move it, or keep it, without its key.
pub fn move_proof(sign_key: &SecretKey, account: &str, handle: &Handle) -> String {
    sign(sign_key, &moving(account, handle))
}

pub fn move_check(sign_spki: &str, account: &str, handle: &Handle, sig: &str) -> Result<()> {
    verify(sign_spki, &moving(account, handle), sig)
}

/// The list of an account's servers, as its home keeps it: `listk` is
/// HKDF(master, "flaq/servers"), so only someone with the password opens it.
pub fn seal_servers(listk: &[u8; 32], account: &str, list: &[u8]) -> String {
    let (nonce, ct) = gcm_seal(listk, list, format!("flaq/servers|{account}").as_bytes());
    b64e(&[nonce.as_slice(), &ct].concat())
}

pub fn open_servers(listk: &[u8; 32], account: &str, sealed: &str) -> Result<Vec<u8>> {
    let raw = b64d(sealed)?;
    if raw.len() < 12 {
        return Err(Refused::Malformed("sealed list"));
    }
    gcm_open(listk, &raw[..12], &raw[12..], format!("flaq/servers|{account}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{new_key, random, spki};

    fn keys() -> (SecretKey, Keys) {
        let sign = new_key();
        (sign.clone(), Keys { ecdh: spki(&new_key().public_key()), sign: spki(&sign.public_key()) })
    }

    #[test]
    fn handles_follow_the_username_rule_and_a_hosts() {
        let h = Handle::parse("@jason@connect.flaq.dev").unwrap();
        assert_eq!((h.name.as_str(), h.home.as_str()), ("jason", "connect.flaq.dev"));
        assert_eq!(h.to_string(), "@jason@connect.flaq.dev");
        assert_eq!(Handle::parse("ana.b@anas-place.connect.flaq.dev").unwrap().name, "ana.b");
        assert!(Handle::parse("@dev@localhost:8105").is_ok());
        for bad in ["jason", "@Jason@x.dev", "@.jason@x.dev", "@jason@", "@jason@-x.dev", "@jason@x..dev", "@j@x.dev:"]
        {
            assert!(Handle::parse(bad).is_err(), "{bad}");
        }
        assert!(!name_ok(&"a".repeat(41)) && name_ok(&"a".repeat(40)));
    }

    #[test]
    fn a_passport_checks_out_and_a_changed_or_late_one_does_not() {
        let (home, now) = (new_key(), Utc::now());
        let (_, k) = keys();
        let handle = Handle::parse("@ana@home.example").unwrap();
        let account = account_id(&k.sign).unwrap();
        let draft = Draft { handle: &handle, account: &account, keys: &k, keys_version: 2 };
        let p = issue(&home, &draft, now, Duration::hours(30));
        let (body, h) = open(&p, &spki(&home.public_key()), now).unwrap();
        assert_eq!((h, body.keys_version, body.account.len()), (handle, 2, 26));
        assert!(open(&p, &spki(&new_key().public_key()), now).is_err(), "another home's key");
        assert!(open(&p, &spki(&home.public_key()), now + Duration::hours(25)).is_err(), "at most a day");
        let mut forged: Body = serde_json::from_slice(&b64d(&p.body).unwrap()).unwrap();
        forged.handle = "@mallory@home.example".into();
        let tampered = Passport { body: b64e(&serde_json::to_vec(&forged).unwrap()), ..p };
        assert!(open(&tampered, &spki(&home.public_key()), now).is_err());
    }

    #[test]
    fn proofs_bind_the_server_or_the_new_handle() {
        let (sign_key, k) = keys();
        let nonce = b64e(&random::<16>());
        let sig = join_proof(&sign_key, "server-a", &nonce).unwrap();
        assert!(join_check(&k.sign, "server-a", &nonce, &sig).is_ok());
        assert!(join_check(&k.sign, "server-b", &nonce, &sig).is_err(), "replayed to another server");
        let (to, elsewhere) = (Handle::parse("@ana@new.example").unwrap(), Handle::parse("@ana@evil.example").unwrap());
        let moved = move_proof(&sign_key, "acct", &to);
        assert!(move_check(&k.sign, "acct", &to, &moved).is_ok());
        assert!(move_check(&k.sign, "acct", &elsewhere, &moved).is_err());
    }

    #[test]
    fn the_server_list_opens_only_with_its_key_and_account() {
        let listk = random::<32>();
        let sealed = seal_servers(&listk, "acct", br#"[{"id":"x"}]"#);
        assert_eq!(open_servers(&listk, "acct", &sealed).unwrap(), br#"[{"id":"x"}]"#);
        assert!(open_servers(&listk, "other", &sealed).is_err());
        assert!(open_servers(&random::<32>(), "acct", &sealed).is_err());
    }
}
