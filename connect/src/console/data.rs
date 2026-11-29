//! What the console reads from Connect's database, and the operator's
//! actions on servers: remove a listing, block a server, unblock it.

use rusqlite::params;
use serde::Serialize;

use crate::Connect;
use crate::store::Store;

#[derive(Serialize)]
pub struct Server {
    pub id: String,
    pub name: Option<String>,
    pub refreshed: String,
    pub online: bool,
}

#[derive(Serialize)]
pub struct Blocked {
    pub id: String,
    pub blocked_at: String,
}

pub struct Counts {
    pub listed: i64,
    pub names: i64,
    pub blocked: i64,
}

fn count(store: &Store, table: &str) -> i64 {
    store.db().query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap_or(0)
}

pub fn counts(store: &Store) -> Counts {
    Counts { listed: count(store, "records"), names: count(store, "names"), blocked: count(store, "blocked") }
}

/// Every listed server, newest record first, with whether its gate is here now.
pub fn servers(connect: &Connect) -> Vec<Server> {
    let online = connect.gates.online();
    let db = connect.store.db();
    let sql = "SELECT r.id, n.name, r.updated_at FROM records r LEFT JOIN names n ON n.id = r.id
               ORDER BY r.updated_at DESC";
    let Ok(mut query) = db.prepare(sql) else { return Vec::new() };
    let row = |r: &rusqlite::Row| {
        let id: String = r.get(0)?;
        Ok(Server { online: online.contains(&id), name: r.get(1)?, refreshed: r.get(2)?, id })
    };
    query.query_map([], row).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
}

pub fn blocked(store: &Store) -> Vec<Blocked> {
    let db = store.db();
    let Ok(mut query) = db.prepare("SELECT id, blocked_at FROM blocked ORDER BY blocked_at DESC") else {
        return Vec::new();
    };
    let row = |r: &rusqlite::Row| Ok(Blocked { id: r.get(0)?, blocked_at: r.get(1)? });
    query.query_map([], row).map(|rows| rows.filter_map(Result::ok).collect()).unwrap_or_default()
}

/// Forgets server `id`'s record. Its gate sends it again within minutes,
/// unless the server is blocked.
pub fn remove(store: &Store, id: &str) -> anyhow::Result<()> {
    store.db().execute("DELETE FROM records WHERE id = ?1", [id])?;
    Ok(())
}

/// Keeps server `id` off this Connect: its record and names go, and its gate
/// is turned away, now and whenever it comes back.
pub fn block(connect: &Connect, id: &str) -> anyhow::Result<()> {
    {
        let db = connect.store.db();
        db.execute(
            "INSERT INTO blocked (id, blocked_at) VALUES (?1, ?2) ON CONFLICT(id) DO NOTHING",
            params![id, chrono::Utc::now().to_rfc3339()],
        )?;
        db.execute("DELETE FROM records WHERE id = ?1", [id])?;
        db.execute("DELETE FROM names WHERE id = ?1", [id])?;
    }
    connect.gates.close(id);
    Ok(())
}

pub fn unblock(store: &Store, id: &str) -> anyhow::Result<()> {
    store.db().execute("DELETE FROM blocked WHERE id = ?1", [id])?;
    Ok(())
}
