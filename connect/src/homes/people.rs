//! The people whose home is this Connect (docs/IDENTITY.md), their devices,
//! and the one-time links emailed to them. What a password gives is kept as
//! a slow hash; device tokens and links only as their SHA-256.

use aws_lc_rs::hmac;
use chrono::{Duration, Utc};
use flaq_i18n::tr;
use flaq_proto::codec::{b64e, random};
use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;

use crate::console::accounts::{fingerprint, hash_password, password_holds};
use crate::store::Store;

/// PBKDF2 iterations the apps derive with: the Messaging Server's own.
pub const ITERATIONS: u32 = if cfg!(test) { 1_000 } else { 600_000 };
const LINK_HOURS: i64 = 1;

pub struct Person {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub display: String,
    pub salt: String,
    pub hash: String,
    pub account: Option<String>,
    pub public_key: Option<String>,
    pub signing_key: Option<String>,
    pub key_backup: Option<String>,
    pub keys_version: i64,
    pub servers: Option<String>,
    pub confirmed: bool,
}

const COLUMNS: &str = "id, name, email, display, salt, hash, account, public_key, signing_key, key_backup, \
                       keys_version, servers, confirmed";

fn person(row: &Row) -> rusqlite::Result<Person> {
    Ok(Person {
        id: row.get(0)?,
        name: row.get(1)?,
        email: row.get(2)?,
        display: row.get(3)?,
        salt: row.get(4)?,
        hash: row.get(5)?,
        account: row.get(6)?,
        public_key: row.get(7)?,
        signing_key: row.get(8)?,
        key_backup: row.get(9)?,
        keys_version: row.get(10)?,
        servers: row.get(11)?,
        confirmed: row.get::<_, i64>(12)? != 0,
    })
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn one(store: &Store, filter: &str, value: &dyn rusqlite::ToSql) -> Option<Person> {
    let db = store.db();
    let sql = format!("SELECT {COLUMNS} FROM people WHERE {filter}");
    db.query_row(&sql, [value], person).optional().ok().flatten()
}

/// The person `who` names: an email address, a handle or its name alone.
pub fn find(store: &Store, who: &str) -> Option<Person> {
    let who = who.trim().to_lowercase();
    let name = who.strip_prefix('@').unwrap_or(&who);
    let name = name.split('@').next().unwrap_or(name);
    one(store, "email = ?1", &who).or_else(|| one(store, "name = ?1", &name))
}

pub fn by_id(store: &Store, id: i64) -> Option<Person> {
    one(store, "id = ?1", &id)
}

/// The person a device's token belongs to, and the device's id.
pub fn by_token(store: &Store, token: &str) -> Option<(Person, i64)> {
    let (device, id): (i64, i64) = {
        let db = store.db();
        let found = db.query_row("SELECT id, person FROM devices WHERE token = ?1", [fingerprint(token)], |r| {
            Ok((r.get(0)?, r.get(1)?))
        });
        found.optional().ok().flatten()?
    };
    let _ = store.db().execute("UPDATE devices SET seen_at = ?1 WHERE id = ?2", params![now(), device]);
    Some((by_id(store, id)?, device))
}

/// A salt for `who` that stays the same, for an address with no account
/// too, so the answer doesn't say who has one.
pub fn salt_for(store: &Store, who: &str) -> String {
    let secret = store.setting("salt_secret").unwrap_or_else(|| {
        let made = b64e(&random::<32>());
        let _ = store.set_setting("salt_secret", &made);
        made
    });
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    b64e(&hmac::sign(&key, who.trim().to_lowercase().as_bytes()).as_ref()[..16])
}

/// Names a handle can't take: on a server they already mean a group of people.
const RESERVED: [&str; 3] = ["channel", "here", "everyone"];

/// Why a handle someone chose can't be theirs: the Messaging Server's rules
/// for usernames, and free here. None when it can.
pub fn name_problem(store: &Store, name: &str) -> Option<(bool, String)> {
    let mut chars = name.chars();
    let first = chars.next().is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c));
    if !first || !rest || name.len() > 40 {
        let rules =
            tr!("Usernames use lower-case letters, numbers, dots, dashes and underscores, up to 40 characters.");
        return Some((false, rules));
    }
    if RESERVED.contains(&name) || one(store, "name = ?1", &name).is_some() {
        return Some((true, tr!("@{handle} is taken.", handle = name)));
    }
    None
}

/// A name for the handle, from `wanted`, made free with a number if taken.
pub fn free_name(store: &Store, wanted: &str) -> String {
    let base: String = wanted
        .split('@')
        .next()
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(*c))
        .take(36)
        .collect();
    let base = base.trim_matches(|c| "._-".contains(c)).to_owned();
    let base = if base.is_empty() { "person".to_owned() } else { base };
    (1..).map(|n| if n == 1 { base.clone() } else { format!("{base}{n}") }).find(|n| find(store, n).is_none()).unwrap()
}

/// A new account, with the handle its person chose, or one made from the
/// email address for an app too old to ask.
pub fn create(store: &Store, email: &str, chosen: Option<&str>, display: &str, auth: &str) -> anyhow::Result<i64> {
    let name = chosen.map(str::to_owned).unwrap_or_else(|| free_name(store, email));
    let salt = salt_for(store, email);
    let db = store.db();
    db.execute(
        "INSERT INTO people (name, email, display, salt, iterations, hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![name, email.trim().to_lowercase(), display, salt, ITERATIONS, hash_password(auth), now()],
    )?;
    Ok(db.last_insert_rowid())
}

pub fn holds(person: &Person, auth: &str) -> bool {
    password_holds(auth, &person.hash)
}

/// A token for a new device, shown once.
pub fn open_device(store: &Store, person: i64, name: &str) -> anyhow::Result<(String, i64)> {
    let token = format!("flaq_{}", b64e(&random::<32>()));
    let db = store.db();
    let name: String = name.chars().take(120).collect();
    db.execute(
        "INSERT INTO devices (token, person, name, created_at) VALUES (?1, ?2, ?3, ?4)",
        params![fingerprint(&token), person, name, now()],
    )?;
    Ok((token, db.last_insert_rowid()))
}

#[derive(Serialize)]
pub struct Device {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub last_used_at: Option<String>,
    pub current: bool,
}

pub fn devices(store: &Store, person: i64, current: i64) -> Vec<Device> {
    let db = store.db();
    let Ok(mut q) = db.prepare("SELECT id, name, created_at, seen_at FROM devices WHERE person = ?1 ORDER BY id DESC")
    else {
        return vec![];
    };
    let rows = q.query_map([person], |r| {
        let seen: String = r.get(3)?;
        let id: i64 = r.get(0)?;
        Ok(Device {
            id,
            name: r.get(1)?,
            created_at: r.get(2)?,
            last_used_at: (!seen.is_empty()).then_some(seen),
            current: id == current,
        })
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}

/// Signs devices out: one, every one but `keep`, or all.
pub fn close_devices(store: &Store, person: i64, only: Option<i64>, keep: Option<i64>) -> anyhow::Result<()> {
    store.db().execute(
        "DELETE FROM devices WHERE person = ?1 AND (?2 IS NULL OR id = ?2) AND (?3 IS NULL OR id != ?3)",
        params![person, only, keep],
    )?;
    Ok(())
}

/// The first identity, or the next after a reset: its version. One moving
/// in from another home brings its account id and version (`moved`).
pub fn set_identity(
    store: &Store,
    id: i64,
    keys: [&str; 3],
    account: &str,
    moved: bool,
    version: i64,
) -> anyhow::Result<i64> {
    let db = store.db();
    db.execute(
        "UPDATE people SET public_key = ?1, signing_key = ?2, key_backup = ?3,
         keys_version = CASE WHEN ?6 THEN ?7 ELSE keys_version + 1 END,
         account = CASE WHEN ?6 THEN ?4 ELSE COALESCE(account, ?4) END WHERE id = ?5",
        params![keys[0], keys[1], keys[2], account, id, moved, version],
    )?;
    Ok(db.query_row("SELECT keys_version FROM people WHERE id = ?1", [id], |r| r.get(0))?)
}

pub fn set(store: &Store, id: i64, column: &str, value: Option<&str>) -> anyhow::Result<()> {
    let column = match column {
        "servers" | "key_backup" | "display" => column,
        _ => anyhow::bail!("not a column people change"),
    };
    store.db().execute(&format!("UPDATE people SET {column} = ?1 WHERE id = ?2"), params![value, id])?;
    Ok(())
}

pub fn set_password(store: &Store, id: i64, auth: &str) -> anyhow::Result<()> {
    store.db().execute("UPDATE people SET hash = ?1 WHERE id = ?2", params![hash_password(auth), id])?;
    Ok(())
}

/// After a reset nobody can open the old backup: the next sign-in makes a
/// new identity, at the next version.
pub fn forget_identity(store: &Store, id: i64) -> anyhow::Result<()> {
    store
        .db()
        .execute("UPDATE people SET public_key = NULL, signing_key = NULL, key_backup = NULL WHERE id = ?1", [id])?;
    Ok(())
}

pub fn confirm(store: &Store, id: i64) -> anyhow::Result<()> {
    store.db().execute("UPDATE people SET confirmed = 1 WHERE id = ?1", [id])?;
    Ok(())
}

pub fn delete(store: &Store, id: i64) -> anyhow::Result<()> {
    store.db().execute("DELETE FROM people WHERE id = ?1", [id])?;
    Ok(())
}

/// A one-time link of `kind` for the person, good for an hour: the token.
pub fn new_link(store: &Store, person: i64, kind: &str) -> anyhow::Result<String> {
    let token = b64e(&random::<24>());
    let expires = (Utc::now() + Duration::hours(LINK_HOURS)).to_rfc3339();
    let db = store.db();
    db.execute("DELETE FROM mail_links WHERE expires_at < ?1", [now()])?;
    db.execute(
        "INSERT INTO mail_links (token, person, kind, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![fingerprint(&token), person, kind, expires],
    )?;
    Ok(token)
}

/// The person a live link of `kind` is for, without using it up.
pub fn link(store: &Store, token: &str, kind: &str) -> Option<Person> {
    let found: Option<i64> = {
        let db = store.db();
        let sql = "SELECT person FROM mail_links WHERE token = ?1 AND kind = ?2 AND expires_at > ?3";
        db.query_row(sql, params![fingerprint(token), kind, now()], |r| r.get(0)).optional().ok().flatten()
    };
    by_id(store, found?)
}

/// Uses a link up: it works once.
pub fn use_link(store: &Store, token: &str) {
    let _ = store.db().execute("DELETE FROM mail_links WHERE token = ?1", [fingerprint(token)]);
}

#[derive(Serialize)]
pub struct Listed {
    pub id: i64,
    pub name: String,
    pub email: String,
    pub confirmed: bool,
    pub created_at: String,
    pub devices: i64,
}

/// Everyone, newest first, for the console.
pub fn all(store: &Store) -> Vec<Listed> {
    let db = store.db();
    let sql = "SELECT p.id, p.name, p.email, p.confirmed, p.created_at, \
               (SELECT COUNT(*) FROM devices d WHERE d.person = p.id) FROM people p ORDER BY p.id DESC";
    let Ok(mut q) = db.prepare(sql) else { return vec![] };
    let rows = q.query_map([], |r| {
        Ok(Listed {
            id: r.get(0)?,
            name: r.get(1)?,
            email: r.get(2)?,
            confirmed: r.get::<_, i64>(3)? != 0,
            created_at: r.get(4)?,
            devices: r.get(5)?,
        })
    });
    rows.map(|rows| rows.flatten().collect()).unwrap_or_default()
}
