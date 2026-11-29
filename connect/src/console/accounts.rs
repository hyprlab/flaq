//! The console's accounts: admins with a password, sessions in a cookie,
//! and one-time links that make an admin (the first one's is in the log).
//! Passwords are kept as PBKDF2-SHA256, session tokens and links only as
//! their SHA-256, so the database alone opens nothing.

use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use aws_lc_rs::{digest, pbkdf2};
use chrono::Utc;
use flaq_i18n::{tr, trn};
use flaq_proto::codec::{b64d, b64e, random};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::store::Store;

/// PBKDF2 rounds for a new password: the Messaging Server's own.
const ROUNDS: u32 = if cfg!(test) { 1_000 } else { 600_000 };
const SESSION_DAYS: i64 = 30;
const LINK_HOURS: i64 = 24;
pub const SHORTEST_PASSWORD: usize = 10;
const LONGEST_NAME: usize = 80;
/// Failed sign-ins an account, or an address, may have in a quarter hour.
const MOST_FAILURES: usize = 8;
const FAILURE_WINDOW: Duration = Duration::from_secs(900);

/// The admin a session belongs to.
pub struct Admin {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub csrf: String,
}

#[derive(Serialize)]
pub struct Listed {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub created_at: String,
    pub seen_at: String,
}

pub(crate) fn fingerprint(token: &str) -> String {
    digest::digest(&digest::SHA256, token.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

pub fn hash_password(password: &str) -> String {
    let salt = random::<16>();
    let mut out = [0u8; 32];
    let rounds = NonZeroU32::new(ROUNDS).unwrap();
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, password.as_bytes(), &mut out);
    format!("pbkdf2-sha256${ROUNDS}${}${}", b64e(&salt), b64e(&out))
}

pub(crate) fn password_holds(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    let [_, rounds, salt, hash] = parts[..] else { return false };
    let (Ok(rounds), Ok(salt), Ok(hash)) = (rounds.parse::<u32>(), b64d(salt), b64d(hash)) else { return false };
    let Some(rounds) = NonZeroU32::new(rounds) else { return false };
    pbkdf2::verify(pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, password.as_bytes(), &hash).is_ok()
}

/// What is wrong with a new account's details, for the person making it.
pub fn problem(name: &str, email: &str, password: &str) -> Option<String> {
    if name.trim().is_empty() || name.chars().count() > LONGEST_NAME {
        Some(trn!("Give your name, up to {n} character.", "Give your name, up to {n} characters.", LONGEST_NAME))
    } else if !email.contains('@') || email.len() > 120 || email.contains(char::is_whitespace) {
        Some(tr!("That is not an email address."))
    } else {
        weak(password)
    }
}

pub fn weak(password: &str) -> Option<String> {
    (password.chars().count() < SHORTEST_PASSWORD).then(|| {
        trn!(
            "Use a password of at least {n} character.",
            "Use a password of at least {n} characters.",
            SHORTEST_PASSWORD
        )
    })
}

pub fn any_admin(store: &Store) -> bool {
    store.db().query_row("SELECT 1 FROM admins LIMIT 1", [], |_| Ok(())).optional().ok().flatten().is_some()
}

/// A one-time link that makes an admin, good for a day.
pub fn new_link(store: &Store, host: &str) -> anyhow::Result<String> {
    let token = b64e(&random::<24>());
    let expires = (Utc::now() + chrono::Duration::hours(LINK_HOURS)).to_rfc3339();
    store
        .db()
        .execute("INSERT INTO links (token, expires_at) VALUES (?1, ?2)", params![fingerprint(&token), expires])?;
    Ok(format!("https://{host}/admin/setup#{token}"))
}

/// At a start with no admin yet: the link that makes the first, replacing
/// any earlier one, for the log.
pub fn first_link(store: &Store, host: &str) -> anyhow::Result<Option<String>> {
    if any_admin(store) {
        return Ok(None);
    }
    store.db().execute("DELETE FROM links", [])?;
    new_link(store, host).map(Some)
}

fn take_link(db: &Connection, token: &str) -> bool {
    let _ = db.execute("DELETE FROM links WHERE expires_at < ?1", [now()]);
    db.execute("DELETE FROM links WHERE token = ?1", [fingerprint(token)]).is_ok_and(|n| n == 1)
}

/// Makes an admin with the one-time link `token`.
pub fn create(store: &Store, token: &str, name: &str, email: &str, password: &str) -> Result<i64, String> {
    if let Some(why) = problem(name, email, password) {
        return Err(why);
    }
    let hash = hash_password(password);
    let db = store.db();
    let taken = db.query_row("SELECT 1 FROM admins WHERE email = ?1", [email], |_| Ok(())).optional();
    if taken.map_err(|e| e.to_string())?.is_some() {
        return Err(tr!("There is already an admin with that email."));
    }
    if !take_link(&db, token) {
        return Err(tr!("This link has been used, or is more than a day old. Ask for a new one."));
    }
    db.execute(
        "INSERT INTO admins (email, name, hash, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![email.trim(), name.trim(), hash, now()],
    )
    .map_err(|e| e.to_string())?;
    Ok(db.last_insert_rowid())
}

/// Compared against when no admin has the email, so both take as long.
static NOBODY: LazyLock<String> = LazyLock::new(|| hash_password("nobody"));

/// The admin whose email and password these are.
pub fn sign_in(store: &Store, email: &str, password: &str) -> Option<i64> {
    let row: Option<(i64, String)> = store
        .db()
        .query_row("SELECT id, hash FROM admins WHERE email = ?1", [email.trim()], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .ok()
        .flatten();
    match row {
        Some((id, hash)) => password_holds(password, &hash).then_some(id),
        None => {
            password_holds(password, &NOBODY);
            None
        }
    }
}

/// A new session for `admin`: the cookie's token.
pub fn open_session(store: &Store, admin: i64) -> anyhow::Result<String> {
    let (token, csrf) = (b64e(&random::<32>()), b64e(&random::<18>()));
    let expires = (Utc::now() + chrono::Duration::days(SESSION_DAYS)).to_rfc3339();
    let db = store.db();
    db.execute("DELETE FROM sessions WHERE expires_at < ?1", [now()])?;
    db.execute(
        "INSERT INTO sessions (token, admin, csrf, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![fingerprint(&token), admin, csrf, expires],
    )?;
    db.execute("UPDATE admins SET seen_at = ?1 WHERE id = ?2", params![now(), admin])?;
    Ok(token)
}

pub fn session(store: &Store, token: &str) -> Option<Admin> {
    let sql = "SELECT a.id, a.name, a.email, s.csrf FROM sessions s JOIN admins a ON a.id = s.admin
               WHERE s.token = ?1 AND s.expires_at > ?2";
    let row = |r: &rusqlite::Row| Ok(Admin { id: r.get(0)?, name: r.get(1)?, email: r.get(2)?, csrf: r.get(3)? });
    store.db().query_row(sql, params![fingerprint(token), now()], row).optional().ok().flatten()
}

pub fn close_session(store: &Store, token: &str) {
    let _ = store.db().execute("DELETE FROM sessions WHERE token = ?1", [fingerprint(token)]);
}

/// Changes `admin`'s password and ends their other sessions.
pub fn change_password(store: &Store, admin: i64, token: &str, current: &str, new: &str) -> Result<(), String> {
    if let Some(why) = weak(new) {
        return Err(why);
    }
    let hash: String = store
        .db()
        .query_row("SELECT hash FROM admins WHERE id = ?1", [admin], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !password_holds(current, &hash) {
        return Err(tr!("That is not your current password."));
    }
    let new = hash_password(new);
    let db = store.db();
    db.execute("UPDATE admins SET hash = ?1 WHERE id = ?2", params![new, admin]).map_err(|e| e.to_string())?;
    db.execute("DELETE FROM sessions WHERE admin = ?1 AND token != ?2", params![admin, fingerprint(token)])
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list(store: &Store) -> Vec<Listed> {
    let db = store.db();
    let Ok(mut query) = db.prepare("SELECT id, name, email, created_at, seen_at FROM admins ORDER BY id") else {
        return Vec::new();
    };
    let row = |r: &rusqlite::Row| {
        Ok(Listed { id: r.get(0)?, name: r.get(1)?, email: r.get(2)?, created_at: r.get(3)?, seen_at: r.get(4)? })
    };
    query.query_map([], row).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
}

/// Removes admin `id`, who isn't the one asking, with their sessions.
pub fn remove(store: &Store, me: i64, id: i64) -> Result<(), String> {
    if me == id {
        return Err(tr!("You cannot remove yourself. Another admin can."));
    }
    match store.db().execute("DELETE FROM admins WHERE id = ?1", [id]) {
        Ok(1) => Ok(()),
        _ => Err(tr!("There is no such admin.")),
    }
}

/// Failed sign-ins, by account and by address, to slow guessing down.
static FAILURES: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> = LazyLock::new(Mutex::default);

fn keys(email: &str, ip: IpAddr) -> [String; 2] {
    [format!("email:{}", email.trim().to_lowercase()), format!("ip:{ip}")]
}

pub fn throttled(email: &str, ip: IpAddr) -> bool {
    let mut failures = FAILURES.lock().unwrap();
    failures.retain(|_, times| {
        times.retain(|t| t.elapsed() < FAILURE_WINDOW);
        !times.is_empty()
    });
    keys(email, ip).iter().any(|k| failures.get(k).is_some_and(|t| t.len() >= MOST_FAILURES))
}

pub fn failed(email: &str, ip: IpAddr) {
    let mut failures = FAILURES.lock().unwrap();
    for key in keys(email, ip) {
        failures.entry(key).or_default().push(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn store() -> Store {
        Store::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn a_link_makes_one_admin_and_only_once() {
        let store = store();
        let link = first_link(&store, "connect.test").unwrap().unwrap();
        let token = link.split_once('#').unwrap().1;
        assert!(create(&store, token, "Ana", "ana@example.com", "short").is_err(), "too short a password");
        let id = create(&store, token, "Ana", "ana@example.com", "long enough password").unwrap();
        assert!(create(&store, token, "Bo", "bo@example.com", "long enough password").is_err(), "used once");
        assert!(first_link(&store, "connect.test").unwrap().is_none(), "no link once there is an admin");
        assert_eq!(sign_in(&store, "ANA@example.com ", "long enough password"), Some(id));
        assert_eq!(sign_in(&store, "ana@example.com", "wrong password!"), None);
        assert_eq!(sign_in(&store, "nobody@example.com", "long enough password"), None);
    }

    #[test]
    fn a_session_opens_closes_and_a_new_password_ends_the_others() {
        let store = store();
        let link = new_link(&store, "connect.test").unwrap();
        let id = create(&store, link.split_once('#').unwrap().1, "Ana", "ana@example.com", "first password").unwrap();
        let (here, there) = (open_session(&store, id).unwrap(), open_session(&store, id).unwrap());
        assert_eq!(session(&store, &here).unwrap().email, "ana@example.com");
        assert!(change_password(&store, id, &here, "wrong", "second password").is_err());
        change_password(&store, id, &here, "first password", "second password").unwrap();
        assert!(session(&store, &here).is_some() && session(&store, &there).is_none());
        close_session(&store, &here);
        assert!(session(&store, &here).is_none());
        assert_eq!(remove(&store, id, id), Err("You cannot remove yourself. Another admin can.".into()));
    }

    #[test]
    fn guessing_is_slowed_by_account_and_by_address() {
        let ip: IpAddr = "192.0.2.7".parse().unwrap();
        for _ in 0..MOST_FAILURES {
            assert!(!throttled("guess@example.com", ip));
            failed("guess@example.com", ip);
        }
        assert!(throttled("guess@example.com", "192.0.2.8".parse().unwrap()), "the account");
        assert!(throttled("other@example.com", ip), "the address");
    }
}
