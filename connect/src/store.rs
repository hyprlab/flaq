//! The records Connect hands out, in SQLite: a server's id, its record as
//! signed, and its `seq`. Never an address.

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
             );",
        )?;
        Ok(Self(Mutex::new(db)))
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
