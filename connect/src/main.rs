//! flaq-connect: Flaq Connect (docs/CONNECT.md), a directory that helps the
//! apps find Flaq servers that have no domain of their own. It stores each
//! server's signed record, holds one control connection from each server's
//! gate, carries sealed admission requests and answers between apps and
//! gates, and checks addresses a gate believes are public. No message, file,
//! password or token passes through it, and it never writes a server's
//! address down: gates' addresses live in memory for their connection's life.

mod config;
mod gates;
mod http;
mod names;
mod pages;
mod punch;
mod quic;
mod store;

use std::sync::Arc;

use anyhow::Context;

use crate::config::Config;
use crate::gates::Gates;
use crate::store::Store;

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
    if args.first().is_some_and(|a| a == "names") {
        // The operator's commands: only the database is needed.
        let db = std::env::var("CONNECT_DB").unwrap_or_else(|_| "/data/connect.db".into());
        return names::command(&Store::open(db.as_ref())?, &args[1..]);
    }
    let config = Config::from_env()?;
    let store = Store::open(&config.db).context("opening the database")?;
    let endpoint = quic::bind(&config).context("starting QUIC")?;
    let prober = quinn::Endpoint::client((std::net::Ipv6Addr::UNSPECIFIED, 0).into())
        .or_else(|_| quinn::Endpoint::client((std::net::Ipv4Addr::UNSPECIFIED, 0).into()))
        .context("a socket to check addresses from")?;
    let connect = Arc::new(Connect { config, store, gates: Gates::default(), endpoint, prober });
    eprintln!("flaq-connect: {} on UDP {}", connect.config.host, connect.config.quic_bind);
    tokio::spawn(quic::serve(connect.clone()));
    tokio::spawn(http::serve(connect.clone()));
    tokio::signal::ctrl_c().await?;
    Ok(())
}
