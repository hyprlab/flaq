//! flaq-relay: Flaq Relay (docs/CONNECT.md#the-relay), for a server whose
//! admin turned on Hide my home address. The server's gate keeps one QUIC
//! tunnel to the relay; the relay gives it a public UDP port and forwards
//! packets between that port and the tunnel. The QUIC inside runs from the
//! apps to the gate with the gate's own key, so the relay carries packets
//! it can't read, and only its operator learns the home's address.
//!
//! Gates are admitted by access keys the operator hands out, each with a
//! monthly allowance of bytes.

mod config;
mod usage;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, bail};
use bytes::Bytes;
use flaq_proto::control::{Message, RELAY_ALPN};
use flaq_proto::relay::{MOST_PACKET, unwrap, wrap};
use flaq_proto::{tls, wire};
use tokio::net::UdpSocket;

use crate::config::Config;
use crate::usage::Usage;

/// How often a gate is told how much it has used.
const REPORT_EVERY: Duration = Duration::from_secs(60);

struct Relay {
    config: Config,
    usage: Usage,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::from_env()?;
    let usage = Usage::load(&config.usage_file);
    let relay = Arc::new(Relay { config, usage });
    let endpoint = bind(&relay.config)?;
    eprintln!("flaq-relay: gates on UDP {}", relay.config.bind);
    tokio::spawn(usage::keep(relay.usage.clone(), relay.config.usage_file.clone()));
    let serving = async {
        while let Some(incoming) = endpoint.accept().await {
            let relay = relay.clone();
            tokio::spawn(async move {
                if let Err(err) = gate(relay, incoming).await {
                    // The reason only: never the gate's address.
                    eprintln!("flaq-relay: a gate's tunnel ended: {err:#}");
                }
            });
        }
    };
    tokio::select! {
        _ = serving => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    relay.usage.save(&relay.config.usage_file);
    Ok(())
}

/// The tunnel's transport: room in each datagram for a whole packet and its address.
pub fn transport() -> quinn::TransportConfig {
    let mut transport = quinn::TransportConfig::default();
    transport.initial_mtu(1400);
    transport.keep_alive_interval(Some(Duration::from_secs(15)));
    transport.datagram_receive_buffer_size(Some(4 << 20));
    transport.datagram_send_buffer_size(4 << 20);
    transport
}

fn bind(config: &Config) -> anyhow::Result<quinn::Endpoint> {
    let tls = tls::server(config.certs[0].clone(), config.key.clone_key(), &[RELAY_ALPN]);
    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    server.transport_config(Arc::new(transport()));
    Ok(quinn::Endpoint::server(server, config.bind)?)
}

/// A port of the gate's own on the public address, from the operator's range.
async fn allocate(config: &Config) -> anyhow::Result<UdpSocket> {
    for port in config.ports.clone() {
        if let Ok(socket) = UdpSocket::bind(SocketAddr::new(config.public, port)).await {
            return Ok(socket);
        }
    }
    bail!("no port left in the relay's range")
}

async fn gate(relay: Arc<Relay>, incoming: quinn::Incoming) -> anyhow::Result<()> {
    let conn = incoming.await?;
    let (mut tx, mut rx) = tokio::time::timeout(Duration::from_secs(10), conn.accept_bi()).await??;
    let Message::RelayHello { key } = wire::receive(&mut rx).await? else { bail!("no hello") };
    let Some(quota) = relay.config.keys.get(&key).copied() else {
        wire::send(&mut tx, &Message::Error { error: "That access key isn't one this relay gave out.".into() }).await?;
        bail!("an unknown access key");
    };
    if relay.usage.used(&key) >= quota {
        wire::send(&mut tx, &Message::Error { error: "This access key has used its traffic for the month.".into() })
            .await?;
        bail!("a key over its quota");
    }
    let socket = Arc::new(allocate(&relay.config).await?);
    let addr = socket.local_addr()?;
    wire::send(&mut tx, &Message::RelayReady { addr: addr.to_string(), used: relay.usage.used(&key), quota }).await?;
    let outward = forward_out(&relay, &key, quota, &conn, &socket);
    let inward = forward_in(&relay, &key, &conn, &socket);
    let reports = async {
        loop {
            tokio::time::sleep(REPORT_EVERY).await;
            let ready = Message::RelayReady { addr: addr.to_string(), used: relay.usage.used(&key), quota };
            if wire::send(&mut tx, &ready).await.is_err() {
                return;
            }
        }
    };
    tokio::select! {
        r = outward => r,
        r = inward => r,
        _ = reports => Ok(()),
        _ = conn.closed() => Ok(()),
    }
}

/// What the gate sends: out of its public port, to the address in front.
async fn forward_out(
    relay: &Relay,
    key: &str,
    quota: u64,
    conn: &quinn::Connection,
    socket: &UdpSocket,
) -> anyhow::Result<()> {
    loop {
        let datagram = conn.read_datagram().await.context("the tunnel closed")?;
        let Some((to, packet)) = unwrap(&datagram) else { continue };
        if relay.usage.add(key, packet.len()) > quota {
            bail!("the key's traffic for the month is used up");
        }
        let _ = socket.send_to(packet, to).await;
    }
}

/// What reaches the gate's public port: down the tunnel, with who sent it.
async fn forward_in(relay: &Relay, key: &str, conn: &quinn::Connection, socket: &UdpSocket) -> anyhow::Result<()> {
    let mut buf = vec![0u8; 2048];
    loop {
        let (n, from) = socket.recv_from(&mut buf).await?;
        if n > MOST_PACKET + 300 {
            continue; // larger than the tunnel carries: as a link with a smaller MTU would
        }
        relay.usage.add(key, n);
        let _ = conn.send_datagram(Bytes::from(wrap(from, &buf[..n])));
    }
}
