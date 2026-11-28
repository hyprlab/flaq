//! How much Connect did, counted by the hour for the console's overview:
//! numbers only, never which server or which app.

use std::collections::HashMap;

use chrono::{Duration, Utc};
use rusqlite::params;

use crate::store::Store;

/// What is counted.
pub const ADMITTED: &str = "admitted";
pub const REFUSED: &str = "refused";
pub const OFFLINE: &str = "offline";
pub const PUNCHED: &str = "punched";
pub const PUNCH_FAILED: &str = "punch_failed";

/// How long the counts are kept.
const KEEP_DAYS: i64 = 90;

fn hour(at: chrono::DateTime<Utc>) -> String {
    at.format("%Y-%m-%dT%H").to_string()
}

/// One more `kind` this hour.
pub fn count(store: &Store, kind: &str) {
    let db = store.db();
    let now = Utc::now();
    let _ = db.execute(
        "INSERT INTO stats (hour, kind, n) VALUES (?1, ?2, 1) ON CONFLICT(hour, kind) DO UPDATE SET n = n + 1",
        params![hour(now), kind],
    );
    let _ = db.execute("DELETE FROM stats WHERE hour < ?1", [hour(now - Duration::days(KEEP_DAYS))]);
}

/// Each kind's count over the last `hours` hours, this one included.
pub fn since(store: &Store, hours: i64) -> HashMap<String, i64> {
    let db = store.db();
    let from = hour(Utc::now() - Duration::hours(hours - 1));
    let Ok(mut query) = db.prepare("SELECT kind, SUM(n) FROM stats WHERE hour >= ?1 GROUP BY kind") else {
        return HashMap::new();
    };
    query
        .query_map([from], |r| Ok((r.get(0)?, r.get(1)?)))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn counts_add_up_by_kind() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        count(&store, ADMITTED);
        count(&store, ADMITTED);
        count(&store, REFUSED);
        let day = since(&store, 24);
        assert_eq!((day[ADMITTED], day[REFUSED]), (2, 1));
        assert!(!day.contains_key(PUNCHED));
    }
}
