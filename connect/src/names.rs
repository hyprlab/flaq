//! Names servers are listed under (docs/CONNECT.md#names): a gate claims
//! one for its server over its control connection, which proves it holds
//! the server's key, so a name belongs to that server and nothing else. One
//! name per server on each Connect; claiming another releases the first,
//! and an empty claim releases it. The operator can suspend or release a
//! name from the command line.

use flaq_proto::names::problem;
use rusqlite::{OptionalExtension, params};

use crate::store::Store;

/// Lists server `id` under `name`, or under none when `name` is empty.
pub fn claim(store: &Store, id: &str, name: &str, contact: &str) -> Result<(), String> {
    let db = store.db();
    let release = |db: &rusqlite::Connection| {
        db.execute("DELETE FROM names WHERE id = ?1 AND name != ?2 AND suspended = 0", params![id, name])
    };
    if name.is_empty() {
        release(&db).map_err(|e| e.to_string())?;
        return Ok(());
    }
    if let Some(why) = problem(name) {
        return Err(why.into());
    }
    let held: Option<(String, bool)> = db
        .query_row("SELECT id, suspended FROM names WHERE name = ?1", [name], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(|e| e.to_string())?;
    match held {
        Some((_, true)) => return Err("That name is suspended on this Connect.".into()),
        Some((owner, false)) if owner != id => return Err("That name is taken on this Connect.".into()),
        _ => {}
    }
    release(&db).map_err(|e| e.to_string())?;
    let contact: String = contact.chars().take(200).collect();
    db.execute(
        "INSERT INTO names (name, id, contact, claimed_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(name) DO UPDATE SET contact = ?3",
        params![name, id, contact, chrono::Utc::now().to_rfc3339()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// The server listed under `name`, unless the name is suspended.
pub fn lookup(store: &Store, name: &str) -> Option<String> {
    let db = store.db();
    db.query_row("SELECT id FROM names WHERE name = ?1 AND suspended = 0", [name], |r| r.get(0)).optional().ok()?
}

/// `flaq-connect names [suspend|unsuspend|release NAME]`, for the operator.
pub fn command(store: &Store, args: &[String]) -> anyhow::Result<()> {
    let db = store.db();
    match args {
        [] => {
            let mut rows = db.prepare("SELECT name, id, contact, suspended FROM names ORDER BY name")?;
            let rows = rows.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?))
            })?;
            for row in rows {
                let (name, id, contact, suspended) = row?;
                println!("{name}\t{id}\t{contact}{}", if suspended { "\tsuspended" } else { "" });
            }
        }
        [what, name] if what == "suspend" || what == "unsuspend" => {
            let changed =
                db.execute("UPDATE names SET suspended = ?1 WHERE name = ?2", params![what == "suspend", name])?;
            anyhow::ensure!(changed == 1, "no server is listed as {name}");
        }
        [what, name] if what == "release" => {
            let changed = db.execute("DELETE FROM names WHERE name = ?1", [name])?;
            anyhow::ensure!(changed == 1, "no server is listed as {name}");
        }
        _ => anyhow::bail!("flaq-connect names [suspend NAME | unsuspend NAME | release NAME]"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_name_belongs_to_one_server_until_released() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        assert!(claim(&store, "aaa", "ana", "").is_ok());
        assert_eq!(claim(&store, "bbb", "ana", ""), Err("That name is taken on this Connect.".into()));
        assert!(claim(&store, "aaa", "anas-place", "").is_ok(), "a second name releases the first");
        assert_eq!(lookup(&store, "ana"), None);
        assert!(claim(&store, "bbb", "ana", "").is_ok());
        command(&store, &["suspend".into(), "ana".into()]).unwrap();
        assert_eq!(lookup(&store, "ana"), None);
        assert!(claim(&store, "ccc", "ana", "").is_err(), "a suspended name stays taken");
        assert!(claim(&store, "aaa", "Admin", "").is_err());
        claim(&store, "aaa", "", "").unwrap();
        assert_eq!(lookup(&store, "anas-place"), None, "an empty claim releases");
    }
}
