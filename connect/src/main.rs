//! flaq-connect: Flaq Connect (docs/CONNECT.md), a directory that helps the
//! apps find Flaq servers that have no domain of their own. It stores each
//! server's signed record, holds one control connection from each server's
//! gate, carries sealed admission requests and answers between apps and
//! gates, and checks addresses a gate believes are public. No message, file,
//! password or token passes through it, and it never writes a server's
//! address down: gates' addresses live in memory for their connection's life.

mod config;
mod console;
mod gates;
mod homes;
mod http;
mod i18n;
mod names;
mod pages;
mod punch;
mod quic;
mod stats;
mod store;

use std::sync::Arc;

use anyhow::Context;

use crate::config::Config;
use crate::gates::Gates;
use crate::store::Store;

/// The catalog tr! reads: locale/<lang>/LC_MESSAGES/connect.po (docs/TRANSLATING.md).
const I18N_DOMAIN: &str = "connect";

pub struct Connect {
    pub config: Config,
    pub store: Store,
    pub gates: Gates,
    pub endpoint: quinn::Endpoint,
    /// Checks addresses from a socket of its own, which no gate's router has seen.
    pub prober: quinn::Endpoint,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(command) = args.first().filter(|a| *a == "names" || *a == "admin") {
        return operator(command, &args[1..]);
    }
    let config = Config::from_env()?;
    let store = Store::open(&config.db).context("opening the database")?;
    let endpoint = quic::bind(&config).context("starting QUIC")?;
    let prober = quinn::Endpoint::client((std::net::Ipv6Addr::UNSPECIFIED, 0).into())
        .or_else(|_| quinn::Endpoint::client((std::net::Ipv4Addr::UNSPECIFIED, 0).into()))
        .context("a socket to check addresses from")?;
    let connect = Arc::new(Connect { config, store, gates: Gates::default(), endpoint, prober });
    eprintln!("flaq-connect: {} on UDP {}", connect.config.host, connect.config.quic_bind);
    if let Some(link) = console::first_link(&connect.store, &connect.config.host)? {
        eprintln!("flaq-connect: no admin yet. Make the first one at {link} (it works once, for a day)");
    }
    tokio::spawn(quic::serve(connect.clone()));
    tokio::spawn(http::serve(connect.clone()));
    tokio::signal::ctrl_c().await?;
    Ok(())
}

/// The operator's commands, run with `docker exec`: only the database is needed.
fn operator(command: &str, args: &[String]) -> anyhow::Result<()> {
    let db = std::env::var("CONNECT_DB").unwrap_or_else(|_| "/data/connect.db".into());
    let store = Store::open(db.as_ref())?;
    if command == "names" {
        return names::command(&store, args);
    }
    match args {
        [what] if what == "link" => {
            let host = std::env::var("CONNECT_HOST").context("CONNECT_HOST, this Connect's host name")?;
            println!("{}", console::new_link(&store, &host)?);
        }
        [what] if what == "list" => {
            for admin in console::admins(&store) {
                println!("{}\t{}\tlast signed in {}", admin.email, admin.name, admin.seen_at);
            }
        }
        _ => anyhow::bail!("flaq-connect admin [link | list]: a one-time link that makes an admin, or the admins"),
    }
    Ok(())
}
