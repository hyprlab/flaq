//! Keys this app has seen, so a dishonest server can't swap someone's
//! unnoticed (docs/ENCRYPTION.md#trusting-keys): every identity version of
//! each person is pinned the first time it is seen; a newer version is a
//! password reset, expected; a version seen before with different keys is
//! not, and stays flagged until the two people compare security codes. A
//! verified pair keeps the code it was verified with, so it lapses by itself
//! when either identity changes. Kept beside the vault, per server and
//! account, readable only by the person, and forgotten at sign-out.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{ApiError, ApiResult};
use crate::keyring::{KeyVersion, Keyring};
use crate::safety::{Person, safety_code};

/// What a fresh answer from the server showed about someone's keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Nothing new, or the first look at them.
    Same,
    /// A new identity after a password reset: expected.
    Renewed,
    /// A version seen before, now with other keys: not expected.
    Swapped,
}

/// Where one account's pins live.
fn file_for(server: &str, user_id: i64) -> Option<PathBuf> {
    let digest = Sha256::digest(format!("{server}|{user_id}").as_bytes());
    let name: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    crate::vault::config_dir().map(|d| d.join("trust").join(format!("{name}.json")))
}

/// Forgets what one account pinned, at sign-out.
pub fn forget(server: &str, user_id: i64) {
    if let Some(path) = file_for(server, user_id) {
        let _ = std::fs::remove_file(path);
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pins {
    /// user id -> identity version -> [ECDH SPKI, signing SPKI].
    people: BTreeMap<i64, BTreeMap<i64, [String; 2]>>,
    /// user id -> identity version -> ML-KEM key, once seen signed: a
    /// server that stops listing it can't have apps wrap without it.
    kems: BTreeMap<i64, BTreeMap<i64, String>>,
    /// user id -> the security code compared and found the same.
    verified: BTreeMap<i64, String>,
    /// People whose keys changed in a way that isn't expected.
    changed: BTreeSet<i64>,
    /// People with a new identity since this app last said so.
    renewed: BTreeSet<i64>,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Pins {
    /// The pins for one account on one server, from disk.
    pub fn load(server: &str, user_id: i64) -> Self {
        let path = file_for(server, user_id);
        let mut pins: Pins = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        pins.path = path;
        pins
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        if let (Some(dir), Ok(bytes)) = (path.parent(), serde_json::to_vec(self)) {
            let _ = std::fs::create_dir_all(dir);
            let _ = crate::vault::write_private(path, &bytes);
        }
    }

    /// Pins what is new and flags a seen version whose keys differ. An ML-KEM
    /// key pinned before stands in for one the server no longer lists.
    pub fn note(&mut self, user_id: i64, versions: &mut [KeyVersion]) -> Seen {
        let (mut seen, mut pinned) = self.note_kems(user_id, versions);
        let known = self.people.entry(user_id).or_default();
        let (first, newest) = (known.is_empty(), known.keys().next_back().copied().unwrap_or(0));
        for v in versions.iter() {
            let keys = [v.public_key.clone(), v.signing_key.clone()];
            match known.get(&v.version) {
                Some(pinned) if *pinned != keys => seen = Seen::Swapped,
                Some(_) => {}
                None => {
                    if !first && v.version > newest && seen == Seen::Same {
                        seen = Seen::Renewed;
                    }
                    known.insert(v.version, keys);
                    pinned = true;
                }
            }
        }
        match seen {
            Seen::Swapped => _ = self.changed.insert(user_id),
            Seen::Renewed => _ = self.renewed.insert(user_id),
            Seen::Same if !pinned => return seen,
            Seen::Same => {}
        }
        self.save();
        seen
    }

    /// The ML-KEM half of `note`: whether a key differs from the one pinned,
    /// and whether one was pinned now.
    fn note_kems(&mut self, user_id: i64, versions: &mut [KeyVersion]) -> (Seen, bool) {
        let known = self.kems.entry(user_id).or_default();
        let (mut seen, mut pinned) = (Seen::Same, false);
        for v in versions.iter_mut() {
            match (&v.kem_key, known.get(&v.version)) {
                (Some(key), Some(was)) if key != was => {
                    seen = Seen::Swapped;
                    v.kem_key = Some(was.clone());
                }
                (Some(key), None) => {
                    known.insert(v.version, key.clone());
                    pinned = true;
                }
                (None, Some(was)) => v.kem_key = Some(was.clone()),
                _ => {}
            }
        }
        (seen, pinned)
    }

    pub fn changed(&self, user_id: i64) -> bool {
        self.changed.contains(&user_id)
    }

    pub fn renewed(&self, user_id: i64) -> bool {
        self.renewed.contains(&user_id)
    }

    /// The person was told about a renewed identity.
    pub fn dismiss_renewed(&mut self, user_id: i64) {
        if self.renewed.remove(&user_id) {
            self.save();
        }
    }

    pub fn verified(&self, user_id: i64, code: &str) -> bool {
        self.verified.get(&user_id).is_some_and(|c| c == code)
    }

    /// The two compared `code` and it matched: what the server lists now is
    /// accepted, and pinned in place of what it replaced.
    pub fn mark_verified(&mut self, user_id: i64, code: &str, now: &[KeyVersion]) {
        let known = self.people.entry(user_id).or_default();
        for v in now {
            known.insert(v.version, [v.public_key.clone(), v.signing_key.clone()]);
        }
        let kems = self.kems.entry(user_id).or_default();
        for v in now {
            if let Some(key) = &v.kem_key {
                kems.insert(v.version, key.clone());
            }
        }
        self.verified.insert(user_id, code.to_owned());
        self.changed.remove(&user_id);
        self.renewed.remove(&user_id);
        self.save();
    }
}

/// What this app knows about trusting one person.
#[derive(Clone, Debug)]
pub struct Trust {
    /// Twelve groups of five digits.
    pub code: Vec<String>,
    pub verified: bool,
    /// Their keys changed in a way that isn't expected.
    pub changed: bool,
    /// They have a new identity, after a password reset.
    pub renewed: bool,
}

impl Keyring {
    /// The security code with a person, from their newest identity as the
    /// server lists it now, and what was noticed about their keys. `accounts`
    /// is (mine, theirs), as `User::account_label` gives them.
    pub async fn trust_in(&self, user_id: i64, accounts: (&str, &str)) -> ApiResult<Trust> {
        let history = self.history(user_id, true).await?;
        let them =
            history.iter().max_by_key(|k| k.version).ok_or_else(|| ApiError::new(tr!("They have no keys yet.")))?;
        let me = self.identity();
        let (mine, signing) = (me.public_key(), me.signing_key());
        let a = Person { id: accounts.0, public_key: &mine, signing_key: &signing };
        let b = Person { id: accounts.1, public_key: &them.public_key, signing_key: &them.signing_key };
        let code = safety_code(&a, &b)?;
        let pins = self.pins.lock().unwrap();
        let joined = code.concat();
        Ok(Trust {
            verified: pins.verified(user_id, &joined),
            changed: pins.changed(user_id),
            renewed: pins.renewed(user_id),
            code,
        })
    }

    /// The two compared `code` and it matched.
    pub async fn mark_verified(&self, user_id: i64, code: &[String]) -> ApiResult<()> {
        let now = self.history(user_id, false).await?;
        self.pins.lock().unwrap().mark_verified(user_id, &code.concat(), &now);
        Ok(())
    }

    /// (changed unexpectedly, renewed), as far as this app has looked.
    pub fn flags(&self, user_id: i64) -> (bool, bool) {
        let pins = self.pins.lock().unwrap();
        (pins.changed(user_id), pins.renewed(user_id))
    }

    pub fn dismiss_renewed(&self, user_id: i64) {
        self.pins.lock().unwrap().dismiss_renewed(user_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kv(version: i64, k: &str) -> KeyVersion {
        KeyVersion {
            version,
            public_key: format!("ecdh-{k}"),
            signing_key: format!("sign-{k}"),
            kem_key: None,
            kem_sig: None,
        }
    }

    fn with_kem(mut v: KeyVersion, kem: &str) -> KeyVersion {
        v.kem_key = Some(kem.to_owned());
        v
    }

    #[test]
    fn a_kem_key_once_seen_stays_and_another_is_a_swap() {
        let mut pins = Pins::default();
        assert_eq!(pins.note(4, &mut [kv(1, "a")]), Seen::Same, "made before ML-KEM");
        assert_eq!(pins.note(4, &mut [with_kem(kv(1, "a"), "k1")]), Seen::Same, "added to the same identity");
        let mut dropped = [kv(1, "a")];
        assert_eq!(pins.note(4, &mut dropped), Seen::Same);
        assert_eq!(dropped[0].kem_key.as_deref(), Some("k1"), "the pinned key stands in for one not listed");
        let mut other = [with_kem(kv(1, "a"), "k2")];
        assert_eq!(pins.note(4, &mut other), Seen::Swapped);
        assert_eq!(other[0].kem_key.as_deref(), Some("k1"), "wrapped for the pinned key, not the new one");
    }

    #[test]
    fn a_first_look_with_several_versions_is_not_a_reset() {
        let mut pins = Pins::default();
        assert_eq!(pins.note(3, &mut [kv(1, "a"), kv(2, "b")]), Seen::Same);
        assert!(!pins.renewed(3));
    }

    #[test]
    fn a_reset_is_expected_and_a_swap_is_not() {
        let mut pins = Pins::default();
        assert_eq!(pins.note(7, &mut [kv(1, "a")]), Seen::Same, "the first look");
        assert_eq!(pins.note(7, &mut [kv(1, "a"), kv(2, "b")]), Seen::Renewed, "a password reset");
        assert!(pins.renewed(7) && !pins.changed(7));
        pins.dismiss_renewed(7);
        assert_eq!(pins.note(7, &mut [kv(1, "evil"), kv(2, "b")]), Seen::Swapped, "seen before, other keys");
        assert!(pins.changed(7) && !pins.renewed(7));
        pins.mark_verified(7, "12345", &[kv(1, "evil"), kv(2, "b")]);
        assert!(!pins.changed(7) && pins.verified(7, "12345") && !pins.verified(7, "99999"));
        assert_eq!(pins.note(7, &mut [kv(1, "evil"), kv(2, "b")]), Seen::Same);
    }
}
