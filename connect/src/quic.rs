//! Gates' control connections (docs/CONNECT.md#the-gate-and-connect): a gate
//! says which server it is and proves it holds that server's key; Connect
//! tells it the address it sees it from, keeps the records it sends,
//! carries admission requests to it, and checks addresses it believes are
//! public by trying a handshake there, pinned to the server's key, from a
//! socket of its own (one the gate's router has never seen).

use std::collections::VecDeque;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::bail;
use flaq_proto::codec::{b64d, b64e, random};
use flaq_proto::control::{ALPN, APP_ALPN, Message, PUNCH_ALPN, check};
use flaq_proto::id::id_for;
use flaq_proto::record::{Expect, open};
use flaq_proto::{tls, wire};
use tokio::sync::mpsc;

use crate::Connect;
use crate::gates::{Link, Reply};

const HANDSHAKE_WITHIN: Duration = Duration::from_secs(10);
const PROBE_WITHIN: Duration = Duration::from_secs(5);
/// Probes a gate may ask for, per ten minutes.
const MOST_PROBES: usize = 16;

pub fn bind(config: &crate::config::Config) -> anyhow::Result<quinn::Endpoint> {
    let tls = tls::server(config.certs.clone(), config.key.clone_key(), &[ALPN, PUNCH_ALPN]);
    let crypto = quinn::crypto::rustls::QuicServerConfig::try_from(tls)?;
    let mut server = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    let mut transport = quinn::TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_secs(15)));
    server.transport_config(Arc::new(transport));
    Ok(quinn::Endpoint::server(server, config.quic_bind)?)
}

pub async fn serve(connect: Arc<Connect>) {
    while let Some(incoming) = connect.endpoint.accept().await {
        let connect = connect.clone();
        tokio::spawn(async move {
            let Ok(conn) = incoming.await else { return };
            let alpn = conn
                .handshake_data()
                .and_then(|d| d.downcast::<quinn::crypto::rustls::HandshakeData>().ok())
                .and_then(|d| d.protocol);
            if alpn.as_deref() == Some(PUNCH_ALPN) {
                crate::punch::app(connect, conn).await;
            } else if let Err(err) = gate(connect, conn).await {
                // The reason only: never the gate's address.
                eprintln!("flaq-connect: a gate's connection ended: {err:#}");
            }
        });
    }
}

pub async fn send(stream: &mut quinn::SendStream, message: &Message) -> anyhow::Result<()> {
    Ok(wire::send(stream, message).await?)
}

pub async fn receive(stream: &mut quinn::RecvStream) -> anyhow::Result<Message> {
    Ok(wire::receive(stream).await?)
}

/// Who the gate is, once it has proved it: (id, key).
async fn introduce(
    connect: &Connect,
    from: SocketAddr,
    tx: &mut quinn::SendStream,
    rx: &mut quinn::RecvStream,
) -> anyhow::Result<(String, String)> {
    let Message::Hello { id, key } = receive(rx).await? else { bail!("no hello") };
    if id_for(&b64d(&key)?) != id {
        send(tx, &Message::Error { error: "That key isn't the server's id.".into() }).await?;
        bail!("a key that isn't its id");
    }
    if connect.store.blocked(&id) {
        send(tx, &Message::Error { error: "This server can't be listed on this Connect.".into() }).await?;
        bail!("a blocked server");
    }
    let nonce = b64e(&random::<16>());
    send(tx, &Message::Challenge { nonce: nonce.clone() }).await?;
    let Message::Proof { sig } = receive(rx).await? else { bail!("no proof") };
    if check(&key, &connect.config.host, &nonce, &sig).is_err() {
        send(tx, &Message::Error { error: "That proof doesn't hold for this Connect.".into() }).await?;
        bail!("a proof that doesn't hold");
    }
    let seen = SocketAddr::new(from.ip().to_canonical(), from.port());
    send(tx, &Message::Observed { addr: seen.to_string() }).await?;
    Ok((id, key))
}

async fn gate(connect: Arc<Connect>, conn: quinn::Connection) -> anyhow::Result<()> {
    let from = conn.remote_address();
    let (mut tx, mut rx) = tokio::time::timeout(HANDSHAKE_WITHIN, conn.accept_bi()).await??;
    let (id, key) = tokio::time::timeout(HANDSHAKE_WITHIN, introduce(&connect, from, &mut tx, &mut rx)).await??;
    let (out, mut outbox) = mpsc::channel::<Message>(64);
    let writer = tokio::spawn(async move {
        while let Some(m) = outbox.recv().await {
            if send(&mut tx, &m).await.is_err() {
                return;
            }
        }
    });
    let link = connect.gates.add(&id, key, &conn, out);
    let result = converse(&connect, &id, &link, &mut rx).await;
    connect.gates.remove(&id, link.serial);
    writer.abort();
    result
}

async fn converse(
    connect: &Arc<Connect>,
    id: &str,
    link: &Arc<Link>,
    rx: &mut quinn::RecvStream,
) -> anyhow::Result<()> {
    let mut probes: VecDeque<Instant> = VecDeque::new();
    loop {
        match receive(rx).await? {
            Message::Record { record } => {
                let seq = connect.store.record(id).map_or(0, |(_, seq)| seq);
                match open(&record, &Expect { id: Some(id), seq }, chrono::Utc::now()) {
                    Ok(body) => connect.store.put(id, &record, body.seq)?,
                    Err(err) => link.out.send(Message::Error { error: err.to_string() }).await?,
                }
            }
            Message::Probe { addr } => {
                probes.retain(|t| t.elapsed() < Duration::from_secs(600));
                if probes.len() >= MOST_PROBES {
                    continue;
                }
                probes.push_back(Instant::now());
                let (connect, link) = (connect.clone(), link.clone());
                tokio::spawn(async move {
                    let ok = probe(&connect, &link.key, &addr).await;
                    let _ = link.out.send(Message::ProbeResult { addr, ok }).await;
                });
            }
            Message::Admitted { reference, answer } => link.answered(reference, Reply::Admitted(answer)),
            Message::Punched { reference, ok } => link.answered(reference, Reply::Punched(ok)),
            Message::Claim { name, contact } => {
                let (ok, error) = match crate::names::claim(&connect.store, id, &name, &contact) {
                    Ok(()) => (true, String::new()),
                    Err(why) => (false, why),
                };
                link.out.send(Message::Claimed { name, ok, error }).await?;
            }
            _ => {}
        }
    }
}

/// An address on the internet, not one inside some network.
fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.octets()[0] == 100 && v4.octets()[1] & 0xc0 == 64)
        }
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || first & 0xffc0 == 0xfe80
                || first & 0xfe00 == 0xfc00)
        }
    }
}

/// Whether the server holding `key` answers a handshake at `addr`.
async fn probe(connect: &Connect, key: &str, addr: &str) -> bool {
    let (Ok(addr), Ok(spki)) = (addr.parse::<SocketAddr>(), b64d(key)) else { return false };
    if !public(addr.ip()) && !connect.config.probe_private {
        return false;
    }
    let Ok(crypto) = quinn::crypto::rustls::QuicClientConfig::try_from(tls::pinned_client(spki, APP_ALPN)) else {
        return false;
    };
    let config = quinn::ClientConfig::new(Arc::new(crypto));
    let Ok(connecting) = connect.prober.connect_with(config, addr, "flaq") else { return false };
    match tokio::time::timeout(PROBE_WITHIN, connecting).await {
        Ok(Ok(conn)) => {
            conn.close(0u32.into(), b"checked");
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::public;

    #[test]
    fn only_internet_addresses_are_probed() {
        for (ip, want) in [
            ("203.0.113.5", true),
            ("10.0.0.2", false),
            ("192.168.1.4", false),
            ("100.64.0.1", false),
            ("127.0.0.1", false),
            ("2001:db8::5", true),
            ("fd00::1", false),
            ("::ffff:10.0.0.2", false),
        ] {
            assert_eq!(public(ip.parse().unwrap()), want, "{ip}");
        }
    }
}
