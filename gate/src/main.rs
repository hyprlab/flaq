//! flaq-gate: a Flaq server's side of Flaq Connect (docs/CONNECT.md), run
//! beside the server. It serves the apps over QUIC with the server's own key,
//! forwarding each stream to the server on loopback; lists the server on
//! the Connects the admin chose, keeping one control connection to each;
//! finds ways in from the internet (a router's UPnP, IPv6) and has a Connect
//! check them; answers admission, so only apps that may reach the server
//! learn its address; and says how it is doing for the admin console.
//!
//! It does nothing beyond serving until the admin lists the server, and
//! reads that, and everything else it needs, from the server
//! (`/internal/gate`, gate_api.py) every few seconds.

mod admission;
mod config;
mod control;
mod proxy;
mod punch;
mod relay;
mod routes;
mod server;
mod status;

use std::sync::Arc;

use anyhow::Context;

use crate::config::Config;
use crate::server::Gate;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let gate = Arc::new(Gate::start(config).await.context("starting the gate")?);
    eprintln!("flaq-gate: serving apps on UDP {} as {}", gate.config.port, gate.id);
    tokio::spawn(server::follow(gate.clone()));
    tokio::spawn(proxy::serve(gate.clone()));
    tokio::spawn(control::supervise(gate.clone()));
    tokio::spawn(routes::discover(gate.clone()));
    tokio::spawn(relay::keep(gate.clone()));
    tokio::spawn(status::write(gate.clone()));
    tokio::signal::ctrl_c().await?;
    gate.endpoint.close(0u32.into(), b"shutting down");
    Ok(())
}
