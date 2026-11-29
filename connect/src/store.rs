//! What Connect keeps, in SQLite: each server's record as signed, with its
//! `seq`, the names servers are listed under (names.rs), the servers the
//! operator blocked, the console's settings, its accounts and sessions
//! (console/accounts.rs), counts of what Connect did by the hour
//! (stats.rs), and when it is a home, its people, their devices and the
//! links it emails them (homes/). Never an address.

use std::path::Path;
use std::sync::Mutex;

use flaq_proto::record::Record;
use rusqlite::{Connection, OptionalExtension, params};

pub struct Store(Mutex<Connection>);

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE IF NOT EXISTS records (
                 id TEXT PRIMARY KEY,
                 body TEXT NOT NULL,
                 sig TEXT NOT NULL,
                 seq INTEGER NOT NULL,
                 updated_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS names (
                 name TEXT PRIMARY KEY,
                 id TEXT NOT NULL,
                 contact TEXT NOT NULL DEFAULT '',
                 claimed_at TEXT NOT NULL,
                 suspended INTEGER NOT NULL DEFAULT 0
             );
             CREATE TABLE IF NOT EXISTS blocked (id TEXT PRIMARY KEY, blocked_at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS stats (
                 hour TEXT NOT NULL,
                 kind TEXT NOT NULL,
                 n INTEGER NOT NULL,
                 PRIMARY KEY (hour, kind)
             );
             CREATE TABLE IF NOT EXISTS admins (
                 id INTEGER PRIMARY KEY,
                 email TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 name TEXT NOT NULL,
                 hash TEXT NOT NULL,
                 created_at TEXT NOT NULL,
                 seen_at TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 token TEXT PRIMARY KEY,
                 admin INTEGER NOT NULL REFERENCES admins(id) ON DELETE CASCADE,
                 csrf TEXT NOT NULL,
                 expires_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS links (token TEXT PRIMARY KEY, expires_at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS people (
                 id INTEGER PRIMARY KEY,
                 name TEXT NOT NULL UNIQUE,
                 email TEXT NOT NULL UNIQUE COLLATE NOCASE,
                 display TEXT NOT NULL DEFAULT '',
                 salt TEXT NOT NULL,
                 iterations INTEGER NOT NULL,
                 hash TEXT NOT NULL,
                 account TEXT UNIQUE,
                 public_key TEXT,
                 signing_key TEXT,
                 key_backup TEXT,
                 keys_version INTEGER NOT NULL DEFAULT 0,
                 servers TEXT,
                 confirmed INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS devices (
                 id INTEGER PRIMARY KEY,
                 token TEXT NOT NULL UNIQUE,
                 person INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
                 name TEXT NOT NULL DEFAULT '',
                 created_at TEXT NOT NULL,
                 seen_at TEXT NOT NULL DEFAULT ''
             );
             CREATE TABLE IF NOT EXISTS mail_links (
                 token TEXT PRIMARY KEY,
                 person INTEGER NOT NULL REFERENCES people(id) ON DELETE CASCADE,
                 kind TEXT NOT NULL,
                 expires_at TEXT NOT NULL
             );
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(Self(Mutex::new(db)))
    }

    pub fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap()
    }

    pub fn record(&self, id: &str) -> Option<(Record, u64)> {
        let db = self.0.lock().unwrap();
        db.query_row("SELECT body, sig, seq FROM records WHERE id = ?1", [id], |row| {
            Ok((Record { body: row.get(0)?, sig: row.get(1)? }, row.get::<_, i64>(2)? as u64))
        })
        .optional()
        .ok()
        .flatten()
    }

    /// Whether the operator blocked server `id` from listing here.
    pub fn blocked(&self, id: &str) -> bool {
        let db = self.0.lock().unwrap();
        db.query_row("SELECT 1 FROM blocked WHERE id = ?1", [id], |_| Ok(())).optional().ok().flatten().is_some()
    }

    /// A setting the operator saved in the console, if any.
    pub fn setting(&self, key: &str) -> Option<String> {
        let db = self.0.lock().unwrap();
        db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> anyhow::Result<()> {
        let db = self.0.lock().unwrap();
        db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = ?2",
            params![key, value],
        )?;
        Ok(())
    }

    /// Keeps `record` for `id`, unless one with a higher `seq` is kept already.
    pub fn put(&self, id: &str, record: &Record, seq: u64) -> anyhow::Result<()> {
        let db = self.0.lock().unwrap();
        db.execute(
            "INSERT INTO records (id, body, sig, seq, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET body = ?2, sig = ?3, seq = ?4, updated_at = ?5 WHERE seq <= ?4",
            params![id, record.body, record.sig, seq as i64, chrono::Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_never_replaced_by_an_older_one() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let (new, old) =
            (Record { body: "new".into(), sig: "s".into() }, Record { body: "old".into(), sig: "s".into() });
        store.put("abc", &new, 5).unwrap();
        store.put("abc", &old, 4).unwrap();
        assert_eq!(store.record("abc").unwrap(), (new, 5));
        assert!(store.record("nope").is_none());
    }
}
